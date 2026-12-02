package main

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"slices"
	"strconv"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

func scheduleMinute(value any) (int, bool) {
	text, _ := value.(string)
	parsed, err := time.Parse("15:04", text)
	return parsed.Hour()*60 + parsed.Minute(), err == nil && parsed.Format("15:04") == text
}

func readTaskSchedule(values map[string]any) (taskSchedule, error) {
	browserGroups, err := readScheduleBrowserGroupIDs(values)
	if err != nil {
		return taskSchedule{}, err
	}
	plan, err := readTaskScheduleFields(values, browserGroups)
	if err != nil {
		return plan, err
	}
	template, ok := readID(values["templateId"])
	if !ok {
		return plan, taskScheduleError{400, "请选择已保存的任务模板"}
	}
	plan.TemplateID = template
	return plan, nil
}

func readScheduleBrowserGroupIDs(values map[string]any) ([]int64, error) {
	input, supplied := values["browserGroupIds"]
	if !supplied {
		return nil, nil
	}
	groups, valid := input.([]any)
	if !valid || len(groups) == 0 || values["groupIds"] != nil {
		return nil, taskScheduleError{400, "请选择至少一个账号分组"}
	}
	seen := make(map[int64]bool)
	ids := make([]int64, 0, len(groups))
	for _, value := range groups {
		id, ok := readID(value)
		if !ok {
			return nil, taskScheduleError{400, "账号分组编号无效"}
		}
		if !seen[id] {
			ids = append(ids, id)
			seen[id] = true
		}
	}
	return ids, nil
}

func readTaskScheduleFields(values map[string]any, browserGroupIDs []int64) (taskSchedule, error) {
	plan := taskSchedule{BrowserGroupIDs: browserGroupIDs, GroupIDs: []string{}, Execution: liveScheduleExecution}
	if raw := values["execution"]; raw != nil {
		execution, ok := raw.(string)
		if !ok || (execution != liveScheduleExecution && execution != "test") {
			return plan, taskScheduleError{400, "请选择有效的执行方式"}
		}
		plan.Execution = execution
	}
	name, _ := values["name"].(string)
	plan.Name = strings.TrimSpace(name)
	if plan.Name == "" || !historyText(plan.Name, 60) {
		return plan, taskScheduleError{400, "任务名称需为 1 至 60 个字符"}
	}
	groups, _ := values["groupIds"].([]any)
	for _, value := range groups {
		group, _ := value.(string)
		group = strings.TrimSpace(group)
		if group != "" && !strings.ContainsRune(group, 0) && !slices.Contains(plan.GroupIDs, group) {
			plan.GroupIDs = append(plan.GroupIDs, group)
		}
	}
	if len(plan.GroupIDs) == 0 && len(plan.BrowserGroupIDs) == 0 {
		return plan, taskScheduleError{400, "请至少选择一个分组"}
	}
	start, validStart := scheduleMinute(values["startTime"])
	end, validEnd := scheduleMinute(values["endTime"])
	if !validStart || !validEnd {
		return plan, taskScheduleError{400, "时间必须为 HH:mm，范围为 00:00 至 23:59"}
	}
	if end == start {
		return plan, taskScheduleError{400, "开始时间和结束时间不能相同"}
	}
	plan.StartMinute, plan.EndMinute = start, end
	plan.Enabled = values["enabled"] != false
	return plan, nil
}

func (s *server) listTaskSchedules(w http.ResponseWriter, r *http.Request) {
	rows, err := s.db.Query(r.Context(), `select s.id,s.user_id,s.name,s.group_ids,coalesce(t.id,s.template_id),s.start_minute,s.end_minute,s.enabled,s.revision,s.template_ref,s.browser_group_ids,s.execution,
        coalesce(t.name,''),case when run.live_cleanup_until>now() then 'stopping'
            else coalesce(run.state,case when s.enabled then 'waiting' else 'disabled' end) end,coalesce(run.message,''),
	    coalesce(tasks.ids,'{}'),coalesce(tasks.groups,'{}'),run.legacy_id is not null,
	    array(select coalesce(g.name,'分组 #' || selected.id || ' 不可用')
	        from unnest(s.browser_group_ids) with ordinality as selected(id,position)
	        left join browser_groups g on g.user_id=s.user_id and g.id=selected.id order by selected.position),
	    (select count(*) from live_lottery_tasks l where l.schedule_run_id=run.id)
        from local_task_schedules s left join lateral (select t.id,t.name from task_templates t where t.username=$2
            and `+taskScheduleTemplateMatch+` order by t.id limit 1) t on true
        left join lateral (select id,state,message,legacy_id,live_cleanup_until from local_task_schedule_runs where schedule_id=s.id
	        and run_day=$3::date and not superseded `+taskScheduleRunOrder+` limit 1) run on true
	    left join lateral (select array_agg(b.id order by b.id) ids,
	        array_agg(coalesce(b.schedule_group,'') order by b.id) groups from test_bag_tasks b where b.schedule_run_id=run.id) tasks on true
        where s.user_id=$1 order by s.id`, currentUser(r).UserID, who(r), taskScheduleDay(time.Now()))
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	plans := make([]taskSchedule, 0)
	for rows.Next() {
		var name, state, message string
		var taskIDs []int64
		var taskGroups []string
		var browserNames []string
		var legacyRun bool
		var liveWindowCount int64
		plan, err := scanTaskSchedule(rows, &name, &state, &message, &taskIDs, &taskGroups, &legacyRun, &browserNames, &liveWindowCount)
		if err != nil {
			serverError(w, err)
			return
		}
		plan.TemplateName, plan.State, plan.Message = name, state, message
		plan.TaskIDs, plan.TaskGroups, plan.LegacyRun = taskIDs, taskGroups, legacyRun
		plan.BrowserGroupNames = browserNames
		plan.LiveWindowCount = liveWindowCount
		plans = append(plans, plan)
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: plans})
}

func (s *server) saveTaskSchedule(w http.ResponseWriter, r *http.Request) {
	s.changeTaskSchedule(w, r, "save")
}

func (s *server) setTaskScheduleEnabled(w http.ResponseWriter, r *http.Request) {
	s.changeTaskSchedule(w, r, "enable")
}

func (s *server) removeTaskSchedule(w http.ResponseWriter, r *http.Request) {
	s.changeTaskSchedule(w, r, "remove")
}

func (s *server) changeTaskSchedule(w http.ResponseWriter, r *http.Request, action string) {
	stoppedRun, err := s.updateTaskSchedule(r.Context(), currentUser(r), action, body(r), time.Now())
	var problem taskScheduleError
	if errors.As(err, &problem) {
		write(w, response{Code: problem.code, Message: problem.text})
	} else if err != nil {
		serverError(w, err)
	} else {
		if stoppedRun > 0 {
			w.Header().Set("X-Zhisuan-Stopped-Schedule-Run", strconv.FormatInt(stoppedRun, 10))
		}
		s.listTaskSchedules(w, r)
	}
}

func (s *server) updateTaskSchedule(ctx context.Context, user localUser, action string, values map[string]any, now time.Time) (int64, error) {
	id, validID := readID(values["id"])
	if (values["id"] != nil || action != "save") && !validID {
		return 0, taskScheduleError{400, "无效的计划编号"}
	}
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return 0, err
	}
	defer tx.Rollback(ctx)
	if err := lockTaskSchedules(ctx, tx); err != nil {
		return 0, err
	}
	var original taskSchedule
	if validID {
		original, err = scanTaskSchedule(tx.QueryRow(ctx, "select "+taskScheduleColumns+" from local_task_schedules where id=$1 and user_id=$2", id, user.UserID))
		if errors.Is(err, pgx.ErrNoRows) {
			return 0, taskScheduleError{404, "计划不存在"}
		}
		if err != nil {
			return 0, err
		}
	}
	if action == "remove" {
		stoppedRun, err := closeCurrentTaskSchedule(ctx, tx, id, "completed", "计划已删除", now)
		if err != nil {
			return 0, err
		}
		if _, err := tx.Exec(ctx, "delete from local_task_schedules where id=$1", id); err != nil {
			return 0, err
		}
		return stoppedRun, tx.Commit(ctx)
	}
	plan := original
	if action == "save" {
		if validID {
			revision, _ := readID(values["revision"])
			if revision != int64(original.Revision) {
				return 0, taskScheduleError{409, "计划已变更，请重新打开编辑"}
			}
		}
		plan, err = readTaskSchedule(values)
		if err != nil {
			return 0, err
		}
		if validID {
			plan.Enabled = original.Enabled
			if values["execution"] == nil {
				plan.Execution = original.Execution
			}
		}
		if original.TemplateRef != "" {
			current, err := readScheduledTemplate(ctx, tx, user.UserName, original)
			if err != nil && !errors.Is(err, pgx.ErrNoRows) {
				return 0, err
			}
			if current.ID == plan.TemplateID {
				plan.TemplateID, plan.TemplateRef = original.TemplateID, original.TemplateRef
			}
		}
	} else {
		enabled, ok := values["enabled"].(bool)
		if !ok {
			return 0, taskScheduleError{400, "无效的启用设置"}
		}
		if enabled == original.Enabled {
			return 0, tx.Commit(ctx)
		}
		plan.Enabled = enabled
	}
	plan.ID, plan.UserID = id, user.UserID
	if action == "save" || plan.Enabled {
		if err := validateTaskSchedule(ctx, tx, user, plan); err != nil {
			return 0, err
		}
	}
	if !validID {
		err = tx.QueryRow(ctx, `insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled,browser_group_ids,execution)
            values($1,$2,$3,$4,$5,$6,$7,coalesce($8::bigint[],'{}'),$9) returning id`, user.UserID, plan.Name, plan.GroupIDs, plan.TemplateID, plan.StartMinute, plan.EndMinute, plan.Enabled, plan.BrowserGroupIDs, plan.Execution).Scan(&plan.ID)
	} else {
		_, err = tx.Exec(ctx, `update local_task_schedules set name=$2,group_ids=$3,template_id=$4,start_minute=$5,end_minute=$6,enabled=$7,template_ref=$8,
            browser_group_ids=coalesce($9::bigint[],'{}'),execution=$10,revision=revision+1 where id=$1`,
			plan.ID, plan.Name, plan.GroupIDs, plan.TemplateID, plan.StartMinute, plan.EndMinute, plan.Enabled, plan.TemplateRef, plan.BrowserGroupIDs, plan.Execution)
	}
	if err != nil {
		return 0, err
	}
	stoppedRun, err := applyTaskScheduleChange(ctx, tx, original, plan, now)
	if err != nil {
		return 0, err
	}
	return stoppedRun, tx.Commit(ctx)
}

func validateTaskSchedule(ctx context.Context, tx pgx.Tx, user localUser, plan taskSchedule) error {
	template, err := readScheduledTemplate(ctx, tx, user.UserName, plan)
	if err != nil {
		if errors.Is(err, pgx.ErrNoRows) {
			return taskScheduleError{400, "任务模板不存在"}
		}
		return err
	}
	if !supportsScheduledTemplate(template) {
		return taskScheduleError{400, "定时任务只支持福袋或红包模板"}
	}
	if plan.Execution == liveScheduleExecution {
		if len(plan.BrowserGroupIDs) == 0 {
			return taskScheduleError{400, "直播定时任务需要本机账号分组"}
		}
		config, _ := decodeLocalBagConfig(template.Payload)
		if err := validateLiveBrowserTemplate(template, taskTypeValue(config), true); err != nil {
			return taskScheduleError{400, err.Error()}
		}
	}
	if len(plan.BrowserGroupIDs) > 0 {
		var found int
		if err := tx.QueryRow(ctx, `select count(*) from browser_groups where user_id=$1 and id=any($2::bigint[])`, plan.UserID, plan.BrowserGroupIDs).Scan(&found); err != nil {
			return err
		}
		if found != len(plan.BrowserGroupIDs) {
			return taskScheduleError{400, "存在不可用的账号分组，请重新选择"}
		}
	}
	return checkTaskScheduleOverlap(ctx, tx, plan)
}

func supportsScheduledTemplate(template taskTemplate) bool {
	config, err := decodeLocalBagConfig(template.Payload)
	if err != nil {
		return false
	}
	kind := taskTypeValue(config)
	return kind == "lottery" || kind == "redBag"
}

func scheduleIntervalsOverlap(aStart, aEnd, bStart, bEnd int) bool {
	expand := func(s, e int) [][2]int {
		if e > s {
			return [][2]int{{s, e}}
		}
		return [][2]int{{s, 1440}, {0, e}}
	}
	for _, a := range expand(aStart, aEnd) {
		for _, b := range expand(bStart, bEnd) {
			if a[0] < b[1] && b[0] < a[1] {
				return true
			}
		}
	}
	return false
}

func checkTaskScheduleOverlap(ctx context.Context, tx pgx.Tx, plan taskSchedule) error {
	if !plan.Enabled {
		return nil
	}
	rows, err := tx.Query(ctx, `select name,start_minute,end_minute from local_task_schedules where user_id=$1 and enabled and id<>$2
        and (group_ids && $3::text[] or browser_group_ids && $4::bigint[]) order by id`,
		plan.UserID, plan.ID, plan.GroupIDs, plan.BrowserGroupIDs)
	if err != nil {
		return err
	}
	defer rows.Close()
	for rows.Next() {
		var conflict string
		var start, end int
		if err := rows.Scan(&conflict, &start, &end); err != nil {
			return err
		}
		if scheduleIntervalsOverlap(plan.StartMinute, plan.EndMinute, start, end) {
			return taskScheduleError{409, fmt.Sprintf("与“%s”的分组运行时段重叠", conflict)}
		}
	}
	return rows.Err()
}

func readScheduledTemplate(ctx context.Context, db templateReferenceReader, username string, plan taskSchedule) (taskTemplate, error) {
	return scanTemplate(db.QueryRow(ctx, `select t.id,t.name,t.payload,t.revision,t.created_at,t.updated_at,t.template_ref from task_templates t
        cross join (select $2::bigint template_id,$3::text template_ref) s
        where t.username=$1 and `+taskScheduleTemplateMatch+` order by t.id limit 1`, username, plan.TemplateID, plan.TemplateRef), false)
}
