'use strict';

const statusErrorKeywords = [
  '滑块', '掉线', '禁言', '看不到福袋', '未找到福袋', '余额不足',
  '浏览器被主动关闭', '浏览器断开连接', '意外退出', '线程清理失败',
  '窗口关闭失败', '任务异常', '启动浏览器失败', '失败',
];

async function removeTaskAccountWindows(windows) {
  if (windows.length === 0) {
    showToast('请勾选要移除的窗口', true);
    return;
  }
  const { cleanupFailed } = unwrap(await window.mygo.call('Workspace.RemoveTaskWindows', windows));
  if (!authenticated) return;
  for (const id of windows) removedTaskWindowIds.add(String(id));
  persistTaskAccountLoadState();
  syncAccountWorkspaceView();
  updateTaskAccountControls();
  showToast(`已移除 ${windows.length} 个窗口并停止任务`, cleanupFailed);
  await refreshLiveLotteryTask();
}

const previousTaskAudioState = new Map();

function inspectTaskSounds(task) {
  const members = liveLotteryMembers(task);
  let shouldWin = false;
  let shouldError = false;
  const activeIds = new Set();
  for (const m of members) {
    const key = String(m.windowId ?? m.id ?? '');
    if (!key) continue;
    activeIds.add(key);
    const totalWins = (Number(m.winningCount) || 0) + (Number(m.redBagWinningCount) || 0);
    const msg = String(m.message || '');
    const isErr = !msg.includes('任务完成') && (
      ['failed', 'unconfirmed'].includes(m.status) ||
      statusErrorKeywords.some(kw => msg.includes(kw))
    );
    const prev = previousTaskAudioState.get(key);
    if (prev) {
      if (totalWins > prev.totalWins || (m.status === 'won' && prev.status !== 'won')) shouldWin = true;
      if (isErr && (!prev.isErr || (msg && msg !== prev.msg))) shouldError = true;
    }
    previousTaskAudioState.set(key, { totalWins, status: m.status, isErr, msg });
  }
  for (const key of [...previousTaskAudioState.keys()]) {
    if (!activeIds.has(key)) previousTaskAudioState.delete(key);
  }
  if (shouldWin) window.playTaskSound?.('playWinSound');
  if (shouldError) window.playTaskSound?.('playErrorSound');
}

function showLiveLotteryTask(task) {
  liveLotteryTask = task;
  if (task) inspectTaskSounds(task);
  else previousTaskAudioState.clear();
  updateTaskAccountControls();
}

async function refreshLiveLotteryTask() {
  clearTimeout(liveLotteryPoll);
  const generation = ++liveLotteryGeneration;
  try {
    const response = await window.mygo.call('Workspace.LiveLotteryRunStatus');
    const task = unwrap(response);
    if (generation !== liveLotteryGeneration) return;
    showLiveLotteryTask(task);
  } catch (error) {
    if (generation !== liveLotteryGeneration) return;
    showToast(error.message || '无法读取直播任务状态。', true);
  }
  if (authenticated && liveLotteryActive()) liveLotteryPoll = setTimeout(refreshLiveLotteryTask, 1500);
}

function updateTaskAccountControls() {
  const locked = busy;
  if (get('task-account-open')) get('task-account-open').disabled = locked;
  if (get('remove-task-windows')) get('remove-task-windows').disabled = locked;
  if (get('bind-window-template')) get('bind-window-template').disabled = locked;
  if (get('start-live-lottery')) get('start-live-lottery').disabled = locked;
  if (get('stop-selected-live-lottery')) get('stop-selected-live-lottery').disabled = locked;
  if (typeof syncBackpackCleanControls === 'function') syncBackpackCleanControls();
  for (const input of get('task-account-groups')?.querySelectorAll('input[name="task-account-group"]') ?? []) {
    input.disabled = locked || input.dataset.empty === 'true';
  }
  for (const input of get('account-grid-rows')?.querySelectorAll('input[name="task-account-window"]') ?? []) {
    input.disabled = locked;
  }
  syncAccountWorkspaceView();
}

function populateBagSyncTemplates(select, selected) {
  const choices = availableTemplates.filter(template => templateObject(template.payload));
  select.replaceChildren(...choices.map(template => {
    const isRed = template.payload.taskType?.value === 'redBag';
    return new Option(`${isRed ? '红包 · ' : '福袋 · '}${template.name}`, String(template.id));
  }));
  const current = choices.find(template => String(template.id) === selected) ?? choices[0];
  select.value = current ? String(current.id) : '';
  return choices.length;
}

function syncTestBagStartChoices() {
  const select = get('test-bag-start-template');
  if (!select) return;
  const choices = populateBagSyncTemplates(select, select.value);
  if (!choices) select.replaceChildren(new Option('请选择任务模板', ''));
  updateTestBagStartControls();
}

function updateTestBagStartControls() {
  const select = get('test-bag-start-template');
  if (!select) return;
  select.disabled = !select.value;
  if (get('edit-selected-template')) get('edit-selected-template').disabled = !select.value;
  updateTaskAccountControls();
}

function taskWindowCheckbox(windowID) {
  return [...get('account-grid-rows').querySelectorAll('input[name="task-account-window"]')]
    .find(input => input.value === String(windowID));
}

function showTaskAccountContextMenu(event, context) {
  event.preventDefault();
  event.stopPropagation();
  const items = context.contextType === 'group'
    ? [
        { label: '加载窗口', action: 'group-load' },
        { label: '移除窗口', action: 'group-remove' },
      ]
    : [
        { label: '打开窗口', action: 'open' },
        { label: '开始任务', action: 'start' },
        { label: '停止任务', action: 'stop' },
        { label: '移除窗口', action: 'remove' },
      ];
  void (async () => {
    try {
      const res = unwrap(await window.mygo.call('Workspace.ShowContextMenu', items));
      if (res?.action) void runTaskAccountContextAction(context, res.action);
    } catch { /* ignore */ }
  })();
}

async function runTaskAccountContextAction(context, action) {
  if (!authenticated || busy) return;
  if (context.contextType === 'group') {
    if (action === 'group-load') {
      const checkbox = [...get('task-account-groups').querySelectorAll('input[name="task-account-group"]')]
        .find(input => input.value === String(context.group.id));
      if (!checkbox) { showToast('分组已不存在，请刷新分组列表', true); return; }
      checkbox.checked = true;
      if (loadTaskAccountGroups({ append: true, groupIds: [context.group.id] })) {
        showToast(`已加载分组「${context.group.name}」的窗口`);
      }
      return;
    }
    if (action === 'group-remove') {
      const windows = loadedTaskAccountWindows()
        .filter(entry => String(entry.group.id) === String(context.group.id))
        .map(entry => entry.window.id);
      if (windows.length === 0) { showToast('该分组未加载', true); return; }
      await run(null, null, () => removeTaskAccountWindows(windows));
    }
    return;
  }
  if (action === 'open') {
    await run(null, null, async () => {
      const result = unwrap(await window.mygo.call('Workspace.OpenAccountBrowser', context.window.id));
      if (result?.success !== true) throw new Error(result?.msg || result?.message || '打开窗口失败');
      if (result.focused === false) {
        showToast(`窗口 ${context.window.name} 已打开，但置前台失败：${result.focusError || '未知错误'}`, true);
        return;
      }
      showToast(`窗口 ${context.window.name} 已打开/唤醒并置前台`);
    });
    return;
  }
  if (action === 'start') {
    const checkbox = taskWindowCheckbox(context.window.id);
    if (!checkbox) { showToast('窗口已不存在，请重新加载窗口列表', true); return; }
    startLiveTaskSelection([checkbox]);
    return;
  }
  if (action === 'stop') {
    const checkbox = taskWindowCheckbox(context.window.id);
    await stopLiveTaskSelection(checkbox ? [checkbox] : []);
    return;
  }
  if (action === 'remove') {
    await run(null, null, () => removeTaskAccountWindows([context.window.id]));
  }
}

function renderTaskAccounts(catalog) {
  restoreTaskAccountLoadState();
  taskAccountCatalog = Array.isArray(catalog) ? catalog : [];
  const knownGroups = new Set(taskAccountCatalog.map(group => String(group.id)));
  loadedTaskAccountGroupIds = loadedTaskAccountGroupIds.filter(id => knownGroups.has(String(id)));
  persistTaskAccountLoadState();

  const container = get('task-account-groups');
  if (container) {
    if (taskAccountCatalog.length === 0) {
      container.replaceChildren(ZUI.el('div', { className: 'group-empty', text: '暂无分组，请先刷新' }));
    } else {
      const loadedSet = new Set(loadedTaskAccountGroupIds.map(String));
      container.replaceChildren(...taskAccountCatalog.map(group => {
        const selectGroup = ZUI.el('input', {
          type: 'checkbox',
          name: 'task-account-group',
          value: String(group.id),
          checked: loadedSet.has(String(group.id)),
          disabled: (group.windows?.length ?? 0) === 0 || busy,
          dataset: { empty: String((group.windows?.length ?? 0) === 0) },
        });
        return ZUI.el('label', {
          className: 'task-account-group group-table__row',
          dataset: { groupId: String(group.id) },
          attrs: { role: 'row' },
          on: { contextmenu: event => showTaskAccountContextMenu(event, { contextType: 'group', group }) },
        },
          selectGroup,
          ZUI.el('span', { className: 'group-table__name', title: group.name, text: group.name }),
          ZUI.el('span', { className: 'group-table__count', text: `(${group.windows?.length ?? 0})` })
        );
      }));
    }
  }
  updateTaskAccountControls();
  if (typeof renderBackpackAccounts === 'function') renderBackpackAccounts();
}

async function refreshTaskAccounts() {
  const generation = ++taskAccountGeneration;
  try {
    let catalog;
    let statusUpdated = false;
    try {
      const synced = unwrap(await window.mygo.call('Workspace.SyncBrowserCatalog'));
      if (generation !== taskAccountGeneration || !authenticated) return;
      if (Array.isArray(synced?.groups)) {
        catalog = synced.groups;
        showBrowserRuntimeStatus(synced.available === true, synced.message || (synced.available ? '连接成功' : '尚未检测'), synced.baseUrl || '');
        statusUpdated = true;
      }
    } catch { /* fall back to local catalog */ }
    if (!catalog) {
      catalog = await invoke('listBrowserGroups');
      if (generation !== taskAccountGeneration || !authenticated) return;
    }
    renderTaskAccounts(catalog);
    if (!statusUpdated && !get('task-board').hidden) void checkBrowserRuntime();
  } catch (error) {
    if (generation === taskAccountGeneration && authenticated) showToast(error.message, true);
  }
}
window.refreshTaskAccounts = refreshTaskAccounts;

function syncAccountWorkspaceView() {
  resolveTaskWindowTemplates();
  const tbody = get('account-grid-rows');
  const selectedIds = new Set(selectedTaskAccounts().map(input => input.value));
  const members = liveLotteryMembers(liveLotteryTask);
  const memberByWindow = new Map(members.map(member => [String(member.windowId), member]));
  const loaded = loadedTaskAccountWindows();
  const accountStatKeys = [
    'lotteryParticipationCount', 'winningCount', 'totalDiamonds', 'spendDiamond',
    'redBagParticipationCount', 'redBagWinningCount', 'redBagTotalDiamonds', 'redBagSpendDiamond',
  ];
  const accountStats = win => {
    const member = memberByWindow.get(String(win.id));
    return Object.fromEntries(accountStatKeys.map(key => {
      const value = Number(member?.[key] ?? win[key] ?? 0);
      return [key, Number.isFinite(value) ? value : 0];
    }));
  };
  const loadedStats = loaded.map(entry => ({ ...entry, stats: accountStats(entry.window) }));
  const rows = [];
  const cell = (value, className = '') => ZUI.el('td', { className, text: value });

  for (const [index, { group, window: win }] of loaded.entries()) {
    const winId = String(win.id);
    const member = memberByWindow.get(winId);
    if (member && liveLotteryMemberActive(member)) win.localStopped = false;
    const stats = accountStats(win);
    const tr = document.createElement('tr');
    tr.dataset.windowId = winId;
    tr.classList.toggle('is-selected', selectedIds.has(winId));
    tr.addEventListener('click', event => {
      if (event.target.closest('input,select,button,a,label')) return;
      const checkbox = tr.querySelector('input[name="task-account-window"]');
      if (checkbox && !checkbox.disabled) {
        checkbox.checked = !checkbox.checked;
        checkbox.dispatchEvent(new Event('change', { bubbles: true }));
      }
    });
    tr.addEventListener('contextmenu', event => {
      showTaskAccountContextMenu(event, { contextType: 'window', group, window: win });
    });

    const selectCell = ZUI.el('td', { className: 'col-select' }, ZUI.el('input', {
      type: 'checkbox',
      name: 'task-account-window',
      value: winId,
      checked: selectedIds.has(winId),
      dataset: {
        templateId: win.templateId ? String(win.templateId) : undefined,
        boundTemplateId: win.boundTemplateId ? String(win.boundTemplateId) : undefined,
      },
    }));

    const templateSelect = ZUI.el('select', {
      className: 'cell-template-select',
      disabled: busy,
      attrs: { 'aria-label': `${win.name} 的任务模板` },
      on: {
        click: event => event.stopPropagation(),
        change: () => {
          const templateID = Number(templateSelect.value);
          if (!templateID) { templateSelect.value = win.templateId ? String(win.templateId) : ''; return; }
          void run(templateSelect, null, async () => {
            await invoke('bindWindowTaskTemplate', { windowIds: [win.id], templateId: templateID });
            win.templateId = templateID;
            win.templateName = availableTemplates.find(template => template.id === templateID)?.name;
            const cache = readTaskWindowTemplateCache();
            cache[win.id] = templateID;
            writeTaskWindowTemplateCache(cache);
            const tpl = availableTemplates.find(item => item.id === templateID);
            if (tpl && typeof syncTemplateWithRunning === 'function') await syncTemplateWithRunning(tpl);
            syncAccountWorkspaceView();
          });
        },
      },
    });
    const knownTemplate = availableTemplates.find(template => String(template.id) === String(win.templateId));
    for (const template of availableTemplates) {
      const isRed = templateObject(template.payload)?.taskType?.value === 'redBag';
      templateSelect.append(new Option(`${isRed ? '红包 · ' : '福袋 · '}${template.name}`, String(template.id)));
    }
    if (win.templateId && !knownTemplate && win.templateName) {
      templateSelect.append(new Option(win.templateName, String(win.templateId)));
    }
    templateSelect.value = win.templateId ? String(win.templateId) : '';

    let stateText = member ? (member.message || ({
      waiting: member.queued ? '排队中' : '等待直播间',
      prepared: '等待参与',
      joined: '等待开奖',
      won: '已中奖',
      lost: '未中奖',
      unconfirmed: '开奖未确认',
      failed: '任务失败',
      stopped: '已停止任务',
      completed: '任务完成',
    }[member.status] ?? member.status)) : (win.localStopped ? '已停止任务' : '等待启动任务');
    if (member?.progress?.fill && liveLotteryMemberActive(member) && !stateText.startsWith('休息中：')) {
      stateText = `休息中：${stateText}`;
    }
    const isErr = !stateText.includes('任务完成') && (
      ['failed', 'unconfirmed'].includes(member?.status) ||
      statusErrorKeywords.some(kw => stateText.includes(kw))
    );
    const tone = isErr ? 'error' : member && (liveLotteryMemberActive(member) || member.status === 'won') ? 'running' : 'neutral';

    let countdown = '-';
    const endTime = Number(member?.endTime);
    if (member && liveLotteryMemberActive(member) && Number.isFinite(endTime) && endTime > 0) {
      countdown = formatCountdownMMSS((endTime * 1000 - Date.now()) / 1000);
    }

    const wallet = Number(win.walletDiamonds || 0);
    tr.append(
      selectCell,
      cell(String(win.seq || index + 1), 'col-seq'),
      cell(win.name),
      cell(group.name),
      ZUI.el('td', {}, templateSelect),
      ZUI.el('td', {}, ZUI.StatusBadge({ text: stateText, tone })),
      cell(countdown, 'col-num col-countdown'),
      cell(Number.isFinite(wallet) ? String(win.walletDiamonds || 0) : '0', 'col-num'),
      cell(String(stats.lotteryParticipationCount), 'col-num'),
      cell(String(stats.winningCount), 'col-num'),
      cell(String(stats.totalDiamonds), 'col-num col-earned'),
      cell(String(stats.spendDiamond), 'col-num'),
      cell(String(stats.redBagParticipationCount), 'col-num'),
      cell(String(stats.redBagWinningCount), 'col-num'),
      cell(String(stats.redBagTotalDiamonds), 'col-num col-earned'),
      cell(String(stats.redBagSpendDiamond), 'col-num')
    );
    rows.push(tr);
  }

  if (tbody) {
    const active = document.activeElement;
    const editingRowSelect = active && tbody.contains(active) && active.classList?.contains('cell-template-select');
    if (rows.length === 0) {
      tbody.replaceChildren(ZUI.el('tr', { className: 'ag-empty-row' }, ZUI.el('td', { colSpan: 16, text: '暂无数据' })));
    } else if (!editingRowSelect) {
      tbody.replaceChildren(...rows);
    }
  }

  const selectAll = get('account-grid-select-all');
  if (selectAll) {
    const checkedCount = loaded.filter(e => selectedIds.has(String(e.window.id))).length;
    selectAll.disabled = loaded.length === 0 || busy;
    selectAll.checked = loaded.length > 0 && checkedCount === loaded.length;
    selectAll.indeterminate = checkedCount > 0 && checkedCount < loaded.length;
  }

  if (get('board-selected-meta')) get('board-selected-meta').textContent = `${selectedTaskAccountGroups().length} 个`;
  const total = key => loadedStats.reduce((sum, entry) => sum + entry.stats[key], 0);
  const formatted = value => Number.isInteger(value) ? String(value) : String(Math.round(value * 100) / 100);
  if (get('summary-windows')) get('summary-windows').textContent = String(loaded.length);
  if (get('summary-participation')) get('summary-participation').textContent = formatted(total('lotteryParticipationCount') + total('redBagParticipationCount'));
  if (get('summary-lottery-wins')) get('summary-lottery-wins').textContent = formatted(total('winningCount'));
  if (get('summary-lottery-diamonds')) get('summary-lottery-diamonds').textContent = formatted(total('totalDiamonds'));
  if (get('summary-lottery-spend')) get('summary-lottery-spend').textContent = formatted(total('spendDiamond'));
  if (get('summary-redbag-diamonds')) get('summary-redbag-diamonds').textContent = formatted(total('redBagTotalDiamonds'));
  if (get('summary-redbag-wins')) get('summary-redbag-wins').textContent = formatted(total('redBagWinningCount'));
  if (get('summary-redbag-spend')) get('summary-redbag-spend').textContent = formatted(total('redBagSpendDiamond'));
  if (get('summary-wallet')) {
    get('summary-wallet').textContent = formatted(loaded.reduce((sum, entry) => {
      const value = Number(entry.window.walletDiamonds);
      return sum + (Number.isFinite(value) ? value : 0);
    }, 0));
  }
}

function startLiveTaskSelection(checked) {
  if (typeof rememberEditorInTemplate === 'function') rememberEditorInTemplate();
  if (loadedTaskAccountWindows().length === 0) { showToast('请先选择有窗口的分组', true); return; }
  if (checked.length === 0) { showToast('请勾选窗口', true); return; }
  const accounts = checked.map(input => ({ windowId: Number(input.value), templateId: Number(input.dataset.templateId) || 0 }));
  if (accounts.some(account => account.templateId <= 0)) { showToast('请先为所选窗口选择任务模板', true); return; }
  for (const tplId of new Set(accounts.map(a => a.templateId))) {
    const tpl = availableTemplates.find(item => item.id === tplId);
    if (!tpl) continue;
    const savedCfg = tpl.savedPayload ?? templateObject(tpl.payload);
    if (typeof validateTemplateConfig === 'function') {
      const err = validateTemplateConfig(savedCfg, tpl.id);
      if (err) { showToast(`${tpl.name}：${err}`, true); return; }
    }
    if (JSON.stringify(tpl.payload) !== JSON.stringify(savedCfg)) {
      showToast(`模板「${tpl.name}」有未保存的修改，本次启动使用已保存的配置`);
    }
  }
  void run(get('start-live-lottery'), null, async () => {
    const collection = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
    const collecting = ['running', 'stopping'].includes(collection?.status);
    if (!collecting && availableCollectionCookies().length === 0) {
      const promptText = collectionCookieList().length
        ? '可用采集 CK 为 0，是否继续使用当前运行的账号 CK 进行采集并开始任务？'
        : '未添加采集 CK，是否继续使用当前运行的账号 CK 进行采集并开始任务？';
      const accepted = await window.confirmStartWithAccountCookies(promptText, async () => {
        await importCollectionCookiesForTask(checked);
        if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
      });
      if (!accepted) return window.stopTasksAndCollectionAfterCancelledStart();
    }
    if (collecting) {
      const { scope } = await invoke('liveCollectionScope', { accounts, taskType: 'bound' });
      unwrap(await window.mygo.call('Workspace.SetLotteryCollectionScope', scope));
    }
    const result = collecting
      ? await window.mygo.call('Workspace.StartBoundLiveTasks', accounts)
      : await window.mygo.call('Workspace.StartLiveTasksUsingGroupCollection', accounts, 'bound', availableCollectionCookies());
    showLiveLotteryTask(unwrap(result));
    void refreshLiveLotteryTask();
    if (typeof enterCollectionView === 'function') void enterCollectionView();
  });
}

async function stopSelectedLiveTasks(batchId, windowIds) {
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  try {
    showLiveLotteryTask(unwrap(await window.mygo.call('Workspace.StopSelectedLiveLotteryTasks', batchId, windowIds)));
  } finally {
    if (liveLotteryActive()) liveLotteryPoll = setTimeout(refreshLiveLotteryTask, 1500);
  }
}

async function stopLiveTaskSelection(checked) {
  if (checked.length === 0) { showToast('请勾选窗口', true); return; }
  const members = selectedLiveTasks(checked);
  if (members.length === 0) {
    for (const input of checked) {
      const winId = String(input.value);
      for (const { window: win } of loadedTaskAccountWindows()) {
        if (String(win.id) === winId) win.localStopped = true;
      }
    }
    syncAccountWorkspaceView();
    return;
  }
  const batchId = liveLotteryTask?.batchId;
  await run(get('stop-selected-live-lottery'), null, async () => {
    if (batchId) await stopSelectedLiveTasks(batchId, members.map(task => task.windowId));
    else {
      for (const member of members) unwrap(await window.mygo.call('Workspace.StopLiveLotteryTask', member.id));
      await refreshLiveLotteryTask();
    }
  });
}

let savedTaskConcurrency;
function updateTaskConcurrencySave() {
  const input = get('board-task-concurrency');
  const save = get('save-board-task-concurrency');
  if (!input || !save) return;
  save.disabled = input.disabled || savedTaskConcurrency === undefined || input.valueAsNumber === savedTaskConcurrency;
}

async function readLiveTaskConcurrency() {
  const input = get('board-task-concurrency');
  const save = get('save-board-task-concurrency');
  if (!input || !save) return;
  input.disabled = save.disabled = true;
  savedTaskConcurrency = undefined;
  try {
    const value = unwrap(await window.mygo.call('Workspace.LiveTaskConcurrency'));
    if (authenticated) {
      input.value = savedTaskConcurrency = value;
      input.disabled = false;
    }
  } catch (error) {
    if (authenticated) showToast(error.message || '无法读取任务调度设置。', true);
  } finally {
    input.disabled = false;
    updateTaskConcurrencySave();
  }
}

async function readWindowPin() {
  const pin = get('window-pin');
  if (!pin) return;
  try { pin.checked = unwrap(await window.mygo.call('Workspace.WindowAlwaysOnTop')) === true; }
  catch { pin.checked = false; }
  finally { pin.disabled = false; }
}

(function mountTaskBoardView() {
  const { el, Button, IconButton, Switch, KpiStrip } = ZUI;
  const host = get('task-board');
  if (!host) return;

  const collectToolbar = el('div', { className: 'mac-toolbar collect-toolbar' },
    el('h2', { id: 'task-board-title', className: 'mac-toolbar__title', text: '面板', attrs: { tabindex: '-1' } }),
    el('div', { className: 'collect-toolbar__status' },
      el('span', { id: 'board-collect-dot', className: 'status-dot', attrs: { 'aria-hidden': 'true' } }),
      el('strong', { text: '直播间采集' }),
      el('span', { id: 'board-collect-state', text: '未启动' })
    ),
    el('div', { className: 'collect-toolbar__metrics' },
      el('span', {}, '已扫描 ', el('strong', { id: 'board-collect-scanned', text: '0' })),
      el('span', {}, '福袋 ', el('strong', { id: 'board-collect-lottery', text: '0' })),
      el('span', {}, '红包 ', el('strong', { id: 'board-collect-redbag', text: '0' })),
      el('span', {}, '可用 CK ', el('strong', { id: 'board-collect-available-ck', text: '0/0' }))
    ),
    el('div', { className: 'collect-toolbar__actions' },
      el('label', { attrs: { for: 'lottery-collection-thread-count' }, text: '采集线程' }),
      el('input', { id: 'lottery-collection-thread-count', type: 'number', min: '1', max: '5', step: '1', value: '5' }),
      Button({ id: 'manage-collection-ck', label: 'CK 管理', size: 'sm', onClick: () => window.openCkManagerModal?.() }),
      Button({ id: 'lottery-collection-toggle', label: '开始采集', variant: 'primary', size: 'sm' })
    )
  );

  const schedulesHost = el('div', { id: 'task-schedules' });
  const scheduleModalHost = el('div', { id: 'task-schedule-modal', hidden: true });
  const arrangeHost = el('div', { id: 'window-arrange', className: 'window-arrange' });
  const tableColumns = [
    { className: 'col-select', child: el('input', { id: 'account-grid-select-all', type: 'checkbox', attrs: { 'aria-label': '全选窗口' } }) },
    { className: 'col-seq', text: '序号' }, { text: '窗口名称' }, { text: '分组名称' },
    { text: '任务模板' }, { text: '状态' }, { className: 'col-num', text: '剩余时间' },
    { className: 'col-num', text: '钱包钻石' }, { className: 'col-num', text: '福袋参与' },
    { className: 'col-num', text: '福袋中奖' }, { className: 'col-num', text: '福袋获得' },
    { className: 'col-num', text: '福袋消耗' }, { className: 'col-num', text: '红包参与' },
    { className: 'col-num', text: '红包中奖' }, { className: 'col-num', text: '红包获得' },
    { className: 'col-num', text: '红包消耗' },
  ];

  const groupPanel = el('aside', { id: 'group-panel', className: 'group-panel', attrs: { 'aria-labelledby': 'task-account-heading' } },
    el('div', { className: 'group-panel__header' },
      el('h3', { id: 'task-account-heading', className: 'group-panel__title', text: '窗口分组' }),
      el('div', { className: 'group-panel__actions' },
        IconButton({ id: 'refresh-task-accounts', label: '刷新分组', iconName: 'refresh', onClick: () => { if (!busy) void refreshTaskAccounts(); } })
      )
    ),
    el('div', { className: 'group-pane-body' },
      el('div', {
        id: 'task-account-groups',
        className: 'group-table',
        attrs: { role: 'group', 'aria-labelledby': 'task-account-heading' },
        on: { change: event => { if (event.target.name === 'task-account-group') updateTaskAccountControls(); } },
      }, el('div', { className: 'group-empty', text: '暂无分组，请先刷新' }))
    ),
    el('div', { id: 'group-height-splitter', className: 'group-height-splitter', title: '拖动调整高度，双击恢复默认', attrs: { role: 'separator', 'aria-orientation': 'horizontal' } }),
    schedulesHost
  );

  const accountPage = el('div', { className: 'account-page' },
    el('div', { className: 'account-toolbar' },
      el('div', { className: 'account-toolbar__left' },
        el('strong', { className: 'toolbar-label' }, '已选分组 ', el('span', { id: 'board-selected-meta', text: '0 个' })),
        Button({ id: 'task-account-open', label: '加载窗口', variant: 'secondary', onClick: () => { if (!busy) loadTaskAccountGroups(); } }),
        Button({
          id: 'remove-task-windows',
          label: '移除窗口',
          onClick: event => {
            if (busy) return;
            const windows = selectedTaskAccounts().map(input => Number(input.value));
            if (windows.length === 0) { showToast('请勾选要移除的窗口', true); return; }
            void run(event.currentTarget, null, () => removeTaskAccountWindows(windows));
          },
        }),
        arrangeHost
      ),
      el('div', { className: 'account-toolbar__right' },
        el('label', { className: 'window-pin-checkbox checkbox-row' }, Switch({ id: 'window-pin', disabled: true }), el('span', { text: '软件置顶' })),
        el('label', { className: 'task-concurrency-inline' }, '同时运行窗口',
          el('input', { id: 'board-task-concurrency', type: 'number', min: '1', max: '200', step: '1', value: '20', disabled: true }),
          el('span', { text: '个' })
        ),
        Button({ id: 'save-board-task-concurrency', label: '保存', disabled: true })
      )
    ),
    el('form', { id: 'test-bag-start-form', className: 'task-template-toolbar', on: { submit: e => e.preventDefault() } },
      el('label', { className: 'task-template-toolbar__title', attrs: { for: 'test-bag-start-template' }, text: '分配任务' }),
      el('select', { id: 'test-bag-start-template', className: 'toolbar-select', on: { change: updateTestBagStartControls } }),
      IconButton({
        id: 'edit-selected-template',
        label: '编辑模板',
        iconName: 'edit',
        onClick: () => {
          const id = Number(get('test-bag-start-template').value);
          const tpl = availableTemplates.find(item => item.id === id);
          if (!tpl || busy) return;
          openView('templates');
          if (typeof selectTemplate === 'function') selectTemplate(tpl);
        },
      }),
      Button({ id: 'bind-window-template', label: '分配给勾选窗口', variant: 'secondary' }),
      el('div', { className: 'task-run-actions' },
        Button({ id: 'stop-selected-live-lottery', label: '停止任务', variant: 'danger', onClick: () => void stopLiveTaskSelection(selectedTaskAccounts()) }),
        Button({ id: 'start-live-lottery', label: '开始任务', variant: 'primary', onClick: () => startLiveTaskSelection(selectedTaskAccounts()) })
      )
    ),
    el('div', { className: 'account-grid-panel' },
      el('div', { className: 'account-grid-scroll' },
        el('table', { className: 'mac-table ag-table', attrs: { 'aria-label': '账号窗口任务状态表' } },
          el('thead', {}, el('tr', {}, ...tableColumns.map(col => el('th', { className: col.className, text: col.text }, col.child)))),
          el('tbody', { id: 'account-grid-rows' }, el('tr', { className: 'ag-empty-row' }, el('td', { colSpan: 16, text: '暂无数据' })))
        )
      )
    )
  );

  const accountLayout = el('div', { id: 'account-layout', className: 'account-layout' },
    groupPanel,
    el('div', { id: 'account-splitter', className: 'account-splitter', title: '拖动调整宽度，双击恢复默认', attrs: { role: 'separator', 'aria-orientation': 'vertical' } }),
    accountPage
  );

  const summaryStrip = KpiStrip({
    ariaLabel: '面板汇总',
    className: 'account-summary',
    cells: [
      { label: '窗口数', valueId: 'summary-windows' },
      { label: '参与次数', valueId: 'summary-participation' },
      { label: '福袋中奖次数', valueId: 'summary-lottery-wins' },
      { label: '福袋中奖钻石', valueId: 'summary-lottery-diamonds' },
      { label: '福袋消耗钻石', valueId: 'summary-lottery-spend' },
      { label: '红包中奖钻石', valueId: 'summary-redbag-diamonds' },
      { label: '红包中奖次数', valueId: 'summary-redbag-wins' },
      { label: '红包消耗钻石', valueId: 'summary-redbag-spend' },
      { label: '实时钻石数', valueId: 'summary-wallet' },
    ],
    trailing: el('div', { className: 'account-summary__user' },
      el('span', {}, '用户名 ', el('strong', { id: 'summary-username', text: '-' })),
      el('span', {}, '有效期至 ', el('strong', { id: 'summary-expire-time', text: '-' }))
    ),
  });

  host.replaceChildren(collectToolbar, accountLayout, summaryStrip, scheduleModalHost);
  window.bindCollectionControls?.();
  window.mountWindowArrangementPopover?.(arrangeHost);
  window.mountTaskSchedulesComponent?.(schedulesHost, scheduleModalHost);
  ZUI.mountSplitters({ layout: accountLayout, colSplitter: get('account-splitter'), groupPanel, rowSplitter: get('group-height-splitter') });

  get('account-grid-rows').addEventListener('change', event => {
    if (event.target.name !== 'task-account-window') return;
    event.target.closest('tr')?.classList.toggle('is-selected', event.target.checked);
    updateTaskAccountControls();
  });
  get('account-grid-select-all')?.addEventListener('change', event => {
    const checked = event.currentTarget.checked;
    for (const input of get('account-grid-rows').querySelectorAll('input[name="task-account-window"]')) {
      if (!input.disabled) input.checked = checked;
    }
    updateTaskAccountControls();
  });
  get('account-grid-rows').addEventListener('dblclick', async event => {
    const td = event.target.closest('td');
    if (!td || td.classList.contains('col-select') || event.target.closest('select,input,button')) return;
    const text = td.textContent.trim();
    if (!text || text === '-' || text === '暂无数据') return;
    try { await navigator.clipboard.writeText(text); showToast('复制成功'); } catch { /* ignore */ }
  });

  get('bind-window-template').addEventListener('click', () => {
    const templateId = Number(get('test-bag-start-template').value);
    if (!templateId) { showToast('请先选择任务模板', true); return; }
    const windowIds = selectedTaskAccounts().map(input => Number(input.value));
    if (windowIds.length === 0) { showToast('请勾选需要分配模板的窗口', true); return; }
    const tpl = availableTemplates.find(t => t.id === templateId);
    void run(get('bind-window-template'), null, async () => {
      await invoke('bindWindowTaskTemplate', { windowIds, templateId });
      const cache = readTaskWindowTemplateCache();
      for (const id of windowIds) cache[id] = templateId;
      writeTaskWindowTemplateCache(cache);
      const sync = tpl && typeof syncTemplateWithRunning === 'function' ? await syncTemplateWithRunning(tpl) : {};
      const updated = sync.result?.updated?.length ?? 0;
      const queued = sync.result?.queued?.length ?? 0;
      // 1:1 with original 2.0.10 home.vue assignTemplateToWindow -> lottery-asyncConfig:
      // only update collection scope when running tasks were synced, using all currently active task windows.
      if (updated > 0 || queued > 0) {
        try {
          const col = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
          if (['running', 'stopping'].includes(col?.status)) {
            const activeMembers = liveLotteryMembers(liveLotteryTask).filter(
              member => ['waiting', 'prepared', 'joined'].includes(member?.status)
            );
            const activeAccounts = activeMembers.map(member => ({
              windowId: Number(member.windowId),
              templateId: windowIds.includes(Number(member.windowId)) ? templateId : Number(member.templateId) || 0,
            })).filter(item => item.windowId > 0 && item.templateId > 0);
            if (activeAccounts.length > 0) {
              const { scope } = await invoke('liveCollectionScope', { accounts: activeAccounts, taskType: 'bound' });
              if (scope) unwrap(await window.mygo.call('Workspace.SetLotteryCollectionScope', scope));
            }
          }
        } catch { /* ignore */ }
      }
      await refreshTaskAccounts();
      showToast(`已将“${tpl?.name ?? '模板'}”分配给 ${windowIds.length} 个窗口${updated > 0 ? `，${updated} 个任务窗口已立即更新` : ''}`);
    });
  });

  get('board-task-concurrency').addEventListener('input', updateTaskConcurrencySave);
  get('save-board-task-concurrency').addEventListener('click', () => {
    const save = get('save-board-task-concurrency');
    const input = get('board-task-concurrency');
    if (save.disabled) return;
    const value = input.valueAsNumber;
    if (!Number.isSafeInteger(value) || value < 1 || value > 200) { showToast('同时运行窗口数须为 1–200 的整数', true); return; }
    void run(save, null, async () => {
      input.disabled = true;
      try {
        input.value = savedTaskConcurrency = unwrap(await window.mygo.call('Workspace.SetLiveTaskConcurrency', value));
        showToast(`已设置同时运行窗口数为 ${savedTaskConcurrency}`);
      } finally { input.disabled = false; }
    }).finally(updateTaskConcurrencySave);
  });

  get('window-pin').addEventListener('change', async () => {
    const pin = get('window-pin');
    const requested = pin.checked;
    pin.disabled = true;
    try { pin.checked = unwrap(await window.mygo.call('Workspace.SetWindowAlwaysOnTop', requested)) === true; }
    catch (error) { pin.checked = !requested; showToast(error.message || '设置置顶失败。', true); }
    finally { pin.disabled = false; }
  });

  ZApp.onView('task-board', {
    onEnter() {
      void refreshTaskAccounts();
      void refreshLiveLotteryTask();
      void refreshTaskSchedules();
      if (typeof enterCollectionView === 'function') void enterCollectionView();
      else if (typeof loadBoardCollectionSnapshot === 'function') void loadBoardCollectionSnapshot();
    },
  });

  ZApp.registerReset(() => {
    clearTimeout(liveLotteryPoll);
    liveLotteryGeneration++;
    showLiveLotteryTask();
    taskAccountGeneration++;
    get('task-account-groups')?.replaceChildren();
    loadedTaskAccountGroupIds = [];
    removedTaskWindowIds.clear();
    taskAccountLoadKey = undefined;
    taskAccountCatalog = [];
    syncAccountWorkspaceView();
  });
})();
