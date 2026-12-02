'use strict';

(function () {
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
  const autoPauseControls = [...document.querySelectorAll('[data-auto-pause-live]')];

  function syncAutoPauseControls(checked) {
    for (const input of autoPauseControls) input.checked = checked;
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

  function renderNotificationSounds(sounds) {
    for (const [id, key] of Object.entries(notificationCheckboxes)) get(id).checked = sounds[key] === true;
    get('feishu-notification-webhook').value = sounds.feishuWebhook ?? '';
    get('feishu-daily-time').value = /^([01]\d|2[0-3]):[0-5]\d$/.test(sounds.dailyReportTime ?? '') ? sounds.dailyReportTime : '20:00';
    const range = get('feishu-daily-range');
    range.value = Array.from(range.options).some(option => option.value === sounds.dailyReportRange) ? sounds.dailyReportRange : 'today';
    setNotificationSoundControls(true);
  }

  function syncDiagnosticsFields(settings) {
    for (const [id, field] of Object.entries(diagnosticsToggles)) {
      get(id).checked = field === 'retryOnStartBrowserError'
        ? settings?.[field] !== false
        : settings?.[field] === true;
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

  async function patchDiagnosticsSettings(patch) {
    if (!diagnosticsLoaded && authenticated) {
      await loadDiagnostics();
    }
    const next = { ...diagnosticsState, ...(templateObject(patch) ? patch : {}) };
    const saved = await invoke('saveDiagnostics', { value: next });
    renderDiagnostics(saved);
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

  function unlockDeveloperOptions(openDrawer = false) {
    const devBox = get('developer-options');
    if (devBox) devBox.hidden = false;
    if (openDrawer && authenticated && get('diagnostics').hidden) openSettingsDrawer();
  }

  window.resetSettingsView = resetSettingsView;
  window.ensureDiagnosticsLoaded = ensureDiagnosticsLoaded;
  window.loadDiagnosticsSettings = loadDiagnostics;
  window.patchDiagnosticsSettings = patchDiagnosticsSettings;
  window.loadNotificationSettings = loadNotificationSettings;
  window.currentDiagnosticsSettings = () => ({ ...diagnosticsState });

  get('feishu-daily-report').addEventListener('change', () => syncDailyReportDisabled(true));

  function openSettingsTab(tab) {
    for (const button of document.querySelectorAll('[data-settings-tab]')) {
      button.setAttribute('aria-selected', String(button.dataset.settingsTab === tab));
    }
    for (const panel of document.querySelectorAll('[data-settings-panel]')) {
      panel.hidden = panel.dataset.settingsPanel !== tab;
    }
  }

  for (const button of document.querySelectorAll('[data-settings-tab]')) {
    button.addEventListener('click', () => openSettingsTab(button.dataset.settingsTab));
  }

  for (const card of document.querySelectorAll('.account-settings-card')) {
    card.addEventListener('toggle', () => {
      if (!card.open) return;
      for (const other of document.querySelectorAll('.account-settings-card')) {
        if (other !== card) other.open = false;
      }
      if (card.id === 'account-unbind-panel' && authenticated) {
        void loadUnbindRules();
      }
    });
  }

  async function loadUnbindRules() {
    try {
      const rule = await invoke('unbindRule');
      if (rule && typeof rule === 'object') unbindRuleState = { ...unbindRuleState, ...rule };
      get('unbind-rule-deduct').textContent = `每次解绑扣除 ${unbindRuleState.deductHours} 小时有效期。`;
      get('unbind-rule-interval').textContent = `两次解绑至少间隔 ${unbindRuleState.minIntervalMinutes} 分钟。`;
      get('unbind-rule-limit').textContent = `${unbindRuleState.windowHours} 小时内最多解绑 ${unbindRuleState.maxCount} 次。`;
    } catch {
      // Keep default rules visible if refresh fails.
    }
  }

  window.openSettingsTab = openSettingsTab;

  get('show-account-diagnostics').addEventListener('change', event => {
    const enabled = event.currentTarget.checked;
    diagnosticsState.enabled = enabled;
    void invoke('saveDiagnostics', { value: diagnosticsState }).catch(error => {
      event.currentTarget.checked = !enabled;
      diagnosticsState.enabled = !enabled;
      showToast(error.message || '保存开发者选项失败', true);
    });
  });

  document.addEventListener('keydown', event => {
    if (event.ctrlKey && event.altKey && event.metaKey && event.key.toLowerCase() === 'x') {
      event.preventDefault();
      unlockDeveloperOptions(true);
    }
  });

  get('clear-exception-tags').addEventListener('click', event => {
    if (!window.confirm('确定删除所有异常标签？')) return;
    void run(event.currentTarget, null, async () => {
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

  get('account-unbind-form')?.addEventListener('submit', event => {
    event.preventDefault();
    const password = get('account-unbind-password').value;
    if (password.length < 6 || password.length > 20) {
      showToast('请输入当前账号密码', true);
      return;
    }
    if (!window.confirm(`确认解除账号的设备绑定？解绑成功后扣除 ${unbindRuleState.deductHours} 小时有效期，当前登录会话将失效。`)) return;
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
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
    get(id).addEventListener('change', event => {
      diagnosticsState[field] = event.currentTarget.checked;
    });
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
      if (input.value === '') {
        delete diagnosticsState[field];
        return;
      }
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
    select.addEventListener('change', () => {
      diagnosticsState[field] = select.value;
    });
  }
  for (const [id, field] of Object.entries(diagnosticsTags)) {
    get(id).addEventListener('change', event => {
      diagnosticsState[field] = event.currentTarget.checked;
    });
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
})();
