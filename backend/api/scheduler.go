package main

import (
	"context"
	"errors"
	"fmt"
	"log"
	"net/http"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

type dailySchedule struct {
	Enabled bool       `json:"enabled"`
	Time    string     `json:"time"`
	Days    int        `json:"days"`
	Group   string     `json:"group"`
	NextRun *time.Time `json:"nextRun"`
}

type reportSnapshot struct {
	From       string          `json:"from"`
	Through    string          `json:"through"`
	Group      string          `json:"group"`
	Total      int64           `json:"total"`
	Statistics []historyMetric `json:"statistics"`
}

type dailyReportRun struct {
	Scheduled time.Time      `json:"scheduledAt"`
	Generated time.Time      `json:"generatedAt"`
	Report    reportSnapshot `json:"report"`
}

func reportSlot(reference time.Time, minute int) time.Time {
	local := reference.In(beijingZone)
	return time.Date(local.Year(), local.Month(), local.Day(), minute/60, minute%60, 0, 0, beijingZone)
}

func nextReportSlot(reference time.Time, minute int) time.Time {
	slot := reportSlot(reference, minute)
	if !slot.After(reference) {
		return slot.AddDate(0, 0, 1)
	}
	return slot
}

func (s *server) getDailySchedule(w http.ResponseWriter, request *http.Request) {
	settings := dailySchedule{Time: "09:00", Days: 1}
	var minute int
	var next time.Time
	err := s.db.QueryRow(request.Context(), `select enabled,minute_of_day,range_days,group_name,next_run_at
		from daily_report_schedules where user_id=$1`, currentUser(request).UserID).Scan(&settings.Enabled, &minute, &settings.Days, &settings.Group, &next)
	if err != nil && !errors.Is(err, pgx.ErrNoRows) {
		serverError(w, err)
		return
	}
	if err == nil {
		settings.Time = fmt.Sprintf("%02d:%02d", minute/60, minute%60)
		if settings.Enabled {
			settings.NextRun = &next
		}
	}
	write(w, response{Code: 200, Data: settings})
}

func (s *server) saveDailySchedule(w http.ResponseWriter, request *http.Request) {
	values := body(request)
	enabled, enabledOK := values["enabled"].(bool)
	timeText, _ := values["time"].(string)
	hour, timeErr := time.Parse("15:04", timeText)
	days, daysOK := readID(values["days"])
	group, groupOK := values["group"].(string)
	group = strings.TrimSpace(group)
	if !enabledOK || timeErr != nil || len(timeText) != 5 || !daysOK || days > 31 || !groupOK || !historyText(group, 120) {
		write(w, response{Code: 400, Message: "请填写有效的北京时间、分组和 1–31 天的统计范围"})
		return
	}
	minute := hour.Hour()*60 + hour.Minute()
	next := nextReportSlot(time.Now(), minute)
	err := s.db.QueryRow(request.Context(), `insert into daily_report_schedules(user_id,enabled,minute_of_day,range_days,group_name,next_run_at)
		values($1,$2,$3,$4,$5,$6) on conflict(user_id) do update set
		next_run_at=case when daily_report_schedules.enabled and excluded.enabled and daily_report_schedules.minute_of_day=excluded.minute_of_day
			then daily_report_schedules.next_run_at else excluded.next_run_at end,
		enabled=excluded.enabled,minute_of_day=excluded.minute_of_day,range_days=excluded.range_days,group_name=excluded.group_name
		returning next_run_at`, currentUser(request).UserID, enabled, minute, int(days), group, next).Scan(&next)
	if err != nil {
		serverError(w, err)
		return
	}
	settings := dailySchedule{Enabled: enabled, Time: timeText, Days: int(days), Group: group}
	if enabled {
		settings.NextRun = &next
	}
	write(w, response{Code: 200, Data: settings})
}

func (s *server) listDailyReports(w http.ResponseWriter, request *http.Request) {
	rows, err := s.db.Query(request.Context(), `select scheduled_at,generated_at,report from daily_report_runs
		where user_id=$1 order by scheduled_at desc limit 30`, currentUser(request).UserID)
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	reports := make([]dailyReportRun, 0, 30)
	for rows.Next() {
		var report dailyReportRun
		if err := rows.Scan(&report.Scheduled, &report.Generated, &report.Report); err != nil {
			serverError(w, err)
			return
		}
		reports = append(reports, report)
	}
	if rows.Err() != nil {
		serverError(w, rows.Err())
		return
	}
	write(w, response{Code: 200, Data: reports})
}

func (s *server) runDailyScheduler(ctx context.Context) {
	timer := time.NewTicker(10 * time.Second)
	defer timer.Stop()
	for {
		for processed := 0; processed < 25; processed++ {
			workContext, cancel := context.WithTimeout(ctx, 6*time.Second)
			worked, err := s.runNextDailyReport(workContext, time.Now())
			cancel()
			if err != nil {
				log.Printf("local daily report generation failed (%T)", err)
			}
			if !worked || err != nil {
				break
			}
		}
		select {
		case <-ctx.Done():
			return
		case <-timer.C:
		}
	}
}

func (s *server) runNextDailyReport(ctx context.Context, now time.Time) (bool, error) {
	transaction, err := s.db.BeginTx(ctx, pgx.TxOptions{IsoLevel: pgx.RepeatableRead})
	if err != nil {
		return false, err
	}
	defer transaction.Rollback(ctx)
	var userID int64
	var minute, days int
	var group string
	err = transaction.QueryRow(ctx, `select user_id,minute_of_day,range_days,group_name from daily_report_schedules
		where enabled and next_run_at<=$1 order by next_run_at,user_id limit 1 for update skip locked`, now).Scan(&userID, &minute, &days, &group)
	if errors.Is(err, pgx.ErrNoRows) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	slot := reportSlot(now, minute)
	if slot.After(now) {
		slot = slot.AddDate(0, 0, -1)
	}
	end := reportSlot(slot, 0)
	start := end.AddDate(0, 0, -days)
	report := reportSnapshot{From: start.Format(time.DateOnly), Through: end.AddDate(0, 0, -1).Format(time.DateOnly), Group: group}
	const filter = `from local_daily_history where user_id=$1 and kind='daily' and ($2='' or group_name=$2) and occurred_at>=$3 and occurred_at<$4`
	arguments := []any{userID, group, start, end}
	if err := transaction.QueryRow(ctx, `select count(*) `+filter, arguments...).Scan(&report.Total); err != nil {
		return false, err
	}
	report.Statistics, err = queryDailyStatistics(ctx, transaction, filter, arguments)
	if err != nil {
		return false, err
	}
	if _, err := transaction.Exec(ctx, `insert into daily_report_runs(user_id,scheduled_at,report) values($1,$2,$3)
		on conflict(user_id,scheduled_at) do nothing`, userID, slot, report); err != nil {
		return false, err
	}
	if _, err := transaction.Exec(ctx, `update daily_report_schedules set next_run_at=$2 where user_id=$1`, userID, nextReportSlot(now, minute)); err != nil {
		return false, err
	}
	return true, transaction.Commit(ctx)
}
