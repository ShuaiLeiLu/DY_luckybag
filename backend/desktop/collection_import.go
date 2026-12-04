package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"os"
	"strings"
	"time"

	"github.com/mxschmitt/playwright-go"
)

type collectionCookieImportGroup struct {
	ID      int64  `json:"id"`
	Name    string `json:"name"`
	Windows []struct {
		ID   int64  `json:"id"`
		Seq  int    `json:"seq"`
		Name string `json:"name"`
	} `json:"windows"`
}

type collectionCookieImportWindow struct {
	Seq       int
	GroupName string
	WindowID  int64
}

type collectionCookieImportEntry struct {
	Seq       int    `json:"seq"`
	GroupName string `json:"groupName"`
	CK        string `json:"ck"`
}

type collectionCookieImportResult struct {
	Entries      []collectionCookieImportEntry `json:"entries"`
	Empty        int                           `json:"empty"`
	Malformed    int                           `json:"malformed"`
	DetailFailed int                           `json:"detailFailed"`
}

func selectedCollectionCookieWindows(groups []collectionCookieImportGroup, groupIDs []int64) ([]collectionCookieImportWindow, string) {
	if len(groupIDs) == 0 {
		return nil, "请选择分组"
	}
	byID := make(map[int64]collectionCookieImportGroup, len(groups))
	for _, group := range groups {
		if group.ID > 0 {
			byID[group.ID] = group
		}
	}
	seenGroups := make(map[int64]bool, len(groupIDs))
	var windows []collectionCookieImportWindow
	for _, groupID := range groupIDs {
		if groupID <= 0 || seenGroups[groupID] {
			continue
		}
		seenGroups[groupID] = true
		group, ok := byID[groupID]
		if !ok {
			return nil, "选择的分组窗口列表获取失败"
		}
		for _, window := range group.Windows {
			if window.ID <= 0 {
				continue
			}
			seq := window.Seq
			if seq <= 0 {
				seq = len(windows) + 1
			}
			windows = append(windows, collectionCookieImportWindow{
				Seq:       seq,
				GroupName: group.Name,
				WindowID:  window.ID,
			})
		}
	}
	if len(windows) == 0 {
		return nil, "选择的分组下没有窗口"
	}
	return windows, ""
}

func collectionCookieHeader(cookies []playwright.Cookie) string {
	parts := make([]string, 0, len(cookies))
	for _, cookie := range cookies {
		if cookie.Name == "" {
			continue
		}
		parts = append(parts, cookie.Name+"="+cookie.Value)
	}
	return strings.Join(parts, "; ")
}

func (browsers *workspaceBrowsers) readProfileCookies(directory string, check func() error) ([]playwright.Cookie, error) {
	var cookies []playwright.Cookie
	err := browsers.useProfile(directory, true, check, func(profile *browserProfile) error {
		if browser := profile.browser; browser != nil && !browser.closed.Load() {
			result, err := browser.context.Cookies(liveHome)
			if err != nil {
				return err
			}
			cookies = result
			return nil
		}
		entry, err := os.Stat(directory)
		if err != nil {
			return err
		}
		if !entry.IsDir() {
			return errors.New("Playwright profile path is not a directory")
		}
		browsers.mu.Lock()
		err = browsers.start()
		driver := browsers.driver
		browsers.mu.Unlock()
		if err != nil || driver == nil {
			if err != nil {
				return err
			}
			return errPlaywrightNotReady
		}
		executable := driver.Chromium.ExecutablePath()
		context, err := driver.Chromium.LaunchPersistentContext(directory, playwright.BrowserTypeLaunchPersistentContextOptions{
			ExecutablePath: playwright.String(executable),
			Headless:       playwright.Bool(true),
			Timeout:        playwright.Float(15_000),
		})
		if err != nil {
			return err
		}
		defer context.Close()
		result, err := context.Cookies(liveHome)
		if err != nil {
			return err
		}
		cookies = result
		return nil
	})
	return cookies, err
}

func (workspace *Workspace) ImportCollectionCookiesFromGroups(ctx context.Context, groupIDs []int64) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台导入采集 CK。"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	reply := workspace.requestWithToken(ctx, "POST", "/api/manager/getGroupList", "application/json", bytes.NewReader([]byte("{}")), 5*time.Second, token)
	if reply.Code != http.StatusOK {
		return reply
	}
	var groups []collectionCookieImportGroup
	if json.Unmarshal(reply.Data, &groups) != nil {
		return apiResponse{Code: 502, Message: "本地服务返回了无效的浏览器分组。"}
	}
	windows, message := selectedCollectionCookieWindows(groups, groupIDs)
	if message != "" {
		return apiResponse{Code: 400, Message: message}
	}

	result := collectionCookieImportResult{Entries: []collectionCookieImportEntry{}}
	check := workspace.browserSessionCheck(ctx, token)
	for _, window := range windows {
		if err := check(); err != nil {
			return apiResponse{Code: 409, Message: "本地会话已变更，请重试。"}
		}
		directory, response := workspace.browserDirectoryForWindow(ctx, token, window.WindowID)
		if response.Code != http.StatusOK {
			if response.Code == http.StatusUnauthorized || response.Code == http.StatusForbidden || response.Code == http.StatusConflict {
				return response
			}
			result.DetailFailed++
			continue
		}
		var header string
		if bitID, isBit := parseBitBrowserDirectory(directory); isBit {
			bitHeader, isEmpty, isMalformed, err := workspace.ensureBitBrowserManager().windowDetailCookie(ctx, bitID)
			if err != nil {
				result.DetailFailed++
				continue
			}
			if isEmpty {
				result.Empty++
				continue
			}
			if isMalformed {
				result.Malformed++
				continue
			}
			header = bitHeader
		} else {
			cookies, err := workspace.browsers.readProfileCookies(directory, check)
			if err != nil {
				result.DetailFailed++
				continue
			}
			header = collectionCookieHeader(cookies)
			if header == "" {
				result.Empty++
				continue
			}
		}
		if len(parseCollectionCookieHeader(header)) == 0 {
			result.Malformed++
			continue
		}
		result.Entries = append(result.Entries, collectionCookieImportEntry{
			Seq:       window.Seq,
			GroupName: window.GroupName,
			CK:        header,
		})
	}
	data, _ := json.Marshal(result)
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) TakeAutoImportedCollectionCookies(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台读取自动导入的采集 CK。"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台。"}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`{"cookies":[]}`)}
}

func (workspace *Workspace) CheckBeijingTime(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台检查北京时间。"}
	}
	data, _ := json.Marshal(map[string]int64{"serverTime": time.Now().UnixMilli()})
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) GetAd(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台获取公告。"}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`[]`)}
}

func (workspace *Workspace) ShowContextMenu(ctx context.Context, _ []map[string]string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台打开右键菜单。"}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`{"action":null}`)}
}

func (workspace *Workspace) SetWindowAutoArrangeConfig(ctx context.Context, _ map[string]any) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台设置窗口自动排列。"}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`{"ok":true}`)}
}

func (workspace *Workspace) GetGiftImages(ctx context.Context, _ []string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台查询礼物图标。"}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`{}`)}
}
