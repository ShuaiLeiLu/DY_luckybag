package main

import (
	"bytes"
	"context"
	"encoding/json"
	"math"
	"net/http"
	"slices"
	"time"
)

const taskConcurrencyKey = "task_runtime_concurrency"

func normalizeTaskConcurrency(value float64) float64 {
	if value == 0 || math.IsNaN(value) || math.IsInf(value, 0) {
		return 20
	}
	return min(200, max(1, value))
}

func (workspace *Workspace) LiveTaskConcurrency(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台读取任务调度设置"}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台"}
	}
	data, _ := json.Marshal(normalizeTaskConcurrency(workspace.taskConcurrency))
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) SetLiveTaskConcurrency(ctx context.Context, value float64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台保存任务调度设置"}
	}
	workspace.taskSettingsMu.Lock()
	defer workspace.taskSettingsMu.Unlock()
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台"}
	}
	concurrency := normalizeTaskConcurrency(value)
	payload, _ := json.Marshal(map[string]any{"key": taskConcurrencyKey, "value": concurrency})
	result := workspace.requestWithToken(ctx, http.MethodPost, "/api/database/jsondb/set", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	if result.Code != 200 {
		return result
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token != token {
		return browserOpenResponse(errBrowserSessionChanged)
	}
	workspace.taskConcurrency = concurrency
	workspace.startQueuedLiveLotteryLocked()
	data, _ := json.Marshal(concurrency)
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) startQueuedLiveLotteryLocked() {
	limit := normalizeTaskConcurrency(workspace.taskConcurrency)
	for len(workspace.liveLotteryPending) > 0 && float64(workspace.liveLotteryRunning) < limit {
		job := workspace.liveLotteryPending[0]
		workspace.liveLotteryPending[0] = nil
		workspace.liveLotteryPending = workspace.liveLotteryPending[1:]
		start := job.start
		job.start = nil
		job.started = true
		job.running = true
		workspace.liveLotteryRunning++
		go start()
	}
}

func (workspace *Workspace) cancelLiveLotteryLocked(job *workspaceLiveLottery) {
	job.cancel()
	if job.start != nil {
		job.start = nil
		workspace.liveLotteryPending = slices.DeleteFunc(workspace.liveLotteryPending, func(pending *workspaceLiveLottery) bool { return pending == job })
		if job.scheduled && job.started {
			// A scheduled worker waiting to resume still owns its page until its deferred cleanup.
			return
		}
		delete(workspace.liveLottery, job.id)
		if len(workspace.liveLottery) == 0 {
			workspace.stopTaskLotteryCollectionLocked()
		}
	}
}

func (workspace *Workspace) yieldLiveLotterySlot(job *workspaceLiveLottery) bool {
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.liveLottery[job.id] != job || !job.running {
		return false
	}
	workspace.releaseLiveLotterySlotLocked(job)
	workspace.startQueuedLiveLotteryLocked()
	return true
}

func (workspace *Workspace) requeueLiveLotterySlot(ctx context.Context, job *workspaceLiveLottery, first bool) bool {
	ready := make(chan struct{})
	workspace.mu.Lock()
	if ctx.Err() != nil || workspace.liveLottery[job.id] != job {
		workspace.mu.Unlock()
		return false
	}
	workspace.releaseLiveLotterySlotLocked(job)
	job.start = func() { close(ready) }
	if first {
		workspace.liveLotteryPending = slices.Insert(workspace.liveLotteryPending, 0, job)
	} else {
		workspace.liveLotteryPending = append(workspace.liveLotteryPending, job)
	}
	workspace.startQueuedLiveLotteryLocked()
	workspace.mu.Unlock()
	select {
	case <-ready:
		return ctx.Err() == nil
	case <-ctx.Done():
		return false
	}
}

func (workspace *Workspace) releaseLiveLotterySlotLocked(job *workspaceLiveLottery) {
	if job.running {
		job.running = false
		workspace.liveLotteryRunning--
	}
}

func (workspace *Workspace) finishLiveLotteryLocked(job *workspaceLiveLottery) {
	workspace.releaseLiveLotterySlotLocked(job)
	if job.start != nil {
		workspace.cancelLiveLotteryLocked(job)
	} else {
		job.cancel()
	}
	if workspace.liveLottery[job.id] == job {
		delete(workspace.liveLottery, job.id)
		if job.scheduleStopping {
			workspace.wakeLiveScheduleDispatchLocked()
		}
		if len(workspace.liveLottery) == 0 {
			workspace.stopTaskLotteryCollectionLocked()
		}
	}
	if job.scheduleStopped != nil {
		close(job.scheduleStopped)
	}
	workspace.startQueuedLiveLotteryLocked()
}
