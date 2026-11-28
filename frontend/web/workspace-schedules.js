'use strict';

function renderTaskScheduleTemplateChoices(selected) {
  const field = get('task-schedule-template');
  const scheduledTemplates = availableTemplates.filter(template =>
    ['lottery', 'redBag'].includes(template.payload?.taskType?.value));
  const options = [['', '请选择模板'], ...scheduledTemplates.map(template => [String(template.id), template.name])];
  if (selected && !options.some(([id]) => id === selected)) options.push([selected, '模板不可用']);
  field.replaceChildren(...options.map(([id, title]) => {
    const option = document.createElement('option');
    option.value = id;
    option.textContent = title;
    return option;
  }));
  field.value = selected;
}

function selectedScheduleBrowserGroupIds() {
  return [...get('task-schedule-browser-groups').querySelectorAll('input:checked')].map(input => input.value);
}

function syncScheduleGroupInputs() {
  const usesLegacyGroups = !get('task-schedule-legacy-group').hidden && selectedScheduleBrowserGroupIds().length === 0;
  const legacy = get('task-schedule-groups');
  legacy.required = usesLegacyGroups;
  legacy.disabled = !usesLegacyGroups;
}

function renderScheduleBrowserGroupChoices(selected = selectedScheduleBrowserGroupIds()) {
  const names = new Map(scheduleBrowserGroups.map(group => [String(group.id), group.name]));
  for (const id of selected) if (!names.has(id)) names.set(id, `分组 #${id} 不可用`);
  const choices = [...names].map(([id, name]) => {
    const label = document.createElement('label');
    label.className = 'checkbox-row';
    const input = document.createElement('input');
    input.type = 'checkbox';
    input.value = id;
    input.checked = selected.includes(id);
    label.append(input, name);
    return label;
  });
  get('task-schedule-browser-groups').replaceChildren(...choices);
  get('task-schedule-no-groups').hidden = names.size !== 0;
  syncScheduleGroupInputs();
}

async function refreshScheduleBrowserGroups() {
  try {
    const groups = await invoke('listBrowserGroups');
    if (authenticated && !get('task-schedules').hidden) {
      scheduleBrowserGroups = groups;
      renderScheduleBrowserGroupChoices();
    }
  } catch (error) {
    if (authenticated && !get('task-schedules').hidden) message('workspace-message', error.message, true);
  }
}

function editTaskSchedule(plan) {
  editingTaskSchedule = plan;
  get('task-schedule-editor-title').textContent = plan ? '编辑定时任务' : '新建定时任务';
  get('task-schedule-name').value = plan?.name ?? '';
  get('task-schedule-execution').value = plan ? (plan.execution ?? 'test') : 'live';
  get('task-schedule-groups').value = plan?.groupIds.join(', ') ?? '';
  get('task-schedule-legacy-group').hidden = !plan?.groupIds.length;
  renderScheduleBrowserGroupChoices((plan?.browserGroupIds ?? []).map(String));
  get('task-schedule-start').value = plan?.startTime ?? '09:00';
  get('task-schedule-end').value = plan?.endTime ?? '11:00';
  get('task-schedule-create-enabled').hidden = Boolean(plan);
  get('task-schedule-enabled').checked = plan?.enabled ?? true;
  renderTaskScheduleTemplateChoices(plan?.templateId ? String(plan.templateId) : '');
}

const scheduleStateLabels = {
  waiting: '等待开始',
  disabled: '已停用',
  running: '运行中',
  stopping: '停止中',
  completed: '已完成',
  skipped: '已跳过',
  interrupted: '已中断',
  failed: '失败',
};

function renderTaskSchedules(plans) {
  const rows = plans.map(plan => {
    const row = document.createElement('li');
    row.className = 'row';
    const description = document.createElement('div');
    const title = document.createElement('strong');
    const status = document.createElement('small');
    title.textContent = plan.name;
    status.className = 'muted';
    const groups = plan.browserGroupNames ?? plan.groupIds;
    const execution = plan.execution === 'live' ? '直播执行' : '本机测试';
    const windows = plan.liveWindowCount > 0 ? `${plan.liveWindowCount} 个账号窗口` : '';
    status.textContent = [`${plan.startTime}–${plan.endTime}`, plan.templateName || '模板不可用', groups.join('、'), execution, windows, plan.legacyRun ? '原版记录' : '', scheduleStateLabels[plan.state], plan.message].filter(Boolean).join(' · ');
    description.append(title, status);
    const controls = document.createElement('div');
    controls.className = 'actions';
    controls.append(recordButton('编辑', () => {
      if (!busy) editTaskSchedule(plan);
    }), recordButton(plan.enabled ? '停用' : '启用', button => run(button, 'workspace-message', async () => {
      const settings = await invoke('setTaskScheduleEnabled', { id: plan.id, enabled: !plan.enabled });
      if (editingTaskSchedule?.id === plan.id) editTaskSchedule(settings.find(item => item.id === plan.id));
      renderTaskSchedules(settings);
      message('workspace-message', plan.enabled ? '计划已停用。' : '计划已启用。');
    })), recordButton('删除', button => {
      if (!window.confirm(`确定删除计划「${plan.name}」？`)) return;
      void run(button, 'workspace-message', async () => {
        const settings = await invoke('removeTaskSchedule', { id: plan.id });
        if (editingTaskSchedule?.id === plan.id) editTaskSchedule();
        renderTaskSchedules(settings);
        message('workspace-message', '计划已删除。');
      });
    }, 'danger'));
    plan.taskIds.forEach((taskId, index) => controls.append(recordButton(`查看 ${plan.taskGroups?.[index] || '任务'}`, button => run(button, 'workspace-message', async () => {
      const task = await invoke('getTestBagTask', { taskId });
      openView('task-board');
      showTestBagTask(task);
      get('task-board-title').focus();
    }))));
    if (plan.liveWindowCount > 0) {
      controls.append(recordButton('查看直播窗口', () => {
        if (busy) return;
        openView('task-board', plan.id);
        get('task-board-title').focus();
      }));
    }
    row.append(description, controls);
    return row;
  });
  get('task-schedules-list').replaceChildren(...rows);
  get('task-schedules-empty').hidden = rows.length !== 0;
  renderPanelSchedulesPreview(plans);
}

async function refreshTaskSchedules() {
  clearTimeout(taskSchedulePoll);
  if (!authenticated || get('task-schedules').hidden) return;
  const generation = ++taskScheduleGeneration;
  const current = () => generation === taskScheduleGeneration && authenticated && !get('task-schedules').hidden;
  try {
    if (!busy) {
      const plans = await invoke('listTaskSchedules');
      if (!busy && current()) renderTaskSchedules(plans);
    }
  } catch (error) {
    if (current()) message('workspace-message', error.message, true);
  } finally {
    if (current()) taskSchedulePoll = setTimeout(refreshTaskSchedules, 3000);
  }
}

function renderPanelSchedulesPreview(plans) {
  const container = get('panel-schedules-preview');
  if (!container) return;
  if (!plans?.length) {
    const empty = document.createElement('div');
    empty.className = 'scheduled-tasks__empty';
    empty.textContent = '暂无定时任务';
    container.replaceChildren(empty);
    return;
  }
  container.replaceChildren(...plans.map(plan => {
    const item = document.createElement('div');
    const stateClass = plan.state === 'running' ? ' is-running' : !plan.enabled ? ' is-disabled' : ' is-waiting';
    item.className = `schedule-preview-item${stateClass}`;
    const top = document.createElement('div');
    top.className = 'schedule-preview-item__top';
    const title = document.createElement('strong');
    title.textContent = plan.name;
    const badge = document.createElement('span');
    badge.className = 'status-tag' + (plan.state === 'running' ? ' status-tag--running' : plan.state === 'failed' ? ' status-tag--error' : '');
    badge.textContent = scheduleStateLabels[plan.state] ?? plan.state;
    top.append(title, badge);
    const meta = document.createElement('div');
    meta.className = 'schedule-preview-item__meta';
    const time = document.createElement('span');
    time.textContent = `${plan.startTime}–${plan.endTime}`;
    const tpl = document.createElement('span');
    tpl.textContent = plan.templateName || '未绑定模板';
    meta.append(time, tpl);
    item.append(top, meta);
    return item;
  }));
}

async function loadPanelSchedulesPreview() {
  try {
    const plans = await invoke('listTaskSchedules');
    if (authenticated) renderPanelSchedulesPreview(plans);
  } catch {
    // Keep current preview if background fetch fails.
  }
}

get('refresh-task-schedules').addEventListener('click', () => {
  void refreshTaskSchedules();
  void refreshScheduleBrowserGroups();
});
get('task-schedule-browser-groups').addEventListener('change', syncScheduleGroupInputs);
get('import-legacy-task-schedules').addEventListener('click', event => run(event.currentTarget, 'workspace-message', async () => {
  const result = unwrap(await window.mygo.call('Workspace.ImportLegacyTaskSchedules'));
  if (result.cancelled || result.empty) {
    message('workspace-message', result.empty ? '所选配置没有可迁移的定时计划或记录。' : '已取消迁移。');
    return;
  }
  renderTaskSchedules(await invoke('listTaskSchedules'));
  const details = [`迁移 ${result.plans} 个计划和 ${result.runs} 条记录`];
  if (result.duplicatePlans || result.duplicateRuns) details.push(`跳过 ${result.duplicatePlans} 个重复计划和 ${result.duplicateRuns} 条重复记录`);
  if (result.conflicts) details.push(`${result.conflicts} 个计划时段冲突`);
  if (result.unresolved) details.push(`${result.unresolved} 个计划等待匹配模板`);
  if (result.invalidPlans || result.invalidRuns) details.push(`跳过 ${result.invalidPlans} 个无效计划和 ${result.invalidRuns} 条无效记录`);
  if (result.unmatchedRuns) details.push(`${result.unmatchedRuns} 条记录缺少对应计划`);
  message('workspace-message', details.join('。') + '。');
}));
get('new-task-schedule').addEventListener('click', () => { if (!busy) editTaskSchedule(); });
get('task-schedule-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    const selectedGroups = selectedScheduleBrowserGroupIds();
    const legacyGroups = get('task-schedule-groups');
    const execution = get('task-schedule-execution').value;
    if (selectedGroups.length === 0 && (legacyGroups.disabled || execution === 'live')) throw new Error('请至少选择一个账号分组。');
    const plans = await invoke('saveTaskSchedule', {
      id: editingTaskSchedule?.id,
      revision: editingTaskSchedule?.revision,
      name: get('task-schedule-name').value,
      templateId: get('task-schedule-template').value,
      execution,
      ...(selectedGroups.length > 0 ? { browserGroupIds: selectedGroups } : { groupIds: legacyGroups.value.split(/[,，]/) }),
      startTime: get('task-schedule-start').value,
      endTime: get('task-schedule-end').value,
      enabled: editingTaskSchedule ? undefined : get('task-schedule-enabled').checked,
    });
    editTaskSchedule();
    renderTaskSchedules(plans);
    message('workspace-message', '计划已保存。');
  });
});
