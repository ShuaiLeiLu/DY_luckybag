package main

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"slices"
	"time"

	"github.com/jackc/pgx/v5"
)

type localBagSyncSelection struct {
	id        int64
	target    string
	restCycle *int64
}

type localBagSyncFailure struct {
	TaskID  int64  `json:"taskId"`
	Code    int    `json:"code"`
	Message string `json:"message"`
}

type localBagSyncBatchResult struct {
	Updated []int64               `json:"updated"`
	Skipped []localBagSyncFailure `json:"skipped"`
}

func readLocalBagSyncSelections(input map[string]any) ([]localBagSyncSelection, bool, *localBagSyncFailure) {
	if input["tasks"] != nil {
		rows, ok := input["tasks"].([]any)
		if !ok || input["taskId"] != nil || input["target"] != nil || input["restCycle"] != nil {
			return nil, true, &localBagSyncFailure{Code: 400, Message: "请提供要同步的测试任务列表"}
		}
		seen := make(map[int64]int64, len(rows))
		selections := make([]localBagSyncSelection, 0, len(rows))
		for _, value := range rows {
			fields, _ := value.(map[string]any)
			id, ok := readID(fields["id"])
			if !ok {
				return nil, true, &localBagSyncFailure{Code: 400, Message: "测试任务编号无效"}
			}
			selection := localBagSyncSelection{id: id}
			var cycle int64
			if fields["restCycle"] != nil {
				cycle, ok = readID(fields["restCycle"])
				if !ok {
					return nil, true, &localBagSyncFailure{Code: 400, Message: "休息轮次无效"}
				}
				selection.target, selection.restCycle = "rest", &cycle
			}
			if prior, exists := seen[id]; exists {
				if prior != cycle {
					return nil, true, &localBagSyncFailure{Code: 400, Message: "同一任务的同步阶段不一致"}
				}
				continue
			}
			seen[id] = cycle
			selections = append(selections, selection)
		}
		slices.SortFunc(selections, func(left, right localBagSyncSelection) int { return cmp.Compare(left.id, right.id) })
		return selections, true, nil
	}
	target, _ := input["target"].(string)
	if input["target"] != nil && target != "main" && target != "rest" {
		return nil, false, &localBagSyncFailure{Code: 400, Message: "请选择要同步的主任务或临时任务"}
	}
	id, ok := readID(input["taskId"])
	if !ok {
		return nil, false, &localBagSyncFailure{Code: 400, Message: "请指定测试任务和已保存的模板"}
	}
	selection := localBagSyncSelection{id: id, target: target}
	if target == "rest" && input["restCycle"] != nil {
		cycle, _ := readID(input["restCycle"])
		selection.restCycle = &cycle
	}
	return []localBagSyncSelection{selection}, false, nil
}

func (s *server) syncTestTaskTemplate(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	if input["mode"] != localBagMode {
		write(w, response{Code: 501, Message: "当前服务支持同步本机测试任务"})
		return
	}
	templateID, ok := readID(input["templateId"])
	if !ok {
		write(w, response{Code: 400, Message: "请指定测试任务和已保存的模板"})
		return
	}
	selections, batch, problem := readLocalBagSyncSelections(input)
	if problem != nil {
		write(w, response{Code: problem.Code, Message: problem.Message})
		return
	}
	ctx, user := r.Context(), currentUser(r)
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	template, err := scanTemplate(tx.QueryRow(ctx, "select "+templateColumns+" from task_templates where id=$1 and username=$2", templateID, user.UserName), false)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	config, err := decodeLocalBagConfig(template.Payload)
	if err != nil {
		write(w, response{Code: 400, Message: "模板内容必须是 JSON 对象"})
		return
	}
	if batch {
		if err := lockTaskSchedules(ctx, tx); err != nil {
			serverError(w, err)
			return
		}
	}
	var single localBagTask
	result := localBagSyncBatchResult{Updated: []int64{}, Skipped: []localBagSyncFailure{}}
	for _, selection := range selections {
		updated, problem, err := applyLocalBagTemplate(ctx, tx, user, selection, batch, template, config)
		if err != nil {
			serverError(w, err)
			return
		}
		if problem != nil {
			if !batch {
				write(w, response{Code: problem.Code, Message: problem.Message})
				return
			}
			result.Skipped = append(result.Skipped, *problem)
			continue
		}
		if batch {
			result.Updated = append(result.Updated, updated.ID)
		} else {
			single = updated
		}
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	if batch {
		write(w, response{Code: 200, Data: result})
	} else {
		write(w, response{Code: 200, Data: single})
	}
}

func activeLocalRestCycle(cycle *localBagCycle, hasTemplate bool, now time.Time) bool {
	return cycle != nil && cycle.Filling && cycle.ResumeAt != nil && now.Before(*cycle.ResumeAt) && hasTemplate
}

func applyLocalBagTemplate(ctx context.Context, tx pgx.Tx, user localUser, selection localBagSyncSelection, batch bool, template taskTemplate, config map[string]any) (localBagTask, *localBagSyncFailure, error) {
	var raw json.RawMessage
	var priorRest, activeRest *localBagRestTemplate
	var deadline *time.Time
	task, err := scanLocalBagTask(tx.QueryRow(ctx, "select "+localTaskColumns+`,config,rest_template,active_rest_template,schedule_deadline
		from test_bag_tasks where id=$1 and user_id=$2 for update`, selection.id, user.UserID), &raw, &priorRest, &activeRest, &deadline)
	if errors.Is(err, pgx.ErrNoRows) {
		return task, &localBagSyncFailure{TaskID: selection.id, Code: 404, Message: "测试任务不存在"}, nil
	}
	if err != nil {
		return task, nil, err
	}
	now := time.Now()
	if task.Status != "running" || (deadline != nil && !now.Before(*deadline)) {
		return task, &localBagSyncFailure{TaskID: task.ID, Code: 409, Message: "任务已结束"}, nil
	}
	inRest := activeLocalRestCycle(task.Progress.Cycle, priorRest != nil || activeRest != nil, now)
	if selection.target == "rest" {
		if !inRest {
			return task, &localBagSyncFailure{TaskID: task.ID, Code: 409, Message: "当前没有可同步的临时任务"}, nil
		}
		if selection.restCycle != nil && *selection.restCycle != task.Progress.Cycle.Completed {
			return task, &localBagSyncFailure{TaskID: task.ID, Code: 409, Message: "休息轮次已变化，请重新选择临时任务"}, nil
		}
	} else if batch && inRest {
		return task, &localBagSyncFailure{TaskID: task.ID, Code: 409, Message: "任务已进入临时阶段，请刷新后重新选择"}, nil
	}
	task.activeRest = activeRest
	primary, nextRest, next := template, priorRest, now
	if selection.target == "rest" {
		primary = taskTemplate{ID: task.TemplateID, Name: task.TemplateName, Payload: raw}
		task.syncActiveRest(template, config, now)
		if priorRest != nil {
			configuredID := priorRest.ID
			if configuredID == 0 {
				base, err := decodeLocalBagConfig(raw)
				if err != nil {
					return task, nil, err
				}
				configuredID, err = resolveTemplateReferenceID(ctx, tx, user.UserName, restTemplateReference(base))
				if err != nil {
					return task, nil, err
				}
			}
			if configuredID == template.ID {
				nextRest = task.activeRest
			}
		}
	} else {
		previousConfig, err := decodeLocalBagConfig(raw)
		if err != nil {
			return task, nil, err
		}
		if _, hasCycle := config["cycleCount"].(map[string]any); hasCycle && task.Progress.Cycle == nil {
			task.Progress.Cycle = &localBagCycle{localBagRoundWindow: task.currentRound()}
			task.Progress.Round = nil
		}
		if task.Progress.Cycle != nil {
			nextRest, err = loadLocalRestTemplate(ctx, tx, user.UserName, config)
			if err != nil {
				return task, nil, err
			}
			if task.activeRest == nil && inRest {
				task.activeRest = priorRest
			}
		}
		task.switchMainKind(localBagKind(config), now)
		task.retryMainMatch()
		next = task.rescheduleRest(previousConfig, config, now)
	}
	if deadline != nil && deadline.Before(next) {
		next = *deadline
	}
	updated, err := scanLocalBagTask(tx.QueryRow(ctx, `update test_bag_tasks
		set template_id=$2,template_name=$3,config=$4,progress=$5,rest_template=$6,active_rest_template=$7,updated_at=$8,next_at=$9
		where id=$1 returning `+localTaskColumns, task.ID, primary.ID, primary.Name, primary.Payload, task.Progress, nextRest, task.activeRest, now, next))
	return updated, nil, err
}

type localBagSyncCandidate struct {
	ID        int64   `json:"id"`
	Name      string  `json:"name"`
	Group     *string `json:"group,omitempty"`
	RestCycle *int64  `json:"restCycle,omitempty"`
}

func (s *server) listLocalBagSyncCandidates(w http.ResponseWriter, r *http.Request) {
	rows, err := s.db.Query(r.Context(), `select id,template_name,schedule_group,progress->'cycle',
		coalesce(active_rest_template->>'name',rest_template->>'name'),rest_template is not null or active_rest_template is not null
		from test_bag_tasks where user_id=$1 and status='running' and (schedule_deadline is null or schedule_deadline>now())
		order by id`, currentUser(r).UserID)
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	result := make([]localBagSyncCandidate, 0)
	now := time.Now()
	for rows.Next() {
		var candidate localBagSyncCandidate
		var cycle *localBagCycle
		var restName *string
		var hasTemplate bool
		if err := rows.Scan(&candidate.ID, &candidate.Name, &candidate.Group, &cycle, &restName, &hasTemplate); err != nil {
			serverError(w, err)
			return
		}
		if activeLocalRestCycle(cycle, hasTemplate, now) {
			candidate.RestCycle = &cycle.Completed
			if restName != nil {
				candidate.Name = *restName
			}
		}
		result = append(result, candidate)
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: result})
}

func (task *localBagTask) syncActiveRest(template taskTemplate, config map[string]any, now time.Time) {
	fill := task.Progress.Fill
	if fill == nil {
		fill = &localBagRestProgress{localBagRunProgress: newLocalBagRun(config)}
		task.Progress.Fill = fill
	} else if kind := localBagKind(config); fill.Kind != kind {
		var active *localBagRoundWindow
		if !fill.StartedAt.IsZero() {
			window := fill.localBagRoundWindow
			active = &window
		}
		fill.localBagRoundWindow = fill.switchKind(kind, active, now)
	}
	fill.retryMatch(&fill.localBagRoundWindow)
	fill.TemplateID, fill.TemplateName = template.ID, template.Name
	task.activeRest = &localBagRestTemplate{ID: template.ID, Name: template.Name, Config: template.Payload}
}

func (task *localBagTask) retryMainMatch() {
	progress := &task.Progress
	if progress.MatchStatus != "no_match" {
		return
	}
	if cycle := progress.Cycle; cycle != nil {
		if cycle.ResumeAt == nil {
			progress.retryMatch(&cycle.localBagRoundWindow)
		}
		return
	}
	window := task.currentRound()
	progress.retryMatch(&window)
	progress.Round = &window
}

func (task *localBagTask) rescheduleRest(previous, config map[string]any, now time.Time) time.Time {
	cycle := task.Progress.Cycle
	if cycle == nil || cycle.ResumeAt == nil || !now.Before(*cycle.ResumeAt) {
		return now
	}
	if cycle.RestStartedAt == nil {
		if oldDuration := localBagRestDuration(previous, task.Progress.Reason); oldDuration > 0 {
			start := cycle.ResumeAt.Add(-oldDuration)
			cycle.RestStartedAt = &start
		}
	}
	if duration, configured := localBagRestSetting(config, task.Progress.Reason); configured && cycle.RestStartedAt != nil {
		end := cycle.RestStartedAt.Add(duration)
		if duration == 0 {
			end = now
		}
		cycle.ResumeAt = &end
		if fill := task.Progress.Fill; cycle.Filling && fill != nil && !now.Before(end) {
			fill.endRound(now)
		}
	}
	if !cycle.Filling && now.Before(*cycle.ResumeAt) {
		return *cycle.ResumeAt
	}
	return now
}
