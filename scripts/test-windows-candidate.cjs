// Run with the Playwright driver from the offline test fixture and a candidate
// built against a disposable loopback API. The test creates a synthetic account.
const { spawn, spawnSync, execFileSync } = require('node:child_process');
const { existsSync, mkdtempSync, mkdirSync, readdirSync, statSync } = require('node:fs');
const { rm } = require('node:fs/promises');
const { once } = require('node:events');
const { tmpdir } = require('node:os');
const path = require('node:path');
const net = require('node:net');
const assert = require('node:assert/strict');
const { randomBytes } = require('node:crypto');
const { setTimeout: delay } = require('node:timers/promises');

function fileBytes(dir) {
  return readdirSync(dir, {withFileTypes:true}).reduce((sum, entry) => {
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) return sum + fileBytes(file);
    return sum + (entry.isFile() ? statSync(file).size : 0);
  }, 0);
}

async function main() {
  const [executable, driver, variant] = process.argv.slice(2);
  const bundled = variant === '--bundled';
  if (process.platform !== 'win32' || !executable || !driver) {
    throw new Error('Usage on Windows: node scripts/test-windows-candidate.cjs <fixture-shell.exe> <driver/package>');
  }
  const origin = execFileSync(path.resolve(executable), ['--print-api-origin'], { encoding: 'utf8', windowsHide: true }).trim();
  assert.equal(origin, process.env.ZHISUAN_TEST_API_ORIGIN);
  assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  assert.notEqual(new URL(origin).port, '8788', 'use a separate test API instance');
  const { chromium } = require(path.resolve(driver));
  const root = mkdtempSync(path.join(tmpdir(), 'zs-'));
  for (const sub of ['data', 'config', 'temp']) mkdirSync(path.join(root, sub));
  const socket = net.createServer();
  socket.listen(0, '127.0.0.1');
  await once(socket, 'listening');
  const port = socket.address().port;
  await new Promise(resolve => socket.close(resolve));
  const options = { windowsHide: true, env: {
    ...process.env, LOCALAPPDATA: path.join(root, 'data'), APPDATA: path.join(root, 'config'),
    TMP: path.join(root, 'temp'), TEMP: path.join(root, 'temp'),
    WEBVIEW2_USER_DATA_FOLDER: path.join(root, 'webview'),
    ZHISUAN_TEST_WEBVIEW_PORT: String(port),
  }, stdio: ['ignore', 'ignore', 'inherit'] };
  let app;
  let exited;
  let browser;
  let passed = false;
  async function launch() {
    app = spawn(path.resolve(executable), [], options);
    exited = once(app, 'exit');
    for (let i = 0; i < 100 && app.exitCode === null; i++) {
      try {
        browser = await chromium.connectOverCDP('http://127.0.0.1:' + port, { timeout: 1000 });
        break;
      } catch { await delay(200); }
    }
    assert.ok(browser, 'candidate WebView2 did not start');
    const context = browser.contexts()[0];
    return context.pages()[0] || await context.waitForEvent('page', {timeout:10000});
  }
  const serviceIDs = () => execFileSync('powershell.exe', ['-NoProfile', '-Command',
      `(Get-CimInstance Win32_Process -Filter "ParentProcessId=${app.pid} AND Name='zhisuan-service.exe'").ProcessId`
    ], { encoding:'utf8', windowsHide:true }).trim();
  function activate() {
    assert.equal(serviceIDs(), '', 'native desktop must not spawn a separate service');
    // The automation starts every GUI process with STARTF_USESHOWWINDOW/SW_HIDE.
    // Exercise native activation so CloseMainWindow can target the visible shell.
    const second = spawnSync(path.resolve(executable), [], {...options, timeout:10000});
    assert.equal(second.status, 0, 'second launch should activate the existing window and exit');
    assert.equal(serviceIDs(), '', 'second launch created a backend process');
  }
  async function close() {
    let forced = false;
    if (app && app.exitCode === null && app.signalCode === null) {
      const stop = spawn('powershell.exe', ['-NoProfile', '-Command',
        '$p = Get-Process -Id ' + app.pid + ' -ErrorAction SilentlyContinue; ' +
        'if ($p -and !$p.CloseMainWindow()) { Write-Error "Test shell has no main window to close"; exit 1 }'],
        {windowsHide:true, stdio:['ignore','ignore','inherit']});
      await once(stop, 'exit');
      await Promise.race([exited, delay(6000)]);
      if (app.exitCode === null && app.signalCode === null) {
        forced = true;
        console.error('Timed out closing fixture shell; remaining Rust child:', serviceIDs() || 'none');
        app.kill();
      }
    }
    await exited;
    if (browser) { await browser.close(); browser = undefined; }
    return !forced;
  }
  try {
    const page = await launch();
    activate();
    await page.locator('#auth-tab-register').click({ timeout: 15000 });
    await page.locator('#auth-submit').click();
    assert.equal(await page.locator('#username-error').textContent(), '请输入用户名');
    const user = 'qa' + randomBytes(5).toString('hex');
    const password = 'QA-' + randomBytes(6).toString('hex');
    await page.locator('#username').fill(user);
    await page.locator('#password').fill(password);
    assert.equal(await page.locator('#password-strength').getAttribute('data-level'), 'strong');
    await page.locator('#auth-submit').click();
    assert.equal(await page.locator('#confirm-password-error').textContent(), '请再次输入密码以确认');
    assert.equal(await page.evaluate(() => document.activeElement.id), 'confirm-password');
    await page.locator('#confirm-password').fill(password + '!');
    assert.equal(await page.locator('#confirm-password-error').textContent(), '两次输入的密码不一致');
    await page.locator('#toggle-confirm-password-visibility').click();
    assert.equal(await page.locator('#confirm-password').getAttribute('type'), 'text');
    await page.locator('#toggle-confirm-password-visibility').click();
    assert.equal(await page.locator('#confirm-password').getAttribute('type'), 'password');
    await page.locator('#confirm-password').fill(password);
    assert.equal(await page.locator('#confirm-password').getAttribute('aria-invalid'), null);
    await page.locator('#auth-submit').click();
    await page.waitForFunction(() => document.getElementById('confirm-password-field').hidden);
    await page.locator('#remember-password').check();
    await page.locator('#auth-submit').click();
    await page.locator('#workspace').waitFor({ state: 'visible', timeout: 15000 });
    await page.locator('[data-view="backpack"]').click();
    assert.equal(await page.locator('#backpack-room-probe-concurrency').inputValue(), '3');
    assert.ok(await page.locator('#backpack-room-probe-close').isChecked());
    assert.equal(await page.locator('#task-backpack-gifts .empty').textContent(), '选择窗口分组后点击“查询背包”');
    await page.locator('#backpack-account-tab-gifts').click();
    assert.equal(await page.locator('#backpack-account-tab-gifts').getAttribute('aria-selected'), 'true');
    await page.locator('[data-view="task-board"]').click();
    const arrange = page.locator('#window-arrange-toggle');
    const columns = page.locator('#window-arrange-columns');
    await arrange.click();
    await columns.fill('6');
    await columns.press('Tab');
    await columns.fill('0');
    await columns.press('Tab');
    assert.equal(await columns.inputValue(), '6');
    await page.keyboard.press('Escape');
    assert.equal(await arrange.getAttribute('aria-expanded'), 'false');
    assert.ok(await arrange.evaluate(button => document.activeElement === button));
    await arrange.click();
    assert.equal(await columns.inputValue(), '6');
    await arrange.click();
    await page.locator('[data-view="history"]').click();
    await page.waitForFunction(() => document.querySelector('#history-rows .empty')?.textContent === '暂无数据');
    assert.equal(await page.locator('#kpi-win-rate').textContent(), '0.00%');
    assert.equal(await page.locator('#history-page').textContent(), '1 / 1 页');
    await page.locator('#history-thead .is-sortable').first().click();
    await page.waitForFunction(() => document.querySelector('#history-thead .is-sortable')?.textContent === '福袋参与 ↓');
    await page.locator('[data-history-mode="winning"]').click();
    await page.waitForFunction(() => document.querySelectorAll('#history-thead th').length === 10);
    await page.locator('[data-history-mode="gift"]').click();
    await page.waitForFunction(() => document.querySelectorAll('#history-thead th').length === 9);
    await page.locator('#history-reset').click();
    await page.waitForFunction(() => document.querySelector('#history-thead .is-sortable')?.textContent === '福袋参与');
    await page.locator('[data-view="templates"]').click();
    await page.waitForFunction(() => document.querySelectorAll('#template-list [data-template-id]').length === 3);
    const reply = await page.evaluate(() => window.mygo.call('Workspace.Request', 'listTemplates', {}));
    assert.equal(reply.code, 200);
    assert.equal(reply.data.length, 3);
    const runtime = path.join(root, 'data', 'ZhisuanLocal', 'PlaywrightRuntime');
    assert.equal(existsSync(runtime), false, 'first login triggered browser provisioning');
    const crud = await page.evaluate(async () => {
      const call = (name, args) => window.mygo.call('Workspace.Request', name, args);
      const original = await call('saveTemplate', {name:'QA template',payload:{taskModelVersion:5}});
      const edited = await call('saveTemplate', {id:original.data.id, revision:1,name:'QA edited',payload:{}});
      const conflict = await call('saveTemplate', {id:original.data.id, revision:1,name:'stale'});
      const copy = await call('duplicateTemplate', {id:edited.data.id});
      const deleted = await call('deleteTemplate', {id:copy.data.id});
      return [original.code, edited.data.revision, conflict.code, copy.code, deleted.code];
    });
    assert.deepEqual(crud, [200, 2, 409, 200, 200]);
    // Recreate the prod-8 storage layout using a DPAPI ciphertext generated by this Windows user.
    await page.evaluate(() => {
      const saved = JSON.parse(localStorage.getItem('rememberedUser'));
      if (saved.password || !saved.protectedPassword) throw new Error('expected a DPAPI record');
      localStorage.setItem('zhisuan-remembered-login', JSON.stringify(saved));
      localStorage.removeItem('rememberedUser');
    });
    await page.reload();
    await page.waitForFunction(() => document.getElementById('password')?.value.length > 0);
    assert.equal(await page.locator('#username').inputValue(), user);
    // Avoid printing credentials in assertion errors.
    assert.ok(await page.locator('#password').inputValue() === password, 'restored password did not match');
    await page.locator('#auth-submit').click();
    await page.locator('#workspace').waitFor({ state: 'visible', timeout: 15000 });
    if (bundled) {
      const catalog = await page.evaluate(() => window.mygo.call('Workspace.Request', 'listBrowserGroups', {}));
      assert.equal(catalog.code, 200, catalog.message);
      const group = catalog.data.find(group => group.name === 'QA');
      const windowId = group?.windows.find(window => window.name === 'Local QA')?.id;
      const taskWindowId = group?.windows.find(window => window.name === 'Task QA')?.id;
      assert.ok(windowId && taskWindowId, 'fixture windows must belong to the signed-in account');
      await page.evaluate(() => {
        window.qaPreparations = [];
        window.mygo.on('zhisuan-runtime-preparing', part => window.qaPreparations.push(part));
      });
      const opened = await page.evaluate(async ({windowId,origin}) =>
        window.mygo.call('Workspace.OpenAccountPage', windowId, origin + '/health'), {windowId,origin});
      assert.equal(opened.code, 200, opened.message);
      assert.ok(existsSync(runtime), 'local browser did not install its runtime');
      assert.deepEqual(await page.evaluate(() => window.qaPreparations), ['driver','browsers']);
      const task = await page.evaluate(async ({templateId, taskWindowId}) => {
        const workspace = (method, ...args) => window.mygo.call('Workspace.' + method, ...args);
        const bind = await workspace('Request', 'bindWindowTaskTemplate', {windowIds:[taskWindowId],templateId});
        if (bind.code !== 200) throw new Error(bind.message);
        const started = await workspace('StartBoundLiveTasks', [{windowId:taskWindowId,templateId}]);
        if (started.code !== 200) throw new Error(started.message);
        const member = started.data.tasks[0];
        const stopped = await workspace('StopLiveLotteryTask', member.id);
        return {windowId:member.windowId, code:stopped.code};
      }, {templateId:reply.data[0].id, taskWindowId});
      assert.deepEqual(task, {windowId:taskWindowId,code:200});
      const firstBytes = fileBytes(runtime);
      const again = await page.evaluate(async ({windowId,origin}) =>
        window.mygo.call('Workspace.OpenAccountPage', windowId, origin + '/health'), {windowId,origin});
      assert.equal(again.code, 200, again.message);
      assert.deepEqual(await page.evaluate(() => window.qaPreparations), ['driver','browsers']);
      assert.equal(fileBytes(runtime), firstBytes);
      console.log(JSON.stringify({runtime_cache_file_bytes:firstBytes, warm_installations:0}));
    } else {
      const pinFile = path.join(root, 'config', 'ZhisuanLocal', 'window-topmost');
      const pinned = await page.evaluate(() => window.mygo.call('Workspace.SetWindowAlwaysOnTop', true));
      assert.deepEqual([pinned.code,pinned.data,existsSync(pinFile)], [200,true,true]);
      assert.ok(await close(), 'native application did not close');
      const recovered = await launch();
      activate();
      await recovered.locator('#username').waitFor();
      const restoredPin = await recovered.evaluate(() => window.mygo.call('Workspace.WindowAlwaysOnTop'));
      assert.deepEqual([restoredPin.code,restoredPin.data], [200,true]);
      const unpinned = await recovered.evaluate(() => window.mygo.call('Workspace.SetWindowAlwaysOnTop', false));
      assert.deepEqual([unpinned.code,unpinned.data,existsSync(pinFile)], [200,false,false]);
      await recovered.waitForFunction(() => !!document.getElementById('password')?.value);
      await recovered.locator('#auth-submit').click();
      await recovered.locator('#workspace').waitFor({state:'visible',timeout:15000});
      const templates = await recovered.evaluate(() => window.mygo.call('Workspace.Request', 'listTemplates', {}));
      assert.equal(templates.code, 200);
      assert.equal(templates.data.filter(row => row.name === 'QA edited' && row.revision === 2).length, 1);
      assert.equal(templates.data.length, 4);
      console.log('Passed: native desktop restart, persisted pin and exactly one edited template');
    }
    passed = true;
  } finally {
    const graceful = await close();
    // WebView2 and the Chromium crash handler can release their files after
    // the shell exits. The asynchronous Windows remover retries locked files.
    await rm(root, {recursive: true, force: true, maxRetries: 15, retryDelay: 300});
    if (passed) {
      assert.ok(graceful, 'shell failed to exit gracefully');
      assert.equal(serviceIDs(), '', 'unexpected backend process survived the window');
      console.log('Passed: single instance, registration, DPAPI upgrade, template UI/CRUD and graceful exit' +
        (bundled ? ', bundled Chromium on a cold cache' : ''));
    }
  }
}
main().catch(err => { console.error(err); process.exitCode = 1; });
