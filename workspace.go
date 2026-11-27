package main

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net"
	"net/http"
	"strconv"
	"sync"
	"time"

	"github.com/egoist/mygo"
)

const apiOrigin = "http://127.0.0.1:8788"

type apiResponse struct {
	Code      int             `json:"code"`
	Message   string          `json:"message,omitempty"`
	Data      json.RawMessage `json:"data"`
	Retryable bool            `json:"retryable,omitempty"`
}

var workspaceRoutes = map[string]string{
	"health": "/health", "register": "/api/user/register", "login": "/api/user/login", "logout": "/api/user/logout",
	"listTemplates": "/api/lottery/taskTemplateList", "saveTemplate": "/api/lottery/taskTemplateSave",
	"duplicateTemplate": "/api/lottery/taskTemplateDuplicate", "deleteTemplate": "/api/lottery/taskTemplateDelete",
	"previewBagPlan": "/api/templates/previewBagPlan", "inspectBagRound": "/api/templates/inspectBagRound",
	"startTestBagTask": "/api/manager/startTask", "stopTestBagTask": "/api/manager/stopTask", "getTestBagTask": "/api/manager/testTaskStatus",
	"syncTestTaskTemplate":    "/api/manager/syncTestTaskTemplate",
	"syncLiveTemplate":        "/api/manager/syncLiveTemplate",
	"listTestTaskSyncTargets": "/api/manager/listTestTaskSyncTargets",
	"listBrowserGroups":       "/api/manager/getGroupList", "saveBrowserGroup": "/api/browser/saveGroup",
	"removeBrowserGroup": "/api/browser/removeGroup", "saveBrowserWindow": "/api/browser/saveAccount",
	"bindWindowTaskTemplate": "/api/browser/bindTaskTemplate",
	"removeBrowserWindow":    "/api/browser/removeAccount",
	"matchAccountRoom":       "/api/manager/assignRoom",
	"listTaskSchedules":      "/api/taskSchedules/list", "saveTaskSchedule": "/api/taskSchedules/save",
	"setTaskScheduleEnabled": "/api/taskSchedules/setEnabled", "removeTaskSchedule": "/api/taskSchedules/remove",
	"importHistory": "/api/history/import", "listHistory": "/api/history/list",
	"getDailySchedule": "/api/reports/schedule/get", "saveDailySchedule": "/api/reports/schedule/save", "listDailyReports": "/api/reports/runs",
	"getDiagnostics": "/api/diagnostics/get", "saveDiagnostics": "/api/diagnostics/set",
	"getNotificationSounds": "/api/notifications/sounds/get", "saveNotificationSounds": "/api/notifications/sounds/set",
	"getNotificationSettings": "/api/notifications/settings/get", "saveNotificationSettings": "/api/notifications/settings/set",
	"testFeishuNotification": "/api/notifications/feishu/test",
	"getValue":               "/api/database/jsondb/get", "setValue": "/api/database/jsondb/set", "deleteValue": "/api/database/jsondb/delete",
}

type Workspace struct {
	mu                   sync.Mutex
	page                 *mygo.Page
	desktopProfile       string
	token                string
	userID               int64
	client               *http.Client
	browsers             workspaceBrowsers
	collection           *lotteryCollectionJob
	collectionThreads    float64
	collectionScope      string
	liveLottery          map[int64]*workspaceLiveLottery
	liveLotteryPending   []*workspaceLiveLottery
	liveLotteryRunning   int
	taskConcurrency      float64
	taskSettingsMu       sync.Mutex
	windowPinMu          sync.Mutex
	liveScheduleCancel   context.CancelFunc
	liveScheduleChanged  chan struct{}
	liveScheduleRevision uint64
}

func newWorkspace() *Workspace {
	dialer := &net.Dialer{Timeout: 2 * time.Second}
	return &Workspace{client: &http.Client{
		Transport:     &http.Transport{DialContext: dialer.DialContext, IdleConnTimeout: 30 * time.Second},
		CheckRedirect: func(_ *http.Request, _ []*http.Request) error { return http.ErrUseLastResponse },
	}}
}

func (workspace *Workspace) setPage(page *mygo.Page) {
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	workspace.page = page
}

func (workspace *Workspace) trustedCaller(ctx context.Context) bool {
	caller := mygo.CallerPage(ctx)
	workspace.mu.Lock()
	page := workspace.page
	workspace.mu.Unlock()
	return caller != nil && caller == page && localPage(caller.URL())
}

func (workspace *Workspace) WindowAlwaysOnTop(ctx context.Context) apiResponse {
	return workspace.windowAlwaysOnTop(ctx, nil)
}

func (workspace *Workspace) SetWindowAlwaysOnTop(ctx context.Context, enabled bool) apiResponse {
	return workspace.windowAlwaysOnTop(ctx, &enabled)
}

func (workspace *Workspace) windowAlwaysOnTop(ctx context.Context, enabled *bool) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台设置窗口置顶"}
	}
	workspace.windowPinMu.Lock()
	defer workspace.windowPinMu.Unlock()
	window := mygo.CallerPage(ctx).Window()
	if window == nil || window.IsDestroyed() {
		return apiResponse{Code: 503, Message: "工作台窗口不可用"}
	}
	pinned := window.IsAlwaysOnTop()
	if enabled != nil {
		window.SetAlwaysOnTop(*enabled)
		if window.IsAlwaysOnTop() != *enabled {
			return apiResponse{Code: 500, Message: "设置置顶失败"}
		}
		if err := saveWindowPin(*enabled); err != nil {
			window.SetAlwaysOnTop(pinned)
			return apiResponse{Code: 500, Message: "保存置顶设置失败"}
		}
		pinned = *enabled
	}
	data, _ := json.Marshal(pinned)
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) Request(ctx context.Context, action string, payload any) apiResponse {
	route, ok := workspaceRoutes[action]
	if !ok || !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "不支持的本地请求"}
	}
	method := http.MethodPost
	var body io.Reader
	var data []byte
	if action == "health" {
		method = http.MethodGet
	} else {
		var err error
		data, err = json.Marshal(payload)
		if err != nil || len(data) > 1<<20 {
			return apiResponse{Code: 400, Message: "请求数据无效或超过 1 MiB"}
		}
		body = bytes.NewReader(data)
	}
	if action == "logout" {
		workspace.mu.Lock()
		workspace.clearLiveScheduleDispatchLocked()
		job, token := workspace.clearLiveLotteryLocked(), workspace.token
		workspace.mu.Unlock()
		workspace.stopDetachedLiveLottery(ctx, token, job)
	}
	reply := workspace.request(ctx, method, route, "application/json", body, 5*time.Second)
	if action == "login" {
		if reply.Code == 200 {
			workspace.request(ctx, http.MethodPost, workspaceRoutes["getDiagnostics"], "application/json", bytes.NewReader([]byte("{}")), 2*time.Second)
		}
		return rememberLoginReply(reply, data)
	}
	return reply
}

func (workspace *Workspace) request(ctx context.Context, method, route, contentType string, body io.Reader, limit time.Duration) apiResponse {
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	reply := workspace.requestWithToken(ctx, method, route, contentType, body, limit, token)
	if route == workspaceRoutes["syncLiveTemplate"] && reply.Code == 200 {
		workspace.wakeSyncedMatches(reply.Data)
	}
	return reply
}

func (workspace *Workspace) requestWithToken(ctx context.Context, method, route, contentType string, body io.Reader, limit time.Duration, token string) apiResponse {
	requestCtx, cancel := context.WithTimeout(ctx, limit)
	defer cancel()
	workspace.mu.Lock()
	current := workspace.token == token
	workspace.mu.Unlock()
	if !current {
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试"}
	}
	request, err := http.NewRequestWithContext(requestCtx, method, apiOrigin+route, body)
	if err != nil {
		return apiResponse{Code: 400, Message: "无法创建本地请求"}
	}
	request.Header.Set("Content-Type", contentType)
	if route == "/api/user/login" && workspace.desktopProfile != "" {
		request.Header.Set("X-Qihang-Desktop-Profile", workspace.desktopProfile)
	}
	if token != "" {
		request.Header.Set("Authorization", "Bearer "+token)
	}
	response, err := workspace.client.Do(request)
	if err != nil {
		return apiResponse{Code: 503, Message: "无法连接本地 Go 服务，请检查 Docker 容器。", Retryable: true}
	}
	defer response.Body.Close()
	var result apiResponse
	if err := json.NewDecoder(io.LimitReader(response.Body, 16<<20)).Decode(&result); err != nil || result.Code != response.StatusCode {
		return apiResponse{Code: 502, Message: "本地服务返回了无效响应", Retryable: true}
	}
	if result.Code == 200 {
		switch route {
		case workspaceRoutes["saveTaskSchedule"], workspaceRoutes["setTaskScheduleEnabled"], workspaceRoutes["removeTaskSchedule"]:
			stoppedRun, _ := strconv.ParseInt(response.Header.Get("X-Qihang-Stopped-Schedule-Run"), 10, 64)
			_ = response.Body.Close()
			return workspace.completeLiveScheduleMutation(ctx, token, stoppedRun, result)
		}
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.token != token {
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试"}
	}
	result.Retryable = result.Code == 500 || result.Code == 502 || result.Code == 503 || result.Code == 504
	if route == "/api/user/login" && result.Code == 200 {
		var login struct {
			UserID          int64           `json:"userId"`
			UserName        string          `json:"userName"`
			Session         string          `json:"session"`
			TaskConcurrency json.RawMessage `json:"taskConcurrency"`
		}
		if json.Unmarshal(result.Data, &login) != nil || len(login.Session) != 43 || login.UserName == "" || login.UserID <= 0 {
			return apiResponse{Code: 502, Message: "本地服务返回了无效会话"}
		}
		workspace.clearLotteryCollectionLocked()
		workspace.clearLiveScheduleDispatchLocked()
		workspace.clearLiveLotteryLocked()
		workspace.browsers.setWindowArrangement(windowArrangement{}, true)
		workspace.token = login.Session
		workspace.userID = login.UserID
		var concurrency float64
		_ = json.Unmarshal(login.TaskConcurrency, &concurrency)
		workspace.taskConcurrency = normalizeTaskConcurrency(concurrency)
		if workspace.page != nil {
			workspace.startLiveScheduleDispatchLocked(login.Session)
		}
		result.Data, _ = json.Marshal(map[string]string{"userName": login.UserName})
	} else if (route == "/api/user/logout" && result.Code == 200) || (route != "/api/user/login" && result.Code == 401) {
		workspace.clearLotteryCollectionLocked()
		workspace.clearLiveScheduleDispatchLocked()
		workspace.clearLiveLotteryLocked()
		workspace.browsers.setWindowArrangement(windowArrangement{}, true)
		workspace.token = ""
		workspace.userID = 0
		workspace.taskConcurrency = 0
	} else if result.Code == 200 && (route == workspaceRoutes["getDiagnostics"] || route == workspaceRoutes["saveDiagnostics"]) {
		workspace.browsers.setWindowArrangement(readWindowArrangement(result.Data), false)
	}
	return result
}

func (workspace *Workspace) close(ctx context.Context) {
	workspace.mu.Lock()
	workspace.clearLotteryCollectionLocked()
	workspace.clearLiveScheduleDispatchLocked()
	job, token := workspace.clearLiveLotteryLocked(), workspace.token
	workspace.mu.Unlock()
	workspace.stopDetachedLiveLottery(ctx, token, job)
	workspace.browsers.stop()
	workspace.mu.Lock()
	signedIn := workspace.token != ""
	workspace.mu.Unlock()
	if signedIn {
		workspace.request(ctx, http.MethodPost, "/api/user/logout", "application/json", nil, 2*time.Second)
	}
	workspace.client.CloseIdleConnections()
}
