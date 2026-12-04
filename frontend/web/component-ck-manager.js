'use strict';

(function () {
  const { el, Button, ModalSheet, MultiSelect } = ZUI;
  let cookies = [];
  let selected = new Set();
  let availableGroups = [];
  let importing = false;
  let checking = false;
  let groupPicker;

  const cookieKey = () =>
    globalThis.crypto?.randomUUID?.() ?? `ck-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  const isLoading = () => importing || checking;
  const statusLabel = s => (s === 1 ? '可用' : s === 2 ? '失效' : '未知');
  const statusClass = s => (s === 1 ? 'ck-status ck-status--1' : s === 2 ? 'ck-status ck-status--2' : 'ck-status');
  const refreshBoard = () => {
    if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
  };

  function syncCookiesToDesktop() {
    if (!authenticated) return;
    void window.mygo.call('Workspace.SetScheduledCollectionCookies', availableCollectionCookies()).catch(() => {});
  }

  function writeCookies() {
    localStorage.setItem('cookieList', JSON.stringify(cookies));
    syncCookiesToDesktop();
  }

  function syncImportButton() {
    const button = get('import-ck');
    if (!button || !groupPicker) return;
    button.disabled = isLoading() || groupPicker.getSelected().size === 0;
    button.textContent = importing ? '导入中...' : '导入 CK';
  }

  function setLoadingState() {
    const busyNow = isLoading();
    const overlay = get('ck-loading-overlay');
    if (overlay) {
      overlay.hidden = !busyNow;
      get('ck-loading-tip').textContent = importing ? '正在导入并检测 CK' : '正在检测 CK';
    }
    for (const id of ['close-ck-manager', 'dismiss-ck-manager']) {
      const node = get(id);
      if (node) node.disabled = busyNow;
    }
    if (groupPicker) groupPicker.setDisabled(busyNow);
    syncImportButton();
  }

  async function checkStatuses(entries) {
    const statuses = unwrap(await window.mygo.call('Workspace.CheckLotteryCookies', entries.map(e => e.ck)));
    if (!Array.isArray(statuses) || statuses.length !== entries.length) throw new Error('CK 检查结果无效');
    entries.forEach((entry, i) => { entry.status = statuses[i] === 1 ? 1 : 2; });
  }

  function mergeExternalCookies(list, defaultStatus = 1) {
    if (!Array.isArray(list) || !list.length) return 0;
    cookies = collectionCookieList();
    const existing = new Set(cookies.map(e => e.ck));
    let addedCount = 0;
    for (const item of list) {
      const ck = typeof item?.ck === 'string' ? item.ck.trim() : '';
      if (!ck || existing.has(ck)) continue;
      existing.add(ck);
      cookies.push({
        key: cookieKey(),
        seq: item.seq ?? '-',
        groupName: item.groupName || '自动导入',
        ck,
        status: [0, 1, 2].includes(item.status) ? item.status : defaultStatus,
      });
      addedCount++;
    }
    if (addedCount > 0) {
      localStorage.setItem('cookieList', JSON.stringify(cookies));
      if (authenticated) void window.mygo.call('Workspace.SetScheduledCollectionCookies', availableCollectionCookies()).catch(() => {});
      if (!get('ck-manager-modal').hidden) renderCookies();
    }
    return addedCount;
  }

  async function restorePersistedCollectionCookies() {
    if (!authenticated) return 0;
    try {
      const reply = unwrap(await window.mygo.call('Workspace.TakeAutoImportedCollectionCookies'));
      const added = mergeExternalCookies(reply?.cookies, 1);
      if (added > 0) { showToast(`已恢复 ${added} 个采集 CK`); refreshBoard(); }
      return added;
    } catch { return 0; }
  }

  async function syncAutoImportedCollectionCookies() {
    if (!authenticated) return 0;
    try {
      const reply = unwrap(await window.mygo.call('Workspace.TakeAutoImportedCollectionCookies'));
      const added = mergeExternalCookies(reply?.cookies, 1);
      if (added > 0) { syncCookiesToDesktop(); showToast(`定时任务已自动导入 ${added} 个采集 CK`); refreshBoard(); }
      return added;
    } catch { return 0; }
  }

  async function importGroupCookies(groupIDs) {
    if (!Array.isArray(groupIDs) || !groupIDs.length) throw new Error('请选择分组');
    importing = checking = true;
    setLoadingState();
    try {
      const imported = unwrap(await window.mygo.call('Workspace.ImportCollectionCookiesFromGroups', groupIDs));
      cookies = collectionCookieList();
      const existing = new Set(cookies.map(e => e.ck));
      const importedEntries = Array.isArray(imported?.entries) ? imported.entries : [];
      const added = [];
      let duplicates = 0;
      for (const entry of importedEntries) {
        if (!entry || typeof entry.ck !== 'string' || !entry.ck) continue;
        if (existing.has(entry.ck)) { duplicates++; continue; }
        existing.add(entry.ck);
        added.push({ key: cookieKey(), seq: entry.seq, groupName: entry.groupName, ck: entry.ck, status: 0 });
      }
      const empty = Number(imported?.empty) || 0;
      const malformed = Number(imported?.malformed) || 0;
      const detailFailed = Number(imported?.detailFailed) || 0;
      if (!importedEntries.length) {
        return { added: 0, usable: 0, message: `没有获取到可导入的 CK（空值 ${empty} 个，格式错误 ${malformed} 个，读取失败 ${detailFailed} 个）` };
      }
      let invalid = 0;
      if (added.length) {
        try { await checkStatuses(added); } catch { added.forEach(e => { e.status = 2; }); }
        invalid = added.filter(e => e.status !== 1).length;
        cookies.push(...added);
        writeCookies();
        renderCookies();
      }
      const totalUsable = cookies.filter(e => e.status === 1).length;
      const newlyUsable = added.filter(e => e.status === 1).length;
      const summary = `新增 ${added.length} 个，可用 ${newlyUsable} 个，失效 ${invalid} 个，空值 ${empty} 个，格式错误 ${malformed} 个，读取失败 ${detailFailed} 个，重复 ${duplicates} 个`;
      return { added: added.length, usable: totalUsable, message: totalUsable > 0 ? `导入完成：${summary}` : `导入完成，但没有可用 CK：${summary}` };
    } finally {
      importing = checking = false;
      setLoadingState();
    }
  }

  function updateSummary() {
    const available = cookies.filter(e => e.status === 1).length;
    const invalid = cookies.filter(e => e.status === 2).length;
    const unknown = cookies.filter(e => ![1, 2].includes(e.status)).length;
    get('ck-summary').textContent = `共 ${cookies.length} 个，可用 ${available}，失效 ${invalid}，未知 ${unknown}`;
    get('check-all-ck').disabled = cookies.length === 0 || isLoading();
    get('delete-selected-ck').disabled = selected.size === 0 || isLoading();
    get('delete-selected-ck').textContent = selected.size ? `删除已选 (${selected.size})` : '删除已选';
    const selectAll = get('ck-select-all');
    if (selectAll) {
      selectAll.disabled = cookies.length === 0;
      selectAll.checked = cookies.length > 0 && selected.size === cookies.length;
      selectAll.indeterminate = selected.size > 0 && selected.size < cookies.length;
    }
  }

  function renderCookies() {
    const rows = cookies.map(entry => {
      const checkbox = el('input', {
        type: 'checkbox',
        checked: selected.has(entry.key),
        attrs: { 'aria-label': `选择 ${entry.groupName || 'CK'}` },
        on: {
          change: () => {
            if (checkbox.checked) selected.add(entry.key);
            else selected.delete(entry.key);
            updateSummary();
          },
        },
      });
      const copy = Button({
        label: '复制',
        size: 'xs',
        onClick: async () => {
          try { await navigator.clipboard.writeText(entry.ck); showToast('复制成功'); }
          catch { showToast('复制失败', true); }
        },
      });
      const remove = Button({
        label: '删除',
        size: 'xs',
        variant: 'danger',
        onClick: () => {
          cookies = cookies.filter(item => item.key !== entry.key);
          selected.delete(entry.key);
          writeCookies();
          renderCookies();
          refreshBoard();
          showToast('删除CK成功');
        },
      });
      return el('tr', {},
        el('td', {}, checkbox),
        el('td', { text: String(entry.seq ?? '-') }),
        el('td', { text: entry.groupName || '-' }),
        el('td', {}, el('code', { text: entry.ck, title: entry.ck })),
        el('td', {}, el('span', { className: statusClass(entry.status), text: statusLabel(entry.status) })),
        el('td', { className: 'browser-cookie-table__actions' }, copy, remove)
      );
    });
    if (!rows.length) rows.push(el('tr', {}, el('td', { colSpan: 6, className: 'empty', text: '暂无数据' })));
    get('ck-list').replaceChildren(...rows);
    updateSummary();
  }

  function renderGroupSelector() {
    if (!groupPicker) return;
    groupPicker.setOptions(availableGroups.map(g => ({
      value: String(g.id),
      label: g.name,
      disabled: !g.windows?.length,
    })));
    syncImportButton();
  }

  async function loadGroups() {
    try {
      let groups;
      try {
        const synced = unwrap(await window.mygo.call('Workspace.SyncBrowserCatalog'));
        if (Array.isArray(synced?.groups)) groups = synced.groups;
      } catch { /* fall back to local catalog */ }
      if (!groups) groups = await invoke('listBrowserGroups');
      availableGroups = Array.isArray(groups) ? groups : [];
      renderGroupSelector();
    } catch (error) { showToast(error.message || '获取分组列表失败', true); }
  }

  function closeManager() {
    if (isLoading()) return;
    groupPicker?.setOpen(false);
    selected.clear();
    get('ck-manager-modal').hidden = true;
    get('ck-manual-modal').hidden = true;
    syncCookiesToDesktop();
    refreshBoard();
  }

  async function openManager() {
    cookies = collectionCookieList();
    selected = new Set();
    groupPicker?.setOpen(false);
    renderCookies();
    renderGroupSelector();
    get('ck-manager-modal').hidden = false;
    get('close-ck-manager').focus();
    await loadGroups();
  }

  const syncManualSubmitButton = () => {
    const button = get('add-manual-ck');
    const textarea = get('ck-manual-value');
    if (button && textarea) button.disabled = !textarea.value.trim();
  };

  function openManual() {
    get('ck-manual-value').value = '';
    get('ck-manual-value').disabled = false;
    syncManualSubmitButton();
    get('ck-manual-modal').hidden = false;
    get('ck-manual-value').focus();
  }

  const closeManual = () => { if (!get('ck-manual-value').disabled) get('ck-manual-modal').hidden = true; };

  async function addManual() {
    const values = [...new Set(get('ck-manual-value').value.split(/\r?\n/).map(v => v.trim()).filter(Boolean))];
    if (!values.length) { showToast('请输入 CK', true); return; }
    const existing = new Set(cookies.map(e => e.ck));
    const added = values.filter(v => !existing.has(v)).map(ck => ({ key: cookieKey(), seq: '-', groupName: '手动添加', ck, status: 0 }));
    if (!added.length) { showToast('输入的 CK 已存在', true); return; }
    const button = get('add-manual-ck');
    const textarea = get('ck-manual-value');
    button.disabled = textarea.disabled = true;
    button.textContent = '检测中...';
    try {
      await checkStatuses(added);
      cookies.push(...added);
      writeCookies();
      renderCookies();
      textarea.disabled = false;
      textarea.value = '';
      closeManual();
      refreshBoard();
      showToast(`新增 ${added.length} 个 CK，可用 ${added.filter(e => e.status === 1).length} 个`);
    } catch (error) {
      added.forEach(e => { e.status = 2; });
      cookies.push(...added);
      writeCookies();
      renderCookies();
      textarea.disabled = false;
      closeManual();
      showToast(error.message || '检查CK状态失败', true);
    } finally {
      textarea.disabled = false;
      button.textContent = '添加并检测';
      syncManualSubmitButton();
    }
  }

  async function runCheckAll() {
    if (!cookies.length) { showToast('请先导入 CK', true); return; }
    checking = true;
    setLoadingState();
    updateSummary();
    try {
      await checkStatuses(cookies);
      writeCookies();
      renderCookies();
      refreshBoard();
      showToast('检查完成');
    } catch (error) {
      cookies.forEach(e => { e.status = 2; });
      writeCookies();
      renderCookies();
      showToast(error.message || '检查CK状态失败', true);
    } finally {
      checking = false;
      setLoadingState();
      updateSummary();
    }
  }

  function mountCkManagerModals() {
    const managerHost = get('ck-manager-modal');
    if (managerHost) {
      groupPicker = MultiSelect({
        id: 'ck-group-select',
        selectId: 'ck-browser-groups',
        placeholder: '选择一个或多个分组',
        emptyText: '暂无分组',
        onChange: syncImportButton,
      });
      groupPicker.trigger.addEventListener('click', event => {
        event.stopPropagation();
        if (isLoading()) return;
        const next = !groupPicker.isOpen();
        groupPicker.setOpen(next);
        if (next) void loadGroups();
      });

      const body = el('div', { id: 'ck-manager-body', className: 'mac-sheet__body ck-dialog' },
        el('div', { id: 'ck-loading-overlay', className: 'ck-loading-overlay', hidden: true },
          el('span', { className: 'ck-spinner', attrs: { 'aria-hidden': 'true' } }),
          el('span', { id: 'ck-loading-tip', text: '正在检测 CK' })
        ),
        el('div', { className: 'ck-import-row' },
          el('span', { className: 'ck-import-row__label', text: '浏览器分组' }),
          groupPicker.root,
          Button({
            id: 'import-ck',
            label: '导入 CK',
            variant: 'primary',
            size: 'sm',
            disabled: true,
            onClick: () => {
              const groupIDs = [...groupPicker.getSelected()].map(Number).filter(id => Number.isInteger(id) && id > 0);
              if (!groupIDs.length) { showToast('请选择分组', true); return; }
              groupPicker.setOpen(false);
              void (async () => {
                try {
                  const result = await importGroupCookies(groupIDs);
                  showToast(result.message, result.usable === 0);
                  refreshBoard();
                } catch (error) { showToast(error.message || '导入失败', true); }
              })();
            },
          })
        ),
        el('div', { className: 'ck-table-toolbar' },
          el('span', { id: 'ck-summary', className: 'browser-cookie-summary', text: '共 0 个，可用 0，失效 0，未知 0' }),
          el('div', { className: 'ck-table-toolbar__actions' },
            Button({ id: 'check-all-ck', label: '检测全部', size: 'xs', disabled: true, onClick: () => void runCheckAll() }),
            Button({
              id: 'delete-selected-ck',
              label: '删除已选',
              size: 'xs',
              variant: 'danger',
              disabled: true,
              onClick: () => {
                if (!selected.size) return;
                cookies = cookies.filter(e => !selected.has(e.key));
                selected.clear();
                writeCookies();
                renderCookies();
                refreshBoard();
                showToast('删除CK成功');
              },
            }),
            Button({ id: 'manual-add-ck', label: '手动添加', size: 'xs', onClick: openManual })
          )
        ),
        el('div', { className: 'browser-cookie-table' },
          el('table', { className: 'mac-table' },
            el('thead', {},
              el('tr', {},
                el('th', {}, el('input', {
                  id: 'ck-select-all',
                  type: 'checkbox',
                  attrs: { 'aria-label': '全选 CK' },
                  on: {
                    change: event => {
                      selected = event.currentTarget.checked ? new Set(cookies.map(item => item.key)) : new Set();
                      renderCookies();
                    },
                  },
                })),
                el('th', { text: '窗口序号' }),
                el('th', { text: '分组' }),
                el('th', { text: 'CK' }),
                el('th', { text: '状态' }),
                el('th', { text: '操作' })
              )
            ),
            el('tbody', { id: 'ck-list' })
          )
        )
      );

      const sheet = ModalSheet({
        id: 'ck-manager-modal',
        titleId: 'ck-manager-title',
        title: 'CK 管理',
        size: 'lg',
        closeButtonId: 'close-ck-manager',
        closeAriaLabel: '关闭 CK 管理',
        body,
        footer: [Button({ id: 'dismiss-ck-manager', label: '关闭', variant: 'primary', size: 'sm', onClick: closeManager })],
        onClose: closeManager,
      });
      managerHost.replaceWith(sheet);
    }

    const manualHost = get('ck-manual-modal');
    if (manualHost) {
      const sheet = ModalSheet({
        id: 'ck-manual-modal',
        titleId: 'ck-manual-title',
        title: '手动添加 CK',
        size: 'md',
        closable: false,
        body: el('div', { className: 'mac-sheet__body' },
          el('textarea', {
            id: 'ck-manual-value',
            rows: 5,
            placeholder: '请输入 CK，每行一个',
            on: { input: syncManualSubmitButton },
          })
        ),
        footer: [
          Button({ id: 'cancel-manual-ck', label: '取消', size: 'sm', onClick: closeManual }),
          Button({ id: 'add-manual-ck', label: '添加并检测', variant: 'primary', size: 'sm', disabled: true, onClick: () => void addManual() }),
        ],
        onClose: closeManual,
      });
      manualHost.replaceWith(sheet);
    }
  }

  mountCkManagerModals();

  document.addEventListener('keydown', e => {
    if (e.key !== 'Escape') return;
    if (groupPicker?.isOpen()) groupPicker.setOpen(false);
    else if (!get('ck-manual-modal').hidden) closeManual();
    else if (!get('ck-manager-modal').hidden) closeManager();
  });

  window.openCkManagerModal = () => void openManager();
  window.importCollectionCookiesFromGroups = importGroupCookies;
  window.restorePersistedCollectionCookies = restorePersistedCollectionCookies;
  window.syncAutoImportedCollectionCookies = syncAutoImportedCollectionCookies;
  ZApp.registerReset(() => {
    groupPicker?.setOpen(false);
    selected.clear();
    if (get('ck-manager-modal')) get('ck-manager-modal').hidden = true;
    if (get('ck-manual-modal')) get('ck-manual-modal').hidden = true;
  });
})();
