'use strict';
let taskSchedulePlans = [];
let taskScheduleFilter = 'all';
let taskScheduleLoadError = '';
function renderTaskScheduleTemplateChoices(selected) {
  const field = get('task-schedule-template');
  const options = [['', '请选择已保存的模板'], ...availableTemplates.map(template => [String(template.id), template.name])];
  if (selected && !options.some(([id]) => id === selected)) options.push([selected, '模板已失效']);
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
  get('task-schedule-editor-title').textContent = plan ? '编辑定时任务' : '新增定时任务';
  get('task-schedule-name').value = plan?.name ?? '';
  get('task-schedule-groups').value = plan?.groupIds.join(', ') ?? '';
  get('task-schedule-legacy-group').hidden = !plan?.groupIds.length;
  renderScheduleBrowserGroupChoices((plan?.browserGroupIds ?? []).map(String));
  get('task-schedule-start').value = plan?.startTime ?? '09:00';
  get('task-schedule-end').value = plan?.endTime ?? '11:00';
  get('task-schedule-create-enabled').hidden = Boolean(plan);
  get('task-schedule-enabled').checked = plan?.enabled ?? true;
  renderTaskScheduleTemplateChoices(plan?.templateId ? String(plan.templateId) : '');
  setTaskScheduleFormError('');
}
const scheduleStateLabels = {
  waiting: '等待开始',
  starting: '启动中',
  running: '运行中',
  stopping: '停止中',
  completed: '今日完成',
  skipped: '本时段已跳过',
  interrupted: '已中断',
  error: '异常',
  failed: '异常',
  disabled: '未启用',
};
const scheduleRunningStates = new Set(['starting', 'running', 'stopping']);
function scheduleHasCurrentRun(plan) {
  return scheduleRunningStates.has(plan.state);
}
function scheduleStateLabel(plan) {
  if (!plan.enabled && !scheduleHasCurrentRun(plan)) return '未启用';
  return scheduleStateLabels[plan.state] ?? '等待开始';
}
function setTaskScheduleLoadError(text) {
  taskScheduleLoadError = text || '';
  const box = get('task-schedules-error');
  if (!box) return;
  box.hidden = !taskScheduleLoadError;
  get('task-schedules-error-text').textContent = taskScheduleLoadError;
}
function setTaskScheduleFormError(text) {
  const box = get('task-schedule-error');
  if (!box) return;
  box.hidden = !text;
  box.textContent = text || '';
}
function filteredTaskSchedules() {
  if (taskScheduleFilter !== 'running') return taskSchedulePlans;
  return taskSchedulePlans.filter(scheduleHasCurrentRun);
}
function updateScheduleFilter() {
  const runningCount = taskSchedulePlans.filter(scheduleHasCurrentRun).length;
  for (const button of get('task-schedules-filter').querySelectorAll('[data-schedule-filter]')) {
    const active = button.dataset.scheduleFilter === taskScheduleFilter;
    button.classList.toggle('is-active', active);
    button.setAttribute('aria-selected', String(active));
    button.textContent = button.dataset.scheduleFilter === 'running'
      ? `运行中 (${runningCount})`
      : `全部 (${taskSchedulePlans.length})`;
  }
}
function renderTaskSchedules(plans) {
  taskSchedulePlans = Array.isArray(plans) ? plans : [];
  updateScheduleFilter();
  const visiblePlans = filteredTaskSchedules();
  const rows = visiblePlans.map(plan => {
    const row = document.createElement('li');
    row.className = 'row';
    row.classList.toggle('is-running', scheduleHasCurrentRun(plan));
    row.classList.toggle('is-disabled', !plan.enabled && !scheduleHasCurrentRun(plan));
    const description = document.createElement('div');
    description.className = 'schedule-card__body';
    const title = document.createElement('strong');
    const status = document.createElement('small');
    title.textContent = plan.name;
    status.className = 'muted';
    const groups = plan.browserGroupNames ?? plan.groupIds;
    const windows = plan.liveWindowCount > 0 ? ` · ${plan.liveWindowCount} 个窗口` : '';
    status.textContent = `${plan.startTime}–${plan.endTime} · 每天 · ${(groups.length ? groups.join('、') : '分组已失效')} · ${plan.templateName || '模板已失效'}`;
    const state = document.createElement('span');
    state.className = 'schedule-card__state';
    state.title = plan.message || '';
    state.textContent = `${scheduleStateLabel(plan)}${windows}`;
    description.append(title, status, state);
    if (plan.message && (['error', 'skipped', 'interrupted'].includes(plan.state) || plan.message.includes('失败'))) {
      const problem = document.createElement('small');
      problem.className = 'schedule-card__problem';
      problem.textContent = plan.message;
      description.append(problem);
    }
    const controls = document.createElement('div');
    controls.className = 'actions';
    controls.append(recordButton('编辑', () => {
      if (!busy) editTaskSchedule(plan);
    }), recordButton(plan.enabled ? '停用' : '启用', button => run(button, 'workspace-message', async () => {
      const settings = await invoke('setTaskScheduleEnabled', { id: plan.id, enabled: !plan.enabled });
      if (editingTaskSchedule?.id === plan.id) editTaskSchedule(settings.find(item => item.id === plan.id));
      renderTaskSchedules(settings);
    })), recordButton('删除', button => {
      const hasCurrentRun = scheduleHasCurrentRun(plan);
      if (!window.confirm(hasCurrentRun ? '停止当前执行并删除此定时任务？' : '删除此定时任务？')) return;
      void run(button, 'workspace-message', async () => {
        const settings = await invoke('removeTaskSchedule', { id: plan.id });
        if (editingTaskSchedule?.id === plan.id) editTaskSchedule();
        renderTaskSchedules(settings);
        message('workspace-message', '定时任务已删除');
      });
    }, 'danger'));
    row.append(description, controls);
    return row;
  });
  get('task-schedules-list').replaceChildren(...rows);
  const empty = get('task-schedules-empty');
  empty.hidden = Boolean(taskScheduleLoadError) || rows.length !== 0;
  empty.textContent = taskScheduleFilter === 'running' ? '暂无运行中的任务' : '暂无定时任务';
  renderPanelSchedulesPreview(taskSchedulePlans);
}
async function refreshTaskSchedules() {
  clearTimeout(taskSchedulePoll);
  if (!authenticated || get('task-schedules').hidden) return;
  const generation = ++taskScheduleGeneration;
  const current = () => generation === taskScheduleGeneration && authenticated && !get('task-schedules').hidden;
  try {
    if (!busy) {
      const plans = await invoke('listTaskSchedules');
      if (!busy && current()) {
        setTaskScheduleLoadError('');
        renderTaskSchedules(plans);
      }
    }
  } catch (error) {
    if (current()) {
      setTaskScheduleLoadError(error.message || '定时任务读取失败');
      renderTaskSchedules(taskSchedulePlans);
    }
  } finally {
    if (current()) taskSchedulePoll = setTimeout(refreshTaskSchedules, 5000);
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
    const stateClass = scheduleHasCurrentRun(plan) ? ' is-running' : !plan.enabled ? ' is-disabled' : ' is-waiting';
    item.className = `schedule-preview-item${stateClass}`;
    const top = document.createElement('div');
    top.className = 'schedule-preview-item__top';
    const title = document.createElement('strong');
    title.textContent = plan.name;
    const badge = document.createElement('span');
    badge.className = 'status-tag' + (scheduleHasCurrentRun(plan) ? ' status-tag--running' : ['error', 'failed'].includes(plan.state) ? ' status-tag--error' : '');
    badge.textContent = scheduleStateLabel(plan);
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

get('task-schedules-filter').addEventListener('click', event => {
  const button = event.target.closest('[data-schedule-filter]');
  if (!button || button.dataset.scheduleFilter === taskScheduleFilter) return;
  taskScheduleFilter = button.dataset.scheduleFilter;
  renderTaskSchedules(taskSchedulePlans);
});
get('retry-task-schedules').addEventListener('click', () => {
  setTaskScheduleLoadError('');
  void refreshTaskSchedules();
  void refreshScheduleBrowserGroups();
});
get('task-schedule-browser-groups').addEventListener('change', syncScheduleGroupInputs);
get('new-task-schedule').addEventListener('click', () => {
  if (!busy) {
    editTaskSchedule();
    get('task-schedule-name').focus();
  }
});
get('cancel-task-schedule').addEventListener('click', () => {
  if (!busy) editTaskSchedule();
});
get('task-schedule-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  if (busy) return;
  const selectedGroups = selectedScheduleBrowserGroupIds();
  const legacyGroups = get('task-schedule-groups');
  const name = get('task-schedule-name').value.trim();
  const templateId = get('task-schedule-template').value;
  const startTime = get('task-schedule-start').value;
  const endTime = get('task-schedule-end').value;
  if (!name || (selectedGroups.length === 0 && (legacyGroups.disabled || !legacyGroups.value.trim())) || !templateId || !startTime || !endTime) {
    setTaskScheduleFormError('请填写名称、分组、模板及起止时间');
    return;
  }
  setTaskScheduleFormError('');
  busy = true;
  submit.disabled = true;
  message('workspace-message', '正在处理…');
  void (async () => {
    try {
      const plans = await invoke('saveTaskSchedule', {
        id: editingTaskSchedule?.id,
        revision: editingTaskSchedule?.revision,
        name,
        templateId,
        ...(selectedGroups.length > 0 ? { browserGroupIds: selectedGroups } : { groupIds: legacyGroups.value.split(/[,，]/) }),
        startTime,
        endTime,
        enabled: editingTaskSchedule ? undefined : get('task-schedule-enabled').checked,
      });
      editTaskSchedule();
      renderTaskSchedules(plans);
      message('workspace-message', '定时任务已保存');
    } catch (error) {
      setTaskScheduleFormError(error.message || '定时任务保存失败');
      message('workspace-message', '');
    } finally {
      submit.disabled = false;
      busy = false;
      updateTaskAccountControls();
    }
  })();
});
