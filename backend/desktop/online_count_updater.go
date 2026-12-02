package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"math"
	"net/http"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode"
)

const (
	onlineRefreshInterval = 30 * time.Second
	onlineRefreshTTL      = 5 * time.Minute
	onlineRefreshTimeout  = 10 * time.Second
	onlineEnterURL        = "https://live.douyin.com/webcast/room/web/enter/"
	onlineTtwidURL        = "https://ttwid.bytedance.com/ttwid/union/register/"
	onlineBrowserUA       = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36"
)

var onlineDisplayNumber = regexp.MustCompile(`^([0-9]+(?:\.[0-9]+)?)([wW万亿])?$`)

type onlineCountSample struct {
	WebRID      string `json:"webRid"`
	OnlineTotal int64  `json:"onlineTotal"`
}

type onlineCountStats struct {
	Rounds   int `json:"rounds"`
	Targets  int `json:"targets"`
	Fetched  int `json:"fetched"`
	Reported int `json:"reported"`
	Failed   int `json:"failed"`
}

type onlineCountUpdater struct {
	token    func() string
	client   *http.Client
	apiBase  string
	enterURL string
	ttwidURL string

	mu           sync.Mutex
	timer        *time.Ticker
	cancel       context.CancelFunc
	inFlight     bool
	ttwid        string
	enabled      bool
	concurrency  int
	lastConfigAt time.Time
	stats        onlineCountStats
}

func newOnlineCountUpdater(workspace *Workspace) *onlineCountUpdater {
	updater := &onlineCountUpdater{
		client:      &http.Client{Timeout: onlineRefreshTimeout},
		apiBase:     apiOrigin,
		enterURL:    onlineEnterURL,
		ttwidURL:    onlineTtwidURL,
		enabled:     true,
		concurrency: 10,
	}
	if workspace != nil {
		updater.token = workspace.sessionToken
	}
	return updater
}

func (updater *onlineCountUpdater) start() bool {
	updater.mu.Lock()
	defer updater.mu.Unlock()
	if updater.timer != nil {
		return false
	}
	ctx, cancel := context.WithCancel(context.Background())
	updater.cancel = cancel
	updater.timer = time.NewTicker(onlineRefreshInterval)
	ticker := updater.timer
	go func() {
		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				updater.tick(ctx)
			}
		}
	}()
	return true
}

func (updater *onlineCountUpdater) stop() bool {
	updater.mu.Lock()
	defer updater.mu.Unlock()
	if updater.timer == nil {
		return false
	}
	updater.timer.Stop()
	updater.timer = nil
	if updater.cancel != nil {
		updater.cancel()
		updater.cancel = nil
	}
	return true
}

func (updater *onlineCountUpdater) tick(ctx context.Context) {
	updater.mu.Lock()
	if updater.inFlight {
		updater.mu.Unlock()
		return
	}
	updater.inFlight = true
	updater.mu.Unlock()
	defer func() {
		updater.mu.Lock()
		updater.inFlight = false
		updater.mu.Unlock()
	}()

	token := updater.tokenValue()
	updater.syncConfigIfDue(ctx, token)
	updater.mu.Lock()
	enabled, concurrency := updater.enabled, updater.concurrency
	updater.mu.Unlock()
	if ctx.Err() != nil || !enabled || token == "" {
		return
	}
	targets, err := updater.getOnlineRefreshTargets(ctx, token)
	if err != nil {
		updater.mu.Lock()
		updater.stats.Failed = 1
		updater.mu.Unlock()
		return
	}
	updater.mu.Lock()
	updater.stats.Targets = len(targets)
	updater.stats.Rounds++
	updater.stats.Fetched = 0
	updater.stats.Reported = 0
	updater.stats.Failed = 0
	updater.mu.Unlock()
	if len(targets) == 0 {
		return
	}
	ttwid, err := updater.ensureTtwid(ctx, false)
	if err != nil {
		updater.mu.Lock()
		updater.stats.Failed = 1
		updater.mu.Unlock()
		return
	}
	samples := updater.fetchBatch(ctx, targets, ttwid, concurrency)
	if len(samples) == 0 {
		ttwid, err = updater.ensureTtwid(ctx, true)
		if err == nil {
			samples = updater.fetchBatch(ctx, targets, ttwid, concurrency)
		}
	}
	updater.mu.Lock()
	updater.stats.Fetched = len(samples)
	updater.stats.Reported = 0
	updater.mu.Unlock()
	if len(samples) == 0 {
		return
	}
	if err := updater.reportOnlineTotal(ctx, token, samples); err != nil {
		updater.mu.Lock()
		updater.stats.Failed = 1
		updater.mu.Unlock()
		return
	}
	updater.mu.Lock()
	updater.stats.Reported = len(samples)
	updater.stats.Failed = 0
	updater.mu.Unlock()
}

func (updater *onlineCountUpdater) syncConfigIfDue(ctx context.Context, token string) {
	now := time.Now()
	updater.mu.Lock()
	due := updater.lastConfigAt.IsZero() || now.Sub(updater.lastConfigAt) >= onlineRefreshTTL
	if due {
		updater.lastConfigAt = now
	}
	updater.mu.Unlock()
	if !due {
		return
	}
	reply, err := updater.request(ctx, token, "/api/v2/client-config", map[string]any{})
	if err != nil || reply.Code != http.StatusOK {
		return
	}
	var data struct {
		OnlineRefresh json.RawMessage `json:"onlineRefresh"`
	}
	if json.Unmarshal(reply.Data, &data) != nil || len(data.OnlineRefresh) == 0 {
		return
	}
	var config map[string]any
	if json.Unmarshal(data.OnlineRefresh, &config) != nil || config == nil {
		return
	}
	enabled := true
	if value, present := config["enabled"]; present && value == false {
		enabled = false
	}
	concurrency := 0
	if value, present := config["concurrency"]; present {
		if number, ok := desktopOnlineRefreshConcurrency(value); ok {
			concurrency = number
		}
	}
	updater.mu.Lock()
	updater.enabled = enabled
	if concurrency > 0 {
		updater.concurrency = concurrency
	}
	updater.mu.Unlock()
}

func desktopOnlineRefreshConcurrency(value any) (int, bool) {
	var number float64
	switch typed := value.(type) {
	case json.Number:
		parsed, err := typed.Float64()
		if err != nil {
			return 0, false
		}
		number = parsed
	case float64:
		number = typed
	case int:
		number = float64(typed)
	case int64:
		number = float64(typed)
	case string:
		parsed, err := strconv.ParseFloat(strings.TrimSpace(typed), 64)
		if err != nil {
			return 0, false
		}
		number = parsed
	default:
		return 0, false
	}
	if math.IsNaN(number) || math.IsInf(number, 0) || number <= 0 {
		return 0, false
	}
	return max(1, int(min(20, math.Floor(number)))), true
}

func (updater *onlineCountUpdater) getOnlineRefreshTargets(ctx context.Context, token string) ([]string, error) {
	reply, err := updater.request(ctx, token, "/api/v2/live-room/online/targets", map[string]any{})
	if err != nil {
		return nil, err
	}
	if reply.Code != http.StatusOK {
		return nil, errors.New("online targets request failed")
	}
	var data struct {
		WebRIDs []string `json:"webRids"`
	}
	if err := json.Unmarshal(reply.Data, &data); err != nil {
		return nil, err
	}
	return data.WebRIDs, nil
}

func (updater *onlineCountUpdater) reportOnlineTotal(ctx context.Context, token string, samples []onlineCountSample) error {
	reply, err := updater.request(ctx, token, "/api/v2/live-room/online/report", map[string]any{"items": samples})
	if err != nil {
		return err
	}
	if reply.Code != http.StatusOK {
		return errors.New("online total report failed")
	}
	return nil
}

func (updater *onlineCountUpdater) request(ctx context.Context, token, path string, payload any) (apiResponse, error) {
	body, err := json.Marshal(payload)
	if err != nil {
		return apiResponse{}, err
	}
	request, err := http.NewRequestWithContext(ctx, http.MethodPost, updater.apiBase+path, strings.NewReader(string(body)))
	if err != nil {
		return apiResponse{}, err
	}
	request.Header.Set("Content-Type", "application/json")
	if token != "" {
		request.Header.Set("Authorization", "Bearer "+token)
	}
	response, err := updater.client.Do(request)
	if err != nil {
		return apiResponse{}, err
	}
	defer response.Body.Close()
	var reply apiResponse
	if err := json.NewDecoder(io.LimitReader(response.Body, 4<<20)).Decode(&reply); err != nil {
		return apiResponse{}, err
	}
	if reply.Code != response.StatusCode {
		return apiResponse{}, errors.New("local API response code mismatch")
	}
	return reply, nil
}

func (updater *onlineCountUpdater) tokenValue() string {
	if updater.token == nil {
		return ""
	}
	return updater.token()
}

func (updater *onlineCountUpdater) ensureTtwid(ctx context.Context, force bool) (string, error) {
	if !force {
		updater.mu.Lock()
		current := updater.ttwid
		updater.mu.Unlock()
		if current != "" {
			return current, nil
		}
	}
	fresh, err := updater.registerTtwid(ctx)
	if err != nil {
		return "", err
	}
	updater.mu.Lock()
	updater.ttwid = fresh
	updater.mu.Unlock()
	return fresh, nil
}

func (updater *onlineCountUpdater) registerTtwid(ctx context.Context) (string, error) {
	payload := map[string]any{
		"region":        "cn",
		"aid":           1768,
		"needFid":       false,
		"service":       "www.ixigua.com",
		"migrate_info":  map[string]any{"ticket": "", "source": "node"},
		"cbUrlProtocol": "https",
		"union":         true,
	}
	body, err := json.Marshal(payload)
	if err != nil {
		return "", err
	}
	request, err := http.NewRequestWithContext(ctx, http.MethodPost, updater.ttwidURL, strings.NewReader(string(body)))
	if err != nil {
		return "", err
	}
	request.Header.Set("Content-Type", "application/json")
	request.Header.Set("User-Agent", onlineBrowserUA)
	response, err := updater.client.Do(request)
	if err != nil {
		return "", err
	}
	defer response.Body.Close()
	for _, cookie := range response.Cookies() {
		if cookie.Name == "ttwid" && cookie.Value != "" {
			return cookie.Value, nil
		}
	}
	return "", errors.New("ttwid cookie missing")
}

func (updater *onlineCountUpdater) fetchBatch(ctx context.Context, webRIDs []string, ttwid string, concurrency int) []onlineCountSample {
	if len(webRIDs) == 0 {
		return nil
	}
	if concurrency < 1 {
		concurrency = 1
	}
	if concurrency > 20 {
		concurrency = 20
	}
	workers := min(concurrency, len(webRIDs))
	slots := make([]*onlineCountSample, len(webRIDs))
	var cursor int
	var mu sync.Mutex
	var wait sync.WaitGroup
	wait.Add(workers)
	for i := 0; i < workers; i++ {
		go func() {
			defer wait.Done()
			for {
				mu.Lock()
				index := cursor
				cursor++
				mu.Unlock()
				if index >= len(webRIDs) {
					return
				}
				sample, err := updater.fetchOne(ctx, webRIDs[index], ttwid)
				if err == nil && sample != nil {
					slots[index] = sample
				}
			}
		}()
	}
	wait.Wait()
	samples := make([]onlineCountSample, 0, len(webRIDs))
	for _, sample := range slots {
		if sample != nil {
			samples = append(samples, *sample)
		}
	}
	return samples
}

func (updater *onlineCountUpdater) fetchOne(ctx context.Context, webRID, ttwid string) (*onlineCountSample, error) {
	values := url.Values{}
	for _, item := range [][2]string{
		{"aid", "6383"}, {"app_name", "douyin_web"}, {"live_id", "1"}, {"device_platform", "web"},
		{"language", "zh-CN"}, {"enter_from", "link_share"}, {"cookie_enabled", "true"},
		{"screen_width", "1920"}, {"screen_height", "1080"}, {"browser_language", "zh-CN"},
		{"browser_platform", "Win32"}, {"browser_name", "Chrome"}, {"browser_version", "143.0.0.0"},
		{"os_name", "Windows"}, {"os_version", "10"}, {"web_rid", webRID},
	} {
		values.Set(item[0], item[1])
	}
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, updater.enterURL+"?"+values.Encode(), nil)
	if err != nil {
		return nil, err
	}
	request.Header.Set("User-Agent", onlineBrowserUA)
	request.Header.Set("Referer", "https://live.douyin.com/")
	request.Header.Set("Cookie", "ttwid="+ttwid)
	response, err := updater.client.Do(request)
	if err != nil {
		return nil, err
	}
	defer response.Body.Close()
	body, err := io.ReadAll(response.Body)
	if err != nil {
		return nil, err
	}
	if len(bytes.TrimSpace(body)) == 0 {
		return nil, errors.New("empty-response")
	}
	var payload struct {
		StatusCode json.RawMessage `json:"status_code"`
		Data       struct {
			Data []struct {
				Status        json.RawMessage `json:"status"`
				RoomViewStats struct {
					IsHidden     json.RawMessage `json:"is_hidden"`
					DisplayValue json.RawMessage `json:"display_value"`
				} `json:"room_view_stats"`
			} `json:"data"`
		} `json:"data"`
	}
	if json.Unmarshal(body, &payload) != nil {
		return nil, nil
	}
	if !looseNumberEquals(payload.StatusCode, 0) || len(payload.Data.Data) == 0 ||
		!looseNumberEquals(payload.Data.Data[0].Status, 2) ||
		rawTruthy(payload.Data.Data[0].RoomViewStats.IsHidden) {
		return nil, nil
	}
	onlineTotal, ok := parseOnlineDisplayValue(payload.Data.Data[0].RoomViewStats.DisplayValue)
	if !ok {
		return nil, nil
	}
	return &onlineCountSample{WebRID: webRID, OnlineTotal: onlineTotal}, nil
}

func looseNumberEquals(raw json.RawMessage, want int64) bool {
	if len(raw) == 0 {
		return false
	}
	var value any
	if json.Unmarshal(raw, &value) != nil {
		return false
	}
	switch typed := value.(type) {
	case json.Number:
		number, err := typed.Float64()
		return err == nil && number == float64(want)
	case float64:
		return typed == float64(want)
	case string:
		number, err := strconv.ParseFloat(strings.TrimSpace(typed), 64)
		return err == nil && number == float64(want)
	case bool:
		if want == 0 {
			return !typed
		}
	}
	return false
}

func rawTruthy(raw json.RawMessage) bool {
	if len(raw) == 0 || string(raw) == "null" {
		return false
	}
	var value any
	if json.Unmarshal(raw, &value) != nil {
		return false
	}
	switch typed := value.(type) {
	case bool:
		return typed
	case json.Number:
		number, err := typed.Float64()
		return err == nil && number != 0
	case float64:
		return typed != 0
	case string:
		return typed != ""
	default:
		return value != nil
	}
}

func parseOnlineDisplayValue(raw json.RawMessage) (int64, bool) {
	if len(raw) == 0 || string(raw) == "null" {
		return 0, false
	}
	var value any
	if json.Unmarshal(raw, &value) != nil {
		return 0, false
	}
	switch typed := value.(type) {
	case json.Number:
		number, err := typed.Float64()
		return finiteOnlineCount(number, err)
	case float64:
		return finiteOnlineCount(typed, nil)
	case string:
		return parseOnlineDisplayString(typed)
	default:
		return 0, false
	}
}

func finiteOnlineCount(number float64, err error) (int64, bool) {
	if err != nil || math.IsNaN(number) || math.IsInf(number, 0) || number < 0 || number >= float64(math.MaxInt64) {
		return 0, false
	}
	return int64(math.Round(number)), true
}

func parseOnlineDisplayString(value string) (int64, bool) {
	text := strings.Map(func(r rune) rune {
		// Match JavaScript whitespace removal, which includes BOM but excludes NEL.
		if r == ',' || r == '+' || r == '\uFEFF' || (r != '\u0085' && unicode.IsSpace(r)) {
			return -1
		}
		return r
	}, value)
	match := onlineDisplayNumber.FindStringSubmatch(text)
	if match == nil {
		return 0, false
	}
	multiplier := float64(1)
	switch match[2] {
	case "亿":
		multiplier = 100000000
	case "万", "w", "W":
		multiplier = 10000
	}
	number, err := strconv.ParseFloat(match[1], 64)
	return finiteOnlineCount(number*multiplier, err)
}
