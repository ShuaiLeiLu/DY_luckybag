package main

import (
	"bytes"
	"context"
	"encoding/json"
	"path/filepath"
	"slices"
	"time"
)

type scheduledBrowserTask struct {
	liveLotteryRunMember
	TemplateID           int64    `json:"templateId"`
	BatchID              int64    `json:"batchId"`
	ProfileID            string   `json:"profileId"`
	Status               string   `json:"status"`
	CollectionProfileIDs []string `json:"collectionProfileIds"`
}

func (workspace *Workspace) startLiveScheduleDispatchLocked(token string) {
	ctx, cancel := context.WithCancel(context.Background())
	changed := make(chan struct{}, 1)
	workspace.liveScheduleCancel = cancel
	workspace.liveScheduleChanged = changed
	go func() {
		for ctx.Err() == nil {
			workspace.dispatchLiveSchedules(ctx, token)
			if !waitLotteryEvent(ctx, 2*time.Second, changed) {
				break
			}
		}
	}()
}

func (workspace *Workspace) clearLiveScheduleDispatchLocked() {
	if workspace.liveScheduleCancel != nil {
		workspace.liveScheduleCancel()
		workspace.liveScheduleCancel = nil
	}
	workspace.liveScheduleChanged = nil
}

func (workspace *Workspace) wakeLiveScheduleDispatchLocked() {
	select {
	case workspace.liveScheduleChanged <- struct{}{}:
	default:
	}
}

func (workspace *Workspace) completeLiveScheduleMutation(ctx context.Context, token string, stoppedRun int64, reply apiResponse) apiResponse {
	workspace.mu.Lock()
	if workspace.token != token {
		workspace.mu.Unlock()
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试"}
	}
	workspace.liveScheduleRevision++
	var stopped []<-chan struct{}
	if stoppedRun > 0 {
		for _, job := range workspace.liveLottery {
			if !job.scheduled || job.scheduleRunID != stoppedRun {
				continue
			}
			if job.started {
				if job.scheduleStopped == nil {
					job.scheduleStopped = make(chan struct{})
				}
				stopped = append(stopped, job.scheduleStopped)
			}
			job.scheduleStopping = true
			workspace.cancelLiveLotteryLocked(job)
		}
	}
	workspace.wakeLiveScheduleDispatchLocked()
	workspace.mu.Unlock()

	for _, done := range stopped {
		select {
		case <-done:
		case <-ctx.Done():
			return apiResponse{Code: 504, Message: "计划已更新，旧任务仍在停止，请刷新计划状态"}
		}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token != token {
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试"}
	}
	return reply
}

func (workspace *Workspace) dispatchLiveSchedules(ctx context.Context, token string) {
	workspace.mu.Lock()
	revision := workspace.liveScheduleRevision
	activeRuns := make([]int64, 0, len(workspace.liveLottery))
	for _, job := range workspace.liveLottery {
		if job.scheduled && job.scheduleRunID > 0 {
			activeRuns = append(activeRuns, job.scheduleRunID)
		}
	}
	workspace.mu.Unlock()
	slices.Sort(activeRuns)
	payload, _ := json.Marshal(struct {
		WaitForWorkerStart bool    `json:"waitForWorkerStart"`
		ActiveWorkerRuns   []int64 `json:"activeWorkerRuns"`
	}{WaitForWorkerStart: true, ActiveWorkerRuns: slices.Compact(activeRuns)})
	reply := workspace.requestWithToken(ctx, "POST", "/api/taskSchedules/liveDispatch", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	var tasks []scheduledBrowserTask
	if reply.Code != 200 || json.Unmarshal(reply.Data, &tasks) != nil {
		return
	}
	home, err := localBrowserHome()
	if err != nil {
		return
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token != token || ctx.Err() != nil || workspace.liveScheduleRevision != revision {
		return
	}
	tasks = slices.DeleteFunc(tasks, func(task scheduledBrowserTask) bool {
		return task.ID <= 0 || task.WindowID <= 0 || task.TemplateID <= 0 || !browserProfileID.MatchString(task.ProfileID)
	})
	active := make(map[int64]bool, len(tasks))
	collectionProfilesByRun := make(map[int64][]string)
	for _, task := range tasks {
		active[task.ID] = true
		if task.CollectionProfileIDs != nil {
			collectionProfilesByRun[task.ScheduleRunID] = task.CollectionProfileIDs
		}
	}
	stoppingSchedules := make(map[int64]bool)
	stoppingWindows := make(map[int64]bool)
	for id, job := range workspace.liveLottery {
		if job.scheduled && !active[id] {
			job.scheduleStopping = true
			workspace.cancelLiveLotteryLocked(job)
			if workspace.liveLottery[id] == job {
				if job.scheduleID > 0 {
					stoppingSchedules[job.scheduleID] = true
				}
				stoppingWindows[job.windowID] = true
			}
		}
	}

	var collectionDirectories []string
	for _, task := range tasks {
		if job := workspace.liveLottery[task.ID]; job != nil {
			job.scheduleDeadline.Store(task.ScheduleDeadline)
		} else if task.Status == "waiting" && !stoppingSchedules[task.ScheduleID] && !stoppingWindows[task.WindowID] {
			directory := filepath.Join(home, "PlaywrightProfiles", task.ProfileID)
			profiles, listed := collectionProfilesByRun[task.ScheduleRunID]
			if listed {
				// The service supplies the full list once per run.
				collectionProfilesByRun[task.ScheduleRunID] = nil
			} else {
				profiles = []string{task.ProfileID}
			}
			for _, profile := range profiles {
				if browserProfileID.MatchString(profile) {
					source := filepath.Join(home, "PlaywrightProfiles", profile)
					if !slices.Contains(collectionDirectories, source) {
						collectionDirectories = append(collectionDirectories, source)
					}
				}
			}
			workspace.launchLiveLotteryLocked(task.liveLotteryRunMember, directory, token, task.TemplateID, task.BatchID, true)
		}
	}
	workspace.startScheduledCollectionLocked(collectionDirectories)
}
