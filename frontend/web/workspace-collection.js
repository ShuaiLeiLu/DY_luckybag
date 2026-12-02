'use strict';

(function () {
  let collectionPoll;
  let collectionGeneration = 0;
  let collectionState;

  function readCookieList() {
    try {
      const parsed = JSON.parse(localStorage.getItem('cookieList') ?? '[]');
      return Array.isArray(parsed) ? parsed.filter(entry => entry && typeof entry.ck === 'string' && entry.ck) : [];
    } catch {
      return [];
    }
  }

  function availableCookies(list) {
    return list.filter(entry => entry.status === 1).map(entry => entry.ck);
  }

  function showCollection(state) {
    collectionState = state;
    const status = state?.status ?? 'idle';
    const running = status === 'running';
    const stopping = status === 'stopping';
    const threads = get('lottery-collection-thread-count');
    threads.disabled = running || stopping;
    threads.value = String(state?.threadCount ?? 5);
    const toggle = get('lottery-collection-toggle');
    toggle.disabled = stopping;
    toggle.textContent = running ? '停止采集' : '开始采集';
    toggle.classList.toggle('primary', !running);
    toggle.classList.toggle('danger', running);
    const dot = get('board-collect-dot');
    dot.classList.toggle('active', running);
    dot.classList.remove('error');
    const activeThreads = state?.activeThreadCount ?? state?.threadCount ?? 5;
    const stateText = running ? `采集中 · ${activeThreads} 个线程` : '未启动';
    get('board-collect-state').textContent = stateText;
    get('board-collect-state').title = state?.message ?? '';
    get('board-collect-scanned').textContent = String(state?.checked ?? 0);
    get('board-collect-lottery').textContent = String(state?.lotteryLiveRoomCount ?? 0);
    get('board-collect-redbag').textContent = String(state?.redBagLiveRoomCount ?? 0);
    const cookies = readCookieList();
    get('board-collect-available-ck').textContent = `${availableCookies(cookies).length}/${cookies.length}`;
  }

  const collectionCalls = {
    LotteryCollectionStatus: () => window.mygo.call('Workspace.LotteryCollectionStatus'),
    StartLotteryCollection: (...values) => window.mygo.call('Workspace.StartLotteryCollection', ...values),
    StopLotteryCollection: () => window.mygo.call('Workspace.StopLotteryCollection'),
    SetLotteryCollectionThreadCount: (...values) => window.mygo.call('Workspace.SetLotteryCollectionThreadCount', ...values),
  };

  async function refreshCollection(method = 'LotteryCollectionStatus', ...values) {
    clearTimeout(collectionPoll);
    const generation = ++collectionGeneration;
    if (method !== 'LotteryCollectionStatus') {
      get('lottery-collection-toggle').disabled = true;
      get('lottery-collection-thread-count').disabled = true;
    }
    try {
      const invokeCollection = collectionCalls[method];
      if (!invokeCollection) throw new Error(`不支持的采集操作：${method}`);
      const state = unwrap(await invokeCollection(...values));
      if (generation !== collectionGeneration || !authenticated) return;
      showCollection(state);
      if (method === 'StartLotteryCollection' && state.status === 'running') {
        showToast(state.message || '开始采集');
      } else if (method === 'StopLotteryCollection') {
        showToast('已停止采集');
      }
      if (state.status === 'running' || state.status === 'stopping') {
        collectionPoll = setTimeout(refreshCollection, 1500);
      }
    } catch (error) {
      if (generation !== collectionGeneration || !authenticated) return;
      showCollection(collectionState);
      showToast(error.message || '启动采集失败', true);
    }
  }

  async function loadBoardCollectionSnapshot() {
    try {
      const state = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
      if (authenticated) showCollection(state);
    } catch {
      // Keep the last confirmed toolbar state while the local service recovers.
    }
  }

  function leaveCollectionView() {
    clearTimeout(collectionPoll);
    collectionGeneration++;
  }

  function resetCollectionView() {
    leaveCollectionView();
    showCollection();
  }

  async function enterCollectionView() {
    await refreshCollection();
  }

  async function stopTasksAndCollectionAfterCancelledStart() {
    try {
      unwrap(await window.mygo.call('Workspace.StopAllLiveLotteryTasks'));
    } catch { /* best-effort cleanup before stopping collection */ }
    try {
      unwrap(await window.mygo.call('Workspace.StopLotteryCollection'));
    } catch { /* best-effort cleanup */ }
    await loadBoardCollectionSnapshot();
  }

  window.leaveCollectionView = leaveCollectionView;
  window.resetCollectionView = resetCollectionView;
  window.enterCollectionView = enterCollectionView;
  window.loadBoardCollectionSnapshot = loadBoardCollectionSnapshot;
  window.stopTasksAndCollectionAfterCancelledStart = stopTasksAndCollectionAfterCancelledStart;

  get('lottery-collection-toggle').addEventListener('click', () => {
    if (collectionState?.status === 'running') {
      void refreshCollection('StopLotteryCollection');
      return;
    }
    const cookies = readCookieList();
    if (!cookies.length) {
      showToast('请先在 CK 管理中添加采集 CK', true);
      return;
    }
    const usable = availableCookies(cookies);
    if (!usable.length) {
      showToast('可用采集 CK 为 0，请检查或更换 CK', true);
      return;
    }
    void refreshCollection('StartLotteryCollection', usable);
  });
  get('lottery-collection-thread-count').addEventListener('change', event => {
    const value = event.currentTarget.valueAsNumber;
    void refreshCollection('SetLotteryCollectionThreadCount', Number.isNaN(value) ? 5 : value);
  });
})();
