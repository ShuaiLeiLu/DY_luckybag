package main

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"math"
	"math/rand/v2"
	"net/http"
	"slices"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
)

const liveLotteryMode = "liveLottery"
const liveRedBagMode = "liveRedBag"
const liveLotteryInsufficientBalance = "insufficientBalance"

var errLiveReceiptAlreadyStored = errors.New("live activity receipt already stored")

const liveLotteryColumns = "id,window_id,template_id,status,activity_id,web_rid,room_id,end_time,joined_at,message,progress,batch_id,task_type,schedule_deadline,active_activity_kind,account_offline_stop_action,coalesce(rest_template#>>'{config,taskType,value}','')"

type liveLotteryTask struct {
	ID               int64                `json:"id"`
	WindowID         int64                `json:"windowId"`
	TemplateID       int64                `json:"templateId"`
	Status           string               `json:"status"`
	ActivityID       *string              `json:"activityId,omitempty"`
	WebRID           *string              `json:"webRid,omitempty"`
	RoomID           *string              `json:"-"`
	EndTime          *int64               `json:"endTime,omitempty"`
	JoinedAt         *time.Time           `json:"-"`
	Joined           bool                 `json:"joined"`
	Message          string               `json:"message,omitempty"`
	Progress         *liveLotteryProgress `json:"progress,omitempty"`
	BatchID          *int64               `json:"batchId,omitempty"`
	WindowName       string               `json:"windowName,omitempty"`
	TaskType         string               `json:"taskType"`
	RestTaskType     string               `json:"restTaskType,omitempty"`
	ScheduleDeadline *time.Time           `json:"scheduleDeadline,omitempty"`
	CloseBrowser     bool                 `json:"closeBrowser,omitempty"`
	OfflineAction    string               `json:"offlineStopAction,omitempty"`
	ActivityKind     *string              `json:"-"`
	configSnapshot   json.RawMessage
	restTemplate     *localBagRestTemplate
	activeRest       *localBagRestTemplate
	pendingSync      []liveLotteryTemplateChange
	matchAssignment  *liveRoomAssignment
}

func scanLiveLotteryTask(row pgx.Row, extra ...any) (liveLotteryTask, error) {
	var task liveLotteryTask
	var raw json.RawMessage
	err := row.Scan(append([]any{&task.ID, &task.WindowID, &task.TemplateID, &task.Status, &task.ActivityID, &task.WebRID, &task.RoomID,
		&task.EndTime, &task.JoinedAt, &task.Message, &raw, &task.BatchID, &task.TaskType, &task.ScheduleDeadline, &task.ActivityKind, &task.OfflineAction, &task.RestTaskType}, extra...)...)
	if err == nil && len(raw) != 0 {
		err = json.Unmarshal(raw, &task.Progress)
	}
	task.Joined = task.JoinedAt != nil
	return task, err
}

func (s *server) startLiveLotteryTask(w http.ResponseWriter, r *http.Request, input map[string]any) {
	windowID, windowOK := readID(input["windowId"])
	templateID, templateOK := readID(input["templateId"])
	if !windowOK || !templateOK {
		write(w, response{Code: 400, Message: "请选择账号窗口和任务模板"})
		return
	}
	kind := "lottery"
	if input["mode"] == liveRedBagMode {
		kind = "redBag"
	}
	tasks, err := s.createLiveLotteryRun(r.Context(), currentUser(r), tokenDigest(bearer(r)), templateID, []int64{windowID}, kind, kind == "redBag" || input["continuous"] == true, false)
	if err != nil {
		writeLiveLotteryStartError(w, r, err)
		return
	}
	write(w, response{Code: 200, Data: tasks[0]})
}

func (s *server) liveLotteryTaskStatus(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	owner := currentUser(r).UserID
	var row pgx.Row
	if input["id"] == nil {
		row = s.db.QueryRow(r.Context(), `select `+liveLotteryColumns+`
			from live_lottery_tasks where user_id=$1 order by id desc limit 1`, owner)
	} else {
		id, ok := readID(input["id"])
		if !ok {
			write(w, response{Code: 400, Message: "直播任务编号无效"})
			return
		}
		if input["scheduleWorkerStarted"] == true {
			if err := s.confirmLiveScheduleWorkerStart(r.Context(), owner, id, tokenDigest(bearer(r))); err != nil {
				serverError(w, err)
				return
			}
		}
		row = s.db.QueryRow(r.Context(), `select `+liveLotteryColumns+` from live_lottery_tasks where user_id=$1 and id=$2`, owner, id)
	}
	task, err := scanLiveLotteryTask(row)
	switch {
	case errors.Is(err, pgx.ErrNoRows):
		write(w, response{Code: 200})
	case err != nil:
		serverError(w, err)
	default:
		write(w, response{Code: 200, Data: task})
	}
}

func (s *server) stopLiveLotteryTask(w http.ResponseWriter, r *http.Request, input map[string]any) {
	id, ok := readID(input["id"])
	if !ok {
		write(w, response{Code: 400, Message: "直播任务编号无效"})
		return
	}
	task, err := s.changeLiveLotteryTask(r.Context(), currentUser(r).UserID, id, func(tx pgx.Tx, task *liveLotteryTask, _ map[string]any, now time.Time) error {
		if task.Status != "waiting" && task.Status != "prepared" && task.Status != "joined" {
			return nil
		}
		hasActiveAttempt := task.Status != "waiting"
		task.Status = "stopped"
		task.activeRest, task.pendingSync = nil, nil
		task.finishRest(now)
		if hasActiveAttempt {
			if err := updateLiveLotteryAttempt(r.Context(), tx, task, now, nil, nil); err != nil {
				return err
			}
		}
		task.clearActivity()
		return nil
	})
	switch {
	case errors.Is(err, pgx.ErrNoRows):
		write(w, response{Code: 404, Message: "直播任务不存在"})
	case err != nil:
		serverError(w, err)
	default:
		write(w, response{Code: 200, Data: task})
	}
}

func (task *liveLotteryTask) finishRest(now time.Time) {
	if task.Progress == nil {
		return
	}
	if task.ScheduleDeadline != nil && task.ScheduleDeadline.Before(now) {
		now = *task.ScheduleDeadline
	}
	task.Progress.closeFill(task.TaskType, now)
	task.Progress.ResumeAt, task.Progress.RestStartedAt = nil, nil
	task.Progress.AfterDrawUntil = nil
	task.Progress.RestCloseBrowser = false
}

func liveLotteryAfterDrawWait(config map[string]any) time.Duration {
	field, _ := config["afterDrawWaitDuration"].(map[string]any)
	if !bagJSONTruthy(field["enabled"]) {
		return 0
	}
	const maxSeconds = float64((1<<63 - 1) / time.Second)
	readSeconds := func(key string, fallback float64) float64 {
		bound, _ := config[key].(map[string]any)
		if seconds, ok := optionalBagRangeNumber(bound["value"]); ok && seconds > 0 && seconds <= maxSeconds {
			return seconds
		}
		return fallback
	}
	earliest := readSeconds("afterDrawWaitMinDuration", 5)
	latest := readSeconds("afterDrawWaitMaxDuration", 10)
	seconds := min(maxSeconds, earliest+math.Floor(rand.Float64()*(latest-earliest+1)))
	return time.Duration(seconds * float64(time.Second))
}

func (s *server) updateLiveLotteryTask(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	id, validID := readID(input["id"])
	status, _ := input["status"].(string)
	message, _ := input["message"].(string)
	if !validID || (message != "" && !historyText(message, 240)) {
		write(w, response{Code: 400, Message: "直播任务状态无效"})
		return
	}
	owner := currentUser(r).UserID
	if status == "prepared" {
		s.prepareLiveLotteryTask(w, r, input, owner, id)
		return
	}
	if status != "next" && status != "assigned" && status != "joined" && status != "lost" && status != "won" && status != "unconfirmed" && status != "failed" && status != "verification" && status != liveLotteryInsufficientBalance {
		write(w, response{Code: 400, Message: "直播任务状态无效"})
		return
	}
	prize, validPrize := readLiveLotteryPrize(input["prize"])
	if !validPrize || (prize != nil && status != "won") {
		write(w, response{Code: 400, Message: "活动中奖明细无效"})
		return
	}
	activity, _ := input["activityId"].(string)
	var observedJoin time.Time
	if value := input["joinedObservedAt"]; value != nil {
		stamp, valid := readID(value)
		if !valid || status != "joined" || input["retryReceipt"] != true {
			write(w, response{Code: 400, Message: "参与确认时间无效"})
			return
		}
		observedJoin = time.UnixMilli(stamp).UTC()
	}
	var receiptHash []byte
	if input["retryReceipt"] == true && (status == "joined" || status == "won" || status == "lost" || status == "unconfirmed") {
		data, err := json.Marshal(input)
		if err != nil {
			write(w, response{Code: 400, Message: "活动回执无效"})
			return
		}
		digest := sha256.Sum256(data)
		receiptHash = digest[:]
	}
	var winNotice *feishuWinNotification
	task, err := s.changeLiveLotteryTask(r.Context(), owner, id, func(tx pgx.Tx, task *liveLotteryTask, config map[string]any, now time.Time) error {
		if len(receiptHash) != 0 && (status != "joined" || task.Status == "joined") {
			var stored bool
			err := tx.QueryRow(r.Context(), `select exists(select 1 from live_lottery_attempts
				where user_id=$1 and window_id=$2 and task_id=$3 and activity_id=$4 and status=$5
				and case when $5='joined' then joined_receipt_hash else settled_receipt_hash end=$6)`,
				owner, task.WindowID, id, activity, status, receiptHash).Scan(&stored)
			if err != nil {
				return err
			}
			if stored {
				return errLiveReceiptAlreadyStored
			}
		}
		if task.scheduleEnded(now) {
			return pgx.ErrNoRows
		}
		if status == "assigned" {
			assignment := task.matchAssignment
			if task.Status != "waiting" || assignment == nil || assignment.Settled || input["assignmentKey"] != assignment.Key ||
				assignment.EndTime <= now.Unix() || !task.matchesPhase(input) || !task.matchesTemplateRevision(input) {
				return pgx.ErrNoRows
			}
			assignment.Accepted = true
			task.Message = ""
			if task.Progress != nil {
				task.Progress.MatchMessage = ""
			}
			return nil
		}
		if status == "next" {
			if task.Status != "waiting" {
				return pgx.ErrNoRows
			}
			if assignment := task.matchAssignment; assignment != nil && !assignment.Settled {
				if message != "" && assignment.Accepted && input["assignmentKey"] == assignment.Key {
					task.Message = message
				}
				task.matchAssignment = nil
			}
			_, err := task.advance(config, now)
			return err
		}
		if status == "verification" {
			if !task.matchesPhase(input) || !task.matchesTemplateRevision(input) {
				return pgx.ErrNoRows
			}
			return applyLiveVerification(r.Context(), tx, who(r), task, activity, now)
		}
		if status == liveLotteryInsufficientBalance {
			return applyLiveLotteryInsufficientBalance(r.Context(), tx, who(r), task, input, now)
		}
		if task.isFilling() && !task.finishesAssignedRest() && !now.Before(*task.Progress.ResumeAt) && (status == "won" || status == "lost") {
			status, message, prize = "unconfirmed", "临时模板时段已结束", nil
		}
		joinedAt := now
		if !observedJoin.IsZero() {
			joinedAt = observedJoin
			if err := verifyLiveParticipationTime(r.Context(), tx, task, input, joinedAt, now); err != nil {
				return err
			}
		}
		if !task.matchesPhase(input) || (status == "failed" && !task.matchesTemplateRevision(input)) || !task.canUpdate(status, activity, joinedAt, now) ||
			(prize != nil && !prize.validForTask(task.currentActivityKind())) {
			return pgx.ErrNoRows
		}
		task.Status, task.Message = status, message
		if status == "failed" && task.isFilling() {
			task.Status = "waiting"
			task.Progress.Fill.BlockedAt = &now
			return nil
		}
		if status == "failed" {
			task.pendingSync = nil
		}
		if status == "joined" {
			task.JoinedAt = &joinedAt
		}
		if err := updateLiveLotteryAttempt(r.Context(), tx, task, now, prize, receiptHash); err != nil {
			return err
		}
		if status == "won" {
			notice, err := insertLiveLotteryWin(r.Context(), tx, owner, task, now, prize)
			if err != nil {
				return err
			}
			winNotice = notice
		}
		if task.Progress != nil {
			switch status {
			case "joined":
				task.Progress.confirmParticipation(task.TaskType)
			case "won", "lost":
				effective, err := task.afterDrawConfig(config)
				if err != nil {
					return err
				}
				task.Progress.settle(task.TaskType, status)
				task.Progress.JoinLimitAfterNext = false
				if task.matchAssignment != nil {
					task.matchAssignment.Settled = true
				}
				task.releaseActivity()
				if wait := liveLotteryAfterDrawWait(effective); wait > 0 {
					until := now.Add(wait)
					if task.ScheduleDeadline != nil && task.ScheduleDeadline.Before(until) {
						until = *task.ScheduleDeadline
					}
					if task.isFilling() && !task.finishesAssignedRest() && task.Progress.ResumeAt.Before(until) {
						until = *task.Progress.ResumeAt
					}
					task.Progress.AfterDrawUntil = &until
					return nil
				}
				_, err = task.advance(config, now)
				return err
			case "unconfirmed":
				task.matchAssignment = nil
				task.Progress.settle(task.TaskType, status)
				task.releaseActivity()
				_, err := task.advance(config, now)
				return err
			}
		}
		return nil
	})
	if errors.Is(err, errLiveReceiptAlreadyStored) {
		err = nil
	}
	if err == nil && winNotice != nil {
		go s.notifyFeishuWin(who(r), *winNotice)
	}
	if err == nil && status == "verification" && task.Status == "failed" {
		go s.notifyFeishuAccountAlert(currentUser(r), task.WindowID, accountCaptchaAlert, time.Now())
	}
	if err == nil && status == liveLotteryInsufficientBalance && task.Status == "failed" {
		go s.notifyFeishuAccountAlert(currentUser(r), task.WindowID, liveLotteryInsufficientBalance, time.Now())
	}
	writeLiveLotteryUpdate(w, r, task, err)
}

func applyLiveLotteryInsufficientBalance(ctx context.Context, tx pgx.Tx, username string, task *liveLotteryTask, input map[string]any, now time.Time) error {
	end, validEnd := readID(input["endTime"])
	if task.Status != "prepared" || task.Progress == nil || task.currentActivityKind() != "lottery" ||
		!task.matchesPhase(input) || !task.matchesTemplateRevision(input) ||
		task.ActivityID == nil || input["activityId"] != *task.ActivityID ||
		task.RoomID == nil || input["roomId"] != *task.RoomID || task.WebRID == nil || input["webRid"] != *task.WebRID ||
		!validEnd || task.EndTime == nil || end != *task.EndTime {
		return pgx.ErrNoRows
	}
	mode, err := readLiveExceptionAction(ctx, tx, username, "insufficientBalanceAction")
	if err != nil {
		return err
	}
	result, err := tx.Exec(ctx, `update live_lottery_attempts set status='unconfirmed',updated_at=$3
		where task_id=$1 and activity_id=$2 and task_type='lottery' and status='prepared'
		and authorized_diamond_cost=1 and confirmed_diamond_cost=0`, task.ID, *task.ActivityID, now)
	if err != nil {
		return err
	}
	if result.RowsAffected() != 1 {
		return pgx.ErrNoRows
	}
	total, round := task.Progress.spendBudget("lottery", task.isFilling())
	*total, *round = max(0, *total-1), max(0, *round-1)
	task.Progress.settle("lottery", "unconfirmed")
	task.releaseActivity()
	switch mode {
	case "ignore":
		task.Message = "钻石余额不足，更换直播间"
	case "stop":
		task.Message = "参与付费福袋余额不足，已停止任务并保留窗口"
	default:
		task.Message = "参与付费福袋余额不足，触发停止任务并关闭窗口"
		task.CloseBrowser = true
	}
	if mode != "ignore" {
		task.Status = "failed"
		task.activeRest, task.pendingSync = nil, nil
		task.finishRest(now)
	}
	return nil
}

func readLiveExceptionAction(ctx context.Context, tx pgx.Tx, username, field string) (string, error) {
	var action string
	err := tx.QueryRow(ctx, `select coalesce(value->>($2::text),'') from diagnostics where username=$1`, username, field).Scan(&action)
	if errors.Is(err, pgx.ErrNoRows) {
		return "", nil
	}
	return action, err
}

func applyLiveVerification(ctx context.Context, tx pgx.Tx, username string, task *liveLotteryTask, activity string, now time.Time) error {
	mode, err := readLiveExceptionAction(ctx, tx, username, "captchaAction")
	if err != nil {
		return err
	}
	if task.Status != "waiting" {
		if task.ActivityID == nil || *task.ActivityID != activity || (task.Status != "prepared" && task.Status != "joined") {
			return pgx.ErrNoRows
		}
		if err := task.abandonLiveAttempt(ctx, tx, now); err != nil {
			return err
		}
	}
	switch mode {
	case "ignore":
		task.releaseActivity()
		task.Message = "直播间出现滑块验证，跳过当前活动并继续分房"
		return nil
	case "stop":
		task.Message = "直播间出现滑块验证，已停止任务并保留窗口"
	default:
		task.Message = "直播间出现滑块验证，已停止任务并关闭窗口"
		task.CloseBrowser = true
	}
	task.Status = "failed"
	task.activeRest, task.pendingSync = nil, nil
	task.finishRest(now)
	return nil
}

func (task *liveLotteryTask) abandonLiveAttempt(ctx context.Context, tx pgx.Tx, now time.Time) error {
	task.Status = "unconfirmed"
	if err := updateLiveLotteryAttempt(ctx, tx, task, now, nil, nil); err != nil {
		return err
	}
	if task.Progress != nil {
		task.Progress.settle(task.TaskType, "unconfirmed")
	}
	return nil
}

func verifyLiveParticipationTime(ctx context.Context, tx pgx.Tx, task *liveLotteryTask, input map[string]any, observed, now time.Time) error {
	end, validEnd := readID(input["endTime"])
	if task.Status != "prepared" || task.ActivityID == nil || input["activityId"] != *task.ActivityID ||
		task.RoomID == nil || input["roomId"] != *task.RoomID || task.WebRID == nil || input["webRid"] != *task.WebRID ||
		!validEnd || task.EndTime == nil || end != *task.EndTime || observed.After(now) || observed.Unix() >= end {
		return pgx.ErrNoRows
	}
	var preparedAt time.Time
	if err := tx.QueryRow(ctx, `select updated_at from live_lottery_attempts
		where task_id=$1 and activity_id=$2 and task_type=$3 and status='prepared'`,
		task.ID, *task.ActivityID, task.currentActivityKind()).Scan(&preparedAt); err != nil {
		return err
	}
	if observed.Before(preparedAt.Truncate(time.Millisecond)) {
		return pgx.ErrNoRows
	}
	return nil
}

func (task *liveLotteryTask) canUpdate(status, activity string, joinedAt, now time.Time) bool {
	if status == "failed" {
		return task.Status == "waiting"
	}
	if task.Progress != nil && (task.ActivityID == nil || *task.ActivityID != activity) {
		return false
	}
	if task.isFilling() && !task.finishesAssignedRest() && status != "unconfirmed" && !now.Before(*task.Progress.ResumeAt) {
		return false
	}
	switch status {
	case "joined":
		return task.Status == "prepared" && task.EndTime != nil && joinedAt.Unix() < *task.EndTime
	case "lost", "won":
		return task.Status == "joined" && task.EndTime != nil && now.Unix() >= *task.EndTime
	case "unconfirmed":
		return task.Status == "prepared" || task.Status == "joined"
	}
	return false
}

func (task *liveLotteryTask) releaseActivity() {
	task.Status = "waiting"
	task.JoinedAt = nil
	task.clearActivity()
}

func (task *liveLotteryTask) clearActivity() {
	task.ActivityID, task.WebRID, task.RoomID, task.EndTime, task.ActivityKind = nil, nil, nil, nil, nil
}

func (task liveLotteryTask) isFilling() bool {
	return task.Progress != nil && task.Progress.Fill != nil && task.Progress.ResumeAt != nil
}

// A temporary worker finishes an issued room before resuming the main template.
func (task liveLotteryTask) finishesAssignedRest() bool {
	return task.isFilling() && task.matchAssignment != nil && task.matchAssignment.Accepted
}

func (task liveLotteryTask) effectiveKind() string {
	if task.isFilling() {
		return task.Progress.Fill.TaskType
	}
	return task.TaskType
}

func (task liveLotteryTask) currentActivityKind() string {
	if task.ActivityKind != nil {
		return *task.ActivityKind
	}
	return task.TaskType
}

func (task liveLotteryTask) matchesPhase(input map[string]any) bool {
	phase, _ := input["phase"].(string)
	kind, _ := input["taskType"].(string)
	if task.isFilling() {
		return phase == "rest" && kind == task.effectiveKind()
	}
	return (phase == "" || phase == "main") && (kind == "" || kind == task.TaskType)
}

func (task liveLotteryTask) effectiveConfig(main map[string]any) (map[string]any, error) {
	if rest := task.currentRestTemplate(); task.isFilling() && rest != nil {
		return decodeLocalBagConfig(rest.Config)
	}
	return main, nil
}

func (task liveLotteryTask) lotteryRequestScope(config map[string]any) string {
	if task.Progress == nil || taskTypeValue(config) != "lottery" {
		return ""
	}
	plan := resolveBagPlan(config)
	if plan.Scope != "all" {
		return plan.Scope
	}
	progress := task.Progress
	round, spent := progress.BagRound, progress.RoundDiamondBudgetUsed
	if task.isFilling() {
		round, spent = progress.Fill.BagRound, progress.Fill.RoundDiamondBudgetUsed
	}
	if liveActivitySpendLimit(config, "lottery", progress.DiamondBudgetUsed, spent) != "" {
		return "freeOnly"
	}
	if round == nil || round.Slot == nil {
		var state bagRoundState
		if round != nil {
			state = *round
		}
		return bagRoundRequestScope(plan, evaluateBagRound(plan, state, 0, 0).Round.Slot)
	}
	return bagRoundRequestScope(plan, round.Slot)
}

func (task *liveLotteryTask) scheduleEnded(now time.Time) bool {
	return task.ScheduleDeadline != nil && !now.Before(*task.ScheduleDeadline)
}

func (task *liveLotteryTask) advance(config map[string]any, now time.Time) (bool, error) {
	if task.Progress == nil {
		return true, nil
	}
	if task.Progress.AfterDrawUntil != nil {
		if task.Progress.waitingAfterDraw(now) {
			return false, nil
		}
		task.Progress.AfterDrawUntil = nil
	}
	var checkJoinLimitAfterDraw bool
	if task.matchAssignment != nil && task.matchAssignment.Settled {
		task.matchAssignment = nil
		if change := task.pendingActivityChange(); change != nil && change.BeforeAssignment {
			// The older dispatch still owns this draw's limits.
			checkJoinLimitAfterDraw = !task.isFilling() && task.advanceCurrentTemplate(config, now)
			if task.Status == "completed" {
				task.pendingSync = nil
				return false, nil
			}
		}
	}
	kind := task.TaskType
	if err := task.applyPendingTemplateSync(config, now); err != nil {
		return false, err
	}
	if checkJoinLimitAfterDraw && task.TaskType == kind {
		// The incoming participation cap is first checked at the next draw.
		task.Progress.JoinLimitAfterNext = true
	}
	return task.advanceCurrentTemplate(config, now), nil
}

func (task *liveLotteryTask) advanceCurrentTemplate(config map[string]any, now time.Time) bool {
	if task.isFilling() && !now.Before(*task.Progress.ResumeAt) {
		task.Progress.closeFill(task.TaskType, *task.Progress.ResumeAt)
		task.activeRest = nil
		task.Message = ""
	}
	if task.Progress.ResumeAt != nil && now.Before(*task.Progress.ResumeAt) {
		if !task.isFilling() {
			return false
		}
		return task.Progress.advanceFill(task.currentRestTemplate(), now)
	}
	ready, done := task.Progress.advance(config, task.TaskType, now)
	if done {
		task.Status = "completed"
		return false
	}
	if !ready && task.Progress.ResumeAt != nil && localBagRestDuration(config, task.Progress.Reason) > 0 {
		return task.Progress.advanceFill(task.restTemplate, now)
	}
	return ready
}

func (s *server) prepareLiveLotteryTask(w http.ResponseWriter, r *http.Request, input map[string]any, owner, id int64) {
	activity, validActivity := collectedRoomID(input["activityId"])
	webRID, validWebRoom := collectedRoomID(input["webRid"])
	roomID, validRoom := collectedRoomID(input["roomId"])
	expires, validExpiry := readID(input["endTime"])
	if !validActivity || !validWebRoom || !validRoom || !validExpiry {
		write(w, response{Code: 400, Message: "活动编号或房间资料无效"})
		return
	}
	var diamondCost int64
	if value := input["spendDiamonds"]; value != nil {
		var ok bool
		diamondCost, ok = readID(value)
		if !ok || diamondCost != 1 {
			write(w, response{Code: 400, Message: "活动登记只接受明确的 1 钻消耗"})
			return
		}
	}
	var preparationHash []byte
	if value := input["preparationKey"]; value != nil {
		key, valid := value.(string)
		payload, err := json.Marshal(input)
		if !valid || key == "" || !historyText(key, 96) || err != nil {
			write(w, response{Code: 400, Message: "活动登记凭据无效"})
			return
		}
		digest := sha256.Sum256(payload)
		preparationHash = digest[:]
	}
	ctx := r.Context()
	task, err := s.changeLiveLotteryTask(ctx, owner, id, func(tx pgx.Tx, task *liveLotteryTask, config map[string]any, now time.Time) error {
		if task.Status == "prepared" && len(preparationHash) != 0 {
			var samePreparation bool
			err := tx.QueryRow(ctx, `select exists(select 1 from live_lottery_attempts
				where user_id=$1 and window_id=$2 and task_id=$3 and task_type=$4 and activity_id=$5
				and status='prepared' and preparation_hash=$6)`,
				owner, task.WindowID, id, task.currentActivityKind(), activity, preparationHash).Scan(&samePreparation)
			if err != nil {
				return err
			}
			if samePreparation {
				// Acknowledge the previous write even after expiry. The browser checks the deadline before clicking.
				return errLiveReceiptAlreadyStored
			}
		}
		if task.Status != "waiting" || task.scheduleEnded(now) {
			return pgx.ErrNoRows
		}
		if !task.matchesPhase(input) || !task.matchesTemplateRevision(input) {
			return errLiveLotteryTemplateChanged
		}
		if match := task.matchAssignment; match != nil {
			if !match.Accepted || match.Settled || input["assignmentKey"] != match.Key || match.ActivityID != activity ||
				match.WebRID != webRID || match.RoomID != roomID || match.EndTime != expires {
				return errLiveLotteryTemplateChanged
			}
			if task.isFilling() {
				if !task.Progress.advanceCurrentFill(task.currentRestTemplate(), now) {
					return nil
				}
			} else if !task.advanceCurrentTemplate(config, now) || !task.matchesPhase(input) {
				return nil
			}
		} else {
			if input["assignmentKey"] != nil {
				return errLiveLotteryTemplateChanged
			}
			ready, err := task.advance(config, now)
			if err != nil {
				return err
			}
			if !ready || !task.matchesPhase(input) || !task.matchesTemplateRevision(input) {
				return nil
			}
		}
		if expires <= now.Unix() {
			return pgx.ErrNoRows
		}
		actualKind := task.effectiveKind()
		effective, err := task.effectiveConfig(config)
		if err != nil {
			return err
		}
		lotteryType := 3
		scope := task.lotteryRequestScope(effective)
		if actualKind == "lottery" {
			if input["fansClubLottery"] == true {
				lotteryType = fansClubLotteryType
			}
			if (scope == "fansClubOnly" && lotteryType != fansClubLotteryType) ||
				((scope == "freeOnly" || scope == "") && lotteryType == fansClubLotteryType) {
				if task.Progress != nil && resolveBagPlan(effective).Scope == "all" {
					return errLiveLotteryTemplateChanged
				}
				return pgx.ErrNoRows
			}
		}
		var storedSubtype string
		if err := tx.QueryRow(ctx, `select coalesce(red_bag->>'redBagSubType','') from collected_bag_rooms
			where user_id=$1 and kind=$6 and activity_id=$2 and web_rid=$3 and room_id=$4 and end_time=$5
			and ((kind='lottery' and lottery_type=$7) or (kind='redBag' and red_bag->>'type' in ('1','2')))`,
			owner, activity, webRID, roomID, expires, actualKind, lotteryType).Scan(&storedSubtype); err != nil {
			return err
		}
		canSpend := actualKind == "lottery" && lotteryType == fansClubLotteryType
		if actualKind == "redBag" {
			requestedSubtype, _ := input["redBagSubType"].(string)
			panel, hasPanel := input["redBagPanel"]
			canSpend = redBagGiftRequired(storedSubtype)
			if requestedSubtype == "" && (canSpend || hasPanel) {
				return pgx.ErrNoRows
			}
			if requestedSubtype != "" {
				allowed := redBagTemplateSubtypes(effective)
				requestedOrdinary := requestedSubtype == "common_diamond" || requestedSubtype == "common_gift"
				canReclassify := storedSubtype == "like_diamond" || storedSubtype == "common_diamond" || storedSubtype == "common_gift"
				reclassified := canReclassify && requestedOrdinary &&
					diamondCost == 0 && hasPanel && slices.Contains(allowed, storedSubtype)
				if !slices.Contains(allowed, requestedSubtype) || (requestedSubtype != storedSubtype && !reclassified) {
					return pgx.ErrNoRows
				}
				if hasPanel && !redBagPanelMatchesTemplate(effective, requestedSubtype, panel) {
					return pgx.ErrNoRows
				}
			}
		}
		if diamondCost > 0 {
			if !canSpend || task.Progress == nil {
				return pgx.ErrNoRows
			}
			total, round := task.Progress.spendBudget(actualKind, task.isFilling())
			if liveActivitySpendLimit(effective, actualKind, *total, *round) != "" {
				return pgx.ErrNoRows
			}
			*total += diamondCost
			*round += diamondCost
		}
		if task.BatchID != nil || task.ScheduleDeadline != nil {
			if _, ok := templateMatchCriteria(effective, scope); !ok {
				return pgx.ErrNoRows
			}
		}
		if err := reserveLiveLotteryRoom(ctx, tx, owner, task.WindowID, now.Unix(), templateRoomAccountLimit(effective), webRID, activity, actualKind); err != nil {
			return err
		}
		inserted, err := tx.Exec(ctx, `insert into live_lottery_attempts(task_id,user_id,window_id,task_type,activity_id,web_rid,room_id,end_time,status,updated_at,window_name,group_name,authorized_diamond_cost,preparation_hash)
			select $1,w.user_id,w.id,$4,$5,$6,$7,$8,'prepared',$9,w.name,g.name,$10,$11
			from browser_windows w join browser_groups g on g.id=w.group_id and g.user_id=w.user_id
			where w.user_id=$2 and w.id=$3`, id, owner, task.WindowID, actualKind, activity, webRID, roomID, expires, now, diamondCost, preparationHash)
		if err != nil {
			return err
		}
		if inserted.RowsAffected() != 1 {
			return pgx.ErrNoRows
		}
		task.Status, task.Message = "prepared", ""
		task.ActivityID, task.WebRID, task.RoomID, task.EndTime = &activity, &webRID, &roomID, &expires
		task.ActivityKind = &actualKind
		return nil
	})
	if errors.Is(err, errLiveReceiptAlreadyStored) {
		err = nil
	}
	var unique *pgconn.PgError
	if errors.Is(err, errLiveLotteryDuplicate) || (errors.As(err, &unique) && unique.Code == "23505") {
		write(w, response{Code: 409, Message: "此账号窗口已有该活动的执行记录", Data: map[string]bool{"duplicate": true}})
		return
	}
	if errors.Is(err, errLiveLotteryRoomFull) {
		write(w, response{Code: 409, Message: errLiveLotteryRoomFull.Error(), Data: map[string]bool{"roomFull": true}})
		return
	}
	if errors.Is(err, errLiveLotteryTemplateChanged) {
		write(w, response{Code: 409, Message: err.Error(), Data: map[string]bool{"templateChanged": true}})
		return
	}
	if err == nil && task.Status != "prepared" {
		write(w, response{Code: 409, Message: "直播任务正在休息或已完成", Data: task})
		return
	}
	writeLiveLotteryUpdate(w, r, task, err)
}

func (s *server) changeLiveLotteryTask(ctx context.Context, owner, id int64, change func(pgx.Tx, *liveLotteryTask, map[string]any, time.Time) error) (liveLotteryTask, error) {
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return liveLotteryTask{}, err
	}
	defer tx.Rollback(ctx)
	task, err := lockLiveLotteryTask(ctx, tx, owner, id)
	if err != nil {
		return task, err
	}
	var config map[string]any
	if task.Progress != nil {
		config, err = decodeLocalBagConfig(task.configSnapshot)
		if err != nil {
			return task, err
		}
	}
	now := time.Now().UTC()
	if err := change(tx, &task, config, now); err != nil {
		return task, err
	}
	if err := saveLiveLotteryTask(ctx, tx, owner, task, now); err != nil {
		return task, err
	}
	task.Joined = task.JoinedAt != nil
	task.RestTaskType = ""
	if task.restTemplate != nil {
		if rest, err := decodeLocalBagConfig(task.restTemplate.Config); err == nil {
			task.RestTaskType = taskTypeValue(rest)
		}
	}
	return task, tx.Commit(ctx)
}

func lockLiveLotteryTask(ctx context.Context, tx pgx.Tx, owner, id int64) (liveLotteryTask, error) {
	var snapshot json.RawMessage
	var rest, activeRest *localBagRestTemplate
	var pending []liveLotteryTemplateChange
	var assignment *liveRoomAssignment
	task, err := scanLiveLotteryTask(tx.QueryRow(ctx, `select `+liveLotteryColumns+`,config,rest_template,active_rest_template,pending_template_sync,match_assignment
		from live_lottery_tasks where user_id=$1 and id=$2 for update`, owner, id), &snapshot, &rest, &activeRest, &pending, &assignment)
	task.configSnapshot, task.restTemplate, task.activeRest, task.pendingSync = snapshot, rest, activeRest, pending
	task.matchAssignment = assignment
	return task, err
}

func saveLiveLotteryTask(ctx context.Context, tx pgx.Tx, owner int64, task liveLotteryTask, now time.Time) error {
	if task.Status != "waiting" && task.Status != "prepared" && task.Status != "joined" {
		task.matchAssignment = nil
	}
	_, err := tx.Exec(ctx, `update live_lottery_tasks set status=$3, activity_id=$4, web_rid=$5,room_id=$6,end_time=$7,
		joined_at=$8,message=$9,progress=$10,updated_at=$11,active_activity_kind=$12,template_id=$13,config=$14,
		rest_template=$15,active_rest_template=$16,pending_template_sync=$17,task_type=$18,match_assignment=$19 where user_id=$1 and id=$2`,
		owner, task.ID, task.Status, task.ActivityID, task.WebRID, task.RoomID, task.EndTime, task.JoinedAt, task.Message,
		task.Progress, now, task.ActivityKind, task.TemplateID, task.configSnapshot, task.restTemplate, task.activeRest, task.pendingSync, task.TaskType, task.matchAssignment)
	return err
}

func updateLiveLotteryAttempt(ctx context.Context, tx pgx.Tx, task *liveLotteryTask, now time.Time, prize *liveLotteryPrize, receiptHash []byte) error {
	if task.ActivityID == nil {
		return nil
	}
	var kind, quantity, giftUnit any
	if prize != nil {
		kind, quantity, giftUnit = prize.Kind, prize.Quantity, prize.GiftUnit
	}
	result, err := tx.Exec(ctx, `update live_lottery_attempts set status=$3, joined_at=$4, updated_at=$5,
		confirmed_diamond_cost=case when $3='joined' then authorized_diamond_cost else confirmed_diamond_cost end,
		prize_kind=coalesce($6,prize_kind),prize_quantity=coalesce($7,prize_quantity),gift_unit_diamond=coalesce($8,gift_unit_diamond),
		joined_receipt_hash=case when $3='joined' then $10 else joined_receipt_hash end,
		settled_receipt_hash=case when $3 in ('won','lost','unconfirmed') then $10 else settled_receipt_hash end
		where task_id=$1 and activity_id=$2 and task_type=$9`,
		task.ID, *task.ActivityID, task.Status, task.JoinedAt, now, kind, quantity, giftUnit, task.currentActivityKind(), receiptHash)
	if err == nil && result.RowsAffected() != 1 {
		err = errors.New("live lottery task is missing its registered activity")
	}
	return err
}

func writeLiveLotteryUpdate(w http.ResponseWriter, r *http.Request, task liveLotteryTask, err error) {
	switch {
	case errors.Is(err, pgx.ErrNoRows):
		write(w, response{Code: 409, Message: "直播任务已停止、状态已变更或活动已失效"})
	case err != nil:
		serverError(w, err)
	default:
		write(w, response{Code: 200, Data: task})
	}
}
