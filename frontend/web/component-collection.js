'use strict';

(function () {
  const { el, Button, ModalSheet } = ZUI;
  let collectionPoll;
  let collectionGeneration = 0;
  let collectionState;

  const confirmModalHost = get('ck-start-confirm-modal');
  if (confirmModalHost && confirmModalHost.parentElement) {
    const sheet = ModalSheet({
      id: 'ck-start-confirm-modal',
      titleId: 'ck-start-confirm-title',
      title: '提示',
      size: 'sm',
      role: 'alertdialog',
      closable: false,
      body: el('div', { className: 'mac-sheet__body ck-confirm-body' },
        el('div', { id: 'ck-start-confirm-message', className: 'ck-confirm-body__danger' }),
        el('div', { text: '按确定后，请耐心等待导入CK后自动开始任务' })
      ),
      footer: [
        Button({ id: 'ck-start-confirm-cancel', label: '取消', size: 'sm' }),
        Button({ id: 'ck-start-confirm-ok', label: '确定', variant: 'primary', size: 'sm' }),
      ],
    });
    confirmModalHost.replaceWith(sheet);
  }

  function showCollection(state) {
    collectionState = state;
    const status = state?.status ?? 'idle';
    const running = status === 'running';
    const stopping = status === 'stopping';
    const threads = get('lottery-collection-thread-count');
    if (threads) {
      threads.disabled = running || stopping;
      threads.value = String(state?.threadCount ?? 5);
    }
    const toggle = get('lottery-collection-toggle');
    if (toggle) {
      toggle.disabled = stopping;
      toggle.textContent = running ? '停止采集' : '开始采集';
      toggle.classList.toggle('primary', !running);
      toggle.classList.toggle('danger', running);
    }
    const dot = get('board-collect-dot');
    if (dot) {
      dot.classList.toggle('active', running);
      dot.classList.remove('error');
    }
    const activeThreads = state?.activeThreadCount ?? state?.threadCount ?? 5;
    const stateText = running ? `采集中 · ${activeThreads} 个线程` : '未启动';
    if (get('board-collect-state')) {
      get('board-collect-state').textContent = stateText;
      get('board-collect-state').title = state?.message ?? '';
    }
    if (get('board-collect-scanned')) get('board-collect-scanned').textContent = String(state?.checked ?? 0);
    if (get('board-collect-lottery')) get('board-collect-lottery').textContent = String(state?.lotteryLiveRoomCount ?? 0);
    if (get('board-collect-redbag')) get('board-collect-redbag').textContent = String(state?.redBagLiveRoomCount ?? 0);
    const cookies = collectionCookieList();
    if (get('board-collect-available-ck')) {
      get('board-collect-available-ck').textContent = `${availableCollectionCookies().length}/${cookies.length}`;
    }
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
      if (get('lottery-collection-toggle')) get('lottery-collection-toggle').disabled = true;
      if (get('lottery-collection-thread-count')) get('lottery-collection-thread-count').disabled = true;
    }
    try {
      const invokeCollection = collectionCalls[method];
      if (!invokeCollection) throw new Error(`不支持的采集操作：${method}`);
      const state = unwrap(await invokeCollection(...values));
      if (generation !== collectionGeneration || !authenticated) return;
      showCollection(state);
      if (typeof window.syncAutoImportedCollectionCookies === 'function') {
        void window.syncAutoImportedCollectionCookies();
      }
      if (method === 'StartLotteryCollection' && state.status === 'running') {
        showToast(state.message || '启动采集成功');
      } else if (method === 'StopLotteryCollection') {
        showToast('停止采集成功');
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
    } catch { /* best-effort cleanup */ }
    try {
      unwrap(await window.mygo.call('Workspace.StopLotteryCollection'));
    } catch { /* best-effort cleanup */ }
    await loadBoardCollectionSnapshot();
  }

  function confirmStartWithAccountCookies(messageText, onConfirm) {
    return new Promise((resolve, reject) => {
      const modal = get('ck-start-confirm-modal');
      const messageEl = get('ck-start-confirm-message');
      const ok = get('ck-start-confirm-ok');
      const cancel = get('ck-start-confirm-cancel');
      if (!modal || !messageEl || !ok || !cancel) {
        return ZUI.confirm({
          title: '提示',
          content: `${messageText}\n\n按确定后，请耐心等待导入CK后自动开始任务`,
          okText: '确定',
          cancelText: '取消',
        }).then(okRes => okRes ? Promise.resolve(onConfirm()).then(() => resolve(true), reject) : resolve(false));
      }
      messageEl.textContent = messageText;
      ok.disabled = cancel.disabled = false;
      ok.textContent = '确定';
      modal.hidden = false;
      ok.focus();
      let busyLocal = false;
      const done = () => {
        ok.removeEventListener('click', onOk);
        cancel.removeEventListener('click', onCancel);
        ok.disabled = cancel.disabled = false;
        ok.textContent = '确定';
        modal.hidden = true;
      };
      const onOk = async () => {
        if (busyLocal) return;
        busyLocal = ok.disabled = cancel.disabled = true;
        ok.textContent = '导入中...';
        try { await onConfirm(); done(); resolve(true); } catch (err) { done(); reject(err); }
      };
      const onCancel = () => { if (!busyLocal) { done(); resolve(false); } };
      ok.addEventListener('click', onOk);
      cancel.addEventListener('click', onCancel);
    });
  }

  function bindCollectionControls() {
    get('lottery-collection-toggle')?.addEventListener('click', () => {
      if (collectionState?.status === 'running') {
        void refreshCollection('StopLotteryCollection');
        return;
      }
      const cookies = collectionCookieList();
      if (!cookies.length) {
        showToast('请先点击账号页面的【CK 管理】按钮添加 CK', true);
        return;
      }
      const usable = availableCollectionCookies();
      if (!usable.length) {
        showToast('可用 CK 数量为 0，请先在 CK 管理中检查填写的 CK', true);
        return;
      }
      void refreshCollection('StartLotteryCollection', usable);
    });
    get('lottery-collection-thread-count')?.addEventListener('change', event => {
      const value = event.currentTarget.valueAsNumber;
      void refreshCollection('SetLotteryCollectionThreadCount', Number.isNaN(value) ? 5 : value);
    });
  }

  window.leaveCollectionView = leaveCollectionView;
  window.resetCollectionView = resetCollectionView;
  window.enterCollectionView = enterCollectionView;
  window.loadBoardCollectionSnapshot = loadBoardCollectionSnapshot;
  window.stopTasksAndCollectionAfterCancelledStart = stopTasksAndCollectionAfterCancelledStart;
  window.confirmStartWithAccountCookies = confirmStartWithAccountCookies;
  window.bindCollectionControls = bindCollectionControls;

  ZApp.registerReset(resetCollectionView);
})();
