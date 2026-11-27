package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"math"
	"math/rand/v2"
	"net/http"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const defaultCollectionThreads = 5

const collectionFeedPath = "/webcast/feed/"
const collectionFeedURL = liveHome + "webcast/feed/" + liveBrowserQuery +
	"&enter_from=page_refresh&channel=channel_pc_web&request_tag_from=web&need_map=1&liveid=1&is_draw=1&inner_from_drawer=0" +
	"&custom_count=8&action=load_more&action_type=loadmore&enter_source=web_homepage_hot_web_live_card&source_key=web_homepage_hot_web_live_card"

const (
	collectionRoundInterval       = 30 * time.Second
	collectionCheckRetryInterval  = 20 * time.Second
	collectionUploadRetryInterval = 41 * time.Second
	collectionFeedWindow          = 5 * time.Second
	collectionPanelWindow         = 12 * time.Second
	collectionRoomLimit           = 20 * time.Second
	collectionRoomNavigationLimit = 15 * time.Second
)

var (
	errCollectionDiscoveryRetry = errors.New("直播活动首页暂时不可用")
	errCollectionCheckRetry     = errors.New("直播活动查重暂时不可用")
	errCollectionRateLimited    = errors.New("平台限制了采集请求，已停止采集。")
)

type lotteryCollectionState struct {
	Status         string  `json:"status"`
	Checked        int     `json:"checked"`
	Submitted      int     `json:"submitted"`
	Message        string  `json:"message,omitempty"`
	Automatic      bool    `json:"automatic,omitempty"`
	ThreadCount    float64 `json:"threadCount"`
	Scope          string  `json:"scope"`
	AccountSession string  `json:"accountSession,omitempty"`
	SourceWindowID int64   `json:"sourceWindowId,omitempty"`
	SourceCount    int     `json:"sourceCount,omitempty"`
}

type lotteryCollectionJob struct {
	cancel             context.CancelFunc
	state              lotteryCollectionState
	restartForTasks    bool
	restartDirectories []string
	accountSession     *liveAccountSession
	sourceSessions     []*liveAccountSession
	startup            chan error
}

type collectionWorker struct {
	page           playwright.Page
	details        playwright.APIRequestContext
	unavailable    atomic.Bool
	onExit         func(playwright.Page)
	lotteryDetails func() playwright.APIRequestContext
}

type collectionRoomIDs struct {
	Lottery     []string `json:"lotteryWebRidList"`
	RedBag      []string `json:"redBagWebRidList"`
	entries     map[string]browserRoomEntry
	conflicts   map[string]struct{}
	rateLimited bool
}

func (rooms *collectionRoomIDs) rejectIdentity(id string) {
	if rooms.conflicts == nil {
		rooms.conflicts = make(map[string]struct{})
	}
	rooms.conflicts[id] = struct{}{}
	delete(rooms.entries, id)
}

func (rooms *collectionRoomIDs) addEntry(id string, entry browserRoomEntry) {
	if _, rejected := rooms.conflicts[id]; rejected {
		return
	}
	if previous, exists := rooms.entries[id]; exists {
		if previous.RoomID != entry.RoomID {
			rooms.rejectIdentity(id)
		}
		return
	}
	if rooms.entries == nil {
		rooms.entries = make(map[string]browserRoomEntry)
	}
	rooms.entries[id] = entry
}

func (rooms *collectionRoomIDs) mergeFeed(next collectionRoomIDs) {
	for _, id := range next.Lottery {
		if !slices.Contains(rooms.Lottery, id) {
			rooms.Lottery = append(rooms.Lottery, id)
		}
	}
	for _, id := range next.RedBag {
		if !slices.Contains(rooms.RedBag, id) {
			rooms.RedBag = append(rooms.RedBag, id)
		}
	}
	for id := range next.conflicts {
		rooms.rejectIdentity(id)
	}
	for id, entry := range next.entries {
		rooms.addEntry(id, entry)
	}
}

func (workspace *Workspace) StartLotteryCollection(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台采集直播活动。"}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	return workspace.startLotteryCollectionLocked(false)
}

func (workspace *Workspace) startLotteryCollectionLocked(automatic bool) apiResponse {
	return workspace.startLotteryCollectionInBrowserLocked(automatic, "", 0)
}

func (workspace *Workspace) StartWindowLotteryCollection(ctx context.Context, windowID int64) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != http.StatusOK {
		return result
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token != token || ctx.Err() != nil {
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试。"}
	}
	return workspace.startLotteryCollectionInBrowserLocked(false, directory, windowID)
}

func (workspace *Workspace) startLotteryCollectionInBrowserLocked(automatic bool, directory string, windowID int64) apiResponse {
	if workspace.token == "" || workspace.userID <= 0 {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	if job := workspace.collection; job != nil && (job.state.Status == "running" || job.state.Status == "stopping") {
		if windowID != 0 && job.state.SourceWindowID != windowID {
			return apiResponse{Code: 409, Message: "请先停止当前采集，再切换采集会话。"}
		}
		if automatic && job.state.Status == "stopping" {
			job.restartForTasks = true
		}
		return collectionResponse(workspace.lotteryCollectionStateLocked())
	}
	if directory == "" {
		var err error
		directory, err = manualLiveRoomDirectory(workspace.userID)
		if err != nil {
			return apiResponse{Code: 500, Message: "无法找到 Playwright 资料目录。"}
		}
	}
	state := lotteryCollectionState{
		Status: "running", Automatic: automatic, ThreadCount: workspace.collectionThreadCountLocked(), SourceWindowID: windowID,
	}
	return workspace.beginCollectionJobLocked(state, nil, func(ctx context.Context, job *lotteryCollectionJob, token string) {
		workspace.runLotteryCollection(ctx, job, directory, token)
	})
}

func (workspace *Workspace) beginCollectionJobLocked(state lotteryCollectionState, startup chan error, run func(context.Context, *lotteryCollectionJob, string)) apiResponse {
	ctx, cancel := context.WithCancel(context.Background())
	job := &lotteryCollectionJob{cancel: cancel, startup: startup, state: state}
	workspace.collection = job
	go run(ctx, job, workspace.token)
	return collectionResponse(workspace.lotteryCollectionStateLocked())
}

func (workspace *Workspace) startTaskAfterCollection(ctx context.Context, token string, timeout time.Duration, begin func(chan error) apiResponse, start func() apiResponse) apiResponse {
	startup := make(chan error, 1)
	workspace.mu.Lock()
	if workspace.token != token || ctx.Err() != nil {
		workspace.mu.Unlock()
		return browserOpenResponse(errBrowserSessionChanged)
	}
	if current := workspace.collection; current != nil && (current.state.Status == "running" || current.state.Status == "stopping") {
		workspace.mu.Unlock()
		return apiResponse{Code: 409, Message: "采集状态已变更，请重新启动任务。"}
	}
	response := begin(startup)
	job := workspace.collection
	workspace.mu.Unlock()
	if response.Code != http.StatusOK {
		return response
	}
	accepted := false
	defer func() {
		if !accepted {
			workspace.mu.Lock()
			if workspace.collection == job && job.state.Status == "running" {
				job.state.Status = "stopping"
				job.cancel()
			}
			workspace.mu.Unlock()
		}
	}()
	timer := time.NewTimer(timeout)
	defer timer.Stop()
	select {
	case err := <-startup:
		if errors.Is(err, context.Canceled) || errors.Is(err, errBrowserSessionChanged) {
			return browserOpenResponse(errBrowserSessionChanged)
		}
		if err != nil {
			return apiResponse{Code: 424, Message: "所选账号窗口未能启动采集。" + err.Error()}
		}
	case <-ctx.Done():
		return browserOpenResponse(errBrowserSessionChanged)
	case <-timer.C:
		return apiResponse{Code: 504, Message: "等待所选账号窗口启动采集超时。"}
	}
	workspace.mu.Lock()
	ready := workspace.token == token && workspace.collection == job && job.state.Status == "running"
	workspace.mu.Unlock()
	if !ready || ctx.Err() != nil {
		return apiResponse{Code: 409, Message: "所选账号窗口的采集已停止，请重试。"}
	}
	accepted = true
	return start()
}

func (workspace *Workspace) SetLotteryCollectionThreadCount(ctx context.Context, value float64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台修改采集线程数。"}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	return workspace.setLotteryCollectionThreadCountLocked(value)
}

func (workspace *Workspace) setLotteryCollectionThreadCountLocked(value float64) apiResponse {
	if workspace.token == "" || workspace.userID <= 0 {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	if job := workspace.collection; job != nil && (job.state.Status == "running" || job.state.Status == "stopping") {
		return apiResponse{Code: 409, Message: "请在采集停止后修改线程数。"}
	}
	if math.IsNaN(value) {
		value = 1
	}
	workspace.collectionThreads = min(defaultCollectionThreads, max(1, value))
	return collectionResponse(workspace.lotteryCollectionStateLocked())
}

func (workspace *Workspace) collectionThreadCountLocked() float64 {
	if workspace.collectionThreads == 0 {
		return defaultCollectionThreads
	}
	return workspace.collectionThreads
}

func (workspace *Workspace) SetLotteryCollectionScope(ctx context.Context, scope string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台修改采集范围。"}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	return workspace.setLotteryCollectionScopeLocked(scope)
}

func (workspace *Workspace) setLotteryCollectionScopeLocked(scope string) apiResponse {
	if workspace.token == "" || workspace.userID <= 0 {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	if scope != "all" && scope != "lottery" && scope != "redBag" {
		return apiResponse{Code: 400, Message: "请选择有效的采集范围。"}
	}
	workspace.collectionScope = scope
	return collectionResponse(workspace.lotteryCollectionStateLocked())
}

func (workspace *Workspace) lotteryCollectionScopeLocked() string {
	if collection := workspace.collection; collection != nil && collection.state.Automatic &&
		(collection.state.Status == "running" || collection.state.Status == "stopping") {
		var needed collectionKinds
		for _, task := range workspace.liveLottery {
			if task.collectionKinds == 0 {
				return "all"
			}
			needed |= task.collectionKinds
		}
		if needed == 0 && collection.state.Scope != "" {
			return collection.state.Scope
		}
		switch needed {
		case collectLottery:
			return "lottery"
		case collectRedBag:
			return "redBag"
		default:
			return "all"
		}
	}
	if workspace.collectionScope == "" {
		return "all"
	}
	return workspace.collectionScope
}

func (workspace *Workspace) lotteryCollectionStateLocked() lotteryCollectionState {
	state := lotteryCollectionState{Status: "idle"}
	if job := workspace.collection; job != nil {
		state = job.state
		if state.Status == "running" {
			state.AccountSession = job.accountSession.currentStatus()
			for _, session := range job.sourceSessions {
				if status := session.currentStatus(); status == "online" || state.AccountSession == "" {
					state.AccountSession = status
				}
			}
		}
	}
	state.ThreadCount = workspace.collectionThreadCountLocked()
	state.Scope = workspace.lotteryCollectionScopeLocked()
	return state
}

func (workspace *Workspace) startTaskLotteryCollection(token string) {
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token == token && len(workspace.liveLottery) > 0 {
		workspace.startLotteryCollectionLocked(true)
	}
}

func (workspace *Workspace) stopTaskLotteryCollectionLocked() {
	if job := workspace.collection; job != nil {
		job.restartForTasks = false
		job.restartDirectories = nil
		if job.state.Automatic && job.state.Status == "running" {
			job.state.Status = "stopping"
			job.cancel()
		}
	}
}

func (workspace *Workspace) StopLotteryCollection(ctx context.Context) apiResponse {
	return workspace.lotteryCollectionStatus(ctx, true)
}

func (workspace *Workspace) LotteryCollectionStatus(ctx context.Context) apiResponse {
	return workspace.lotteryCollectionStatus(ctx, false)
}

func (workspace *Workspace) lotteryCollectionStatus(ctx context.Context, stop bool) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台查看采集任务。"}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	job := workspace.collection
	if stop && job != nil {
		job.restartForTasks = false
		job.restartDirectories = nil
		if job.state.Status == "running" {
			job.state.Status = "stopping"
			job.cancel()
		}
	}
	return collectionResponse(workspace.lotteryCollectionStateLocked())
}

func (workspace *Workspace) clearLotteryCollectionLocked() {
	if workspace.collection != nil {
		workspace.collection.cancel()
		workspace.collection = nil
	}
}

func collectionResponse(state lotteryCollectionState) apiResponse {
	data, _ := json.Marshal(state)
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) runLotteryCollection(ctx context.Context, job *lotteryCollectionJob, directory, token string) {
	defer job.cancel()
	workerCount := int(math.Ceil(job.state.ThreadCount))
	var listing playwright.Page
	workers := make([]playwright.Page, 0, workerCount)
	check := workspace.browserSessionCheck(ctx, token)
	err := workspace.browsers.openPage(directory, true, check, func(browser *managedBrowser, page playwright.Page) error {
		listing = page
		browser.collectionPage = page
		for range workerCount {
			if err := check(); err != nil {
				return err
			}
			worker, err := page.Context().NewPage()
			if err != nil {
				return err
			}
			workers = append(workers, worker)
		}
		return nil
	})
	closePages := sync.OnceFunc(func() {
		for _, worker := range workers {
			if !worker.IsClosed() {
				_ = worker.Close()
			}
		}
		if listing != nil && !listing.IsClosed() {
			_ = listing.Close()
		}
	})
	reconnected := make(chan struct{}, 1)
	if err == nil {
		session := observeLiveAccountSession(listing, reconnected, nil)
		workspace.mu.Lock()
		job.accountSession = session
		workspace.mu.Unlock()
	}
	if err == nil {
		err = workspace.scanLotteryRooms(ctx, token, listing, workers, closePages, reconnected, func(checked, submitted int) {
			workspace.mu.Lock()
			job.state.Checked += checked
			job.state.Submitted += submitted
			workspace.mu.Unlock()
		})
	}
	closePages()
	workspace.finishLotteryCollection(ctx, job, token, err)
}

func (workspace *Workspace) finishLotteryCollection(ctx context.Context, job *lotteryCollectionJob, token string, err error) {
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	job.state.Status = "stopped"
	if err != nil && ctx.Err() == nil && !errors.Is(err, context.Canceled) && !errors.Is(err, errBrowserSessionChanged) {
		job.state.Status = "failed"
		job.state.Message = err.Error()
		if errors.Is(err, errPlaywrightNotReady) || errors.Is(err, errPlaywrightPage) {
			job.state.Message = browserOpenResponse(err).Message
		}
	}
	if workspace.collection == job && workspace.token == token && job.restartForTasks && len(workspace.liveLottery) > 0 {
		if len(job.restartDirectories) != 0 {
			workspace.startScheduledCollectionLocked(job.restartDirectories)
		} else {
			workspace.startLotteryCollectionLocked(true)
		}
	}
}

func confirmCollectionAccount(ctx context.Context, page playwright.Page, session *liveAccountSession) error {
	if err := openBrowserPage(page, liveHome); err != nil {
		var status roomHTTPError
		if errors.As(err, &status) && status == http.StatusTooManyRequests {
			return errCollectionRateLimited
		}
		return err
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	endpoint := liveHome + strings.TrimPrefix(liveSelfAccountPath, "/") + liveBrowserQuery
	observedAt := time.Now().UnixMicro()
	body, err := readAccountInventoryResponse(page.Context().Request(), endpoint, 64<<10)
	if errors.Is(err, errBrowserRequestRateLimited) {
		return errCollectionRateLimited
	}
	var profile liveSelfAccountResponse
	if err != nil || json.Unmarshal(body, &profile) != nil || !profile.signedIn() {
		return errors.New("请先在所选账号窗口登录抖音。")
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	if current, valid := officialLiveURL(page.URL()); !valid || current != liveHome {
		return errors.New("采集窗口已离开直播首页。")
	}
	session.mu.Lock()
	defer session.mu.Unlock()
	if session.closed {
		return errors.New("采集窗口已关闭。")
	}
	if observedAt >= session.requestTime {
		session.requestTime, session.status, session.offlineAt = observedAt, "online", 0
	}
	if session.status != "online" {
		return errors.New("所选账号窗口的登录状态已变更。")
	}
	return nil
}

func (workspace *Workspace) scanLotteryRooms(ctx context.Context, token string, listing playwright.Page, pages []playwright.Page, closePages func(), reconnected <-chan struct{}, progress func(int, int)) error {
	return workspace.scanLotterySources(ctx, token, []*collectionSource{{listing: listing}}, pages, 0, closePages, reconnected, progress)
}

func (workspace *Workspace) scanLotterySources(ctx context.Context, token string, sources []*collectionSource, fixedPages []playwright.Page, threads int, closePages func(), reconnected <-chan struct{}, progress func(int, int)) (scanErr error) {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	stopClosing := context.AfterFunc(ctx, closePages)
	defer stopClosing()
	if len(sources) == 0 || (threads == 0 && len(fixedPages) == 0) {
		return nil
	}
	var activeSources atomic.Int32
	activeSources.Store(int32(len(sources)))
	for _, source := range sources {
		stop := func(playwright.Page) {
			if source.unavailable.CompareAndSwap(false, true) && activeSources.Add(-1) == 0 {
				cancel()
			}
		}
		source.listing.OnClose(stop)
		source.listing.OnCrash(stop)
		defer source.listing.RemoveListener("close", stop)
		defer source.listing.RemoveListener("crash", stop)
		if source.listing.IsClosed() {
			stop(source.listing)
		}
	}
	var progressMu sync.Mutex
	report := func(checked, submitted int) {
		progressMu.Lock()
		defer progressMu.Unlock()
		progress(checked, submitted)
	}
	upload := &collectionUploadQueue{ready: make(chan struct{}, 1)}
	uploadFinished := make(chan error, 1)
	go func() {
		err := workspace.uploadCollectedActivities(ctx, token, upload, report)
		uploadFinished <- err
		if err != nil {
			cancel()
		}
	}()
	defer func() {
		cancel()
		if err := <-uploadFinished; err != nil {
			scanErr = err
		}
	}()
	submit := func(activities browserActivities) bool {
		if ctx.Err() != nil {
			return false
		}
		upload.add(activities)
		return true
	}

	workers, unbindWorkers := bindCollectionWorkers(fixedPages, cancel)
	defer unbindWorkers()
	check := workspace.browserSessionCheck(ctx, token)
	for {
		if err := check(); err != nil {
			return err
		}
		source := pickCollectionSource(sources)
		if source == nil {
			if !waitLotteryTick(ctx, 5*time.Second) {
				return ctx.Err()
			}
			continue
		}
		listing := source.listing
		workspace.mu.Lock()
		scope := workspace.lotteryCollectionScopeLocked()
		workspace.mu.Unlock()
		roomIDs, err := discoverCollectionRooms(ctx, listing, func() collectionRoomIDs {
			return readCollectionFeed(listing.Context().Request(), collectionFeedURL)
		})
		if ctx.Err() != nil {
			return ctx.Err()
		}
		if errors.Is(err, errCollectionRateLimited) {
			return err
		}
		if source.unavailable.Load() || listing.IsClosed() || errors.Is(err, errCollectionDiscoveryRetry) {
			if !waitLotteryTick(ctx, 2*time.Second+rand.N(3*time.Second)) {
				return ctx.Err()
			}
			continue
		}
		if err != nil {
			return err
		}
		switch scope {
		case "lottery":
			roomIDs.RedBag = nil
		case "redBag":
			roomIDs.Lottery = nil
		}
		delay := collectionRoundInterval
		if len(roomIDs.Lottery)+len(roomIDs.RedBag) > 0 {
			pending, err := workspace.uncollectedActivityRooms(ctx, token, roomIDs)
			switch {
			case errors.Is(err, errCollectionCheckRetry):
				delay = collectionCheckRetryInterval
			case err != nil:
				return err
			default:
				var collectErr error
				if threads == 0 {
					collectErr = workspace.collectRoomBatch(ctx, token, workers, pending, submit, report)
				} else {
					collectErr = workspace.collectSourceRoomBatch(ctx, token, source, sources, threads, pending, submit, report)
				}
				if collectErr != nil {
					return collectErr
				}
			}
		}
		timer := time.NewTimer(delay)
		var sessionReady <-chan struct{}
		if delay == collectionRoundInterval {
			sessionReady = reconnected
		}
		select {
		case <-ctx.Done():
			timer.Stop()
			return ctx.Err()
		case <-sessionReady:
			timer.Stop()
		case <-timer.C:
		}
	}
}

func bindCollectionWorkers(pages []playwright.Page, closeLast func()) ([]collectionWorker, func()) {
	var available atomic.Int32
	available.Store(int32(len(pages)))
	workers := make([]collectionWorker, len(pages))
	for index, page := range pages {
		worker := &workers[index]
		worker.page, worker.details = page, page.Context().Request()
		worker.onExit = func(playwright.Page) {
			if worker.unavailable.CompareAndSwap(false, true) && available.Add(-1) == 0 {
				closeLast()
			}
		}
		page.OnClose(worker.onExit)
		page.OnCrash(worker.onExit)
		if page.IsClosed() {
			worker.onExit(page)
		}
	}
	return workers, func() {
		for index := range workers {
			worker := &workers[index]
			worker.page.RemoveListener("close", worker.onExit)
			worker.page.RemoveListener("crash", worker.onExit)
		}
	}
}

func (workspace *Workspace) collectSourceRoomBatch(ctx context.Context, token string, source *collectionSource, sources []*collectionSource, threads int, pending collectionRoomIDs, submit func(browserActivities) bool, progress func(int, int)) error {
	if len(pending.Lottery)+len(pending.RedBag) == 0 {
		return ctx.Err()
	}
	var pages []playwright.Page
	for range threads {
		if ctx.Err() != nil || source.listing.IsClosed() {
			break
		}
		page, err := source.listing.Context().NewPage()
		if err != nil {
			break
		}
		pages = append(pages, page)
	}
	if len(pages) == 0 {
		return ctx.Err()
	}
	closePages := sync.OnceFunc(func() {
		for _, page := range pages {
			if !page.IsClosed() {
				_ = page.Close()
			}
		}
	})
	defer closePages()
	stopClosing := context.AfterFunc(ctx, closePages)
	defer stopClosing()
	workers, unbindWorkers := bindCollectionWorkers(pages, func() {})
	defer unbindWorkers()
	for index := range workers {
		workers[index].lotteryDetails = func() playwright.APIRequestContext {
			if picked := pickCollectionSource(sources); picked != nil {
				return picked.listing.Context().Request()
			}
			return nil
		}
	}
	return workspace.collectRoomBatch(ctx, token, workers, pending, submit, progress)
}

func (workspace *Workspace) collectRoomBatch(ctx context.Context, token string, workers []collectionWorker, pending collectionRoomIDs, submit func(browserActivities) bool, progress func(int, int)) error {
	ordered := make([]string, 0, len(pending.Lottery)+len(pending.RedBag))
	wanted := make(map[string]collectionKinds)
	for _, group := range []struct {
		rooms []string
		kind  collectionKinds
	}{{pending.Lottery, collectLottery}, {pending.RedBag, collectRedBag}} {
		for _, room := range group.rooms {
			if wanted[room] == 0 {
				ordered = append(ordered, room)
			}
			wanted[room] |= group.kind
		}
	}
	if len(ordered) == 0 {
		return ctx.Err()
	}
	queue := make(chan string, len(ordered))
	for _, room := range ordered {
		queue <- room
	}
	close(queue)

	round, cancel := context.WithCancel(ctx)
	defer cancel()
	detailRequests, stopDetailRequests := context.WithCancel(round)
	defer stopDetailRequests()
	check := workspace.browserSessionCheck(round, token)
	var results sync.Mutex
	var firstError error
	var running sync.WaitGroup
	for index := range workers {
		worker := &workers[index]
		if worker.unavailable.Load() {
			continue
		}
		running.Go(func() {
			for !worker.unavailable.Load() && round.Err() == nil {
				room, queued := <-queue
				if !queued {
					return
				}
				err := check()
				collected := 0
				if err == nil {
					var feedEntry *browserRoomEntry
					remaining := wanted[room]
					if entry, ok := pending.entries[room]; ok {
						feedEntry = &entry
					}
					if feedEntry != nil && worker.details != nil && detailRequests.Err() == nil {
						activities, rejected, denial := readCollectionRoomDetails(detailRequests, worker.details, room, *feedEntry, remaining, worker.lotteryDetails)
						remaining &^= rejected
						if denial == http.StatusTooManyRequests {
							stopDetailRequests()
						}
						if activities.count() != 0 && !worker.unavailable.Load() && round.Err() == nil && submit(activities) {
							collected = activities.count()
							if len(activities.Lotteries) != 0 {
								remaining &^= collectLottery
							}
							if len(activities.RedBags) != 0 {
								remaining &^= collectRedBag
							}
						}
						if denial != 0 {
							remaining = 0
						}
					}
					if remaining != 0 && !worker.unavailable.Load() && detailRequests.Err() == nil {
						var pageCollected int
						pageCollected, err = collectBrowserRoom(round, worker.page, liveHome+room, remaining, feedEntry, submit)
						collected += pageCollected
					}
					if errors.Is(err, playwright.ErrTargetClosed) {
						worker.onExit(worker.page)
						err = nil
					}
				}
				results.Lock()
				if round.Err() == nil {
					if err != nil {
						firstError = err
						cancel()
					} else if !worker.unavailable.Load() || collected > 0 {
						progress(1, 0)
					}
				}
				results.Unlock()
			}
		})
	}
	running.Wait()
	if firstError != nil {
		return firstError
	}
	if detailRequests.Err() != nil && round.Err() == nil {
		return errCollectionRateLimited
	}
	return ctx.Err()
}

func discoverCollectionRooms(ctx context.Context, page playwright.Page, readFeed func() collectionRoomIDs) (collectionRoomIDs, error) {
	requests := make(chan playwright.Request, 16)
	frame := page.MainFrame()
	started := float64(time.Now().UnixMilli())
	fromFeed := func(request playwright.Request, after float64) bool {
		target := liveRoomResponseURL(request, frame, after)
		if target == nil || target.Path != collectionFeedPath {
			return false
		}
		referer, valid := officialLiveURL(request.Headers()["referer"])
		return valid && referer == liveHome
	}
	enqueue := func(request playwright.Request) {
		select {
		case requests <- request:
		default:
		}
	}
	// A request that fails before receiving a response has no Playwright start timestamp.
	var observed sync.Map
	onStarted := func(request playwright.Request) {
		if fromFeed(request, 0) {
			observed.Store(request, struct{}{})
		}
	}
	onFinished := func(request playwright.Request) {
		observed.Delete(request)
		if fromFeed(request, started) {
			enqueue(request)
		}
	}
	onFailed := func(request playwright.Request) {
		if _, seen := observed.LoadAndDelete(request); seen {
			enqueue(request)
		}
	}
	page.OnRequest(onStarted)
	page.OnRequestFinished(onFinished)
	page.OnRequestFailed(onFailed)
	defer page.RemoveListener("request", onStarted)
	defer page.RemoveListener("requestfinished", onFinished)
	defer page.RemoveListener("requestfailed", onFailed)
	if err := openBrowserPage(page, liveHome); err != nil {
		var status roomHTTPError
		if errors.As(err, &status) && status == http.StatusTooManyRequests {
			return collectionRoomIDs{}, errCollectionRateLimited
		}
		if errors.Is(err, errPlaywrightPage) || (errors.As(err, &status) && status >= 500 && status < 600) {
			return collectionRoomIDs{}, errCollectionDiscoveryRetry
		}
		return collectionRoomIDs{}, err
	}
	timer := time.NewTimer(5 * time.Second)
	defer timer.Stop()
	discoveryDeadline := time.Now().Add(30 * time.Second)
	fallbackTimer := timer.C
	var feedDeadline <-chan time.Time
	var candidates collectionRoomIDs
	var visibleRooms <-chan []string
	var fallbackRooms []string
	var requestedFeed <-chan collectionRoomIDs
	feedFailed := false
	feedUnauthorized := false
	var feedTimer *time.Timer
	defer func() {
		if feedTimer != nil {
			feedTimer.Stop()
		}
	}()
	startFeedWindow := func() {
		if feedDeadline == nil {
			feedTimer = time.NewTimer(min(collectionFeedWindow, time.Until(discoveryDeadline)))
			feedDeadline = feedTimer.C
			fallbackTimer, visibleRooms = nil, nil
		}
	}
	for {
		select {
		case <-ctx.Done():
			return collectionRoomIDs{}, ctx.Err()
		case <-feedDeadline:
			if ctx.Err() != nil {
				return collectionRoomIDs{}, ctx.Err()
			}
			if current, valid := officialLiveURL(page.URL()); page.IsClosed() || !valid || current != liveHome {
				return collectionRoomIDs{}, nil
			}
			return candidates, nil
		case <-fallbackTimer:
			fallbackTimer = nil
			if current, valid := officialLiveURL(page.URL()); page.IsClosed() || !valid || current != liveHome {
				return collectionRoomIDs{}, nil
			}
			if len(fallbackRooms) != 0 {
				return collectionRoomIDs{Lottery: fallbackRooms, RedBag: fallbackRooms}, ctx.Err()
			}
			if readFeed != nil && !feedFailed && !feedUnauthorized && ctx.Err() == nil {
				result := make(chan collectionRoomIDs, 1)
				requestedFeed = result
				go func() { result <- readFeed() }()
			}
			found := make(chan []string, 1)
			visibleRooms = found
			linkWait := 25 * time.Second
			if feedFailed {
				linkWait = time.Second
			}
			go func() {
				found <- visibleCollectionRoomLinks(page, linkWait)
			}()
		case rooms := <-visibleRooms:
			visibleRooms = nil
			if len(rooms) == 0 && feedFailed {
				return collectionRoomIDs{}, errCollectionDiscoveryRetry
			}
			if len(rooms) == 0 || feedFailed {
				return collectionRoomIDs{Lottery: rooms, RedBag: rooms}, nil
			}
			// Visible links can render before the homepage sends its marked activity list.
			fallbackRooms = rooms
			timer.Reset(time.Until(discoveryDeadline))
			fallbackTimer = timer.C
		case rooms := <-requestedFeed:
			requestedFeed = nil
			if rooms.rateLimited {
				return collectionRoomIDs{}, errCollectionRateLimited
			}
			if current, valid := officialLiveURL(page.URL()); ctx.Err() == nil && !page.IsClosed() && valid && current == liveHome &&
				!feedFailed && !feedUnauthorized && feedDeadline == nil && len(rooms.Lottery)+len(rooms.RedBag) != 0 {
				candidates.mergeFeed(rooms)
				startFeedWindow()
			}
		case request := <-requests:
			if current, valid := officialLiveURL(page.URL()); valid && current == liveHome {
				if request.Failure() != nil {
					feedFailed = true
					continue
				}
				rooms, marked := collectionRoomsFromFeed(request)
				candidates.mergeFeed(rooms)
				if marked {
					startFeedWindow()
					continue
				}
				if response, err := request.ExistingResponse(); err == nil && response != nil {
					status := response.Status()
					if status == http.StatusTooManyRequests {
						return collectionRoomIDs{}, errCollectionRateLimited
					}
					feedUnauthorized = feedUnauthorized || status == http.StatusUnauthorized
					feedFailed = feedFailed || status == http.StatusForbidden || status >= 500 && status < 600
				}
			}
		}
	}
}

func collectionRoomsFromFeed(request playwright.Request) (collectionRoomIDs, bool) {
	var reply collectionFeedResponse
	if !readBrowserResponse(request, &reply) {
		return collectionRoomIDs{}, false
	}
	return reply.rooms()
}

func readCollectionFeed(request playwright.APIRequestContext, endpoint string) collectionRoomIDs {
	body, err := readAccountInventoryResponse(request, endpoint, 2<<20)
	if err != nil {
		return collectionRoomIDs{rateLimited: errors.Is(err, errBrowserRequestRateLimited)}
	}
	var reply collectionFeedResponse
	if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil {
		return collectionRoomIDs{}
	}
	rooms, _ := reply.rooms()
	unverified := func(id string) bool {
		_, ok := rooms.entries[id]
		return !ok
	}
	rooms.Lottery = slices.DeleteFunc(rooms.Lottery, unverified)
	rooms.RedBag = slices.DeleteFunc(rooms.RedBag, unverified)
	return rooms
}

type collectionFeedResponse struct {
	StatusCode *int              `json:"status_code"`
	Data       []json.RawMessage `json:"data"`
}

func (reply collectionFeedResponse) rooms() (collectionRoomIDs, bool) {
	if reply.StatusCode != nil && *reply.StatusCode != 0 {
		return collectionRoomIDs{}, false
	}
	seenLottery := make(map[string]bool, len(reply.Data))
	seenRedBag := make(map[string]bool, len(reply.Data))
	var rooms collectionRoomIDs
	found := false
	for _, raw := range reply.Data {
		var element struct {
			Data struct {
				browserRoomData
				Owner struct {
					WebRID browserNumericID `json:"web_rid"`
				} `json:"owner"`
				Others struct {
					Benefit struct {
						HasLottery any `json:"has_ongoing_lottery"`
						HasRedBag  any `json:"has_ongoing_lucky_money"`
					} `json:"web_enter_benefit_point_data"`
				} `json:"others"`
			} `json:"data"`
		}
		if json.Unmarshal(raw, &element) != nil {
			continue
		}
		benefit := element.Data.Others.Benefit
		found = found || benefit.HasLottery != nil || benefit.HasRedBag != nil
		id := string(element.Data.Owner.WebRID)
		if !liveRoomID.MatchString(id) {
			continue
		}
		if entry := element.Data.browserRoomData.entry(); reply.StatusCode != nil && liveRoomID.MatchString(entry.RoomID) {
			rooms.addEntry(id, entry)
		}
		if activityFeedFlag(benefit.HasLottery) && !seenLottery[id] {
			seenLottery[id] = true
			rooms.Lottery = append(rooms.Lottery, id)
		}
		if activityFeedFlag(benefit.HasRedBag) && !seenRedBag[id] {
			seenRedBag[id] = true
			rooms.RedBag = append(rooms.RedBag, id)
		}
	}
	return rooms, found
}

func activityFeedFlag(flag any) bool {
	switch value := flag.(type) {
	case bool:
		return value
	case string:
		return value != ""
	case float64:
		return value != 0
	}
	return false
}

func visibleCollectionRoomLinks(page playwright.Page, wait time.Duration) []string {
	result, err := page.WaitForFunction(`() => {
		const rooms = new Set();
		for (const link of document.querySelectorAll('a[href]')) {
			if (!link.getClientRects().length) continue;
			try {
				const url = new URL(link.getAttribute('href'), document.baseURI);
				if (url.origin === 'https://live.douyin.com' && /^\/[0-9]{1,20}\/?$/.test(url.pathname)) {
					rooms.add(url.pathname.split('/')[1]);
				}
			} catch {}
		}
		return rooms.size ? [...rooms] : false;
	}`, nil, playwright.PageWaitForFunctionOptions{Timeout: playwright.Float(float64(wait.Milliseconds()))})
	if err != nil {
		return nil
	}
	defer result.Dispose()
	if current, valid := officialLiveURL(page.URL()); !valid || current != liveHome {
		return nil
	}
	value, err := result.JSONValue()
	links, ok := value.([]any)
	if err != nil || !ok {
		return nil
	}
	rooms := make([]string, 0, len(links))
	for _, item := range links {
		if id, ok := item.(string); ok && liveRoomID.MatchString(id) {
			rooms = append(rooms, id)
		}
	}
	return rooms
}

func (workspace *Workspace) uncollectedActivityRooms(ctx context.Context, token string, roomIDs collectionRoomIDs) (collectionRoomIDs, error) {
	payload, _ := json.Marshal(struct {
		collectionRoomIDs
		RequireExecutionDetails bool `json:"requireExecutionDetails"`
	}{collectionRoomIDs: roomIDs, RequireExecutionDetails: true})
	result := workspace.requestWithToken(ctx, "POST", "/api/v2/checkLiveRoom", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	if result.Retryable {
		return collectionRoomIDs{}, errCollectionCheckRetry
	}
	if result.Code != 200 {
		return collectionRoomIDs{}, errors.New(result.Message)
	}
	var data collectionRoomIDs
	if json.Unmarshal(result.Data, &data) != nil {
		return collectionRoomIDs{}, errCollectionCheckRetry
	}
	restrict := func(requested, reply []string) []string {
		pending := make(map[string]bool, len(reply))
		for _, room := range reply {
			pending[room] = true
		}
		rooms := make([]string, 0, len(reply))
		for _, room := range requested {
			if pending[room] {
				rooms = append(rooms, room)
			}
		}
		return rooms
	}
	return collectionRoomIDs{
		Lottery: restrict(roomIDs.Lottery, data.Lottery),
		RedBag:  restrict(roomIDs.RedBag, data.RedBag),
		entries: roomIDs.entries,
	}, nil
}

func collectBrowserRoom(ctx context.Context, page playwright.Page, destination string, wanted collectionKinds, feedEntry *browserRoomEntry, submit func(browserActivities) bool) (int, error) {
	if err := ctx.Err(); err != nil {
		return 0, err
	}
	navigationTimeout := collectionRoomNavigationLimit
	if deadline, ok := ctx.Deadline(); ok {
		navigationTimeout = min(navigationTimeout, time.Until(deadline))
	}
	observed := observeBrowserCollection(page, destination)
	defer observed.stop()
	if err := navigatePlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateCommit,
		Timeout:   playwright.Float(max(1, float64(navigationTimeout.Milliseconds()))),
	}); err != nil {
		if page.IsClosed() || errors.Is(err, playwright.ErrTargetClosed) {
			return 0, playwright.ErrTargetClosed
		}
		if errors.Is(err, errPlaywrightPage) {
			// A closing target can abort navigation before Playwright emits the close event.
			timer := time.NewTimer(250 * time.Millisecond)
			defer timer.Stop()
			select {
			case <-observed.closed:
				return 0, playwright.ErrTargetClosed
			case <-ctx.Done():
				return 0, ctx.Err()
			case <-timer.C:
			}
		}
		return 0, nil
	}
	roomCtx, cancel := context.WithTimeout(ctx, collectionRoomLimit)
	defer cancel()
	collected := 0
	waitForBrowserActivities(roomCtx, page, destination, wanted, observed, collectionPanelWindow, feedEntry, func(activities browserActivities) bool {
		if ctx.Err() != nil || !submit(activities) {
			return false
		}
		collected += activities.count()
		return true
	})
	return collected, nil
}
