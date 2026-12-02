package main

import (
	"crypto/sha256"
	"encoding/json"
	"errors"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
)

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
	if status != "next" && status != "assigned" && status != "joined" && status != "lost" && status != "won" && status != "unconfirmed" &&
		status != "failed" && status != "verification" && status != liveLotteryMissingLottery &&
		status != liveLotteryInsufficientBalance && status != liveLotteryBrowserStartError && status != liveLotteryAccountMuted {
		write(w, response{Code: 400, Message: "直播任务状态无效"})
		return
	}
	if status == liveLotteryAccountMuted {
		days, valid := optionalBagRangeNumber(input["mutedDays"])
		if !valid || days == 0 {
			write(w, response{Code: 400, Message: "禁言时长无效"})
			return
		}
	}
	var browserFailures int64
	if status == liveLotteryBrowserStartError {
		var valid bool
		browserFailures, valid = readID(input["browserStartFailureCount"])
		if !valid || message == "" {
			write(w, response{Code: 400, Message: "浏览器启动失败报告无效"})
			return
		}
	}
	receiptSource, validReceiptSource := liveReceiptSource(input, status)
	if !validReceiptSource {
		write(w, response{Code: 400, Message: "活动回执来源无效"})
		return
	}
	platformReceiptHash, validPlatformReceipt := livePlatformReceiptHash(input, status, receiptSource)
	if !validPlatformReceipt {
		write(w, response{Code: 400, Message: "活动平台回执无效"})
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
	var appliedMute bool
	task, err := s.changeLiveLotteryTask(r.Context(), owner, id, func(tx pgx.Tx, task *liveLotteryTask, config map[string]any, now time.Time) error {
		if len(receiptHash) != 0 && (status != "joined" || task.Status == "joined") {
			var stored bool
			err := tx.QueryRow(r.Context(), `select exists(select 1 from live_lottery_attempts
				where user_id=$1 and window_id=$2 and task_id=$3 and activity_id=$4 and task_type=$7 and status=$5
				and case when $5='joined' then joined_receipt_hash else settled_receipt_hash end=$6)`,
				owner, task.WindowID, id, activity, status, receiptHash, task.currentActivityKind()).Scan(&stored)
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
		if receiptSource == "platform" && !task.matchesReceiptActivity(input) {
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
		if status == liveLotteryMissingLottery {
			if !task.matchesPhase(input) || !task.matchesTemplateRevision(input) {
				return pgx.ErrNoRows
			}
			return applyLiveMissingLottery(r.Context(), tx, who(r), task, activity, now)
		}
		if status == liveLotteryInsufficientBalance {
			return applyLiveLotteryInsufficientBalance(r.Context(), tx, who(r), task, input, now)
		}
		if status == liveLotteryAccountMuted {
			if task.Status == "failed" && (task.Message == liveAccountMutedStop || task.Message == liveAccountMutedClose) {
				task.CloseBrowser = task.Message == liveAccountMutedClose
				return nil
			}
			if task.Status != "waiting" {
				return pgx.ErrNoRows
			}
			mode, err := readLiveExceptionAction(r.Context(), tx, who(r), "mutedAccountAction")
			if err != nil || mode == "ignore" {
				return err
			}
			task.stopForMutedAccount(now, mode == "stop")
			appliedMute = true
			return nil
		}
		if status == liveLotteryBrowserStartError {
			if task.Status == "failed" && task.Message == liveLotteryBrowserStartFailure+message {
				task.CloseBrowser = true
				return nil
			}
			if task.Status != "waiting" || !task.matchesPhase(input) || !task.matchesTemplateRevision(input) {
				return pgx.ErrNoRows
			}
			var retryEnabled bool
			if task.ScheduleDeadline == nil {
				retryEnabled = true
				err := tx.QueryRow(r.Context(), `select (value->'retryOnStartBrowserError') is distinct from 'false'::jsonb
					from diagnostics where username=$1`, who(r)).Scan(&retryEnabled)
				if err != nil && !errors.Is(err, pgx.ErrNoRows) {
					return err
				}
			}
			task.handleBrowserStartError(now, message, browserFailures, retryEnabled)
			return nil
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
		if err := updateLiveLotteryAttempt(r.Context(), tx, task, now, prize, receiptHash, platformReceiptHash, receiptSource); err != nil {
			return err
		}
		if status == "won" {
			notice, err := recordLiveLotteryWin(r.Context(), tx, owner, task, now, prize, receiptSource)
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
	if err == nil && status == "verification" {
		s.tagExceptionWindowBestEffort(r.Context(), who(r), task.WindowID, exceptionTagCaptcha)
		if task.Status == "failed" {
			go s.notifyFeishuAccountAlert(currentUser(r), task.WindowID, accountCaptchaAlert, time.Now())
		}
	}
	if err == nil && status == liveLotteryMissingLottery {
		s.tagExceptionWindowBestEffort(r.Context(), who(r), task.WindowID, exceptionTagMissingLottery)
		if task.Status == "failed" {
			go s.notifyFeishuAccountAlert(currentUser(r), task.WindowID, exceptionTagMissingLottery, time.Now())
		}
	}
	if err == nil && status == liveLotteryInsufficientBalance && task.Status == "failed" {
		s.tagExceptionWindowBestEffort(r.Context(), who(r), task.WindowID, exceptionTagInsufficientBalance)
		go s.notifyFeishuAccountAlert(currentUser(r), task.WindowID, liveLotteryInsufficientBalance, time.Now())
	}
	if err == nil && appliedMute {
		s.tagExceptionWindowBestEffort(r.Context(), who(r), task.WindowID, exceptionTagMuted)
		go s.notifyFeishuAccountAlert(currentUser(r), task.WindowID, exceptionTagMuted, time.Now())
	}
	writeLiveLotteryUpdate(w, r, task, err)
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
