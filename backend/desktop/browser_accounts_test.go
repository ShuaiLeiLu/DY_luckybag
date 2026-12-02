package main

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"
)

func TestBrowserRuntimeProbeUsesPackagedChromiumWithoutProfiles(t *testing.T) {
	runtime := os.Getenv("ZHISUAN_TEST_PLAYWRIGHT_ROOT")
	if runtime == "" {
		t.Skip("set ZHISUAN_TEST_PLAYWRIGHT_ROOT to the packaged Playwright runtime")
	}
	parent, err := localBrowserHome()
	if err != nil || !strings.EqualFold(filepath.Clean(runtime), filepath.Join(parent, "PlaywrightRuntime", workspacePlaywrightVersion)) {
		t.Skip("probe requires the installed workspace runtime")
	}
	for _, name := range []string{"PLAYWRIGHT_BROWSERS_PATH", "PLAYWRIGHT_CLI_PATH", "PLAYWRIGHT_NODEJS_PATH"} {
		t.Setenv(name, os.Getenv(name))
	}
	var browsers workspaceBrowsers
	t.Cleanup(browsers.stop)
	check := func() error { return nil }
	for range 2 {
		if err := browsers.checkRuntime(check); err != nil {
			t.Fatal(err)
		}
	}
	if len(browsers.profiles) != 0 || len(browsers.accountWindowIDs) != 0 {
		t.Fatal("a runtime probe registered an account browser")
	}
	browsers.stop()
	if err := browsers.checkRuntime(check); !errors.Is(err, errBrowserSessionChanged) {
		t.Fatalf("probe after shutdown = %v", err)
	}
}

func TestTaskBrowserStartupRetry(t *testing.T) {
	retryable := errors.New("connect ECONNREFUSED")
	fatal := errors.New("browser profile directory must be a regular directory")
	for _, test := range []struct {
		name     string
		failures []error
		cancel   bool
		want     error
		delays   []time.Duration
	}{
		{"recovers", []error{retryable, nil}, false, nil, []time.Duration{10 * time.Second}},
		{"exhausted", []error{retryable, retryable, retryable}, false, retryable, []time.Duration{10 * time.Second, 20 * time.Second}},
		{"nonretryable", []error{fatal}, false, fatal, nil},
		{"canceled during wait", []error{retryable}, true, context.Canceled, []time.Duration{10 * time.Second}},
	} {
		t.Run(test.name, func(t *testing.T) {
			var delays []time.Duration
			attempts := 0
			got := openTaskBrowserWithRetry(func() error { return nil }, func() error {
				if attempts == len(test.failures) {
					t.Fatal("unexpected browser open")
				}
				err := test.failures[attempts]
				attempts++
				return err
			}, func(delay time.Duration) bool {
				delays = append(delays, delay)
				return !test.cancel
			})
			if !errors.Is(got, test.want) || attempts != len(test.failures) || !slices.Equal(delays, test.delays) {
				t.Fatalf("got %v, %d attempts, delays %v", got, attempts, delays)
			}
		})
	}
}

func accountBrowserResponseData(t *testing.T, response apiResponse) map[string]any {
	t.Helper()
	var data map[string]any
	if err := json.Unmarshal(response.Data, &data); err != nil {
		t.Fatalf("invalid account browser response data %q: %v", response.Data, err)
	}
	return data
}

func TestAccountBrowserOpenResponseContract(t *testing.T) {
	response := accountBrowserOpenResponse(nil)
	data := accountBrowserResponseData(t, response)
	if response.Code != 200 || data["success"] != true || data["focused"] != true {
		t.Fatalf("successful open response = %#v, %#v", response, data)
	}

	focus := browserFocusFailure(errors.New("前台拒绝"))
	if !errors.Is(focus, errBrowserFocus) {
		t.Fatal("focus failure did not retain the focus sentinel")
	}
	response = accountBrowserOpenResponse(focus)
	data = accountBrowserResponseData(t, response)
	if response.Code != 200 || data["success"] != true || data["focused"] != false || data["focusError"] != "前台拒绝" {
		t.Fatalf("focus failure response = %#v, %#v", response, data)
	}
}

func TestAccountBrowserOpenResponseKeepsOpenErrors(t *testing.T) {
	for _, test := range []struct {
		name string
		err  error
		code int
	}{
		{"session changed", errBrowserSessionChanged, 409},
		{"page navigation", errPlaywrightPage, 502},
		{"playwright missing", errPlaywrightNotReady, 503},
		{"browser focus outside account open", browserFocusFailure(errors.New("denied")), 502},
		{"unknown", errors.New("boom"), 500},
	} {
		t.Run(test.name, func(t *testing.T) {
			response := browserOpenResponse(test.err)
			if response.Code != test.code {
				t.Fatalf("code = %d, want %d (%s)", response.Code, test.code, response.Message)
			}
			if response.Data != nil {
				t.Fatalf("error response unexpectedly carried data: %s", response.Data)
			}
		})
	}
}

type browserFocusFixture struct{ err error }

func (fixture browserFocusFixture) BringToFront() error { return fixture.err }

func TestBrowserFocusIsRequiredOnlyForAccountOpen(t *testing.T) {
	denied := errors.New("前台拒绝")
	if err := focusBrowserPage(browserFocusFixture{err: denied}, false); err != nil {
		t.Fatalf("best-effort focus failed the page navigation: %v", err)
	}
	if err := focusBrowserPage(browserFocusFixture{}, false); err != nil {
		t.Fatalf("successful best-effort focus returned an error: %v", err)
	}
	if err := focusBrowserPage(browserFocusFixture{err: denied}, true); !errors.Is(err, errBrowserFocus) {
		t.Fatalf("required focus error = %v, want %v", err, errBrowserFocus)
	}
	if err := focusBrowserPage(browserFocusFixture{}, true); err != nil {
		t.Fatalf("successful required focus returned an error: %v", err)
	}
}

func TestBrowserRoomURL(t *testing.T) {
	for _, test := range []struct {
		input string
		want  string
		ok    bool
	}{
		{"https://live.douyin.com/123456", "https://live.douyin.com/123456", true},
		{"http://live.douyin.com/123456?from=backpack", "http://live.douyin.com/123456?from=backpack", true},
		{" https://www.douyin.com/user/self ", "https://www.douyin.com/user/self", true},
		{"https://user:pass@live.douyin.com/123456", "https://user:pass@live.douyin.com/123456", true},
		{"http://", "http://", true},
		{"", "", false},
		{"live.douyin.com/123456", "", false},
		{"ftp://live.douyin.com/123456", "", false},
	} {
		got, ok := browserRoomURL(test.input)
		if got != test.want || ok != test.ok {
			t.Fatalf("browserRoomURL(%q) = %q, %v; want %q, %v", test.input, got, ok, test.want, test.ok)
		}
	}
}
