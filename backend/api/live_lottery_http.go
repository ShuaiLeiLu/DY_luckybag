package main

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
)

func (s *server) startLiveLotteryTask(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	if input["mode"] != liveLotteryMode && input["mode"] != liveRedBagMode {
		write(w, response{Code: http.StatusBadRequest, Message: "请指定有效的直播任务模式"})
		return
	}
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
	accounts := []liveTaskAccount{{WindowID: windowID, TemplateID: templateID}}
	tasks, err := s.createLiveLotteryRun(r.Context(), currentUser(r), tokenDigest(bearer(r)), accounts, kind, kind == "redBag" || input["continuous"] == true, false)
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

func (s *server) stopLiveLotteryTask(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	if input["mode"] != liveLotteryMode && input["mode"] != liveRedBagMode {
		write(w, response{Code: http.StatusBadRequest, Message: "请指定有效的直播任务模式"})
		return
	}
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
			if err := updateLiveLotteryAttempt(r.Context(), tx, task, now, nil, nil, nil, ""); err != nil {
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

type liveLotteryUpdateInput struct {
	raw                 map[string]any
	id                  int64
	status              string
	message             string
	activity            string
	browserFailures     int64
	receiptSource       string
	platformReceiptHash []byte
	receiptHash         []byte
	prize               *liveLotteryPrize
	observedJoin        time.Time
}

func parseLiveLotteryUpdate(input map[string]any) (liveLotteryUpdateInput, string) {
	id, validID := readID(input["id"])
	status, _ := input["status"].(string)
	message, _ := input["message"].(string)
	if !validID || (message != "" && !historyText(message, 240)) {
		return liveLotteryUpdateInput{}, "直播任务状态无效"
	}
	if status == "prepared" {
		return liveLotteryUpdateInput{raw: input, id: id, status: status, message: message}, ""
	}
	if status != "next" && status != "assigned" && status != "joined" && status != "lost" && status != "won" && status != "unconfirmed" &&
		status != "failed" && status != "verification" && status != liveLotteryMissingLottery &&
		status != liveLotteryInsufficientBalance && status != liveLotteryBrowserStartError && status != liveLotteryAccountMuted {
		return liveLotteryUpdateInput{}, "直播任务状态无效"
	}
	if status == liveLotteryAccountMuted {
		days, valid := optionalBagRangeNumber(input["mutedDays"])
		if !valid || days == 0 {
			return liveLotteryUpdateInput{}, "禁言时长无效"
		}
	}
	var browserFailures int64
	if status == liveLotteryBrowserStartError {
		var valid bool
		browserFailures, valid = readID(input["browserStartFailureCount"])
		if !valid || message == "" {
			return liveLotteryUpdateInput{}, "浏览器启动失败报告无效"
		}
	}
	receiptSource, validReceiptSource := liveReceiptSource(input, status)
	if !validReceiptSource {
		return liveLotteryUpdateInput{}, "活动回执来源无效"
	}
	platformReceiptHash, validPlatformReceipt := livePlatformReceiptHash(input, status, receiptSource)
	if !validPlatformReceipt {
		return liveLotteryUpdateInput{}, "活动平台回执无效"
	}
	prize, validPrize := readLiveLotteryPrize(input["prize"])
	if !validPrize || (prize != nil && status != "won") {
		return liveLotteryUpdateInput{}, "活动中奖明细无效"
	}
	activity, _ := input["activityId"].(string)
	var observedJoin time.Time
	if value := input["joinedObservedAt"]; value != nil {
		stamp, valid := readID(value)
		if !valid || status != "joined" || input["retryReceipt"] != true {
			return liveLotteryUpdateInput{}, "参与确认时间无效"
		}
		observedJoin = time.UnixMilli(stamp).UTC()
	}
	var receiptHash []byte
	if input["retryReceipt"] == true && (status == "joined" || status == "won" || status == "lost" || status == "unconfirmed") {
		data, err := json.Marshal(input)
		if err != nil {
			return liveLotteryUpdateInput{}, "活动回执无效"
		}
		digest := sha256.Sum256(data)
		receiptHash = digest[:]
	}
	return liveLotteryUpdateInput{
		raw:                 input,
		id:                  id,
		status:              status,
		message:             message,
		activity:            activity,
		browserFailures:     browserFailures,
		receiptSource:       receiptSource,
		platformReceiptHash: platformReceiptHash,
		receiptHash:         receiptHash,
		prize:               prize,
		observedJoin:        observedJoin,
	}, ""
}

func (s *server) updateLiveLotteryTask(w http.ResponseWriter, r *http.Request) {
	req, errMsg := parseLiveLotteryUpdate(body(r))
	if errMsg != "" {
		write(w, response{Code: 400, Message: errMsg})
		return
	}
	owner := currentUser(r).UserID
	if req.status == "prepared" {
		s.prepareLiveLotteryTask(w, r, req.raw, owner, req.id)
		return
	}
	var winNotice *feishuWinNotification
	var appliedMute bool
	task, err := s.changeLiveLotteryTask(r.Context(), owner, req.id, func(tx pgx.Tx, task *liveLotteryTask, config map[string]any, now time.Time) error {
		if len(req.receiptHash) != 0 && (req.status != "joined" || task.Status == "joined") {
			var stored bool
			err := tx.QueryRow(r.Context(), `select exists(select 1 from live_lottery_attempts
				where user_id=$1 and window_id=$2 and task_id=$3 and activity_id=$4 and task_type=$7 and status=$5
				and case when $5='joined' then joined_receipt_hash else settled_receipt_hash end=$6)`,
				owner, task.WindowID, req.id, req.activity, req.status, req.receiptHash, task.currentActivityKind()).Scan(&stored)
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
		if req.receiptSource == "platform" && !task.matchesReceiptActivity(req.raw) {
			return pgx.ErrNoRows
		}
		handled, muted, err := applyLiveLotteryControlUpdate(r.Context(), tx, who(r), task, config, req, now)
		if handled || err != nil {
			appliedMute = muted
			return err
		}
		notice, err := applyLiveLotteryAttemptUpdate(r.Context(), tx, owner, task, config, req, now)
		winNotice = notice
		return err
	})
	if errors.Is(err, errLiveReceiptAlreadyStored) {
		err = nil
	}
	if err == nil {
		s.dispatchLiveLotteryUpdateAlerts(r.Context(), currentUser(r), task, req.status, winNotice, appliedMute)
	}
	writeLiveLotteryUpdate(w, r, task, err)
}

func applyLiveLotteryControlUpdate(ctx context.Context, tx pgx.Tx, username string, task *liveLotteryTask, config map[string]any, req liveLotteryUpdateInput, now time.Time) (handled, appliedMute bool, err error) {
	switch req.status {
	case "assigned":
		assignment := task.matchAssignment
		if task.Status != "waiting" || assignment == nil || assignment.Settled || req.raw["assignmentKey"] != assignment.Key ||
			assignment.EndTime <= now.Unix() || !task.matchesPhase(req.raw) || !task.matchesTemplateRevision(req.raw) {
			return true, false, pgx.ErrNoRows
		}
		assignment.Accepted = true
		task.Message = ""
		if task.Progress != nil {
			task.Progress.MatchMessage = ""
		}
		return true, false, nil
	case "next":
		if task.Status != "waiting" {
			return true, false, pgx.ErrNoRows
		}
		if assignment := task.matchAssignment; assignment != nil && !assignment.Settled {
			if req.message != "" && assignment.Accepted && req.raw["assignmentKey"] == assignment.Key {
				task.Message = req.message
			}
			task.matchAssignment = nil
		}
		_, err = task.advance(config, now)
		return true, false, err
	case "verification":
		if !task.matchesPhase(req.raw) || !task.matchesTemplateRevision(req.raw) {
			return true, false, pgx.ErrNoRows
		}
		return true, false, applyLiveVerification(ctx, tx, username, task, req.activity, now)
	case liveLotteryMissingLottery:
		if !task.matchesPhase(req.raw) || !task.matchesTemplateRevision(req.raw) {
			return true, false, pgx.ErrNoRows
		}
		return true, false, applyLiveMissingLottery(ctx, tx, username, task, req.activity, now)
	case liveLotteryInsufficientBalance:
		return true, false, applyLiveLotteryInsufficientBalance(ctx, tx, username, task, req.raw, now)
	case liveLotteryAccountMuted:
		if task.Status == "failed" && (task.Message == liveAccountMutedStop || task.Message == liveAccountMutedClose) {
			task.CloseBrowser = task.Message == liveAccountMutedClose
			return true, false, nil
		}
		if task.Status != "waiting" {
			return true, false, pgx.ErrNoRows
		}
		mode, modeErr := readLiveExceptionAction(ctx, tx, username, "mutedAccountAction")
		if modeErr != nil || mode == "ignore" {
			return true, false, modeErr
		}
		task.stopForMutedAccount(now, mode == "stop")
		return true, true, nil
	case liveLotteryBrowserStartError:
		if task.Status == "failed" && task.Message == liveLotteryBrowserStartFailure+req.message {
			task.CloseBrowser = true
			return true, false, nil
		}
		if task.Status != "waiting" || !task.matchesPhase(req.raw) || !task.matchesTemplateRevision(req.raw) {
			return true, false, pgx.ErrNoRows
		}
		var retryEnabled bool
		if task.ScheduleDeadline == nil {
			retryEnabled = true
			queryErr := tx.QueryRow(ctx, `select (value->'retryOnStartBrowserError') is distinct from 'false'::jsonb
				from diagnostics where username=$1`, username).Scan(&retryEnabled)
			if queryErr != nil && !errors.Is(queryErr, pgx.ErrNoRows) {
				return true, false, queryErr
			}
		}
		task.handleBrowserStartError(now, req.message, req.browserFailures, retryEnabled)
		return true, false, nil
	default:
		return false, false, nil
	}
}

func applyLiveLotteryAttemptUpdate(ctx context.Context, tx pgx.Tx, owner int64, task *liveLotteryTask, config map[string]any, req liveLotteryUpdateInput, now time.Time) (*feishuWinNotification, error) {
	status, message, prize := req.status, req.message, req.prize
	if task.isFilling() && !task.finishesAssignedRest() && !now.Before(*task.Progress.ResumeAt) && (status == "won" || status == "lost") {
		status, message, prize = "unconfirmed", "临时模板时段已结束", nil
	}
	joinedAt := now
	if !req.observedJoin.IsZero() {
		joinedAt = req.observedJoin
		if err := verifyLiveParticipationTime(ctx, tx, task, req.raw, joinedAt, now); err != nil {
			return nil, err
		}
	}
	if !task.matchesPhase(req.raw) || (status == "failed" && !task.matchesTemplateRevision(req.raw)) || !task.canUpdate(status, req.activity, joinedAt, now) ||
		(prize != nil && !prize.validForTask(task.currentActivityKind())) {
		return nil, pgx.ErrNoRows
	}
	task.Status, task.Message = status, message
	if status == "failed" && task.isFilling() {
		task.Status = "waiting"
		task.Progress.Fill.BlockedAt = &now
		return nil, nil
	}
	if status == "failed" {
		task.pendingSync = nil
	}
	if status == "joined" {
		task.JoinedAt = &joinedAt
	}
	if err := updateLiveLotteryAttempt(ctx, tx, task, now, prize, req.receiptHash, req.platformReceiptHash, req.receiptSource); err != nil {
		return nil, err
	}
	var winNotice *feishuWinNotification
	if status == "won" {
		notice, err := recordLiveLotteryWin(ctx, tx, owner, task, now, prize, req.receiptSource)
		if err != nil {
			return nil, err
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
				return nil, err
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
				return winNotice, nil
			}
			_, err = task.advance(config, now)
			return winNotice, err
		case "unconfirmed":
			task.matchAssignment = nil
			task.Progress.settle(task.TaskType, status)
			task.releaseActivity()
			_, err := task.advance(config, now)
			return winNotice, err
		}
	}
	return winNotice, nil
}

func (s *server) dispatchLiveLotteryUpdateAlerts(ctx context.Context, user localUser, task liveLotteryTask, status string, winNotice *feishuWinNotification, appliedMute bool) {
	if winNotice != nil {
		go s.notifyFeishuWin(user.UserName, *winNotice)
	}
	if status == "verification" {
		s.tagExceptionWindowBestEffort(ctx, user.UserName, task.WindowID, exceptionTagCaptcha)
		if task.Status == "failed" {
			go s.notifyFeishuAccountAlert(user, task.WindowID, accountCaptchaAlert, time.Now())
		}
	}
	if status == liveLotteryMissingLottery {
		s.tagExceptionWindowBestEffort(ctx, user.UserName, task.WindowID, exceptionTagMissingLottery)
		if task.Status == "failed" {
			go s.notifyFeishuAccountAlert(user, task.WindowID, exceptionTagMissingLottery, time.Now())
		}
	}
	if status == liveLotteryInsufficientBalance && task.Status == "failed" {
		s.tagExceptionWindowBestEffort(ctx, user.UserName, task.WindowID, exceptionTagInsufficientBalance)
		go s.notifyFeishuAccountAlert(user, task.WindowID, liveLotteryInsufficientBalance, time.Now())
	}
	if appliedMute {
		s.tagExceptionWindowBestEffort(ctx, user.UserName, task.WindowID, exceptionTagMuted)
		go s.notifyFeishuAccountAlert(user, task.WindowID, exceptionTagMuted, time.Now())
	}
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
