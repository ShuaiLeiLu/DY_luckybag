'use strict';

(function () {
  let cookies = [];
  let selected = new Set();

  function cookieKey() {
    return globalThis.crypto?.randomUUID?.() ?? `ck-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  }

  function readCookies() {
    try {
      const parsed = JSON.parse(localStorage.getItem('cookieList') ?? '[]');
      return Array.isArray(parsed) ? parsed.filter(entry => entry && typeof entry.ck === 'string' && entry.ck) : [];
    } catch {
      return [];
    }
  }

  function writeCookies() {
    localStorage.setItem('cookieList', JSON.stringify(cookies));
    if (authenticated) {
      void window.mygo.call('Workspace.SetScheduledCollectionCookies', availableCollectionCookies()).catch(() => {});
    }
  }

  function statusLabel(status) {
    return status === 1 ? '正常' : status === 2 ? '已失效' : '正常';
  }

  async function checkStatuses(entries) {
    const statuses = unwrap(await window.mygo.call('Workspace.CheckLotteryCookies', entries.map(entry => entry.ck)));
    if (!Array.isArray(statuses) || statuses.length !== entries.length) throw new Error('CK 检查结果无效');
    entries.forEach((entry, index) => {
      entry.status = statuses[index] === 1 ? 1 : 2;
    });
  }

  async function importGroupCookies(groupIDs) {
    if (!Array.isArray(groupIDs) || groupIDs.length === 0) throw new Error('请选择分组');
    const imported = unwrap(await window.mygo.call('Workspace.ImportCollectionCookiesFromGroups', groupIDs));
    cookies = readCookies();
    const existing = new Set(cookies.map(entry => entry.ck));
    const importedEntries = Array.isArray(imported?.entries) ? imported.entries : [];
    const added = [];
    let duplicates = 0;
    for (const entry of importedEntries) {
      if (!entry || typeof entry.ck !== 'string' || !entry.ck) continue;
      if (existing.has(entry.ck)) {
        duplicates++;
        continue;
      }
      existing.add(entry.ck);
      added.push({
        key: cookieKey(),
        seq: entry.seq,
        groupName: entry.groupName,
        ck: entry.ck,
        status: 0,
      });
    }

    const empty = Number(imported?.empty) || 0;
    const malformed = Number(imported?.malformed) || 0;
    const detailFailed = Number(imported?.detailFailed) || 0;
    if (!importedEntries.length) {
      return {
        added: 0,
        usable: 0,
        message: `没有获取到可导入的 CK（空值 ${empty} 个，格式错误 ${malformed} 个，读取失败 ${detailFailed} 个）`,
      };
    }

    let invalid = 0;
    if (added.length > 0) {
      try {
        await checkStatuses(added);
      } catch {
        added.forEach(entry => { entry.status = 2; });
      }
      invalid = added.filter(entry => entry.status !== 1).length;
      cookies.push(...added);
      writeCookies();
      renderCookies();
    }

    const totalUsable = cookies.filter(entry => entry.status === 1).length;
    const newlyUsable = added.filter(entry => entry.status === 1).length;
    const summary = `新增 ${added.length} 个，可用 ${newlyUsable} 个，失效 ${invalid} 个，空值 ${empty} 个，格式错误 ${malformed} 个，读取失败 ${detailFailed} 个，重复 ${duplicates} 个`;
    return {
      added: added.length,
      usable: totalUsable,
      message: totalUsable > 0 ? `导入分组 CK 成功：${summary}` : `导入完成，但没有可用 CK：${summary}`,
    };
  }

  function syncImportButton() {
    const selectedCount = [...get('ck-browser-groups').selectedOptions].length;
    get('import-ck').disabled = selectedCount === 0;
  }

  function updateSummary() {
    const available = cookies.filter(entry => entry.status === 1).length;
    const invalid = cookies.filter(entry => entry.status === 2).length;
    get('ck-summary').textContent = `共 ${cookies.length} 条，正常 ${available}，已失效 ${invalid}`;
    get('check-all-ck').disabled = cookies.length === 0;
    get('delete-selected-ck').disabled = selected.size === 0;
    get('delete-selected-ck').textContent = selected.size ? `批量删除 (${selected.size})` : '批量删除';
    const selectAll = get('ck-select-all');
    if (selectAll) {
      selectAll.disabled = cookies.length === 0;
      selectAll.checked = cookies.length > 0 && selected.size === cookies.length;
      selectAll.indeterminate = selected.size > 0 && selected.size < cookies.length;
    }
  }

  function renderCookies() {
    const rows = cookies.map(entry => {
      const row = document.createElement('tr');
      const selectCell = document.createElement('td');
      const checkbox = document.createElement('input');
      checkbox.type = 'checkbox';
      checkbox.checked = selected.has(entry.key);
      checkbox.setAttribute('aria-label', `选择 ${entry.groupName || 'CK'}`);
      checkbox.addEventListener('change', () => {
        if (checkbox.checked) selected.add(entry.key);
        else selected.delete(entry.key);
        updateSummary();
      });
      selectCell.append(checkbox);

      const sequence = document.createElement('td');
      sequence.textContent = String(entry.seq ?? '-');
      const group = document.createElement('td');
      group.textContent = entry.groupName || '-';
      const value = document.createElement('td');
      const code = document.createElement('code');
      code.textContent = entry.ck;
      code.title = entry.ck;
      value.append(code);
      const status = document.createElement('td');
      const badge = document.createElement('span');
      badge.className = entry.status === 2 ? 'status-tag status-tag--error' : 'status-tag status-tag--running';
      badge.textContent = statusLabel(entry.status);
      status.append(badge);
      const actions = document.createElement('td');
      actions.className = 'browser-cookie-table__actions';
      const copy = document.createElement('button');
      copy.type = 'button';
      copy.className = 'btn-xs';
      copy.textContent = '复制';
      copy.addEventListener('click', async () => {
        try {
          await navigator.clipboard.writeText(entry.ck);
          showToast('CK 已复制');
        } catch {
          showToast('复制失败', true);
        }
      });
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.className = 'btn-xs danger';
      remove.textContent = '删除';
      remove.addEventListener('click', () => {
        cookies = cookies.filter(item => item.key !== entry.key);
        selected.delete(entry.key);
        writeCookies();
        renderCookies();
        if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
        showToast('已删除');
      });
      actions.append(copy, remove);
      row.append(selectCell, sequence, group, value, status, actions);
      return row;
    });
    if (!rows.length) {
      const row = document.createElement('tr');
      const cell = document.createElement('td');
      cell.colSpan = 6;
      cell.className = 'empty';
      cell.textContent = '暂无数据';
      row.append(cell);
      rows.push(row);
    }
    get('ck-list').replaceChildren(...rows);
    updateSummary();
  }

  async function loadGroups() {
    const select = get('ck-browser-groups');
    try {
      let groups;
      try {
        const synced = unwrap(await window.mygo.call('Workspace.SyncBrowserCatalog'));
        if (Array.isArray(synced?.groups)) groups = synced.groups;
      } catch { /* fall back to local catalog */ }
      if (!groups) {
        groups = unwrap(await window.mygo.call('Workspace.Request', 'listBrowserGroups', {}));
      }
      const previous = new Set([...select.selectedOptions].map(opt => opt.value));
      select.replaceChildren(...groups.map(group => {
        const option = new Option(group.name, String(group.id), false, previous.has(String(group.id)));
        option.disabled = !group.windows?.length;
        return option;
      }));
      syncImportButton();
    } catch (error) {
      showToast(error.message || '获取分组列表失败', true);
    }
  }

  async function openManager() {
    cookies = readCookies();
    selected = new Set();
    renderCookies();
    get('ck-manager-modal').hidden = false;
    get('close-ck-manager').focus();
    await loadGroups();
  }

  function closeManager() {
    get('ck-manager-modal').hidden = true;
    get('ck-manual-modal').hidden = true;
  }

  function openManual() {
    get('ck-manual-value').value = '';
    get('ck-manual-modal').hidden = false;
    get('ck-manual-value').focus();
  }

  function closeManual() {
    get('ck-manual-modal').hidden = true;
  }

  async function addManual() {
    const values = [...new Set(get('ck-manual-value').value.split(/\r?\n/).map(value => value.trim()).filter(Boolean))];
    if (!values.length) {
      showToast('请输入至少一个 CK', true);
      return;
    }
    const existing = new Set(cookies.map(entry => entry.ck));
    const added = values.filter(value => !existing.has(value)).map(ck => ({
      key: cookieKey(),
      seq: '-',
      groupName: '手动添加',
      ck,
      status: 0,
    }));
    if (!added.length) {
      showToast('输入的 CK 已存在', true);
      return;
    }
    const button = get('add-manual-ck');
    button.disabled = true;
    try {
      await checkStatuses(added);
      cookies.push(...added);
      writeCookies();
      renderCookies();
      closeManual();
      get('ck-manual-value').value = '';
      if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
      showToast(`成功添加 ${added.length} 个 CK`);
    } catch (error) {
      added.forEach(entry => { entry.status = 2; });
      cookies.push(...added);
      writeCookies();
      renderCookies();
      closeManual();
      showToast(error.message || '检查CK状态失败', true);
    } finally {
      button.disabled = false;
    }
  }

  get('manage-collection-ck')?.addEventListener('click', () => void openManager());
  get('close-ck-manager').addEventListener('click', closeManager);
  get('dismiss-ck-manager').addEventListener('click', closeManager);
  get('ck-manager-modal').addEventListener('click', event => {
    if (event.target === event.currentTarget) closeManager();
  });
  get('manual-add-ck').addEventListener('click', openManual);
  get('cancel-manual-ck').addEventListener('click', closeManual);
  get('ck-manual-modal').addEventListener('click', event => {
    if (event.target === event.currentTarget) closeManual();
  });
  get('ck-browser-groups').addEventListener('change', syncImportButton);
  get('ck-browser-groups').addEventListener('focus', () => void loadGroups());
  get('ck-select-all')?.addEventListener('change', event => {
    if (event.currentTarget.checked) {
      selected = new Set(cookies.map(entry => entry.key));
    } else {
      selected.clear();
    }
    renderCookies();
  });
  get('add-manual-ck').addEventListener('click', () => void addManual());
  get('import-ck').addEventListener('click', () => {
    const select = get('ck-browser-groups');
    const groupIDs = [...select.selectedOptions]
      .map(option => Number(option.value))
      .filter(id => Number.isInteger(id) && id > 0);
    if (groupIDs.length === 0) return;
    const button = get('import-ck');
    button.disabled = true;
    void (async () => {
      try {
        const result = await importGroupCookies(groupIDs);
        for (const opt of select.options) opt.selected = false;
        showToast(result.message, result.usable === 0);
        if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
      } catch (error) {
        showToast(error.message || '导入失败', true);
      } finally {
        syncImportButton();
      }
    })();
  });
  get('check-all-ck').addEventListener('click', () => void runCheckAll());
  async function runCheckAll() {
    if (!cookies.length) return;
    const button = get('check-all-ck');
    button.disabled = true;
    try {
      await checkStatuses(cookies);
      writeCookies();
      renderCookies();
      if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
      showToast('状态检测完成');
    } catch (error) {
      cookies.forEach(entry => { entry.status = 2; });
      writeCookies();
      renderCookies();
      showToast(error.message || '检查CK状态失败', true);
    } finally {
      button.disabled = cookies.length === 0;
    }
  }
  get('delete-selected-ck').addEventListener('click', () => {
    const count = selected.size;
    if (!count) return;
    cookies = cookies.filter(entry => !selected.has(entry.key));
    selected.clear();
    writeCookies();
    renderCookies();
    if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
    showToast(`已删除 ${count} 条 CK`);
  });
  window.importCollectionCookiesFromGroups = importGroupCookies;
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape') return;
    if (!get('ck-manual-modal').hidden) closeManual();
    else if (!get('ck-manager-modal').hidden) closeManager();
  });
})();
