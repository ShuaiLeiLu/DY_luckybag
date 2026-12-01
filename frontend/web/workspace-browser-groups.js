'use strict';

function selectBrowserGroups(field, groups, selected) {
  const options = groups.map(group => new Option(group.name, String(group.id)));
  field.replaceChildren(...options);
  field.value = options.some(option => option.value === selected) ? selected : (options[0]?.value ?? '');
  field.disabled = options.length === 0;
}

function editBrowserGroup(group) {
  editingBrowserGroup = group?.id;
  get('browser-group-name').value = group?.name ?? '';
  get('save-browser-group').textContent = group ? '保存名称' : '新建分组';
  get('new-browser-group').hidden = !group;
  get('remove-browser-group').hidden = !group || group.windows.length !== 0;
}

function editBrowserWindow(windowRecord) {
  editingBrowserWindow = windowRecord?.id;
  get('browser-window-name').value = windowRecord?.name ?? '';
  selectBrowserGroups(get('browser-window-group'), browserGroups, get('browser-group-list').value);
  get('save-browser-window').textContent = windowRecord ? '保存窗口' : '添加窗口';
  get('new-browser-window').hidden = !windowRecord;
}

function renderBrowserWindows() {
  const group = browserGroups.find(entry => String(entry.id) === get('browser-group-list').value);
  editBrowserGroup(group);
  editBrowserWindow();
  const rows = (group?.windows ?? []).map(windowRecord => {
    const row = document.createElement('li');
    row.className = 'row';
    const title = document.createElement('strong');
    title.textContent = windowRecord.name;
    const controls = document.createElement('div');
    controls.className = 'actions';
    controls.append(recordButton('打开浏览器', button => run(button, 'workspace-message', async () => {
      const result = unwrap(await window.mygo.call('Workspace.OpenAccountBrowser', windowRecord.id));
      if (result?.success !== true) throw new Error(result?.msg || result?.message || '打开浏览器失败');
      if (result.focused === false) {
        message('workspace-message', `浏览器已打开，但置前台失败：${result.focusError || '未知错误'}`, true);
        return;
      }
      message('workspace-message', '已打开该账号的 Playwright 浏览器并置前台。');
    })), recordButton('关闭浏览器', button => run(button, 'workspace-message', async () => {
      unwrap(await window.mygo.call('Workspace.CloseAccountBrowser', windowRecord.id));
      message('workspace-message', '该账号的浏览器窗口已关闭。');
    })), recordButton('编辑', () => {
      if (busy) return;
      editBrowserWindow(windowRecord);
      get('browser-window-name').focus();
    }), recordButton('移除', button => {
      if (busy || !window.confirm(`将「${windowRecord.name}」从列表移除？本机浏览器资料会保留。`)) return;
      void run(button, 'workspace-message', async () => {
        await invoke('removeBrowserWindow', { id: windowRecord.id });
        await loadBrowserGroups();
        message('workspace-message', '窗口已从列表移除。');
      });
    }, 'danger'));
    row.append(title, controls);
    return row;
  });
  get('browser-window-list').replaceChildren(...rows);
  get('browser-window-empty').hidden = rows.length !== 0;
  get('browser-window-empty').textContent = group ? '当前分组还没有窗口。' : '先创建一个分组。';
  get('browser-window-form').hidden = !group;
}

function renderBrowserGroups(groups, selected = get('browser-group-list').value) {
  browserGroups = groups;
  selectBrowserGroups(get('browser-group-list'), groups, selected);
  renderBrowserWindows();
}

async function loadBrowserGroups(selected) {
  renderBrowserGroups(await invoke('listBrowserGroups'), selected);
}

get('refresh-browser-groups').addEventListener('click', event => run(event.currentTarget, 'workspace-message', async () => {
  await loadBrowserGroups();
  message('workspace-message', '');
}));
get('browser-group-list').addEventListener('change', renderBrowserWindows);
get('new-browser-group').addEventListener('click', () => {
  if (busy) return;
  editBrowserGroup();
  get('browser-group-name').focus();
});
get('browser-group-form').addEventListener('submit', event => {
  event.preventDefault();
  void run(get('save-browser-group'), 'workspace-message', async () => {
    const group = await invoke('saveBrowserGroup', { id: editingBrowserGroup, name: get('browser-group-name').value });
    await loadBrowserGroups(String(group.id));
    message('workspace-message', '分组已保存。');
  });
});
get('remove-browser-group').addEventListener('click', event => {
  if (busy || !editingBrowserGroup || !window.confirm('移除当前空分组？')) return;
  void run(event.currentTarget, 'workspace-message', async () => {
    await invoke('removeBrowserGroup', { id: editingBrowserGroup });
    await loadBrowserGroups();
    message('workspace-message', '分组已移除。');
  });
});
get('new-browser-window').addEventListener('click', () => {
  if (!busy) editBrowserWindow();
});
get('browser-window-form').addEventListener('submit', event => {
  event.preventDefault();
  void run(get('save-browser-window'), 'workspace-message', async () => {
    const groupId = get('browser-window-group').value;
    await invoke('saveBrowserWindow', { id: editingBrowserWindow, groupId, name: get('browser-window-name').value });
    await loadBrowserGroups(groupId);
    message('workspace-message', '窗口已保存。');
  });
});
