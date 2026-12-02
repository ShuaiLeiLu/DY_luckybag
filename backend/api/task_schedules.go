package main

import (
	"context"
	"errors"
	"fmt"
	"log"
	"slices"
	"time"

	"github.com/jackc/pgx/v5"
)

const taskScheduleColumns = "id,user_id,name,group_ids,template_id,start_minute,end_minute,enabled,revision,template_ref,browser_group_ids,execution"
const scheduleClockGap = 65 * time.Second
const liveScheduleExecution = "live"

type taskSchedule struct {
	ID                int64    `json:"id"`
	UserID            int64    `json:"-"`
	Name              string   `json:"name"`
	GroupIDs          []string `json:"groupIds"`
	BrowserGroupIDs   []int64  `json:"browserGroupIds,omitempty"`
	BrowserGroupNames []string `json:"browserGroupNames,omitempty"`
	TemplateID        int64    `json:"templateId"`
	TemplateRef       string   `json:"-"`
	StartMinute       int      `json:"-"`
	EndMinute         int      `json:"-"`
	Enabled           bool     `json:"enabled"`
	Revision          int      `json:"revision"`
	StartTime         string   `json:"startTime"`
	EndTime           string   `json:"endTime"`
	TemplateName      string   `json:"templateName"`
	State             string   `json:"state"`
	Message           string   `json:"message"`
	TaskIDs           []int64  `json:"taskIds"`
	TaskGroups        []string `json:"taskGroups"`
	LegacyRun         bool     `json:"legacyRun,omitempty"`
	Execution         string   `json:"execution"`
	LiveWindowCount   int64    `json:"liveWindowCount,omitempty"`
}

type taskScheduleRun struct {
	ID            int64
	Deadline      time.Time
	State         string
	DispatchUntil *time.Time
	LastSeen      *time.Time
}

type taskScheduleError struct {
	code int
	text string
}

func (e taskScheduleError) Error() string { return e.text }

func scanTaskSchedule(row pgx.Row, extra ...any) (taskSchedule, error) {
	var plan taskSchedule
	fields := []any{&plan.ID, &plan.UserID, &plan.Name, &plan.GroupIDs, &plan.TemplateID, &plan.StartMinute, &plan.EndMinute, &plan.Enabled, &plan.Revision, &plan.TemplateRef, &plan.BrowserGroupIDs, &plan.Execution}
	err := row.Scan(append(fields, extra...)...)
	plan.StartTime = fmt.Sprintf("%02d:%02d", plan.StartMinute/60, plan.StartMinute%60)
	plan.EndTime = fmt.Sprintf("%02d:%02d", plan.EndMinute/60, plan.EndMinute%60)
	return plan, err
}

func taskScheduleDay(at time.Time) string { return at.In(beijingZone).Format("2006-01-02") }

func lockTaskSchedules(ctx context.Context, tx pgx.Tx) error {
	_, err := tx.Exec(ctx, "select pg_advisory_xact_lock(2026012901)")
	return err
}

const taskScheduleTemplateMatch = `(t.id=s.template_id or (s.template_id=0 and s.template_ref<>'' and
        (t.template_ref=s.template_ref or exists (select 1 from task_template_aliases a
            where a.username=t.username and a.template_id=t.id and a.reference=s.template_ref))))`

const taskScheduleRunOrder = `order by (legacy_id is null and state<>'skipped') desc,
        (legacy_id is null), legacy_created_at desc nulls last, id desc`

func latestTaskScheduleRun(ctx context.Context, tx pgx.Tx, id int64, day string) (taskScheduleRun, error) {
	var run taskScheduleRun
	err := tx.QueryRow(ctx, `select id,deadline_at,state from local_task_schedule_runs
		where schedule_id=$1 and run_day=$2::date and not superseded `+taskScheduleRunOrder+` limit 1`, id, day).Scan(&run.ID, &run.Deadline, &run.State)
	if errors.Is(err, pgx.ErrNoRows) {
		err = nil
	}
	return run, err
}

func writeTaskScheduleRun(ctx context.Context, tx pgx.Tx, id int64, day string, deadline time.Time, state, message string) (int64, error) {
	var runID int64
	err := tx.QueryRow(ctx, `insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message)
        values($1,$2::date,$3,$4,$5) returning id`, id, day, deadline, state, message).Scan(&runID)
	return runID, err
}

func finishTaskScheduleRun(ctx context.Context, tx pgx.Tx, id int64, state, message string, now time.Time) error {
	if err := stopLiveLotteryMembers(ctx, tx, "schedule_run_id=$1", id); err != nil {
		return err
	}
	rows, err := tx.Query(ctx, `select id,progress from test_bag_tasks where schedule_run_id=$1 and status='running' order by id for update`, id)
	if err != nil {
		return err
	}
	tasks, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (localBagTask, error) {
		var task localBagTask
		err := row.Scan(&task.ID, &task.Progress)
		return task, err
	})
	if err != nil {
		return err
	}
	for _, task := range tasks {
		if err := persistLocalBagStop(ctx, tx, &task, "scheduleEnded", now); err != nil {
			return err
		}
	}
	result, err := tx.Exec(ctx, "update local_task_schedule_runs set state=$2,message=$3 where id=$1 and state='running'", id, state, message)
	if err != nil || result.RowsAffected() == 0 {
		return err
	}
	return queueLiveScheduleFinish(ctx, tx, id, state, message, now)
}

func closeCurrentTaskSchedule(ctx context.Context, tx pgx.Tx, id int64, state, message string, now time.Time) (int64, error) {
	var runID int64
	err := tx.QueryRow(ctx, "select id from local_task_schedule_runs where schedule_id=$1 and state='running'", id).Scan(&runID)
	if errors.Is(err, pgx.ErrNoRows) {
		return 0, nil
	}
	if err != nil {
		return 0, err
	}
	return runID, finishTaskScheduleRun(ctx, tx, runID, state, message, now)
}

func (s *server) runTaskSchedules(ctx context.Context, last time.Time) {
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			now := time.Now()
			adjusted, cancel := context.WithTimeout(ctx, 8*time.Second)
			err := s.tickTaskSchedules(adjusted, last, now)
			cancel()
			if err != nil {
				log.Printf("local task schedules: %v", err)
			} else {
				last = now
			}
		}
	}
}

func scheduleWindowBounds(now time.Time, startMinute, endMinute int) (time.Time, time.Time) {
	start := reportSlot(now, startMinute)
	if endMinute > startMinute {
		return start, reportSlot(now, endMinute)
	}
	local := now.In(beijingZone)
	todayEnd := reportSlot(now, endMinute)
	if local.Hour()*60+local.Minute() < endMinute {
		return reportSlot(local.AddDate(0, 0, -1), startMinute), todayEnd
	}
	return start, reportSlot(local.AddDate(0, 0, 1), endMinute)
}

func (s *server) tickTaskSchedules(ctx context.Context, last, now time.Time) error {
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return err
	}
	defer tx.Rollback(ctx)
	if err := lockTaskSchedules(ctx, tx); err != nil {
		return err
	}
	if err := finishDueTaskSchedules(ctx, tx, last.IsZero(), now); err != nil {
		return err
	}
	day := taskScheduleDay(now)
	local := now.In(beijingZone)
	rows, err := tx.Query(ctx, `select `+taskScheduleColumns+` from local_task_schedules s
        where s.enabled and s.start_minute<=$1 and not exists (select 1 from local_task_schedule_runs r
	        where r.schedule_id=s.id and r.run_day=$2::date and not r.superseded) order by id`, local.Hour()*60+local.Minute(), day)
	if err != nil {
		return err
	}
	plans := make([]taskSchedule, 0)
	for rows.Next() {
		plan, err := scanTaskSchedule(rows)
		if err != nil {
			rows.Close()
			return err
		}
		plans = append(plans, plan)
	}
	if err := rows.Err(); err != nil {
		return err
	}
	for _, plan := range plans {
		start, deadline := scheduleWindowBounds(now, plan.StartMinute, plan.EndMinute)
		if !last.IsZero() && !last.After(start) && now.Sub(last) <= scheduleClockGap && now.Before(deadline) {
			if err := startTaskScheduleRun(ctx, tx, plan, now); err != nil {
				return err
			}
			continue
		}
		message := "休眠或时间跳变错过开始时间，本时段已跳过"
		if last.IsZero() {
			message = "启动时已错过开始时间"
		}
		if _, err := writeTaskScheduleRun(ctx, tx, plan.ID, day, deadline, "skipped", message); err != nil {
			return err
		}
	}
	return tx.Commit(ctx)
}

func finishDueTaskSchedules(ctx context.Context, tx pgx.Tx, boot bool, now time.Time) error {
	stale := now.Add(-liveScheduleHeartbeat)
	rows, err := tx.Query(ctx, `select r.id,r.deadline_at,r.live_dispatch_until,r.live_seen_at
		from local_task_schedule_runs r where r.state='running' and
		($2 or r.deadline_at<=$1 or
		 (r.live_dispatch_until is null and not exists (select 1 from test_bag_tasks b where b.schedule_run_id=r.id and b.status='running')) or
		 (r.live_dispatch_until is not null and (
		  (r.live_seen_at is null and r.live_dispatch_until<=$1) or r.live_seen_at<=$3 or
		  not exists (select 1 from live_lottery_tasks l where l.schedule_run_id=r.id and l.status in ('waiting','prepared','joined')))))`, now, boot, stale)
	if err != nil {
		return err
	}
	runs, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (taskScheduleRun, error) {
		var run taskScheduleRun
		err := row.Scan(&run.ID, &run.Deadline, &run.DispatchUntil, &run.LastSeen)
		return run, err
	})
	if err != nil {
		return err
	}
	for _, run := range runs {
		state, message := "completed", "本时段任务已结束"
		if boot {
			state, message = "interrupted", "程序已重启，本时段不自动恢复"
		} else if run.DispatchUntil != nil && run.LastSeen == nil && !now.Before(*run.DispatchUntil) {
			state, message = "skipped", "桌面未接收直播计划，本时段已跳过"
		} else if !now.Before(run.Deadline) {
			message = "已到定时结束时间"
		} else if run.LastSeen != nil && !run.LastSeen.After(stale) {
			state, message = "interrupted", "桌面连接已中断，本时段已停止"
		}
		if err := finishTaskScheduleRun(ctx, tx, run.ID, state, message, now); err != nil {
			return err
		}
		// End dispatch immediately and keep showing "stopping" while the owning desktop closes its workers.
		if state == "completed" && run.LastSeen != nil && run.LastSeen.After(stale) {
			if _, err := tx.Exec(ctx, `update local_task_schedule_runs set live_cleanup_until=$2
				where id=$1 and live_wait_for_worker_stop and live_session_hash is not null`,
				run.ID, run.LastSeen.Add(liveScheduleHeartbeat)); err != nil {
				return err
			}
		}
	}
	return nil
}

func prepareTaskScheduleGroups(ctx context.Context, tx pgx.Tx, plan taskSchedule) ([]string, error) {
	if len(plan.BrowserGroupIDs) == 0 {
		return plan.GroupIDs, nil
	}
	rows, err := tx.Query(ctx, `select g.name,exists(select 1 from browser_windows b where b.user_id=g.user_id and b.group_id=g.id)
        from unnest($2::bigint[]) with ordinality as selected(id,position)
        join browser_groups g on g.user_id=$1 and g.id=selected.id order by selected.position`, plan.UserID, plan.BrowserGroupIDs)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var groups []string
	found := 0
	for rows.Next() {
		var name string
		var hasWindows bool
		if err := rows.Scan(&name, &hasWindows); err != nil {
			return nil, err
		}
		found++
		if hasWindows {
			groups = append(groups, name)
		}
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}
	if found != len(plan.BrowserGroupIDs) {
		return nil, taskScheduleError{400, "存在不可用的账号分组，请重新选择"}
	}
	if len(groups) == 0 {
		return nil, taskScheduleError{400, "所选分组没有账号窗口"}
	}
	return groups, nil
}

func startTaskScheduleRun(ctx context.Context, tx pgx.Tx, plan taskSchedule, now time.Time) error {
	day := taskScheduleDay(now)
	_, deadline := scheduleWindowBounds(now, plan.StartMinute, plan.EndMinute)
	user := localUser{UserID: plan.UserID}
	if err := tx.QueryRow(ctx, "select username from users where id=$1", plan.UserID).Scan(&user.UserName); err != nil {
		return err
	}
	template, err := readScheduledTemplate(ctx, tx, user.UserName, plan)
	if errors.Is(err, pgx.ErrNoRows) {
		if plan.Execution == liveScheduleExecution {
			return skipLiveScheduleRun(ctx, tx, plan, scheduleNoticePlan(plan, ""), now, deadline, "任务模板不存在")
		}
		_, err = writeTaskScheduleRun(ctx, tx, plan.ID, day, deadline, "skipped", "任务模板不存在")
		return err
	}
	if err != nil {
		return err
	}
	if !supportsScheduledTemplate(template) {
		if plan.Execution == liveScheduleExecution {
			return skipLiveScheduleRun(ctx, tx, plan, scheduleNoticePlan(plan, template.Name), now, deadline, "定时任务只支持福袋或红包模板")
		}
		_, err = writeTaskScheduleRun(ctx, tx, plan.ID, day, deadline, "skipped", "定时任务只支持福袋或红包模板")
		return err
	}
	if plan.Execution == liveScheduleExecution {
		return startLiveTaskScheduleRun(ctx, tx, plan, user, template, now, deadline)
	}
	groups, err := prepareTaskScheduleGroups(ctx, tx, plan)
	var problem taskScheduleError
	if errors.As(err, &problem) {
		_, err = writeTaskScheduleRun(ctx, tx, plan.ID, day, deadline, "skipped", problem.text)
		return err
	}
	if err != nil {
		return err
	}
	id, err := writeTaskScheduleRun(ctx, tx, plan.ID, day, deadline, "running", "")
	if err != nil {
		return err
	}
	for _, group := range groups {
		if _, err := createLocalBagTask(ctx, tx, user, template, now, &id, &group, &deadline); err != nil {
			return err
		}
	}
	return nil
}

func applyTaskScheduleChange(ctx context.Context, tx pgx.Tx, original, plan taskSchedule, now time.Time) (int64, error) {
	start, deadline := scheduleWindowBounds(now, plan.StartMinute, plan.EndMinute)
	inWindow := !now.Before(start) && now.Before(deadline)
	windowChanged := original.ID != 0 && (original.StartMinute != plan.StartMinute || original.EndMinute != plan.EndMinute)
	day := taskScheduleDay(now)
	run, err := latestTaskScheduleRun(ctx, tx, plan.ID, day)
	if err != nil {
		return 0, err
	}
	if !plan.Enabled {
		stoppedRun, err := closeCurrentTaskSchedule(ctx, tx, plan.ID, "completed", "计划已禁用", now)
		if err != nil {
			return 0, err
		}
		if windowChanged && run.ID != 0 {
			return stoppedRun, supersedeTaskScheduleRuns(ctx, tx, plan.ID, day)
		}
		return stoppedRun, nil
	}
	var stoppedRun int64
	if run.State == "running" {
		if original.TemplateID == plan.TemplateID && original.TemplateRef == plan.TemplateRef && original.Execution == plan.Execution &&
			sameTaskScheduleGroups(original.GroupIDs, plan.GroupIDs) && sameTaskScheduleGroups(original.BrowserGroupIDs, plan.BrowserGroupIDs) {
			if _, err := tx.Exec(ctx, "update local_task_schedule_runs set deadline_at=$2 where id=$1", run.ID, deadline); err != nil {
				return 0, err
			}
			_, err := tx.Exec(ctx, `update test_bag_tasks set schedule_deadline=$2,next_at=least(next_at,$2) where schedule_run_id=$1 and status='running'`, run.ID, deadline)
			if err == nil {
				_, err = tx.Exec(ctx, `update live_lottery_tasks set schedule_deadline=$2 where schedule_run_id=$1 and status in ('waiting','prepared','joined')`, run.ID, deadline)
			}
			if err == nil && !now.Before(deadline) {
				return run.ID, finishTaskScheduleRun(ctx, tx, run.ID, "completed", "已到定时结束时间", now)
			}
			return 0, err
		}
		if err := finishTaskScheduleRun(ctx, tx, run.ID, "completed", "计划配置已更新，按新配置重启", now); err != nil {
			return 0, err
		}
		stoppedRun = run.ID
	}
	if run.ID != 0 {
		retryMissed := inWindow && (run.State == "skipped" || run.State == "interrupted")
		if stoppedRun == 0 && !windowChanged && !retryMissed {
			return 0, nil
		}
		if err := supersedeTaskScheduleRuns(ctx, tx, plan.ID, day); err != nil {
			return 0, err
		}
	}
	if inWindow {
		return stoppedRun, startTaskScheduleRun(ctx, tx, plan, now)
	}
	if windowChanged && !now.Before(deadline) {
		_, err := writeTaskScheduleRun(ctx, tx, plan.ID, day, deadline, "skipped", "修改后的时段今日已结束，明天生效")
		return stoppedRun, err
	}
	return stoppedRun, nil
}

func sameTaskScheduleGroups[T comparable](left, right []T) bool {
	if len(left) != len(right) {
		return false
	}
	for _, group := range left {
		if !slices.Contains(right, group) {
			return false
		}
	}
	return true
}

func supersedeTaskScheduleRuns(ctx context.Context, tx pgx.Tx, id int64, day string) error {
	_, err := tx.Exec(ctx, `update local_task_schedule_runs set superseded=true
		where schedule_id=$1 and run_day=$2::date and not superseded`, id, day)
	return err
}
