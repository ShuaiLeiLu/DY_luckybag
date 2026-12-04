'use strict';

let editingTaskSchedule;
let taskSchedulePoll;
let taskScheduleGeneration = 0;
let scheduleBrowserGroups = [];
let taskSchedulePlans = [];
let taskScheduleFilter = 'all';
let taskScheduleLoadError = '';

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
const scheduleHasCurrentRun = plan => scheduleRunningStates.has(plan?.state);
const scheduleStateLabel = plan => (!plan.enabled && !scheduleHasCurrentRun(plan) ? '未启用' : (scheduleStateLabels[plan.state] ?? '等待开始'));

function setTaskScheduleLoadError(text) {
  taskScheduleLoadError = text || '';
  const box = get('task-schedules-error');
  if (!box) return;
  box.hidden = !taskScheduleLoadError;
  if (get('task-schedules-error-text')) get('task-schedules-error-text').textContent = taskScheduleLoadError;
}

function setTaskScheduleFormError(text) {
  const box = get('task-schedule-error');
  if (!box) return;
  box.hidden = !text;
  box.textContent = text || '';
}

function renderTaskScheduleTemplateChoices(selected) {
  const field = get('task-schedule-template');
  if (!field) return;
  const options = [['', '请选择已保存的模板'], ...availableTemplates.map(template => [String(template.id), template.name])];
  if (selected && !options.some(([id]) => id === selected)) options.push([selected, '模板已失效']);
  field.replaceChildren(...options.map(([id, title]) => new Option(title, id)));
  field.value = selected;
}

function selectedScheduleBrowserGroupIds() {
  const host = get('task-schedule-browser-groups');
  return host ? [...host.querySelectorAll('input:checked')].map(input => input.value) : [];
}

function renderScheduleBrowserGroupChoices(selected = selectedScheduleBrowserGroupIds()) {
  const sourceGroups = scheduleBrowserGroups.length ? scheduleBrowserGroups : taskAccountCatalog;
  const names = new Map(sourceGroups.map(group => [String(group.id), group.name]));
  for (const id of selected) if (!names.has(id)) names.set(id, `分组 #${id} 不可用`);
  const choices = [...names].map(([id, name]) =>
    ZUI.Checkbox({ label: name, value: id, checked: selected.includes(id) })
  );
  get('task-schedule-browser-groups')?.replaceChildren(...choices);
  if (get('task-schedule-no-groups')) get('task-schedule-no-groups').hidden = names.size !== 0;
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

function editTaskSchedule(plan) {
  editingTaskSchedule = plan;
  if (get('task-schedule-editor-title')) get('task-schedule-editor-title').textContent = plan ? '编辑定时任务' : '新增定时任务';
  if (get('task-schedule-name')) get('task-schedule-name').value = plan?.name ?? '';
  renderScheduleBrowserGroupChoices((plan?.browserGroupIds ?? []).map(String));
  if (get('task-schedule-start')) get('task-schedule-start').value = plan?.startTime ?? '09:00';
  if (get('task-schedule-end')) get('task-schedule-end').value = plan?.endTime ?? '11:00';
  if (get('task-schedule-create-enabled')) get('task-schedule-create-enabled').hidden = Boolean(plan);
  if (get('task-schedule-enabled')) get('task-schedule-enabled').checked = plan?.enabled ?? true;
  renderTaskScheduleTemplateChoices(plan?.templateId ? String(plan.templateId) : '');
  setTaskScheduleFormError('');
}

function openTaskScheduleEditorModal(plan) {
  editTaskSchedule(plan);
  get('task-schedule-modal').hidden = false;
  void refreshScheduleBrowserGroups();
  get('task-schedule-name').focus();
}

function closeTaskScheduleEditorModal() {
  if (get('task-schedule-modal')) get('task-schedule-modal').hidden = true;
  setTaskScheduleFormError('');
}

function updateScheduleFilter() {
  const filterHost = get('task-schedules-filter');
  if (!filterHost) return;
  const runningCount = taskSchedulePlans.filter(scheduleHasCurrentRun).length;
  for (const button of filterHost.querySelectorAll('[data-schedule-filter]')) {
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
  const visiblePlans = taskScheduleFilter === 'running'
    ? taskSchedulePlans.filter(scheduleHasCurrentRun)
    : taskSchedulePlans;

  const rows = visiblePlans.map(plan => {
    const row = ZUI.el('li', {
      className: [
        'schedule-sidebar-card',
        scheduleHasCurrentRun(plan) ? 'is-running' : '',
        !plan.enabled && !scheduleHasCurrentRun(plan) ? 'is-disabled' : '',
      ].filter(Boolean).join(' '),
    });
    const toggle = ZUI.Switch({
      checked: Boolean(plan.enabled),
      ariaLabel: `${plan.name} 启用开关`,
      onChange: () => {
        const nextEnabled = toggle.checked;
        if (!nextEnabled && scheduleHasCurrentRun(plan)) showToast('已关闭定时任务，正在停止当前执行');
        void run(toggle, null, async () => {
          const settings = await invoke('setTaskScheduleEnabled', { id: plan.id, enabled: nextEnabled });
          renderTaskSchedules(settings);
          showToast(nextEnabled ? '定时任务已开启' : '定时任务已关闭');
        });
      },
    });
    const groups = plan.browserGroupNames ?? plan.groupIds ?? [];
    const windows = plan.liveWindowCount > 0 ? ` · ${plan.liveWindowCount} 个窗口` : '';
    const problem = plan.message && (['error', 'skipped', 'interrupted'].includes(plan.state) || plan.message.includes('失败'))
      ? ZUI.el('small', { className: 'schedule-card__problem', text: plan.message })
      : null;

    row.append(
      ZUI.el('div', { className: 'schedule-sidebar-card__head' }, ZUI.el('strong', { text: plan.name }), toggle),
      ZUI.el('div', { className: 'schedule-sidebar-card__meta', text: `${plan.startTime}–${plan.endTime} · 每天` }),
      ZUI.el('div', { className: 'schedule-sidebar-card__meta', text: `${groups.length ? groups.join('、') : '分组已失效'} · ${plan.templateName || '模板已失效'}` }),
      problem,
      ZUI.el('div', { className: 'schedule-sidebar-card__foot' },
        ZUI.el('span', { className: 'schedule-card__state', title: plan.message || '', text: `${scheduleStateLabel(plan)}${windows}` }),
        ZUI.el('div', { className: 'schedule-sidebar-card__actions' },
          ZUI.Button({ label: '编辑', size: 'xs', onClick: () => { if (!busy) openTaskScheduleEditorModal(plan); } }),
          ZUI.Button({
            label: '删除',
            size: 'xs',
            variant: 'danger',
            onClick: async event => {
              const button = event.currentTarget;
              const hasCurrentRun = scheduleHasCurrentRun(plan);
              const confirmed = await ZUI.confirm({
                title: hasCurrentRun ? '停止当前执行并删除此定时任务？' : '删除此定时任务？',
                okText: '删除',
                cancelText: '取消',
                danger: true,
              });
              if (!confirmed) return;
              void run(button, null, async () => {
                const settings = await invoke('removeTaskSchedule', { id: plan.id });
                if (editingTaskSchedule?.id === plan.id) closeTaskScheduleEditorModal();
                renderTaskSchedules(settings);
                showToast('定时任务已删除');
              });
            },
          })
        )
      )
    );
    return row;
  });

  get('task-schedules-list')?.replaceChildren(...rows);
  const empty = get('task-schedules-empty');
  if (empty) {
    empty.hidden = Boolean(taskScheduleLoadError) || rows.length !== 0;
    empty.textContent = taskScheduleFilter === 'running' ? '暂无运行中的任务' : '暂无定时任务，点击右上角新建';
  }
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

function resetTaskSchedulesView() {
  clearTimeout(taskSchedulePoll);
  taskScheduleGeneration++;
  scheduleBrowserGroups = [];
  taskSchedulePlans = [];
  taskScheduleFilter = 'all';
  setTaskScheduleLoadError('');
  get('task-schedules-list')?.replaceChildren();
  if (get('task-schedules-empty')) get('task-schedules-empty').hidden = false;
  closeTaskScheduleEditorModal();
  editTaskSchedule();
}

window.mountTaskSchedulesComponent = function mountTaskSchedulesComponent(sidebarHost, modalHost) {
  const { el, Button, IconButton, SegmentedControl, Switch, ModalSheet } = ZUI;

  const filterControl = SegmentedControl({
    id: 'task-schedules-filter',
    ariaLabel: '定时任务筛选',
    role: 'tablist',
    itemRole: 'tab',
    datasetKey: 'scheduleFilter',
    value: 'all',
    items: [
      { value: 'all', label: '全部 (0)' },
      { value: 'running', label: '运行中 (0)' },
    ],
    onChange: val => {
      if (val === taskScheduleFilter) return;
      taskScheduleFilter = val;
      renderTaskSchedules(taskSchedulePlans);
    },
  });

  sidebarHost.className = 'scheduled-tasks';
  sidebarHost.replaceChildren(
    el('div', { className: 'scheduled-tasks__header' },
      el('strong', { className: 'scheduled-tasks__title-label', text: '定时任务' }),
      IconButton({
        id: 'new-task-schedule',
        label: '新增定时任务',
        iconName: 'plus',
        onClick: () => { if (!busy) openTaskScheduleEditorModal(); },
      })
    ),
    el('div', { className: 'schedule-filter' }, filterControl),
    el('div', { id: 'task-schedules-error', className: 'schedule-load-error', hidden: true },
      el('span', { id: 'task-schedules-error-text' }),
      Button({
        id: 'retry-task-schedules',
        label: '重试',
        size: 'xs',
        onClick: () => {
          setTaskScheduleLoadError('');
          void refreshTaskSchedules();
          void refreshScheduleBrowserGroups();
        },
      })
    ),
    el('div', { className: 'scheduled-tasks__list' },
      el('p', { id: 'task-schedules-empty', className: 'empty', text: '暂无定时任务，点击右上角新建' }),
      el('ul', { id: 'task-schedules-list', className: 'schedule-sidebar-list', attrs: { 'aria-label': '定时任务列表' } })
    )
  );

  if (modalHost) {
    const form = el('form', { id: 'task-schedule-form', className: 'mac-sheet__body stack schedule-form-body', attrs: { novalidate: '' } },
      el('label', { className: 'stack-field' }, el('span', { text: '任务名称' }),
        el('input', { id: 'task-schedule-name', placeholder: '例如：晚间小包场', required: true, attrs: { maxlength: '60' } })
      ),
      el('fieldset', { id: 'task-schedule-group-picker', className: 'config-subbox stack' },
        el('legend', { text: '窗口分组' }),
        el('div', { id: 'task-schedule-browser-groups', className: 'checkbox-grid' }),
        el('p', { id: 'task-schedule-no-groups', className: 'muted', text: '暂无可用窗口分组' })
      ),
      el('label', { className: 'stack-field' }, el('span', { text: '任务模板' }),
        el('select', { id: 'task-schedule-template', required: true })
      ),
      el('div', { className: 'schedule-form__times' },
        el('label', { className: 'stack-field' }, el('span', { text: '开始时间' }),
          el('input', { id: 'task-schedule-start', type: 'time', value: '09:00', required: true })
        ),
        el('label', { className: 'stack-field' }, el('span', { text: '结束时间' }),
          el('input', { id: 'task-schedule-end', type: 'time', value: '11:00', required: true })
        )
      ),
      el('label', { id: 'task-schedule-create-enabled', className: 'mac-form-row mac-form-row--borderless mac-form-row--split' },
        el('span', { text: '启用' }),
        Switch({ id: 'task-schedule-enabled', checked: true })
      ),
      el('p', { className: 'schedule-form__hint', text: '保存后立即生效：只改时间会直接调整本轮结束时间；改分组或模板会按新配置重启。' }),
      el('p', { id: 'task-schedule-error', className: 'schedule-form__error', hidden: true, attrs: { role: 'alert' } }),
      el('div', { className: 'mac-sheet__footer' },
        Button({ id: 'cancel-task-schedule', label: '取消', size: 'sm', onClick: () => { if (!busy) closeTaskScheduleEditorModal(); } }),
        Button({ type: 'submit', label: '保存', variant: 'primary', size: 'sm' })
      )
    );

    const sheet = ModalSheet({
      id: 'task-schedule-modal',
      titleId: 'task-schedule-editor-title',
      title: '新增定时任务',
      size: 'md',
      cardClassName: 'schedule-modal__card',
      closeButtonId: 'close-task-schedule-modal',
      body: form,
      onClose: () => { if (!busy) closeTaskScheduleEditorModal(); },
    });
    modalHost.replaceWith(sheet);
  }

  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !get('task-schedule-modal')?.hidden && !busy) closeTaskScheduleEditorModal();
  });

  get('task-schedule-form')?.addEventListener('submit', event => {
    event.preventDefault();
    const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
    if (busy) return;
    const selectedGroups = selectedScheduleBrowserGroupIds();
    const name = get('task-schedule-name').value.trim();
    const templateId = get('task-schedule-template').value;
    const startTime = get('task-schedule-start').value;
    const endTime = get('task-schedule-end').value;
    if (!name || selectedGroups.length === 0 || !templateId || !startTime || !endTime) {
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
          browserGroupIds: selectedGroups,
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
        if (typeof updateTaskAccountControls === 'function') updateTaskAccountControls();
      }
    })();
  });

  ZApp.registerReset(resetTaskSchedulesView);
};
