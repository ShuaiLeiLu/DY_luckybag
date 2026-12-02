package main

import (
	"context"
	"encoding/json"
	"errors"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/mxschmitt/playwright-go"
	"zhisuan.local/desktop/frontend"
)

func TestCollectionCookieHeaderParsing(t *testing.T) {
	cookies := parseCollectionCookieHeader(" sessionid=abc==; ttwid=xyz; broken; =empty; sessionid=abc== ")
	if len(cookies) != 2 {
		t.Fatalf("cookies = %d, want 2", len(cookies))
	}
	if cookies[0].Name != "sessionid" || cookies[0].Value != "abc==" {
		t.Fatalf("first cookie = %#v", cookies[0])
	}
	if cookies[1].Name != "ttwid" || cookies[1].Value != "xyz" {
		t.Fatalf("second cookie = %#v", cookies[1])
	}
	for _, cookie := range cookies {
		if cookie.URL == nil || *cookie.URL != liveHome {
			t.Fatalf("cookie %q URL = %v", cookie.Name, cookie.URL)
		}
	}
}

func TestCollectionCookieNormalization(t *testing.T) {
	got := normalizeCollectionCookies([]string{" sessionid=a ", "sessionid=a", "", "broken", "ttwid=b; sessionid=a"})
	want := []string{"sessionid=a", "ttwid=b; sessionid=a"}
	if !slices.Equal(got, want) {
		t.Fatalf("normalized cookies = %v, want %v", got, want)
	}
}

func TestRunningProfileDirectoriesOnlyReturnsOpenBrowsers(t *testing.T) {
	closed := &managedBrowser{}
	closed.closed.Store(true)
	browsers := workspaceBrowsers{profiles: map[string]*browserProfile{
		"closed": {browser: closed},
		"open":   {browser: &managedBrowser{}},
		"idle":   {},
	}}
	if got := browsers.runningProfileDirectories(); !slices.Equal(got, []string{"open"}) {
		t.Fatalf("running profiles = %v, want [open]", got)
	}
}

func TestCollectionSourcesDoNotUseManualProfile(t *testing.T) {
	root := architectureRoot(t)
	for _, name := range []string{
		"backend/desktop/lottery_collection_job.go",
		"backend/desktop/collection_group_job.go",
		"backend/desktop/collection_cookie.go",
	} {
		source := readFile(t, filepath.Join(root, filepath.FromSlash(name)))
		if strings.Contains(source, "manualLiveRoomDirectory") {
			t.Errorf("%s must not use the manual live-room profile for collection", name)
		}
	}
}

func TestCollectionCookieBindingsExist(t *testing.T) {
	methods := workspaceMethods(t, filepath.Join(architectureRoot(t), "backend", "desktop"))
	for _, name := range []string{"StartLotteryCollection", "CheckLotteryCookies", "ImportCollectionCookiesFromGroups", "StartLiveTasksUsingGroupCollection"} {
		if !methods[name] {
			t.Errorf("Workspace.%s binding is missing", name)
		}
	}
}

func TestSelectedCollectionCookieWindows(t *testing.T) {
	groups := []collectionCookieImportGroup{
		{
			ID:   3,
			Name: "B 组",
			Windows: []struct {
				ID   int64  `json:"id"`
				Seq  int    `json:"seq"`
				Name string `json:"name"`
			}{{ID: 31, Name: "窗口三"}, {ID: 32, Name: "窗口四"}},
		},
		{
			ID:   2,
			Name: "A 组",
			Windows: []struct {
				ID   int64  `json:"id"`
				Seq  int    `json:"seq"`
				Name string `json:"name"`
			}{{ID: 21, Name: "窗口二"}},
		},
	}
	windows, message := selectedCollectionCookieWindows(groups, []int64{3, 2, 3})
	if message != "" || len(windows) != 3 {
		t.Fatalf("windows = %#v, message = %q", windows, message)
	}
	if windows[0].Seq != 1 || windows[0].GroupName != "B 组" || windows[0].WindowID != 31 ||
		windows[1].Seq != 2 || windows[1].GroupName != "B 组" || windows[1].WindowID != 32 ||
		windows[2].Seq != 3 || windows[2].GroupName != "A 组" || windows[2].WindowID != 21 {
		t.Fatalf("windows = %#v", windows)
	}
	if _, message = selectedCollectionCookieWindows(groups, nil); message != "请选择分组" {
		t.Fatalf("empty selection message = %q", message)
	}
	if _, message = selectedCollectionCookieWindows(groups, []int64{9}); message != "选择的分组窗口列表获取失败" {
		t.Fatalf("missing group message = %q", message)
	}
}

func TestCollectionCookieHeaderMatchesOriginal(t *testing.T) {
	got := collectionCookieHeader([]playwright.Cookie{
		{Name: "sessionid", Value: "abc=="},
		{Name: "", Value: "ignored"},
		{Name: "ttwid", Value: "xyz"},
	})
	if got != "sessionid=abc==; ttwid=xyz" {
		t.Fatalf("cookie header = %q", got)
	}
}

func TestCollectionCookieAccountUsesOriginalRequestShape(t *testing.T) {
	var cookie, userAgent, csrf, referer string
	server := httptest.NewServer(http.HandlerFunc(func(response http.ResponseWriter, request *http.Request) {
		cookie = request.Header.Get("Cookie")
		userAgent = request.Header.Get("User-Agent")
		csrf = request.Header.Get("X-Secsdk-Csrf-Token")
		referer = request.Header.Get("Referer")
		response.Header().Set("Content-Type", "application/json")
		_, _ = response.Write([]byte(`{"status_code":0,"data":{"id_str":"7","is_anonymous":false}}`))
	}))
	defer server.Close()

	header := "sessionid=abc==; ttwid=xyz; csrf_session_id=csrf-value"
	if !collectionCookieAccountOnlineAt(context.Background(), header, server.URL) {
		t.Fatal("status_code=0 was not treated as an online account")
	}
	if cookie != header {
		t.Fatalf("Cookie header = %q, want %q", cookie, header)
	}
	if !strings.Contains(userAgent, "Chrome/140.0.0.0") {
		t.Fatalf("User-Agent = %q", userAgent)
	}
	if csrf != "csrf-value" {
		t.Fatalf("X-Secsdk-Csrf-Token = %q", csrf)
	}
	if referer != liveHome {
		t.Fatalf("Referer = %q, want %q", referer, liveHome)
	}
}

func TestCollectionCookieAccountRejectsOriginalStatusCodes(t *testing.T) {
	for _, test := range []struct {
		name   string
		status int
		body   string
	}{
		{"legacy invalid code", http.StatusOK, `{"status_code":8}`},
		{"empty response", http.StatusOK, ``},
		{"html response", http.StatusOK, `<html></html>`},
		{"forbidden", http.StatusForbidden, `{"status_code":0}`},
	} {
		t.Run(test.name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(response http.ResponseWriter, _ *http.Request) {
				response.WriteHeader(test.status)
				_, _ = response.Write([]byte(test.body))
			}))
			defer server.Close()
			if collectionCookieAccountOnlineAt(context.Background(), "sessionid=abc==", server.URL) {
				t.Fatal("invalid account response was treated as online")
			}
		})
	}
}

func TestCollectionCookieAccountRequiresSignedInProfile(t *testing.T) {
	for _, test := range []struct {
		name   string
		body   string
		online bool
	}{
		{"original signed in", `{"status_code":0,"data":{"id_str":"7","is_anonymous":false}}`, true},
		{"original profile fields", `{"status_code":0,"data":{"id":723941267881224,"id_str":"723941267881224","is_anonymous":false,"nickname":"fixture"}}`, true},
		{"status code only", `{"status_code":0}`, false},
		{"missing data", `{"status_code":0,"data":null}`, false},
		{"empty data", `{"status_code":0,"data":{}}`, false},
		{"anonymous", `{"status_code":0,"data":{"id_str":"7","is_anonymous":true}}`, false},
		{"missing anonymous flag", `{"status_code":0,"data":{"id_str":"7"}}`, false},
		{"zero identity", `{"status_code":0,"data":{"id_str":"0","is_anonymous":false}}`, false},
		{"non-numeric identity", `{"status_code":0,"data":{"id_str":"account","is_anonymous":false}}`, false},
		{"numeric id without id_str", `{"status_code":0,"data":{"id":7,"is_anonymous":false}}`, false},
		{"business failure", `{"status_code":8,"data":{"id_str":"7","is_anonymous":false}}`, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(response http.ResponseWriter, _ *http.Request) {
				response.Header().Set("Content-Type", "application/json")
				_, _ = response.Write([]byte(test.body))
			}))
			defer server.Close()
			if got := collectionCookieAccountOnlineAt(context.Background(), "sessionid=abc==", server.URL); got != test.online {
				t.Fatalf("online = %t, want %t for %s", got, test.online, test.body)
			}
		})
	}
}

func TestCollectionCookieAccountHonorsCancellation(t *testing.T) {
	called := false
	server := httptest.NewServer(http.HandlerFunc(func(response http.ResponseWriter, _ *http.Request) {
		called = true
		_, _ = response.Write([]byte(`{"status_code":0}`))
	}))
	defer server.Close()
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if collectionCookieAccountOnlineAt(ctx, "sessionid=abc==", server.URL) || called {
		t.Fatal("canceled CK check performed a request")
	}
}

type collectionCookieTestBrowser struct {
	playwright.Browser
	contexts []playwright.BrowserContext
	next     int
	closed   bool
}

func (browser *collectionCookieTestBrowser) NewContext(...playwright.BrowserNewContextOptions) (playwright.BrowserContext, error) {
	if browser.next >= len(browser.contexts) {
		return nil, errors.New("test browser has no context")
	}
	context := browser.contexts[browser.next]
	browser.next++
	return context, nil
}

func (browser *collectionCookieTestBrowser) Close(...playwright.BrowserCloseOptions) error {
	browser.closed = true
	return nil
}

type collectionCookieTestContext struct {
	playwright.BrowserContext
	page        *collectionCookieTestPage
	request     *collectionCookieTestRequest
	cookies     []playwright.OptionalCookie
	pageCookies []playwright.Cookie
	cookieURLs  []string
	closed      bool
}

func (context *collectionCookieTestContext) AddCookies(cookies []playwright.OptionalCookie) error {
	context.cookies = append(context.cookies, cookies...)
	return nil
}

func (context *collectionCookieTestContext) NewPage() (playwright.Page, error) {
	return context.page, nil
}

func (context *collectionCookieTestContext) Pages() []playwright.Page {
	return nil
}

func (context *collectionCookieTestContext) Request() playwright.APIRequestContext {
	return context.request
}

func (context *collectionCookieTestContext) Cookies(urls ...string) ([]playwright.Cookie, error) {
	context.cookieURLs = append(context.cookieURLs, urls...)
	return context.pageCookies, nil
}

func (context *collectionCookieTestContext) Close(...playwright.BrowserContextCloseOptions) error {
	context.closed = true
	return nil
}

type collectionCookieTestRequest struct {
	playwright.APIRequestContext
	status   int
	body     string
	endpoint string
	options  []playwright.APIRequestContextGetOptions
}

func (request *collectionCookieTestRequest) Get(endpoint string, options ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
	request.endpoint = endpoint
	request.options = append(request.options, options...)
	return collectionDetailTestResponse{status: request.status, body: request.body}, nil
}

type collectionCookieTestPage struct {
	playwright.Page
	context *collectionCookieTestContext
	url     string
	closed  bool
}

func (page *collectionCookieTestPage) Goto(destination string, _ ...playwright.PageGotoOptions) (playwright.Response, error) {
	page.url = destination
	return nil, nil
}

func (*collectionCookieTestPage) BringToFront() error { return nil }

func (page *collectionCookieTestPage) URL() string { return page.url }

func (page *collectionCookieTestPage) Context() playwright.BrowserContext { return page.context }

func (page *collectionCookieTestPage) IsClosed() bool { return page.closed }

func (page *collectionCookieTestPage) Close(...playwright.PageCloseOptions) error {
	page.closed = true
	return nil
}

func (*collectionCookieTestPage) MainFrame() playwright.Frame { return nil }

func (*collectionCookieTestPage) OnClose(func(playwright.Page)) {}

func (*collectionCookieTestPage) OnRequestFinished(func(playwright.Request)) {}

func newCollectionCookieTestContext(status int, body string) *collectionCookieTestContext {
	context := &collectionCookieTestContext{request: &collectionCookieTestRequest{status: status, body: body}}
	context.page = &collectionCookieTestPage{context: context}
	return context
}

func TestCollectionCookieSourcesConfirmSignedInAccount(t *testing.T) {
	signedIn := newCollectionCookieTestContext(http.StatusOK, `{"status_code":0,"data":{"id_str":"7","is_anonymous":false}}`)
	anonymous := newCollectionCookieTestContext(http.StatusOK, `{"status_code":0,"data":{"id_str":"7","is_anonymous":true}}`)
	browser := &collectionCookieTestBrowser{contexts: []playwright.BrowserContext{signedIn, anonymous}}
	sources, cleanup, err := openCookieCollectionSourcesWithBrowser(context.Background(),
		[]string{"sessionid=signed-in", "sessionid=anonymous"},
		func() (playwright.Browser, error) { return browser, nil })
	if err != nil {
		t.Fatal(err)
	}
	if cleanup == nil {
		t.Fatal("confirmed sources did not return cleanup")
	}
	t.Cleanup(cleanup)
	if len(sources) != 1 || sources[0].listing != signedIn.page || sources[0].session.currentStatus() != "online" {
		t.Fatalf("sources = %#v, want only the signed-in account", sources)
	}
	if len(signedIn.cookies) != 1 || signedIn.cookies[0].Name != "sessionid" || signedIn.cookies[0].Value != "signed-in" {
		t.Fatalf("signed-in cookies = %#v", signedIn.cookies)
	}
	if len(signedIn.request.options) != 1 {
		t.Fatalf("signed-in request options = %d, want 1", len(signedIn.request.options))
	}
	if got := signedIn.request.options[0].Headers["Cookie"]; got != "sessionid=signed-in" {
		t.Fatalf("confirmation Cookie header = %q, want the imported CK header", got)
	}
	if len(signedIn.cookieURLs) != 0 {
		t.Fatalf("imported CK confirmation read browser cookies: %v", signedIn.cookieURLs)
	}
	if len(anonymous.cookies) != 1 || !anonymous.page.closed {
		t.Fatalf("anonymous source cookies = %#v, page closed = %t", anonymous.cookies, anonymous.page.closed)
	}
	cleanup()
	if !signedIn.closed || !anonymous.closed || !browser.closed {
		t.Fatalf("cleanup closed contexts = %t/%t, browser = %t", signedIn.closed, anonymous.closed, browser.closed)
	}
}

func TestCollectionCookieSourcesRejectUnconfirmedAccounts(t *testing.T) {
	statusOnly := newCollectionCookieTestContext(http.StatusOK, `{"status_code":0}`)
	anonymous := newCollectionCookieTestContext(http.StatusOK, `{"status_code":0,"data":{"id_str":"7","is_anonymous":true}}`)
	browser := &collectionCookieTestBrowser{contexts: []playwright.BrowserContext{statusOnly, anonymous}}
	sources, cleanup, err := openCookieCollectionSourcesWithBrowser(context.Background(),
		[]string{"sessionid=status-only", "sessionid=anonymous"},
		func() (playwright.Browser, error) { return browser, nil })
	if err == nil || sources != nil || cleanup != nil {
		t.Fatalf("sources = %#v, cleanup = %t, err = %v; want no confirmed source", sources, cleanup != nil, err)
	}
	if !statusOnly.page.closed || !anonymous.page.closed || !statusOnly.closed || !anonymous.closed || !browser.closed {
		t.Fatal("unconfirmed CK resources were not closed")
	}
}

func TestCollectionCookieSourcesStopOnRateLimit(t *testing.T) {
	limited := newCollectionCookieTestContext(http.StatusTooManyRequests, `{"status_code":0}`)
	browser := &collectionCookieTestBrowser{contexts: []playwright.BrowserContext{limited}}
	sources, cleanup, err := openCookieCollectionSourcesWithBrowser(context.Background(),
		[]string{"sessionid=limited"},
		func() (playwright.Browser, error) { return browser, nil })
	if !errors.Is(err, errCollectionRateLimited) || sources != nil || cleanup != nil {
		t.Fatalf("sources = %#v, cleanup = %t, err = %v; want the rate-limit error", sources, cleanup != nil, err)
	}
	if !limited.page.closed || !limited.closed || !browser.closed {
		t.Fatal("rate-limited CK resources were not closed")
	}
}

func TestCollectionAccountConfirmationRequiresSignedInPage(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	for _, test := range []struct {
		name   string
		body   string
		online bool
	}{
		{"signed in", `{"status_code":0,"data":{"id_str":"7","is_anonymous":false}}`, true},
		{"anonymous", `{"status_code":0,"data":{"id_str":"7","is_anonymous":true}}`, false},
		{"status code only", `{"status_code":0}`, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			isolated, err := chromium.NewContext(playwright.BrowserNewContextOptions{ServiceWorkers: playwright.ServiceWorkerPolicyBlock})
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() { _ = isolated.Close() })
			if err := isolated.Route("**/*", func(route playwright.Route) {
				if route.Request().URL() != liveHome {
					_ = route.Abort()
					return
				}
				_ = route.Fulfill(playwright.RouteFulfillOptions{
					ContentType: playwright.String("text/html; charset=utf-8"),
					Body:        "<!doctype html><title>live</title>",
				})
			}); err != nil {
				t.Fatal(err)
			}
			page, err := isolated.NewPage()
			if err != nil {
				t.Fatal(err)
			}
			request := collectionDetailTestClient{get: func(string, ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
				return collectionDetailTestResponse{status: http.StatusOK, body: test.body}, nil
			}}
			session := &liveAccountSession{}
			err = confirmCollectionAccountWithHeader(context.Background(), page, session, request, "sessionid=fixture")
			if test.online && err != nil {
				t.Fatalf("signed-in page was rejected: %v", err)
			}
			if !test.online && err == nil {
				t.Fatal("unconfirmed page was accepted")
			}
			want := ""
			if test.online {
				want = "online"
			}
			if got := session.currentStatus(); got != want {
				t.Fatalf("session status = %q, want %q", got, want)
			}
			if test.online && page.URL() != liveHome {
				t.Fatalf("confirmed page URL = %q, want %q", page.URL(), liveHome)
			}
		})
	}
}

func TestCollectionAccountConfirmationUsesOriginalRequestShape(t *testing.T) {
	cookieContext := newCollectionCookieTestContext(http.StatusOK, `{"status_code":0,"data":{"id_str":"7","is_anonymous":false}}`)
	cookieContext.pageCookies = []playwright.Cookie{
		{Name: "sessionid", Value: "window-session"},
		{Name: "csrf_session_id", Value: "window-csrf"},
		{Name: "ttwid", Value: "window-ttwid"},
	}
	session := &liveAccountSession{}
	if err := confirmCollectionAccountWith(context.Background(), cookieContext.page, session, cookieContext.request); err != nil {
		t.Fatal(err)
	}
	if cookieContext.request.endpoint != collectionCookieAccountURL {
		t.Fatalf("account endpoint = %q, want %q", cookieContext.request.endpoint, collectionCookieAccountURL)
	}
	if !slices.Equal(cookieContext.cookieURLs, []string{liveHome}) {
		t.Fatalf("window cookie URLs = %v, want [%s]", cookieContext.cookieURLs, liveHome)
	}
	if len(cookieContext.request.options) != 1 {
		t.Fatalf("account request options = %d, want 1", len(cookieContext.request.options))
	}
	headers := cookieContext.request.options[0].Headers
	for name, want := range map[string]string{
		"Accept":              "application/json, text/plain, */*",
		"Accept-Language":     "zh-CN,zh;q=0.9",
		"Priority":            "u=1, i",
		"Referer":             liveHome,
		"Sec-CH-UA":           `"Not;A=Brand";v="99", "Google Chrome";v="139", "Chromium";v="139"`,
		"Sec-CH-UA-Mobile":    "?0",
		"Sec-CH-UA-Platform":  `"macOS"`,
		"Sec-Fetch-Dest":      "empty",
		"Sec-Fetch-Mode":      "cors",
		"Sec-Fetch-Site":      "same-origin",
		"Cookie":              "sessionid=window-session; csrf_session_id=window-csrf; ttwid=window-ttwid",
		"X-Secsdk-Csrf-Token": "window-csrf",
	} {
		if got := headers[name]; got != want {
			t.Fatalf("%s = %q, want %q", name, got, want)
		}
	}
	if got := headers["User-Agent"]; got != collectionCookieAccountUserAgent || !strings.Contains(got, "Chrome/140.0.0.0") {
		t.Fatalf("User-Agent = %q", got)
	}
	if session.currentStatus() != "online" {
		t.Fatalf("session status = %q, want online", session.currentStatus())
	}
}

func TestCollectionAccountConfirmationPreservesRateLimit(t *testing.T) {
	cookieContext := newCollectionCookieTestContext(http.StatusTooManyRequests, `{"status_code":0}`)
	err := confirmCollectionAccountWithHeader(context.Background(), cookieContext.page, &liveAccountSession{}, cookieContext.request, "sessionid=limited")
	if !errors.Is(err, errCollectionRateLimited) {
		t.Fatalf("confirmation error = %v, want the rate-limit error", err)
	}
}

func TestTaskStartUsesOriginalNoCKCookiePrompt(t *testing.T) {
	source := readFile(t, filepath.Join(architectureRoot(t), "frontend", "web", "workspace.js"))
	for _, prompt := range []string{
		"未添加采集 CK，是否继续使用当前运行的账号 CK 进行采集并开始任务？",
		"可用采集 CK 为 0，是否继续使用当前运行的账号 CK 进行采集并开始任务？",
		"按确定后，请耐心等待导入CK后自动开始任务",
	} {
		if !strings.Contains(source, prompt) {
			t.Errorf("workspace.js is missing the original no-CK prompt %q", prompt)
		}
	}
	if !strings.Contains(source, "if (!collecting && availableCollectionCookies().length === 0)") {
		t.Error("workspace.js must check usable CKs before preparing collection for a task")
	}
	if !strings.Contains(source, "await importCollectionCookiesForTask(checked)") {
		t.Error("workspace.js must import group CKs after the original no-CK confirmation")
	}
	helper := readFile(t, filepath.Join(architectureRoot(t), "frontend", "web", "workspace-account-workspace.js"))
	if !strings.Contains(helper, "window.importCollectionCookiesFromGroups") {
		t.Error("workspace-account-workspace.js must use the group CK importer after confirmation")
	}
	collection := readFile(t, filepath.Join(architectureRoot(t), "frontend", "web", "workspace-collection.js"))
	cancelStops := []string{
		"async function stopTasksAndCollectionAfterCancelledStart()",
		"await window.mygo.call('Workspace.StopAllLiveLotteryTasks')",
		"await window.mygo.call('Workspace.StopLotteryCollection')",
		"window.stopTasksAndCollectionAfterCancelledStart = stopTasksAndCollectionAfterCancelledStart",
	}
	previous := -1
	for _, call := range cancelStops {
		offset := strings.Index(collection, call)
		if offset < 0 {
			t.Errorf("workspace-collection.js is missing the original cancel call %q", call)
			continue
		}
		if offset <= previous {
			t.Errorf("workspace-collection.js cancel calls are out of order at %q", call)
		}
		previous = offset
	}
	if !strings.Contains(source, "return window.stopTasksAndCollectionAfterCancelledStart()") {
		t.Error("workspace.js must stop tasks and collection after the original no-CK cancel")
	}
}

func TestTaskStartAppliesSavedCollectionScopeBeforeStarting(t *testing.T) {
	assets, err := fs.Sub(frontend.Assets, "web")
	if err != nil {
		t.Fatal(err)
	}
	server := httptest.NewServer(http.FileServer(http.FS(assets)))
	t.Cleanup(server.Close)
	chromium := launchIsolatedChromium(t)
	for _, test := range []struct {
		name, status, scope string
		setCode             int
		want                []string
	}{
		{"running ignores disabled rest", "running", "lottery", 200, []string{"scope:101:7:bound", "set:lottery", "start"}},
		{"running resolves saved rest reference", "running", "all", 200, []string{"scope:101:7:bound", "set:all", "start"}},
		{"running scope update failed", "running", "all", 409, []string{"scope:101:7:bound", "set:all"}},
		{"idle with nested template references", "idle", "", 200, []string{"prepare-and-start"}},
	} {
		t.Run(test.name, func(t *testing.T) {
			page, err := chromium.NewPage()
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() { _ = page.Close() })
			if err := page.AddInitScript(playwright.Script{Content: playwright.String(`window.mygo = { call: async () => ({code: 200, data: {}}) };`)}); err != nil {
				t.Fatal(err)
			}
			if _, err := page.Goto(server.URL + "/"); err != nil {
				t.Fatal(err)
			}
			result, err := page.Evaluate(`async ({status, scope, setCode}) => {
				const calls = [];
				authenticated = true;
				const cycleRestType = {value: scope === 'lottery' ? 1 : 3};
				availableTemplates = [
					{id: 7, payload: {taskType: {value: 'lottery'}, cycleRestType, cycleRestTaskTemplateId: {value: scope === 'all' ? 'template-legacy' : 8}}},
					{id: 8, reference: 'template-legacy', payload: {taskType: {value: 'redBag'}, cycleRestType, cycleRestTaskTemplateId: {value: 7}}},
				];
				localStorage.setItem('cookieList', JSON.stringify([{ck: 'sessionid=fixture', status: 1}]));
				window.mygo.call = async (method, ...args) => {
					switch (method) {
					case 'Workspace.LotteryCollectionStatus': return {code: 200, data: {status}};
					case 'Workspace.Request':
						if (args[0] === 'liveCollectionScope') {
							const {accounts, taskType} = args[1];
							calls.push('scope:' + accounts[0].windowId + ':' + accounts[0].templateId + ':' + taskType);
							return {code: 200, data: {scope}};
						}
						break;
					case 'Workspace.SetLotteryCollectionScope':
						calls.push('set:' + args[0]);
						return {code: setCode, data: {}, message: 'scope update failed'};
					case 'Workspace.StartBoundLiveTasks': calls.push('start'); break;
					case 'Workspace.StartLiveTasksUsingGroupCollection': calls.push('prepare-and-start'); break;
					}
					return {code: 200, data: {tasks: []}};
				};
				taskAccountCatalog = [{id: 1, name: 'Group', windows: [{id: 101, name: 'Window', templateId: 7}]}];
				loadedTaskAccountGroupIds = ['1'];
				syncAccountWorkspaceView();
				get('account-grid-rows').querySelector('input[name="task-account-window"]').checked = true;
				updateTaskAccountControls();
				get('start-live-lottery').click();
				for (let n = 0; busy && n < 100; n++) await new Promise(resolve => setTimeout(resolve, 10));
				return JSON.stringify(calls);
			}`, map[string]any{"status": test.status, "scope": test.scope, "setCode": test.setCode})
			var calls []string
			encoded, ok := result.(string)
			if err != nil || !ok || json.Unmarshal([]byte(encoded), &calls) != nil || !slices.Equal(calls, test.want) {
				t.Fatalf("start calls = %v, want %v, error = %v", result, test.want, err)
			}
		})
	}
}

func TestGroupCKImportSummaryMatchesOriginal(t *testing.T) {
	source := readFile(t, filepath.Join(architectureRoot(t), "frontend", "web", "workspace-ck.js"))
	for _, text := range []string{
		"没有获取到可导入的 CK（空值 ${empty} 个，格式错误 ${malformed} 个，读取失败 ${detailFailed} 个）",
		"新增 ${added.length} 个，可用 ${newlyUsable} 个，失效 ${invalid} 个，空值 ${empty} 个，格式错误 ${malformed} 个，读取失败 ${detailFailed} 个，重复 ${duplicates} 个",
		"导入完成，但没有可用 CK：${summary}",
	} {
		if !strings.Contains(source, text) {
			t.Errorf("workspace-ck.js is missing the original import summary %q", text)
		}
	}
}

func TestTaskStartHasNoActivityDispatchStage(t *testing.T) {
	root := architectureRoot(t)
	for _, name := range []string{
		"frontend/web/workspace.js",
		"frontend/web/index.html",
		"backend/desktop/collection_group_job.go",
		"backend/desktop/live_lottery_commands.go",
	} {
		source := readFile(t, filepath.Join(root, filepath.FromSlash(name)))
		for _, forbidden := range []string{"活动下发", "活动批次", "场次批次"} {
			if strings.Contains(source, forbidden) {
				t.Errorf("%s exposes unsupported start stage %q", name, forbidden)
			}
		}
	}

	source := readFile(t, filepath.Join(root, "frontend", "web", "workspace.js"))
	for _, required := range []string{
		"Workspace.LotteryCollectionStatus",
		"Workspace.SetLotteryCollectionScope",
		"Workspace.StartBoundLiveTasks",
		"Workspace.StartLiveTasksUsingGroupCollection",
	} {
		if !strings.Contains(source, required) {
			t.Errorf("workspace.js is missing original start branch %q", required)
		}
	}
	for _, forbidden := range []string{"activityList", "activityBatch", "sessionBatch", "sceneBatch"} {
		if strings.Contains(source, forbidden) {
			t.Errorf("workspace.js sends unsupported start field %q", forbidden)
		}
	}
}

func TestOriginalWorkspaceOmitsLocalTestDrawerAndScheduleViewControls(t *testing.T) {
	root := architectureRoot(t)
	index := readFile(t, filepath.Join(root, "frontend", "web", "index.html"))
	for _, forbidden := range []string{
		`id="test-bag-drawer"`,
		"本机福袋与红包测试任务",
		`id="test-bag-sync"`,
		"批量同步模板",
		`id="test-bag-results"`,
	} {
		if strings.Contains(index, forbidden) {
			t.Errorf("index.html still exposes non-original local test control %q", forbidden)
		}
	}

	workspace := readFile(t, filepath.Join(root, "frontend", "web", "workspace.js"))
	for _, forbidden := range []string{
		"testBagTask",
		"showTestBagTask",
		"loadTestBagTask",
		"syncTestBagTemplateChoices",
		"loadBagBatchTargets",
	} {
		if strings.Contains(workspace, forbidden) {
			t.Errorf("workspace.js still contains non-original local test logic %q", forbidden)
		}
	}

	schedules := readFile(t, filepath.Join(root, "frontend", "web", "workspace-schedules.js"))
	for _, forbidden := range []string{
		"查看直播窗口",
		"getTestBagTask",
		"showTestBagTask",
		"openView('task-board', plan.id)",
		"直播执行",
		"本机测试",
	} {
		if strings.Contains(schedules, forbidden) {
			t.Errorf("workspace-schedules.js still exposes non-original schedule action %q", forbidden)
		}
	}
}

func TestTaskSchedulesMatchOriginalUserFlow(t *testing.T) {
	root := architectureRoot(t)
	index := readFile(t, filepath.Join(root, "frontend", "web", "index.html"))
	for _, required := range []string{
		`data-schedule-filter="all"`,
		`data-schedule-filter="running"`,
		`id="retry-task-schedules"`,
		`id="task-schedule-error"`,
		`novalidate`,
		`>窗口分组<`,
		`>任务模板<`,
		`>启用<`,
	} {
		if !strings.Contains(index, required) {
			t.Errorf("index.html is missing original schedule control %q", required)
		}
	}
	for _, forbidden := range []string{
		`id="task-schedule-execution"`,
		`id="import-legacy-task-schedules"`,
		`id="refresh-task-schedules"`,
		"执行方式",
	} {
		if strings.Contains(index, forbidden) {
			t.Errorf("index.html still exposes non-original schedule control %q", forbidden)
		}
	}

	schedules := readFile(t, filepath.Join(root, "frontend", "web", "workspace-schedules.js"))
	for _, required := range []string{
		"全部 (${taskSchedulePlans.length})",
		"运行中 (${runningCount})",
		"暂无运行中的任务",
		"请填写名称、分组、模板及起止时间",
		"停止当前执行并删除此定时任务？",
		"删除此定时任务？",
		"定时任务已删除",
		"setTimeout(refreshTaskSchedules, 5000)",
		"今日完成",
		"本时段已跳过",
		"异常",
		"未启用",
	} {
		if !strings.Contains(schedules, required) {
			t.Errorf("workspace-schedules.js is missing original schedule behavior %q", required)
		}
	}
}

func TestWindowArrangementUsesOriginalSelectedWindowIDs(t *testing.T) {
	root := architectureRoot(t)
	source := readFile(t, filepath.Join(root, "frontend", "web", "workspace-window-arrangement.js"))
	for _, required := range []string{
		"ids: loadedTaskAccountWindows().map(entry => Number(entry.window.id))",
		"['window-arrange-apply', 'box']",
		"['window-arrange-one-key', 'flexable']",
		"['window-arrange-diagonal', 'diagonal']",
	} {
		if !strings.Contains(source, required) {
			t.Errorf("window arrangement is missing original loaded-window payload %q", required)
		}
	}
	if strings.Contains(source, "已排列") {
		t.Error("window arrangement still shows a non-original success count")
	}
}
