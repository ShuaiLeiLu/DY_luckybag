package main

import (
	"bytes"
	"context"
	"encoding/json"
	"log"
	"sync/atomic"
	"time"
)

type workspaceLiveLottery struct {
	id               int64
	windowID         int64
	batchID          int64
	scheduled        bool
	scheduleID       int64
	scheduleRunID    int64
	scheduleStopping bool
	scheduleStopped  chan struct{}
	scheduleDeadline atomic.Pointer[time.Time]
	cancel           context.CancelFunc
	accountSession   *liveAccountSession
	collectionKinds  collectionKinds
	matchChanged     chan struct{}
	start            func()
	started          bool
	running          bool
}

type liveLotteryRunMember struct {
	ID               int64      `json:"id"`
	ScheduleID       int64      `json:"scheduleId,omitempty"`
	ScheduleRunID    int64      `json:"scheduleRunId,omitempty"`
	WindowID         int64      `json:"windowId"`
	TemplateID       int64      `json:"templateId"`
	TaskType         string     `json:"taskType"`
	RestTaskType     string     `json:"restTaskType"`
	ScheduleDeadline *time.Time `json:"scheduleDeadline"`
}

type liveLotteryTaskState struct {
	ID                  int64      `json:"id"`
	TemplateID          int64      `json:"templateId"`
	Status              string     `json:"status"`
	TaskType            string     `json:"taskType"`
	RestTaskType        string     `json:"restTaskType"`
	ScheduleDeadline    *time.Time `json:"scheduleDeadline"`
	CloseBrowser        bool       `json:"closeBrowser,omitempty"`
	BrowserRetrySeconds int64      `json:"browserRetrySeconds,omitempty"`
	OfflineAction       string     `json:"offlineStopAction,omitempty"`
	Progress            *struct {
		TemplateRevision int64      `json:"templateRevision"`
		ResumeAt         *time.Time `json:"resumeAt"`
		RestCloseBrowser bool       `json:"restCloseBrowser"`
		AfterDrawUntil   *time.Time `json:"afterDrawUntil"`
		LastResult       string     `json:"lastResult"`
		Fill             *struct {
			TaskType      string     `json:"taskType"`
			BlockedAt     *time.Time `json:"blockedAt"`
			RoundRevision int64      `json:"roundRevision"`
		} `json:"fill"`
	} `json:"progress"`
}

func (state liveLotteryTaskState) activityScope() (phase, kind string) {
	if state.Progress != nil && state.Progress.ResumeAt != nil && state.Progress.Fill != nil {
		return "rest", state.Progress.Fill.TaskType
	}
	return "main", state.TaskType
}

func taskCollectionKinds(main, rest string) collectionKinds {
	var kinds collectionKinds
	for _, kind := range []string{main, rest} {
		switch kind {
		case "lottery":
			kinds |= collectLottery
		case "redBag":
			kinds |= collectRedBag
		}
	}
	if main != "lottery" && main != "redBag" {
		return collectLottery | collectRedBag
	}
	return kinds
}

func (state liveLotteryTaskState) recheckDelay() time.Duration {
	if state.Progress != nil && state.Progress.ResumeAt != nil {
		return max(100*time.Millisecond, min(time.Until(*state.Progress.ResumeAt), 5*time.Second))
	}
	return 5 * time.Second
}

func (workspace *Workspace) wakeSyncedMatches(data json.RawMessage) {
	var result struct{ Updated []int64 }
	if json.Unmarshal(data, &result) != nil {
		return
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	for _, id := range result.Updated {
		if job := workspace.liveLottery[id]; job != nil && job.matchChanged != nil {
			close(job.matchChanged)
			job.matchChanged = make(chan struct{})
		}
	}
}

func (workspace *Workspace) matchChange(job *workspaceLiveLottery) <-chan struct{} {
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	return job.matchChanged
}

func (room taskRoom) browserTaskDeadline(preparation apiResponse) func(time.Time) time.Time {
	var state liveLotteryTaskState
	var restDeadline *time.Time
	if json.Unmarshal(preparation.Data, &state) == nil {
		if phase, _ := state.activityScope(); phase == "rest" && !room.finishTemporaryRound {
			restDeadline = state.Progress.ResumeAt
		}
	}
	return func(expires time.Time) time.Time {
		scheduled := state.ScheduleDeadline
		if room.scheduleDeadline != nil {
			if updated := room.scheduleDeadline(); updated != nil {
				scheduled = updated
			}
		}
		if scheduled != nil {
			expires = minTime(expires, *scheduled)
		}
		if restDeadline != nil {
			expires = minTime(expires, *restDeadline)
		}
		return expires
	}
}

func (workspace *Workspace) liveLotteryRequest(ctx context.Context, token, action string, values map[string]any) apiResponse {
	if values == nil {
		values = map[string]any{}
	}
	body, err := json.Marshal(values)
	if err != nil {
		return apiResponse{Code: 400, Message: "直播任务请求无效"}
	}
	return workspace.requestWithToken(ctx, "POST", "/api/manager/"+action, "application/json", bytes.NewReader(body), 5*time.Second, token)
}

func (workspace *Workspace) executeLiveLotteryTask(lifetime context.Context, job *workspaceLiveLottery, directory, token string, windowID, templateID int64) {
	runner := newLiveTaskRunner(workspace, lifetime, job, directory, token, windowID, templateID)
	defer func() {
		workspace.mu.Lock()
		defer workspace.mu.Unlock()
		workspace.finishLiveLotteryLocked(job)
	}()
	defer runner.stopRun()
	defer runner.closeOnExit()

	matchRetryDelay := initialMatchRetryDelay
	var matchTemplateRevision int64
	statusInput := map[string]any{"id": job.id}
	if job.scheduled && job.scheduleRunID > 0 {
		statusInput["scheduleWorkerStarted"] = true
	}
	for runner.check() == nil {
		matchChanged := workspace.matchChange(job)
		status := workspace.liveLotteryRequest(runner.ctx, token, "liveLotteryStatus", statusInput)
		var current liveLotteryTaskState
		if status.Retryable {
			waitLotteryTick(runner.ctx, 5*time.Second)
			continue
		}
		delete(statusInput, "scheduleWorkerStarted")
		if status.Code != 200 || json.Unmarshal(status.Data, &current) != nil || current.ID != job.id || current.Status != "waiting" {
			return
		}
		var liveState *liveLotteryTaskState
		if current.Progress != nil {
			if until := current.Progress.AfterDrawUntil; until != nil {
				if remaining := time.Until(*until); remaining > 0 {
					if !waitLotteryTick(runner.ctx, remaining) {
						return
					}
					continue
				}
			}
			next := runner.updateStage("next", runner.nextMatchMessage, nil, nil)
			if next.Retryable {
				waitLotteryTick(runner.ctx, 5*time.Second)
				continue
			}
			runner.nextMatchMessage = ""
			current = liveLotteryTaskState{}
			if next.Code != 200 || json.Unmarshal(next.Data, &current) != nil || current.ID != job.id || current.Status != "waiting" || current.Progress == nil {
				return
			}
			if until := current.Progress.AfterDrawUntil; until != nil && time.Now().Before(*until) {
				continue
			}
			if runner.closeAfterWait {
				runner.closeAfterWait = false
				if err := workspace.browsers.closeTaskBrowser(directory, runner.page, runner.check); err != nil && runner.ctx.Err() == nil {
					log.Printf("close settled activity browser: %v", err)
				}
			}
			if current.Progress.ResumeAt != nil && (current.Progress.Fill == nil || current.Progress.Fill.BlockedAt != nil) {
				if current.Progress.Fill == nil && !runner.yieldedSlot {
					if current.Progress.RestCloseBrowser {
						runner.closeRoundBrowser()
					}
					runner.yieldedSlot = workspace.yieldLiveLotterySlot(job)
				}
				waitLotteryTick(runner.ctx, current.recheckDelay())
				continue
			}
			liveState = &current
			runner.templateRevision = current.Progress.TemplateRevision
			if matchTemplateRevision != runner.templateRevision {
				matchTemplateRevision = runner.templateRevision
				matchRetryDelay = initialMatchRetryDelay
			}
		}
		nextPhase, nextKind := current.activityScope()
		needed := taskCollectionKinds(current.TaskType, current.RestTaskType)
		if nextPhase == "rest" {
			needed |= taskCollectionKinds(nextKind, "")
		}
		workspace.mu.Lock()
		job.collectionKinds = needed
		workspace.mu.Unlock()
		var nextFillRoundRevision int64
		if nextPhase == "rest" {
			nextFillRoundRevision = current.Progress.Fill.RoundRevision
		}
		phaseChanged := runner.phase != "" && runner.phase != nextPhase
		newFillRound := runner.phase == "rest" && nextPhase == "rest" && runner.fillRoundRevision != nextFillRoundRevision
		if runner.yieldedSlot || (runner.managed && (phaseChanged || newFillRound)) {
			if runner.phase == "rest" && nextPhase == "main" {
				runner.closeRoundBrowser()
			}
			if !workspace.requeueLiveLotterySlot(runner.ctx, job, nextPhase == "rest") {
				return
			}
			runner.yieldedSlot = false
			runner.phase, runner.actualKind = nextPhase, nextKind
			runner.fillRoundRevision = nextFillRoundRevision
			continue
		}
		runner.phase, runner.actualKind = nextPhase, nextKind
		runner.fillRoundRevision = nextFillRoundRevision
		var assignment taskRoomAssignment
		var reply apiResponse
		if runner.browserClosedForNoMatch {
			assignment, reply = runner.requestRoom(liveState)
		}
		if !runner.browserStarted && (!runner.browserClosedForNoMatch || assignment.matched()) {
			switch runner.ensureBrowserReady() {
			case browserReadyRetry:
				continue
			case browserReadyStop:
				return
			}
		}
		if !runner.browserClosedForNoMatch {
			assignment, reply = runner.requestRoom(liveState)
		}
		if runner.check() != nil {
			return
		}
		if reply.Retryable || assignment.retryableError() {
			delay := matchRetryDelay
			if current.ScheduleDeadline != nil {
				delay = min(delay, time.Until(*current.ScheduleDeadline))
			}
			if runner.phase == "rest" {
				delay = min(delay, time.Until(*current.Progress.ResumeAt))
			}
			if !waitLotteryEvent(runner.ctx, delay, matchChanged) {
				return
			}
			matchRetryDelay = min(2*matchRetryDelay, 30*time.Second)
			continue
		}
		matchRetryDelay = initialMatchRetryDelay
		switch {
		case reply.Code != 200:
			if failure := runner.updateStage("failed", "无法读取直播分房结果", nil, nil); failure.Code == 409 {
				continue
			}
			return
		case assignment.Status == "ERROR":
			failure := runner.updateStage("failed", assignment.Message, nil, nil)
			if failure.Code == 409 || runner.phase == "rest" {
				continue
			}
			return
		case assignment.Status == "NO_MATCH":
			if assignment.CloseBrowserWhenNoMatch && runner.page != nil && runner.check() == nil {
				runner.closeRoundBrowser()
				runner.browserClosedForNoMatch = runner.page == nil
			} else if runner.page != nil && !runner.waitingHomeOpened && !runner.page.IsClosed() && runner.page.URL() == "about:blank" && runner.check() == nil {
				runner.waitingHomeOpened = true
				_ = openBrowserPage(runner.page, liveHome)
			}
			waitLotteryEvent(runner.ctx, current.recheckDelay(), matchChanged)
			continue
		}
		runner.browserClosedForNoMatch = false
		if !runner.runAssignedRoom(assignment) {
			return
		}
	}
}
