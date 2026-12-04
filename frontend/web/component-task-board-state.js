'use strict';

let removedTaskWindowIds = new Set();

function selectedTaskAccounts() {
  const rows = get('account-grid-rows');
  return rows ? [...rows.querySelectorAll('input[name="task-account-window"]:checked')] : [];
}

function selectedTaskAccountGroups() {
  const host = get('task-account-groups');
  return host ? [...host.querySelectorAll('input[name="task-account-group"]:checked')] : [];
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
  } catch { /* ignore */ }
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
  } catch { /* ignore */ }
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

function liveLotteryMembers(task) {
  return task?.tasks ?? (task ? [task] : []);
}

function liveLotteryMemberActive(task) {
  return ['waiting', 'prepared', 'joined'].includes(task?.status);
}

function liveLotteryActive() {
  return liveLotteryMembers(liveLotteryTask).some(liveLotteryMemberActive);
}

function selectedLiveTasks(accounts = selectedTaskAccounts()) {
  const windows = new Set(accounts.map(input => Number(input.value)));
  return liveLotteryMembers(liveLotteryTask).filter(task => windows.has(task.windowId) && liveLotteryMemberActive(task));
}
