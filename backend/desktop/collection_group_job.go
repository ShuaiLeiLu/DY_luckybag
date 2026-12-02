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
	"sync"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
)

type collectionSource struct {
	listing     playwright.Page
	session     *liveAccountSession
	unavailable atomic.Bool
}

func pickCollectionSource(sources []*collectionSource) *collectionSource {
	available := make([]*collectionSource, 0, len(sources))
	for _, source := range sources {
		if !source.unavailable.Load() && !source.listing.IsClosed() &&
			(source.session == nil || source.session.currentStatus() == "online") {
			available = append(available, source)
		}
	}
	if len(available) == 0 {
		return nil
	}
	return available[rand.IntN(len(available))]
}

func groupCollectionWindowIDs(data json.RawMessage, selected []int64) ([]int64, bool) {
	if len(selected) == 0 {
		return nil, false
	}
	remaining := make(map[int64]bool, len(selected))
	for _, id := range selected {
		if id <= 0 || remaining[id] {
			return nil, false
		}
		remaining[id] = true
	}
	var groups []struct {
		Windows []struct {
			ID int64 `json:"id"`
		} `json:"windows"`
	}
	if json.Unmarshal(data, &groups) != nil {
		return nil, false
	}
	var candidates []int64
	seen := make(map[int64]bool)
	for _, group := range groups {
		matched := false
		for _, window := range group.Windows {
			if remaining[window.ID] {
				delete(remaining, window.ID)
				matched = true
			}
		}
		if matched {
			for _, window := range group.Windows {
				if window.ID > 0 && !seen[window.ID] {
					candidates = append(candidates, window.ID)
					seen[window.ID] = true
				}
			}
		}
	}
	if len(remaining) > 0 {
		return nil, false
	}
	return candidates, len(candidates) > 0
}

func (workspace *Workspace) StartLiveTasksUsingGroupCollection(ctx context.Context, accounts []liveTaskAccount, kind string, cookies []string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台准备采集。"}
	}
	windowIDs := liveTaskAccountWindows(accounts)
	var start func() apiResponse
	switch kind {
	case "lottery":
		start = func() apiResponse {
			if len(accounts) == 1 {
				return workspace.StartLiveLotteryTask(ctx, accounts[0].WindowID, accounts[0].TemplateID)
			}
			return workspace.StartLiveLotteryBatch(ctx, windowIDs, accounts[0].TemplateID)
		}
	case "redBag":
		start = func() apiResponse { return workspace.StartLiveRedBagTask(ctx, windowIDs, accounts[0].TemplateID) }
	case "bound":
		start = func() apiResponse { return workspace.StartBoundLiveTasks(ctx, accounts) }
	default:
		return apiResponse{Code: 400, Message: "无法识别直播任务类型。"}
	}
	if len(accounts) == 0 {
		return apiResponse{Code: 400, Message: "请选择要启动直播任务的账号窗口。"}
	}
	workspace.mu.Lock()
	token, userID := workspace.token, workspace.userID
	workspace.mu.Unlock()
	if token == "" || userID <= 0 {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	reply := workspace.requestWithToken(ctx, "POST", "/api/manager/getGroupList", "application/json", bytes.NewReader([]byte("{}")), 5*time.Second, token)
	if reply.Code != http.StatusOK {
		return reply
	}
	candidates, valid := groupCollectionWindowIDs(reply.Data, windowIDs)
	if !valid {
		return apiResponse{Code: 404, Message: "所选任务窗口已变更，请刷新账号分组。"}
	}
	var directories []string
	for _, candidate := range candidates {
		directory, result := workspace.browserDirectoryForWindow(ctx, token, candidate)
		switch result.Code {
		case http.StatusOK:
			directories = append(directories, directory)
		case http.StatusUnauthorized, http.StatusForbidden, http.StatusConflict:
			return result
		}
	}
	if len(directories) == 0 {
		return apiResponse{Code: 424, Message: "所选分组没有可用的采集窗口。"}
	}
	payload, _ := json.Marshal(map[string]any{"accounts": accounts, "taskType": kind})
	reply = workspace.requestWithToken(ctx, "POST", "/api/manager/liveCollectionScope", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	if reply.Code != http.StatusOK {
		return reply
	}
	var initial struct {
		Scope string `json:"scope"`
	}
	if json.Unmarshal(reply.Data, &initial) != nil || initial.Scope != "all" && initial.Scope != "lottery" && initial.Scope != "redBag" {
		return apiResponse{Code: 502, Message: "本机服务返回了无效的采集范围。"}
	}
	cookies = normalizeCollectionCookies(cookies)
	if len(cookies) != 0 {
		return workspace.startTaskAfterCollection(ctx, token, 45*time.Second, func(startup chan error) apiResponse {
			return workspace.beginCookieCollectionLocked(cookies, initial.Scope, startup)
		}, start)
	}
	return workspace.startTaskAfterCollection(ctx, token, time.Duration(len(directories))*35*time.Second, func(startup chan error) apiResponse {
		return workspace.beginGroupCollectionLocked(directories, initial.Scope, startup)
	}, start)
}

func (workspace *Workspace) beginCookieCollectionLocked(cookies []string, scope string, startup chan error) apiResponse {
	state := lotteryCollectionState{
		Status: "running", Automatic: true, ThreadCount: workspace.collectionThreadCountLocked(), Scope: scope,
		AvailableCK: len(cookies), TotalCK: len(cookies),
	}
	return workspace.beginCollectionJobLocked(state, startup, func(ctx context.Context, job *lotteryCollectionJob, token string) {
		workspace.runCookieLotteryCollection(ctx, job, token, cookies, startup)
	})
}

func (workspace *Workspace) beginGroupCollectionLocked(directories []string, scope string, startup chan error) apiResponse {
	state := lotteryCollectionState{Status: "running", Automatic: true, ThreadCount: workspace.collectionThreadCountLocked(), Scope: scope}
	return workspace.beginCollectionJobLocked(state, startup, func(ctx context.Context, job *lotteryCollectionJob, token string) {
		workspace.runGroupLotteryCollection(ctx, job, token, directories)
	})
}

func (workspace *Workspace) startScheduledCollectionLocked(directories []string) {
	if workspace.token == "" || workspace.userID <= 0 || len(directories) == 0 {
		return
	}
	if current := workspace.collection; current != nil {
		switch current.state.Status {
		case "running":
			if len(current.groupSources) == 0 || pickCollectionSource(current.groupSources) != nil {
				return
			}
			current.state.Status = "stopping"
			current.cancel()
			fallthrough
		case "stopping":
			current.restartForTasks = true
			for _, directory := range directories {
				if !slices.Contains(current.restartDirectories, directory) {
					current.restartDirectories = append(current.restartDirectories, directory)
				}
			}
			return
		}
	}
	if len(workspace.scheduledCollectionCookies) != 0 {
		workspace.beginCookieCollectionLocked(workspace.scheduledCollectionCookies, "", nil)
		return
	}
	workspace.beginGroupCollectionLocked(directories, "", nil)
}

func (workspace *Workspace) runGroupLotteryCollection(ctx context.Context, job *lotteryCollectionJob, token string, directories []string) {
	// For BitBrowser windows, extract cookies directly via /browser/detail and run the
	// 2.0.10 pure-HTTP collector (zero visible BitBrowser windows opened for collection).
	var bitIDs []string
	for _, directory := range directories {
		if bitID, isBit := parseBitBrowserDirectory(directory); isBit {
			bitIDs = append(bitIDs, bitID)
		}
	}
	if len(bitIDs) > 0 {
		manager := workspace.ensureBitBrowserManager()
		var cookies []string
		for _, bitID := range bitIDs {
			if ctx.Err() != nil {
				break
			}
			header, empty, malformed, err := manager.windowDetailCookie(ctx, bitID)
			if err == nil && !empty && !malformed && header != "" {
				cookies = append(cookies, header)
			}
		}
		cookies = normalizeCollectionCookies(cookies)
		if len(cookies) > 0 {
			workspace.runHTTPCookieLotteryCollection(ctx, job, token, cookies, job.startup)
			return
		}
		defer job.cancel()
		err := errors.New("所选比特浏览器分组没有可用 Cookie，请先在比特窗口中登录抖音或手动导入 CK。")
		if job.startup != nil {
			job.startup <- err
		}
		workspace.finishLotteryCollection(ctx, job, token, err)
		return
	}
	defer job.cancel()
	var sources []*collectionSource
	var rateLimit error
	check := workspace.browserSessionCheck(ctx, token)
	reconnected := make(chan struct{}, 1)
	for _, directory := range directories {
		if check() != nil {
			break
		}
		source := &collectionSource{}
		err := workspace.browsers.openPage(directory, true, check, func(browser *managedBrowser, page playwright.Page) error {
			source.listing = page
			browser.collectionPage = page
			return nil
		})
		if err == nil {
			source.session = observeLiveAccountSession(source.listing, reconnected, nil)
			err = confirmCollectionAccount(ctx, source.listing, source.session)
		}
		if err != nil {
			if source.listing != nil && !source.listing.IsClosed() {
				_ = source.listing.Close()
			}
			if errors.Is(err, errCollectionRateLimited) {
				rateLimit = err
				break
			}
			continue
		}
		sources = append(sources, source)
	}
	closePages := sync.OnceFunc(func() {
		for _, source := range sources {
			if !source.listing.IsClosed() {
				_ = source.listing.Close()
			}
		}
	})
	err := check()
	if err == nil {
		err = rateLimit
	}
	if err == nil && pickCollectionSource(sources) == nil {
		err = errors.New("所选分组没有已登录抖音的采集窗口。")
	}
	if err == nil {
		workspace.mu.Lock()
		job.groupSources, job.state.SourceCount = sources, len(sources)
		workspace.mu.Unlock()
	}
	if job.startup != nil {
		job.startup <- err
	}
	if err == nil {
		err = workspace.scanLotterySources(ctx, token, sources, int(math.Ceil(job.state.ThreadCount)), closePages, reconnected, func(checked, lotteries, redBags int) {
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
