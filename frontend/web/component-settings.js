'use strict';

(function () {
  const { el, Button, IconButton, SegmentedControl, Switch, StackField } = ZUI;

  const diagnosticsToggles = {
    'close-browser-after-draw': 'closeBrowserAfterBagOpen',
    'retry-on-start-browser-error': 'retryOnStartBrowserError',
    'close-browser-when-no-match': 'closeBrowserWhenNoMatch',
  };
  const diagnosticsSeconds = {
    'lottery-find-timeout': 'lotteryFindTimeoutSeconds',
    'lottery-room-load-timeout': 'lotteryRoomLoadTimeoutSeconds',
    'red-bag-find-timeout': 'redBagFindTimeoutSeconds',
    'red-bag-room-load-timeout': 'redBagRoomLoadTimeoutSeconds',
  };
  const diagnosticsActions = {
    'live-captcha-action': 'captchaAction',
    'live-muted-action': 'mutedAccountAction',
    'live-offline-action': 'offlineAction',
    'live-missing-lottery-action': 'missingLotteryAction',
    'lottery-insufficient-balance-action': 'insufficientBalanceAction',
    'red-bag-insufficient-balance-action': 'redBagInsufficientBalanceAction',
  };
  const diagnosticsTags = {
    'tag-captcha': 'tagOnCaptcha',
    'tag-muted': 'tagOnMutedAccount',
    'tag-offline': 'tagOnOffline',
    'tag-missing-lottery': 'tagOnMissingLottery',
    'tag-insufficient-balance': 'tagOnInsufficientBalance',
  };
  const notificationCheckboxes = {
    'play-win-sound': 'playWinSound',
    'play-error-sound': 'playErrorSound',
    'feishu-notify-lottery-win': 'notifyLotteryWin',
    'feishu-notify-redbag-win': 'notifyRedBagWin',
    'feishu-notify-captcha': 'notifyOnCaptcha',
    'feishu-notify-offline': 'notifyOnOffline',
    'feishu-notify-muted': 'notifyOnMuted',
    'feishu-notify-missing-lottery': 'notifyOnMissingLottery',
    'feishu-notify-insufficient-balance': 'notifyOnInsufficientBalance',
    'feishu-notify-schedule-start': 'notifyOnScheduleStart',
    'feishu-notify-schedule-end': 'notifyOnScheduleEnd',
    'feishu-notify-schedule-stats': 'notifyOnScheduleEndStatistics',
    'feishu-daily-report': 'dailyReportEnabled',
  };

  let diagnosticsState = {};
  let diagnosticsLoaded = false;
  let diagnosticsReadGeneration = 0;
  let unbindRuleState = { deductHours: 2, minIntervalMinutes: 30, windowHours: 24, maxCount: 3, ruleVersion: 1 };

  function openSettingsTab(tab) {
    for (const button of document.querySelectorAll('[data-settings-tab]')) {
      const active = button.dataset.settingsTab === tab;
      button.classList.toggle('is-active', active);
      button.setAttribute('aria-selected', String(active));
    }
    for (const panel of document.querySelectorAll('[data-settings-panel]')) {
      panel.hidden = panel.dataset.settingsPanel !== tab;
    }
  }

  function closeSettingsDrawer() {
    if (get('diagnostics')) get('diagnostics').hidden = true;
    if (get('settings-backdrop')) get('settings-backdrop').hidden = true;
  }

  function openSettingsDrawer() {
    if (!authenticated) return;
    get('diagnostics').hidden = false;
    get('settings-backdrop').hidden = false;
    updateCurrentUserMeta({});
    openSettingsTab('global');
    void loadNotificationSettings();
    if (typeof readLiveTaskConcurrency === 'function') void readLiveTaskConcurrency();
    void ensureDiagnosticsLoaded().catch(error => showToast(error.message, true));
    void invoke('userInfo').then(info => { if (info) updateCurrentUserMeta(info); }).catch(() => {});
    get('close-settings').focus();
  }

  function mountSettingsComponent() {
    const backdrop = get('settings-backdrop');
    if (backdrop) {
      backdrop.addEventListener('click', closeSettingsDrawer);
    }
    const host = get('diagnostics');
    if (!host) return;

    const actionOptions = (includeOff = false) => [
      el('option', { value: 'stop-close', text: '停止任务并关闭该窗口' }),
      el('option', { value: 'stop', text: '停止任务，保留该窗口' }),
      el('option', { value: 'ignore', text: '不处理（不停止任务，继续运行）' }),
      ...(includeOff ? [el('option', { value: 'off', text: '不检测' })] : []),
    ];

    const switchRow = (id, label, dataset = {}) =>
      el('label', { className: 'checkbox-row notification-option' },
        Switch({ id, dataset }),
        el('span', { text: label })
      );

    const tabs = SegmentedControl({
      ariaLabel: '设置分类',
      role: 'tablist',
      itemRole: 'tab',
      datasetKey: 'settingsTab',
      value: 'global',
      className: 'settings-tabs',
      items: [
        { value: 'global', label: '全局设置' },
        { value: 'notifications', label: '通知' },
        { value: 'account', label: '账号' },
      ],
      onChange: openSettingsTab,
    });

    const header = el('div', { className: 'settings-header-bar' },
      el('h2', { id: 'diagnostics-title', text: '设置' }),
      tabs,
      IconButton({ id: 'close-settings', label: '关闭设置', iconName: 'close', onClick: closeSettingsDrawer })
    );

    const globalPanel = el('div', { className: 'settings-tab-panel', dataset: { settingsPanel: 'global' } },
      el('form', { id: 'diagnostics-form', className: 'config-section' },
        el('div', { className: 'config-body' },
          el('div', { className: 'global-settings-rule' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '异常处理' })),
            el('div', { className: 'rule-field-grid' },
              el('label', {}, '出现滑块验证码后', el('select', { id: 'live-captcha-action' }, ...actionOptions())),
              el('label', {}, '福袋/红包遇到账号禁言', el('select', { id: 'live-muted-action' }, ...actionOptions())),
              el('label', {}, '窗口的账号掉线后', el('select', { id: 'live-offline-action' }, ...actionOptions())),
              el('label', {}, '看不到福袋图标时', el('select', { id: 'live-missing-lottery-action' }, ...actionOptions())),
              el('label', {}, '参与付费福袋余额不足时', el('select', { id: 'lottery-insufficient-balance-action' }, ...actionOptions(true))),
              el('label', {}, '参与付费红包余额不足时', el('select', { id: 'red-bag-insufficient-balance-action' }, ...actionOptions(true)))
            )
          ),
          el('div', { className: 'global-settings-rule' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '异常打标签' })),
            el('p', { className: 'muted', text: '遇到异常时' }),
            el('div', { className: 'notification-option-grid' },
              switchRow('tag-captcha', '滑块验证码'),
              switchRow('tag-muted', '账号禁言'),
              switchRow('tag-offline', '账号掉线'),
              switchRow('tag-missing-lottery', '看不到福袋'),
              switchRow('tag-insufficient-balance', '余额不足')
            ),
            el('div', { className: 'panel-actions' },
              el('span', { className: 'muted', text: '清理标签' }),
              Button({ id: 'clear-exception-tags', label: '删除所有异常标签', size: 'sm', variant: 'danger' })
            )
          ),
          el('div', { className: 'global-settings-rule timeout-settings-rule' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '超时配置' })),
            el('div', { className: 'rule-field-grid' },
              ...[
                ['lottery-find-timeout', '福袋找包超时时间', '10'],
                ['lottery-room-load-timeout', '福袋加载直播间超时时间', '30'],
                ['red-bag-find-timeout', '红包找包超时时间', '10'],
                ['red-bag-room-load-timeout', '红包加载直播间超时时间', '30'],
              ].map(([id, label, ph]) =>
                el('label', { attrs: { for: id } }, label,
                  el('span', { className: 'addon-number' },
                    el('input', { id, type: 'number', min: '1', max: '300', step: '1', placeholder: ph }),
                    el('span', { text: '秒' })
                  )
                )
              )
            )
          ),
          el('div', { className: 'global-settings-rule' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '通用配置' })),
            el('div', { className: 'notification-option-grid' },
              switchRow('close-browser-after-draw', '开包后关闭浏览器'),
              switchRow('retry-on-start-browser-error', '开窗失败自动重新入队'),
              switchRow('close-browser-when-no-match', '无符合条件直播间关闭窗口寻包')
            )
          ),
          el('div', { className: 'global-settings-rule' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '性能优化配置' })),
            el('div', { className: 'notification-option-grid' },
              ...['直播优化', '暂停直播', '弹幕优化', '直播静音', '评论区移除', '礼物栏移除', '自动低画质']
                .map(label => switchRow(undefined, label, { autoPauseLive: '' }))
            )
          ),
          el('div', { className: 'panel-actions' },
            Button({ type: 'submit', label: '保存全局设置', variant: 'primary', size: 'sm' })
          )
        )
      )
    );

    const notificationsPanel = el('div', { className: 'settings-tab-panel', dataset: { settingsPanel: 'notifications' }, hidden: true },
      el('form', { id: 'notification-sounds-form', className: 'config-section', attrs: { 'aria-labelledby': 'notification-sounds-title' } },
        el('div', { className: 'config-section__header' }, el('h3', { id: 'notification-sounds-title', className: 'config-section__title', text: '通知' })),
        el('div', { className: 'config-body' },
          el('div', { className: 'notification-channel' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '接收方式' })),
            el('label', { className: 'webhook-field stack' },
              el('span', { className: 'muted', text: '飞书机器人 Webhook' }),
              el('input', {
                id: 'feishu-notification-webhook',
                type: 'text',
                placeholder: '请输入 https://open.feishu.cn/open-apis/bot/v2/hook/xxx 格式的 Webhook 地址',
                attrs: { autocomplete: 'off', maxlength: '2048' },
              })
            )
          ),
          el('div', { className: 'notification-category' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '定时任务通知' })),
            el('div', { className: 'notification-option-grid' },
              switchRow('feishu-notify-schedule-start', '定时任务开始'),
              switchRow('feishu-notify-schedule-end', '定时任务结束'),
              switchRow('feishu-notify-schedule-stats', '结束时本次任务统计')
            )
          ),
          el('div', { className: 'notification-category' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '中奖通知' })),
            el('div', { className: 'notification-option-grid' },
              switchRow('feishu-notify-lottery-win', '福袋中奖'),
              switchRow('feishu-notify-redbag-win', '红包中奖')
            )
          ),
          el('div', { className: 'notification-category' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '异常通知' })),
            el('div', { className: 'notification-option-grid' },
              switchRow('feishu-notify-captcha', '窗口出现验证码'),
              switchRow('feishu-notify-offline', '账号掉线'),
              switchRow('feishu-notify-muted', '账号禁言'),
              switchRow('feishu-notify-missing-lottery', '看不到福袋'),
              switchRow('feishu-notify-insufficient-balance', '钻石余额不足')
            )
          ),
          el('div', { className: 'notification-category' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '播放音效' })),
            el('div', { className: 'notification-option-grid' },
              switchRow('play-win-sound', '播放中奖音效'),
              switchRow('play-error-sound', '播放异常音效')
            )
          ),
          el('div', { className: 'notification-category' },
            el('div', { className: 'notification-section-heading' }, el('strong', { text: '每日数据统计' })),
            el('div', { className: 'daily-report-row' },
              switchRow('feishu-daily-report', '启用每日统计'),
              el('label', { className: 'daily-report-control' }, el('span', { text: '发送时间' }),
                el('input', { id: 'feishu-daily-time', type: 'time', value: '20:00', disabled: true })
              ),
              el('label', { className: 'daily-report-control' }, el('span', { text: '统计范围' }),
                el('select', { id: 'feishu-daily-range', disabled: true },
                  el('option', { value: 'today', text: '今日' }),
                  el('option', { value: 'yesterday', text: '昨日' }),
                  el('option', { value: 'last3Days', text: '近3天' }),
                  el('option', { value: 'last7Days', text: '近7天' })
                )
              )
            )
          ),
          el('div', { className: 'panel-actions' },
            Button({ type: 'submit', label: '保存通知设置', variant: 'primary', size: 'sm' })
          )
        )
      )
    );

    const accountPanel = el('div', { className: 'settings-tab-panel', dataset: { settingsPanel: 'account' }, hidden: true },
      el('div', { className: 'config-section' },
        el('div', { className: 'config-body stack' },
          el('div', { className: 'account-settings-identity' },
            el('div', {}, el('span', { className: 'muted', text: '当前账号' }), el('strong', { id: 'account-settings-name', text: '-' })),
            el('div', {}, el('span', { className: 'muted', text: '到期时间' }), el('strong', { id: 'account-settings-expiry', text: '-' }))
          ),
          el('details', { className: 'account-settings-card', open: true },
            el('summary', { text: '修改密码' }),
            el('form', { id: 'account-password-form', className: 'config-body stack' },
              StackField({ label: '旧密码', control: el('input', { id: 'account-old-password', type: 'password', required: true, placeholder: '请输入旧密码', attrs: { autocomplete: 'current-password', minlength: '6', maxlength: '20' } }) }),
              StackField({ label: '新密码', control: el('input', { id: 'account-new-password', type: 'password', required: true, placeholder: '请输入 6-20 位新密码', attrs: { autocomplete: 'new-password', minlength: '6', maxlength: '20' } }) }),
              StackField({ label: '确认新密码', control: el('input', { id: 'account-confirm-password', type: 'password', required: true, placeholder: '请再次输入新密码', attrs: { autocomplete: 'new-password', minlength: '6', maxlength: '20' } }) }),
              el('div', { className: 'actions' }, Button({ type: 'submit', label: '确认修改', variant: 'primary', size: 'sm' }))
            ),
            el('p', { id: 'account-password-status', className: 'panel-inline-status muted', attrs: { role: 'status' } })
          ),
          el('details', { className: 'account-settings-card' },
            el('summary', { text: '邀请码激活' }),
            el('form', { id: 'account-invite-form', className: 'config-body stack' },
              StackField({ label: '当前账号密码', control: el('input', { id: 'account-invite-password', type: 'password', required: true, placeholder: '请输入当前账号密码', attrs: { autocomplete: 'current-password', minlength: '6', maxlength: '20' } }) }),
              StackField({ label: '邀请码', control: el('input', { id: 'account-invite-code', required: true, placeholder: '请输入邀请码', attrs: { maxlength: '128' } }) }),
              el('div', { className: 'actions' }, Button({ type: 'submit', label: '激活邀请码', variant: 'primary', size: 'sm' }))
            )
          ),
          el('details', { id: 'account-unbind-panel', className: 'account-settings-card' },
            el('summary', { text: '解绑当前设备' }),
            el('form', { id: 'account-unbind-form', className: 'config-body stack' },
              el('ul', { className: 'muted unbind-rules-list' },
                el('li', { id: 'unbind-rule-deduct', text: '每次解绑扣除 2 小时有效期。' }),
                el('li', { id: 'unbind-rule-interval', text: '两次解绑至少间隔 30 分钟。' }),
                el('li', { id: 'unbind-rule-limit', text: '24 小时内最多解绑 3 次。' })
              ),
              StackField({ label: '登录密码', control: el('input', { id: 'account-unbind-password', type: 'password', required: true, placeholder: '请输入当前账号密码', attrs: { autocomplete: 'current-password', minlength: '6', maxlength: '20' } }) }),
              el('div', { className: 'actions' }, Button({ type: 'submit', label: '立即解绑', variant: 'danger', size: 'sm' }))
            )
          )
        )
      )
    );

    const developerOptions = el('div', { id: 'developer-options', className: 'developer-options', hidden: true },
      el('h3', { text: '开发者选项' }),
      el('label', { className: 'checkbox-row diagnostics-option' },
        el('span', { text: '显示诊断信息' }),
        Switch({ id: 'show-account-diagnostics' })
      )
    );

    host.replaceChildren(header, globalPanel, notificationsPanel, accountPanel, developerOptions);
  }

  mountSettingsComponent();

  const autoPauseControls = [...document.querySelectorAll('[data-auto-pause-live]')];

  function syncAutoPauseControls(checked) {
    for (const input of autoPauseControls) input.checked = checked;
  }

  function unlockDeveloperOptions(openDrawer = false) {
    const devBox = get('developer-options');
    if (devBox) devBox.hidden = false;
    if (openDrawer && authenticated && get('diagnostics').hidden) openSettingsDrawer();
  }

  function syncDiagnosticsFields(settings) {
    for (const [id, field] of Object.entries(diagnosticsToggles)) {
      get(id).checked = field === 'retryOnStartBrowserError' ? settings?.[field] !== false : settings?.[field] === true;
    }
    syncAutoPauseControls(settings?.autoPauseLive !== false);
    for (const [id, field] of Object.entries(diagnosticsSeconds)) {
      const seconds = settings?.[field];
      get(id).value = Number.isSafeInteger(seconds) && seconds >= 1 && seconds <= 300 ? seconds : '';
    }
    for (const [id, field] of Object.entries(diagnosticsActions)) {
      const select = get(id);
      const action = settings?.[field];
      select.value = [...select.options].some(option => option.value === action) ? action : 'stop-close';
    }
    for (const [id, field] of Object.entries(diagnosticsTags)) {
      get(id).checked = settings?.[field] !== false;
    }
  }

  function renderDiagnostics(settings) {
    diagnosticsState = templateObject(settings) ? { ...settings } : {};
    syncDiagnosticsFields(diagnosticsState);
    if (diagnosticsState.enabled === true) unlockDeveloperOptions(false);
    get('show-account-diagnostics').checked = diagnosticsState.enabled === true;
  }

  function syncDailyReportDisabled(ready = true) {
    const enabled = ready && get('feishu-daily-report').checked;
    get('feishu-daily-time').disabled = !enabled;
    get('feishu-daily-range').disabled = !enabled;
  }

  function setNotificationSoundControls(ready) {
    for (const id of Object.keys(notificationCheckboxes)) get(id).disabled = !ready;
    get('feishu-notification-webhook').disabled = !ready;
    syncDailyReportDisabled(ready);
    get('notification-sounds-form').querySelector('[type=submit]').disabled = !ready;
  }

  const notificationSoundPrefs = { playWinSound: false, playErrorSound: false };
  const notificationSoundUrls = { playWinSound: './win.mp3', playErrorSound: './error.mp3' };
  const notificationAudioCache = {};

  function applyNotificationSoundPrefs(sounds) {
    for (const key of ['playWinSound', 'playErrorSound']) {
      notificationSoundPrefs[key] = Boolean(sounds?.[key]);
      if (!notificationSoundPrefs[key] && notificationAudioCache[key]) {
        notificationAudioCache[key].pause();
        notificationAudioCache[key].currentTime = 0;
      }
    }
  }

  function playTaskSound(kind) {
    if (!authenticated || !notificationSoundPrefs[kind] || !notificationSoundUrls[kind]) return;
    try {
      const audio = notificationAudioCache[kind] || (notificationAudioCache[kind] = new Audio(notificationSoundUrls[kind]));
      if (!audio.paused) return;
      audio.currentTime = 0;
      audio.play().catch(() => {});
    } catch { /* ignore */ }
  }
  window.playTaskSound = playTaskSound;

  async function refreshNotificationSoundPrefs() {
    if (!authenticated) return;
    try {
      applyNotificationSoundPrefs(await invoke('getNotificationSettings'));
    } catch { /* ignore */ }
  }
  window.refreshNotificationSoundPrefs = refreshNotificationSoundPrefs;

  function renderNotificationSounds(sounds) {
    applyNotificationSoundPrefs(sounds);
    for (const [id, key] of Object.entries(notificationCheckboxes)) get(id).checked = sounds[key] === true;
    get('feishu-notification-webhook').value = sounds.feishuWebhook ?? '';
    get('feishu-daily-time').value = /^([01]\d|2[0-3]):[0-5]\d$/.test(sounds.dailyReportTime ?? '') ? sounds.dailyReportTime : '20:00';
    const range = get('feishu-daily-range');
    range.value = Array.from(range.options).some(option => option.value === sounds.dailyReportRange) ? sounds.dailyReportRange : 'today';
    setNotificationSoundControls(true);
  }

  function setDiagnosticsControls(ready) {
    for (const field of get('diagnostics-form').elements) field.disabled = !ready;
    for (const input of autoPauseControls) input.disabled = !ready;
    get('clear-exception-tags').disabled = !ready;
  }

  async function loadDiagnostics() {
    const generation = ++diagnosticsReadGeneration;
    if (!diagnosticsLoaded) setDiagnosticsControls(false);
    const settings = await invoke('getDiagnostics');
    if (!authenticated || generation !== diagnosticsReadGeneration) return null;
    renderDiagnostics(settings);
    diagnosticsLoaded = true;
    setDiagnosticsControls(true);
    return { ...diagnosticsState };
  }

  async function loadNotificationSettings() {
    await run(null, null, async () => {
      renderNotificationSounds(await invoke('getNotificationSettings'));
    });
  }

  function resetSettingsView() {
    applyNotificationSoundPrefs({});
    diagnosticsReadGeneration++;
    diagnosticsLoaded = false;
    setDiagnosticsControls(false);
    renderDiagnostics({});
    get('notification-sounds-form').reset();
    setNotificationSoundControls(false);
    get('account-password-form').reset();
    get('account-invite-form')?.reset();
    get('account-unbind-form')?.reset();
    message('account-password-status', '');
  }

  function ensureDiagnosticsLoaded() {
    return loadDiagnostics();
  }

  async function loadUnbindRules() {
    try {
      const rule = await invoke('unbindRule');
      if (rule && typeof rule === 'object') unbindRuleState = { ...unbindRuleState, ...rule };
      get('unbind-rule-deduct').textContent = `每次解绑扣除 ${unbindRuleState.deductHours} 小时有效期。`;
      get('unbind-rule-interval').textContent = `两次解绑至少间隔 ${unbindRuleState.minIntervalMinutes} 分钟。`;
      get('unbind-rule-limit').textContent = `${unbindRuleState.windowHours} 小时内最多解绑 ${unbindRuleState.maxCount} 次。`;
    } catch { /* ignore */ }
  }

  window.openSettingsDrawer = openSettingsDrawer;
  window.closeSettingsDrawer = closeSettingsDrawer;
  window.openSettingsTab = openSettingsTab;
  window.resetSettingsView = resetSettingsView;
  window.ensureDiagnosticsLoaded = ensureDiagnosticsLoaded;
  window.loadDiagnosticsSettings = loadDiagnostics;
  window.loadNotificationSettings = loadNotificationSettings;
  window.currentDiagnosticsSettings = () => ({ ...diagnosticsState });

  get('feishu-daily-report').addEventListener('change', () => syncDailyReportDisabled(true));
  for (const card of document.querySelectorAll('.account-settings-card')) {
    card.addEventListener('toggle', () => {
      if (!card.open) return;
      for (const other of document.querySelectorAll('.account-settings-card')) {
        if (other !== card) other.open = false;
      }
      if (card.id === 'account-unbind-panel' && authenticated) void loadUnbindRules();
    });
  }

  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !get('diagnostics').hidden) closeSettingsDrawer();
    if (event.ctrlKey && event.altKey && event.metaKey && event.key.toLowerCase() === 'x') {
      event.preventDefault();
      unlockDeveloperOptions(true);
    }
  });

  get('show-account-diagnostics').addEventListener('change', event => {
    const enabled = event.currentTarget.checked;
    diagnosticsState.enabled = enabled;
    void invoke('saveDiagnostics', { value: diagnosticsState }).catch(error => {
      event.currentTarget.checked = !enabled;
      diagnosticsState.enabled = !enabled;
      showToast(error.message || '保存开发者选项失败', true);
    });
  });

  get('clear-exception-tags').addEventListener('click', async event => {
    const target = event.currentTarget;
    const confirmed = await ZUI.confirm({
      title: '确定删除所有异常标签？',
      okText: '删除',
      cancelText: '取消',
      danger: true,
    });
    if (!confirmed) return;
    void run(target, null, async () => {
      const res = unwrap(await window.mygo.call('Workspace.ClearExceptionTags'));
      if (typeof window.refreshTaskAccounts === 'function') await window.refreshTaskAccounts();
      const removed = Number(res?.removed) || 0;
      showToast(removed > 0 ? `已删除所有异常标签（${removed} 个）` : '已删除所有异常标签');
    });
  });

  get('account-password-form').addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    void run(submit, 'account-password-status', async () => {
      const oldPassword = get('account-old-password').value;
      const newPassword = get('account-new-password').value;
      const confirmPassword = get('account-confirm-password').value;
      if (oldPassword.length < 6 || oldPassword.length > 20) throw new Error('旧密码长度在 6 到 20 个字符');
      if (newPassword.length < 6 || newPassword.length > 20) throw new Error('新密码长度在 6 到 20 个字符');
      if (newPassword !== confirmPassword) throw new Error('两次输入的新密码不一致');
      await invoke('changePassword', { oldPassword, newPassword });
      clearRememberedPasswordOnly();
      get('account-password-form').reset();
      closeSettingsDrawer();
      showToast('密码修改成功，请使用新密码重新登录');
      showAuth('密码修改成功，请使用新密码重新登录');
    });
  });

  get('account-invite-form')?.addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    void run(submit, null, async () => {
      const password = get('account-invite-password').value;
      const inviteCode = get('account-invite-code').value.trim();
      if (password.length < 6 || password.length > 20) throw new Error('密码长度在 6 到 20 个字符');
      if (!inviteCode || inviteCode.length > 128) throw new Error('请输入有效的邀请码');
      const updated = await invoke('activateInvite', { password, inviteCode });
      get('account-invite-form').reset();
      if (updated?.expireTime) updateCurrentUserMeta({ expireTime: updated.expireTime });
      showToast('邀请码激活成功');
    });
  });

  get('account-unbind-form')?.addEventListener('submit', async event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    const password = get('account-unbind-password').value;
    if (password.length < 6 || password.length > 20) { showToast('请输入当前账号密码', true); return; }
    const deductText = unbindRuleState.deductHours > 0
      ? `扣除 ${unbindRuleState.deductHours} 小时有效期`
      : '不扣除有效期';
    const confirmed = await ZUI.confirm({
      title: '解除设备绑定',
      content: `确认解除账号的设备绑定？解绑成功后${deductText}，当前登录会话将失效。`,
      okText: '确认解绑',
      cancelText: '取消',
      danger: true,
    });
    if (!confirmed) return;
    void run(submit, null, async () => {
      try {
        await invoke('unbindDevice', { password, ruleVersion: unbindRuleState.ruleVersion });
      } catch (error) {
        if (error?.code === 409) {
          await loadUnbindRules();
          showToast('解绑规则已更新，请重新确认', true);
          return;
        }
        throw error;
      }
      get('account-unbind-form').reset();
      closeSettingsDrawer();
      showToast('设备解绑成功，请重新登录');
      showAuth('设备解绑成功，请重新登录');
    });
  });

  get('notification-sounds-form').addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    void run(submit, null, async () => {
      const webhook = get('feishu-notification-webhook').value.trim();
      if (webhook) {
        let parsed;
        try { parsed = new URL(webhook); } catch { throw new Error('请输入有效的 HTTPS Webhook 地址'); }
        if (parsed.protocol !== 'https:') throw new Error('Webhook 地址必须使用 HTTPS');
      }
      const settings = {
        feishuWebhook: webhook,
        dailyReportTime: get('feishu-daily-time').value,
        dailyReportRange: get('feishu-daily-range').value,
      };
      for (const [id, key] of Object.entries(notificationCheckboxes)) settings[key] = get(id).checked;
      renderNotificationSounds(await invoke('saveNotificationSettings', settings));
      showToast('通知设置已保存');
    });
  });

  for (const [id, field] of Object.entries(diagnosticsToggles)) {
    get(id).addEventListener('change', event => { diagnosticsState[field] = event.currentTarget.checked; });
  }
  for (const input of autoPauseControls) {
    input.addEventListener('change', event => {
      const checked = event.currentTarget.checked;
      diagnosticsState.autoPauseLive = checked;
      syncAutoPauseControls(checked);
    });
  }
  for (const [id, field] of Object.entries(diagnosticsSeconds)) {
    const input = get(id);
    input.addEventListener('change', () => {
      if (input.value === '') { delete diagnosticsState[field]; return; }
      const seconds = input.valueAsNumber;
      if (!Number.isSafeInteger(seconds) || seconds < 1 || seconds > 300) {
        showToast('超时时间须为 1–300 的整数秒', true);
        return;
      }
      diagnosticsState[field] = seconds;
    });
  }
  for (const [id, field] of Object.entries(diagnosticsActions)) {
    const select = get(id);
    select.addEventListener('change', () => { diagnosticsState[field] = select.value; });
  }
  for (const [id, field] of Object.entries(diagnosticsTags)) {
    get(id).addEventListener('change', event => { diagnosticsState[field] = event.currentTarget.checked; });
  }
  get('diagnostics-form').addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    void run(submit, null, async () => {
      const saved = await invoke('saveDiagnostics', { value: diagnosticsState });
      renderDiagnostics(saved);
      showToast('全局设置已保存');
    });
  });

  ZApp.registerReset(resetSettingsView);
})();
