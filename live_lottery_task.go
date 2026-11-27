package main

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/json"
	"log"
	"slices"
	"sync"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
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
	ID               int64      `json:"id"`
	TemplateID       int64      `json:"templateId"`
	Status           string     `json:"status"`
	TaskType         string     `json:"taskType"`
	RestTaskType     string     `json:"restTaskType"`
	ScheduleDeadline *time.Time `json:"scheduleDeadline"`
	CloseBrowser     bool       `json:"closeBrowser,omitempty"`
	OfflineAction    string     `json:"offlineStopAction,omitempty"`
	Progress         *struct {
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

func (workspace *Workspace) StartLiveLotteryTask(ctx context.Context, windowID, templateID int64) apiResponse {
	return workspace.startLiveBrowserTask(ctx, windowID, templateID, "liveLottery")
}

func (workspace *Workspace) StartLiveRedBagTask(ctx context.Context, windowIDs []int64, templateID int64) apiResponse {
	if len(windowIDs) == 1 {
		return workspace.startLiveBrowserTask(ctx, windowIDs[0], templateID, "liveRedBag")
	}
	return workspace.startLiveBrowserBatch(ctx, windowIDs, templateID, "redBag")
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
	return workspace.startLiveBrowserBatch(ctx, windowIDs, templateID, "lottery")
}

func (workspace *Workspace) StartBoundLiveTasks(ctx context.Context, windowIDs []int64) apiResponse {
	return workspace.startLiveBrowserBatch(ctx, windowIDs, 0, "")
}

func (workspace *Workspace) StartLiveTaskUsingWindowCollection(ctx context.Context, windowID, templateID int64, kind string) apiResponse {
	return workspace.StartLiveTasksUsingGroupCollection(ctx, []int64{windowID}, templateID, kind)
}

func (workspace *Workspace) startLiveBrowserBatch(ctx context.Context, windowIDs []int64, templateID int64, kind string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台启动直播任务"}
	}
	windowTemplates := kind == ""
	if len(windowIDs) == 0 || (!windowTemplates && len(windowIDs) < 2) {
		return apiResponse{Code: 400, Message: "请选择要启动直播任务的账号窗口"}
	}
	directories := make(map[int64]string, len(windowIDs))
	var token string
	for _, windowID := range windowIDs {
		if _, duplicate := directories[windowID]; duplicate {
			return apiResponse{Code: 400, Message: "账号窗口重复"}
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
	input := map[string]any{"windowIds": windowIDs}
	if windowTemplates {
		input["windowTemplates"] = true
	} else {
		input["templateId"], input["taskType"] = templateID, kind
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
	if json.Unmarshal(result.Data, &batch) != nil || (len(windowIDs) > 1 && batch.ID <= 0) ||
		(len(windowIDs) == 1 && batch.ID != 0) || len(batch.Tasks) != len(directories) {
		return invalid
	}
	taskIDs := make(map[int64]bool, len(batch.Tasks))
	taskWindows := make(map[int64]bool, len(batch.Tasks))
	for _, task := range batch.Tasks {
		if task.ID <= 0 || taskIDs[task.ID] || taskWindows[task.WindowID] || directories[task.WindowID] == "" ||
			(windowTemplates && task.TemplateID <= 0) {
			return invalid
		}
		taskIDs[task.ID], taskWindows[task.WindowID] = true, true
	}
	if !workspace.attachLiveLotteryTasks(token, templateID, batch.ID, batch.Tasks, directories) {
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
	jobs := make([]*workspaceLiveLottery, 0, len(workspace.liveLottery))
	for _, job := range workspace.liveLottery {
		job.cancel()
		job.start = nil
		jobs = append(jobs, job)
	}
	workspace.liveLottery = nil
	workspace.liveLotteryPending = nil
	workspace.stopTaskLotteryCollectionLocked()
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
	workspace.mu.Lock()
	managed := job.running
	workspace.mu.Unlock()
	defer func() {
		workspace.mu.Lock()
		defer workspace.mu.Unlock()
		workspace.finishLiveLotteryLocked(job)
	}()
	ctx, stopRun := context.WithCancel(lifetime)
	defer stopRun()
	var phase, actualKind string
	var templateRevision int64
	var fillRoundRevision int64
	var assignmentKey string
	update := func(stage, message string, room *taskRoom, prize *lotteryBrowserPrize, preparation ...browserTaskPreparation) apiResponse {
		values := map[string]any{"id": job.id, "status": stage, "message": message}
		if phase != "" {
			values["phase"], values["taskType"] = phase, actualKind
		}
		if (stage == "assigned" || stage == "prepared" || stage == "failed" || stage == roomVerificationStatus || stage == lotteryInsufficientBalanceStatus) && templateRevision > 0 {
			values["templateRevision"] = templateRevision
		}
		if (stage == "assigned" || stage == "prepared" || stage == "next" && message != "") && assignmentKey != "" {
			values["assignmentKey"] = assignmentKey
		}
		if room != nil {
			activity := room.LotteryID
			if activity == "" {
				activity = room.RedBagID
			}
			values["activityId"], values["webRid"], values["roomId"], values["endTime"] = activity, room.WebRID, room.RoomID, room.EndTime
			if stage == "prepared" && room.LotteryType != nil && *room.LotteryType == browserFansClubLotteryType {
				values["fansClubLottery"] = true
			}
			if stage == "prepared" && room.RedBagID != "" {
				values["redBagSubType"] = room.RedBagSubType
			}
		}
		if prize != nil {
			values["prize"] = prize
		}
		if len(preparation) > 0 {
			prepared := preparation[0]
			if prepared.spendDiamonds > 0 {
				values["spendDiamonds"] = prepared.spendDiamonds
			}
			if stage == "joined" && !prepared.joinedAt.IsZero() {
				values["joinedObservedAt"] = prepared.joinedAt.UnixMilli()
			}
			if panel := prepared.redBag; panel != nil && room != nil {
				values["redBagSubType"] = panel.subtype
				values["redBagPanel"] = map[string]int64{"prizeCount": panel.prizeCount, "copiesCount": panel.copiesCount}
			}
		}
		receipt := stage == "joined" || stage == "won" || stage == "lost" || stage == "unconfirmed"
		preparing := stage == "prepared"
		if receipt {
			values["retryReceipt"] = true
		}
		if preparing {
			values["preparationKey"] = rand.Text()
		}
		reply := workspace.liveLotteryRequest(ctx, token, "liveLotteryUpdate", values)
		for delay := 250 * time.Millisecond; (receipt || preparing || stage == "assigned") && reply.Retryable && waitLotteryTick(ctx, delay); delay = min(2*delay, 5*time.Second) {
			reply = workspace.liveLotteryRequest(ctx, token, "liveLotteryUpdate", values)
		}
		return reply
	}
	var page playwright.Page
	var taskSession *liveAccountSession
	keepTaskPage := false
	var offlineObserved atomic.Bool
	var offlineStop atomic.Pointer[liveAccountObservationResult]
	var receiptMu sync.Mutex
	var receiptDone <-chan struct{}
	defer func() {
		if page != nil && !page.IsClosed() && offlineObserved.Load() && lifetime.Err() == nil {
			action := ""
			if stop := offlineStop.Load(); stop != nil {
				action = stop.StopAction
			} else {
				reply := workspace.liveLotteryRequest(lifetime, token, "liveLotteryStatus", map[string]any{"id": job.id})
				var state liveLotteryTaskState
				if reply.Code == 200 && json.Unmarshal(reply.Data, &state) == nil && state.ID == job.id {
					action = state.OfflineAction
				}
			}
			if action == "stop-close" {
				if err := workspace.browsers.closeTaskBrowser(directory, page, workspace.browserSessionCheck(lifetime, token)); err != nil {
					log.Printf("close offline activity browser: %v", err)
				}
			} else if action == "stop" {
				keepTaskPage = true
			}
		}
		if !keepTaskPage && page != nil && !page.IsClosed() {
			_ = page.Close()
		}
	}()
	check := workspace.browserSessionCheck(ctx, token)
	reportAccount := func(session *liveAccountSession, status string, at int64) {
		if status == "offline" {
			receiptMu.Lock()
			pending := receiptDone
			receiptMu.Unlock()
			if pending != nil {
				select {
				case <-pending:
				case <-ctx.Done():
					return
				}
			}
		}
		result := workspace.reportLiveAccountObservation(ctx, token, job.id, session, status, at)
		if result.StopAction == "stop" || result.StopAction == "stop-close" {
			offlineStop.Store(&result)
			stopRun()
		}
		if result.FirstOffline {
			workspace.notifyTaskSound(token, errorTaskSound)
		}
	}
	openTaskPage := func() error {
		return workspace.browsers.open(directory, true, check, func(taskPage playwright.Page) error {
			page = taskPage
			taskSession = observeLiveAccountSession(page, nil, func(session *liveAccountSession, status string, at int64) {
				if status == "offline" {
					offlineObserved.Store(true)
				}
				go reportAccount(session, status, at)
			})
			workspace.mu.Lock()
			job.accountSession = taskSession
			workspace.mu.Unlock()
			return nil
		})
	}
	replaceTaskPage := func() error {
		previous := page
		if err := openTaskPage(); err != nil {
			return err
		}
		if previous != nil && !previous.IsClosed() {
			_ = previous.Close()
		}
		return nil
	}
	var failedNavigationPage playwright.Page
	browserStarted := false
	waitingHomeOpened := false
	closeRoundBrowser := func() {
		if page == nil {
			return
		}
		if err := workspace.browsers.closeTaskBrowser(directory, page, check); err == nil {
			page = nil
			browserStarted, waitingHomeOpened = false, false
			workspace.mu.Lock()
			job.accountSession = nil
			workspace.mu.Unlock()
		} else if ctx.Err() == nil {
			log.Printf("close browser between rounds: %v", err)
		}
	}
	skipped := make(map[[2]string]int64)
	const initialMatchRetryDelay = 5 * time.Second
	matchRetryDelay := initialMatchRetryDelay
	var matchTemplateRevision int64
	var nextMatchMessage string
	closeAfterWait := false
	yieldedSlot := false
	statusInput := map[string]any{"id": job.id}
	if job.scheduled && job.scheduleRunID > 0 {
		statusInput["scheduleWorkerStarted"] = true
	}
	for check() == nil {
		matchChanged := workspace.matchChange(job)
		status := workspace.liveLotteryRequest(ctx, token, "liveLotteryStatus", statusInput)
		var current liveLotteryTaskState
		if status.Retryable {
			waitLotteryTick(ctx, 5*time.Second)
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
					if !waitLotteryTick(ctx, remaining) {
						return
					}
					continue
				}
			}
			next := update("next", nextMatchMessage, nil, nil)
			if next.Retryable {
				waitLotteryTick(ctx, 5*time.Second)
				continue
			}
			nextMatchMessage = ""
			current = liveLotteryTaskState{}
			if next.Code != 200 || json.Unmarshal(next.Data, &current) != nil || current.ID != job.id || current.Status != "waiting" || current.Progress == nil {
				return
			}
			if until := current.Progress.AfterDrawUntil; until != nil && time.Now().Before(*until) {
				continue
			}
			if closeAfterWait {
				closeAfterWait = false
				if err := workspace.browsers.closeTaskBrowser(directory, page, check); err != nil && ctx.Err() == nil {
					log.Printf("close settled activity browser: %v", err)
				}
			}
			if current.Progress.ResumeAt != nil && (current.Progress.Fill == nil || current.Progress.Fill.BlockedAt != nil) {
				if current.Progress.Fill == nil && !yieldedSlot {
					if current.Progress.RestCloseBrowser {
						closeRoundBrowser()
					}
					yieldedSlot = workspace.yieldLiveLotterySlot(job)
				}
				waitLotteryTick(ctx, current.recheckDelay())
				continue
			}
			liveState = &current
			templateRevision = current.Progress.TemplateRevision
			if matchTemplateRevision != templateRevision {
				matchTemplateRevision = templateRevision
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
		phaseChanged := phase != "" && phase != nextPhase
		newFillRound := phase == "rest" && nextPhase == "rest" && fillRoundRevision != nextFillRoundRevision
		if yieldedSlot || (managed && (phaseChanged || newFillRound)) {
			if phase == "rest" && nextPhase == "main" {
				closeRoundBrowser()
			}
			if !workspace.requeueLiveLotterySlot(ctx, job, nextPhase == "rest") {
				return
			}
			yieldedSlot = false
			phase, actualKind = nextPhase, nextKind
			fillRoundRevision = nextFillRoundRevision
			continue
		}
		phase, actualKind = nextPhase, nextKind
		fillRoundRevision = nextFillRoundRevision
		if !browserStarted {
			if err := openTaskPage(); err != nil {
				if check() != nil {
					return
				}
				failure := update("failed", browserOpenResponse(err).Message, nil, nil)
				if failure.Retryable {
					waitLotteryTick(ctx, initialMatchRetryDelay)
					continue
				}
				if failure.Code == 409 || phase == "rest" {
					continue
				}
				return
			}
			browserStarted = true
			if check() != nil {
				return
			}
			observedAt := time.Now().UnixMicro()
			status := readTaskStartupAccount(ctx, page.Context().Request())
			if previous, accepted := taskSession.recordObservation(status, observedAt); accepted && previous != status {
				if status == "offline" {
					offlineObserved.Store(true)
				}
				reportAccount(taskSession, status, observedAt)
			}
			if check() != nil {
				return
			}
		}
		var skipIDs []string
		for key, deadline := range skipped {
			if deadline <= time.Now().Unix() {
				delete(skipped, key)
			} else if key[0] == actualKind {
				skipIDs = append(skipIDs, key[1])
			}
		}
		assignment, reply := workspace.requestTaskRoom(ctx, token, windowID, templateID, skipIDs, liveState)
		if check() != nil {
			return
		}
		if reply.Retryable || assignment.retryableError() {
			delay := matchRetryDelay
			if current.ScheduleDeadline != nil {
				delay = min(delay, time.Until(*current.ScheduleDeadline))
			}
			if phase == "rest" {
				delay = min(delay, time.Until(*current.Progress.ResumeAt))
			}
			if !waitLotteryEvent(ctx, delay, matchChanged) {
				return
			}
			matchRetryDelay = min(2*matchRetryDelay, 30*time.Second)
			continue
		}
		matchRetryDelay = initialMatchRetryDelay
		switch {
		case reply.Code != 200:
			if failure := update("failed", "无法读取直播分房结果", nil, nil); failure.Code == 409 {
				continue
			}
			return
		case assignment.Status == "ERROR":
			failure := update("failed", assignment.Message, nil, nil)
			if failure.Code == 409 || phase == "rest" {
				continue
			}
			return
		case assignment.Status == "NO_MATCH":
			if !waitingHomeOpened && !page.IsClosed() && page.URL() == "about:blank" && check() == nil {
				waitingHomeOpened = true
				_ = openBrowserPage(page, liveHome)
			}
			waitLotteryEvent(ctx, current.recheckDelay(), matchChanged)
			continue
		}
		room := assignment.Room
		run, activity := runBrowserLottery, room.LotteryID
		if actualKind == "redBag" {
			run, activity = runBrowserRedBag, room.RedBagID
		}
		if activity == "" {
			update("failed", "分配的活动与任务类型不一致", nil, nil)
			return
		}
		assignmentKey = assignment.AssignmentKey
		if assignmentKey != "" {
			assigned := update("assigned", "", nil, nil)
			if assigned.Code == 409 || assigned.Retryable {
				continue
			}
			if assigned.Code != 200 || check() != nil {
				return
			}
			room.finishTemporaryRound = phase == "rest"
		}
		if page == nil || page.IsClosed() || page == failedNavigationPage {
			if err := replaceTaskPage(); err != nil {
				if failure := update("failed", browserOpenResponse(err).Message, nil, nil); failure.Code == 409 {
					continue
				}
				return
			}
		}
		var preparation apiResponse
		var participation <-chan apiResponse
		if job.scheduled {
			room.scheduleDeadline = job.scheduleDeadline.Load
		}
		advance := func(stage string, prepared browserTaskPreparation) apiResponse {
			switch stage {
			case "prepared":
				preparation = update(stage, "", room, nil, prepared)
				return preparation
			case "joined":
				// Keep observing the draw while sending the confirmed participation to the local API.
				delivery := make(chan apiResponse, 1)
				done := make(chan struct{})
				receiptMu.Lock()
				receiptDone = done
				receiptMu.Unlock()
				participation = delivery
				go func() {
					defer close(done)
					delivery <- update(stage, "", room, nil, prepared)
				}()
				return apiResponse{Code: 200}
			}
			return update(stage, "", room, nil)
		}
		outcome := run(ctx, page, *room, assignment.RoomLoadTimeoutSeconds, advance)
		if outcome.retryRoomNavigation && check() == nil && time.Now().Unix() < room.EndTime {
			if err := replaceTaskPage(); err == nil && check() == nil {
				outcome = run(ctx, page, *room, assignment.RoomLoadTimeoutSeconds, advance)
			}
		}
		failedNavigationPage = nil
		if outcome.retryRoomNavigation {
			failedNavigationPage = page
		}
		if participation != nil {
			select {
			case saved := <-participation:
				if saved.Code != 200 && outcome.status != roomVerificationStatus {
					outcome = lotteryBrowserResult{status: "unconfirmed", message: "本机未能保存参与确认"}
				}
			case <-ctx.Done():
				return
			}
		}
		if ctx.Err() != nil {
			return
		}
		if outcome.status != "skip" {
			exception := outcome.status == roomVerificationStatus || outcome.status == lotteryInsufficientBalanceStatus
			saved := update(outcome.status, outcome.message, room, outcome.prize)
			if exception && saved.Code == 409 {
				continue
			}
			var state liveLotteryTaskState
			if saved.Code != 200 || json.Unmarshal(saved.Data, &state) != nil || state.ID != job.id {
				return
			}
			confirmed := state.Status
			if state.Progress != nil {
				confirmed = state.Progress.LastResult
			}
			settled := (outcome.status == "won" || outcome.status == "lost") && confirmed == outcome.status
			if settled && outcome.status == "won" {
				go workspace.notifyTaskSound(token, winTaskSound)
			} else if exception && state.Status == "failed" {
				go workspace.notifyTaskSound(token, errorTaskSound)
				if state.CloseBrowser {
					closeRoundBrowser()
				} else {
					keepTaskPage = true
				}
			}
			if settled && state.Progress != nil && state.Progress.AfterDrawUntil != nil {
				closeAfterWait = assignment.CloseBrowserAfterBagOpen
				continue
			}
			if assignment.CloseBrowserAfterBagOpen && settled && state.Status != "completed" {
				if err := workspace.browsers.closeTaskBrowser(directory, page, check); err != nil && ctx.Err() == nil {
					log.Printf("close settled activity browser: %v", err)
				}
			}
			if state.Status != "waiting" {
				return
			}
			if outcome.status == "unconfirmed" || exception {
				skipped[[2]string{actualKind, activity}] = room.EndTime
			}
			continue
		}
		if preparation.Code != 0 && preparation.Code != 409 {
			update("failed", "本机未能登记待参与活动", nil, nil)
			return
		}
		var paused liveLotteryTaskState
		var stale struct {
			TemplateChanged bool `json:"templateChanged"`
		}
		if json.Unmarshal(preparation.Data, &stale) == nil && stale.TemplateChanged {
			continue
		}
		if json.Unmarshal(preparation.Data, &paused) == nil && paused.ID == job.id && paused.Progress != nil {
			pausedPhase, _ := paused.activityScope()
			if phase != pausedPhase || templateRevision != paused.Progress.TemplateRevision || paused.Progress.ResumeAt != nil && (paused.Progress.Fill == nil || paused.Progress.Fill.BlockedAt != nil) {
				continue
			}
		}
		if outcome.reportMatchMessage {
			nextMatchMessage = outcome.message
		}
		skipped[[2]string{actualKind, activity}] = room.EndTime
	}
}
