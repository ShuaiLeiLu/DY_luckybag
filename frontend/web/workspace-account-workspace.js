'use strict';

let removedTaskWindowIds = new Set();

function selectedTaskAccounts() {
  return [...get('account-grid-rows').querySelectorAll('input[name="task-account-window"]:checked')];
}

function selectedTaskAccount() {
  const [first, second] = selectedTaskAccounts();
  return second ? undefined : first;
}

function collectionGroupIDsForWindows(checked) {
  const windowIDs = new Set(checked.map(input => String(input.value)));
  return taskAccountCatalog
    .filter(group => (group.windows ?? []).some(window => windowIDs.has(String(window.id))))
    .map(group => Number(group.id))
    .filter(id => Number.isInteger(id) && id > 0);
}

async function importCollectionCookiesForTask(checked) {
  const importCookies = window.importCollectionCookiesFromGroups;
  if (typeof importCookies !== 'function') throw new Error('本机采集 CK 导入入口不可用。');
  const groupIDs = collectionGroupIDsForWindows(checked);
  if (groupIDs.length === 0) throw new Error('请选择有窗口的分组');
  const imported = await importCookies(groupIDs);
  if (!imported?.usable) throw new Error(imported?.message ?? '没有导入到可用的采集 CK。');
  showToast(imported.message);
  return imported;
}

function selectedTaskAccountGroups() {
  return [...get('task-account-groups').querySelectorAll('input[name="task-account-group"]:checked')];
}

function currentWorkspaceUserName() {
  return currentUserInfo?.userName || '';
}

function taskAccountGroupLoadKey() {
  const userName = currentWorkspaceUserName();
  return userName ? `zhisuan-task-account-groups:${userName}` : '';
}

function taskAccountRemovedKey() {
  const userName = currentWorkspaceUserName();
  return userName ? `zhisuan-task-removed-windows:${userName}` : '';
}

function restoreTaskAccountLoadState() {
  const key = taskAccountGroupLoadKey();
  if (!key || key === taskAccountLoadKey) return;
  taskAccountLoadKey = key;
  try {
    const saved = JSON.parse(localStorage.getItem(key));
    loadedTaskAccountGroupIds = Array.isArray(saved) ? saved.map(String) : [];
  } catch {
    loadedTaskAccountGroupIds = [];
  }
  try {
    const removed = JSON.parse(localStorage.getItem(taskAccountRemovedKey()));
    removedTaskWindowIds = new Set(Array.isArray(removed) ? removed.map(String) : []);
  } catch {
    removedTaskWindowIds = new Set();
  }
}

function persistTaskAccountLoadState() {
  const key = taskAccountLoadKey || taskAccountGroupLoadKey();
  if (!key) return;
  taskAccountLoadKey = key;
  try {
    localStorage.setItem(key, JSON.stringify(loadedTaskAccountGroupIds));
    const removedKey = taskAccountRemovedKey();
    if (removedKey) localStorage.setItem(removedKey, JSON.stringify([...removedTaskWindowIds]));
  } catch {
    // Keep in-memory state when storage is unavailable.
  }
}

function loadedTaskAccountGroups() {
  const loaded = new Set(loadedTaskAccountGroupIds.map(String));
  return taskAccountCatalog.filter(group => loaded.has(String(group.id)));
}

function loadedTaskAccountWindows() {
  return loadedTaskAccountGroups().flatMap(group =>
    (group.windows ?? [])
      .filter(windowRecord => !removedTaskWindowIds.has(String(windowRecord.id)))
      .map(windowRecord => ({ group, window: windowRecord }))
  );
}

function taskWindowTemplateCacheKey() {
  const userName = currentWorkspaceUserName();
  return userName ? `zhisuan-task-window-templates:${userName}` : '';
}

function readTaskWindowTemplateCache() {
  const key = taskWindowTemplateCacheKey();
  if (!key) return {};
  try {
    const saved = JSON.parse(localStorage.getItem(key));
    return saved && typeof saved === 'object' && !Array.isArray(saved) ? saved : {};
  } catch {
    return {};
  }
}

function writeTaskWindowTemplateCache(cache) {
  const key = taskWindowTemplateCacheKey();
  if (!key) return;
  try {
    localStorage.setItem(key, JSON.stringify(cache));
  } catch {
    // Keep resolved template in memory when storage is unavailable.
  }
}

function resolveTaskWindowTemplates() {
  if (!Array.isArray(availableTemplates) || availableTemplates.length === 0) return;
  const cache = readTaskWindowTemplateCache();
  const first = availableTemplates[0];
  for (const { window: win } of loadedTaskAccountWindows()) {
    if (win.scheduleActive) continue;
    if (win.templateId && win.boundTemplateId === undefined) win.boundTemplateId = win.templateId;
    const bound = availableTemplates.find(template => String(template.id) === String(win.templateId));
    const cached = availableTemplates.find(template => String(template.id) === String(cache[win.id]));
    const resolved = bound || cached || first;
    if (!resolved) continue;
    win.templateId = resolved.id;
    win.templateName = resolved.name;
    cache[win.id] = resolved.id;
  }
  writeTaskWindowTemplateCache(cache);
}

function replaceDeletedTaskWindowTemplate(deletedId, replacementId) {
  if (!replacementId) return;
  const cache = readTaskWindowTemplateCache();
  for (const { window: win } of loadedTaskAccountWindows()) {
    if (String(win.templateId) === String(deletedId) || String(cache[win.id]) === String(deletedId)) {
      win.templateId = replacementId;
      cache[win.id] = replacementId;
    }
  }
  writeTaskWindowTemplateCache(cache);
}

function loadTaskAccountGroups({ append = false, groupIds = selectedTaskAccountGroups().map(input => input.value) } = {}) {
  const known = new Set(taskAccountCatalog.map(group => String(group.id)));
  const valid = [...new Set(groupIds.map(String))].filter(id => known.has(id));
  if (!append && valid.length === 0) {
    loadedTaskAccountGroupIds = [];
    removedTaskWindowIds.clear();
    persistTaskAccountLoadState();
    updateTaskAccountControls();
    void checkBrowserRuntime();
    return true;
  }
  if (valid.length === 0) {
    showToast('请先选择窗口分组', true);
    return false;
  }
  if (append) {
    loadedTaskAccountGroupIds = [...new Set([...loadedTaskAccountGroupIds, ...valid])];
    for (const group of taskAccountCatalog) {
      if (valid.includes(String(group.id))) {
        for (const win of group.windows ?? []) removedTaskWindowIds.delete(String(win.id));
      }
    }
  } else {
    loadedTaskAccountGroupIds = valid;
    removedTaskWindowIds.clear();
  }
  persistTaskAccountLoadState();
  updateTaskAccountControls();
  void checkBrowserRuntime();
  return true;
}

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

let taskAccountContextMenu;

function closeTaskAccountContextMenu() {
  if (!taskAccountContextMenu) return;
  taskAccountContextMenu.remove();
  taskAccountContextMenu = undefined;
}

function showTaskAccountContextMenu(event, context) {
  event.preventDefault();
  event.stopPropagation();
  closeTaskAccountContextMenu();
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
  const menu = document.createElement('div');
  menu.className = 'task-context-menu';
  menu.setAttribute('role', 'menu');
  menu.addEventListener('pointerdown', pointer => pointer.stopPropagation());
  for (const item of items) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'task-context-menu__item';
    button.setAttribute('role', 'menuitem');
    button.textContent = item.label;
    button.addEventListener('click', () => {
      closeTaskAccountContextMenu();
      void runTaskAccountContextAction(context, item.action);
    });
    menu.append(button);
  }
  document.body.append(menu);
  const left = Math.min(event.clientX, window.innerWidth - menu.offsetWidth - 8);
  const top = Math.min(event.clientY, window.innerHeight - menu.offsetHeight - 8);
  menu.style.left = `${Math.max(8, left)}px`;
  menu.style.top = `${Math.max(8, top)}px`;
  taskAccountContextMenu = menu;
}

function taskWindowCheckbox(windowID) {
  return [...get('account-grid-rows').querySelectorAll('input[name="task-account-window"]')]
    .find(input => input.value === String(windowID));
}

async function runTaskAccountContextAction(context, action) {
  if (!authenticated || busy) return;
  if (context.contextType === 'group') {
    if (action === 'group-load') {
      const checkbox = [...get('task-account-groups').querySelectorAll('input[name="task-account-group"]')]
        .find(input => input.value === String(context.group.id));
      if (!checkbox) {
        showToast('分组已不存在，请刷新分组列表', true);
        return;
      }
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
      if (windows.length === 0) {
        showToast('该分组未加载', true);
        return;
      }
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
    if (!checkbox) {
      showToast('窗口已不存在，请重新加载窗口列表', true);
      return;
    }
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

document.addEventListener('pointerdown', event => {
  if (taskAccountContextMenu && !taskAccountContextMenu.contains(event.target)) closeTaskAccountContextMenu();
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape') closeTaskAccountContextMenu();
});
document.addEventListener('scroll', closeTaskAccountContextMenu, true);
window.addEventListener('resize', closeTaskAccountContextMenu);
window.addEventListener('blur', closeTaskAccountContextMenu);
