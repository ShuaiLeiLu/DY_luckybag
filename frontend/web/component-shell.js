'use strict';

let browserRuntimeCheck;
let browserApiAvailable = false;
let browserRuntimeRetryTimer = 0;
const BROWSER_RUNTIME_RETRY_MS = 5000;
let statusbarAdList = [];
let statusbarAdIndex = 0;
let statusbarAdTimer = 0;
let beijingTimeTimer = 0;
const STATUSBAR_DECLARATION = '声明：本软件只能用于个人学习使用，请务必遵守国家法律法规，违规使用带来的任何后果自行承担！';

function renderStatusbarCenter() {
  const host = get('statusbar-center');
  if (!host) return;
  clearInterval(statusbarAdTimer);
  statusbarAdTimer = 0;
  if (!Array.isArray(statusbarAdList) || statusbarAdList.length === 0) {
    host.replaceChildren(ZUI.el('div', {
      className: 'statusbar-declaration',
      title: STATUSBAR_DECLARATION,
      text: STATUSBAR_DECLARATION,
    }));
    return;
  }
  const renderItem = () => {
    const item = statusbarAdList[statusbarAdIndex % statusbarAdList.length] || {};
    const text = String(item.content || '').trim();
    const url = Number(item.type) === 2 && typeof item.url === 'string' && /^https?:\/\//i.test(item.url)
      ? item.url.trim()
      : '';
    const contentNodes = [ZUI.el('span', { className: 'statusbar-ticker__text', text })];
    if (url) {
      contentNodes.push(ZUI.el('a', {
        className: 'statusbar-ticker__link',
        href: url,
        attrs: { target: '_blank', rel: 'noopener noreferrer' },
        text: url,
      }));
    }
    host.replaceChildren(ZUI.el('div', { className: 'statusbar-ticker', title: text },
      ZUI.el('span', { className: 'statusbar-ticker__label', text: '公告' }),
      ZUI.el('div', { className: 'statusbar-ticker__slide' }, ...contentNodes)
    ));
  };
  statusbarAdIndex = 0;
  renderItem();
  if (statusbarAdList.length > 1) {
    statusbarAdTimer = setInterval(() => {
      statusbarAdIndex = (statusbarAdIndex + 1) % statusbarAdList.length;
      renderItem();
    }, 10000);
  }
}

async function refreshStatusbarAd() {
  if (!authenticated) return;
  try {
    const res = await window.mygo.call('Workspace.GetAd');
    if (!authenticated) return;
    const list = res?.code === 200 && Array.isArray(res.data) ? res.data : [];
    statusbarAdList = list.filter(item => item && typeof item.content === 'string' && item.content.trim());
  } catch {
    statusbarAdList = [];
  }
  renderStatusbarCenter();
}
window.refreshStatusbarAd = refreshStatusbarAd;

async function checkBeijingTimeDeviation() {
  const host = get('statusbar-beijing-time');
  if (!authenticated || !host) return;
  try {
    const res = await window.mygo.call('Workspace.CheckBeijingTime');
    if (!authenticated) return;
    const serverTime = Number(res?.code === 200 ? res?.data?.serverTime : NaN);
    if (!Number.isFinite(serverTime) || serverTime <= 0) {
      host.textContent = '无法获取到北京时间';
      host.classList.remove('is-warn');
      host.hidden = false;
      return;
    }
    const deviation = Date.now() - serverTime;
    const abs = Math.abs(deviation);
    let text;
    if (deviation > 0) {
      text = abs > 2000
        ? `⚠️设备时间快了${abs}毫秒⚠️，建议同步电脑时间`
        : `⚠️设备时间快了${abs}毫秒⚠️`;
    } else if (deviation < 0) {
      text = abs > 2000
        ? `⚠️设备时间慢了${abs}毫秒⚠️，建议同步电脑时间`
        : `⚠️设备时间慢了${abs}毫秒⚠️`;
    } else {
      text = '☑️设备时间与北京时间完全一致☑️';
    }
    host.textContent = text;
    host.title = text;
    host.classList.toggle('is-warn', abs > 2000);
    host.hidden = false;
    if (abs > 2000) showToast(text, true);
  } catch {
    if (!authenticated) return;
    host.textContent = '无法获取到北京时间';
    host.classList.remove('is-warn');
    host.hidden = false;
  }
}
window.checkBeijingTimeDeviation = checkBeijingTimeDeviation;

function dismissLoadingPage() {
  const loader = get('loadingPage');
  if (!loader || loader.hidden) return;
  loader.classList.add('is-leaving');
  setTimeout(() => { loader.hidden = true; }, 180);
}

function updateCurrentUserMeta(patch) {
  currentUserInfo = { ...(currentUserInfo || {}), ...patch };
  const userName = currentUserInfo?.userName || '';
  const expireFormatted = formatExpireDate(currentUserInfo?.expireTime);
  if (get('statusbar-account-masked')) {
    get('statusbar-account-masked').textContent = userName ? maskUserName(userName) : '-';
  }
  if (get('statusbar-expire-time')) {
    get('statusbar-expire-time').textContent = expireFormatted !== '-' ? expireFormatted : '';
    get('statusbar-expire-item').title = expireFormatted !== '-' ? `到期时间：${expireFormatted}` : '';
    get('statusbar-expire-item').hidden = expireFormatted === '-';
  }
  if (get('summary-username')) get('summary-username').textContent = userName || '-';
  if (get('summary-expire-time')) get('summary-expire-time').textContent = expireFormatted;
  if (get('account-settings-name')) get('account-settings-name').textContent = userName || '-';
  if (get('account-settings-expiry')) get('account-settings-expiry').textContent = expireFormatted;
}

function scheduleBrowserRuntimeRetry() {
  clearTimeout(browserRuntimeRetryTimer);
  browserRuntimeRetryTimer = 0;
  if (!authenticated || browserApiAvailable) return;
  browserRuntimeRetryTimer = setTimeout(() => {
    browserRuntimeRetryTimer = 0;
    if (!authenticated || browserApiAvailable) return;
    if (get('browser-runtime-dialog')?.open || browserRuntimeCheck) {
      scheduleBrowserRuntimeRetry();
      return;
    }
    void checkBrowserRuntime(false, false, false, true);
  }, BROWSER_RUNTIME_RETRY_MS);
}

function showBrowserRuntimeStatus(available, detail, baseUrl = '') {
  browserApiAvailable = Boolean(available);
  if (get('browser-runtime-label')) {
    get('browser-runtime-label').textContent = `浏览器 API ${browserApiAvailable ? '已连接' : '未连接'}`;
  }
  for (const dot of [get('browser-api-top-dot'), get('browser-api-modal-dot')]) {
    if (dot) dot.classList.toggle('connected', browserApiAvailable);
  }
  const statusBox = get('browser-api-config-status');
  if (statusBox) statusBox.classList.toggle('connected', browserApiAvailable);
  if (get('browser-runtime-result')) {
    get('browser-runtime-result').textContent = detail || (browserApiAvailable ? '连接成功' : '尚未检测');
  }
  if (get('browser-runtime-baseurl')) {
    get('browser-runtime-baseurl').textContent = baseUrl;
    get('browser-runtime-baseurl').hidden = !baseUrl;
  }
  scheduleBrowserRuntimeRetry();
}

async function loadBrowserApiConfig() {
  let cfg = { host: '127.0.0.1', port: '', token: '', enabled: true };
  try {
    const saved = await invoke('getValue', { key: 'browser_api_config' });
    if (saved && typeof saved === 'object') cfg = { ...cfg, ...saved };
  } catch { /* ignore */ }
  get('browser-api-host').value = cfg.host || '127.0.0.1';
  get('browser-api-port').value = cfg.port || '';
  get('browser-api-token').value = cfg.token || '';
  return cfg;
}

async function checkBrowserRuntime(toastResult = false, useDraft = false, force = false, silent = false) {
  if (!authenticated || (browserRuntimeCheck && !force)) return false;
  const wasAvailable = browserApiAvailable;
  const check = Symbol();
  browserRuntimeCheck = check;
  const button = get('check-browser-runtime');
  if (button && !silent) button.disabled = true;
  const draft = useDraft
    ? {
        host: (get('browser-api-host')?.value || '127.0.0.1').trim() || '127.0.0.1',
        port: (get('browser-api-port')?.value || '').trim(),
        token: get('browser-api-token')?.value || '',
        enabled: true,
      }
    : {};
  const previewBase = draft.port ? `http://${draft.host}:${draft.port}` : '';
  if (!silent) showBrowserRuntimeStatus(browserApiAvailable, '正在检测连接…', previewBase);
  try {
    const result = useDraft
      ? await window.mygo.call('Workspace.CheckBrowserApiStatus', draft)
      : await window.mygo.call('Workspace.CheckBrowserRuntime');
    if (browserRuntimeCheck !== check) return false;
    const status = unwrap(result) || {};
    const available = status.available === true;
    const baseUrl = status.baseUrl || previewBase;
    const detail = status.message || (available ? '连接成功' : '浏览器控制接口不可用');
    showBrowserRuntimeStatus(available, detail, baseUrl);
    if (silent && available && !wasAvailable && typeof refreshTaskAccounts === 'function') {
      void refreshTaskAccounts();
    }
    if (toastResult) showToast(available ? '浏览器 API 连接成功' : detail, !available);
    return available;
  } catch (error) {
    if (browserRuntimeCheck === check) {
      const msg = error.message || '浏览器 API 未连接';
      showBrowserRuntimeStatus(false, msg, previewBase);
      if (toastResult) showToast(msg, true);
    }
    return false;
  } finally {
    if (browserRuntimeCheck === check) {
      browserRuntimeCheck = undefined;
      if (button) button.disabled = false;
    }
  }
}

function openView(view) {
  if (view === 'diagnostics') {
    if (typeof openSettingsDrawer === 'function') openSettingsDrawer();
    return;
  }
  clearTimeout(taskSchedulePoll);
  if (typeof leaveCollectionView === 'function') leaveCollectionView();
  if (typeof closeSettingsDrawer === 'function') closeSettingsDrawer();
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  taskScheduleGeneration++;
  ZApp.setCurrentView(view);
  for (const section of document.querySelectorAll('.workspace-frame > section.view')) {
    section.hidden = section.id !== view;
  }
  for (const button of document.querySelectorAll('[data-view]')) {
    if (button.dataset.view === view) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
  }
  const handler = ZApp.getViewHandler(view);
  if (handler?.onEnter && authenticated) handler.onEnter();
}

(function mountShellComponents() {
  const { el, icon, Button, IconButton } = ZUI;

  const loadingHost = get('loadingPage');
  if (loadingHost) {
    loadingHost.replaceChildren(
      el('div', { className: 'loading-shell' },
        el('div', { className: 'loading-title', text: '启航' }),
        el('div', { className: 'loading-subtitle', text: '正在加载...' })
      )
    );
  }

  const topbar = get('workspace-topbar');
  if (topbar) {
    const navItems = [
      { view: 'task-board', label: '面板', iconName: 'board', current: true },
      { view: 'templates', label: '任务模板', iconName: 'templates' },
      { view: 'history', label: '统计', iconName: 'history' },
      { view: 'backpack', label: '我的背包', iconName: 'backpack' },
    ];
    topbar.replaceChildren(
      el('nav', { className: 'sections workspace-tabs', attrs: { 'aria-label': '工作台页面' } },
        ...navItems.map(item => el('button', {
          type: 'button',
          className: 'nav-tab',
          title: item.label,
          dataset: { view: item.view },
          attrs: {
            ...(item.current ? { 'aria-current': 'page' } : {}),
            'aria-controls': item.view,
          },
          on: {
            click: () => { if (!busy) openView(item.view); },
          },
        }, icon(item.iconName, 15), el('span', { text: item.label })))
      ),
      el('div', { className: 'topbar-extra' },
        el('button', {
          id: 'browser-runtime-status',
          type: 'button',
          className: 'browser-api-btn',
          attrs: { 'aria-haspopup': 'dialog', 'aria-controls': 'browser-runtime-dialog' },
          on: {
            click: () => {
              void loadBrowserApiConfig();
              get('browser-runtime-dialog')?.showModal();
            },
          },
        },
          el('span', { id: 'browser-api-top-dot', className: 'browser-api-dot', attrs: { 'aria-hidden': 'true' } }),
          el('span', { id: 'browser-runtime-label', text: '浏览器 API 未连接', attrs: { role: 'status' } })
        )
      )
    );
  }

  const runtimeDialog = get('browser-runtime-dialog');
  if (runtimeDialog) {
    runtimeDialog.className = 'browser-runtime-dialog mac-sheet mac-sheet--sm';
    runtimeDialog.replaceChildren(
      el('div', { className: 'mac-sheet__header' },
        el('strong', { id: 'browser-runtime-title', className: 'mac-sheet__title', text: '浏览器 API 配置' }),
        IconButton({
          label: '关闭',
          iconName: 'close',
          onClick: () => runtimeDialog.close(),
        })
      ),
      el('div', { className: 'mac-sheet__body stack browser-api-config-body' },
        el('label', { className: 'stack-field' }, 'IP / 主机地址',
          el('input', { id: 'browser-api-host', placeholder: '127.0.0.1', value: '127.0.0.1' })
        ),
        el('label', { className: 'stack-field' }, '端口',
          el('input', { id: 'browser-api-port', placeholder: '留空时自动检测' })
        ),
        el('label', { className: 'stack-field' }, 'Local API Token',
          el('input', { id: 'browser-api-token', type: 'password', placeholder: '未开启鉴权时留空' })
        ),
        el('div', { id: 'browser-api-config-status', className: 'browser-api-config-status' },
          el('span', { id: 'browser-api-modal-dot', className: 'browser-api-dot', attrs: { 'aria-hidden': 'true' } }),
          el('span', { id: 'browser-runtime-result', text: '尚未检测', attrs: { role: 'status' } }),
          el('span', { id: 'browser-runtime-baseurl', className: 'muted', hidden: true })
        )
      ),
      el('div', { className: 'mac-sheet__footer' },
        Button({ id: 'close-browser-runtime', label: '取消', size: 'sm', onClick: () => runtimeDialog.close() }),
        Button({ id: 'check-browser-runtime', label: '测试连接', size: 'sm', onClick: () => void checkBrowserRuntime(true, true) }),
        Button({
          id: 'save-browser-runtime',
          label: '保存',
          variant: 'primary',
          size: 'sm',
          onClick: event => run(event.currentTarget, null, async () => {
            const cfg = {
              host: get('browser-api-host').value.trim() || '127.0.0.1',
              port: get('browser-api-port').value.trim(),
              token: get('browser-api-token').value,
              enabled: true,
            };
            await invoke('setValue', { key: 'browser_api_config', value: cfg });
            const ok = await checkBrowserRuntime(false, false, true);
            showToast(ok ? '配置已保存，连接成功' : '配置已保存');
            runtimeDialog.close();
            if (ok && typeof refreshTaskAccounts === 'function') void refreshTaskAccounts();
          }),
        })
      )
    );
  }

  const statusbar = get('app-statusbar');
  if (statusbar) {
    statusbar.replaceChildren(
      el('div', { className: 'statusbar-info' },
        el('span', { className: 'statusbar-item' }, '已运行: ', el('strong', { id: 'app-uptime', text: '0天00小时00分钟00秒' })),
        el('span', { id: 'statusbar-beijing-time', className: 'statusbar-item statusbar-time-diff', hidden: true })
      ),
      el('div', { id: 'statusbar-center', className: 'statusbar-center' }),
      el('div', { className: 'statusbar-meta' },
        el('div', { className: 'statusbar-item', title: '账号已隐藏' },
          el('span', { className: 'statusbar-label', text: '账号' }),
          el('strong', { id: 'statusbar-account-masked', text: '-' })
        ),
        el('div', { id: 'statusbar-expire-item', className: 'statusbar-item statusbar-expiry', hidden: true },
          el('span', { className: 'statusbar-label', text: '到期' }),
          el('strong', { id: 'statusbar-expire-time' })
        ),
        el('button', {
          id: 'board-open-settings',
          type: 'button',
          className: 'statusbar-settings-btn',
          title: '设置',
          attrs: { 'aria-label': '设置' },
          on: { click: () => { if (typeof openSettingsDrawer === 'function') openSettingsDrawer(); } },
        }, icon('gear', 14))
      )
    );
    renderStatusbarCenter();
  }

  ZApp.registerReset(() => {
    browserRuntimeCheck = undefined;
    browserApiAvailable = false;
    clearTimeout(browserRuntimeRetryTimer);
    browserRuntimeRetryTimer = 0;
    statusbarAdList = [];
    statusbarAdIndex = 0;
    clearInterval(statusbarAdTimer);
    statusbarAdTimer = 0;
    clearInterval(beijingTimeTimer);
    beijingTimeTimer = 0;
    if (get('statusbar-beijing-time')) {
      get('statusbar-beijing-time').textContent = '';
      get('statusbar-beijing-time').hidden = true;
    }
    renderStatusbarCenter();
    get('browser-runtime-dialog')?.close();
    if (get('check-browser-runtime')) get('check-browser-runtime').disabled = false;
    showBrowserRuntimeStatus(false, '尚未检测');
    updateCurrentUserMeta({});
  });
})();
