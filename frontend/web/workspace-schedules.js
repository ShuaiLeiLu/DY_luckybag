'use strict';
let editingTaskSchedule;
let taskSchedulePoll;
let taskScheduleGeneration = 0;
let scheduleBrowserGroups = [];
let taskSchedulePlans = [];
let taskScheduleFilter = 'all';
let taskScheduleLoadError = '';

function resetTaskSchedulesView() {
  clearTimeout(taskSchedulePoll);
  taskScheduleGeneration++;
  scheduleBrowserGroups = [];
  taskSchedulePlans = [];
  taskScheduleFilter = 'all';
  setTaskScheduleLoadError('');
  get('task-schedules-list').replaceChildren();
  get('task-schedules-empty').hidden = false;
  closeTaskScheduleEditorModal();
  editTaskSchedule();
}

function renderTaskScheduleTemplateChoices(selected) {
  const field = get('task-schedule-template');
  const options = [['', '请选择已保存的模板'], ...availableTemplates.map(template => [String(template.id), template.name])];
  if (selected && !options.some(([id]) => id === selected)) options.push([selected, '模板已失效']);
  field.replaceChildren(...options.map(([id, title]) => new Option(title, id)));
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
  const sourceGroups = scheduleBrowserGroups.length ? scheduleBrowserGroups : taskAccountCatalog;
  const names = new Map(sourceGroups.map(group => [String(group.id), group.name]));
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
    if (authenticated) {
      scheduleBrowserGroups = Array.isArray(groups) ? groups : [];
      renderScheduleBrowserGroupChoices();
    }
  } catch (error) {
    if (authenticated) showToast(error.message, true);
  }
}

function openTaskScheduleEditorModal(plan) {
  editTaskSchedule(plan);
  get('task-schedule-modal').hidden = false;
  void refreshScheduleBrowserGroups();
  get('task-schedule-name').focus();
}

function closeTaskScheduleEditorModal() {
  get('task-schedule-modal').hidden = true;
  setTaskScheduleFormError('');
}

function editTaskSchedule(plan) {
  editingTaskSchedule = plan;
  get('task-schedule-editor-title').textContent = plan ? '编辑定时任务' : '新增定时任务';
  get('task-schedule-name').value = plan?.name ?? '';
  get('task-schedule-groups').value = plan?.groupIds?.join(', ') ?? '';
  get('task-schedule-legacy-group').hidden = !plan?.groupIds?.length;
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
  return scheduleRunningStates.has(plan?.state);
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
    row.className = 'schedule-sidebar-card';
    row.classList.toggle('is-running', scheduleHasCurrentRun(plan));
    row.classList.toggle('is-disabled', !plan.enabled && !scheduleHasCurrentRun(plan));

    const head = document.createElement('div');
    head.className = 'schedule-sidebar-card__head';
    const title = document.createElement('strong');
    title.textContent = plan.name;
    const toggle = document.createElement('input');
    toggle.type = 'checkbox';
    toggle.className = 'switch-input';
    toggle.checked = Boolean(plan.enabled);
    toggle.setAttribute('aria-label', `${plan.name} 启用开关`);
    toggle.addEventListener('change', () => {
      const nextEnabled = toggle.checked;
      const wasRunning = scheduleHasCurrentRun(plan);
      if (!nextEnabled && wasRunning) showToast('已关闭定时任务，正在停止当前执行');
      void run(toggle, null, async () => {
        const settings = await invoke('setTaskScheduleEnabled', { id: plan.id, enabled: nextEnabled });
        renderTaskSchedules(settings);
        showToast(nextEnabled ? '定时任务已开启' : '定时任务已关闭');
      });
    });
    head.append(title, toggle);

    const timeRow = document.createElement('div');
    timeRow.className = 'schedule-sidebar-card__meta';
    timeRow.textContent = `${plan.startTime}–${plan.endTime} · 每天`;

    const groupRow = document.createElement('div');
    groupRow.className = 'schedule-sidebar-card__meta';
    const groups = plan.browserGroupNames ?? plan.groupIds ?? [];
    groupRow.textContent = `${groups.length ? groups.join('、') : '分组已失效'} · ${plan.templateName || '模板已失效'}`;

    const footer = document.createElement('div');
    footer.className = 'schedule-sidebar-card__foot';
    const state = document.createElement('span');
    state.className = 'schedule-card__state';
    const windows = plan.liveWindowCount > 0 ? ` · ${plan.liveWindowCount} 个窗口` : '';
    state.title = plan.message || '';
    state.textContent = `${scheduleStateLabel(plan)}${windows}`;

    const actions = document.createElement('div');
    actions.className = 'schedule-sidebar-card__actions';
    const editBtn = recordButton('编辑', () => {
      if (!busy) openTaskScheduleEditorModal(plan);
    }, 'btn-xs');
    const delBtn = recordButton('删除', button => {
      const hasCurrentRun = scheduleHasCurrentRun(plan);
      if (!window.confirm(hasCurrentRun ? '停止当前执行并删除此定时任务？' : '删除此定时任务？')) return;
      void run(button, null, async () => {
        const settings = await invoke('removeTaskSchedule', { id: plan.id });
        if (editingTaskSchedule?.id === plan.id) closeTaskScheduleEditorModal();
        renderTaskSchedules(settings);
        showToast('定时任务已删除');
      });
    }, 'btn-xs danger');
    actions.append(editBtn, delBtn);
    footer.append(state, actions);

    row.append(head, timeRow, groupRow);
    if (plan.message && (['error', 'skipped', 'interrupted'].includes(plan.state) || plan.message.includes('失败'))) {
      const problem = document.createElement('small');
      problem.className = 'schedule-card__problem';
      problem.textContent = plan.message;
      row.append(problem);
    }
    row.append(footer);
    return row;
  });
  get('task-schedules-list').replaceChildren(...rows);
  const empty = get('task-schedules-empty');
  empty.hidden = Boolean(taskScheduleLoadError) || rows.length !== 0;
  empty.textContent = taskScheduleFilter === 'running' ? '暂无运行中的任务' : '暂无定时任务，点击右上角新建';
}

async function refreshTaskSchedules() {
  clearTimeout(taskSchedulePoll);
  if (!authenticated || get('task-board').hidden) return;
  const generation = ++taskScheduleGeneration;
  const current = () => generation === taskScheduleGeneration && authenticated && !get('task-board').hidden;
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
  if (!busy) openTaskScheduleEditorModal();
});
get('cancel-task-schedule').addEventListener('click', () => {
  if (!busy) closeTaskScheduleEditorModal();
});
get('close-task-schedule-modal')?.addEventListener('click', () => {
  if (!busy) closeTaskScheduleEditorModal();
});
get('task-schedule-modal')?.addEventListener('click', event => {
  if (event.target === event.currentTarget && !busy) closeTaskScheduleEditorModal();
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !get('task-schedule-modal').hidden && !busy) closeTaskScheduleEditorModal();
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
  if (startTime === endTime) {
    setTaskScheduleFormError('开始时间和结束时间不能相同');
    return;
  }
  const tpl = availableTemplates.find(item => String(item.id) === String(templateId));
  if (tpl && typeof validateTemplateConfig === 'function') {
    const tplErr = validateTemplateConfig(templateObject(tpl.payload));
    if (tplErr) {
      setTaskScheduleFormError(`${tpl.name}：${tplErr}`);
      return;
    }
  }
  setTaskScheduleFormError('');
  const prevPlan = editingTaskSchedule ? taskSchedulePlans.find(p => p.id === editingTaskSchedule.id) : undefined;
  const wasRunning = Boolean(prevPlan && scheduleHasCurrentRun(prevPlan));
  const prevGroupsKey = (prevPlan?.browserGroupIds ?? []).join(',');
  const prevTemplateId = String(prevPlan?.templateId ?? '');
  busy = true;
  submit.disabled = true;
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
      const savedPlan = Array.isArray(plans) ? plans.find(p => editingTaskSchedule ? p.id === editingTaskSchedule.id : p.name === name) : undefined;
      const isRunning = Boolean(savedPlan && scheduleHasCurrentRun(savedPlan));
      const sameTarget = prevGroupsKey === selectedGroups.join(',') && prevTemplateId === String(templateId);
      closeTaskScheduleEditorModal();
      editTaskSchedule();
      renderTaskSchedules(plans);
      if (wasRunning && isRunning && sameTarget) showToast('已保存，当前执行已改用新的结束时间');
      else if (wasRunning && isRunning) showToast('已保存，已按新配置重启当前执行');
      else if (!wasRunning && isRunning) showToast('已保存，已按新时段立即开始执行');
      else if (wasRunning && !isRunning) showToast('已保存，当前执行已结束');
      else if (savedPlan?.state === 'skipped') showToast('已保存，今日时段已结束，明天生效', true);
      else showToast('定时任务已保存');
    } catch (error) {
      setTaskScheduleFormError(error.message || '定时任务保存失败');
    } finally {
      submit.disabled = false;
      busy = false;
      updateTaskAccountControls();
    }
  })();
});
