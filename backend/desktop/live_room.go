package main

import (
	"context"
	"encoding/json"
	"net/url"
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

func browserRoomURL(input string) (string, bool) {
	input = strings.TrimSpace(input)
	if input == "" || !browserPageURLPrefix.MatchString(input) {
		return "", false
	}
	return input, true
}

func (workspace *Workspace) OpenAccountPage(ctx context.Context, windowID int64, input string) apiResponse {
	return workspace.openAccountURL(ctx, windowID, input, "页面地址需要以 http:// 或 https:// 开头")
}

func (workspace *Workspace) OpenAccountRoom(ctx context.Context, windowID int64, input string) apiResponse {
	return workspace.openAccountURL(ctx, windowID, input, "直播间地址需要以 http:// 或 https:// 开头")
}

func (workspace *Workspace) openAccountURL(ctx context.Context, windowID int64, input, invalidMsg string) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	destination, ok := browserRoomURL(input)
	if !ok {
		return apiResponse{Code: 400, Message: invalidMsg}
	}
	if bitID, isBit := parseBitBrowserDirectory(directory); isBit {
		_, err := workspace.ensureBitBrowserManager().openBrowser(ctx, bitID, destination)
		return accountBrowserOpenResponse(err)
	}
	return accountBrowserOpenResponse(workspace.browsers.open(directory, true, workspace.browserSessionCheck(ctx, token), func(page playwright.Page) error {
		return openAccountBrowserPage(page, destination)
	}))
}
