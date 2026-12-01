package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"math"
	"net/http"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const collectionCookieCheckInterval = 100 * time.Millisecond
const collectionCookieAccountURL = liveHome + "webcast/user/me/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=page_refresh&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_language=zh-CN&browser_platform=Win32&browser_name=Chrome&browser_version=139.0.0.0&room_id=0&msToken=&a_bogus="
const collectionCookieAccountUserAgent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36"

var collectionCookieHTTPClient = newCollectionCookieHTTPClient()

func newCollectionCookieHTTPClient() *http.Client {
	transport := http.DefaultTransport.(*http.Transport).Clone()
	transport.Proxy = nil
	return &http.Client{Transport: transport, Timeout: 15 * time.Second}
}

var (
	errCollectionCookieMissing  = errors.New("未添加采集 CK")
	errCollectionAccountMissing = errors.New("没有正在运行的已登录账号窗口")
)

func parseCollectionCookieHeader(header string) []playwright.OptionalCookie {
	seen := make(map[string]bool)
	cookies := make([]playwright.OptionalCookie, 0, 8)
	for _, field := range strings.Split(header, ";") {
		name, value, ok := strings.Cut(strings.TrimSpace(field), "=")
		name, value = strings.TrimSpace(name), strings.TrimSpace(value)
		if !ok || name == "" || strings.ContainsAny(name, " \t\r\n") {
			continue
		}
		key := name + "=" + value
		if seen[key] {
			continue
		}
		seen[key] = true
		cookies = append(cookies, playwright.OptionalCookie{
			Name: name, Value: value, URL: playwright.String(liveHome),
		})
	}
	return cookies
}

func normalizeCollectionCookies(headers []string) []string {
	seen := make(map[string]bool)
	cookies := make([]string, 0, len(headers))
	for _, header := range headers {
		header = strings.TrimSpace(header)
		if header == "" || seen[header] || len(parseCollectionCookieHeader(header)) == 0 {
			continue
		}
		seen[header] = true
		cookies = append(cookies, header)
	}
	return cookies
}

func (browsers *workspaceBrowsers) launchCollectionBrowser() (playwright.Browser, error) {
	browsers.lifetime.RLock()
	defer browsers.lifetime.RUnlock()
	if browsers.stopped {
		return nil, errBrowserSessionChanged
	}
	browsers.mu.Lock()
	err := browsers.start()
	driver := browsers.driver
	browsers.mu.Unlock()
	if err != nil {
		return nil, err
	}
	if driver == nil {
		return nil, errPlaywrightNotReady
	}
	executable := driver.Chromium.ExecutablePath()
	return driver.Chromium.Launch(playwright.BrowserTypeLaunchOptions{
		ExecutablePath: playwright.String(executable),
		Headless:       playwright.Bool(true),
		Timeout:        playwright.Float(15_000),
	})
}

func newCollectionBrowserContext(browser playwright.Browser) (playwright.BrowserContext, error) {
	return browser.NewContext(playwright.BrowserNewContextOptions{
		Locale:     playwright.String("zh-CN"),
		TimezoneId: playwright.String("Asia/Shanghai"),
		Viewport:   &playwright.Size{Width: 1280, Height: 720},
	})
}

func (workspace *Workspace) openCookieCollectionSources(ctx context.Context, headers []string) ([]*collectionSource, func(), error) {
	return openCookieCollectionSourcesWithBrowser(ctx, headers, workspace.browsers.launchCollectionBrowser)
}

func openCookieCollectionSourcesWithBrowser(ctx context.Context, headers []string, launch func() (playwright.Browser, error)) ([]*collectionSource, func(), error) {
	headers = normalizeCollectionCookies(headers)
	if len(headers) == 0 {
		return nil, nil, errCollectionCookieMissing
	}
	browser, err := launch()
	if err != nil {
		return nil, nil, err
	}
	var contexts []playwright.BrowserContext
	cleanup := sync.OnceFunc(func() {
		for _, context := range contexts {
			_ = context.Close()
		}
		_ = browser.Close()
	})
	var sources []*collectionSource
	for _, header := range headers {
		if ctx.Err() != nil {
			cleanup()
			return nil, nil, ctx.Err()
		}
		context, err := newCollectionBrowserContext(browser)
		if err != nil {
			continue
		}
		contexts = append(contexts, context)
		if err := context.AddCookies(parseCollectionCookieHeader(header)); err != nil {
			continue
		}
		page, err := context.NewPage()
		if err != nil {
			continue
		}
		source := &collectionSource{listing: page}
		source.session = observeLiveAccountSession(page, nil, nil)
		if err := confirmCollectionAccountWithHeader(ctx, page, source.session, page.Context().Request(), header); err != nil {
			if !page.IsClosed() {
				_ = page.Close()
			}
			if errors.Is(err, errCollectionRateLimited) {
				cleanup()
				return nil, nil, err
			}
			if ctx.Err() != nil {
				cleanup()
				return nil, nil, ctx.Err()
			}
			continue
		}
		sources = append(sources, source)
	}
	if len(sources) == 0 {
		cleanup()
		return nil, nil, errors.New("采集 CK 未能建立浏览器会话。")
	}
	return sources, cleanup, nil
}

func (browsers *workspaceBrowsers) runningProfileDirectories() []string {
	browsers.mu.Lock()
	profiles := make([]*browserProfile, 0, len(browsers.profiles))
	for _, profile := range browsers.profiles {
		profiles = append(profiles, profile)
	}
	directories := make([]string, 0, len(profiles))
	byProfile := make(map[*browserProfile]string, len(profiles))
	for directory, profile := range browsers.profiles {
		byProfile[profile] = directory
	}
	browsers.mu.Unlock()
	for _, profile := range profiles {
		profile.mu.Lock()
		browser := profile.browser
		running := browser != nil && !browser.closed.Load()
		profile.mu.Unlock()
		if running {
			directories = append(directories, byProfile[profile])
		}
	}
	sort.Strings(directories)
	return directories
}

func (workspace *Workspace) openRunningAccountCollectionSources(ctx context.Context, token string) ([]*collectionSource, func(), <-chan struct{}, error) {
	directories := workspace.browsers.runningProfileDirectories()
	if len(directories) == 0 {
		return nil, nil, nil, errCollectionAccountMissing
	}
	check := workspace.browserSessionCheck(ctx, token)
	reconnected := make(chan struct{}, 1)
	var sources []*collectionSource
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
		if err != nil {
			continue
		}
		source.session = observeLiveAccountSession(source.listing, reconnected, nil)
		if err := confirmCollectionAccount(ctx, source.listing, source.session); err != nil {
			if !source.listing.IsClosed() {
				_ = source.listing.Close()
			}
			continue
		}
		sources = append(sources, source)
	}
	if len(sources) == 0 {
		return nil, nil, nil, errCollectionAccountMissing
	}
	cleanup := sync.OnceFunc(func() {
		for _, source := range sources {
			if !source.listing.IsClosed() {
				_ = source.listing.Close()
			}
		}
	})
	return sources, cleanup, reconnected, nil
}

func (workspace *Workspace) CheckLotteryCookies(ctx context.Context, headers []string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台检查采集 CK。"}
	}
	headers = normalizeCollectionCookies(headers)
	if len(headers) == 0 {
		return apiResponse{Code: 400, Message: "请先导入 CK"}
	}
	statuses := make([]int, len(headers))
	for index, header := range headers {
		if ctx.Err() != nil {
			return apiResponse{Code: 409, Message: "本地会话已变更，请重试。"}
		}
		statuses[index] = 2
		if collectionCookieAccountOnline(ctx, header) {
			statuses[index] = 1
		}
		if index+1 < len(headers) {
			timer := time.NewTimer(collectionCookieCheckInterval)
			select {
			case <-ctx.Done():
				timer.Stop()
				return apiResponse{Code: 409, Message: "本地会话已变更，请重试。"}
			case <-timer.C:
			}
		}
	}
	data, _ := json.Marshal(statuses)
	return apiResponse{Code: 200, Data: data}
}

func collectionCookieAccountOnline(ctx context.Context, header string) bool {
	return collectionCookieAccountOnlineAt(ctx, header, collectionCookieAccountURL)
}

func collectionCookieAccountHeaders(header string) map[string]string {
	headers := map[string]string{
		"Accept":             "application/json, text/plain, */*",
		"Accept-Language":    "zh-CN,zh;q=0.9",
		"Priority":           "u=1, i",
		"Referer":            liveHome,
		"Sec-CH-UA":          `"Not;A=Brand";v="99", "Google Chrome";v="139", "Chromium";v="139"`,
		"Sec-CH-UA-Mobile":   "?0",
		"Sec-CH-UA-Platform": `"macOS"`,
		"Sec-Fetch-Dest":     "empty",
		"Sec-Fetch-Mode":     "cors",
		"Sec-Fetch-Site":     "same-origin",
		"User-Agent":         collectionCookieAccountUserAgent,
	}
	header = strings.TrimSpace(header)
	if header == "" {
		return headers
	}
	headers["Cookie"] = header
	if csrf := collectionCookieValue(header, "csrf_session_id"); csrf != "" {
		headers["X-Secsdk-Csrf-Token"] = csrf
	}
	return headers
}

func collectionCookieAccountOnlineAt(ctx context.Context, header, endpoint string) bool {
	if ctx.Err() != nil || strings.TrimSpace(header) == "" {
		return false
	}
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
	if err != nil {
		return false
	}
	for name, value := range collectionCookieAccountHeaders(header) {
		request.Header.Set(name, value)
	}
	response, err := collectionCookieHTTPClient.Do(request)
	if err != nil {
		return false
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		return false
	}
	body, err := io.ReadAll(io.LimitReader(response.Body, 64<<10))
	if err != nil {
		return false
	}
	var profile liveSelfAccountResponse
	if json.Unmarshal(body, &profile) != nil {
		return false
	}
	return profile.signedIn()
}

func readCollectionCookieAccountResponse(request playwright.APIRequestContext, endpoint, header string, maxBytes int) ([]byte, error) {
	response, err := request.Get(endpoint, playwright.APIRequestContextGetOptions{
		Headers:      collectionCookieAccountHeaders(header),
		Timeout:      playwright.Float(6_000),
		MaxRedirects: playwright.Int(0),
	})
	if err != nil {
		return nil, errWalletUnavailable
	}
	defer response.Dispose()
	switch response.Status() {
	case http.StatusUnauthorized, http.StatusForbidden:
		return nil, errWalletSession
	case http.StatusTooManyRequests:
		return nil, errBrowserRequestRateLimited
	case http.StatusOK:
	default:
		return nil, errWalletUnavailable
	}
	body, err := response.Body()
	if err != nil || len(body) > maxBytes {
		return nil, errWalletUnavailable
	}
	return body, nil
}

func collectionCookieValue(header, name string) string {
	for _, cookie := range parseCollectionCookieHeader(header) {
		if cookie.Name == name {
			return cookie.Value
		}
	}
	return ""
}

func (workspace *Workspace) runCookieLotteryCollection(ctx context.Context, job *lotteryCollectionJob, token string, headers []string, startup chan error) {
	defer job.cancel()
	sources, cleanup, err := workspace.openCookieCollectionSources(ctx, headers)
	if startup != nil {
		startup <- err
	}
	if err == nil {
		workspace.mu.Lock()
		job.groupSources, job.state.SourceCount = sources, len(sources)
		workspace.mu.Unlock()
		err = workspace.scanLotterySources(ctx, token, sources, int(math.Ceil(job.state.ThreadCount)), cleanup, nil,
			func(checked, lotteries, redBags int) {
				workspace.mu.Lock()
				job.state.Checked += checked
				job.state.LotteryLiveRoomCount += lotteries
				job.state.RedBagLiveRoomCount += redBags
				job.state.Submitted = job.state.LotteryLiveRoomCount + job.state.RedBagLiveRoomCount
				workspace.mu.Unlock()
			})
	}
	if cleanup != nil {
		cleanup()
	}
	workspace.finishLotteryCollection(ctx, job, token, err)
}

func (workspace *Workspace) runRunningAccountLotteryCollection(ctx context.Context, job *lotteryCollectionJob, token string) {
	defer job.cancel()
	sources, cleanup, reconnected, err := workspace.openRunningAccountCollectionSources(ctx, token)
	if err == nil {
		workspace.mu.Lock()
		job.groupSources, job.state.SourceCount = sources, len(sources)
		workspace.mu.Unlock()
		err = workspace.scanLotterySources(ctx, token, sources, int(math.Ceil(job.state.ThreadCount)), cleanup, reconnected,
			func(checked, lotteries, redBags int) {
				workspace.mu.Lock()
				job.state.Checked += checked
				job.state.LotteryLiveRoomCount += lotteries
				job.state.RedBagLiveRoomCount += redBags
				job.state.Submitted = job.state.LotteryLiveRoomCount + job.state.RedBagLiveRoomCount
				workspace.mu.Unlock()
			})
	}
	if cleanup != nil {
		cleanup()
	}
	workspace.finishLotteryCollection(ctx, job, token, err)
}
