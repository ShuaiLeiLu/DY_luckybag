package main

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func TestBitBrowserProbePaginationCookiesAndArrangement(t *testing.T) {
	var mu sync.Mutex
	var recorded []string
	var lastArrange map[string]any
	var lastFlex map[string]any

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("x-api-key") != "secret-token" {
			w.WriteHeader(http.StatusUnauthorized)
			_, _ = w.Write([]byte(`{"success":false,"msg":"invalid token"}`))
			return
		}
		var payload map[string]any
		_ = json.NewDecoder(r.Body).Decode(&payload)
		mu.Lock()
		recorded = append(recorded, r.URL.Path)
		mu.Unlock()
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/group/list":
			page := int(payload["page"].(float64))
			pageSize := int(payload["pageSize"].(float64))
			if pageSize == 1 {
				_, _ = w.Write([]byte(`{"success":true,"data":{"list":[{"id":"g1","groupName":"一组","browserCount":120}],"totalNum":1}}`))
				return
			}
			if page == 0 {
				_, _ = w.Write([]byte(`{"success":true,"data":{"list":[{"id":"g1","groupName":"一组","browserCount":120}],"totalNum":1}}`))
				return
			}
			_, _ = w.Write([]byte(`{"success":true,"data":{"list":[],"totalNum":1}}`))
		case "/browser/list":
			page := int(payload["page"].(float64))
			var list []map[string]any
			if page == 0 {
				for i := 1; i <= 100; i++ {
					list = append(list, map[string]any{
						"id": fmt.Sprintf("w-%03d", i), "seq": i, "name": fmt.Sprintf("号%d", i), "groupId": "g1", "groupName": "一组",
					})
				}
			} else if page == 1 {
				for i := 101; i <= 120; i++ {
					list = append(list, map[string]any{
						"id": fmt.Sprintf("w-%03d", i), "seq": i, "name": fmt.Sprintf("号%d", i), "groupId": "g1", "groupName": "一组",
					})
				}
			}
			_ = json.NewEncoder(w).Encode(map[string]any{"success": true, "data": map[string]any{"list": list, "totalNum": 120}})
		case "/browser/detail":
			switch payload["id"] {
			case "w-001":
				_, _ = w.Write([]byte(`{"success":true,"data":{"id":"w-001","cookie":"[{\"name\":\"sessionid\",\"value\":\"abc\"},{\"name\":\"ttwid\",\"value\":\"xyz\"}]"}}`))
			case "w-002":
				_, _ = w.Write([]byte(`{"success":true,"data":{"id":"w-002","cookie":[{"name":"sessionid","value":"def"}]}}`))
			case "w-003":
				_, _ = w.Write([]byte(`{"success":true,"data":{"id":"w-003","cookie":""}}`))
			default:
				_, _ = w.Write([]byte(`{"success":true,"data":{"id":"w-004","cookie":"not-json"}}`))
			}
		case "/browser/open":
			_, _ = w.Write([]byte(`{"success":true,"data":{"ws":"ws://127.0.0.1:49999/devtools/browser/test","http":"127.0.0.1:49999"}}`))
		case "/browser/close":
			_, _ = w.Write([]byte(`{"success":true,"data":{}}`))
		case "/windowbounds":
			mu.Lock()
			lastArrange = payload
			mu.Unlock()
			_, _ = w.Write([]byte(`{"success":true,"data":{}}`))
		case "/windowbounds/flexable":
			mu.Lock()
			lastFlex = payload
			mu.Unlock()
			_, _ = w.Write([]byte(`{"success":true,"data":{}}`))
		default:
			w.WriteHeader(http.StatusNotFound)
		}
	}))
	defer server.Close()

	parsed, err := url.Parse(server.URL)
	if err != nil {
		t.Fatal(err)
	}
	manager := newBitBrowserManager()
	ctx := context.Background()

	// Wrong token should fail cleanly.
	bad := manager.probe(ctx, bitBrowserConfig{Host: parsed.Hostname(), Port: parsed.Port(), Token: "wrong"})
	if bad.Available {
		t.Fatalf("probe with wrong token unexpectedly succeeded: %+v", bad)
	}

	// Valid token succeeds and caches baseUrl.
	ok := manager.probe(ctx, bitBrowserConfig{Host: parsed.Hostname(), Port: parsed.Port(), Token: "secret-token"})
	if !ok.Available || !ok.Configured || ok.BaseURL != server.URL {
		t.Fatalf("probe = %+v, want available at %s", ok, server.URL)
	}

	// Paginated group & 120-window fetch.
	groups, err := manager.listAllGroups(ctx)
	if err != nil || len(groups) != 1 || groups[0].ID != "g1" {
		t.Fatalf("listAllGroups = %+v, err = %v", groups, err)
	}
	windows, err := manager.listGroupWindows(ctx, "g1")
	if err != nil || len(windows) != 120 || windows[119].Seq != 120 {
		t.Fatalf("listGroupWindows len=%d, err=%v", len(windows), err)
	}

	// Cookie detail parsing (stringified array, raw array, empty, malformed).
	if ck, empty, badFmt, err := manager.windowDetailCookie(ctx, "w-001"); err != nil || empty || badFmt || ck != "sessionid=abc; ttwid=xyz" {
		t.Fatalf("w-001 cookie = %q empty=%v bad=%v err=%v", ck, empty, badFmt, err)
	}
	if ck, empty, badFmt, err := manager.windowDetailCookie(ctx, "w-002"); err != nil || empty || badFmt || ck != "sessionid=def" {
		t.Fatalf("w-002 cookie = %q empty=%v bad=%v err=%v", ck, empty, badFmt, err)
	}
	if _, empty, badFmt, err := manager.windowDetailCookie(ctx, "w-003"); err != nil || !empty || badFmt {
		t.Fatalf("w-003 want empty, got empty=%v bad=%v err=%v", empty, badFmt, err)
	}
	if _, empty, badFmt, err := manager.windowDetailCookie(ctx, "w-004"); err != nil || empty || !badFmt {
		t.Fatalf("w-004 want malformed, got empty=%v bad=%v err=%v", empty, badFmt, err)
	}

	// Open & close.
	ws, err := manager.openBrowser(ctx, "w-001", "https://www.douyin.com/user/self")
	if err != nil || ws != "ws://127.0.0.1:49999/devtools/browser/test" {
		t.Fatalf("openBrowser = %q, err = %v", ws, err)
	}
	if err := manager.closeBrowser(ctx, "w-001"); err != nil {
		t.Fatalf("closeBrowser err = %v", err)
	}

	// Arrangement: diagonal (800x600) + flexable (seqlist).
	arr := windowArrangement{x: 0, y: 0, width: 431, height: 378, columns: 5, spacingX: 5, spacingY: 5, offsetX: 20, offsetY: 20}
	if err := manager.arrangeWindows(ctx, "diagonal", arr, []string{"w-001", "w-002"}, []int{1, 2}); err != nil {
		t.Fatalf("arrangeWindows diagonal err = %v", err)
	}
	if lastArrange["type"] != "diagonal" || lastArrange["width"] != float64(800) || lastArrange["height"] != float64(600) {
		t.Fatalf("diagonal payload = %#v", lastArrange)
	}
	if err := manager.arrangeWindows(ctx, "flexable", arr, []string{"w-001", "w-002"}, []int{1, 2}); err != nil {
		t.Fatalf("arrangeWindows flexable err = %v", err)
	}
	seqs, _ := lastFlex["seqlist"].([]any)
	if len(seqs) != 2 || seqs[0] != float64(1) || seqs[1] != float64(2) {
		t.Fatalf("flexable payload = %#v", lastFlex)
	}
}

func TestBitBrowserConnectOverCDPAndClose(t *testing.T) {
	runtime := os.Getenv("ZHISUAN_TEST_PLAYWRIGHT_ROOT")
	if runtime == "" {
		t.Skip("set ZHISUAN_TEST_PLAYWRIGHT_ROOT to the packaged Playwright runtime")
	}
	driver, err := playwright.Run(&playwright.RunOptions{DriverDirectory: filepath.Join(runtime, "driver"), SkipInstallBrowsers: true})
	if err != nil {
		t.Fatalf("start playwright driver: %v", err)
	}
	t.Cleanup(func() { _ = driver.Stop() })

	// Launch a standalone Chromium with CDP remote debugging to simulate a BitBrowser window.
	userDataDir := t.TempDir()
	chromePath := filepath.Join(runtime, "browsers", "chromium-1228", "chrome-win64", "chrome.exe")
	cmd := exec.Command(chromePath,
		"--headless=new",
		"--remote-debugging-port=0",
		"--no-first-run",
		"--no-default-browser-check",
		"--user-data-dir="+userDataDir,
	)
	stderr, err := cmd.StderrPipe()
	if err != nil {
		t.Fatalf("stderr pipe: %v", err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatalf("start chromium for CDP test: %v", err)
	}
	defer func() {
		if cmd.Process != nil {
			_ = cmd.Process.Kill()
		}
		_ = cmd.Wait()
	}()

	wsPattern := regexp.MustCompile(`ws://127\.0\.0\.1:\d+/devtools/browser/[^\s]+`)
	wsCh := make(chan string, 1)
	go func() {
		buf := make([]byte, 4096)
		var acc strings.Builder
		for {
			n, readErr := stderr.Read(buf)
			if n > 0 {
				acc.Write(buf[:n])
				if match := wsPattern.FindString(acc.String()); match != "" {
					wsCh <- match
					return
				}
			}
			if readErr != nil {
				return
			}
		}
	}()

	var cdpWS string
	select {
	case cdpWS = <-wsCh:
	case <-time.After(10 * time.Second):
		t.Fatal("timed out waiting for Chromium CDP WebSocket URL")
	}

	var closeCount int
	var closeMu sync.Mutex
	mockBit := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/group/list":
			_, _ = w.Write([]byte(`{"success":true,"data":{"list":[],"totalNum":0}}`))
		case "/browser/open":
			_ = json.NewEncoder(w).Encode(map[string]any{"success": true, "data": map[string]any{"ws": cdpWS}})
		case "/browser/close":
			closeMu.Lock()
			closeCount++
			closeMu.Unlock()
			_, _ = w.Write([]byte(`{"success":true,"data":{}}`))
		case "/live-room":
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			_, _ = w.Write([]byte(`<!doctype html><html><head><title>BitBrowser CDP OK</title></head><body>hi</body></html>`))
		default:
			w.WriteHeader(http.StatusNotFound)
		}
	}))
	defer mockBit.Close()

	parsed, _ := url.Parse(mockBit.URL)
	manager := newBitBrowserManager()
	status := manager.probe(context.Background(), bitBrowserConfig{Host: parsed.Hostname(), Port: parsed.Port()})
	if !status.Available {
		t.Fatalf("mock BitBrowser probe failed: %+v", status)
	}

	browsers := &workspaceBrowsers{driver: driver, bitAPI: manager}
	dir := bitBrowserDirectory("bit-real-cdp-1")
	var gotTitle string
	err = browsers.open(dir, false, func() error { return nil }, func(page playwright.Page) error {
		if _, err := page.Goto(mockBit.URL+"/live-room", playwright.PageGotoOptions{WaitUntil: playwright.WaitUntilStateLoad}); err != nil {
			return err
		}
		var titleErr error
		gotTitle, titleErr = page.Title()
		return titleErr
	})
	if err != nil {
		t.Fatalf("browsers.open via BitBrowser CDP failed: %v", err)
	}
	if gotTitle != "BitBrowser CDP OK" {
		t.Fatalf("CDP page title = %q, want BitBrowser CDP OK", gotTitle)
	}

	if err := browsers.close(dir, func() error { return nil }); err != nil {
		t.Fatalf("browsers.close via BitBrowser CDP failed: %v", err)
	}
	closeMu.Lock()
	closed := closeCount
	closeMu.Unlock()
	if closed != 1 {
		t.Fatalf("BitBrowser /browser/close called %d times, want 1", closed)
	}
}

func TestBitBrowserTagsDryRunAndPureHTTPInventory(t *testing.T) {
	var createdTagName, createdTagColor string
	var boundBrowserID string
	var boundAddTagIDs []string
	var deletedIDs []string

	mockBit := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var payload map[string]any
		_ = json.NewDecoder(r.Body).Decode(&payload)
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/group/list":
			_, _ = w.Write([]byte(`{"success":true,"data":{"list":[],"totalNum":0}}`))
		case "/browserTag/list":
			if createdTagName == "" {
				_, _ = w.Write([]byte(`{"success":true,"data":[{"id":"t-existing","tagName":"其他标签","tagColor":"#112233"}]}`))
			} else {
				_, _ = w.Write([]byte(fmt.Sprintf(`{"success":true,"data":[{"id":"t-existing","tagName":"其他标签","tagColor":"#112233"},{"id":"t-created","tagName":%q,"tagColor":%q}]}`, createdTagName, createdTagColor)))
			}
		case "/browserTag/create":
			createdTagName, _ = payload["tagName"].(string)
			createdTagColor, _ = payload["tagColor"].(string)
			_, _ = w.Write([]byte(`{"success":true,"data":{"id":"t-created"}}`))
		case "/browserTag/updateRelation":
			boundBrowserID, _ = payload["browserId"].(string)
			for _, v := range payload["addTagIds"].([]any) {
				boundAddTagIDs = append(boundAddTagIDs, v.(string))
			}
			_, _ = w.Write([]byte(`{"success":true,"data":{}}`))
		case "/browserTag/delete":
			for _, v := range payload["ids"].([]any) {
				deletedIDs = append(deletedIDs, v.(string))
			}
			_, _ = w.Write([]byte(`{"success":true,"data":{}}`))
		case "/webcast/wallet/info/":
			if r.Header.Get("Cookie") != "sessionid=abc" {
				w.WriteHeader(http.StatusUnauthorized)
				return
			}
			_, _ = w.Write([]byte(`{"status_code":0,"data":{"diamond":88}}`))
		case "/webcast/props/mine/":
			if r.Header.Get("Cookie") != "sessionid=abc" {
				w.WriteHeader(http.StatusUnauthorized)
				return
			}
			_, _ = w.Write([]byte(`{"status_code":0,"data":{"prop_lists":[{"prop_id":1,"name":"小心心","count":5,"gift":{"id":10,"name":"小心心","diamond_count":1}}]}}`))
		default:
			w.WriteHeader(http.StatusNotFound)
		}
	}))
	defer mockBit.Close()

	parsed, _ := url.Parse(mockBit.URL)
	manager := newBitBrowserManager()
	ctx := context.Background()

	// Dry-run probe must NOT mutate the live saved endpoint.
	dry := manager.probeDryRun(ctx, bitBrowserConfig{Host: parsed.Hostname(), Port: parsed.Port()})
	if !dry.Available {
		t.Fatalf("dry-run probe failed: %+v", dry)
	}
	if _, _, active := manager.endpoint(); active {
		t.Fatal("probeDryRun unexpectedly mutated live endpoint")
	}

	// Real probe activates the endpoint.
	if st := manager.probe(ctx, bitBrowserConfig{Host: parsed.Hostname(), Port: parsed.Port()}); !st.Available {
		t.Fatalf("real probe failed: %+v", st)
	}

	// Tag exception window creates #E60E0E tag and binds to browserId.
	if err := manager.tagExceptionWindow(ctx, "bit-win-9", "missingLottery"); err != nil {
		t.Fatalf("tagExceptionWindow err = %v", err)
	}
	if createdTagName != "看不到福袋" || createdTagColor != "#E60E0E" || boundBrowserID != "bit-win-9" || len(boundAddTagIDs) != 1 || boundAddTagIDs[0] != "t-created" {
		t.Fatalf("unexpected tag state: name=%q color=%q win=%q add=%v", createdTagName, createdTagColor, boundBrowserID, boundAddTagIDs)
	}

	// Clear all exception tags deletes only exception tags, leaving user tags untouched.
	removed, err := manager.clearAllExceptionTags(ctx)
	if err != nil || removed != 1 || len(deletedIDs) != 1 || deletedIDs[0] != "t-created" {
		t.Fatalf("clearAllExceptionTags removed=%d ids=%v err=%v", removed, deletedIDs, err)
	}

	// Pure-HTTP wallet & backpack query (zero browser opened).
	balance, err := readWalletBalanceHTTP(ctx, "sessionid=abc", mockBit.URL+"/webcast/wallet/info/", true)
	if err != nil || balance != "88" {
		t.Fatalf("readWalletBalanceHTTP = %q, err = %v", balance, err)
	}
	gifts, err := readBackpackGiftsHTTP(ctx, "sessionid=abc", mockBit.URL+"/webcast/props/mine/")
	if err != nil || len(gifts) != 1 || gifts[0].Name != "小心心" || gifts[0].Count != "5" {
		t.Fatalf("readBackpackGiftsHTTP = %+v, err = %v", gifts, err)
	}
}
