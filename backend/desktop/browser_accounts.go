package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/mxschmitt/playwright-go"
)

var browserProfileID = regexp.MustCompile(`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`)

func (workspace *Workspace) browserSessionCheck(ctx context.Context, token string) func() error {
	return func() error {
		workspace.mu.Lock()
		defer workspace.mu.Unlock()
		if ctx.Err() != nil || workspace.token != token {
			return errBrowserSessionChanged
		}
		return nil
	}
}

func (workspace *Workspace) CheckBrowserRuntime(ctx context.Context) apiResponse {
	return workspace.CheckBrowserApiStatus(ctx, bitBrowserConfig{})
}

func (workspace *Workspace) ownedBrowserDirectory(ctx context.Context, windowID int64) (string, string, apiResponse) {
	if !workspace.trustedCaller(ctx) {
		return "", "", apiResponse{Code: 403, Message: "只允许从本地工作台控制账号窗口"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return "", "", apiResponse{Code: 401, Message: "请先登录本地工作台"}
	}
	directory, result := workspace.browserDirectoryForWindow(ctx, token, windowID)
	return directory, token, result
}

func (workspace *Workspace) browserDirectoryForWindow(ctx context.Context, token string, windowID int64) (string, apiResponse) {
	payload, _ := json.Marshal(map[string]int64{"windowId": windowID})
	result := workspace.requestWithToken(ctx, "POST", "/api/browser/openAccountBrowser", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	if result.Code != 200 {
		return "", result
	}
	var account struct {
		ProfileID  string `json:"profileId"`
		ExternalID string `json:"externalId"`
		Seq        int    `json:"seq"`
	}
	if json.Unmarshal(result.Data, &account) != nil {
		return "", apiResponse{Code: 502, Message: "本地服务返回了无效的浏览器资料编号"}
	}
	if extID := strings.TrimSpace(account.ExternalID); extID != "" {
		manager := workspace.ensureBitBrowserManager()
		if _, _, ok := manager.endpoint(); !ok {
			manager.probe(ctx, workspace.loadSavedBitBrowserConfig(ctx, token))
		}
		directory := bitBrowserDirectory(extID)
		workspace.mu.Lock()
		if workspace.token == token {
			workspace.browsers.mu.Lock()
			if workspace.browsers.bitWindows == nil {
				workspace.browsers.bitWindows = make(map[int64]bitBrowserWindowMeta)
			}
			workspace.browsers.bitWindows[windowID] = bitBrowserWindowMeta{ExternalID: extID, Seq: account.Seq}
			workspace.browsers.mu.Unlock()
			workspace.browsers.rememberAccountWindow(directory, windowID)
		}
		workspace.mu.Unlock()
		return directory, apiResponse{Code: 200}
	}
	if !browserProfileID.MatchString(account.ProfileID) {
		return "", apiResponse{Code: 502, Message: "本地服务返回了无效的浏览器资料编号"}
	}
	home, err := localBrowserHome()
	if err != nil {
		return "", apiResponse{Code: 500, Message: "无法找到当前 Windows 用户的本机数据目录"}
	}
	directory := filepath.Join(home, "PlaywrightProfiles", account.ProfileID)
	workspace.mu.Lock()
	if workspace.token == token {
		workspace.browsers.rememberAccountWindow(directory, windowID)
	}
	workspace.mu.Unlock()
	return directory, apiResponse{Code: 200}
}

func (workspace *Workspace) OpenAccountBrowser(ctx context.Context, windowID int64) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	return accountBrowserOpenResponse(workspace.browsers.open(directory, false, workspace.browserSessionCheck(ctx, token), func(page playwright.Page) error {
		return openAccountBrowserPage(page, liveHome)
	}))
}

func (workspace *Workspace) CloseAccountBrowser(ctx context.Context, windowID int64) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	if err := workspace.browsers.close(directory, workspace.browserSessionCheck(ctx, token)); err != nil {
		if errors.Is(err, errBrowserSessionChanged) {
			return browserOpenResponse(err)
		}
		return apiResponse{Code: 500, Message: "无法确认账号浏览器窗口已关闭"}
	}
	return apiResponse{Code: 200}
}

func (workspace *Workspace) AssignAccountRoom(ctx context.Context, windowID, templateID int64) apiResponse {
	return workspace.AssignNextAccountRoom(ctx, windowID, templateID, nil)
}

func (workspace *Workspace) AssignNextAccountRoom(ctx context.Context, windowID, templateID int64, skippedActivityIDs []string) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	return workspace.assignAccountRoom(ctx, directory, token, windowID, templateID, skippedActivityIDs...)
}

type taskRoom struct {
	WebRID                    string   `json:"webRid"`
	RoomID                    string   `json:"roomId"`
	EndTime                   int64    `json:"endTime"`
	LotteryID                 string   `json:"lotteryId"`
	RedBagID                  string   `json:"redBagId"`
	RedBagSubType             string   `json:"redBagSubType"`
	LotteryType               *float64 `json:"type"`
	autoPauseLive             bool
	disableBalanceCheck       bool
	lotteryFindTimeoutSeconds int64
	redBagFindTimeoutSeconds  int64
	redBagPanelMaxRemaining   *float64
	finishTemporaryRound      bool
	scheduleDeadline          func() *time.Time
	beforeJoinWait            *activityTimingRange
	preciseSecondJoin         *activityTimingRange
	secondInspectMinimum      *float64
}

func (room *taskRoom) UnmarshalJSON(data []byte) error {
	type roomFields taskRoom
	var wire struct {
		roomFields
		Type *json.Number `json:"type"`
	}
	if err := json.Unmarshal(data, &wire); err != nil {
		return err
	}
	*room = taskRoom(wire.roomFields)
	if wire.Type != nil {
		value, err := wire.Type.Float64()
		if err != nil {
			return err
		}
		room.LotteryType = &value
	}
	return nil
}

type activityTimingRange struct {
	Minimum int64 `json:"minimum"`
	Maximum int64 `json:"maximum"`
}

type taskRoomAssignment struct {
	RequestID                 string               `json:"requestId"`
	AssignmentKey             string               `json:"assignmentKey"`
	Status                    string               `json:"status"`
	Message                   string               `json:"message"`
	LotteryScope              string               `json:"lotteryScope,omitempty"`
	Retryable                 *bool                `json:"retryable"`
	RoomLoadTimeoutSeconds    int64                `json:"roomLoadTimeoutSeconds"`
	LotteryFindTimeoutSeconds int64                `json:"lotteryFindTimeoutSeconds"`
	RedBagFindTimeoutSeconds  int64                `json:"redBagFindTimeoutSeconds"`
	AutoPauseLive             bool                 `json:"autoPauseLive"`
	CloseBrowserAfterBagOpen  bool                 `json:"closeBrowserAfterBagOpen"`
	CloseBrowserWhenNoMatch   bool                 `json:"closeBrowserWhenNoMatch"`
	DisableBalanceCheck       bool                 `json:"disableBalanceCheck"`
	BeforeJoinWait            *activityTimingRange `json:"beforeJoinWait"`
	PreciseSecondJoin         *activityTimingRange `json:"preciseSecondJoin"`
	SecondInspectMinimum      *float64             `json:"secondInspectMinimum"`
	RedBagPanelMaxRemaining   *float64             `json:"redBagPanelMaxRemaining"`
	Room                      *taskRoom            `json:"room"`
}

func (assignment taskRoomAssignment) matched() bool {
	return assignment.Status == "STRICT_MATCH" || assignment.Status == "ADJUSTED_MATCH"
}

func (assignment taskRoomAssignment) retryableError() bool {
	if assignment.Status != "ERROR" {
		return false
	}
	if assignment.Retryable != nil {
		return *assignment.Retryable
	}
	// Older local APIs did not mark configuration errors explicitly.
	switch assignment.Message {
	case "本机暂不能判定该模板的首轮筛选条件", "粉丝团福袋自动参与需要新版桌面程序":
		return false
	}
	return true
}

func (workspace *Workspace) requestTaskRoom(ctx context.Context, token string, windowID, templateID int64, skippedActivityIDs []string, liveState *liveLotteryTaskState) (taskRoomAssignment, apiResponse) {
	input := struct {
		WindowID           int64    `json:"windowId"`
		TemplateID         int64    `json:"templateId"`
		SkippedActivityIDs []string `json:"skippedActivityIds,omitempty"`
		LiveTaskID         int64    `json:"liveTaskId,omitempty"`
		TemplateRevision   int64    `json:"templateRevision,omitempty"`
		Phase              string   `json:"phase,omitempty"`
		TaskType           string   `json:"taskType,omitempty"`
		FansClubLottery    bool     `json:"fansClubLottery"`
		RedBagSpend        bool     `json:"redBagSpend"`
		TrackAssignment    bool     `json:"trackAssignment,omitempty"`
	}{WindowID: windowID, TemplateID: templateID, SkippedActivityIDs: skippedActivityIDs, FansClubLottery: true, RedBagSpend: true}
	if liveState != nil {
		input.LiveTaskID = liveState.ID
		input.TrackAssignment = true
		if liveState.TemplateID > 0 {
			input.TemplateID = liveState.TemplateID
		}
		if liveState.Progress != nil {
			input.TemplateRevision = liveState.Progress.TemplateRevision
		}
		input.Phase, input.TaskType = liveState.activityScope()
	}
	payload, _ := json.Marshal(input)
	result := workspace.requestWithToken(ctx, "POST", "/api/manager/assignRoom", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	var assignment taskRoomAssignment
	if result.Code != 200 {
		return assignment, result
	}
	invalid := apiResponse{Code: 502, Message: "本地服务返回了无效的分房结果", Retryable: true}
	if json.Unmarshal(result.Data, &assignment) != nil || assignment.RequestID != strconv.FormatInt(windowID, 10) {
		return taskRoomAssignment{}, invalid
	}
	if assignment.Status == "ERROR" || assignment.Status == "NO_MATCH" {
		return assignment, result
	}
	if !assignment.matched() {
		return taskRoomAssignment{}, invalid
	}
	room := assignment.Room
	if room == nil || !liveRoomID.MatchString(room.WebRID) || room.EndTime <= 0 || (room.LotteryID == "") == (room.RedBagID == "") {
		return taskRoomAssignment{}, invalid
	}
	if room.LotteryID != "" {
		paid := room.LotteryType != nil && *room.LotteryType == browserFansClubLotteryType
		var noMatch string
		switch {
		case assignment.LotteryScope == "freeOnly" && paid:
			noMatch = "匹配结果不是免费福袋，已忽略"
		case assignment.LotteryScope == "fansClubOnly" && !paid:
			noMatch = "匹配结果不是付费福袋，已忽略"
		}
		if noMatch != "" {
			assignment = taskRoomAssignment{RequestID: assignment.RequestID, Status: "NO_MATCH", Message: noMatch}
			result.Data, _ = json.Marshal(assignment)
			return assignment, result
		}
	}
	room.autoPauseLive = assignment.AutoPauseLive
	room.disableBalanceCheck = assignment.DisableBalanceCheck
	room.lotteryFindTimeoutSeconds = assignment.LotteryFindTimeoutSeconds
	room.redBagFindTimeoutSeconds = assignment.RedBagFindTimeoutSeconds
	room.redBagPanelMaxRemaining = assignment.RedBagPanelMaxRemaining
	room.beforeJoinWait = assignment.BeforeJoinWait
	room.preciseSecondJoin = assignment.PreciseSecondJoin
	room.secondInspectMinimum = assignment.SecondInspectMinimum
	return assignment, result
}

func (workspace *Workspace) assignAccountRoom(ctx context.Context, directory, token string, windowID, templateID int64, skippedActivityIDs ...string) apiResponse {
	assignment, result := workspace.requestTaskRoom(ctx, token, windowID, templateID, skippedActivityIDs, nil)
	if result.Code != 200 || !assignment.matched() {
		return result
	}
	panel, err := workspace.browsers.navigateTaskRoom(ctx, directory, assignment, workspace.browserSessionCheck(ctx, token))
	if errors.Is(err, errRoomAssignmentExpired) {
		return apiResponse{Code: 409, Message: "匹配到的活动已结束。", Data: result.Data}
	}
	if err != nil {
		failure := browserOpenResponse(err)
		var status roomHTTPError
		if errors.Is(err, errPlaywrightPage) || errors.As(err, &status) {
			failure.Data = result.Data
		}
		return failure
	}
	var data map[string]json.RawMessage
	if json.Unmarshal(result.Data, &data) != nil {
		return apiResponse{Code: 502, Message: "本地服务返回了无效的分房结果"}
	}
	data["panel"], _ = json.Marshal(panel)
	result.Data, _ = json.Marshal(data)
	return result
}

func browserOpenResponse(err error) apiResponse {
	var pageStatus roomHTTPError
	switch {
	case err == nil:
		return apiResponse{Code: 200}
	case errors.Is(err, errBrowserSessionChanged):
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试"}
	case errors.As(err, &pageStatus):
		return apiResponse{Code: 502, Message: fmt.Sprintf("直播间返回 HTTP %d，未加载到有效页面", pageStatus)}
	case errors.Is(err, errBitBrowserUnavailable):
		return apiResponse{Code: 503, Message: "比特浏览器 Local API 未连接，请先启动比特浏览器并在「浏览器 API 配置」中检查连接"}
	case errors.Is(err, errBitBrowserOpenFailed):
		return apiResponse{Code: 502, Message: err.Error()}
	case errors.Is(err, errPlaywrightNotReady):
		return apiResponse{Code: 503, Message: "Playwright 运行时未就绪，请运行离线包中的 start-offline.ps1 安装运行时"}
	case errors.Is(err, errPlaywrightPage):
		return apiResponse{Code: 502, Message: "Playwright 已打开浏览器，但直播页面暂未加载"}
	case errors.Is(err, errBrowserFocus):
		return apiResponse{Code: 502, Message: "浏览器页面已打开，但置前台失败"}
	default:
		return apiResponse{Code: 500, Message: "无法打开 Playwright Chromium 窗口"}
	}
}

func accountBrowserOpenResponse(err error) apiResponse {
	var focusFailure *browserFocusError
	if errors.As(err, &focusFailure) {
		data, _ := json.Marshal(map[string]any{
			"success":    true,
			"focused":    false,
			"focusError": focusFailure.Error(),
		})
		return apiResponse{Code: 200, Data: data}
	}
	response := browserOpenResponse(err)
	if response.Code == 200 {
		response.Data = json.RawMessage(`{"success":true,"focused":true}`)
	}
	return response
}
