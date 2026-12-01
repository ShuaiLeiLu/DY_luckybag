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
		if err != nil || requestURL.Host != "qihang.test" {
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

	if _, err := page.Goto("http://qihang.test/index.html", playwright.PageGotoOptions{WaitUntil: playwright.WaitUntilStateLoad}); err != nil {
		t.Fatal(err)
	}
	if err := page.WaitForLoadState(); err != nil {
		t.Fatal(err)
	}
	if _, err := page.WaitForFunction("() => typeof renderTaskAccounts === 'function'", nil); err != nil {
		t.Fatal(err)
	}
	time.Sleep(100 * time.Millisecond)

	value, err := page.Evaluate(`async () => {
		authenticated = true;
		resetHistory();
		await loadHistory({ kind: 'daily', page: 1 });
		await loadDailyReports();
		syncHistoryModePills();
		get('task-schedules').hidden = false;
		editTaskSchedule();
		renderTaskSchedules([{
			id: 1, name: '测试计划', groupIds: [], browserGroupNames: [], templateName: '测试模板',
			startTime: '09:00', endTime: '10:00', enabled: true, state: 'waiting',
			taskIds: [], taskGroups: [], liveWindowCount: 0,
		}]);
		await refreshTaskSchedules();
		await refreshScheduleBrowserGroups();
		renderBrowserGroups([{ id: 1, name: '测试分组', windows: [] }]);
		renderBrowserWindows();
		editBrowserGroup();
		editBrowserWindow();
		resetCollectionView();
		await loadBoardCollectionSnapshot();
		resetSettingsView();
		await ensureDiagnosticsLoaded();
		const settingsValue = get('diagnostics-value').value;
		const retryControl = get('retry-on-start-browser-error');
		const retryDefault = retryControl.checked;
		retryControl.checked = true;
		retryControl.dispatchEvent(new Event('change'));
		return {
			config: typeof templateFilterDefaults,
			workspace: typeof renderTaskAccounts,
			collection: typeof resetCollectionView,
			settings: typeof resetSettingsView,
			browserGroups: typeof loadBrowserGroups,
			reports: typeof loadHistory,
			schedules: typeof editTaskSchedule,
			settingsValue,
			settingsEnabled: !document.querySelector('[data-auto-pause-live]').disabled,
			retryDefault,
			retrySaved: JSON.parse(get('diagnostics-value').value).retryOnStartBrowserError,
			redBagBalanceAction: get('red-bag-insufficient-balance-action').value,
			collectionDisabled: get('lottery-collection-toggle').disabled,
			collectionAction: get('lottery-collection-toggle').textContent,
			browserGroupOptions: get('browser-group-list').options.length,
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
	browserGroupOK := result["browserGroupOptions"] == 1 || result["browserGroupOptions"] == float64(1)
	if result["config"] != "object" || result["workspace"] != "function" || result["collection"] != "function" ||
		result["settings"] != "function" || result["browserGroups"] != "function" || result["reports"] != "function" || result["schedules"] != "function" ||
		result["settingsValue"] != "{}" || result["settingsEnabled"] != true ||
		result["retryDefault"] != false || result["retrySaved"] != true ||
		result["redBagBalanceAction"] != "stop-close" || result["collectionDisabled"] != false ||
		result["collectionAction"] != "开始采集" || !browserGroupOK ||
		result["range"] != "diamond" || !limitOK {
		t.Fatalf("frontend module contract = %#v", result)
	}
	if len(browserErrors) != 0 {
		t.Fatalf("frontend reported errors: %v", browserErrors)
	}
}

const frontendSmokeBridge = `
window.mygo = {
  call: async (method, action) => {
    if (method === 'Workspace.WindowPin') return { code: 200, data: false };
    if (action === 'getDailySchedule' || action === 'saveDailySchedule') {
      return { code: 200, data: { enabled: false, time: '00:00', days: 1, group: '', nextRun: null } };
    }
    if (action === 'listDailyReports') return { code: 200, data: [] };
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
