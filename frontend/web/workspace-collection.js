'use strict';

(function () {
  let collectionPoll;
  let collectionGeneration = 0;
  let sourceGeneration = 0;
  let collectionState;

  function showCollection(state) {
    collectionState = state;
    const running = state?.status === 'running';
    const stopping = state?.status === 'stopping';
    const threads = get('lottery-collection-thread-count');
    threads.disabled = running || stopping;
    threads.value = String(state?.threadCount ?? 5);
    const scope = get('lottery-collection-scope');
    scope.disabled = stopping || (running && state.automatic);
    scope.value = state?.scope ?? 'all';
    const source = get('lottery-collection-source');
    source.disabled = running || stopping;
    if (source.disabled) source.value = String(state?.sourceWindowId ?? '');
    get('start-lottery-collection').disabled = running || stopping;
    get('stop-lottery-collection').disabled = !running;
    const counts = `已检查 ${state?.checked ?? 0} 个直播间，提交 ${state?.submitted ?? 0} 条活动。`;
    const account = state?.accountSession === 'offline' ? '采集窗口尚未登录，请在采集窗口登录。'
      : state?.accountSession === 'online' ? '采集窗口已连接。' : '';
    const sources = state?.sourceCount ? `已验证 ${state.sourceCount} 个采集会话。` : '';
    const text = {
      running: `${state?.automatic ? '正在随直播任务采集。' : '采集中。'}${account}${sources}${counts}`,
      stopping: `正在停止采集。${counts}`,
      stopped: `采集已停止。${counts}`,
      failed: state?.message || '直播活动采集失败。',
    }[state?.status] ?? '';
    const status = get('lottery-collection-status');
    const failed = state?.status === 'failed';
    if (status.textContent !== text || status.dataset.error !== String(failed)) {
      message('lottery-collection-status', text, failed);
    }
    syncCollectionUi(state);
  }

  async function loadCollectionSources() {
    const generation = ++sourceGeneration;
    try {
      const catalog = await invoke('listBrowserGroups');
      if (generation !== sourceGeneration || !authenticated || get('live-room').hidden) return;
      const source = get('lottery-collection-source');
      const active = ['running', 'stopping'].includes(collectionState?.status);
      const selected = active ? String(collectionState?.sourceWindowId ?? '') : source.value;
      const groups = catalog.filter(group => group.windows.length > 0).map(group => {
        const options = document.createElement('optgroup');
        options.label = group.name;
        options.append(...group.windows.map(windowRecord => new Option(windowRecord.name, String(windowRecord.id))));
        return options;
      });
      source.replaceChildren(new Option('独立采集窗口', ''), ...groups);
      source.value = [...source.options].some(option => option.value === selected) ? selected : '';
      message('lottery-collection-source-status', '');
    } catch (error) {
      if (generation === sourceGeneration && authenticated && !get('live-room').hidden) {
        message('lottery-collection-source-status', error.message || '无法读取账号窗口。', true);
      }
    }
  }

  async function refreshCollection(method = 'LotteryCollectionStatus', ...values) {
    clearTimeout(collectionPoll);
    const generation = ++collectionGeneration;
    if (method !== 'LotteryCollectionStatus') {
      get('start-lottery-collection').disabled = true;
      get('stop-lottery-collection').disabled = true;
      get('lottery-collection-thread-count').disabled = true;
      get('lottery-collection-scope').disabled = true;
      get('lottery-collection-source').disabled = true;
    }
    try {
      const state = unwrap(await window.mygo.call(`Workspace.${method}`, ...values));
      if (generation !== collectionGeneration) return;
      showCollection(state);
      if (state.status === 'running' || state.status === 'stopping') {
        collectionPoll = setTimeout(refreshCollection, 1500);
      }
    } catch (error) {
      if (generation !== collectionGeneration) return;
      showCollection(collectionState);
      message('lottery-collection-status', error.message || '无法读取采集状态。', true);
    }
  }

  function syncCollectionUi(state) {
    const statusMap = { running: '采集中', stopping: '停止中', stopped: '已停止', failed: '采集异常' };
    const label = statusMap[state?.status] ?? '未启动';
    const running = state?.status === 'running';
    const failed = state?.status === 'failed';
    const checked = state?.checked ?? 0;
    const submitted = state?.submitted ?? 0;
    const session = state?.accountSession === 'online' ? '已连接'
      : state?.accountSession === 'offline' ? '未登录' : '待连接';

    for (const id of ['board-collect-dot', 'collect-page-dot']) {
      const dot = get(id);
      if (!dot) continue;
      dot.classList.toggle('active', running);
      dot.classList.toggle('error', failed);
    }
    if (get('board-collect-state')) get('board-collect-state').textContent = running ? `采集中 · ${state?.threadCount ?? 5} 线程` : label;
    if (get('board-collect-metrics')) {
      get('board-collect-metrics').textContent = state?.status
        ? `已检查 ${checked} 个直播间 · 已提交 ${submitted} 条活动 · 会话 ${session}`
        : '就绪 · 随直播任务自动协同采集';
    }
    if (get('collect-metric-status')) get('collect-metric-status').textContent = label;
    if (get('collect-metric-checked')) get('collect-metric-checked').textContent = String(checked);
    if (get('collect-metric-submitted')) get('collect-metric-submitted').textContent = String(submitted);
    if (get('collect-metric-session')) get('collect-metric-session').textContent = session;
    if (get('summary-collect-state')) get('summary-collect-state').textContent = label;
  }

  async function loadBoardCollectionSnapshot() {
    try {
      const state = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
      if (authenticated) syncCollectionUi(state);
    } catch {
      // Keep current toolbar badge if background fetch fails.
    }
  }

  function leaveCollectionView() {
    clearTimeout(collectionPoll);
    collectionGeneration++;
  }

  function resetCollectionView() {
    leaveCollectionView();
    sourceGeneration++;
    get('lottery-collection-source').replaceChildren(new Option('独立采集窗口', ''));
    message('lottery-collection-source-status', '');
    showCollection();
  }

  function enterCollectionView() {
    void refreshCollection();
    void loadCollectionSources();
  }

  window.leaveCollectionView = leaveCollectionView;
  window.resetCollectionView = resetCollectionView;
  window.enterCollectionView = enterCollectionView;
  window.loadBoardCollectionSnapshot = loadBoardCollectionSnapshot;

  get('start-lottery-collection').addEventListener('click', () => {
    const selected = get('lottery-collection-source').value;
    if (selected) void refreshCollection('StartWindowLotteryCollection', Number(selected));
    else void refreshCollection('StartLotteryCollection');
  });
  get('stop-lottery-collection').addEventListener('click', () => void refreshCollection('StopLotteryCollection'));
  get('lottery-collection-thread-count').addEventListener('change', event => {
    const value = event.currentTarget.valueAsNumber;
    void refreshCollection('SetLotteryCollectionThreadCount', Number.isNaN(value) ? 1 : value);
  });
  get('lottery-collection-scope').addEventListener('change', event => {
    void refreshCollection('SetLotteryCollectionScope', event.currentTarget.value);
  });
})();
