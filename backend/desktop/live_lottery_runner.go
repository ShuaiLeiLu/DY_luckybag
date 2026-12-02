package main

import (
	"context"
	"crypto/rand"
	"encoding/json"
	"log"
	"sync"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const (
	liveTaskBrowserStartError = "browserStartError"
	initialMatchRetryDelay    = 5 * time.Second
)

type browserReadyOutcome uint8

const (
	browserReadyOK browserReadyOutcome = iota
	browserReadyRetry
	browserReadyStop
)

type liveTaskRunner struct {
	workspace               *Workspace
	lifetime                context.Context
	ctx                     context.Context
	stopRun                 context.CancelFunc
	job                     *workspaceLiveLottery
	directory               string
	token                   string
	windowID                int64
	templateID              int64
	managed                 bool
	check                   func() error
	phase                   string
	actualKind              string
	templateRevision        int64
	fillRoundRevision       int64
	assignmentKey           string
	browserStartFailures    int64
	page                    playwright.Page
	taskSession             *liveAccountSession
	failedNavigationPage    playwright.Page
	keepTaskPage            bool
	browserStarted          bool
	waitingHomeOpened       bool
	browserClosedForNoMatch bool
	closeAfterWait          bool
	yieldedSlot             bool
	nextMatchMessage        string
	skipped                 map[[2]string]int64
	offlineObserved         atomic.Bool
	offlineStop             atomic.Pointer[liveAccountObservationResult]
	receiptMu               sync.Mutex
	receiptDone             <-chan struct{}
}

func newLiveTaskRunner(workspace *Workspace, lifetime context.Context, job *workspaceLiveLottery, directory, token string, windowID, templateID int64) *liveTaskRunner {
	workspace.mu.Lock()
	managed := job.running
	workspace.mu.Unlock()
	ctx, stopRun := context.WithCancel(lifetime)
	return &liveTaskRunner{
		workspace:  workspace,
		lifetime:   lifetime,
		ctx:        ctx,
		stopRun:    stopRun,
		job:        job,
		directory:  directory,
		token:      token,
		windowID:   windowID,
		templateID: templateID,
		managed:    managed,
		check:      workspace.browserSessionCheck(ctx, token),
		skipped:    make(map[[2]string]int64),
	}
}

func (r *liveTaskRunner) updateStage(stage, message string, room *taskRoom, prize *lotteryBrowserPrize, preparation ...browserTaskPreparation) apiResponse {
	values := map[string]any{"id": r.job.id, "status": stage, "message": message}
	if r.phase != "" {
		values["phase"], values["taskType"] = r.phase, r.actualKind
	}
	if (stage == "assigned" || stage == "prepared" || stage == "failed" || stage == roomVerificationStatus ||
		stage == lotteryInsufficientBalanceStatus || stage == liveTaskBrowserStartError) && r.templateRevision > 0 {
		values["templateRevision"] = r.templateRevision
	}
	if stage == liveTaskBrowserStartError {
		values["browserStartFailureCount"] = r.browserStartFailures
	}
	if (stage == "assigned" || stage == "prepared" || stage == "next" && message != "") && r.assignmentKey != "" {
		values["assignmentKey"] = r.assignmentKey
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
	receipt := stage == "joined" || stage == "won" || stage == "lost" || stage == "unconfirmed"
	if receipt {
		source := "dom"
		if len(preparation) > 0 && preparation[0].receiptSource != "" {
			source = preparation[0].receiptSource
		}
		values["receiptSource"] = source
		if len(preparation) > 0 && preparation[0].platformReceiptHash != "" {
			values["platformReceiptHash"] = preparation[0].platformReceiptHash
		}
		values["retryReceipt"] = true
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
	preparing := stage == "prepared"
	if preparing {
		values["preparationKey"] = rand.Text()
	}
	reply := r.workspace.liveLotteryRequest(r.ctx, r.token, "liveLotteryUpdate", values)
	for delay := 250 * time.Millisecond; (receipt || preparing || stage == "assigned") && reply.Retryable && waitLotteryTick(r.ctx, delay); delay = min(2*delay, 5*time.Second) {
		reply = r.workspace.liveLotteryRequest(r.ctx, r.token, "liveLotteryUpdate", values)
	}
	return reply
}

func (r *liveTaskRunner) closeOnExit() {
	if r.page != nil && !r.page.IsClosed() && r.offlineObserved.Load() && r.lifetime.Err() == nil {
		action := ""
		if stop := r.offlineStop.Load(); stop != nil {
			action = stop.StopAction
		} else {
			reply := r.workspace.liveLotteryRequest(r.lifetime, r.token, "liveLotteryStatus", map[string]any{"id": r.job.id})
			var state liveLotteryTaskState
			if reply.Code == 200 && json.Unmarshal(reply.Data, &state) == nil && state.ID == r.job.id {
				action = state.OfflineAction
			}
		}
		if action == "stop-close" {
			if err := r.workspace.browsers.closeTaskBrowser(r.directory, r.page, r.workspace.browserSessionCheck(r.lifetime, r.token)); err != nil {
				log.Printf("close offline activity browser: %v", err)
			}
		} else if action == "stop" {
			r.keepTaskPage = true
		}
	}
	if !r.keepTaskPage && r.page != nil && !r.page.IsClosed() {
		_ = r.page.Close()
	}
}

func (r *liveTaskRunner) reportAccount(session *liveAccountSession, status string, at int64) {
	if status == "offline" {
		r.receiptMu.Lock()
		pending := r.receiptDone
		r.receiptMu.Unlock()
		if pending != nil {
			select {
			case <-pending:
			case <-r.ctx.Done():
				return
			}
		}
	}
	result := r.workspace.reportLiveAccountObservation(r.ctx, r.token, r.job.id, session, status, at)
	if result.StopAction == "stop" || result.StopAction == "stop-close" {
		r.offlineStop.Store(&result)
		r.stopRun()
	}
	if result.FirstOffline {
		r.workspace.notifyTaskSound(r.token, errorTaskSound)
		go r.workspace.tagBitBrowserExceptionBestEffort(r.ctx, r.token, r.windowID, "offline")
	}
}

func (r *liveTaskRunner) openTaskPage() error {
	return r.workspace.browsers.open(r.directory, true, r.check, func(taskPage playwright.Page) error {
		r.page = taskPage
		r.taskSession = observeLiveAccountSession(r.page, nil, func(session *liveAccountSession, status string, at int64) {
			if status == "offline" {
				r.offlineObserved.Store(true)
			}
			go r.reportAccount(session, status, at)
		})
		r.workspace.mu.Lock()
		r.job.accountSession = r.taskSession
		r.workspace.mu.Unlock()
		return nil
	})
}

func (r *liveTaskRunner) replaceTaskPage() error {
	previous := r.page
	if err := r.openTaskPage(); err != nil {
		return err
	}
	if previous != nil && !previous.IsClosed() {
		_ = previous.Close()
	}
	return nil
}

func (r *liveTaskRunner) closeRoundBrowser() {
	if r.page == nil {
		return
	}
	if err := r.workspace.browsers.closeTaskBrowser(r.directory, r.page, r.check); err == nil {
		r.page = nil
		r.browserStarted, r.waitingHomeOpened = false, false
		r.workspace.mu.Lock()
		r.job.accountSession = nil
		r.workspace.mu.Unlock()
	} else if r.ctx.Err() == nil {
		log.Printf("close browser between rounds: %v", err)
	}
}

func (r *liveTaskRunner) requestRoom(liveState *liveLotteryTaskState) (taskRoomAssignment, apiResponse) {
	var skipIDs []string
	now := time.Now().Unix()
	for key, deadline := range r.skipped {
		if deadline <= now {
			delete(r.skipped, key)
		} else if key[0] == r.actualKind {
			skipIDs = append(skipIDs, key[1])
		}
	}
	return r.workspace.requestTaskRoom(r.ctx, r.token, r.windowID, r.templateID, skipIDs, liveState)
}

func (r *liveTaskRunner) ensureBrowserReady() browserReadyOutcome {
	if err := openTaskBrowserWithRetry(r.check, r.openTaskPage, func(delay time.Duration) bool {
		return waitLotteryTick(r.ctx, delay)
	}); err != nil {
		if r.check() != nil {
			return browserReadyStop
		}
		r.browserStartFailures++
		message := browserOpenResponse(err).Message
		failure := r.updateStage(liveTaskBrowserStartError, message, nil, nil)
		for failure.Retryable && waitLotteryTick(r.ctx, initialMatchRetryDelay) {
			failure = r.updateStage(liveTaskBrowserStartError, message, nil, nil)
		}
		if r.check() != nil {
			return browserReadyStop
		}
		if failure.Code == 409 {
			return browserReadyRetry
		}
		var outcome liveLotteryTaskState
		if failure.Code != 200 || json.Unmarshal(failure.Data, &outcome) != nil || outcome.ID != r.job.id {
			return browserReadyStop
		}
		if outcome.Status == "waiting" && outcome.BrowserRetrySeconds > 0 {
			if r.managed {
				r.yieldedSlot = r.workspace.yieldLiveLotterySlot(r.job)
			}
			if !waitLotteryTick(r.ctx, time.Duration(outcome.BrowserRetrySeconds)*time.Second) {
				return browserReadyStop
			}
			return browserReadyRetry
		}
		if outcome.CloseBrowser {
			if err := r.workspace.browsers.closeTaskBrowser(r.directory, r.page, r.check); err != nil && r.ctx.Err() == nil {
				log.Printf("close browser after activity startup failure: %v", err)
			}
		}
		return browserReadyStop
	}
	r.browserStarted = true
	if r.check() != nil {
		return browserReadyStop
	}
	observedAt := time.Now().UnixMicro()
	profile := readTaskStartupAccount(r.ctx, r.page.Context().Request())
	previous, accepted := r.taskSession.recordObservation(profile.status, observedAt)
	if accepted && previous != profile.status {
		if profile.status == "offline" {
			r.offlineObserved.Store(true)
		}
		r.reportAccount(r.taskSession, profile.status, observedAt)
	}
	if r.check() != nil {
		return browserReadyStop
	}
	if accepted && profile.mutedDays != 0 {
		report := map[string]any{"id": r.job.id, "status": "accountMuted", "mutedDays": profile.mutedDays}
		reply := r.workspace.liveLotteryRequest(r.ctx, r.token, "liveLotteryUpdate", report)
		for reply.Retryable && waitLotteryTick(r.ctx, initialMatchRetryDelay) {
			reply = r.workspace.liveLotteryRequest(r.ctx, r.token, "liveLotteryUpdate", report)
		}
		var outcome liveLotteryTaskState
		if r.check() != nil || reply.Code != 200 || json.Unmarshal(reply.Data, &outcome) != nil || outcome.ID != r.job.id {
			return browserReadyStop
		}
		if outcome.Status == "failed" {
			go r.workspace.notifyTaskSound(r.token, errorTaskSound)
			go r.workspace.tagBitBrowserExceptionBestEffort(r.ctx, r.token, r.windowID, "muted")
			if outcome.CloseBrowser {
				if err := r.workspace.browsers.closeTaskBrowser(r.directory, r.page, r.check); err != nil && r.ctx.Err() == nil {
					log.Printf("close muted activity browser: %v", err)
				}
			} else {
				r.keepTaskPage = true
			}
		}
		if outcome.Status != "waiting" {
			return browserReadyStop
		}
	}
	return browserReadyOK
}

func (r *liveTaskRunner) runAssignedRoom(assignment taskRoomAssignment) bool {
	room := assignment.Room
	run, activity := runBrowserLottery, room.LotteryID
	if r.actualKind == "redBag" {
		run, activity = runBrowserRedBag, room.RedBagID
	}
	if activity == "" {
		r.updateStage("failed", "分配的活动与任务类型不一致", nil, nil)
		return false
	}
	r.assignmentKey = assignment.AssignmentKey
	if r.assignmentKey != "" {
		assigned := r.updateStage("assigned", "", nil, nil)
		if assigned.Code == 409 || assigned.Retryable {
			return true
		}
		if assigned.Code != 200 || r.check() != nil {
			return false
		}
		room.finishTemporaryRound = r.phase == "rest"
	}
	if r.page == nil || r.page.IsClosed() || r.page == r.failedNavigationPage {
		if err := r.replaceTaskPage(); err != nil {
			if failure := r.updateStage("failed", browserOpenResponse(err).Message, nil, nil); failure.Code == 409 {
				return true
			}
			return false
		}
	}
	var preparation apiResponse
	var participation <-chan apiResponse
	if r.job.scheduled {
		room.scheduleDeadline = r.job.scheduleDeadline.Load
	}
	advance := func(stage string, prepared browserTaskPreparation) apiResponse {
		switch stage {
		case "prepared":
			preparation = r.updateStage(stage, "", room, nil, prepared)
			return preparation
		case "joined":
			// Keep observing the draw while sending the confirmed participation to the local API.
			delivery := make(chan apiResponse, 1)
			done := make(chan struct{})
			r.receiptMu.Lock()
			r.receiptDone = done
			r.receiptMu.Unlock()
			participation = delivery
			go func() {
				defer close(done)
				delivery <- r.updateStage(stage, "", room, nil, prepared)
			}()
			return apiResponse{Code: 200}
		}
		return r.updateStage(stage, "", room, nil)
	}
	outcome := run(r.ctx, r.page, *room, assignment.RoomLoadTimeoutSeconds, advance)
	if outcome.retryRoomNavigation && r.check() == nil && time.Now().Unix() < room.EndTime {
		if err := r.replaceTaskPage(); err == nil && r.check() == nil {
			outcome = run(r.ctx, r.page, *room, assignment.RoomLoadTimeoutSeconds, advance)
		}
	}
	r.failedNavigationPage = nil
	if outcome.retryRoomNavigation {
		r.failedNavigationPage = r.page
	}
	if participation != nil {
		select {
		case saved := <-participation:
			if saved.Code != 200 && outcome.status != roomVerificationStatus {
				outcome = lotteryBrowserResult{status: "unconfirmed", message: "本机未能保存参与确认"}
			}
		case <-r.ctx.Done():
			return false
		}
	}
	if r.ctx.Err() != nil {
		return false
	}
	return r.settleOutcome(assignment, room, activity, outcome, preparation)
}

func (r *liveTaskRunner) settleOutcome(assignment taskRoomAssignment, room *taskRoom, activity string, outcome lotteryBrowserResult, preparation apiResponse) bool {
	if outcome.status != "skip" {
		exception := outcome.status == roomVerificationStatus || outcome.status == lotteryInsufficientBalanceStatus || outcome.status == "missingLottery"
		saved := r.updateStage(outcome.status, outcome.message, room, outcome.prize, browserTaskPreparation{
			receiptSource: outcome.receiptSource, platformReceiptHash: outcome.platformReceiptHash,
		})
		if exception && saved.Code == 409 {
			return true
		}
		var state liveLotteryTaskState
		if saved.Code != 200 || json.Unmarshal(saved.Data, &state) != nil || state.ID != r.job.id {
			return false
		}
		confirmed := state.Status
		if state.Progress != nil {
			confirmed = state.Progress.LastResult
		}
		settled := (outcome.status == "won" || outcome.status == "lost") && confirmed == outcome.status
		if settled && outcome.status == "won" {
			go r.workspace.notifyTaskSound(r.token, winTaskSound)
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
				go r.workspace.tagBitBrowserExceptionBestEffort(r.ctx, r.token, r.windowID, bitTag)
			}
			if state.Status == "failed" {
				go r.workspace.notifyTaskSound(r.token, errorTaskSound)
				if state.CloseBrowser {
					r.closeRoundBrowser()
				} else {
					r.keepTaskPage = true
				}
			}
		}
		if settled && state.Progress != nil && state.Progress.AfterDrawUntil != nil {
			r.closeAfterWait = assignment.CloseBrowserAfterBagOpen
			return true
		}
		if assignment.CloseBrowserAfterBagOpen && settled && state.Status != "completed" {
			if err := r.workspace.browsers.closeTaskBrowser(r.directory, r.page, r.check); err != nil && r.ctx.Err() == nil {
				log.Printf("close settled activity browser: %v", err)
			}
		}
		if state.Status != "waiting" {
			return false
		}
		if outcome.status == "unconfirmed" || exception {
			r.skipped[[2]string{r.actualKind, activity}] = room.EndTime
		}
		return true
	}
	if preparation.Code != 0 && preparation.Code != 409 {
		r.updateStage("failed", "本机未能登记待参与活动", nil, nil)
		return false
	}
	var paused liveLotteryTaskState
	var stale struct {
		TemplateChanged bool `json:"templateChanged"`
	}
	if json.Unmarshal(preparation.Data, &stale) == nil && stale.TemplateChanged {
		return true
	}
	if json.Unmarshal(preparation.Data, &paused) == nil && paused.ID == r.job.id && paused.Progress != nil {
		pausedPhase, _ := paused.activityScope()
		if r.phase != pausedPhase || r.templateRevision != paused.Progress.TemplateRevision || paused.Progress.ResumeAt != nil && (paused.Progress.Fill == nil || paused.Progress.Fill.BlockedAt != nil) {
			return true
		}
	}
	if outcome.reportMatchMessage {
		r.nextMatchMessage = outcome.message
	}
	r.skipped[[2]string{r.actualKind, activity}] = room.EndTime
	return true
}
