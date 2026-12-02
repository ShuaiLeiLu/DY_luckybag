package main

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/json"
	"log"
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
	const browserStartError = "browserStartError"
	var browserStartFailures int64
	update := func(stage, message string, room *taskRoom, prize *lotteryBrowserPrize, preparation ...browserTaskPreparation) apiResponse {
		values := map[string]any{"id": job.id, "status": stage, "message": message}
		if phase != "" {
			values["phase"], values["taskType"] = phase, actualKind
		}
		if (stage == "assigned" || stage == "prepared" || stage == "failed" || stage == roomVerificationStatus ||
			stage == lotteryInsufficientBalanceStatus || stage == browserStartError) && templateRevision > 0 {
			values["templateRevision"] = templateRevision
		}
		if stage == browserStartError {
			values["browserStartFailureCount"] = browserStartFailures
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
		if stage == "joined" || stage == "won" || stage == "lost" || stage == "unconfirmed" {
			source := "dom"
			if len(preparation) > 0 && preparation[0].receiptSource != "" {
				source = preparation[0].receiptSource
			}
			values["receiptSource"] = source
			if len(preparation) > 0 && preparation[0].platformReceiptHash != "" {
				values["platformReceiptHash"] = preparation[0].platformReceiptHash
			}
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
			go workspace.tagBitBrowserExceptionBestEffort(ctx, token, windowID, "offline")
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
	browserClosedForNoMatch := false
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
		requestRoom := func() (taskRoomAssignment, apiResponse) {
			var skipIDs []string
			now := time.Now().Unix()
			for key, deadline := range skipped {
				if deadline <= now {
					delete(skipped, key)
				} else if key[0] == actualKind {
					skipIDs = append(skipIDs, key[1])
				}
			}
			return workspace.requestTaskRoom(ctx, token, windowID, templateID, skipIDs, liveState)
		}
		var assignment taskRoomAssignment
		var reply apiResponse
		if browserClosedForNoMatch {
			assignment, reply = requestRoom()
		}
		if !browserStarted && (!browserClosedForNoMatch || assignment.matched()) {
			if err := openTaskBrowserWithRetry(check, openTaskPage, func(delay time.Duration) bool {
				return waitLotteryTick(ctx, delay)
			}); err != nil {
				if check() != nil {
					return
				}
				browserStartFailures++
				message := browserOpenResponse(err).Message
				failure := update(browserStartError, message, nil, nil)
				for failure.Retryable && waitLotteryTick(ctx, initialMatchRetryDelay) {
					failure = update(browserStartError, message, nil, nil)
				}
				if check() != nil {
					return
				}
				if failure.Code == 409 {
					continue
				}
				var outcome liveLotteryTaskState
				if failure.Code != 200 || json.Unmarshal(failure.Data, &outcome) != nil || outcome.ID != job.id {
					return
				}
				if outcome.Status == "waiting" && outcome.BrowserRetrySeconds > 0 {
					if managed {
						yieldedSlot = workspace.yieldLiveLotterySlot(job)
					}
					if !waitLotteryTick(ctx, time.Duration(outcome.BrowserRetrySeconds)*time.Second) {
						return
					}
					continue
				}
				if outcome.CloseBrowser {
					if err := workspace.browsers.closeTaskBrowser(directory, page, check); err != nil && ctx.Err() == nil {
						log.Printf("close browser after activity startup failure: %v", err)
					}
				}
				return
			}
			browserStarted = true
			if check() != nil {
				return
			}
			observedAt := time.Now().UnixMicro()
			profile := readTaskStartupAccount(ctx, page.Context().Request())
			previous, accepted := taskSession.recordObservation(profile.status, observedAt)
			if accepted && previous != profile.status {
				if profile.status == "offline" {
					offlineObserved.Store(true)
				}
				reportAccount(taskSession, profile.status, observedAt)
			}
			if check() != nil {
				return
			}
			if accepted && profile.mutedDays != 0 {
				report := map[string]any{"id": job.id, "status": "accountMuted", "mutedDays": profile.mutedDays}
				reply := workspace.liveLotteryRequest(ctx, token, "liveLotteryUpdate", report)
				for reply.Retryable && waitLotteryTick(ctx, initialMatchRetryDelay) {
					reply = workspace.liveLotteryRequest(ctx, token, "liveLotteryUpdate", report)
				}
				var outcome liveLotteryTaskState
				if check() != nil || reply.Code != 200 || json.Unmarshal(reply.Data, &outcome) != nil || outcome.ID != job.id {
					return
				}
				if outcome.Status == "failed" {
					go workspace.notifyTaskSound(token, errorTaskSound)
					go workspace.tagBitBrowserExceptionBestEffort(ctx, token, windowID, "muted")
					if outcome.CloseBrowser {
						if err := workspace.browsers.closeTaskBrowser(directory, page, check); err != nil && ctx.Err() == nil {
							log.Printf("close muted activity browser: %v", err)
						}
					} else {
						keepTaskPage = true
					}
				}
				if outcome.Status != "waiting" {
					return
				}
			}
		}
		if !browserClosedForNoMatch {
			assignment, reply = requestRoom()
		}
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
			if assignment.CloseBrowserWhenNoMatch && page != nil && check() == nil {
				closeRoundBrowser()
				browserClosedForNoMatch = page == nil
			} else if page != nil && !waitingHomeOpened && !page.IsClosed() && page.URL() == "about:blank" && check() == nil {
				waitingHomeOpened = true
				_ = openBrowserPage(page, liveHome)
			}
			waitLotteryEvent(ctx, current.recheckDelay(), matchChanged)
			continue
		}
		browserClosedForNoMatch = false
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
			exception := outcome.status == roomVerificationStatus || outcome.status == lotteryInsufficientBalanceStatus || outcome.status == "missingLottery"
			saved := update(outcome.status, outcome.message, room, outcome.prize, browserTaskPreparation{
				receiptSource: outcome.receiptSource, platformReceiptHash: outcome.platformReceiptHash,
			})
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
			} else if exception {
				bitTag := ""
				switch outcome.status {
				case roomVerificationStatus:
					bitTag = "captcha"
				case lotteryInsufficientBalanceStatus:
					bitTag = "insufficientBalance"
				case "missingLottery":
					bitTag = "missingLottery"
				}
				if bitTag != "" {
					go workspace.tagBitBrowserExceptionBestEffort(ctx, token, windowID, bitTag)
				}
				if state.Status == "failed" {
					go workspace.notifyTaskSound(token, errorTaskSound)
					if state.CloseBrowser {
						closeRoundBrowser()
					} else {
						keepTaskPage = true
					}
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
