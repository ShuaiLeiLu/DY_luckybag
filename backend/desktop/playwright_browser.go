package main

import (
	"context"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const workspacePlaywrightVersion = "1.61.1"

var chromiumBackgroundArgs = []string{
	"--disable-background-timer-throttling",
	"--disable-backgrounding-occluded-windows",
	"--disable-renderer-backgrounding",
}

var errPlaywrightNotReady = errors.New("Playwright Chromium is not ready")
var errPlaywrightPage = errors.New("Playwright page navigation failed")
var errBrowserSessionChanged = errors.New("local browser session changed")
var errBrowserFocus = errors.New("browser focus failed")

var retryableTaskBrowserStart = regexp.MustCompile(`(?i)timeout|timed out|econnrefused|econnreset|socket hang up|websocket|err_timed_out`)

func openTaskBrowserWithRetry(check func() error, open func() error, wait func(time.Duration) bool) error {
	for attempt := 1; ; attempt++ {
		if err := check(); err != nil {
			return err
		}
		err := open()
		if err == nil || attempt == 3 || errors.Is(err, errPlaywrightNotReady) ||
			!retryableTaskBrowserStart.MatchString(err.Error()) {
			return err
		}
		if !wait(time.Duration(attempt) * 10 * time.Second) {
			return context.Canceled
		}
	}
}

type browserFocusError struct{ cause error }

func (failure *browserFocusError) Error() string { return failure.cause.Error() }
func (failure *browserFocusError) Unwrap() error { return failure.cause }
func (failure *browserFocusError) Is(target error) bool {
	return target == errBrowserFocus
}

func browserFocusFailure(err error) error {
	if err == nil {
		return nil
	}
	return &browserFocusError{cause: err}
}

type browserFocusPage interface {
	BringToFront() error
}

func focusBrowserPage(page browserFocusPage, required bool) error {
	err := page.BringToFront()
	if required {
		return browserFocusFailure(err)
	}
	return nil
}

type managedBrowser struct {
	cdpBrowser     playwright.Browser
	context        playwright.BrowserContext
	bitBrowserID   string
	bitAPI         *bitBrowserManager
	closed         atomic.Bool
	taskPage       playwright.Page
	collectionPage playwright.Page
}

type browserProfile struct {
	mu      sync.Mutex
	browser *managedBrowser
}

type workspaceBrowsers struct {
	// Operations hold a read lock so shutdown can wait before stopping the driver.
	lifetime sync.RWMutex
	stopped  bool
	// The index and driver initialization are shared by otherwise independent profiles.
	mu                  sync.Mutex
	driver              *playwright.Playwright
	bitAPI              *bitBrowserManager
	bitWindows          map[int64]bitBrowserWindowMeta
	profiles            map[string]*browserProfile
	accountWindowIDs    map[string]int64
	windowArrangement   windowArrangement
	arrangementTimer    *time.Timer
	arrangementRevision uint64
	arrangementMu       sync.Mutex
}

func localBrowserHome() (string, error) {
	cache, err := os.UserCacheDir()
	if err != nil || !filepath.IsAbs(cache) {
		return "", errors.New("local application data directory is unavailable")
	}
	return filepath.Join(cache, "ZhisuanLocal"), nil
}

func (browsers *workspaceBrowsers) startDriverOnly() error {
	if browsers.driver != nil {
		return nil
	}
	home, err := localBrowserHome()
	if err != nil {
		return err
	}
	runtimeDirectory := filepath.Join(home, "PlaywrightRuntime", workspacePlaywrightVersion)
	driverDirectory := filepath.Join(runtimeDirectory, "driver")
	browserDirectory := filepath.Join(runtimeDirectory, "browsers")
	if err := os.Setenv("PLAYWRIGHT_BROWSERS_PATH", browserDirectory); err != nil {
		return err
	}
	for _, name := range []string{"PLAYWRIGHT_CLI_PATH", "PLAYWRIGHT_NODEJS_PATH"} {
		if err := os.Unsetenv(name); err != nil {
			return err
		}
	}
	driver, err := playwright.Run(&playwright.RunOptions{DriverDirectory: driverDirectory, SkipInstallBrowsers: true})
	if err != nil {
		return fmt.Errorf("%w: %v", errPlaywrightNotReady, err)
	}
	browsers.driver = driver
	return nil
}

func (browsers *workspaceBrowsers) start() error {
	if browsers.driver != nil {
		return nil
	}
	if err := browsers.startDriverOnly(); err != nil {
		return err
	}
	home, err := localBrowserHome()
	if err != nil {
		return err
	}
	browserDirectory := filepath.Join(home, "PlaywrightRuntime", workspacePlaywrightVersion, "browsers")
	executable := browsers.driver.Chromium.ExecutablePath()
	relative, relativeErr := filepath.Rel(browserDirectory, executable)
	entry, statErr := os.Stat(executable)
	if relativeErr != nil || !filepath.IsLocal(relative) || relative == "." ||
		!strings.HasPrefix(filepath.Base(filepath.Dir(filepath.Dir(executable))), "chromium-") ||
		statErr != nil || !entry.Mode().IsRegular() {
		_ = browsers.driver.Stop()
		browsers.driver = nil
		return errPlaywrightNotReady
	}
	return nil
}

func (browsers *workspaceBrowsers) checkRuntime(check func() error) error {
	browsers.lifetime.RLock()
	defer browsers.lifetime.RUnlock()
	if browsers.stopped {
		return errBrowserSessionChanged
	}
	if err := check(); err != nil {
		return err
	}
	browsers.mu.Lock()
	err := browsers.start()
	driver := browsers.driver
	browsers.mu.Unlock()
	if err != nil {
		return err
	}
	if err := check(); err != nil {
		return err
	}
	browser, err := driver.Chromium.Launch(playwright.BrowserTypeLaunchOptions{
		ExecutablePath: playwright.String(driver.Chromium.ExecutablePath()),
		Headless:       playwright.Bool(true),
		Timeout:        playwright.Float(2500),
	})
	if err != nil {
		return err
	}
	if err := browser.Close(); err != nil {
		return err
	}
	return check()
}

func (browsers *workspaceBrowsers) useProfile(directory string, create bool, check func() error, action func(*browserProfile) error) error {
	browsers.lifetime.RLock()
	defer browsers.lifetime.RUnlock()
	if browsers.stopped {
		return errBrowserSessionChanged
	}
	browsers.mu.Lock()
	profile := browsers.profiles[directory]
	if profile == nil && create {
		if browsers.profiles == nil {
			browsers.profiles = make(map[string]*browserProfile)
		}
		profile = &browserProfile{}
		browsers.profiles[directory] = profile
	}
	browsers.mu.Unlock()
	if profile != nil {
		profile.mu.Lock()
		defer profile.mu.Unlock()
	}
	if err := check(); err != nil {
		return err
	}
	if profile == nil {
		return nil
	}
	return action(profile)
}

func (browsers *workspaceBrowsers) open(directory string, newTab bool, check func() error, navigate func(playwright.Page) error) error {
	return browsers.openPage(directory, newTab, check, func(_ *managedBrowser, page playwright.Page) error {
		return navigate(page)
	})
}

func (browsers *workspaceBrowsers) openPage(directory string, newTab bool, check func() error, navigate func(*managedBrowser, playwright.Page) error) error {
	return browsers.useProfile(directory, true, check, func(profile *browserProfile) error {
		browser, reused, err := browsers.browserForProfile(directory, profile, check)
		if err != nil {
			return err
		}
		pages := browser.context.Pages()
		if len(pages) != 0 && reused && !newTab {
			return focusBrowserPage(pages[0], true)
		}
		var page playwright.Page
		if len(pages) != 0 && !reused {
			page = pages[0]
		} else {
			page, err = browser.context.NewPage()
			if err != nil {
				return err
			}
		}
		return navigate(browser, page)
	})
}

func openBrowserPage(page playwright.Page, destination string) error {
	return navigatePlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateCommit,
		Timeout:   playwright.Float(8_000),
	})
}

func loadBackgroundBrowserPage(page playwright.Page, destination string) error {
	return loadPlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateCommit,
		Timeout:   playwright.Float(8_000),
	})
}

func openAccountBrowserPage(page playwright.Page, destination string) error {
	if err := loadPlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateCommit,
		Timeout:   playwright.Float(8_000),
	}); err != nil {
		return err
	}
	return focusBrowserPage(page, true)
}

func (browsers *workspaceBrowsers) browserForProfile(directory string, profile *browserProfile, check func() error) (*managedBrowser, bool, error) {
	if browser := profile.browser; browser != nil && !browser.closed.Load() {
		return browser, true, nil
	}
	bitID, isBit := parseBitBrowserDirectory(directory)
	browsers.mu.Lock()
	var err error
	if isBit {
		err = browsers.startDriverOnly()
	} else {
		err = browsers.start()
	}
	driver := browsers.driver
	bitAPI := browsers.bitAPI
	browsers.mu.Unlock()
	if err != nil {
		return nil, false, err
	}
	if err := check(); err != nil {
		return nil, false, err
	}
	if isBit {
		if bitAPI == nil {
			return nil, false, errBitBrowserUnavailable
		}
		endpoint, err := bitAPI.openBrowser(context.Background(), bitID, "")
		if err != nil {
			return nil, false, err
		}
		if err := check(); err != nil {
			_ = bitAPI.closeBrowser(context.Background(), bitID)
			return nil, false, err
		}
		cdpBrowser, err := driver.Chromium.ConnectOverCDP(endpoint, playwright.BrowserTypeConnectOverCDPOptions{
			Timeout: playwright.Float(15_000),
		})
		if err != nil {
			_ = bitAPI.closeBrowser(context.Background(), bitID)
			return nil, false, fmt.Errorf("%w: %v", errBitBrowserOpenFailed, err)
		}
		var browserContext playwright.BrowserContext
		if contexts := cdpBrowser.Contexts(); len(contexts) > 0 {
			browserContext = contexts[0]
		} else {
			browserContext, err = cdpBrowser.NewContext()
			if err != nil {
				_ = cdpBrowser.Close()
				_ = bitAPI.closeBrowser(context.Background(), bitID)
				return nil, false, err
			}
		}
		browser := &managedBrowser{
			cdpBrowser:   cdpBrowser,
			context:      browserContext,
			bitBrowserID: bitID,
			bitAPI:       bitAPI,
		}
		onDisconnect := func() {
			if browser.closed.Swap(true) {
				return
			}
			browsers.accountWindowChanged(directory)
		}
		cdpBrowser.OnDisconnected(func(playwright.Browser) { onDisconnect() })
		browserContext.OnClose(func(playwright.BrowserContext) { onDisconnect() })
		profile.browser = browser
		if err := check(); err != nil {
			_ = profile.closeBrowser()
			return nil, false, err
		}
		browsers.accountWindowChanged(directory)
		return browser, false, nil
	}
	if err := os.MkdirAll(directory, 0700); err != nil {
		return nil, false, err
	}
	entry, err := os.Lstat(directory)
	if err != nil {
		return nil, false, err
	}
	if !entry.IsDir() || entry.Mode()&(fs.ModeSymlink|fs.ModeIrregular) != 0 {
		return nil, false, errors.New("Playwright profile directory must be a regular directory")
	}
	context, err := driver.Chromium.LaunchPersistentContext(directory, playwright.BrowserTypeLaunchPersistentContextOptions{
		Headless: playwright.Bool(false),
		Args:     chromiumBackgroundArgs,
		Timeout:  playwright.Float(15_000),
	})
	if err != nil {
		return nil, false, err
	}
	browser := &managedBrowser{context: context}
	context.OnClose(func(playwright.BrowserContext) {
		browser.closed.Store(true)
		browsers.accountWindowChanged(directory)
	})
	profile.browser = browser
	if err := check(); err != nil {
		_ = profile.closeBrowser()
		return nil, false, err
	}
	browsers.accountWindowChanged(directory)
	return browser, false, nil
}

var errRoomAssignmentExpired = errors.New("room assignment has expired")

func (browsers *workspaceBrowsers) navigateTaskRoom(ctx context.Context, directory string, assignment taskRoomAssignment, check func() error) (roomActivityPanel, error) {
	var panel roomActivityPanel
	expires := time.Unix(assignment.Room.EndTime, 0)
	err := browsers.useProfile(directory, true, check, func(profile *browserProfile) error {
		if !time.Now().Before(expires) {
			return errRoomAssignmentExpired
		}
		browser, reused, err := browsers.browserForProfile(directory, profile, check)
		if err != nil {
			return err
		}
		panel, err = browser.navigateTaskRoom(ctx, assignment, expires, reused)
		return err
	})
	return panel, err
}

func (browser *managedBrowser) navigateTaskRoom(ctx context.Context, assignment taskRoomAssignment, expires time.Time, reused bool) (roomActivityPanel, error) {
	room := assignment.Room
	destination := liveHome + room.WebRID
	kind, detailPath := "lottery", lotteryDetailsPath
	findSeconds := assignment.LotteryFindTimeoutSeconds
	if room.RedBagID != "" {
		kind, detailPath = "redBag", redBagDetailsPath
		findSeconds = assignment.RedBagFindTimeoutSeconds
	}
	panel := roomActivityPanel{Kind: kind}
	if browser.taskPage == nil || browser.taskPage.IsClosed() {
		pages := browser.context.Pages()
		if !reused && len(pages) != 0 && pages[0].URL() == "about:blank" {
			browser.taskPage = pages[0]
		} else {
			page, err := browser.context.NewPage()
			if err != nil {
				return panel, err
			}
			browser.taskPage = page
		}
	}
	remaining := time.Until(expires)
	if remaining <= 0 {
		return panel, errRoomAssignmentExpired
	}
	timeoutSeconds := assignment.RoomLoadTimeoutSeconds
	if timeoutSeconds <= 0 {
		timeoutSeconds = 30
	}
	var observation *lotteryRoomObservation
	started := time.Now().Unix()
	if liveRoomID.MatchString(room.RoomID) {
		observation = observeRoomActivity(browser.taskPage, room.RoomID, detailPath)
		defer browser.taskPage.RemoveListener("requestfinished", observation.onFinished)
	}
	if err := navigatePlaywrightPage(browser.taskPage, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateLoad,
		Timeout:   playwright.Float(max(1, min(float64(timeoutSeconds), remaining.Seconds())*1000)),
	}); err != nil {
		if errors.Is(err, errPlaywrightPage) && !browser.closed.Load() {
			failed := browser.taskPage
			if replacement, replaceErr := browser.context.NewPage(); replaceErr == nil {
				browser.taskPage = replacement
				if !failed.IsClosed() {
					_ = failed.Close()
				}
			}
		}
		if !time.Now().Before(expires) {
			return panel, errRoomAssignmentExpired
		}
		return panel, err
	}
	panel.Status = openTaskActivityPanel(ctx, browser.taskPage, destination, kind, expires, findSeconds)
	if panel.Status != "visible" {
		return panel, nil
	}
	panel = readOpenRoomActivityPanel(browser.taskPage, kind, expires)
	if reason := roomUnavailableReason(browser.taskPage, destination, expires); reason != "" {
		return roomActivityPanel{Kind: kind, Status: reason}, nil
	}
	if panel.Status != "visible" && panel.Status != "commentRequired" {
		return panel, nil
	}
	if observation == nil {
		return roomActivityPanel{Kind: kind, Status: "activityUnconfirmed"}, nil
	}
	request := observation.latestRequest()
	if kind == "redBag" {
		if matched, _ := matchBrowserRedBag(browserRedBagRows(request), room.RedBagID, room.EndTime, started); matched {
			panel.ActivityID = room.RedBagID
		}
	} else if details := readBrowserLottery(request); details != nil {
		panel.ActivityID = details.ID
		if details.ID != room.LotteryID || details.DrawTime != room.EndTime {
			panel.Status = "activityChanged"
		} else {
			participation := browser.taskPage.Locator(lotteryPanelSelector).Locator(`xpath=.//div[text()="已参与"]`)
			panel.Participated, _ = participation.IsVisible()
		}
	}
	if reason := roomUnavailableReason(browser.taskPage, destination, expires); reason != "" {
		return roomActivityPanel{Kind: kind, Status: reason}, nil
	}
	if panel.ActivityID == "" || observation.latestRequest() != request {
		panel = roomActivityPanel{Kind: kind, Status: "activityUnconfirmed"}
	}
	return panel, nil
}

type roomHTTPError int

func (status roomHTTPError) Error() string {
	return fmt.Sprintf("live room returned HTTP %d", int(status))
}

func navigatePlaywrightPage(page playwright.Page, destination string, options playwright.PageGotoOptions) error {
	if err := loadPlaywrightPage(page, destination, options); err != nil {
		return err
	}
	return focusBrowserPage(page, false)
}

func loadPlaywrightPage(page playwright.Page, destination string, options playwright.PageGotoOptions) error {
	response, err := page.Goto(destination, options)
	if err != nil {
		return fmt.Errorf("%w: %w", errPlaywrightPage, err)
	}
	if response != nil && response.Status() >= 400 {
		return roomHTTPError(response.Status())
	}
	return nil
}

func (profile *browserProfile) closeBrowser() error {
	browser := profile.browser
	profile.browser = nil
	if browser == nil {
		return nil
	}
	if browser.bitBrowserID != "" {
		wasClosed := browser.closed.Swap(true)
		if browser.cdpBrowser != nil {
			_ = browser.cdpBrowser.Close()
		}
		if browser.bitAPI != nil {
			if err := browser.bitAPI.closeBrowser(context.Background(), browser.bitBrowserID); err != nil && !wasClosed {
				return err
			}
		}
		return nil
	}
	if !browser.closed.Load() {
		if err := browser.context.Close(); err != nil && !browser.closed.Load() {
			return err
		}
	}
	return nil
}

func (browsers *workspaceBrowsers) close(directory string, check func() error) error {
	closedViaProfile := false
	err := browsers.useProfile(directory, false, check, func(profile *browserProfile) error {
		closedViaProfile = profile.browser != nil
		return profile.closeBrowser()
	})
	if err != nil {
		return err
	}
	if !closedViaProfile {
		if bitID, isBit := parseBitBrowserDirectory(directory); isBit {
			browsers.mu.Lock()
			bitAPI := browsers.bitAPI
			browsers.mu.Unlock()
			if bitAPI != nil {
				if _, _, ok := bitAPI.endpoint(); ok {
					return bitAPI.closeBrowser(context.Background(), bitID)
				}
			}
		}
	}
	return nil
}

func (browsers *workspaceBrowsers) closeTaskBrowser(directory string, page playwright.Page, check func() error) error {
	return browsers.useProfile(directory, false, check, func(profile *browserProfile) error {
		browser := profile.browser
		if browser == nil || (page != nil && browser.context != page.Context()) {
			return nil
		}
		if browser.collectionPage != nil && !browser.collectionPage.IsClosed() {
			// The collector still needs the account context when the task releases its tab.
			if page == nil || page.IsClosed() || page == browser.collectionPage {
				return nil
			}
			return page.Close()
		}
		return profile.closeBrowser()
	})
}

func (browsers *workspaceBrowsers) stop() {
	browsers.lifetime.Lock()
	defer browsers.lifetime.Unlock()
	browsers.stopped = true
	browsers.setWindowArrangement(windowArrangement{}, true)
	for _, profile := range browsers.profiles {
		_ = profile.closeBrowser()
	}
	if browsers.driver != nil {
		_ = browsers.driver.Stop()
	}
	browsers.profiles, browsers.driver = nil, nil
}
