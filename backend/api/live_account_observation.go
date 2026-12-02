package main

import (
	"context"
	"errors"
	"fmt"
	"log"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
)

const accountCaptchaAlert = "captcha"
const accountOfflineAlert = "offline"

type liveAccountObservationResult struct {
	FirstOffline bool   `json:"firstOffline"`
	StopAction   string `json:"stopAction,omitempty"`
}

func (s *server) recordLiveAccountObservation(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	id, validID := readID(input["id"])
	at, validAt := readID(input["observedAt"])
	status, _ := input["status"].(string)
	if !validID || !validAt || at > time.Now().Add(5*time.Minute).UnixMicro() ||
		(status != "online" && status != "offline") {
		write(w, response{Code: 400, Message: "账号状态观察无效"})
		return
	}
	ctx := r.Context()
	user := currentUser(r)
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	task, err := lockLiveLotteryTask(ctx, tx, user.UserID, id)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 409, Message: "直播任务已结束或状态已变更"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	var seen int64
	var offlineSince *int64
	if err := tx.QueryRow(ctx, `select account_profile_observed_at,account_offline_since
		from live_lottery_tasks where id=$1`, id).Scan(&seen, &offlineSince); err != nil {
		serverError(w, err)
		return
	}
	if task.Status == "failed" && task.OfflineAction != "" && status == "offline" && offlineSince != nil && *offlineSince == at {
		writeLiveAccountObservation(w, input, liveAccountObservationResult{FirstOffline: true, StopAction: task.OfflineAction})
		return
	}
	now := time.Now().UTC()
	if task.scheduleEnded(now) || (task.Status != "waiting" && task.Status != "prepared" && task.Status != "joined") {
		write(w, response{Code: 409, Message: "直播任务已结束或状态已变更"})
		return
	}
	fresh := at > seen
	result := liveAccountObservationResult{}
	if fresh {
		if status == "online" {
			offlineSince = nil
		} else if offlineSince == nil {
			offlineSince = &at
			result.StopAction, err = applyLiveAccountOffline(ctx, tx, user, &task, now)
			if err != nil {
				serverError(w, err)
				return
			}
		}
		if _, err := tx.Exec(ctx, `update live_lottery_tasks set account_profile_observed_at=$2,account_offline_since=$3,
			account_offline_stop_action=$4 where id=$1`, id, at, offlineSince, result.StopAction); err != nil {
			serverError(w, err)
			return
		}
		seen = at
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	result.FirstOffline = status == "offline" && at == seen && offlineSince != nil && *offlineSince == at
	if result.FirstOffline && fresh {
		s.tagExceptionWindowBestEffort(ctx, user.UserName, task.WindowID, exceptionTagOffline)
		go s.notifyFeishuAccountAlert(user, task.WindowID, accountOfflineAlert, time.UnixMicro(at))
	}
	writeLiveAccountObservation(w, input, result)
}

func writeLiveAccountObservation(w http.ResponseWriter, input map[string]any, result liveAccountObservationResult) {
	if input["includeStopAction"] == true {
		write(w, response{Code: 200, Data: result})
		return
	}
	write(w, response{Code: 200, Data: result.FirstOffline})
}

func applyLiveAccountOffline(ctx context.Context, tx pgx.Tx, user localUser, task *liveLotteryTask, now time.Time) (string, error) {
	mode, err := readLiveExceptionAction(ctx, tx, user.UserName, "offlineAction")
	if err != nil || mode == "ignore" {
		return "", err
	}
	if task.Status == "prepared" || task.Status == "joined" {
		if err := task.abandonLiveAttempt(ctx, tx, now); err != nil {
			return "", err
		}
	}
	if mode == "stop" {
		task.Message = "直播间账号已掉线，已停止任务并保留窗口"
	} else {
		mode = "stop-close"
		task.Message = "直播间账号已掉线，已停止任务并关闭窗口"
	}
	task.Status = "failed"
	task.clearActivity()
	task.activeRest, task.pendingSync = nil, nil
	task.finishRest(now)
	if err := saveLiveLotteryTask(ctx, tx, user.UserID, *task, now); err != nil {
		return "", err
	}
	return mode, nil
}

func (s *server) notifyFeishuAccountAlert(user localUser, windowID int64, kind string, at time.Time) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	settings, err := s.readNotificationSettings(ctx, user.UserName)
	if err != nil {
		return
	}
	var title, status string
	switch kind {
	case accountCaptchaAlert:
		if !settings.NotifyCaptcha {
			return
		}
		title, status = "窗口验证码提醒", "检测到验证码，需要人工处理"
	case accountOfflineAlert:
		if !settings.NotifyOffline {
			return
		}
		title, status = "账号掉线提醒", "账号登录态可能失效，请检查"
	case exceptionTagMuted:
		if !settings.NotifyMuted {
			return
		}
		title, status = "账号禁言提醒", "账号已禁言"
	case exceptionTagMissingLottery:
		if !settings.NotifyMissingLottery {
			return
		}
		title, status = "看不到福袋提醒", "直播间看不到福袋图标，请检查账号或窗口"
	case liveLotteryInsufficientBalance:
		if !settings.NotifyInsufficientBalance {
			return
		}
		title, status = "钻石余额不足提醒", "参与付费福袋/红包时钻石余额不足，请及时充值"
	default:
		return
	}
	address, valid := readFeishuWebhook(settings.FeishuWebhook)
	if !valid || address == "" {
		return
	}
	var window, group string
	err = s.db.QueryRow(ctx, `select b.name,g.name from browser_windows b
		join browser_groups g on g.user_id=b.user_id and g.id=b.group_id
		where b.user_id=$1 and b.id=$2`, user.UserID, windowID).Scan(&window, &group)
	if err != nil && !errors.Is(err, pgx.ErrNoRows) {
		return
	}
	if group == "" {
		group = "-"
	}
	windowLabel := fmt.Sprintf("编号 %d", windowID)
	if window != "" {
		windowLabel = fmt.Sprintf("%s（%s）", feishuTextLiteral.Replace(window), windowLabel)
	}
	message := fmt.Sprintf("%s\n发生时间：%s\n窗口：%s\n分组：%s\n状态：%s",
		title, at.In(beijingZone).Format("2006/1/2 15:04:05"), windowLabel, feishuTextLiteral.Replace(group), status)
	if !postFeishuText(ctx, feishuHTTPClient, address, message) {
		log.Printf("Feishu account alert failed for window %d (%s)", windowID, kind)
	}
}
