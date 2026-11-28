'use strict';

(function () {
  const diagnosticsToggles = {
    'auto-pause-live': 'autoPauseLive',
    'close-browser-after-draw': 'closeBrowserAfterBagOpen',
    'window-auto-arrange': 'windowAutoArrangeEnabled',
  };
  const arrangementNumberFields = {
    'arrange-start-x': ['startX', 0],
    'arrange-start-y': ['startY', 0],
    'arrange-width': ['width', 431],
    'arrange-height': ['height', 378],
    'arrange-columns': ['col', 5],
    'arrange-space-x': ['spaceX', 5],
    'arrange-space-y': ['spaceY', 5],
  };
  const diagnosticsSeconds = {
    'lottery-find-timeout': 'lotteryFindTimeoutSeconds',
    'red-bag-find-timeout': 'redBagFindTimeoutSeconds',
  };
  const diagnosticsActions = {
    'live-captcha-action': 'captchaAction',
    'live-offline-action': 'offlineAction',
    'lottery-insufficient-balance-action': 'insufficientBalanceAction',
  };
  const notificationCheckboxes = {
    'play-win-sound': 'playWinSound',
    'play-error-sound': 'playErrorSound',
    'feishu-notify-lottery-win': 'notifyLotteryWin',
    'feishu-notify-redbag-win': 'notifyRedBagWin',
    'feishu-notify-captcha': 'notifyOnCaptcha',
    'feishu-notify-offline': 'notifyOnOffline',
    'feishu-notify-insufficient-balance': 'notifyOnInsufficientBalance',
    'feishu-notify-schedule-start': 'notifyOnScheduleStart',
    'feishu-notify-schedule-end': 'notifyOnScheduleEnd',
    'feishu-notify-schedule-stats': 'notifyOnScheduleEndStatistics',
    'feishu-daily-report': 'dailyReportEnabled',
  };

  let diagnosticsLoaded = false;
  let diagnosticsReadGeneration = 0;

  function renderDiagnostics(settings) {
    get('diagnostics-value').value = JSON.stringify(settings, null, 2);
    syncDiagnosticsFields(settings);
  }

  function setNotificationSoundControls(ready) {
    for (const id of Object.keys(notificationCheckboxes)) get(id).disabled = !ready;
    get('feishu-notification-webhook').disabled = !ready;
    get('feishu-daily-time').disabled = !ready;
    get('feishu-daily-range').disabled = !ready;
    get('test-feishu-notification').disabled = !ready;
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
      get(id).checked = id === 'window-auto-arrange' ? Boolean(settings?.[field]) : settings?.[field] === true;
    }
    const bounds = settings?.windowBoundsConfig;
    for (const [id, [key, fallback]] of Object.entries(arrangementNumberFields)) {
      const input = get(id);
      const value = Number(bounds?.[key]);
      input.value = Number.isFinite(value) ? Math.min(Number(input.max), Math.max(Number(input.min), Math.round(value))) : fallback;
    }
    get('arrange-order').value = bounds?.orderBy === 'desc' ? 'desc' : 'asc';
    for (const [id, field] of Object.entries(diagnosticsSeconds)) {
      const seconds = settings?.[field];
      get(id).value = Number.isSafeInteger(seconds) && seconds > 0 ? seconds : '';
    }
    for (const [id, field] of Object.entries(diagnosticsActions)) {
      const select = get(id);
      const action = settings?.[field];
      select.value = [...select.options].some(option => option.value === action) ? action : 'stop-close';
    }
  }

  function setDiagnosticsControls(ready) {
    for (const field of get('diagnostics-form').elements) field.disabled = !ready;
  }

  async function loadDiagnostics() {
    const generation = ++diagnosticsReadGeneration;
    if (!diagnosticsLoaded) setDiagnosticsControls(false);
    const settings = await invoke('getDiagnostics');
    if (!authenticated || generation !== diagnosticsReadGeneration) return false;
    renderDiagnostics(settings);
    diagnosticsLoaded = true;
    setDiagnosticsControls(true);
    return true;
  }

  function resetSettingsView() {
    diagnosticsReadGeneration++;
    diagnosticsLoaded = false;
    setDiagnosticsControls(false);
    renderDiagnostics({});
    get('notification-sounds-form').reset();
    setNotificationSoundControls(false);
    get('store-key').value = '';
    get('store-value').value = 'null';
  }

  function ensureDiagnosticsLoaded() {
    if (diagnosticsLoaded) return Promise.resolve(true);
    return loadDiagnostics();
  }

  window.resetSettingsView = resetSettingsView;
  window.ensureDiagnosticsLoaded = ensureDiagnosticsLoaded;

  get('read-notification-sounds').addEventListener('click', event => run(event.currentTarget, 'workspace-message', async () => {
    renderNotificationSounds(await invoke('getNotificationSettings'));
    message('workspace-message', '通知设置已读取。');
  }));

  get('test-feishu-notification').addEventListener('click', event => run(event.currentTarget, 'workspace-message', async () => {
    await invoke('testFeishuNotification', {feishuWebhook: get('feishu-notification-webhook').value});
    message('workspace-message', '飞书测试消息已发送。');
  }));

  get('notification-sounds-form').addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    void run(submit, 'workspace-message', async () => {
      const settings = {
        feishuWebhook: get('feishu-notification-webhook').value,
        dailyReportTime: get('feishu-daily-time').value,
        dailyReportRange: get('feishu-daily-range').value,
      };
      for (const [id, key] of Object.entries(notificationCheckboxes)) settings[key] = get(id).checked;
      renderNotificationSounds(await invoke('saveNotificationSettings', settings));
      message('workspace-message', '通知设置已保存。');
    });
  });

  get('read-diagnostics').addEventListener('click', () => run(get('read-diagnostics'), 'workspace-message', async () => {
    if (await loadDiagnostics()) message('workspace-message', '设置已读取。');
  }));
  get('diagnostics-value').addEventListener('input', () => {
    try {
      syncDiagnosticsFields(parseJSON('diagnostics-value'));
    } catch {
      syncDiagnosticsFields();
    }
  });
  for (const [id, field] of Object.entries(diagnosticsToggles)) {
    get(id).addEventListener('change', event => {
      const input = event.currentTarget;
      try {
        const settings = parseJSON('diagnostics-value');
        if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
        settings[field] = input.checked;
        renderDiagnostics(settings);
        message('workspace-message', '');
      } catch (error) {
        input.checked = !input.checked;
        message('workspace-message', error.message, true);
      }
    });
  }
  for (const [id, [key]] of Object.entries({ ...arrangementNumberFields, 'arrange-order': ['orderBy'] })) {
    get(id).addEventListener('change', event => {
      const input = event.currentTarget;
      try {
        const settings = parseJSON('diagnostics-value');
        if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
        if (!input.validity.valid) throw new Error('请输入范围内的窗口排列参数。');
        const bounds = templateObject(settings.windowBoundsConfig) ? { ...settings.windowBoundsConfig } : {};
        if (input.value === '') delete bounds[key];
        else bounds[key] = input.type === 'number' ? input.valueAsNumber : input.value;
        settings.windowBoundsConfig = bounds;
        renderDiagnostics(settings);
        message('workspace-message', '');
      } catch (error) {
        message('workspace-message', error.message, true);
      }
    });
  }
  for (const [id, field] of Object.entries(diagnosticsSeconds)) {
    const input = get(id);
    input.addEventListener('change', () => {
      try {
        const settings = parseJSON('diagnostics-value');
        if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
        if (input.value === '') {
          delete settings[field];
        } else {
          const seconds = input.valueAsNumber;
          if (!Number.isSafeInteger(seconds) || seconds < 1) throw new Error('查找时间须为正整数秒。');
          settings[field] = seconds;
        }
        renderDiagnostics(settings);
        message('workspace-message', '');
      } catch (error) {
        message('workspace-message', error.message, true);
      }
    });
  }
  for (const [id, field] of Object.entries(diagnosticsActions)) {
    const select = get(id);
    select.addEventListener('change', () => {
      try {
        const settings = parseJSON('diagnostics-value');
        if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
        settings[field] = select.value;
        renderDiagnostics(settings);
        message('workspace-message', '');
      } catch (error) {
        message('workspace-message', error.message, true);
      }
    });
  }
  get('diagnostics-form').addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    void run(submit, 'workspace-message', async () => {
      await invoke('saveDiagnostics', { value: parseJSON('diagnostics-value') });
      message('workspace-message', '本地设置已保存。');
    });
  });
  get('storage-form').addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    void run(submit, 'workspace-message', async () => {
      await invoke('setValue', { key: get('store-key').value, value: parseJSON('store-value') });
      message('workspace-message', '数据已保存。');
    });
  });
  get('read-value').addEventListener('click', () => {
    if (!get('store-key').reportValidity()) return;
    void run(get('read-value'), 'workspace-message', async () => {
      get('store-value').value = JSON.stringify(await invoke('getValue', { key: get('store-key').value }), null, 2);
      message('workspace-message', '已读取；不存在的键返回 null。');
    });
  });
  get('delete-value').addEventListener('click', () => {
    if (!get('store-key').reportValidity() || !window.confirm(`确定删除键「${get('store-key').value}」？`)) return;
    void run(get('delete-value'), 'workspace-message', async () => {
      await invoke('deleteValue', { key: get('store-key').value });
      get('store-value').value = 'null';
      message('workspace-message', '数据已删除。');
    });
  });
})();
