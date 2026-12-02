package main

import (
	"context"
	"encoding/json"
	"fmt"
	"net/url"
	"path/filepath"
	"regexp"
	"strings"

	"github.com/mxschmitt/playwright-go"
)

const liveHome = "https://live.douyin.com/"
const liveBrowserQuery = "?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&browser_language=zh-CN"

var liveRoomID = regexp.MustCompile(`^[0-9]{1,20}$`)
var browserPageURLPrefix = regexp.MustCompile(`(?i)^https?://`)

type browserNumericID string

func (id *browserNumericID) UnmarshalJSON(raw []byte) error {
	var value string
	if err := json.Unmarshal(raw, &value); err != nil {
		// Keep JSON integer digits intact so room and activity checks compare the same identity.
		value = string(raw)
		if value == "0" || !liveRoomID.MatchString(value) {
			return err
		}
	}
	*id = browserNumericID(value)
	return nil
}

func officialLiveURL(input string) (string, bool) {
	input = strings.TrimSpace(input)
	if input == "" {
		return liveHome, true
	}
	if liveRoomID.MatchString(input) {
		return liveHome + input, true
	}
	if len(input) > 2048 {
		return "", false
	}
	parsed, err := url.Parse(input)
	if err != nil || parsed.Scheme != "https" || !strings.EqualFold(parsed.Host, "live.douyin.com") ||
		parsed.User != nil || parsed.Opaque != "" || parsed.RawPath != "" {
		return "", false
	}
	if parsed.Path == "" || parsed.Path == "/" {
		return liveHome, true
	}
	roomID := strings.TrimSuffix(strings.TrimPrefix(parsed.Path, "/"), "/")
	if !liveRoomID.MatchString(roomID) {
		return "", false
	}
	return liveHome + roomID, true
}

func (workspace *Workspace) OpenLiveRoom(ctx context.Context, input string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台打开直播间。"}
	}
	workspace.mu.Lock()
	userID := workspace.userID
	token := workspace.token
	workspace.mu.Unlock()
	if userID <= 0 {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	destination, ok := officialLiveURL(input)
	if !ok {
		return apiResponse{Code: 400, Message: "请输入数字直播间编号，或 live.douyin.com 的 HTTPS 直播间直链。"}
	}
	directory, err := manualLiveRoomDirectory(userID)
	if err != nil {
		return apiResponse{Code: 500, Message: "无法找到 Playwright 资料目录。"}
	}
	return browserOpenResponse(workspace.browsers.open(directory, true, workspace.browserSessionCheck(ctx, token), func(page playwright.Page) error {
		return workspace.openCollectingRoom(page, destination, token)
	}))
}

func browserRoomURL(input string) (string, bool) {
	input = strings.TrimSpace(input)
	if input == "" || !browserPageURLPrefix.MatchString(input) {
		return "", false
	}
	return input, true
}

func (workspace *Workspace) OpenAccountPage(ctx context.Context, windowID int64, input string) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	destination, ok := browserRoomURL(input)
	if !ok {
		return apiResponse{Code: 400, Message: "页面地址需要以 http:// 或 https:// 开头"}
	}
	if bitID, isBit := parseBitBrowserDirectory(directory); isBit {
		_, err := workspace.ensureBitBrowserManager().openBrowser(ctx, bitID, destination)
		return accountBrowserOpenResponse(err)
	}
	return accountBrowserOpenResponse(workspace.browsers.open(directory, true, workspace.browserSessionCheck(ctx, token), func(page playwright.Page) error {
		return openAccountBrowserPage(page, destination)
	}))
}

func (workspace *Workspace) OpenAccountRoom(ctx context.Context, windowID int64, input string) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	destination, ok := browserRoomURL(input)
	if !ok {
		return apiResponse{Code: 400, Message: "直播间地址需要以 http:// 或 https:// 开头"}
	}
	if bitID, isBit := parseBitBrowserDirectory(directory); isBit {
		_, err := workspace.ensureBitBrowserManager().openBrowser(ctx, bitID, destination)
		return accountBrowserOpenResponse(err)
	}
	return accountBrowserOpenResponse(workspace.browsers.open(directory, true, workspace.browserSessionCheck(ctx, token), func(page playwright.Page) error {
		return openAccountBrowserPage(page, destination)
	}))
}

func manualLiveRoomDirectory(userID int64) (string, error) {
	home, err := localBrowserHome()
	if err != nil {
		return "", err
	}
	return filepath.Join(home, "PlaywrightProfiles", fmt.Sprintf("manual-%d", userID)), nil
}
