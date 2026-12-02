package main

import (
	"cmp"
	"context"
	"errors"
	"maps"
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

func readLocalBagSyncSelections(input map[string]any) ([]localBagSyncSelection, bool, *localBagSyncFailure) {
	if input["tasks"] != nil {
		rows, ok := input["tasks"].([]any)
		if !ok || input["taskId"] != nil || input["target"] != nil || input["restCycle"] != nil {
			return nil, true, &localBagSyncFailure{Code: 400, Message: "请提供要同步的直播任务列表"}
		}
		seen := make(map[int64]int64, len(rows))
		selections := make([]localBagSyncSelection, 0, len(rows))
		for _, value := range rows {
			fields, _ := value.(map[string]any)
			id, ok := readID(fields["id"])
			if !ok {
				return nil, true, &localBagSyncFailure{Code: 400, Message: "直播任务编号无效"}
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
		return nil, false, &localBagSyncFailure{Code: 400, Message: "请指定直播任务和已保存的模板"}
	}
	selection := localBagSyncSelection{id: id, target: target}
	if target == "rest" && input["restCycle"] != nil {
		cycle, _ := readID(input["restCycle"])
		selection.restCycle = &cycle
	}
	return []localBagSyncSelection{selection}, false, nil
}

type liveLotteryTemplateChange struct {
	Template         localBagRestTemplate  `json:"template"`
	FutureRest       *localBagRestTemplate `json:"futureRest,omitempty"`
	RestCycle        *int64                `json:"restCycle,omitempty"`
	BeforeAssignment bool                  `json:"beforeAssignment,omitempty"`
}

type liveLotteryTemplateSyncResult struct {
	Updated []int64               `json:"updated"`
	Queued  []int64               `json:"queued"`
	Skipped []localBagSyncFailure `json:"skipped"`
}

var errLiveLotteryTemplateChanged = errors.New("直播任务的模板或阶段已改变")

func loadLiveRestTemplate(ctx context.Context, db templateReferenceReader, username string, config map[string]any) (*localBagRestTemplate, error) {
	if _, cycles := config["cycleCount"].(map[string]any); !cycles {
		return nil, nil
	}
	rest, err := loadLocalRestTemplate(ctx, db, username, config)
	if err != nil || rest == nil {
		return rest, err
	}
	fillConfig, err := decodeLocalBagConfig(rest.Config)
	if err != nil || validateLiveBrowserTemplate(taskTemplate{Payload: rest.Config}, taskTypeValue(fillConfig), true) != nil {
		return nil, nil
	}
	return rest, nil
}

func (s *server) syncLiveTemplate(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	templateID, ok := readID(input["templateId"])
	if input["boundTemplateRevision"] != nil {
		revision, valid := readID(input["boundTemplateRevision"])
		if !ok || !valid || input["tasks"] != nil || input["taskId"] != nil || input["target"] != nil || input["restCycle"] != nil {
			write(w, response{Code: 400, Message: "请提供已保存的模板及版本"})
			return
		}
		result, err := s.syncBoundLiveTemplate(r.Context(), currentUser(r), templateID, revision)
		var invalid *liveLotteryStartError
		switch {
		case errors.As(err, &invalid):
			write(w, response{Code: invalid.code, Message: invalid.message})
		case err != nil:
			serverError(w, err)
		default:
			write(w, response{Code: 200, Data: result})
		}
		return
	}
	selections, batch, problem := readLocalBagSyncSelections(input)
	if !ok || problem != nil || len(selections) == 0 {
		write(w, response{Code: 400, Message: "请选择直播任务和已保存的模板"})
		return
	}
	ctx, user := r.Context(), currentUser(r)
	template, err := scanTemplate(s.db.QueryRow(ctx, "select "+templateColumns+" from task_templates where id=$1 and username=$2", templateID, user.UserName), false)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	change, err := liveTemplateChange(ctx, s.db, user.UserName, template)
	var invalid *liveLotteryStartError
	if errors.As(err, &invalid) {
		write(w, response{Code: invalid.code, Message: invalid.message})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	result := liveLotteryTemplateSyncResult{Updated: []int64{}, Queued: []int64{}, Skipped: []localBagSyncFailure{}}
	for _, selection := range selections {
		queued := false
		_, err := s.changeLiveLotteryTask(ctx, user.UserID, selection.id, func(_ pgx.Tx, task *liveLotteryTask, previous map[string]any, now time.Time) error {
			var err error
			queued, err = task.syncTemplate(change, selection, previous, now)
			return err
		})
		if errors.Is(err, pgx.ErrNoRows) {
			err = &liveLotteryStartError{404, "直播任务不存在"}
		}
		var invalid *liveLotteryStartError
		switch {
		case errors.As(err, &invalid):
			if !batch {
				write(w, response{Code: invalid.code, Message: invalid.message})
				return
			}
			result.Skipped = append(result.Skipped, localBagSyncFailure{TaskID: selection.id, Code: invalid.code, Message: invalid.message})
		case err != nil:
			serverError(w, err)
			return
		case queued:
			result.Queued = append(result.Queued, selection.id)
		default:
			result.Updated = append(result.Updated, selection.id)
		}
	}
	write(w, response{Code: 200, Data: result})
}

func liveTemplateChange(ctx context.Context, db templateReferenceReader, username string, template taskTemplate) (liveLotteryTemplateChange, error) {
	config, err := decodeLocalBagConfig(template.Payload)
	kind := taskTypeValue(config)
	if err != nil || (kind != "lottery" && kind != "redBag") || validateLiveBrowserTemplate(template, kind, true) != nil {
		return liveLotteryTemplateChange{}, &liveLotteryStartError{400, "请选择可连续执行的免费福袋或红包模板"}
	}
	rest, err := loadLiveRestTemplate(ctx, db, username, config)
	return liveLotteryTemplateChange{
		Template:   localBagRestTemplate{ID: template.ID, Name: template.Name, Config: template.Payload},
		FutureRest: rest,
	}, err
}

// A saved revision updates the owner's windows already using that template.
func (s *server) syncBoundLiveTemplate(ctx context.Context, user localUser, templateID, revision int64) (liveLotteryTemplateSyncResult, error) {
	result := liveLotteryTemplateSyncResult{Updated: []int64{}, Queued: []int64{}, Skipped: []localBagSyncFailure{}}
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return result, err
	}
	defer tx.Rollback(ctx)
	template, err := scanTemplate(tx.QueryRow(ctx, "select "+templateColumns+" from task_templates where id=$1 and username=$2 for share", templateID, user.UserName), false)
	if errors.Is(err, pgx.ErrNoRows) {
		return result, &liveLotteryStartError{404, "模板不存在"}
	}
	if err != nil {
		return result, err
	}
	if int64(template.Revision) != revision {
		return result, &liveLotteryStartError{409, "模板已经更新，请刷新后再同步"}
	}
	rows, err := tx.Query(ctx, `select id from live_lottery_tasks where user_id=$1 and progress is not null
		and status in ('waiting','prepared','joined')
		and (template_id=$2 or pending_template_sync @> jsonb_build_array(jsonb_build_object('template',jsonb_build_object('id',$2::bigint))))
		order by id`, user.UserID, templateID)
	if err != nil {
		return result, err
	}
	ids, err := pgx.CollectRows(rows, pgx.RowTo[int64])
	if err != nil || len(ids) == 0 {
		return result, err
	}
	change, err := liveTemplateChange(ctx, tx, user.UserName, template)
	if err != nil {
		return result, err
	}
	for _, id := range ids {
		task, err := lockLiveLotteryTask(ctx, tx, user.UserID, id)
		if errors.Is(err, pgx.ErrNoRows) {
			continue
		}
		if err != nil {
			return result, err
		}
		boundID := task.TemplateID
		for _, pending := range task.pendingSync {
			if pending.RestCycle == nil {
				boundID = pending.Template.ID
			}
		}
		if boundID != templateID || task.Progress == nil {
			continue
		}
		previous, err := decodeLocalBagConfig(task.configSnapshot)
		if err != nil {
			return result, err
		}
		now := time.Now().UTC()
		queued, err := task.syncTemplate(change, localBagSyncSelection{}, previous, now)
		var invalid *liveLotteryStartError
		if errors.As(err, &invalid) && invalid.code == 409 {
			continue
		}
		if err != nil {
			return result, err
		}
		if err := saveLiveLotteryTask(ctx, tx, user.UserID, task, now); err != nil {
			return result, err
		}
		if queued {
			result.Queued = append(result.Queued, id)
		} else {
			result.Updated = append(result.Updated, id)
		}
	}
	return result, tx.Commit(ctx)
}

func (task *liveLotteryTask) syncTemplate(change liveLotteryTemplateChange, selection localBagSyncSelection, previous map[string]any, now time.Time) (bool, error) {
	if task.Progress == nil || task.scheduleEnded(now) || (task.Status != "waiting" && task.Status != "prepared" && task.Status != "joined") {
		return false, &liveLotteryStartError{409, "直播任务已结束或不支持运行中同步"}
	}
	if selection.target == "rest" {
		if !task.isFilling() || !now.Before(*task.Progress.ResumeAt) || (selection.restCycle != nil && *selection.restCycle != task.Progress.Rounds) {
			return false, &liveLotteryStartError{409, "当前临时模板时段已改变"}
		}
		cycle := task.Progress.Rounds
		change.RestCycle, change.FutureRest = &cycle, nil
	}
	task.pendingSync = slices.DeleteFunc(task.pendingSync, func(existing liveLotteryTemplateChange) bool {
		return (existing.RestCycle == nil) == (change.RestCycle == nil)
	})
	change.BeforeAssignment = task.matchAssignment != nil && !task.matchAssignment.Accepted
	task.pendingSync = append(task.pendingSync, change)
	if task.Status != "waiting" || task.matchAssignment != nil || task.Progress.waitingAfterDraw(now) {
		return true, nil
	}
	_, err := task.advance(previous, now)
	return false, err
}

func (task liveLotteryTask) currentRestTemplate() *localBagRestTemplate {
	if task.activeRest != nil {
		return task.activeRest
	}
	return task.restTemplate
}

// The result stays bound to its original activity. The worker reads the
// current phase's latest wait settings when it starts the post-draw countdown.
func (task liveLotteryTask) afterDrawConfig(main map[string]any) (map[string]any, error) {
	if change := task.pendingActivityChange(); change != nil && !change.BeforeAssignment {
		return decodeLocalBagConfig(change.Template.Config)
	}
	return task.effectiveConfig(main)
}

func (task liveLotteryTask) pendingActivityChange() *liveLotteryTemplateChange {
	filling := task.isFilling()
	for _, change := range slices.Backward(task.pendingSync) {
		if filling {
			if change.RestCycle == nil || *change.RestCycle != task.Progress.Rounds {
				continue
			}
		} else if change.RestCycle != nil {
			continue
		}
		return &change
	}
	return nil
}

func (task liveLotteryTask) matchesTemplateRevision(input map[string]any) bool {
	if task.Progress == nil || task.Progress.TemplateRevision == 0 {
		return input["templateRevision"] == nil
	}
	revision, ok := readID(input["templateRevision"])
	return ok && revision == task.Progress.TemplateRevision
}

func preserveLiveBagRound(previous map[string]any, round **bagRoundState) {
	if *round != nil || taskTypeValue(previous) != "lottery" {
		return
	}
	var slot string
	switch resolveBagPlan(previous).Scope {
	case "freeOnly":
		slot = "free"
	case "fansClubOnly":
		slot = "paid"
	default:
		return
	}
	state := newBagRound()
	state.Slot = &slot
	*round = &state
}

// Between attempts, apply the most recent selection for each target in request order.
func (task *liveLotteryTask) applyPendingTemplateSync(config map[string]any, now time.Time) error {
	progress := task.Progress
	for _, change := range task.pendingSync {
		template := change.Template
		next, err := decodeLocalBagConfig(template.Config)
		if err != nil {
			return err
		}
		kind := taskTypeValue(next)
		if change.RestCycle != nil {
			if !task.isFilling() || progress.Rounds != *change.RestCycle || !now.Before(*progress.ResumeAt) {
				continue
			}
			fill := progress.Fill
			if current := task.currentRestTemplate(); current != nil && fill.TaskType == "lottery" && fill.BagRound == nil {
				if previous, err := decodeLocalBagConfig(current.Config); err == nil {
					preserveLiveBagRound(previous, &fill.BagRound)
				}
			}
			task.activeRest = &template
			progress.creditFillTime(task.TaskType, now)
			if fill.TaskType != kind {
				fill.switchKind(kind, now)
			} else {
				fill.resume(now)
			}
			fill.TemplateName = template.Name
			if task.restTemplate != nil && task.restTemplate.ID == template.ID {
				task.restTemplate = &template
			}
		} else {
			preserveLiveBagRound(config, &progress.BagRound)
			if task.isFilling() {
				task.activeRest = task.currentRestTemplate()
			}
			if task.TaskType != kind {
				progress.switchMainKind(task.TaskType, now)
				task.TaskType = kind
			}
			progress.rescheduleRest(config, next, now)
			task.TemplateID, task.configSnapshot, task.restTemplate = template.ID, template.Config, change.FutureRest
			clear(config)
			maps.Copy(config, next)
		}
		progress.TemplateRevision++
		progress.JoinLimitAfterNext = false
		progress.MatchMessage = ""
		task.Message = ""
	}
	task.pendingSync = nil
	return nil
}

func (progress *liveLotteryProgress) rescheduleRest(previous, next map[string]any, now time.Time) {
	if progress.ResumeAt == nil || !now.Before(*progress.ResumeAt) {
		return
	}
	oldDuration := localBagRestDuration(previous, progress.Reason)
	if progress.RestStartedAt == nil && oldDuration > 0 {
		started := progress.ResumeAt.Add(-oldDuration)
		progress.RestStartedAt = &started
	}
	if duration, configured := localBagRestSetting(next, progress.Reason); configured && progress.RestStartedAt != nil {
		deadline := progress.RestStartedAt.Add(duration)
		if duration == 0 {
			deadline = now
		}
		progress.ResumeAt = &deadline
	}
}
