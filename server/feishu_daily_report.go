package main

import (
	"context"
	"errors"
	"fmt"
	"log"
	"math/big"
	"time"

	"github.com/jackc/pgx/v5"
)

func validFeishuDailyRange(value string) bool {
	switch value {
	case "today", "yesterday", "last3Days", "last7Days":
		return true
	}
	return false
}

func feishuDailyBounds(now time.Time, selection string) (start, end time.Time, label string) {
	day := reportSlot(now, 0)
	switch selection {
	case "yesterday":
		return day.AddDate(0, 0, -1), day, "昨日"
	case "last3Days":
		return day.AddDate(0, 0, -2), day.AddDate(0, 0, 1), "近 3 天"
	case "last7Days":
		return day.AddDate(0, 0, -6), day.AddDate(0, 0, 1), "近 7 天"
	default:
		return day, day.AddDate(0, 0, 1), "今日"
	}
}

func feishuDailyTarget(settings notificationSettings) (int, bool) {
	minute, validTime := scheduleMinute(settings.DailyTime)
	if !validTime {
		minute = 20 * 60
	}
	hook, validHook := readFeishuWebhook(settings.FeishuWebhook)
	return minute, settings.DailyEnabled && validHook && hook != ""
}

func armFeishuDailyReport(ctx context.Context, tx pgx.Tx, userID int64, settings notificationSettings, now time.Time) error {
	minute, enabled := feishuDailyTarget(settings)
	if !enabled {
		_, err := tx.Exec(ctx, `update local_feishu_daily_schedules set next_run_at=null where user_id=$1`, userID)
		return err
	}
	_, err := tx.Exec(ctx, `insert into local_feishu_daily_schedules(user_id,next_run_at) values($1,$2)
		on conflict(user_id) do update set next_run_at=excluded.next_run_at`, userID, nextReportSlot(now, minute))
	return err
}

func (s *server) activateFeishuDailyReports(ctx context.Context, now time.Time) error {
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return err
	}
	defer tx.Rollback(ctx)
	if _, err := tx.Exec(ctx, `update local_feishu_daily_schedules set next_run_at=null where next_run_at is not null`); err != nil {
		return err
	}
	rows, err := tx.Query(ctx, `select u.id,
		case when jsonb_typeof(j.value->'dailyReportTime')='string' then j.value->>'dailyReportTime' else '' end,
		case when jsonb_typeof(j.value->'feishuWebhook')='string' then j.value->>'feishuWebhook' else '' end
		from users u join json_store j on j.username=u.username
		where j.store_key=$1 and j.value->'dailyReportEnabled'='true'::jsonb`, notificationSettingsKey)
	if err != nil {
		return err
	}
	type settingsEntry struct {
		id       int64
		settings notificationSettings
	}
	enabled, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (settingsEntry, error) {
		entry := settingsEntry{settings: notificationSettings{DailyEnabled: true}}
		err := row.Scan(&entry.id, &entry.settings.DailyTime, &entry.settings.FeishuWebhook)
		return entry, err
	})
	if err != nil {
		return err
	}
	for _, entry := range enabled {
		if err := armFeishuDailyReport(ctx, tx, entry.id, entry.settings, now); err != nil {
			return err
		}
	}
	return tx.Commit(ctx)
}

func (s *server) runFeishuDailyReports(ctx context.Context) {
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			for processed := 0; processed < 25; processed++ {
				operation, cancel := context.WithTimeout(ctx, 8*time.Second)
				worked, err := s.runNextFeishuDailyReport(operation, time.Now())
				cancel()
				if err != nil {
					log.Printf("Feishu daily report generation failed (%T)", err)
				}
				if !worked || err != nil {
					break
				}
			}
		}
	}
}

func (s *server) runNextFeishuDailyReport(ctx context.Context, now time.Time) (bool, error) {
	tx, err := s.db.BeginTx(ctx, pgx.TxOptions{IsoLevel: pgx.RepeatableRead})
	if err != nil {
		return false, err
	}
	defer tx.Rollback(ctx)
	var userID int64
	var username string
	var due time.Time
	var last *time.Time
	err = tx.QueryRow(ctx, `select d.user_id,u.username,d.next_run_at,d.last_run_at
		from local_feishu_daily_schedules d join users u on u.id=d.user_id
		where d.next_run_at<=$1 order by d.next_run_at,d.user_id
		limit 1 for update of d skip locked`, now).Scan(&userID, &username, &due, &last)
	if errors.Is(err, pgx.ErrNoRows) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	settings, err := scanNotificationSettings(tx.QueryRow(ctx, `select `+notificationSettingsFields+
		` from json_store where username=$1 and store_key=$2`, username, notificationSettingsKey))
	if err != nil && !errors.Is(err, pgx.ErrNoRows) {
		return false, err
	}
	minute, enabled := feishuDailyTarget(settings)
	if !enabled {
		if err := armFeishuDailyReport(ctx, tx, userID, settings, now); err != nil {
			return false, err
		}
		return true, tx.Commit(ctx)
	}
	reference := now
	if last != nil && last.After(reference) {
		reference = *last
	}
	var message string
	if last == nil || due.After(*last) {
		message, err = feishuDailyText(ctx, tx, userID, now, settings.DailyRange)
		if err != nil {
			return false, err
		}
		last = &due
	}
	if _, err := tx.Exec(ctx, `update local_feishu_daily_schedules set next_run_at=$2,last_run_at=$3 where user_id=$1`,
		userID, nextReportSlot(reference, minute), last); err != nil {
		return false, err
	}
	if err := tx.Commit(ctx); err != nil {
		return false, err
	}
	if message == "" {
		return true, nil
	}
	current, err := s.readNotificationSettings(ctx, username)
	if errors.Is(err, pgx.ErrNoRows) {
		return true, nil
	}
	if err != nil {
		return true, err
	}
	// Suppress the old message if the report settings changed during generation.
	if current.DailyEnabled && current.DailyTime == settings.DailyTime && current.DailyRange == settings.DailyRange &&
		current.FeishuWebhook == settings.FeishuWebhook {
		address, _ := readFeishuWebhook(settings.FeishuWebhook)
		if !postFeishuText(ctx, feishuHTTPClient, address, message) {
			log.Printf("Feishu daily report delivery failed for local account %d", userID)
		}
	}
	return true, nil
}

func feishuDailyText(ctx context.Context, tx pgx.Tx, userID int64, now time.Time, selection string) (string, error) {
	start, end, label := feishuDailyBounds(now, selection)
	const filter = `from local_daily_history where user_id=$1 and kind='daily' and occurred_at>=$2 and occurred_at<$3`
	arguments := []any{userID, start, end}
	var rows int64
	if err := tx.QueryRow(ctx, `select count(*) `+filter, arguments...).Scan(&rows); err != nil || rows == 0 {
		return "", err
	}
	statistics, err := queryDailyStatistics(ctx, tx, filter, arguments)
	if err != nil {
		return "", err
	}
	total := func(fields ...int) *big.Int {
		sum := new(big.Int)
		for _, field := range fields {
			value, _ := new(big.Int).SetString(statistics[field].Total, 10)
			if value != nil {
				sum.Add(sum, value)
			}
		}
		return sum
	}
	rate := func(wins, joined *big.Int) string {
		if joined.Sign() == 0 {
			return "0.00"
		}
		return new(big.Rat).SetFrac(new(big.Int).Mul(wins, big.NewInt(100)), joined).FloatString(2)
	}
	lotteryJoined, lotteryWins, redJoined, redWins := total(0), total(1), total(4), total(5)
	earned, spent := total(3, 7), total(2, 6)
	return fmt.Sprintf("直播日报 · %s\n统计日期：%s 至 %s\n福袋：参与 %s 次，中奖 %s 次（%s%%）\n红包：参与 %s 次，中奖 %s 次（%s%%）\n总参与：%s 次\n总中奖：%s 次\n获得：%s 钻\n消耗：%s 钻\n净收益：%s 钻\n实物：%s 件",
		label, start.Format(time.DateOnly), end.AddDate(0, 0, -1).Format(time.DateOnly),
		lotteryJoined, lotteryWins, rate(lotteryWins, lotteryJoined), redJoined, redWins, rate(redWins, redJoined),
		total(0, 4), total(1, 5), earned, spent, new(big.Int).Sub(earned, spent), total(8)), nil
}
