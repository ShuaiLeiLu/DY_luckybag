package main

import (
	"context"
	"encoding/json"
	"errors"
	"math"
	"net/http"
	"sync"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const defaultCollectionThreads = 5

const collectionFeedPath = "/webcast/feed/"
const collectionFeedURL = liveHome + "webcast/feed/" + liveBrowserQuery +
	"&enter_from=page_refresh&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_platform=Win32&browser_name=Chrome&browser_version=114.0.0.0" +
	"&channel=channel_pc_web&request_tag_from=web&need_map=1&liveid=1&is_draw=1&inner_from_drawer=0" +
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
	Status               string  `json:"status"`
	Checked              int     `json:"checked"`
	Submitted            int     `json:"submitted"`
	LotteryLiveRoomCount int     `json:"lotteryLiveRoomCount"`
	RedBagLiveRoomCount  int     `json:"redBagLiveRoomCount"`
	AvailableCK          int     `json:"availableCk"`
	TotalCK              int     `json:"totalCk"`
	Message              string  `json:"message,omitempty"`
	Automatic            bool    `json:"automatic,omitempty"`
	ThreadCount          float64 `json:"threadCount"`
	Scope                string  `json:"scope"`
	AccountSession       string  `json:"accountSession,omitempty"`
	SourceWindowID       int64   `json:"sourceWindowId,omitempty"`
	SourceCount          int     `json:"sourceCount,omitempty"`
}

type lotteryCollectionJob struct {
	cancel             context.CancelFunc
	state              lotteryCollectionState
	restartForTasks    bool
	restartDirectories []string
	accountSession     *liveAccountSession
	groupSources       []*collectionSource
	startup            chan error
}

func (workspace *Workspace) StartLotteryCollection(ctx context.Context, cookies []string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台采集直播活动。"}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	return workspace.startLotteryCollectionLocked(false, cookies)
}

func (workspace *Workspace) startLotteryCollectionLocked(automatic bool, cookies []string) apiResponse {
	return workspace.startLotteryCollectionInBrowserLocked(automatic, "", 0, cookies)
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
	return workspace.startLotteryCollectionInBrowserLocked(false, directory, windowID, nil)
}

func (workspace *Workspace) startLotteryCollectionInBrowserLocked(automatic bool, directory string, windowID int64, cookies []string) apiResponse {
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
	cookies = normalizeCollectionCookies(cookies)
	if len(cookies) != 0 && directory == "" {
		state := lotteryCollectionState{
			Status: "running", Automatic: automatic, ThreadCount: workspace.collectionThreadCountLocked(),
			AvailableCK: len(cookies), TotalCK: len(cookies), SourceWindowID: windowID,
		}
		return workspace.beginCollectionJobLocked(state, nil, func(ctx context.Context, job *lotteryCollectionJob, token string) {
			workspace.runCookieLotteryCollection(ctx, job, token, cookies, nil)
		})
	}
	if directory == "" {
		state := lotteryCollectionState{
			Status: "running", Automatic: automatic, ThreadCount: workspace.collectionThreadCountLocked(), SourceWindowID: windowID,
		}
		return workspace.beginCollectionJobLocked(state, nil, func(ctx context.Context, job *lotteryCollectionJob, token string) {
			workspace.runRunningAccountLotteryCollection(ctx, job, token)
		})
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
	if workspace.onlineCount != nil {
		workspace.onlineCount.start()
	}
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
			for _, source := range job.groupSources {
				if status := source.session.currentStatus(); status == "online" || state.AccountSession == "" {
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
		workspace.startLotteryCollectionLocked(true, nil)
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
	if workspace.onlineCount != nil {
		workspace.onlineCount.stop()
	}
}

func collectionResponse(state lotteryCollectionState) apiResponse {
	data, _ := json.Marshal(state)
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) runLotteryCollection(ctx context.Context, job *lotteryCollectionJob, directory, token string) {
	defer job.cancel()
	source := &collectionSource{}
	check := workspace.browserSessionCheck(ctx, token)
	err := workspace.browsers.openPage(directory, true, check, func(browser *managedBrowser, page playwright.Page) error {
		source.listing = page
		browser.collectionPage = page
		return nil
	})
	closePages := sync.OnceFunc(func() {
		if source.listing != nil && !source.listing.IsClosed() {
			_ = source.listing.Close()
		}
	})
	reconnected := make(chan struct{}, 1)
	if err == nil {
		session := observeLiveAccountSession(source.listing, reconnected, nil)
		workspace.mu.Lock()
		job.accountSession = session
		workspace.mu.Unlock()
	}
	if err == nil {
		err = workspace.scanLotterySources(ctx, token, []*collectionSource{source}, int(math.Ceil(job.state.ThreadCount)), closePages, reconnected, func(checked, lotteries, redBags int) {
			workspace.mu.Lock()
			job.state.Checked += checked
			job.state.LotteryLiveRoomCount += lotteries
			job.state.RedBagLiveRoomCount += redBags
			job.state.Submitted = job.state.LotteryLiveRoomCount + job.state.RedBagLiveRoomCount
			workspace.mu.Unlock()
		})
	}
	closePages()
	workspace.finishLotteryCollection(ctx, job, token, err)
}

func (workspace *Workspace) finishLotteryCollection(ctx context.Context, job *lotteryCollectionJob, token string, err error) {
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.collection == job && workspace.onlineCount != nil {
		workspace.onlineCount.stop()
	}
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
			workspace.startLotteryCollectionLocked(true, nil)
		}
	}
}

func confirmCollectionAccount(ctx context.Context, page playwright.Page, session *liveAccountSession) error {
	return confirmCollectionAccountWith(ctx, page, session, page.Context().Request())
}

func confirmCollectionAccountWith(ctx context.Context, page playwright.Page, session *liveAccountSession, request playwright.APIRequestContext) error {
	if err := openCollectionAccountPage(ctx, page); err != nil {
		return err
	}
	cookies, err := page.Context().Cookies(liveHome)
	if err != nil {
		return errors.New("读取账号窗口 Cookie 失败。")
	}
	return confirmCollectionAccountOnPage(ctx, page, session, request, collectionCookieHeader(cookies))
}

func confirmCollectionAccountWithHeader(ctx context.Context, page playwright.Page, session *liveAccountSession, request playwright.APIRequestContext, cookieHeader string) error {
	if err := openCollectionAccountPage(ctx, page); err != nil {
		return err
	}
	return confirmCollectionAccountOnPage(ctx, page, session, request, cookieHeader)
}

func openCollectionAccountPage(ctx context.Context, page playwright.Page) error {
	if err := loadBackgroundBrowserPage(page, liveHome); err != nil {
		var status roomHTTPError
		if errors.As(err, &status) && status == http.StatusTooManyRequests {
			return errCollectionRateLimited
		}
		return err
	}
	return ctx.Err()
}

func confirmCollectionAccountOnPage(ctx context.Context, page playwright.Page, session *liveAccountSession, request playwright.APIRequestContext, cookieHeader string) error {
	if cookieHeader == "" {
		return errors.New("请先在所选账号窗口登录抖音。")
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	observedAt := time.Now().UnixMicro()
	body, err := readCollectionCookieAccountResponse(request, collectionCookieAccountURL, cookieHeader, 64<<10)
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
