package main

import (
	"context"
	"errors"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
)

const notificationSettingsKey = "notification_settings"
const scheduleStartNotificationSetting = `(case when jsonb_typeof(value->'notifyOnScheduleStart')='boolean'
	then value->'notifyOnScheduleStart'='true'::jsonb else coalesce(value->'enabled'='true'::jsonb,false) end)`
const scheduleEndNotificationSetting = `(case when jsonb_typeof(value->'notifyOnScheduleEnd')='boolean'
	then value->'notifyOnScheduleEnd'='true'::jsonb else coalesce(value->'enabled'='true'::jsonb,false) end)`
const scheduleStatisticsNotificationSetting = `coalesce(value->'notifyOnScheduleEndStatistics'='true'::jsonb,false)`

type notificationSettings struct {
	Win                       bool   `json:"playWinSound"`
	Error                     bool   `json:"playErrorSound"`
	FeishuWebhook             string `json:"feishuWebhook,omitempty"`
	NotifyLottery             bool   `json:"notifyLotteryWin,omitempty"`
	NotifyRedBag              bool   `json:"notifyRedBagWin,omitempty"`
	NotifyCaptcha             bool   `json:"notifyOnCaptcha,omitempty"`
	NotifyOffline             bool   `json:"notifyOnOffline,omitempty"`
	NotifyMuted               bool   `json:"notifyOnMuted,omitempty"`
	NotifyMissingLottery      bool   `json:"notifyOnMissingLottery,omitempty"`
	NotifyInsufficientBalance bool   `json:"notifyOnInsufficientBalance,omitempty"`
	ScheduleStart             bool   `json:"notifyOnScheduleStart,omitempty"`
	ScheduleEnd               bool   `json:"notifyOnScheduleEnd,omitempty"`
	ScheduleStats             bool   `json:"notifyOnScheduleEndStatistics,omitempty"`
	DailyEnabled              bool   `json:"dailyReportEnabled,omitempty"`
	DailyTime                 string `json:"dailyReportTime,omitempty"`
	DailyRange                string `json:"dailyReportRange,omitempty"`
}

const notificationSettingsFields = `coalesce(value->'playWinSound' = 'true'::jsonb,false),
		coalesce(value->'playErrorSound' = 'true'::jsonb,false),
		case when jsonb_typeof(value->'feishuWebhook')='string' then value->>'feishuWebhook' else '' end,
		coalesce(value->'notifyLotteryWin' = 'true'::jsonb,false),
		coalesce(value->'notifyRedBagWin' = 'true'::jsonb,false),
		coalesce(value->'notifyOnCaptcha' = 'true'::jsonb,false),
		coalesce(value->'notifyOnOffline' = 'true'::jsonb,false),
		coalesce(value->'notifyOnMuted' = 'true'::jsonb,false),
		coalesce(value->'notifyOnMissingLottery' = 'true'::jsonb,false),
		coalesce(value->'notifyOnInsufficientBalance' = 'true'::jsonb,false),` +
	scheduleStartNotificationSetting + "," + scheduleEndNotificationSetting + "," + scheduleStatisticsNotificationSetting + `,
		coalesce(value->'dailyReportEnabled'='true'::jsonb,false),
		case when jsonb_typeof(value->'dailyReportTime')='string' then value->>'dailyReportTime' else '' end,
		case when jsonb_typeof(value->'dailyReportRange')='string' then value->>'dailyReportRange' else '' end`

func scanNotificationSettings(row pgx.Row) (notificationSettings, error) {
	var settings notificationSettings
	err := row.Scan(&settings.Win, &settings.Error, &settings.FeishuWebhook, &settings.NotifyLottery, &settings.NotifyRedBag, &settings.NotifyCaptcha, &settings.NotifyOffline,
		&settings.NotifyMuted, &settings.NotifyMissingLottery, &settings.NotifyInsufficientBalance,
		&settings.ScheduleStart, &settings.ScheduleEnd, &settings.ScheduleStats, &settings.DailyEnabled, &settings.DailyTime, &settings.DailyRange)
	return settings, err
}

func (s *server) readNotificationSettings(ctx context.Context, username string) (notificationSettings, error) {
	return scanNotificationSettings(s.db.QueryRow(ctx, `select `+notificationSettingsFields+
		` from json_store where username=$1 and store_key=$2`, username, notificationSettingsKey))
}

func writeNotificationSettings(w http.ResponseWriter, settings notificationSettings, includeFeishu bool) {
	if !includeFeishu {
		settings = notificationSettings{Win: settings.Win, Error: settings.Error}
	}
	write(w, response{Code: 200, Data: settings})
}

func (s *server) notificationSettingsGet(w http.ResponseWriter, r *http.Request, includeFeishu bool) {
	settings, err := s.readNotificationSettings(r.Context(), who(r))
	if err != nil && !errors.Is(err, pgx.ErrNoRows) {
		serverError(w, err)
		return
	}
	writeNotificationSettings(w, settings, includeFeishu)
}

func (s *server) notificationSettingsSet(w http.ResponseWriter, r *http.Request, includeFeishu bool) {
	input := body(r)
	win, validWin := input["playWinSound"].(bool)
	failure, validError := input["playErrorSound"].(bool)
	if !validWin || !validError {
		write(w, response{Code: 400, Message: "提示音开关必须是布尔值"})
		return
	}
	patch := map[string]any{"playWinSound": win, "playErrorSound": failure}
	rearmDaily := false
	if includeFeishu {
		if raw, supplied := input["feishuWebhook"]; supplied {
			address, valid := readFeishuWebhook(raw)
			if !valid {
				write(w, response{Code: 400, Message: "请填写有效的飞书机器人 Webhook 地址"})
				return
			}
			patch["feishuWebhook"] = address
			rearmDaily = true
		}
		for _, key := range []string{"notifyLotteryWin", "notifyRedBagWin", "notifyOnCaptcha", "notifyOnOffline", "notifyOnMuted", "notifyOnMissingLottery",
			"notifyOnInsufficientBalance", "notifyOnScheduleStart",
			"notifyOnScheduleEnd", "notifyOnScheduleEndStatistics", "dailyReportEnabled"} {
			if value, present := input[key]; present {
				if _, valid := value.(bool); !valid {
					write(w, response{Code: 400, Message: "通知开关必须是布尔值"})
					return
				}
				patch[key] = value
				rearmDaily = rearmDaily || key == "dailyReportEnabled"
			}
		}
		if raw, supplied := input["dailyReportTime"]; supplied {
			if _, valid := scheduleMinute(raw); !valid {
				write(w, response{Code: 400, Message: "飞书日报时间须使用 HH:mm 格式"})
				return
			}
			patch["dailyReportTime"] = raw
			rearmDaily = true
		}
		if raw, supplied := input["dailyReportRange"]; supplied {
			value, _ := raw.(string)
			if !validFeishuDailyRange(value) {
				write(w, response{Code: 400, Message: "飞书日报统计范围无效"})
				return
			}
			patch["dailyReportRange"] = value
			rearmDaily = true
		}
	}
	ctx := r.Context()
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	settings, err := scanNotificationSettings(tx.QueryRow(ctx, `insert into json_store(username,store_key,value)
		values($1,$2,$3::jsonb)
		on conflict(username,store_key) do update set
		value=(case when jsonb_typeof(json_store.value)='object' then json_store.value else '{}'::jsonb end)
			||excluded.value,updated_at=now()
		returning `+notificationSettingsFields, who(r), notificationSettingsKey, patch))
	if err != nil {
		serverError(w, err)
		return
	}
	if rearmDaily {
		err = armFeishuDailyReport(ctx, tx, currentUser(r).UserID, settings, time.Now())
	}
	if err == nil {
		err = tx.Commit(ctx)
	}
	if err != nil {
		serverError(w, err)
		return
	}
	writeNotificationSettings(w, settings, includeFeishu)
}
