package main

import (
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func TestFrontendLoadsWithoutErrors(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	context, err := chromium.NewContext(playwright.BrowserNewContextOptions{ServiceWorkers: playwright.ServiceWorkerPolicyBlock})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = context.Close() })
	page, err := context.NewPage()
	if err != nil {
		t.Fatal(err)
	}

	var browserErrors []string
	page.OnPageError(func(err error) { browserErrors = append(browserErrors, "pageerror: "+err.Error()) })
	page.OnConsole(func(message playwright.ConsoleMessage) {
		if message.Type() == "error" {
			browserErrors = append(browserErrors, "console: "+message.Text())
		}
	})
	if err := page.AddInitScript(playwright.Script{Content: playwright.String(frontendSmokeBridge)}); err != nil {
		t.Fatal(err)
	}

	web := filepath.Join("..", "..", "frontend", "web")
	if err := page.Route("**/*", func(route playwright.Route) {
		requestURL, err := url.Parse(route.Request().URL())
		if err != nil || requestURL.Host != "zhisuan.test" {
			_ = route.Abort()
			return
		}
		name := strings.TrimPrefix(requestURL.Path, "/")
		if name == "" {
			name = "index.html"
		}
		filename := filepath.Join(web, filepath.FromSlash(name))
		relative, err := filepath.Rel(web, filename)
		if err != nil || strings.HasPrefix(relative, "..") {
			_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(404), Body: "not found"})
			return
		}
		if _, err := os.Stat(filename); err != nil {
			_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(404), Body: "not found"})
			return
		}
		_ = route.Fulfill(playwright.RouteFulfillOptions{Path: playwright.String(filename)})
	}); err != nil {
		t.Fatal(err)
	}

	if _, err := page.Goto("http://zhisuan.test/index.html", playwright.PageGotoOptions{WaitUntil: playwright.WaitUntilStateLoad}); err != nil {
		t.Fatal(err)
	}
	if err := page.WaitForLoadState(); err != nil {
		t.Fatal(err)
	}
	if _, err := page.WaitForFunction("() => typeof renderTaskAccounts === 'function'", nil); err != nil {
		t.Fatal(err)
	}
	time.Sleep(100 * time.Millisecond)

	if _, err := page.Evaluate(`() => {
		get('auth-tab-register').click();
		get('username').value = 'LocalQA01';
		get('password').value = 'test-password';
		get('auth-form').requestSubmit();
	}`); err != nil {
		t.Fatal(err)
	}
	if _, err := page.WaitForFunction(`() => window.smokeRegistration?.userName === 'LocalQA01' &&
		window.smokeRegistration.inviteCode === '' && get('auth-submit').textContent === '立即登录'`, nil,
		playwright.PageWaitForFunctionOptions{Timeout: playwright.Float(5000)}); err != nil {
		t.Fatalf("registration without an invitation code did not return to login: %v", err)
	}

	value, err := page.Evaluate(`async () => {
		authenticated = true;
		resetHistory();
		await loadHistory({ kind: 'daily', page: 1, pageSize: 20 });
		syncHistoryModePills();
		editTaskSchedule();
		renderTaskSchedules([{
			id: 1, name: '测试计划', groupIds: [], browserGroupNames: [], templateName: '测试模板',
			startTime: '09:00', endTime: '10:00', enabled: true, state: 'waiting',
			taskIds: [], taskGroups: [], liveWindowCount: 0,
		}]);
		await refreshTaskSchedules();
		await refreshScheduleBrowserGroups();
		resetCollectionView();
		await loadBoardCollectionSnapshot();
		resetSettingsView();
		await ensureDiagnosticsLoaded();
		const settingsInitial = JSON.stringify(window.currentDiagnosticsSettings());
		const retryControl = get('retry-on-start-browser-error');
		const retryDefault = retryControl.checked;
		retryControl.checked = true;
		retryControl.dispatchEvent(new Event('change'));
		const idleClose = get('close-browser-when-no-match');
		const idleCloseDefault = idleClose.checked;
		idleClose.checked = true;
		idleClose.dispatchEvent(new Event('change'));
		const currentDiag = window.currentDiagnosticsSettings();
		return {
			title: document.title,
			config: typeof templateFilterDefaults,
			workspace: typeof renderTaskAccounts,
			collection: typeof resetCollectionView,
			settings: typeof resetSettingsView,
			reports: typeof loadHistory,
			schedules: typeof editTaskSchedule,
			noBrowserAccountsView: get('browser-accounts') === null,
			noReportsView: get('reports') === null,
			noStorageView: get('storage') === null,
			noProbeOnlyCheckbox: get('backpack-clean-probe-only') === null,
			settingsInitial,
			settingsEnabled: !document.querySelector('[data-auto-pause-live]').disabled,
			retryDefault,
			retrySaved: currentDiag.retryOnStartBrowserError,
			idleCloseDefault,
			idleCloseSaved: currentDiag.closeBrowserWhenNoMatch,
			redBagBalanceAction: get('red-bag-insufficient-balance-action').value,
			hasBalanceOffOption: [...get('red-bag-insufficient-balance-action').options].some(o => o.value === 'off'),
			collectionDisabled: get('lottery-collection-toggle').disabled,
			collectionAction: get('lottery-collection-toggle').textContent,
			range: templateRedRange({ redBagSubTypes: ['common_diamond'], redBagRange: 'diamond' }),
			limit: templateRoomAccountLimit({ value: '5' }),
		};
	}`)
	if err != nil {
		t.Fatal(err)
	}
	result, ok := value.(map[string]any)
	if !ok {
		t.Fatalf("unexpected frontend result: %#v", value)
	}
	limitOK := result["limit"] == 5 || result["limit"] == float64(5)
	if result["title"] != "智算" ||
		result["config"] != "object" || result["workspace"] != "function" || result["collection"] != "function" ||
		result["settings"] != "function" || result["reports"] != "function" || result["schedules"] != "function" ||
		result["noBrowserAccountsView"] != true || result["noReportsView"] != true || result["noStorageView"] != true ||
		result["noProbeOnlyCheckbox"] != true || result["hasBalanceOffOption"] != true ||
		result["settingsInitial"] != "{}" || result["settingsEnabled"] != true ||
		result["retryDefault"] != true || result["retrySaved"] != true ||
		result["idleCloseDefault"] != false || result["idleCloseSaved"] != true ||
		result["redBagBalanceAction"] != "stop-close" || result["collectionDisabled"] != false ||
		result["collectionAction"] != "开始采集" || result["range"] != "diamond" || !limitOK {
		t.Fatalf("frontend module contract = %#v", result)
	}
	if len(browserErrors) != 0 {
		t.Fatalf("frontend reported errors: %v", browserErrors)
	}
}

const frontendSmokeBridge = `
window.mygo = {
  call: async (method, action, payload) => {
    if (method === 'Workspace.WindowAlwaysOnTop') return { code: 200, data: false };
    if (action === 'register') {
      window.smokeRegistration = payload;
      return { code: 200, data: {} };
    }
    if (action === 'listTaskSchedules' || action === 'listBrowserGroups' ||
        action === 'saveTaskSchedule' || action === 'setTaskScheduleEnabled' || action === 'removeTaskSchedule') {
      return { code: 200, data: [] };
    }
    if (action === 'listHistory') {
      return { code: 200, data: { records: [], total: 0, page: 1, pageSize: 20, quantity: 0 } };
    }
    return { code: 200, data: {} };
  },
};
window.confirm = () => false;
window.matchMedia = window.matchMedia || (() => ({
  matches: false,
  addEventListener() {},
  removeEventListener() {},
}));
`
