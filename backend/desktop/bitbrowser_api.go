package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
)

const (
	bitBrowserDirectoryPrefix = "bitbrowser:"
	bitBrowserProbeTimeout    = 2500 * time.Millisecond
	bitBrowserCallTimeout     = 15 * time.Second
	bitBrowserOpenTimeout     = 30 * time.Second
	bitBrowserPageSize        = 100
	bitBrowserMaxPages        = 200
)

var (
	errBitBrowserUnavailable = errors.New("浏览器控制接口不可用")
	errBitBrowserOpenFailed  = errors.New("打开比特浏览器窗口失败")
	bitBrowserPortPattern    = regexp.MustCompile(`^[1-9]\d{0,4}$`)
)

type bitBrowserConfig struct {
	Host    string `json:"host"`
	Port    string `json:"port"`
	Token   string `json:"token"`
	Enabled *bool  `json:"enabled,omitempty"`
}

type bitBrowserStatus struct {
	Available  bool   `json:"available"`
	BaseURL    string `json:"baseUrl"`
	Configured bool   `json:"configured"`
	Message    string `json:"message"`
}

type bitBrowserWindowMeta struct {
	ExternalID string
	Seq        int
}

type bitBrowserGroupRecord struct {
	ID           string `json:"id"`
	GroupName    string `json:"groupName"`
	BrowserCount int    `json:"browserCount"`
}

type bitBrowserWindowRecord struct {
	ID        string `json:"id"`
	Seq       int    `json:"seq"`
	Name      string `json:"name"`
	GroupID   string `json:"groupId"`
	GroupName string `json:"groupName"`
}

type bitBrowserOpenData struct {
	WS     string `json:"ws"`
	HTTP   string `json:"http"`
	Driver string `json:"driver"`
	PID    int    `json:"pid"`
}

type bitBrowserManager struct {
	mu        sync.RWMutex
	client    *http.Client
	baseURL   string
	token     string
	available bool
}

func newBitBrowserManager() *bitBrowserManager {
	dialer := &net.Dialer{Timeout: 2 * time.Second}
	return &bitBrowserManager{
		client: &http.Client{
			Transport: &http.Transport{
				Proxy:               nil,
				DialContext:         dialer.DialContext,
				IdleConnTimeout:     30 * time.Second,
				MaxIdleConnsPerHost: 16,
			},
		},
	}
}

func parseBitBrowserDirectory(directory string) (string, bool) {
	if !strings.HasPrefix(directory, bitBrowserDirectoryPrefix) {
		return "", false
	}
	id := strings.TrimSpace(strings.TrimPrefix(directory, bitBrowserDirectoryPrefix))
	return id, id != ""
}

func bitBrowserDirectory(externalID string) string {
	return bitBrowserDirectoryPrefix + strings.TrimSpace(externalID)
}

func normalizeBitBrowserConfig(cfg bitBrowserConfig) bitBrowserConfig {
	host := strings.TrimSpace(cfg.Host)
	host = strings.TrimPrefix(host, "http://")
	host = strings.TrimPrefix(host, "https://")
	host = strings.TrimSuffix(host, "/")
	if host == "" {
		host = "127.0.0.1"
	}
	return bitBrowserConfig{
		Host:    host,
		Port:    strings.TrimSpace(cfg.Port),
		Token:   strings.TrimSpace(cfg.Token),
		Enabled: cfg.Enabled,
	}
}

func bitBrowserCandidatePorts() []string {
	seen := make(map[string]bool)
	ports := make([]string, 0, 4)
	add := func(port string) {
		port = strings.TrimSpace(port)
		if !bitBrowserPortPattern.MatchString(port) || seen[port] {
			return
		}
		if n, err := strconv.Atoi(port); err != nil || n < 1 || n > 65535 {
			return
		}
		seen[port] = true
		ports = append(ports, port)
	}
	// Check BitBrowser local config files if present on Windows.
	if appData, err := os.UserConfigDir(); err == nil && appData != "" {
		for _, rel := range []string{
			filepath.Join("bitbrowser", "port"),
			filepath.Join("bitbrowser", "local_api_port"),
			filepath.Join("BitBrowser", "port"),
		} {
			if raw, err := os.ReadFile(filepath.Join(appData, rel)); err == nil {
				add(string(raw))
			}
		}
	}
	// Standard BitBrowser Local API default ports.
	add("54345")
	add("54442")
	return ports
}

func (manager *bitBrowserManager) httpClient() *http.Client {
	manager.mu.RLock()
	client := manager.client
	manager.mu.RUnlock()
	if client != nil {
		return client
	}
	return newBitBrowserManager().client
}

func (manager *bitBrowserManager) endpoint() (baseURL, token string, available bool) {
	manager.mu.RLock()
	defer manager.mu.RUnlock()
	return manager.baseURL, manager.token, manager.available
}

func (manager *bitBrowserManager) setEndpoint(baseURL, token string, available bool) {
	manager.mu.Lock()
	manager.baseURL = strings.TrimSuffix(strings.TrimSpace(baseURL), "/")
	manager.token = strings.TrimSpace(token)
	manager.available = available
	manager.mu.Unlock()
}

type bitBrowserEnvelope struct {
	Success *bool           `json:"success"`
	Data    json.RawMessage `json:"data"`
	Msg     string          `json:"msg"`
	Message string          `json:"message"`
}

func (env bitBrowserEnvelope) errorText(fallback string) string {
	if msg := strings.TrimSpace(env.Msg); msg != "" {
		return msg
	}
	if msg := strings.TrimSpace(env.Message); msg != "" {
		return msg
	}
	return fallback
}

func (manager *bitBrowserManager) postAt(ctx context.Context, baseURL, token, path string, payload any, timeout time.Duration) (bitBrowserEnvelope, error) {
	var bodyReader io.Reader = bytes.NewReader([]byte("{}"))
	if payload != nil {
		raw, err := json.Marshal(payload)
		if err != nil {
			return bitBrowserEnvelope{}, err
		}
		bodyReader = bytes.NewReader(raw)
	}
	callCtx, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()
	endpoint := strings.TrimSuffix(baseURL, "/") + path
	request, err := http.NewRequestWithContext(callCtx, http.MethodPost, endpoint, bodyReader)
	if err != nil {
		return bitBrowserEnvelope{}, err
	}
	request.Header.Set("Content-Type", "application/json")
	if token != "" {
		request.Header.Set("x-api-key", token)
	}
	response, err := manager.httpClient().Do(request)
	if err != nil {
		return bitBrowserEnvelope{}, err
	}
	defer response.Body.Close()
	rawBody, err := io.ReadAll(io.LimitReader(response.Body, 16<<20))
	if err != nil {
		return bitBrowserEnvelope{}, err
	}
	var env bitBrowserEnvelope
	if len(bytes.TrimSpace(rawBody)) > 0 {
		_ = json.Unmarshal(rawBody, &env)
	}
	if response.StatusCode != http.StatusOK {
		return env, fmt.Errorf("%s (HTTP %d)", env.errorText("浏览器控制接口请求失败"), response.StatusCode)
	}
	if env.Success != nil && !*env.Success {
		return env, errors.New(env.errorText("浏览器控制接口返回失败"))
	}
	return env, nil
}

func (manager *bitBrowserManager) post(ctx context.Context, path string, payload any, timeout time.Duration) (bitBrowserEnvelope, error) {
	baseURL, token, available := manager.endpoint()
	if !available || baseURL == "" {
		return bitBrowserEnvelope{}, errBitBrowserUnavailable
	}
	return manager.postAt(ctx, baseURL, token, path, payload, timeout)
}

func (manager *bitBrowserManager) probe(ctx context.Context, cfg bitBrowserConfig) bitBrowserStatus {
	return manager.probeMode(ctx, cfg, true)
}

func (manager *bitBrowserManager) probeDryRun(ctx context.Context, cfg bitBrowserConfig) bitBrowserStatus {
	return manager.probeMode(ctx, cfg, false)
}

func (manager *bitBrowserManager) probeMode(ctx context.Context, cfg bitBrowserConfig, persist bool) bitBrowserStatus {
	normalized := normalizeBitBrowserConfig(cfg)
	probePayload := map[string]any{"page": 0, "pageSize": 1, "all": true}

	if normalized.Port != "" {
		if !bitBrowserPortPattern.MatchString(normalized.Port) {
			if persist {
				manager.setEndpoint("", normalized.Token, false)
			}
			return bitBrowserStatus{
				Available:  false,
				BaseURL:    "",
				Configured: true,
				Message:    "端口格式无效，请输入 1–65535 的端口号",
			}
		}
		if n, err := strconv.Atoi(normalized.Port); err != nil || n < 1 || n > 65535 {
			if persist {
				manager.setEndpoint("", normalized.Token, false)
			}
			return bitBrowserStatus{
				Available:  false,
				BaseURL:    "",
				Configured: true,
				Message:    "端口格式无效，请输入 1–65535 的端口号",
			}
		}
		baseURL := fmt.Sprintf("http://%s:%s", normalized.Host, normalized.Port)
		if _, err := manager.postAt(ctx, baseURL, normalized.Token, "/group/list", probePayload, bitBrowserProbeTimeout); err != nil {
			if persist {
				manager.setEndpoint(baseURL, normalized.Token, false)
			}
			return bitBrowserStatus{
				Available:  false,
				BaseURL:    "",
				Configured: true,
				Message:    err.Error(),
			}
		}
		if persist {
			manager.setEndpoint(baseURL, normalized.Token, true)
		}
		return bitBrowserStatus{
			Available:  true,
			BaseURL:    baseURL,
			Configured: true,
			Message:    "连接成功",
		}
	}

	var lastErr error
	for _, port := range bitBrowserCandidatePorts() {
		baseURL := fmt.Sprintf("http://%s:%s", normalized.Host, port)
		if _, err := manager.postAt(ctx, baseURL, normalized.Token, "/group/list", probePayload, bitBrowserProbeTimeout); err == nil {
			if persist {
				manager.setEndpoint(baseURL, normalized.Token, true)
			}
			return bitBrowserStatus{
				Available:  true,
				BaseURL:    baseURL,
				Configured: false,
				Message:    "连接成功",
			}
		} else {
			lastErr = err
		}
	}
	if persist {
		manager.setEndpoint("", normalized.Token, false)
	}
	msg := "未检测到运行中的比特浏览器 Local API（默认端口 54345）"
	if lastErr != nil && strings.Contains(strings.ToLower(lastErr.Error()), "token") {
		msg = lastErr.Error()
	}
	return bitBrowserStatus{
		Available:  false,
		BaseURL:    "",
		Configured: false,
		Message:    msg,
	}
}

func (manager *bitBrowserManager) listAllGroups(ctx context.Context) ([]bitBrowserGroupRecord, error) {
	var all []bitBrowserGroupRecord
	seen := make(map[string]bool)
	for page := 0; page < bitBrowserMaxPages; page++ {
		env, err := manager.post(ctx, "/group/list", map[string]any{
			"page":     page,
			"pageSize": bitBrowserPageSize,
			"all":      true,
		}, bitBrowserCallTimeout)
		if err != nil {
			return nil, err
		}
		var pageData struct {
			List     []bitBrowserGroupRecord `json:"list"`
			TotalNum int                     `json:"totalNum"`
		}
		if json.Unmarshal(env.Data, &pageData) != nil {
			return nil, errors.New("比特浏览器分组列表格式无效")
		}
		added := 0
		for _, item := range pageData.List {
			item.ID = strings.TrimSpace(item.ID)
			if item.ID == "" || seen[item.ID] {
				continue
			}
			seen[item.ID] = true
			all = append(all, item)
			added++
		}
		if len(pageData.List) < bitBrowserPageSize || added == 0 || (pageData.TotalNum > 0 && len(all) >= pageData.TotalNum) {
			break
		}
	}
	return all, nil
}

func (manager *bitBrowserManager) listGroupWindows(ctx context.Context, groupID string) ([]bitBrowserWindowRecord, error) {
	var all []bitBrowserWindowRecord
	seen := make(map[string]bool)
	for page := 0; page < bitBrowserMaxPages; page++ {
		env, err := manager.post(ctx, "/browser/list", map[string]any{
			"page":     page,
			"pageSize": bitBrowserPageSize,
			"groupId":  groupID,
		}, bitBrowserCallTimeout)
		if err != nil {
			return nil, err
		}
		var pageData struct {
			List     []bitBrowserWindowRecord `json:"list"`
			TotalNum int                      `json:"totalNum"`
		}
		if json.Unmarshal(env.Data, &pageData) != nil {
			return nil, errors.New("比特浏览器窗口列表格式无效")
		}
		added := 0
		for _, item := range pageData.List {
			item.ID = strings.TrimSpace(item.ID)
			if item.ID == "" || seen[item.ID] {
				continue
			}
			seen[item.ID] = true
			all = append(all, item)
			added++
		}
		if len(pageData.List) < bitBrowserPageSize || added == 0 || (pageData.TotalNum > 0 && len(all) >= pageData.TotalNum) {
			break
		}
	}
	return all, nil
}

func parseBitBrowserCookieValue(raw json.RawMessage) (header string, empty bool, malformed bool) {
	trimmed := bytes.TrimSpace(raw)
	if len(trimmed) == 0 || bytes.Equal(trimmed, []byte("null")) || bytes.Equal(trimmed, []byte(`""`)) {
		return "", true, false
	}
	var asString string
	if json.Unmarshal(trimmed, &asString) == nil {
		asString = strings.TrimSpace(asString)
		if asString == "" {
			return "", true, false
		}
		trimmed = []byte(asString)
	}
	var items []struct {
		Name  string `json:"name"`
		Value string `json:"value"`
	}
	if json.Unmarshal(trimmed, &items) != nil || len(items) == 0 {
		return "", false, true
	}
	parts := make([]string, 0, len(items))
	for _, item := range items {
		name := strings.TrimSpace(item.Name)
		if name == "" {
			continue
		}
		parts = append(parts, name+"="+item.Value)
	}
	if len(parts) == 0 {
		return "", false, true
	}
	return strings.Join(parts, "; "), false, false
}

func (manager *bitBrowserManager) windowDetailCookie(ctx context.Context, bitID string) (header string, empty bool, malformed bool, err error) {
	env, err := manager.post(ctx, "/browser/detail", map[string]any{"id": bitID}, bitBrowserCallTimeout)
	if err != nil {
		return "", false, false, err
	}
	var detail struct {
		Cookie json.RawMessage `json:"cookie"`
	}
	if json.Unmarshal(env.Data, &detail) != nil {
		return "", false, false, errors.New("比特浏览器窗口详情格式无效")
	}
	header, empty, malformed = parseBitBrowserCookieValue(detail.Cookie)
	return header, empty, malformed, nil
}

func normalizeBitBrowserCDPEndpoint(data bitBrowserOpenData) string {
	ws := strings.TrimSpace(data.WS)
	if ws != "" {
		return ws
	}
	httpAddr := strings.TrimSpace(data.HTTP)
	if httpAddr == "" {
		return ""
	}
	if !strings.HasPrefix(httpAddr, "http://") && !strings.HasPrefix(httpAddr, "https://") {
		httpAddr = "http://" + httpAddr
	}
	return httpAddr
}

func (manager *bitBrowserManager) openBrowser(ctx context.Context, bitID, newPageURL string) (string, error) {
	payload := map[string]any{
		"id":                bitID,
		"queue":             true,
		"ignoreDefaultUrls": true,
		"args":              chromiumBackgroundArgs,
	}
	if strings.TrimSpace(newPageURL) != "" {
		payload["newPageUrl"] = strings.TrimSpace(newPageURL)
	}
	env, err := manager.post(ctx, "/browser/open", payload, bitBrowserOpenTimeout)
	if err != nil {
		return "", fmt.Errorf("%w: %v", errBitBrowserOpenFailed, err)
	}
	var data bitBrowserOpenData
	if json.Unmarshal(env.Data, &data) != nil {
		return "", fmt.Errorf("%w: 缺少调试连接地址", errBitBrowserOpenFailed)
	}
	endpoint := normalizeBitBrowserCDPEndpoint(data)
	if endpoint == "" {
		return "", fmt.Errorf("%w: 未返回 WebSocket/HTTP 调试端点", errBitBrowserOpenFailed)
	}
	return endpoint, nil
}

func (manager *bitBrowserManager) closeBrowser(ctx context.Context, bitID string) error {
	_, err := manager.post(ctx, "/browser/close", map[string]any{"id": bitID}, 10*time.Second)
	return err
}

func (manager *bitBrowserManager) arrangeWindows(ctx context.Context, mode string, arrangement windowArrangement, bitIDs []string, seqs []int) error {
	if mode == "flexable" {
		_, err := manager.post(ctx, "/windowbounds/flexable", map[string]any{
			"seqlist": seqs,
		}, bitBrowserCallTimeout)
		return err
	}
	orderBy := "asc"
	if arrangement.descending {
		orderBy = "desc"
	}
	width, height := arrangement.width, arrangement.height
	if mode == "diagonal" {
		width, height = 800, 600
	}
	_, err := manager.post(ctx, "/windowbounds", map[string]any{
		"type":    mode,
		"ids":     bitIDs,
		"startX":  arrangement.x,
		"startY":  arrangement.y,
		"width":   width,
		"height":  height,
		"col":     arrangement.columns,
		"spaceX":  arrangement.spacingX,
		"spaceY":  arrangement.spacingY,
		"offsetX": arrangement.offsetX,
		"offsetY": arrangement.offsetY,
		"orderBy": orderBy,
	}, bitBrowserCallTimeout)
	return err
}

func (workspace *Workspace) loadSavedBitBrowserConfig(ctx context.Context, token string) bitBrowserConfig {
	payload, _ := json.Marshal(map[string]string{"key": "browser_api_config"})
	reply := workspace.requestWithToken(ctx, "POST", "/api/database/jsondb/get", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	if reply.Code != http.StatusOK || len(reply.Data) == 0 {
		return bitBrowserConfig{Host: "127.0.0.1"}
	}
	var cfg bitBrowserConfig
	if json.Unmarshal(reply.Data, &cfg) != nil {
		return bitBrowserConfig{Host: "127.0.0.1"}
	}
	return normalizeBitBrowserConfig(cfg)
}

func (workspace *Workspace) ensureBitBrowserManager() *bitBrowserManager {
	workspace.browsers.mu.Lock()
	defer workspace.browsers.mu.Unlock()
	if workspace.browsers.bitAPI == nil {
		workspace.browsers.bitAPI = newBitBrowserManager()
	}
	return workspace.browsers.bitAPI
}

func (workspace *Workspace) CheckBrowserApiStatus(ctx context.Context, draft bitBrowserConfig) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台检测浏览器 API"}
	}
	token := workspace.sessionToken()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台"}
	}
	manager := workspace.ensureBitBrowserManager()
	var status bitBrowserStatus
	if strings.TrimSpace(draft.Host) == "" && strings.TrimSpace(draft.Port) == "" && strings.TrimSpace(draft.Token) == "" {
		cfg := workspace.loadSavedBitBrowserConfig(ctx, token)
		status = manager.probe(ctx, cfg)
	} else {
		// Testing unsaved draft values must not overwrite the live saved endpoint.
		status = manager.probeDryRun(ctx, draft)
	}
	data, _ := json.Marshal(status)
	return apiResponse{Code: 200, Data: data}
}

type syncBrowserCatalogWindow struct {
	ExternalID string `json:"externalId"`
	Seq        int    `json:"seq"`
	Name       string `json:"name"`
}

type syncBrowserCatalogGroup struct {
	ExternalID string                     `json:"externalId"`
	Name       string                     `json:"name"`
	Windows    []syncBrowserCatalogWindow `json:"windows"`
}

func (workspace *Workspace) SyncBrowserCatalog(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台同步浏览器窗口"}
	}
	token := workspace.sessionToken()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台"}
	}
	manager := workspace.ensureBitBrowserManager()
	cfg := workspace.loadSavedBitBrowserConfig(ctx, token)
	status := manager.probe(ctx, cfg)
	if !status.Available {
		fallback := workspace.requestWithToken(ctx, "POST", "/api/manager/getGroupList", "application/json", bytes.NewReader([]byte("{}")), 5*time.Second, token)
		if fallback.Code != http.StatusOK {
			return fallback
		}
		workspace.cacheBrowserWindowMeta(fallback.Data)
		result, _ := json.Marshal(map[string]any{
			"synced":    false,
			"available": false,
			"baseUrl":   status.BaseURL,
			"message":   status.Message,
			"groups":    json.RawMessage(fallback.Data),
		})
		return apiResponse{Code: 200, Data: result}
	}

	bitGroups, err := manager.listAllGroups(ctx)
	if err != nil {
		return apiResponse{Code: 502, Message: "获取比特浏览器分组列表失败：" + err.Error()}
	}
	groupsPayload := make([]syncBrowserCatalogGroup, 0, len(bitGroups))
	for _, group := range bitGroups {
		bitWindows, err := manager.listGroupWindows(ctx, group.ID)
		if err != nil {
			return apiResponse{Code: 502, Message: fmt.Sprintf("获取分组「%s」窗口列表失败：%v", group.GroupName, err)}
		}
		windows := make([]syncBrowserCatalogWindow, 0, len(bitWindows))
		for _, win := range bitWindows {
			windows = append(windows, syncBrowserCatalogWindow{
				ExternalID: win.ID,
				Seq:        win.Seq,
				Name:       win.Name,
			})
		}
		groupsPayload = append(groupsPayload, syncBrowserCatalogGroup{
			ExternalID: group.ID,
			Name:       group.GroupName,
			Windows:    windows,
		})
	}
	raw, _ := json.Marshal(map[string]any{"groups": groupsPayload})
	synced := workspace.requestWithToken(ctx, "POST", "/api/browser/syncCatalog", "application/json", bytes.NewReader(raw), 15*time.Second, token)
	if synced.Code != http.StatusOK {
		return synced
	}
	workspace.cacheBrowserWindowMeta(synced.Data)
	result, _ := json.Marshal(map[string]any{
		"synced":    true,
		"available": true,
		"baseUrl":   status.BaseURL,
		"message":   status.Message,
		"groups":    json.RawMessage(synced.Data),
	})
	return apiResponse{Code: 200, Data: result}
}

func (workspace *Workspace) cacheBrowserWindowMeta(groupsJSON json.RawMessage) {
	var groups []struct {
		Windows []struct {
			ID         int64  `json:"id"`
			ExternalID string `json:"externalId"`
			Seq        int    `json:"seq"`
		} `json:"windows"`
	}
	if json.Unmarshal(groupsJSON, &groups) != nil {
		return
	}
	workspace.browsers.mu.Lock()
	defer workspace.browsers.mu.Unlock()
	if workspace.browsers.bitWindows == nil {
		workspace.browsers.bitWindows = make(map[int64]bitBrowserWindowMeta)
	}
	for _, group := range groups {
		for _, win := range group.Windows {
			if win.ID > 0 && strings.TrimSpace(win.ExternalID) != "" {
				workspace.browsers.bitWindows[win.ID] = bitBrowserWindowMeta{
					ExternalID: strings.TrimSpace(win.ExternalID),
					Seq:        win.Seq,
				}
			}
		}
	}
}
