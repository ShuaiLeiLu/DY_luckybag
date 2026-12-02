package main

import (
	"context"
	"errors"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
)

const legacyTaskPlansKey = "scheduled_tasks_v1"
const legacyTaskRunsKey = "scheduled_task_runs_v1"

type legacyScheduleImportResult struct {
	Plans          int `json:"plans"`
	DuplicatePlans int `json:"duplicatePlans"`
	Conflicts      int `json:"conflicts"`
	Unresolved     int `json:"unresolved"`
	InvalidPlans   int `json:"invalidPlans"`
	Runs           int `json:"runs"`
	DuplicateRuns  int `json:"duplicateRuns"`
	UnmatchedRuns  int `json:"unmatchedRuns"`
	InvalidRuns    int `json:"invalidRuns"`
}

func (s *server) importLegacyTaskSchedules(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	plans, planOK := values[legacyTaskPlansKey].([]any)
	runs, runOK := values[legacyTaskRunsKey].([]any)
	if (!planOK && !runOK) || (!planOK && values[legacyTaskPlansKey] != nil) || (!runOK && values[legacyTaskRunsKey] != nil) {
		write(w, response{Code: 400, Message: "文件缺少有效的旧版计划或运行记录数组"})
		return
	}
	result, err := s.restoreLegacyTaskSchedules(r.Context(), currentUser(r), plans, runs, time.Now())
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: result})
}

func parseLegacySchedulePlan(fields map[string]any) (taskSchedule, bool) {
	plan, err := readTaskScheduleFields(fields, nil)
	if err != nil {
		return taskSchedule{}, false
	}
	ref, _ := fields["templateId"].(string)
	if ref == "" || !historyText(ref, 120) {
		return taskSchedule{}, false
	}
	if revision, ok := readID(fields["revision"]); ok && revision <= 1<<31-1 {
		plan.Revision = int(revision)
	} else {
		plan.Revision = 1
	}
	plan.TemplateRef = ref
	return plan, true
}

func (s *server) restoreLegacyTaskSchedules(ctx context.Context, user localUser, plans, runs []any, now time.Time) (legacyScheduleImportResult, error) {
	var result legacyScheduleImportResult
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return result, err
	}
	defer tx.Rollback(ctx)
	if err := lockTaskSchedules(ctx, tx); err != nil {
		return result, err
	}
	rows, err := tx.Query(ctx, "select "+taskScheduleColumns+",legacy_id from local_task_schedules where user_id=$1 and legacy_id is not null", user.UserID)
	if err != nil {
		return result, err
	}
	known := make(map[string]taskSchedule)
	for rows.Next() {
		var id string
		plan, err := scanTaskSchedule(rows, &id)
		if err != nil {
			rows.Close()
			return result, err
		}
		known[id] = plan
	}
	if err := rows.Err(); err != nil {
		return result, err
	}
	added := make([]taskSchedule, 0)
	for _, raw := range plans {
		fields, _ := raw.(map[string]any)
		id, _ := fields["id"].(string)
		if id == "" || !historyText(id, 120) {
			result.InvalidPlans++
			continue
		}
		if _, present := known[id]; present {
			result.DuplicatePlans++
			continue
		}
		plan, valid := parseLegacySchedulePlan(fields)
		if !valid {
			result.InvalidPlans++
			continue
		}
		plan.UserID = user.UserID
		if err := checkTaskScheduleOverlap(ctx, tx, plan); err != nil {
			var problem taskScheduleError
			if errors.As(err, &problem) && problem.code == http.StatusConflict {
				result.Conflicts++
				continue
			}
			return result, err
		}
		if err := tx.QueryRow(ctx, `insert into local_task_schedules
            (user_id,name,group_ids,template_id,start_minute,end_minute,enabled,revision,template_ref,legacy_id,execution)
            values($1,$2,$3,0,$4,$5,$6,$7,$8,$9,$10) returning id`, user.UserID, plan.Name, plan.GroupIDs, plan.StartMinute,
			plan.EndMinute, plan.Enabled, plan.Revision, plan.TemplateRef, id, liveScheduleExecution).Scan(&plan.ID); err != nil {
			return result, err
		}
		known[id] = plan
		added = append(added, plan)
		result.Plans++
		template, err := readScheduledTemplate(ctx, tx, user.UserName, plan)
		if errors.Is(err, pgx.ErrNoRows) {
			result.Unresolved++
		} else if err != nil {
			return result, err
		} else if !supportsScheduledTemplate(template) {
			result.Unresolved++
		}
	}
	for _, raw := range runs {
		fields, _ := raw.(map[string]any)
		id, _ := fields["id"].(string)
		parent, _ := fields["scheduleId"].(string)
		if id == "" || !historyText(id, 120) || parent == "" || !historyText(parent, 120) {
			result.InvalidRuns++
			continue
		}
		plan, matched := known[parent]
		if !matched {
			result.UnmatchedRuns++
			continue
		}
		count, valid, err := writeLegacyScheduleRun(ctx, tx, plan, id, fields)
		if err != nil {
			return result, err
		}
		if !valid {
			result.InvalidRuns++
		} else if count == 0 {
			result.DuplicateRuns++
		} else {
			result.Runs++
		}
	}
	for _, plan := range added {
		if plan.Enabled && !now.Before(reportSlot(now, plan.StartMinute)) {
			day := taskScheduleDay(now)
			run, err := latestTaskScheduleRun(ctx, tx, plan.ID, day)
			if err != nil {
				return result, err
			}
			if run.ID == 0 {
				if _, err := writeTaskScheduleRun(ctx, tx, plan.ID, day, reportSlot(now, plan.EndMinute), "skipped", "启动时已错过开始时间"); err != nil {
					return result, err
				}
			}
		}
	}
	return result, tx.Commit(ctx)
}

func writeLegacyScheduleRun(ctx context.Context, tx pgx.Tx, plan taskSchedule, id string, fields map[string]any) (int64, bool, error) {
	day, _ := fields["day"].(string)
	date, dayErr := time.ParseInLocation("2006-01-02", day, beijingZone)
	created, _ := fields["createdAt"].(string)
	recordedAt, dateErr := time.Parse(time.RFC3339Nano, created)
	state, _ := fields["status"].(string)
	message, _ := fields["message"].(string)
	if dayErr != nil || dateErr != nil || !historyText(message, 4000) {
		return 0, false, nil
	}
	switch state {
	case "starting", "running", "stopping":
		state, message = "interrupted", "程序已重启，本时段不自动恢复"
	case "completed", "skipped", "failed", "interrupted":
	default:
		return 0, false, nil
	}
	deadline := reportSlot(date, plan.EndMinute)
	if millis, valid := readID(fields["deadlineAt"]); valid && millis <= 253402300799999 {
		deadline = time.UnixMilli(millis)
	}
	result, err := tx.Exec(ctx, `insert into local_task_schedule_runs
        (schedule_id,run_day,deadline_at,state,message,legacy_id,legacy_created_at,superseded)
        values($1,$2::date,$3,$4,$5,$6,$7,exists (select 1 from local_task_schedule_runs
            where schedule_id=$1 and run_day=$2::date and superseded))
        on conflict do nothing`, plan.ID, day, deadline, state, message, id, recordedAt)
	return result.RowsAffected(), true, err
}
