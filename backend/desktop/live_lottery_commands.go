package main

import (
	"context"
	"encoding/json"
	"slices"
)

type liveTaskAccount struct {
	WindowID   int64 `json:"windowId"`
	TemplateID int64 `json:"templateId"`
}

func liveTaskAccountsForTemplate(windowIDs []int64, templateID int64) []liveTaskAccount {
	accounts := make([]liveTaskAccount, 0, len(windowIDs))
	for _, windowID := range windowIDs {
		accounts = append(accounts, liveTaskAccount{WindowID: windowID, TemplateID: templateID})
	}
	return accounts
}

func liveTaskAccountWindows(accounts []liveTaskAccount) []int64 {
	windowIDs := make([]int64, 0, len(accounts))
	for _, account := range accounts {
		windowIDs = append(windowIDs, account.WindowID)
	}
	return windowIDs
}

func (workspace *Workspace) StartLiveLotteryTask(ctx context.Context, windowID, templateID int64) apiResponse {
	return workspace.startLiveBrowserTask(ctx, windowID, templateID, "liveLottery")
}

func (workspace *Workspace) StartLiveRedBagTask(ctx context.Context, windowIDs []int64, templateID int64) apiResponse {
	if len(windowIDs) == 1 {
		return workspace.startLiveBrowserTask(ctx, windowIDs[0], templateID, "liveRedBag")
	}
	return workspace.startLiveBrowserBatch(ctx, liveTaskAccountsForTemplate(windowIDs, templateID), "redBag")
}

func (workspace *Workspace) startLiveBrowserTask(ctx context.Context, windowID, templateID int64, mode string) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	result = workspace.liveLotteryRequest(ctx, token, "startTask", map[string]any{"mode": mode, "windowId": windowID, "templateId": templateID, "continuous": true})
	if result.Code != 200 {
		return result
	}
	var task liveLotteryRunMember
	if json.Unmarshal(result.Data, &task) != nil || task.ID <= 0 || task.WindowID != windowID {
		return apiResponse{Code: 502, Message: "本机服务返回了无效的直播任务"}
	}
	if !workspace.attachLiveLotteryTasks(token, templateID, 0, []liveLotteryRunMember{task}, map[int64]string{windowID: directory}) {
		return browserOpenResponse(errBrowserSessionChanged)
	}
	workspace.startTaskLotteryCollection(token)
	return result
}

func (workspace *Workspace) StartLiveLotteryBatch(ctx context.Context, windowIDs []int64, templateID int64) apiResponse {
	return workspace.startLiveBrowserBatch(ctx, liveTaskAccountsForTemplate(windowIDs, templateID), "lottery")
}

func (workspace *Workspace) StartBoundLiveTasks(ctx context.Context, accounts []liveTaskAccount) apiResponse {
	return workspace.startLiveBrowserBatch(ctx, accounts, "")
}

func (workspace *Workspace) StartLiveTaskUsingWindowCollection(ctx context.Context, windowID, templateID int64, kind string) apiResponse {
	return workspace.StartLiveTasksUsingGroupCollection(ctx, []liveTaskAccount{{WindowID: windowID, TemplateID: templateID}}, kind, nil)
}

func (workspace *Workspace) startLiveBrowserBatch(ctx context.Context, accounts []liveTaskAccount, kind string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台启动直播任务"}
	}
	windowTemplates := kind == ""
	if len(accounts) == 0 || (!windowTemplates && len(accounts) < 2) {
		return apiResponse{Code: 400, Message: "请选择要启动直播任务的账号窗口"}
	}
	directories := make(map[int64]string, len(accounts))
	var token string
	for _, account := range accounts {
		windowID := account.WindowID
		if _, duplicate := directories[windowID]; duplicate {
			return apiResponse{Code: 400, Message: "账号窗口重复"}
		}
		if windowID <= 0 || !windowTemplates && account.TemplateID <= 0 {
			return apiResponse{Code: 400, Message: "请选择有效的账号窗口和任务模板"}
		}
		directory, session, result := workspace.ownedBrowserDirectory(ctx, windowID)
		if result.Code != 200 {
			return result
		}
		if token != "" && token != session {
			return browserOpenResponse(errBrowserSessionChanged)
		}
		token = session
		directories[windowID] = directory
	}
	input := map[string]any{"accounts": accounts}
	if windowTemplates {
		input["windowTemplates"] = true
	} else {
		input["taskType"] = kind
	}
	result := workspace.liveLotteryRequest(ctx, token, "startLiveLotteryBatch", input)
	if result.Code != 200 {
		return result
	}
	var batch struct {
		ID    int64                  `json:"batchId"`
		Tasks []liveLotteryRunMember `json:"tasks"`
	}
	invalid := apiResponse{Code: 502, Message: "本机服务返回了无效的批量直播任务"}
	if json.Unmarshal(result.Data, &batch) != nil || (len(accounts) > 1 && batch.ID <= 0) ||
		(len(accounts) == 1 && batch.ID != 0) || len(batch.Tasks) != len(directories) {
		return invalid
	}
	taskIDs := make(map[int64]bool, len(batch.Tasks))
	taskWindows := make(map[int64]bool, len(batch.Tasks))
	for _, task := range batch.Tasks {
		if task.ID <= 0 || taskIDs[task.ID] || taskWindows[task.WindowID] || directories[task.WindowID] == "" ||
			task.TemplateID <= 0 {
			return invalid
		}
		taskIDs[task.ID], taskWindows[task.WindowID] = true, true
	}
	if !workspace.attachLiveLotteryTasks(token, 0, batch.ID, batch.Tasks, directories) {
		return browserOpenResponse(errBrowserSessionChanged)
	}
	workspace.startTaskLotteryCollection(token)
	return result
}

func (workspace *Workspace) attachLiveLotteryTasks(token string, templateID, batchID int64, tasks []liveLotteryRunMember, directories map[int64]string) bool {
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token != token {
		return false
	}
	for _, task := range tasks {
		selected := templateID
		if selected == 0 {
			selected = task.TemplateID
		}
		workspace.launchLiveLotteryLocked(task, directories[task.WindowID], token, selected, batchID, false)
	}
	return true
}

func (workspace *Workspace) launchLiveLotteryLocked(task liveLotteryRunMember, directory, token string, templateID, batchID int64, scheduled bool) {
	if workspace.liveLottery[task.ID] != nil {
		return
	}
	run, cancel := context.WithCancel(context.Background())
	job := &workspaceLiveLottery{
		id: task.ID, windowID: task.WindowID, batchID: batchID, scheduled: scheduled, scheduleID: task.ScheduleID,
		scheduleRunID: task.ScheduleRunID, cancel: cancel, matchChanged: make(chan struct{}),
		collectionKinds: taskCollectionKinds(task.TaskType, task.RestTaskType),
	}
	job.scheduleDeadline.Store(task.ScheduleDeadline)
	job.start = func() { workspace.executeLiveLotteryTask(run, job, directory, token, task.WindowID, templateID) }
	if workspace.liveLottery == nil {
		workspace.liveLottery = make(map[int64]*workspaceLiveLottery)
	}
	workspace.liveLottery[task.ID] = job
	workspace.liveLotteryPending = append(workspace.liveLotteryPending, job)
	workspace.startQueuedLiveLotteryLocked()
}

func (workspace *Workspace) StopLiveLotteryTask(ctx context.Context, id int64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台停止直播任务"}
	}
	workspace.mu.Lock()
	token := workspace.token
	if job := workspace.liveLottery[id]; job != nil {
		workspace.cancelLiveLotteryLocked(job)
	}
	workspace.mu.Unlock()
	return workspace.liveLotteryRequest(ctx, token, "stopTask", map[string]any{"mode": "liveLottery", "id": id})
}

func (workspace *Workspace) StopLiveLotteryBatch(ctx context.Context, batchID int64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台停止直播任务"}
	}
	workspace.mu.Lock()
	token := workspace.token
	for _, job := range workspace.liveLottery {
		if job.batchID == batchID && batchID > 0 {
			workspace.cancelLiveLotteryLocked(job)
		}
	}
	workspace.mu.Unlock()
	return workspace.liveLotteryRequest(ctx, token, "stopLiveLotteryBatch", map[string]any{"batchId": batchID})
}

func (workspace *Workspace) StopAllLiveLotteryTasks(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台停止直播任务"}
	}
	workspace.mu.Lock()
	token := workspace.token
	jobs := workspace.detachLiveLotteryLocked()
	workspace.mu.Unlock()
	workspace.stopDetachedLiveLottery(ctx, token, jobs)
	return apiResponse{Code: 200, Data: json.RawMessage(`{"stopped":true}`)}
}

func (workspace *Workspace) StopSelectedLiveLotteryTasks(ctx context.Context, batchID int64, windows []int64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台停止直播任务"}
	}
	return workspace.stopSelectedLiveLotteryTasks(ctx, batchID, windows)
}

func (workspace *Workspace) RemoveTaskWindows(ctx context.Context, windows []int64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台移除任务窗口"}
	}
	workspace.mu.Lock()
	token := workspace.token
	jobs := make(map[int64]*workspaceLiveLottery)
	for id, job := range workspace.liveLottery {
		if slices.Contains(windows, job.windowID) {
			jobs[id] = job
		}
	}
	workspace.mu.Unlock()
	result := workspace.liveLotteryRequest(ctx, token, "stopLiveLotteryWindows", map[string]any{"windowIds": windows})
	if result.Code != 200 {
		return result
	}
	var stopped struct {
		TaskIDs []int64 `json:"taskIds"`
	}
	if json.Unmarshal(result.Data, &stopped) != nil || stopped.TaskIDs == nil {
		return apiResponse{Code: 502, Message: "本地服务返回了无效的任务状态"}
	}
	workspace.mu.Lock()
	if token != workspace.token {
		workspace.mu.Unlock()
		return apiResponse{Code: 409, Message: "本地登录会话已切换"}
	}
	for id, job := range workspace.liveLottery {
		if jobs[id] == job || (slices.Contains(stopped.TaskIDs, id) && slices.Contains(windows, job.windowID)) {
			workspace.cancelLiveLotteryLocked(job)
		}
	}
	workspace.mu.Unlock()
	cleanupFailed := false
	for _, id := range windows {
		directory, found := workspace.browserDirectoryForWindow(ctx, token, id)
		if found.Code != 200 || workspace.browsers.close(directory, workspace.browserSessionCheck(ctx, token)) != nil {
			cleanupFailed = true
		}
	}
	if cleanupFailed {
		return apiResponse{Code: 200, Data: json.RawMessage(`{"cleanupFailed":true}`)}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`{"cleanupFailed":false}`)}
}

func (workspace *Workspace) stopSelectedLiveLotteryTasks(ctx context.Context, batchID int64, windows []int64) apiResponse {
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	result := workspace.liveLotteryRequest(ctx, token, "stopSelectedLiveLotteryTasks", map[string]any{"batchId": batchID, "windowIds": windows})
	if result.Code != 200 {
		return result
	}
	var run struct {
		BatchID int64                  `json:"batchId"`
		Tasks   []liveLotteryRunMember `json:"tasks"`
	}
	if json.Unmarshal(result.Data, &run) != nil || batchID <= 0 || run.BatchID != batchID {
		return apiResponse{Code: 502, Message: "本地服务返回了无效的批量任务状态"}
	}
	workspace.mu.Lock()
	if token == workspace.token {
		for _, task := range run.Tasks {
			if job := workspace.liveLottery[task.ID]; job != nil && job.batchID == batchID && slices.Contains(windows, task.WindowID) {
				workspace.cancelLiveLotteryLocked(job)
			}
		}
	}
	workspace.mu.Unlock()
	return workspace.withLiveAccountStatus(result, token)
}

func (workspace *Workspace) LiveLotteryRunStatus(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台查看直播任务"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	return workspace.withLiveAccountStatus(workspace.liveLotteryRequest(ctx, token, "liveLotteryRunStatus", nil), token)
}

func (workspace *Workspace) LiveScheduledTaskStatus(ctx context.Context, scheduleID int64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台查看直播计划"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	return workspace.withLiveAccountStatus(workspace.liveLotteryRequest(ctx, token, "liveLotteryRunStatus", map[string]any{"scheduleId": scheduleID}), token)
}

func (workspace *Workspace) clearLiveLotteryLocked() []*workspaceLiveLottery {
	jobs := workspace.detachLiveLotteryLocked()
	workspace.stopTaskLotteryCollectionLocked()
	return jobs
}

func (workspace *Workspace) detachLiveLotteryLocked() []*workspaceLiveLottery {
	jobs := make([]*workspaceLiveLottery, 0, len(workspace.liveLottery))
	for _, job := range workspace.liveLottery {
		job.cancel()
		job.start = nil
		jobs = append(jobs, job)
	}
	workspace.liveLottery = nil
	workspace.liveLotteryPending = nil
	return jobs
}

func (workspace *Workspace) stopDetachedLiveLottery(ctx context.Context, token string, jobs []*workspaceLiveLottery) {
	if token == "" {
		return
	}
	batches := make(map[int64]bool)
	for _, job := range jobs {
		if job.batchID > 0 {
			if batches[job.batchID] {
				continue
			}
			batches[job.batchID] = true
			workspace.liveLotteryRequest(ctx, token, "stopLiveLotteryBatch", map[string]any{"batchId": job.batchID})
		} else {
			workspace.liveLotteryRequest(ctx, token, "stopTask", map[string]any{"mode": "liveLottery", "id": job.id})
		}
	}
}
