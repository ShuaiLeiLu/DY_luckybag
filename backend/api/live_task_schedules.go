package main

import (
	"context"
	"errors"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
)

const liveScheduleDispatchTimeout = 25 * time.Second
const liveScheduleHeartbeat = 30 * time.Second

func startLiveTaskScheduleRun(ctx context.Context, tx pgx.Tx, plan taskSchedule, user localUser, template taskTemplate, now, deadline time.Time) error {
	notice := scheduleNoticePlan(plan, template.Name)
	skip := func(message string) error {
		return skipLiveScheduleRun(ctx, tx, plan, notice, now, deadline, message)
	}
	config, err := decodeLocalBagConfig(template.Payload)
	if err != nil {
		return skip("任务模板数据无效")
	}
	kind := taskTypeValue(config)
	if err := validateLiveBrowserTemplate(template, kind, true); err != nil {
		return skip(err.Error())
	}
	if len(plan.BrowserGroupIDs) == 0 {
		return skip("直播定时任务需要本机账号分组")
	}
	notice.Groups, err = prepareTaskScheduleGroups(ctx, tx, plan)
	if err != nil {
		var problem taskScheduleError
		if errors.As(err, &problem) {
			return skip(problem.text)
		}
		return err
	}
	if _, err := tx.Exec(ctx, `select id from users where id=$1 for no key update`, plan.UserID); err != nil {
		return err
	}
	rows, err := tx.Query(ctx, `select b.id,not exists (select 1 from live_lottery_tasks l
			where l.user_id=b.user_id and l.window_id=b.id and l.status in ('waiting','prepared','joined'))
		from unnest($2::bigint[]) with ordinality as selected(id,position)
		join browser_windows b on b.user_id=$1 and b.group_id=selected.id
		order by selected.position,b.id for key share of b`, plan.UserID, plan.BrowserGroupIDs)
	if err != nil {
		return err
	}
	var windows []int64
	for rows.Next() {
		var id int64
		var available bool
		if err := rows.Scan(&id, &available); err != nil {
			rows.Close()
			return err
		}
		if available {
			windows = append(windows, id)
		} else {
			notice.Unavailable++
		}
	}
	err = rows.Err()
	if err != nil {
		return err
	}
	if len(windows) == 0 {
		return skip("所选分组当前没有可运行的账号窗口")
	}
	notice.WindowCount = len(windows)
	var run taskScheduleRun
	run.Deadline = deadline
	err = tx.QueryRow(ctx, `insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message,live_dispatch_until,live_notify_plan)
		values($1,$2::date,$3,'running','等待桌面接收直播计划',$4,$5) returning id`,
		plan.ID, taskScheduleDay(now), deadline, now.Add(liveScheduleDispatchTimeout), notice).Scan(&run.ID)
	if err != nil {
		return err
	}
	_, err = insertLiveLotteryTargets(ctx, tx, user, liveTargetsForTemplate(template, windows, kind), true, now, &run, nil)
	return err
}

type liveScheduleDispatchTask struct {
	ID                    int64     `json:"id"`
	ScheduleID            int64     `json:"scheduleId"`
	ScheduleRunID         int64     `json:"scheduleRunId"`
	WindowID              int64     `json:"windowId"`
	TemplateID            int64     `json:"templateId"`
	BatchID               *int64    `json:"batchId,omitempty"`
	ProfileID             string    `json:"profileId"`
	ExternalID            string    `json:"externalId,omitempty"`
	Seq                   int       `json:"seq,omitempty"`
	Status                string    `json:"status"`
	TaskType              string    `json:"taskType"`
	RestTaskType          string    `json:"restTaskType,omitempty"`
	ScheduleDeadline      time.Time `json:"scheduleDeadline"`
	CollectionProfileIDs  *[]string `json:"collectionProfileIds,omitempty"`
	CollectionExternalIDs *[]string `json:"collectionExternalIds,omitempty"`
}

func (s *server) claimLiveScheduleTasks(w http.ResponseWriter, r *http.Request) {
	ctx := r.Context()
	userID := currentUser(r).UserID
	session := tokenDigest(bearer(r))
	input := body(r)
	waitForWorker := input["waitForWorkerStart"] == true
	var activeWorkerRuns []int64
	if raw, reported := input["activeWorkerRuns"]; reported {
		items, ok := raw.([]any)
		if !ok {
			write(w, response{Code: 400, Message: "工作线程运行列表无效"})
			return
		}
		activeWorkerRuns = make([]int64, 0, len(items))
		for _, item := range items {
			id, ok := readID(item)
			if !ok {
				write(w, response{Code: 400, Message: "工作线程运行列表无效"})
				return
			}
			activeWorkerRuns = append(activeWorkerRuns, id)
		}
	}
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	if err := lockTaskSchedules(ctx, tx); err != nil {
		serverError(w, err)
		return
	}
	now := time.Now().UTC()
	if activeWorkerRuns != nil {
		cleanupUntil := now.Add(liveScheduleHeartbeat)
		if _, err := tx.Exec(ctx, `update local_task_schedule_runs r
			set live_cleanup_until=case when r.id=any($3::bigint[]) then $4::timestamptz end
			from local_task_schedules s where s.id=r.schedule_id and s.user_id=$1
			and r.live_session_hash=$2 and r.live_cleanup_until>$5`,
			userID, session, activeWorkerRuns, cleanupUntil, now); err != nil {
			serverError(w, err)
			return
		}
		// A notice can outlive deletion of its plan, so acknowledge cleanup through the notice's session.
		if _, err := tx.Exec(ctx, `update local_schedule_feishu_notices
			set cleanup_deadline=case when run_id=any($3::bigint[]) then $4::timestamptz end
			where user_id=$1 and cleanup_session_hash=$2 and cleanup_deadline is not null`,
			userID, session, activeWorkerRuns, cleanupUntil); err != nil {
			serverError(w, err)
			return
		}
	}
	claims, err := tx.Query(ctx, `with eligible as (
		select r.id,r.live_session_hash is null and not $5::boolean as legacy_start
		from local_task_schedule_runs r join local_task_schedules s on s.id=r.schedule_id
		where s.user_id=$1 and r.state='running' and r.deadline_at>$3 and r.live_dispatch_until is not null
		and ((r.live_session_hash is null and r.live_dispatch_until>$3) or
		     (r.live_session_hash=$2 and r.live_seen_at>$4))
	) update local_task_schedule_runs r
		set live_started_at=case when e.legacy_start then $3 else r.live_started_at end,
		live_wait_for_worker_stop=r.live_wait_for_worker_stop or $6::boolean,
		live_session_hash=$2,live_seen_at=$3,message=''
		from eligible e where r.id=e.id
		returning r.id,case when e.legacy_start then r.live_notify_plan end`,
		userID, session, now, now.Add(-liveScheduleHeartbeat), waitForWorker, activeWorkerRuns != nil)
	if err != nil {
		serverError(w, err)
		return
	}
	type firstClaim struct {
		id   int64
		plan *liveScheduleNoticePlan
	}
	started, err := pgx.CollectRows(claims, func(row pgx.CollectableRow) (firstClaim, error) {
		var claim firstClaim
		err := row.Scan(&claim.id, &claim.plan)
		return claim, err
	})
	if err != nil {
		serverError(w, err)
		return
	}
	for _, claim := range started {
		if claim.plan == nil {
			continue
		}
		if err := queueScheduleFeishu(ctx, tx, claim.id, userID, "start", claim.plan.startMessage(now, ""), ""); err != nil {
			serverError(w, err)
			return
		}
	}
	rows, err := tx.Query(ctx, `select l.id,r.schedule_id,r.id,l.window_id,l.template_id,l.batch_id,b.profile_id::text,coalesce(b.external_id,''),coalesce(b.seq,0),l.status,r.deadline_at,
		l.task_type,coalesce(l.rest_template#>>'{config,taskType,value}',''),
		case when row_number() over (partition by r.id order by l.id)=1 then array(
			select source.profile_id::text
			from unnest(plan.browser_group_ids) with ordinality as selected(id,position)
			join browser_windows source on source.user_id=l.user_id and source.group_id=selected.id
			order by selected.position,source.id
		) end,
		case when row_number() over (partition by r.id order by l.id)=1 then array(
			select coalesce(source.external_id,'')
			from unnest(plan.browser_group_ids) with ordinality as selected(id,position)
			join browser_windows source on source.user_id=l.user_id and source.group_id=selected.id
			order by selected.position,source.id
		) end
		from live_lottery_tasks l join local_task_schedule_runs r on r.id=l.schedule_run_id
		join local_task_schedules plan on plan.id=r.schedule_id and plan.user_id=l.user_id
		join browser_windows b on b.id=l.window_id and b.user_id=l.user_id
		where l.user_id=$1 and r.state='running' and r.live_session_hash=$2 and r.live_seen_at>$3
		and r.deadline_at>$4 and l.status in ('waiting','prepared','joined') order by l.id`,
		userID, session, now.Add(-liveScheduleHeartbeat), now)
	if err != nil {
		serverError(w, err)
		return
	}
	tasks, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (liveScheduleDispatchTask, error) {
		var task liveScheduleDispatchTask
		var collectionProfiles []string
		var collectionExternals []string
		err := row.Scan(&task.ID, &task.ScheduleID, &task.ScheduleRunID, &task.WindowID, &task.TemplateID, &task.BatchID, &task.ProfileID, &task.ExternalID, &task.Seq,
			&task.Status, &task.ScheduleDeadline, &task.TaskType, &task.RestTaskType, &collectionProfiles, &collectionExternals)
		if collectionProfiles != nil {
			task.CollectionProfileIDs = &collectionProfiles
		}
		if collectionExternals != nil {
			task.CollectionExternalIDs = &collectionExternals
		}
		return task, err
	})
	if err == nil {
		err = tx.Commit(ctx)
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: tasks})
}

func (s *server) confirmLiveScheduleWorkerStart(ctx context.Context, userID, taskID int64, session []byte) error {
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return err
	}
	defer tx.Rollback(ctx)
	if err := lockTaskSchedules(ctx, tx); err != nil {
		return err
	}
	now := time.Now().UTC()
	var runID int64
	var plan *liveScheduleNoticePlan
	err = tx.QueryRow(ctx, `update local_task_schedule_runs r set live_started_at=$4
		from live_lottery_tasks l
		where l.id=$1 and l.user_id=$2 and l.schedule_run_id=r.id and l.status='waiting'
		and r.live_session_hash=$3 and r.state='running' and r.live_started_at is null
		and r.deadline_at>$4 and r.live_seen_at>$5
		returning r.id,r.live_notify_plan`, taskID, userID, session, now, now.Add(-liveScheduleHeartbeat)).Scan(&runID, &plan)
	if errors.Is(err, pgx.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	if plan != nil {
		if err := queueScheduleFeishu(ctx, tx, runID, userID, "start", plan.startMessage(now, ""), ""); err != nil {
			return err
		}
	}
	return tx.Commit(ctx)
}
