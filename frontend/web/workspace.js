'use strict';

const get = id => document.getElementById(id);
const views = [...document.querySelectorAll('[data-view]')];
const historyDetailFields = [...document.querySelectorAll('[data-history-kinds]')];
let registerMode = false;
let authenticated = false;
let loginFormGeneration = 0;
let restoredPasswordFor;
const rememberedLoginKey = 'qihang-remembered-login';
let editingTemplate;
let selectedTemplateId;
let availableTemplates = [];
let templateCacheKey;
let templateDialogMode;
let templateDialogBusy = false;
let templateDirty = false;
let editingTaskSchedule;
let taskSchedulePoll;
let taskScheduleGeneration = 0;
let scheduleBrowserGroups = [];
let busy = false;
let historyQuery;
let historyResult;
let browserGroups = [];
let taskAccountCatalog = [];
let loadedTaskAccountGroupIds = [];
let taskAccountLoadKey;
let backpackRoomProbe;
let editingBrowserGroup;
let editingBrowserWindow;
let taskAccountGeneration = 0;
let roomAssignment;
let liveLotteryTask;
let liveLotteryPoll;
let liveLotteryGeneration = 0;
const roomRecheckInterval = 5000;
const roomRetrySeconds = [5, 10, 20, 30];
const exceptionTagLabels = {
  captcha: '滑块',
  muted: '禁言',
  offline: '掉线',
  missingLottery: '看不到福袋',
  insufficientBalance: '余额不足',
};

function message(id, text, failed = false) {
  const element = get(id);
  element.textContent = text;
  element.dataset.error = String(failed);
}

function setAuthMode(registering) {
  loginFormGeneration++;
  restoredPasswordFor = undefined;
  registerMode = registering;
  get('auth-title').textContent = registering ? '创建本地账号' : '登录本地工作台';
  get('auth-mode').textContent = registering ? '本地注册' : '登录';
  get('auth-submit').textContent = registering ? '创建账号' : '登录';
  get('auth-switch').textContent = registering ? '返回登录' : '创建账号';
  get('auth-help').textContent = registering ? '用户名为 6–20 位字母或数字，密码至少 8 位。不需要邀请码。' : '请输入你在这台电脑上创建的账号。';
  const loginTab = get('auth-tab-login');
  const registerTab = get('auth-tab-register');
  if (loginTab && registerTab) {
    loginTab.classList.toggle('auth-tab--active', !registering);
    loginTab.setAttribute('aria-selected', String(!registering));
    registerTab.classList.toggle('auth-tab--active', registering);
    registerTab.setAttribute('aria-selected', String(registering));
  }
  const password = get('password');
  password.value = '';
  get('remember-login').hidden = registering;
  if (registering) get('remember-password').checked = false;
  password.autocomplete = registering ? 'new-password' : 'current-password';
  if (registering) password.minLength = 8;
  else password.removeAttribute('minlength');
  message('auth-message', '');
}

function readRememberedLogin() {
  try {
    const saved = JSON.parse(localStorage.getItem(rememberedLoginKey));
    if (typeof saved?.userName === 'string' && /^[A-Za-z0-9]{6,20}$/.test(saved.userName)) return saved;
  } catch {
    // An unavailable browser store leaves the login form empty.
  }
  return null;
}

function writeRememberedLogin(value) {
  try {
    localStorage.setItem(rememberedLoginKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

async function restoreRememberedLogin() {
  const saved = readRememberedLogin();
  const preference = get('remember-password');
  preference.checked = saved?.rememberPassword === true;
  if (!saved) return;
  get('username').value = saved.userName;
  if (!preference.checked || typeof saved.protectedPassword !== 'string' || !saved.protectedPassword) return;
  const generation = loginFormGeneration;
  try {
    const password = unwrap(await window.mygo.call('Workspace.RestoreRememberedPassword', saved.userName, saved.protectedPassword));
    if (generation === loginFormGeneration && !authenticated && !registerMode && typeof password === 'string') {
      get('password').value = password;
      restoredPasswordFor = saved.userName;
    }
  } catch {
    if (generation === loginFormGeneration && !authenticated && !registerMode) {
      message('auth-message', '无法恢复记住的密码，请重新输入。', true);
    }
  }
}

function showAuth(text = '', failed = false) {
  authenticated = false;
  templateCacheKey = undefined;
  get('workspace').hidden = true;
  get('auth').hidden = false;
  get('account-name').textContent = '';
  if (typeof resetCollectionView === 'function') resetCollectionView();
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  showLiveLotteryTask();
  taskAccountGeneration++;
  get('task-account-groups').replaceChildren();
  loadedTaskAccountGroupIds = [];
  taskAccountLoadKey = undefined;
  message('task-account-status', '');
  get('task-wallet-results').replaceChildren();
  get('task-wallet-results').hidden = true;
  renderBackpackSummary([]);
  if (get('task-wallet-box')) get('task-wallet-box').hidden = true;
  backpackRoomProbe = undefined;
  get('backpack-room-probe-form').reset();
  get('backpack-room-probe-results').replaceChildren();
  get('backpack-room-probe-results').hidden = true;
  get('stop-backpack-room-probe').disabled = true;
  message('backpack-room-probe-status', '');
  taskAccountCatalog = [];
  syncAccountWorkspaceView();
  renderPanelSchedulesPreview([]);
  clearRoomAssignmentStatus();
  if (typeof renderBrowserGroups === 'function') renderBrowserGroups([]);
  get('template-list').replaceChildren();
  availableTemplates = [];
  selectedTemplateId = undefined;
  syncTestBagStartChoices();
  clearTimeout(taskSchedulePoll);
  taskScheduleGeneration++;
  scheduleBrowserGroups = [];
  taskSchedulePlans = [];
  taskScheduleFilter = 'all';
  setTaskScheduleLoadError('');
  get('task-schedules-list').replaceChildren();
  get('task-schedules-empty').hidden = false;
  editTaskSchedule();
  get('template-empty').hidden = true;
  closeTemplateDialog();
  if (typeof resetSettingsView === 'function') resetSettingsView();
  resetHistory();
  resetTemplate();
  get('report-schedule-form').reset();
  get('report-next').textContent = '';
  get('report-runs').replaceChildren();
  get('reports-empty').hidden = true;
  setAuthMode(false);
  message('auth-message', text, failed);
  get('username').focus();
  void restoreRememberedLogin();
}

async function invoke(action, payload) {
  return unwrap(await window.mygo.call('Workspace.Request', action, payload ?? {}));
}

function unwrap(result) {
  if (result.code === 401 && authenticated) {
    showAuth('会话已过期，请重新登录。', true);
  }
  if (result.code !== 200) throw new Error(result.message || '本地服务请求失败。');
  return result.data;
}

async function run(button, status, operation) {
  if (busy) return;
  busy = true;
  if (button) button.disabled = true;
  message(status, '正在处理…');
  try {
    await operation();
  } catch (error) {
    message(status, error.message || '操作失败。', true);
  } finally {
    if (button) button.disabled = false;
    busy = false;
    updateTaskAccountControls();
    if (typeof updateTemplateActionState === 'function') updateTemplateActionState();
  }
}

function recordButton(label, handler, className) {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = label;
  if (className) button.className = className;
  button.addEventListener('click', () => handler(button));
  return button;
}

async function checkHealth() {
  const button = get('check-health');
  const status = get('health');
  button.disabled = true;
  status.dataset.state = 'pending';
  status.textContent = '正在检查本地服务';
  try {
    const state = await invoke('health');
    if (!state?.ok || state.database !== 'postgresql') throw new Error('unexpected service');
    status.dataset.state = 'online';
    status.textContent = '本地数据库已连接';
  } catch {
    status.dataset.state = 'offline';
    status.textContent = '本地服务未就绪';
  } finally {
    button.disabled = false;
  }
}

function markCurrent(buttons, current, key) {
  for (const button of buttons) {
    if (button.dataset[key] === current) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
  }
}

function openView(view) {
  if (view === 'diagnostics') {
    openSettingsDrawer();
    return;
  }
  clearTimeout(taskSchedulePoll);
  if (typeof leaveCollectionView === 'function') leaveCollectionView();
  closeSettingsDrawer();
  closeTaskSchedules();
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  taskScheduleGeneration++;
  for (const section of document.querySelectorAll('.workspace-frame > section.view')) {
    section.hidden = section.id !== view;
  }
  markCurrent(views, view, 'view');
  message('workspace-message', '');
  if (view === 'task-board' && authenticated) {
    void refreshTaskAccounts();
    void refreshLiveLotteryTask();
    void loadPanelSchedulesPreview();
    void loadBoardCollectionSnapshot();
  }
  if (view === 'backpack' && authenticated) {
    void refreshTaskAccounts();
  }
}

function openSettingsDrawer() {
  if (!authenticated) return;
  get('diagnostics').hidden = false;
  get('settings-backdrop').hidden = false;
  get('account-settings-name').textContent = get('account-name').textContent || '-';
  if (typeof openSettingsTab === 'function') openSettingsTab('global');
  get('read-notification-sounds').click();
  void readLiveTaskConcurrency();
  void ensureDiagnosticsLoaded().catch(error => message('workspace-message', error.message, true));
  get('close-settings').focus();
}

function closeSettingsDrawer() {
  get('diagnostics').hidden = true;
  get('settings-backdrop').hidden = true;
}

get('close-settings').addEventListener('click', closeSettingsDrawer);
get('settings-backdrop').addEventListener('click', closeSettingsDrawer);
get('board-open-settings').addEventListener('click', openSettingsDrawer);

function openPanelView(view) {
  if (view === 'task-schedules') {
    openTaskSchedules();
    return;
  }
  openView(view);
  if (view === 'browser-accounts') {
    void run(get('refresh-browser-groups'), 'workspace-message', async () => {
      await loadBrowserGroups();
      message('workspace-message', '');
    });
  }
  if (view === 'reports') void refreshDailyReports();
}

function openTaskSchedules() {
  if (!authenticated || !get('task-schedules').hidden) return;
  get('task-schedules').hidden = false;
  setTaskScheduleLoadError('');
  renderTaskScheduleTemplateChoices(get('task-schedule-template').value);
  void refreshTaskSchedules();
  void refreshScheduleBrowserGroups();
  get('task-schedules-title').focus();
}

function closeTaskSchedules() {
  if (get('task-schedules').hidden) return;
  get('task-schedules').hidden = true;
  clearTimeout(taskSchedulePoll);
  taskScheduleGeneration++;
}

get('close-task-schedules').addEventListener('click', closeTaskSchedules);
get('task-schedules-backdrop').addEventListener('click', closeTaskSchedules);
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !get('task-schedules').hidden) closeTaskSchedules();
});

for (const button of document.querySelectorAll('[data-open-view]')) {
  button.addEventListener('click', () => openView(button.dataset.openView));
}

function parseJSON(id) {
  try { return JSON.parse(get(id).value); }
  catch { throw new Error('请输入有效的 JSON。'); }
}

function defaultTemplateConfig(kind = 'lottery') {
  const config = {
    taskModelVersion: 5,
    taskType: { value: kind, label: '任务类型（福袋、红包）' },
  };
  addMissingTemplateFields(config, redFilterDefaults);
  addMissingTemplateFields(config, redBagTemplateDefaults);
  addMissingTemplateFields(config, lotteryTemplateDefaults);
  addMissingTemplateFields(config, outcomeFilterDefaults);
  return config;
}

function resetTemplate() {
  editingTemplate = undefined;
  selectedTemplateId = undefined;
  templateDirty = false;
  get('template-editor-title').textContent = '任务模板';
  get('template-payload').value = JSON.stringify(defaultTemplateConfig(), null, 2);
  templateValueChanged();
  updateTemplateActionState();
  syncActiveTemplateCard();
}

function editTemplate(template) {
  editingTemplate = template;
  selectedTemplateId = template.id;
  templateDirty = false;
  get('template-editor-title').textContent = template.name;
  get('template-payload').value = JSON.stringify(templateObject(template.payload) ?? defaultTemplateConfig(), null, 2);
  templateValueChanged();
  updateTemplateActionState();
  syncActiveTemplateCard();
}

function rememberEditorInTemplate() {
  const config = readStructuredTemplate();
  if (!config || !editingTemplate) return;
  editingTemplate = { ...editingTemplate, payload: config };
  const index = availableTemplates.findIndex(template => template.id === editingTemplate.id);
  if (index >= 0) availableTemplates[index] = editingTemplate;
}

function selectTemplate(template) {
  if (busy) return;
  rememberEditorInTemplate();
  editTemplate(template);
}

function updateTemplateActionState() {
  const hasTemplate = Boolean(editingTemplate);
  get('duplicate-template').disabled = busy || !hasTemplate;
  get('rename-template').disabled = busy || !hasTemplate;
  get('delete-template').disabled = busy || !hasTemplate || availableTemplates.length <= 1;
  get('save-template').disabled = busy || !hasTemplate;
}

function readStructuredTemplate() {
  try { return templateObject(JSON.parse(get('template-payload').value)); }
  catch { return null; }
}

function activeTemplateSlot(config) {
  return config?.taskType?.value === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'fansClubOnly'
    ? 'paid' : 'free';
}

function syncTemplateFilterInputs(config, inputs) {
  const master = templateObject(config[redTimeSwitch]);
  const timeEnabled = Boolean(master?.enabled);
  const isRed = config.taskType?.value === 'redBag';
  for (const [id, key, member] of inputs) {
    const input = get(id);
    if (!input) continue;
    const saved = templateObject(config[key]);
    const isRoundBudget = key === 'cycleSingleAccountDuration' || key === 'cycleParticipationCount';
    const splitRound = isRoundBudget && config.taskType?.value === 'lottery' &&
      templateChoiceValue(config.lotteryBagScope) === 'all';
    const isLotteryTimeBound = lotteryTimeBounds.includes(key);
    const isRedTimeBound = redTimeBounds.includes(key);
    const timingSwitch = timingFieldSwitches[key];
    const enabled = timingSwitch ? Boolean(config[timingSwitch]?.enabled)
      : isLotteryTimeBound ? Boolean(config[lotteryTimeSwitch]?.enabled)
      : key === redTimeSwitch || isRedTimeBound ? timeEnabled
      : isRoundBudget && !isRed ? saved?.enabled === true : Boolean(saved?.enabled);
    input.disabled = member !== 'enabled' && !enabled;
    if (member === 'enabled') input.checked = enabled;
    else {
      const readMember = member === 'free' && isRoundBudget && !splitRound ? activeTemplateSlot(config) : member;
      const stored = (saved ?? templateFilterDefaults[key])[readMember];
      const legacyBound = afterDrawLegacyBounds[key];
      const raw = legacyBound !== undefined && config.afterDrawWaitDuration && !(Number(saved?.[readMember]) > 0)
        ? legacyBound : stored;
      const value = key === 'secondInspect' && !(Number(raw) > 0) ? saved?.value ?? raw : raw;
      const text = displayOptionalTemplateNumber(value);
      if (text === '' || !lotteryProbabilityFields.has(key)) {
        input.value = text;
      } else {
        input.value = String(Math.round(Number(text) * 100));
      }
    }
  }
}

function syncLotteryRange(config) {
  const saved = templateChoiceValue(config.lotteryRange);
  const range = ['small', 'large', 'custom'].includes(saved) ? saved : 'all';
  get('template-lottery-range').value = range;
  get('template-lottery-average-fields').hidden = range !== 'custom';
  for (const [id, key] of [['template-lottery-average-min', 'minAverageDiamond'], ['template-lottery-average-max', 'maxAverageDiamond']]) {
    const field = templateObject(config[key]) ?? lotteryTemplateDefaults[key];
    get(id).value = displayOptionalTemplateNumber(field.value);
  }
}

function syncLotteryScope(config) {
  const scope = templateChoiceValue(config.lotteryBagScope);
  get('template-lottery-scope-free').checked = scope !== 'fansClubOnly';
  get('template-lottery-scope-paid').checked = scope !== 'freeOnly';
}

function syncRedBagTypes(config) {
  const saved = selectedRedBagSubtypes(config);
  const selected = saved.length ? saved : templateRedBagTypes.diamond;
  for (const [type, { checkbox }] of templateRedChoices) checkbox.checked = selected.includes(type);
}

function syncTemplateMix(config) {
  const kind = config.taskType?.value;
  const scope = templateChoiceValue(config.lotteryBagScope);
  const duration = templateObject(config.cycleSingleAccountDuration);
  const count = templateObject(config.cycleParticipationCount);
  const shown = kind === 'lottery' && scope === 'all' &&
    (duration?.enabled !== false || count?.enabled !== false);
  get('template-lottery-mix-fields').hidden = !shown;
  if (!shown) return;
  const strategy = templateChoiceValue(config.bagMixStrategy);
  const selected = ['paidFirst', 'ratio', 'pattern'].includes(strategy) ? strategy : 'freeFirst';
  get('template-lottery-strategy').value = selected;
  get('template-lottery-pattern-fields').hidden = selected !== 'pattern';
  const pattern = templateChoiceValue(config.bagMixPattern);
  get('template-lottery-pattern').value = typeof pattern === 'string' ? pattern : lotteryTemplateDefaults.bagMixPattern.value;
  renderTemplatePatternPreview();
}

function normalizedPattern(value) {
  return String(value ?? '').replace(/免费/g, 'F').replace(/付费/g, 'P').replace(/免/g, 'F').replace(/付/g, 'P')
    .toUpperCase().replace(/[^FP]/g, '').slice(0, 32);
}

function renderTemplatePatternPreview() {
  const preview = get('template-lottery-pattern-preview');
  const pattern = normalizedPattern(get('template-lottery-pattern').value);
  const groups = [];
  for (let index = 0; index < pattern.length;) {
    const key = pattern[index];
    let size = 0;
    while (index + size < pattern.length && pattern[index + size] === key) size++;
    groups.push(`${size} ${key === 'F' ? '免' : '付'}`);
    index += size;
  }
  preview.hidden = !pattern;
  preview.textContent = pattern ? `执行顺序：${groups.slice(0, 8).join(' → ')}${groups.length > 8 ? ' → …' : ''} → 循环` : '';
}

function syncRestTemplate(config) {
  const mode = Number(config.cycleRestType?.value) === 3 ? '3' : Number(config.cycleRestType?.value) === 1 ? '1' : '2';
  const radio = document.querySelector(`input[name="template-rest-type"][value="${mode}"]`);
  if (radio) radio.checked = true;
  const kind = config.taskType?.value;
  get('template-rest-opposite-label').textContent = kind === 'redBag' ? '抢福袋代替休息' : '抢红包代替休息';
  const shown = mode === '3';
  get('template-rest-choice').hidden = !shown;
  const select = get('template-rest-template');
  select.disabled = !shown;
  if (!shown) return;
  const makeOption = (value, title) => {
    const option = document.createElement('option');
    option.value = value;
    option.textContent = title;
    return option;
  };
  const selected = String(config.cycleRestTaskTemplateId?.value ?? '');
  const opposite = kind === 'redBag' ? 'lottery' : 'redBag';
  const choices = availableTemplates.filter(template => templateObject(template.payload)?.taskType?.value === opposite);
  const match = choices.find(template => String(template.id) === selected)
    ?? choices.find(template => template.reference === selected || template.aliases?.includes(selected));
  const options = choices.map(template => makeOption(String(template.id), template.name));
  if (selected && !match) options.push(makeOption(selected, '模板不可用'));
  select.replaceChildren(makeOption('', '请选择相反任务模板'), ...options);
  select.value = match ? String(match.id) : selected;
}

function templateValueChanged() {
  const config = readStructuredTemplate();
  const kind = config?.taskType?.value === 'redBag' ? 'redBag' : config?.taskType?.value === 'lottery' ? 'lottery' : '';
  const showsFilters = kind === 'lottery' || kind === 'redBag';
  get('template-lottery-fields').hidden = kind !== 'lottery';
  get('template-red-fields').hidden = kind !== 'redBag';
  get('template-lottery-participation').hidden = kind !== 'lottery';
  get('template-red-participation').hidden = kind !== 'redBag';
  get('template-filter-title').textContent = kind === 'redBag' ? '红包筛选' : '福袋筛选';
  get('template-filter-description').textContent = kind === 'redBag'
    ? '至少选一种，支持多种' : '按活动范围、指标和直播间条件筛选';
  get('template-participation-title').textContent = '参与规则';
  get('template-participation-description').textContent = kind === 'redBag'
    ? '红包参与、消耗与开奖后行为' : '任一条件先达到即结束本轮，并使用该条件对应的休息时间；休息时间为 0 时不休息';
  get('template-round-fields').hidden = !showsFilters;
  get('template-outcome-filters').hidden = !showsFilters;
  get('template-outcome-filters').disabled = !showsFilters;
  get('template-account-limits').hidden = !showsFilters;
  get('template-account-limits').disabled = !showsFilters;
  get('template-allow-adjustment-field').hidden = !showsFilters;
  get('template-join-count-mode-field').hidden = !showsFilters;
  get('template-room-selection-field').hidden = !showsFilters;
  if (!config) return;
  const roomAccountLimit = get('template-room-account-limit');
  roomAccountLimit.value = String(templateRoomAccountLimit(config.maxAccountsPerRoom));
  syncTemplateMatchFields(config, showsFilters, kind === 'lottery');
  syncTemplateFilterInputs(config, roundFilterInputs);
  syncTemplateFilterInputs(config, activityTimingInputs);
  syncTemplateFilterInputs(config, outcomeFilterInputs);
  syncRestTemplate(config);
  syncTemplateMix(config);
  get('template-round-summary').textContent = kind === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'all'
    ? '先免费后付费：免费额度用完转付费，两类都用完即结束本轮'
    : '任一条件先达到即结束本轮，并使用该条件对应的休息时间；休息时间为 0 时不休息';
  const splitRound = kind === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'all';
  get('template-round-duration-paid').hidden = !splitRound;
  get('template-round-count-paid').hidden = !splitRound;
  get('template-round-duration-label').textContent = activeTemplateSlot(config) === 'paid' ? '付费' : '免费';
  get('template-round-count-label').textContent = activeTemplateSlot(config) === 'paid' ? '付费' : '免费';
  if (kind === 'lottery') {
    syncLotteryRange(config);
    syncLotteryScope(config);
    syncTemplateFilterInputs(config, lotteryFilterInputs);
  } else if (kind === 'redBag') {
    syncRedBagTypes(config);
    syncTemplateFilterInputs(config, redFilterInputs);
    syncTemplateFilterInputs(config, redActivityTimingInputs);
  }
}

function setTemplateField(config, key, value) {
  config[key] = { ...templateObject(config[key]), value };
}

function updateStructuredTemplate(update) {
  const config = readStructuredTemplate();
  if (!config) return;
  update(config);
  get('template-payload').value = JSON.stringify(config, null, 2);
  templateDirty = true;
  templateValueChanged();
}

function setTemplateFilter(key, member, value) {
  updateStructuredTemplate(config => {
    const current = templateObject(config[key]) ?? templateFilterDefaults[key];
    config[key] = { ...current, [member]: value };
    if (key === redTimeSwitch && value) {
      for (const bound of redTimeBounds) if (config[bound] === undefined) config[bound] = { ...redFilterDefaults[bound] };
    }
    if (key === lotteryTimeSwitch && value) {
      for (const bound of lotteryTimeBounds) if (config[bound] === undefined) config[bound] = { ...lotteryBudgetDefaults[bound] };
    }
    if (key === 'beforeJoinWait' && value) addMissingTemplateFields(config, beforeJoinDefaults);
    if (key === 'preciseSecondJoin' && value) addMissingTemplateFields(config, preciseJoinDefaults);
  });
}

for (const input of document.querySelectorAll('[data-red-subtype]')) {
  const type = input.dataset.redSubtype;
  templateRedChoices.set(type, { checkbox: input, label: input.closest('label') });
  input.addEventListener('change', () => updateStructuredTemplate(config => {
    const current = selectedRedBagSubtypes(config);
    const next = input.checked ? [...new Set([...current, type])] : current.filter(item => item !== type);
    if (next.length === 0) {
      input.checked = true;
      return;
    }
    setTemplateField(config, 'redBagSubTypes', next);
    setTemplateField(config, 'redBagRange', templateRedRange(config, next));
  }));
}

function populateBagSyncTemplates(select, selected, currentID) {
  const choices = availableTemplates.filter(template => templateObject(template.payload));
  select.replaceChildren(...choices.map(template => {
    const option = document.createElement('option');
    option.value = String(template.id);
    option.textContent = `${template.name} · ${template.payload.taskType?.value === 'redBag' ? '红包' : '福袋'}`;
    return option;
  }));
  const current = choices.find(template => String(template.id) === selected) ?? choices.find(template => template.id === currentID) ?? choices[0];
  select.value = current ? String(current.id) : '';
  return choices.length;
}

function syncTestBagStartChoices() {
  const select = get('test-bag-start-template');
  const choices = populateBagSyncTemplates(select, select.value);
  if (!choices) select.replaceChildren(new Option('请先保存一个任务模板', ''));
  updateTestBagStartControls();
}

function updateTestBagStartControls() {
  const select = get('test-bag-start-template');
  select.disabled = !select.value || Boolean(roomAssignment?.opening);
  updateTaskAccountControls();
}

function updateTaskAccountControls() {
  const selected = selectedTaskAccounts();
  const account = selected.length === 1 ? selected[0].value : undefined;
  const template = get('test-bag-start-template').value;
  if (roomAssignment && (roomAssignment.account !== account || roomAssignment.template !== template)) {
    clearRoomAssignmentStatus();
  }
  const opening = Boolean(roomAssignment?.opening);
  const live = liveLotteryActive();
  const locked = busy || opening;
  get('task-account-open').disabled = selectedTaskAccountGroups().length === 0 || locked;
  get('task-account-close').disabled = selected.length === 0 || locked;
  get('task-account-wallet').disabled = selected.length === 0 || locked;
  get('task-account-backpack').disabled = selected.length === 0 || locked;
  get('remove-task-windows').disabled = selected.length === 0 || locked;
  const probeAccounts = typeof backpackCheckedAccounts === 'function' ? backpackCheckedAccounts() : [];
  get('start-backpack-room-probe').disabled = probeAccounts.length === 0 || locked;
  for (const input of get('task-account-groups').querySelectorAll('input[name="task-account-group"]')) {
    input.disabled = locked || input.dataset.empty === 'true';
  }
  for (const input of get('account-grid-rows').querySelectorAll('input[name="task-account-window"]')) {
    input.disabled = locked;
  }
  const assign = get('assign-room');
  assign.textContent = roomAssignment && !opening ? '停止等待分房' : '分配直播间';
  assign.disabled = live || opening || (!roomAssignment && (busy || !account || !template));
  const start = get('start-live-lottery');
  const bound = selected.some(input => input.dataset.templateId);
  start.textContent = '开始任务';
  start.disabled = locked || selected.length === 0 || (!bound && !template);
  get('bind-window-template').disabled = locked || selected.length === 0 || !template;
  const stopSelected = get('stop-selected-live-lottery');
  stopSelected.disabled = locked || selectedLiveTasks(selected).length === 0;
  syncAccountWorkspaceView();
}

function cancelRoomAssignment() {
  if (roomAssignment) clearTimeout(roomAssignment.timer);
  roomAssignment = undefined;
}

function clearRoomAssignmentStatus() {
  cancelRoomAssignment();
  get('room-assignment-status').hidden = true;
  message('room-assignment-status', '');
}

function liveLotteryMembers(task) {
  return task?.tasks ?? (task ? [task] : []);
}

function liveLotteryMemberActive(task) {
  return ['waiting', 'prepared', 'joined'].includes(task.status);
}

function liveLotteryActive() {
  return liveLotteryMembers(liveLotteryTask).some(liveLotteryMemberActive);
}

function selectedLiveTasks(accounts = selectedTaskAccounts()) {
  const windows = new Set(accounts.map(input => Number(input.value)));
  return liveLotteryMembers(liveLotteryTask).filter(task => windows.has(task.windowId) && liveLotteryMemberActive(task));
}

function describeLiveLotteryTask(task) {
  const progress = task?.progress;
  const fill = progress?.fill;
  const activity = (fill?.taskType ?? task?.taskType) === 'redBag' ? '红包' : '福袋';
  const rest = progress?.resumeAt ? new Date(progress.resumeAt) : null;
  const afterDraw = new Date(progress?.afterDrawUntil);
  const waitingAfterDraw = afterDraw.getTime() > Date.now();
  const ready = progress?.matchMessage ? `${progress.matchMessage}。` : `等待符合模板的${activity}。`;
  const restTime = rest?.toLocaleTimeString('zh-CN', { hour12: false });
  const phase = fill ? `临时模板「${fill.templateName}」，主模板在 ${restTime} 恢复。` : '';
  const text = {
    waiting: task?.queued ? '已排队，等待可用窗口名额。' : waitingAfterDraw ? `开奖结果已保存，等待至 ${afterDraw.toLocaleTimeString('zh-CN', { hour12: false })}。`
      : fill ? (fill.blockedAt ? '临时模板已暂停。' : ready) : rest ? `休息至 ${restTime}。` : ready,
    prepared: `已核对${activity}，正在等待参与确认。`,
    joined: '已参与，正在等待开奖。',
    won: `${activity}面板显示已中奖。`,
    lost: `${activity}面板显示未中奖。`,
    unconfirmed: `${activity}结果未确认。`,
    failed: `${activity}任务失败。`,
    stopped: `${activity}任务已停止。`,
    completed: `${activity}任务已完成。`,
  }[task?.status] ?? '选择账号窗口和任务模板。';
  const reason = {
    accountParticipation: '达到账号总参与次数。',
    accountDuration: '达到账号总运行时长。',
    accountWins: '达到账号总中奖次数。',
    diamondBudget: '达到账号钻石额度。',
    roundDiamondBudget: '达到本轮钻石额度。',
    duration: '达到本轮时长。',
    participation: '达到本轮参与次数。',
    winCount: '达到本轮中奖次数。',
    noWinCount: '达到本轮连续未中奖次数。',
    cycleCount: '达到模板循环轮数。',
  }[progress?.reason] ?? '';
  const counts = progress ? `已参与 ${progress.joined} 场，中奖 ${progress.wins} 场。` : '';
  const temporary = progress?.temporaryJoined ? `临时模板累计参与 ${progress.temporaryJoined} 场，中奖 ${progress.temporaryWins ?? 0} 场。` : '';
  const joined = task?.joined && ['unconfirmed', 'stopped'].includes(task.status) ? '已看到参与确认。' : '';
  const room = task?.webRid && task.status !== 'stopped' ? `直播间 ${task.webRid}。` : '';
  const account = task?.accountSession === 'offline' ? '请检查账号是否掉线。'
    : task?.accountSession === 'online' ? '账号窗口已连接。' : '';
  return `${account}${phase}${text}${room}${counts}${temporary}${joined}${reason}${task?.message ?? ''}`;
}

function showLiveLotteryTask(task) {
  liveLotteryTask = task;
  const members = liveLotteryMembers(task);
  const batch = members.length > 1;
  const running = members.filter(liveLotteryMemberActive).length;
  const status = batch ? `${members.length} 个账号窗口，${running} 个执行中。` : describeLiveLotteryTask(members[0]);
  if (get('live-lottery-status').textContent !== status) {
    message('live-lottery-status', status, members.some(member => ['failed', 'unconfirmed'].includes(member.status)));
  }
  updateTaskAccountControls();
}

async function refreshLiveLotteryTask() {
  clearTimeout(liveLotteryPoll);
  const generation = ++liveLotteryGeneration;
  try {
    const response = await window.mygo.call('Workspace.LiveLotteryRunStatus');
    const task = unwrap(response);
    if (generation !== liveLotteryGeneration) return;
    showLiveLotteryTask(task);
  } catch (error) {
    if (generation !== liveLotteryGeneration) return;
    message('live-lottery-status', error.message || '无法读取直播任务状态。', true);
  }
  if (authenticated && liveLotteryActive()) liveLotteryPoll = setTimeout(refreshLiveLotteryTask, 1500);
}

function renderTaskAccounts(catalog) {
  restoreTaskAccountLoadState();
  taskAccountCatalog = Array.isArray(catalog) ? catalog : [];
  const knownGroups = new Set(taskAccountCatalog.map(group => String(group.id)));
  loadedTaskAccountGroupIds = loadedTaskAccountGroupIds.filter(id => knownGroups.has(String(id)));
  persistTaskAccountLoadState();
  get('task-account-groups').replaceChildren(...taskAccountCatalog.map(group => {
    const row = document.createElement('label');
    row.className = 'task-account-group group-table__row';
    row.setAttribute('role', 'row');

    const selectGroup = document.createElement('input');
    selectGroup.type = 'checkbox';
    selectGroup.name = 'task-account-group';
    selectGroup.value = String(group.id);
    selectGroup.dataset.empty = String(group.windows.length === 0);
    selectGroup.disabled = group.windows.length === 0 || busy;

    const name = document.createElement('span');
    name.className = 'group-table__name';
    name.title = group.name;
    name.textContent = group.name;

    const count = document.createElement('span');
    count.className = 'group-table__count';
    count.textContent = String(group.windows.length);

    row.dataset.groupId = String(group.id);
    row.append(selectGroup, name, count);
    row.addEventListener('contextmenu', event => {
      showTaskAccountContextMenu(event, { contextType: 'group', group });
    });
    return row;
  }));
  if (!selectedTaskAccount()) clearRoomAssignmentStatus();
  updateTaskAccountControls();
  renderBackpackAccounts();
}

async function refreshTaskAccounts() {
  const generation = ++taskAccountGeneration;
  try {
    const catalog = await invoke('listBrowserGroups');
    if (generation !== taskAccountGeneration || !authenticated) return;
    if (get('task-board').hidden && get('backpack').hidden) return;
    renderTaskAccounts(catalog);
    message('task-account-status', taskAccountCatalog.length ? '' : '请先添加账号窗口。');
  } catch (error) {
    if (generation === taskAccountGeneration && authenticated && (!get('task-board').hidden || !get('backpack').hidden)) {
      message('task-account-status', error.message, true);
    }
  }
}
window.refreshTaskAccounts = refreshTaskAccounts;

function waitForRoomAssignment(assignment, match) {
  assignment.opening = false;
  let delay = roomRecheckInterval;
  let status = assignment.roomIssue
    ? `${assignment.roomIssue} 正在等待其他符合模板条件的活动。`
    : '正在等待符合模板条件的活动。';
  if (match?.retryable) {
    const index = Math.min(assignment.retryCount, roomRetrySeconds.length - 1);
    const seconds = roomRetrySeconds[index];
    assignment.retryCount = index + 1;
    delay = seconds * 1000;
    status = `本地服务暂不可用，${seconds} 秒后重试分房。`;
  } else if (match?.status === 'NO_MATCH') {
    assignment.retryCount = 0;
    if (match.message) status = `${match.message}。`;
  }
  message('room-assignment-status', status);
  updateTestBagStartControls();
  assignment.timer = setTimeout(() => checkRoomAssignment(assignment), delay);
}

function isRoomMatch(result) {
  return result?.status === 'STRICT_MATCH' || result?.status === 'ADJUSTED_MATCH';
}

async function checkRoomAssignment(assignment) {
  if (roomAssignment !== assignment) return;
  if (busy) {
    waitForRoomAssignment(assignment);
    return;
  }
  const windowId = Number(assignment.account);
  const templateId = Number(assignment.template);
  const now = Date.now() / 1000;
  for (const [activityId, endTime] of assignment.skippedActivities) {
    if (endTime <= now) assignment.skippedActivities.delete(activityId);
  }
  const skippedActivityIds = [...assignment.skippedActivities.keys()];
  try {
    const response = await window.mygo.call('Workspace.Request', 'matchAccountRoom', { windowId, templateId, skippedActivityIds });
    if (roomAssignment !== assignment) return;
    if (response.retryable) {
      waitForRoomAssignment(assignment, response);
      return;
    }
    const match = unwrap(response);
    if (match.status !== 'NO_MATCH' && !isRoomMatch(match)) {
      throw new Error(match.message || '无法判定房间匹配结果。');
    }
    if (match.status === 'NO_MATCH' || busy) {
      waitForRoomAssignment(assignment, match);
      return;
    }
    assignment.opening = true;
    updateTestBagStartControls();
    await run(get('assign-room'), 'room-assignment-status', async () => {
      const response = skippedActivityIds.length
        ? await window.mygo.call('Workspace.AssignNextAccountRoom', windowId, templateId, skippedActivityIds)
        : await window.mygo.call('Workspace.AssignAccountRoom', windowId, templateId);
      if (roomAssignment !== assignment) return;
      if (response.retryable) {
        waitForRoomAssignment(assignment, response);
        return;
      }
      if (response.code !== 200 && isRoomMatch(response.data)) {
        waitForAnotherRoom(assignment, response.data.room, response.message || '未能打开分配的直播间。');
        return;
      }
      const result = unwrap(response);
      if (result.status === 'NO_MATCH') {
        waitForRoomAssignment(assignment, result);
      } else {
        showAssignedRoom(assignment, result);
      }
    });
  } catch (error) {
    if (roomAssignment !== assignment) return;
    message('room-assignment-status', error.message || '无法分配直播间。', true);
    cancelRoomAssignment();
    updateTestBagStartControls();
  } finally {
    if (roomAssignment === assignment && assignment.opening) {
      cancelRoomAssignment();
      updateTestBagStartControls();
    }
  }
}

function waitForAnotherRoom(assignment, room, reason) {
  const activityId = room?.lotteryId || room?.redBagId;
  if (!activityId || !Number.isInteger(room.endTime)) throw new Error(reason);
  assignment.skippedActivities.set(activityId, room.endTime);
  assignment.roomIssue = reason;
  assignment.retryCount = 0;
  waitForRoomAssignment(assignment);
}

function showAssignedRoom(assignment, result) {
  if (!isRoomMatch(result)) throw new Error(result.message || '无法判定房间匹配结果。');
  if (result.panel?.status === 'verification') {
    message('room-assignment-status', '直播间出现滑块验证，请检查账号窗口。', true);
    return;
  }
  const activity = result.panel?.kind === 'redBag' ? '红包' : '福袋';
  const failure = {
    roomChanged: `浏览器从直播间 ${result.room.webRid} 跳转到了其他页面。`,
    activityChanged: '直播间的福袋活动或开奖时间已变更。',
    activityIconClickFailed: `未能点击${activity}图标。`,
    activityPanelOpenFailed: `点击${activity}图标后未出现面板。`,
    unavailable: `未能打开${activity}面板。`,
    detailsUnavailable: '福袋面板已打开，暂未读到倒计时。',
    expired: '活动已结束。',
  }[result.panel?.status];
  if (failure) {
    waitForAnotherRoom(assignment, result.room, failure);
    return;
  }
  const panelMessage = result.panel?.participated ? '福袋面板显示已参与。' : ({
    visible: `已打开${activity}面板。`,
    activityUnconfirmed: `已打开${activity}面板，暂无法确认它属于分配的活动。`,
    commentRequired: '福袋面板显示参与需要发评论。',
  }[result.panel?.status] ?? '');
  const { countdownSeconds, participants, bagCount } = result.panel ?? {};
  const stats = [
    Number.isInteger(countdownSeconds) ? `面板倒计时 ${countdownSeconds} 秒` : '',
    Number.isInteger(participants) ? `${participants} 人已参加` : '',
    Number.isInteger(bagCount) ? `${bagCount} 个福袋` : '',
  ].filter(Boolean);
  const details = stats.length > 0 ? stats.join('，') + '。' : '';
  message('room-assignment-status', `已在所选账号窗口打开直播间 ${result.room.webRid}。${panelMessage}${details}`);
}

function readTemplateCache() {
  if (!templateCacheKey) return [];
  try {
    const templates = JSON.parse(localStorage.getItem(templateCacheKey));
    return Array.isArray(templates) ? templates.filter(template =>
      Number.isSafeInteger(template?.id) && template.id > 0 &&
      typeof template.name === 'string' && Number.isSafeInteger(template.revision) && template.revision > 0 &&
      Object.hasOwn(template, 'payload')) : [];
  } catch {
    return [];
  }
}

function updateTemplateList(templates) {
  renderTemplates(templates);
  if (!templateCacheKey) return;
  try {
    localStorage.setItem(templateCacheKey, JSON.stringify(templates));
  } catch {
    // Keep the confirmed templates available in this window if storage is unavailable.
  }
}

async function loadTemplates() {
  const key = templateCacheKey;
  const templates = await invoke('listTemplates');
  if (authenticated && templateCacheKey === key) updateTemplateList(templates);
}

async function refreshTemplatesWithCache() {
  try {
    await loadTemplates();
    return true;
  } catch (error) {
    if (!authenticated || !availableTemplates.length) throw error;
    return false;
  }
}

function templateListSubtitle(template) {
  const config = templateObject(template.payload) ?? {};
  const kind = config.taskType?.value;
  if (kind === 'lottery') {
    return { all: '全部', small: '小包', large: '大包', custom: '自定义' }[config.lotteryRange?.value] || '全部';
  }
  if (kind === 'redBag') {
    const types = selectedRedBagSubtypes(config);
    if (types.length === 0) return '钻石红包';
    if (types.length > 1) return `多选${types.length}种`;
    return testRedBagLabels[types[0]] || '红包';
  }
  return '未设置';
}

function renderTemplates(templates) {
  availableTemplates = templates;
  if (!templates.some(template => template.id === selectedTemplateId)) {
    selectedTemplateId = templates[0]?.id;
  }
  syncTestBagStartChoices();
  const rows = templates.map(template => {
    const row = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'template-card';
    button.dataset.templateId = String(template.id);
    const name = document.createElement('span');
    name.className = 'template-card__name';
    name.textContent = template.name;
    const subtitle = document.createElement('span');
    subtitle.className = 'template-card__subtitle';
    subtitle.textContent = templateListSubtitle(template);
    button.append(name, subtitle);
    button.addEventListener('click', () => selectTemplate(template));
    row.append(button);
    return row;
  });
  get('template-list').replaceChildren(...rows);
  get('template-empty').hidden = rows.length !== 0;
  get('template-empty').textContent = '';
  get('template-sidebar-count').textContent = `${rows.length} 个模板`;
  const selected = templates.find(template => template.id === selectedTemplateId);
  if (selected) {
    if (!editingTemplate || editingTemplate.id !== selected.id) editTemplate(selected);
    else {
      editingTemplate = selected;
      get('template-editor-title').textContent = selected.name;
    }
  } else {
    resetTemplate();
  }
  updateTemplateActionState();
  syncActiveTemplateCard();
  syncAccountWorkspaceView();
}

get('check-health').addEventListener('click', checkHealth);
const boardTaskConcurrencyInput = get('board-task-concurrency');
const boardTaskConcurrencySave = get('save-board-task-concurrency');
let savedTaskConcurrency;
function updateTaskConcurrencySave() {
  boardTaskConcurrencySave.disabled = boardTaskConcurrencyInput.disabled || savedTaskConcurrency === undefined ||
    boardTaskConcurrencyInput.valueAsNumber === savedTaskConcurrency;
}

async function readLiveTaskConcurrency() {
  boardTaskConcurrencyInput.disabled = boardTaskConcurrencySave.disabled = true;
  savedTaskConcurrency = undefined;
  try {
    const value = unwrap(await window.mygo.call('Workspace.LiveTaskConcurrency'));
    if (authenticated) {
      boardTaskConcurrencyInput.value = savedTaskConcurrency = value;
      boardTaskConcurrencyInput.disabled = false;
    }
  } catch (error) {
    if (authenticated) message('workspace-message', error.message || '无法读取任务调度设置。', true);
  } finally {
    boardTaskConcurrencyInput.disabled = false;
    updateTaskConcurrencySave();
  }
}

boardTaskConcurrencyInput.addEventListener('input', updateTaskConcurrencySave);
boardTaskConcurrencySave.addEventListener('click', () => {
  if (boardTaskConcurrencySave.disabled) return;
  void run(boardTaskConcurrencySave, 'workspace-message', async () => {
    const value = boardTaskConcurrencyInput.valueAsNumber;
    boardTaskConcurrencyInput.disabled = true;
    try {
      boardTaskConcurrencyInput.value = savedTaskConcurrency =
        unwrap(await window.mygo.call('Workspace.SetLiveTaskConcurrency', value));
      message('workspace-message', '任务调度设置已保存。');
    } finally {
      boardTaskConcurrencyInput.disabled = false;
    }
  }).finally(updateTaskConcurrencySave);
});

const windowPin = get('window-pin');
async function readWindowPin() {
  try {
    windowPin.checked = unwrap(await window.mygo.call('Workspace.WindowAlwaysOnTop')) === true;
  } catch {
    windowPin.checked = false;
  } finally {
    windowPin.disabled = false;
  }
}

windowPin.addEventListener('change', async () => {
  const requested = windowPin.checked;
  windowPin.disabled = true;
  try {
    windowPin.checked = unwrap(await window.mygo.call('Workspace.SetWindowAlwaysOnTop', requested)) === true;
  } catch (error) {
    windowPin.checked = !requested;
    message('workspace-message', error.message || '设置置顶失败。', true);
  } finally {
    windowPin.disabled = false;
  }
});

get('auth-switch').addEventListener('click', () => {
  if (busy) return;
  setAuthMode(!registerMode);
  if (!registerMode) void restoreRememberedLogin();
});
get('username').addEventListener('input', () => {
  loginFormGeneration++;
  if (restoredPasswordFor && get('username').value.trim() !== restoredPasswordFor) {
    get('password').value = '';
    restoredPasswordFor = undefined;
  }
});
get('password').addEventListener('input', () => {
  loginFormGeneration++;
  restoredPasswordFor = undefined;
});
get('remember-password').addEventListener('change', event => {
  loginFormGeneration++;
  if (event.currentTarget.checked) return;
  const saved = readRememberedLogin();
  if (saved && !writeRememberedLogin({ userName: saved.userName, rememberPassword: false })) {
    message('auth-message', '无法更新本机登录记录。', true);
  }
});
get('auth-form').addEventListener('submit', event => {
  event.preventDefault();
  void run(get('auth-submit'), 'auth-message', async () => {
    const credentials = { userName: get('username').value.trim(), password: get('password').value };
    if (registerMode) {
      await invoke('register', credentials);
      setAuthMode(false);
      get('password').value = credentials.password;
      get('auth-submit').focus();
      message('auth-message', '本地账号已创建，请登录。');
      return;
    }
    const rememberPassword = get('remember-password').checked;
    const account = await invoke('login', { ...credentials, rememberPassword });
    const remember = rememberPassword && get('remember-password').checked;
    const protectedPassword = remember ? account.protectedPassword : undefined;
    const savedLogin = writeRememberedLogin({ userName: account.userName, rememberPassword: remember, protectedPassword });
    get('password').value = '';
    restoredPasswordFor = undefined;
    authenticated = true;
    templateCacheKey = `qihang-task-templates:${account.userName}`;
    get('account-name').textContent = account.userName;
    get('auth').hidden = true;
    get('workspace').hidden = false;
    openView('task-board');
    void readLiveTaskConcurrency();
    get('workspace-title').focus();
    message('workspace-message', '正在读取本地模板…');
    const cachedTemplates = readTemplateCache();
    if (cachedTemplates.length) renderTemplates(cachedTemplates);
    try {
      const refreshed = await refreshTemplatesWithCache();
      const loginMessage = remember && (!savedLogin || !protectedPassword) ? '本机未能记住本次密码。' : '';
      message('workspace-message', refreshed ? loginMessage : '任务模板同步失败，当前使用本地缓存。');
    } catch (error) {
      if (!authenticated) return;
      message('workspace-message', error.message || '任务模板同步失败。', true);
    }
  });
});

get('logout').addEventListener('click', () => run(get('logout'), 'workspace-message', async () => {
  await invoke('logout');
  showAuth('已退出本地账号。');
}));
for (const button of views) button.addEventListener('click', () => {
  if (busy) return;
  openView(button.dataset.view);
  if (button.dataset.view === 'reports') void refreshDailyReports();
  if (button.dataset.view === 'browser-accounts') void run(get('refresh-browser-groups'), 'workspace-message', async () => {
    await loadBrowserGroups();
    message('workspace-message', '');
  });
  if (button.dataset.view === 'task-schedules') {
    renderTaskScheduleTemplateChoices(get('task-schedule-template').value);
    void refreshTaskSchedules();
    void refreshScheduleBrowserGroups();
  }
});
get('test-bag-start-form').addEventListener('submit', event => {
  event.preventDefault();
});
get('task-account-groups').addEventListener('change', event => {
  if (event.target.name === 'task-account-group') updateTaskAccountControls();
});
get('account-grid-rows').addEventListener('change', event => {
  if (event.target.name !== 'task-account-window') return;
  const row = event.target.closest('tr');
  if (row) row.classList.toggle('is-selected', event.target.checked);
  updateTaskAccountControls();
});
get('test-bag-start-template').addEventListener('change', () => {
  clearRoomAssignmentStatus();
  updateTaskAccountControls();
});
get('refresh-task-accounts').addEventListener('click', () => { if (!busy) void refreshTaskAccounts(); });
get('task-account-open').addEventListener('click', () => {
  if (busy) return;
  loadTaskAccountGroups();
});
get('remove-task-windows').addEventListener('click', event => {
  const windows = selectedTaskAccounts().map(input => Number(input.value));
  if (busy || windows.length === 0) return;
  void run(event.currentTarget, 'task-account-status', () => removeTaskAccountWindows(windows));
});
get('manage-task-accounts')?.addEventListener('click', () => openPanelView('browser-accounts'));
get('stop-backpack-room-probe').addEventListener('click', () => {
  if (!backpackRoomProbe || backpackRoomProbe.stopping) return;
  backpackRoomProbe.stopping = true;
  get('stop-backpack-room-probe').disabled = true;
  message('backpack-room-probe-status', '已请求停止，等待当前窗口收尾…');
});
get('backpack-room-probe-form').addEventListener('submit', event => {
  event.preventDefault();
  const accounts = typeof backpackCheckedAccounts === 'function' ? backpackCheckedAccounts() : [];
  if (accounts.length === 0 || busy) return;
  if (!get('backpack-clean-probe-only').checked) {
    const button = get('start-backpack-room-probe'), roomUrl = get('backpack-room-probe-url').value.trim(), giftNames = backpackGiftFilterNames();
    const closeAfterRun = get('backpack-room-probe-close').checked, concurrency = Math.min(accounts.length, 20, get('backpack-room-probe-concurrency').valueAsNumber || 3);
    void run(button, 'backpack-room-probe-status', () => startBackpackClear(accounts, roomUrl, giftNames, closeAfterRun, concurrency));
    return;
  }
  const button = get('start-backpack-room-probe');
  const stop = get('stop-backpack-room-probe'), status = 'backpack-room-probe-status';
  const roomUrl = get('backpack-room-probe-url').value.trim();
  const closeAfterRun = get('backpack-room-probe-close').checked;
  const concurrency = Math.min(accounts.length, 20, get('backpack-room-probe-concurrency').valueAsNumber || 3);
  void run(button, status, async () => {
    const probe = { stopping: false };
    backpackRoomProbe = probe;
    stop.disabled = false;
    updateTaskAccountControls();
    const results = get('backpack-room-probe-results');
    const rows = accounts.map(account => {
      const row = document.createElement('li');
      row.textContent = `${account.dataset.windowName} · 等待执行`;
      return row;
    });
    results.replaceChildren(...rows);
    results.hidden = false;
    const current = () => authenticated && backpackRoomProbe === probe;
    let next = 0;
    let completed = 0;
    let confirmed = 0;
    let failed = 0;
    message(status, `正在探测 0/${accounts.length} 个窗口…`);
    async function worker() {
      while (current() && !probe.stopping && next < accounts.length) {
        const index = next++;
        const account = accounts[index];
        const row = rows[index];
        const name = account.dataset.windowName;
        row.textContent = `${name} · 正在探测`;
        try {
          const reply = await window.mygo.call('Workspace.ProbeBackpackRoom', Number(account.value), roomUrl, closeAfterRun);
          if (!current()) return;
          const info = unwrap(reply);
          if (info.skipped) {
            row.textContent = `${name} · ${reply.message}`;
          } else {
            const title = document.createElement('strong');
            title.textContent = name;
            row.replaceChildren(title, ` · ${info.roomTitle || '标题未取到'} · 主播 ${info.anchorName || '未取到'} · room_id ${info.roomId || '未取到'} · web_rid ${info.webRid}`);
            if (reply.message) row.append(` · ${reply.message}`);
            confirmed++;
          }
        } catch (error) {
          if (!current()) return;
          row.textContent = `${name} · ${error.message}`;
          failed++;
        }
        completed++;
        if (!probe.stopping) {
          message(status, `正在探测 ${completed}/${accounts.length} 个窗口…`);
          await new Promise(resolve => setTimeout(resolve, 800));
        }
      }
    }
    try {
      await Promise.all(Array.from({ length: concurrency }, worker));
      if (!current()) return;
      for (let index = next; index < rows.length; index++) {
        rows[index].textContent = `${accounts[index].dataset.windowName} · 未开始`;
      }
      const prefix = probe.stopping ? '已停止探测' : '探测结束';
      message(status, `${prefix}，已取得 ${confirmed}/${accounts.length} 个窗口的直播间资料。`, failed > 0);
    } finally {
      if (backpackRoomProbe === probe) {
        backpackRoomProbe = undefined;
        stop.disabled = true;
      }
    }
  });
});
function renderBackpackSummary(inventories) {
  const summary = get('task-backpack-summary');
  const list = get('task-backpack-gifts');
  const valuation = get('task-backpack-value');
  const stock = get('task-backpack-stock');
  const groups = new Map();
  let totalValue = 0;
  let unknownPriceCount = 0;
  let totalGifts = 0;
  let nextExpiry = Infinity;
  for (const { accountId, gifts } of inventories) {
    for (const gift of gifts) {
      const quantity = Number(gift.count);
      if (!Number.isFinite(quantity) || quantity <= 0) continue;
      const key = String(gift.propDefId || gift.giftId || gift.name || gift.key);
      if (!groups.has(key)) {
        groups.set(key, { name: gift.name || '未知道具', total: 0, accounts: new Set(), batches: new Map() });
      }
      const group = groups.get(key);
      group.total += quantity;
      totalGifts += quantity;
      group.accounts.add(accountId);
      const price = gift.diamondCount;
      const unitValue = Number(price);
      if (price != null && price !== '' && Number.isFinite(unitValue)) {
        totalValue += quantity * unitValue;
        if (group.price === undefined) group.price = price;
      } else {
        unknownPriceCount += quantity;
      }
      const timestamp = Number(gift.nextExpire) || 0;
      if (timestamp > 0) nextExpiry = Math.min(nextExpiry, timestamp);
      group.batches.set(timestamp, (group.batches.get(timestamp) ?? 0) + quantity);
    }
  }
  const rows = [...groups.values()].sort((a, b) => b.total - a.total || a.name.localeCompare(b.name, 'zh-CN'));
  list.replaceChildren(...rows.map(group => {
    const row = document.createElement('li');
    const title = document.createElement('strong');
    title.textContent = `${group.name} × ${group.total}`;
    row.append(title, ` · ${group.accounts.size} 个账号`);
    if (group.price !== undefined) row.append(` · 单价 ${group.price} 钻`);
    const batches = document.createElement('ul');
    for (const [timestamp, count] of [...group.batches].sort(([a], [b]) => (a || Infinity) - (b || Infinity))) {
      const batch = document.createElement('li');
      batch.textContent = `${timestamp ? reportTimestamp(timestamp * 1000) + ' 到期' : '未标注到期'} × ${count}`;
      batches.append(batch);
    }
    row.append(batches);
    return row;
  }));
  summary.hidden = rows.length === 0;
  if (summary.hidden) summary.open = false;
  valuation.hidden = summary.hidden;
  const label = unknownPriceCount ? '已知单价礼物估值' : '礼物估值';
  valuation.textContent = valuation.hidden ? '' : `${label} ${totalValue} 钻`;
  stock.hidden = inventories.length === 0;
  const expiry = Number.isFinite(nextExpiry) ? reportTimestamp(nextExpiry * 1000) : '—';
  stock.textContent = stock.hidden ? '' : `礼物总数 ${totalGifts} 件 · 最近到期 ${expiry}`;
}

for (const [id, method, action, success] of [
  ['task-account-close', 'Workspace.CloseAccountBrowser', '关闭', '所选账号的浏览器窗口已关闭。'],
]) {
  get(id).addEventListener('click', event => {
    const accounts = selectedTaskAccounts();
    if (accounts.length === 0 || busy) return;
    if (id === 'task-account-close' && accounts.some(account => account.value === roomAssignment?.account)) {
      cancelRoomAssignment();
      message('room-assignment-status', '已停止等待分房。');
    }
    void run(event.currentTarget, 'task-account-status', async () => {
      updateTaskAccountControls();
      const failures = [];
      for (const [index, account] of accounts.entries()) {
        if (accounts.length > 1) {
          message('task-account-status', `正在${action}账号窗口 ${index + 1}/${accounts.length}…`);
        }
        try {
          unwrap(await window.mygo.call(method, Number(account.value)));
        } catch (error) {
          if (!authenticated) return;
          failures.push(`${account.parentElement.textContent}未能${action}。${error.message || '本机请求失败。'}`);
        }
      }
      const completed = accounts.length - failures.length;
      const summary = accounts.length === 1 && completed === 1 ? success : `已${action} ${completed} 个账号窗口。`;
      message('task-account-status', [summary, ...failures].join(' '), failures.length > 0);
    });
  });
}
get('assign-room').addEventListener('click', () => {
  if (roomAssignment) {
    if (roomAssignment.opening) return;
    cancelRoomAssignment();
    message('room-assignment-status', '已停止等待分房。');
    updateTaskAccountControls();
    return;
  }
  const template = get('test-bag-start-template').value;
  const account = selectedTaskAccount()?.value;
  if (!account || !template || busy) return;
  roomAssignment = { account, template, retryCount: 0, skippedActivities: new Map() };
  get('room-assignment-status').hidden = false;
  message('room-assignment-status', '正在匹配直播间…');
  updateTaskAccountControls();
  void checkRoomAssignment(roomAssignment);
});
get('manage-task-templates').addEventListener('click', () => {
  if (busy) return;
  openView('templates');
  get('template-title').focus();
});
get('bind-window-template').addEventListener('click', () => {
  const windowIds = selectedTaskAccounts().map(input => Number(input.value));
  const templateId = Number(get('test-bag-start-template').value);
  if (windowIds.length === 0 || !templateId) return;
  void run(get('bind-window-template'), 'workspace-message', async () => {
    await invoke('bindWindowTaskTemplate', { windowIds, templateId });
    await refreshTaskAccounts();
    message('workspace-message', `已为 ${windowIds.length} 个窗口保存任务模板。`);
  });
});
function collectionScopeForSelected(checked) {
  const kinds = new Set();
  const fallbackTemplate = availableTemplates[0]?.id;
  const addTemplate = templateId => {
    const template = availableTemplates.find(entry => entry.id === Number(templateId));
    if (!template) return;
    const kind = template.payload?.taskType?.value;
    kinds.add(kind === 'redBag' ? 2 : 1);
    const rest = Number(template.payload?.cycleRestTaskTemplateId?.value);
    if (rest > 0 && rest !== Number(templateId)) addTemplate(rest);
  };
  for (const input of checked) addTemplate(Number(input.dataset.templateId) || fallbackTemplate);
  if (kinds.has(1) && kinds.has(2)) return 'all';
  return kinds.has(2) ? 'redBag' : 'lottery';
}

function collectionCookieList() {
  try {
    const list = JSON.parse(localStorage.getItem('cookieList') ?? '[]');
    return Array.isArray(list) ? list.filter(entry => entry && typeof entry.ck === 'string' && entry.ck.trim()) : [];
  } catch {
    return [];
  }
}

function availableCollectionCookies() {
  return collectionCookieList().filter(entry => entry.status === 1).map(entry => entry.ck);
}

function startLiveTaskSelection(checked) {
  const accounts = checked.map(input => ({
    windowId: Number(input.value),
    templateId: Number(input.dataset.templateId) || 0,
  }));
  if (accounts.length === 0) return;
  if (accounts.some(account => account.templateId <= 0)) {
    message('live-lottery-status', '请先为所选窗口选择任务模板。', true);
    return;
  }
  void run(get('start-live-lottery'), 'live-lottery-status', async () => {
    const collection = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
    const collecting = ['running', 'stopping'].includes(collection?.status);
    if (!collecting && availableCollectionCookies().length === 0) {
      const promptText = collectionCookieList().length ? '可用采集 CK 为 0，是否继续使用当前运行的账号 CK 进行采集并开始任务？' : '未添加采集 CK，是否继续使用当前运行的账号 CK 进行采集并开始任务？';
      if (!window.confirm(`${promptText}\n\n按确定后，请耐心等待导入CK后自动开始任务`)) return window.stopTasksAndCollectionAfterCancelledStart();
      await importCollectionCookiesForTask(checked);
    }
    const scope = collectionScopeForSelected(checked);
    if (collecting) await window.mygo.call('Workspace.SetLotteryCollectionScope', scope);
    clearRoomAssignmentStatus();
    const result = collecting
      ? await window.mygo.call('Workspace.StartBoundLiveTasks', accounts)
      : await window.mygo.call('Workspace.StartLiveTasksUsingGroupCollection', accounts, 'bound', availableCollectionCookies());
    showLiveLotteryTask(unwrap(result));
    void refreshLiveLotteryTask();
  });
}

get('start-live-lottery').addEventListener('click', () => {
  startLiveTaskSelection(selectedTaskAccounts());
});

get('stop-selected-live-lottery').addEventListener('click', event => {
  const members = selectedLiveTasks();
  if (members.length === 0) return;
  const batchId = liveLotteryTask?.batchId;
  void run(event.currentTarget, 'live-lottery-status', async () => {
    if (batchId) {
      await stopLiveTask('StopSelectedLiveLotteryTasks', batchId, members.map(task => task.windowId));
    } else {
      for (const member of members) await window.mygo.call('Workspace.StopLiveLotteryTask', member.id);
      await refreshLiveLotteryTask();
    }
    message('live-lottery-status', `已停止 ${members.length} 个窗口的任务。`);
  });
});

async function stopLiveTask(method, ...input) {
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  try {
    showLiveLotteryTask(unwrap(await window.mygo.call(`Workspace.${method}`, ...input)));
  } finally {
    if (liveLotteryActive()) liveLotteryPoll = setTimeout(refreshLiveLotteryTask, 1500);
  }
}

function openTemplateDialog(mode) {
  if (busy || !['create', 'rename'].includes(mode)) return;
  if (mode === 'rename' && !editingTemplate) return;
  templateDialogMode = mode;
  const creating = mode === 'create';
  get('template-dialog-title').textContent = creating ? '新建任务模板' : '重命名任务模板';
  get('template-dialog-type-field').hidden = !creating;
  get('template-dialog-type').value = readStructuredTemplate()?.taskType?.value === 'redBag' ? 'redBag' : 'lottery';
  get('template-dialog-name').value = creating ? '' : editingTemplate.name;
  updateTemplateDialogCount();
  get('template-dialog').hidden = false;
  const name = get('template-dialog-name');
  name.focus();
  if (!creating) name.select();
}

function closeTemplateDialog() {
  if (templateDialogBusy) return;
  templateDialogMode = undefined;
  get('template-dialog').hidden = true;
  get('template-dialog-name').value = '';
  updateTemplateDialogCount();
}

function updateTemplateDialogCount() {
  get('template-dialog-name-count').textContent = `${get('template-dialog-name').value.length} / 30`;
}

function templateNameExists(name, exceptID) {
  return availableTemplates.some(template => template.name === name && template.id !== exceptID);
}

function addTemplateDefaults(config, kind) {
  config.taskModelVersion = 5;
  config.taskType = {
    ...templateObject(config.taskType),
    value: kind,
    label: '任务类型（福袋、红包）',
  };
  addMissingTemplateFields(config, redFilterDefaults);
  addMissingTemplateFields(config, redBagTemplateDefaults);
  addMissingTemplateFields(config, lotteryTemplateDefaults);
  addMissingTemplateFields(config, outcomeFilterDefaults);
  if (kind === 'redBag') {
    addMissingTemplateFields(config, roundBudgetDefaults);
    addMissingTemplateFields(config, beforeJoinDefaults);
    addMissingTemplateFields(config, afterDrawDefaults);
  }
}

async function syncTemplateWithRunning(saved) {
  try {
    const result = await invoke('syncLiveTemplate', { templateId: saved.id, boundTemplateRevision: saved.revision });
    if (result.updated?.length || result.queued?.length) void refreshLiveLotteryTask();
    return { result };
  } catch (error) {
    return { error: error.message };
  }
}

async function confirmTemplateDialog(event) {
  event.preventDefault();
  if (templateDialogBusy) return;
  const name = Array.from(get('template-dialog-name').value.trim()).slice(0, 30).join('');
  if (!name) {
    message('workspace-message', '请输入模板名称。', true);
    get('template-dialog-name').focus();
    return;
  }
  const mode = templateDialogMode;
  const existing = editingTemplate;
  if (templateNameExists(name, mode === 'rename' ? existing?.id : undefined)) {
    message('workspace-message', '任务模板名称不能重复', true);
    get('template-dialog-name').focus();
    return;
  }
  templateDialogBusy = true;
  try {
    await run(get('template-dialog-confirm'), 'workspace-message', async () => {
      const cacheKey = templateCacheKey;
      if (mode === 'create') {
        const kind = get('template-dialog-type').value === 'redBag' ? 'redBag' : 'lottery';
        const config = JSON.parse(JSON.stringify(readStructuredTemplate() ?? defaultTemplateConfig(kind)));
        setTemplateField(config, 'taskType', kind);
        addTemplateDefaults(config, kind);
        if (kind === 'redBag' && selectedRedBagSubtypes(config).length === 0) {
          setTemplateField(config, 'redBagSubTypes', [...templateRedBagTypes.diamond]);
          setTemplateField(config, 'redBagRange', 'diamond');
        }
        const saved = await invoke('saveTemplate', { name, payload: config });
        if (!authenticated || templateCacheKey !== cacheKey) return;
        const confirmed = { ...saved };
        selectedTemplateId = confirmed.id;
        updateTemplateList([...availableTemplates, confirmed]);
        editTemplate(availableTemplates.find(template => template.id === confirmed.id) ?? confirmed);
        message('workspace-message', '任务模板已创建');
      } else if (mode === 'rename' && existing) {
        const config = readStructuredTemplate();
        if (!config) throw new Error('当前模板内容无效。');
        const saved = await invoke('saveTemplate', {
          id: existing.id,
          revision: existing.revision,
          name,
          payload: config,
        });
        if (!authenticated || templateCacheKey !== cacheKey) return;
        const confirmed = { ...existing, ...saved };
        selectedTemplateId = confirmed.id;
        updateTemplateList(availableTemplates.map(template => template.id === confirmed.id ? confirmed : template));
        editTemplate(availableTemplates.find(template => template.id === confirmed.id) ?? confirmed);
        const sync = await syncTemplateWithRunning(confirmed);
        if (!authenticated || templateCacheKey !== cacheKey) return;
        if (sync.error) message('workspace-message', `任务模板已重命名，运行窗口同步失败。${sync.error}`, true);
        else message('workspace-message', '任务模板已重命名');
      }
      templateDialogBusy = false;
      closeTemplateDialog();
    });
  } finally {
    templateDialogBusy = false;
  }
}

function duplicateCurrentTemplate() {
  if (busy || !editingTemplate) return;
  rememberEditorInTemplate();
  const source = editingTemplate;
  void run(get('duplicate-template'), 'workspace-message', async () => {
    const cacheKey = templateCacheKey;
    const copied = await invoke('duplicateTemplate', { id: source.id, name: `${source.name} 副本` });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    selectedTemplateId = copied.id;
    updateTemplateList([...availableTemplates, copied]);
    editTemplate(availableTemplates.find(template => template.id === copied.id) ?? copied);
    message('workspace-message', '任务模板已复制');
  });
}

function deleteCurrentTemplate() {
  if (busy || !editingTemplate) return;
  if (availableTemplates.length <= 1) {
    message('workspace-message', '至少需要保留一个任务模板', true);
    return;
  }
  const source = editingTemplate;
  if (!window.confirm(`确定删除“${source.name}”吗？已绑定窗口会自动改用第一个模板。`)) return;
  void run(get('delete-template'), 'workspace-message', async () => {
    const cacheKey = templateCacheKey;
    await invoke('deleteTemplate', { id: source.id });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const remaining = availableTemplates.filter(template => template.id !== source.id);
    replaceDeletedTaskWindowTemplate(source.id, remaining[0]?.id);
    selectedTemplateId = remaining[0]?.id;
    updateTemplateList(remaining);
    message('workspace-message', '任务模板已删除');
  });
}

get('refresh-templates').addEventListener('click', () => {
  if (templateDirty && !window.confirm('当前模板有未保存的修改，刷新会以服务端为准、丢弃这些修改，确定继续吗？')) return;
  void run(get('refresh-templates'), 'workspace-message', async () => {
    if (!await refreshTemplatesWithCache()) {
      message('workspace-message', '模板同步失败，当前使用本地缓存', true);
      return;
    }
    if (editingTemplate) {
      const selected = availableTemplates.find(template => template.id === editingTemplate.id) ?? availableTemplates[0];
      if (selected) editTemplate(selected);
      else resetTemplate();
    }
    message('workspace-message', '模板列表已更新。');
  });
});
get('reset-template').addEventListener('click', () => openTemplateDialog('create'));
get('duplicate-template').addEventListener('click', duplicateCurrentTemplate);
get('rename-template').addEventListener('click', () => openTemplateDialog('rename'));
get('delete-template').addEventListener('click', deleteCurrentTemplate);
get('template-dialog-cancel').addEventListener('click', closeTemplateDialog);
get('template-dialog').addEventListener('click', event => {
  if (event.target === get('template-dialog')) closeTemplateDialog();
});
get('template-dialog-name').addEventListener('input', updateTemplateDialogCount);
get('template-dialog-form').addEventListener('submit', event => void confirmTemplateDialog(event));
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !get('template-dialog').hidden) closeTemplateDialog();
});

get('template-payload').addEventListener('input', () => {
  templateDirty = true;
  templateValueChanged();
});
get('template-lottery-range').addEventListener('change', event => updateStructuredTemplate(config => {
  setTemplateField(config, 'lotteryRange', event.currentTarget.value);
  addMissingTemplateFields(config, lotteryTemplateDefaults);
}));
for (const input of document.querySelectorAll('input[name="template-lottery-scope"], #template-lottery-scope-free, #template-lottery-scope-paid')) {
  input.addEventListener('change', event => {
    const free = get('template-lottery-scope-free').checked;
    const paid = get('template-lottery-scope-paid').checked;
    if (!free && !paid) {
      event.currentTarget.checked = true;
      return;
    }
    updateStructuredTemplate(config => setTemplateField(config, 'lotteryBagScope', free && paid ? 'all' : paid ? 'fansClubOnly' : 'freeOnly'));
  });
}
for (const [id, key] of [['template-lottery-average-min', 'minAverageDiamond'], ['template-lottery-average-max', 'maxAverageDiamond']]) {
  get(id).addEventListener('change', event => updateStructuredTemplate(config => {
    const value = Number.isFinite(event.currentTarget.valueAsNumber)
      ? Math.max(0, Math.min(1000000, Math.round(event.currentTarget.valueAsNumber))) : 0;
    config[key] = { ...lotteryTemplateDefaults[key], ...templateObject(config[key]), value };
  }));
}
get('template-lottery-strategy').addEventListener('change', event => updateStructuredTemplate(config => {
  setTemplateField(config, 'bagMixStrategy', event.currentTarget.value);
}));
get('template-lottery-pattern').addEventListener('input', renderTemplatePatternPreview);
get('template-lottery-pattern').addEventListener('change', event => updateStructuredTemplate(config => {
  setTemplateField(config, 'bagMixPattern', normalizedPattern(event.currentTarget.value) || 'FFFP');
}));
for (const input of document.querySelectorAll('input[name="template-rest-type"]')) {
  input.addEventListener('change', event => {
    if (!event.currentTarget.checked) return;
    updateStructuredTemplate(config => {
      config.cycleRestType = { ...outcomeFilterDefaults.cycleRestType, ...templateObject(config.cycleRestType), value: Number(event.currentTarget.value) };
    });
  });
}
get('template-rest-template').addEventListener('change', event => updateStructuredTemplate(config => {
  config.cycleRestTaskTemplateId = {
    ...outcomeFilterDefaults.cycleRestTaskTemplateId,
    ...templateObject(config.cycleRestTaskTemplateId),
    value: event.currentTarget.value,
  };
}));
for (const [id, key, member] of [
  ...redFilterInputs, ...redActivityTimingInputs, ...lotteryFilterInputs, ...roundFilterInputs,
  ...outcomeFilterInputs, ...activityTimingInputs,
]) {
  get(id).addEventListener('change', event => {
    const input = event.currentTarget;
    let value = member === 'enabled' ? input.checked : Number.isFinite(input.valueAsNumber) ? input.valueAsNumber : null;
    if (member !== 'enabled' && lotteryProbabilityFields.has(key)) {
      value = value === null ? 0 : Math.min(99, Math.max(1, value)) / 100;
    }
    const config = readStructuredTemplate();
    const splitRound = config?.taskType?.value === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'all';
    const target = member === 'free' && (key === 'cycleSingleAccountDuration' || key === 'cycleParticipationCount') && !splitRound
      ? activeTemplateSlot(config) : member;
    setTemplateFilter(key, target, value);
  });
}
bindTemplateMatchFieldEvents();
get('template-form').addEventListener('submit', event => {
  event.preventDefault();
  if (!editingTemplate) {
    message('workspace-message', '请先选择一个任务模板', true);
    return;
  }
  const submit = event.submitter ?? get('save-template');
  void run(submit, 'workspace-message', async () => {
    const cacheKey = templateCacheKey;
    const existing = editingTemplate;
    const config = readStructuredTemplate();
    if (!config) throw new Error('模板内容无效。');
    const saved = await invoke('saveTemplate', {
      id: existing.id,
      revision: existing.revision,
      name: existing.name,
      payload: config,
    });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const confirmed = { ...existing, ...saved };
    selectedTemplateId = confirmed.id;
    updateTemplateList(availableTemplates.map(template => template.id === confirmed.id ? confirmed : template));
    editTemplate(availableTemplates.find(template => template.id === confirmed.id) ?? confirmed);
    const sync = await syncTemplateWithRunning(confirmed);
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const refreshed = await refreshTemplatesWithCache();
    if (!authenticated || templateCacheKey !== cacheKey) return;
    if (sync.error) {
      message('workspace-message', `模板已保存，运行窗口同步失败。${sync.error}`, true);
      return;
    }
    const updated = sync.result?.updated?.length ?? 0;
    message('workspace-message', `任务模板保存成功${updated > 0 ? `，已同步 ${updated} 个任务窗口` : ''}${refreshed ? '' : '，列表同步失败'}`);
  });
});

resetTemplate();
void restoreRememberedLogin();
void readWindowPin();
void checkHealth();

function syncAccountWorkspaceView() {
  resolveTaskWindowTemplates();
  const tbody = get('account-grid-rows');
  const selectedInputs = selectedTaskAccounts();
  const selectedIds = new Set(selectedInputs.map(input => input.value));
  const members = liveLotteryMembers(liveLotteryTask);
  const memberByWindow = new Map(members.map(member => [String(member.windowId), member]));
  const loaded = loadedTaskAccountWindows();
  const accountStatKeys = [
    'lotteryParticipationCount', 'winningCount', 'totalDiamonds', 'spendDiamond',
    'redBagParticipationCount', 'redBagWinningCount', 'redBagTotalDiamonds', 'redBagSpendDiamond',
  ];
  const accountStats = win => {
    const member = memberByWindow.get(String(win.id));
    return Object.fromEntries(accountStatKeys.map(key => {
      const value = Number(member?.[key] ?? win[key] ?? 0);
      return [key, Number.isFinite(value) ? value : 0];
    }));
  };
  const loadedStats = loaded.map(entry => ({ ...entry, stats: accountStats(entry.window) }));
  const rows = [];
  const cell = (value, className = '') => {
    const td = document.createElement('td');
    if (className) td.className = className;
    td.textContent = value;
    return td;
  };

  for (const [index, { group, window: win }] of loaded.entries()) {
    const winId = String(win.id);
    const member = memberByWindow.get(winId);
    const stats = accountStats(win);
    const tr = document.createElement('tr');
    tr.dataset.windowId = winId;
    tr.classList.toggle('is-selected', selectedIds.has(winId));
    tr.addEventListener('click', event => {
      if (event.target.closest('input,select,button,a,label')) return;
      const checkbox = tr.querySelector('input[name="task-account-window"]');
      if (checkbox && !checkbox.disabled) {
        checkbox.checked = !checkbox.checked;
        checkbox.dispatchEvent(new Event('change', { bubbles: true }));
      }
    });
    tr.addEventListener('contextmenu', event => {
      showTaskAccountContextMenu(event, { contextType: 'window', group, window: win });
    });

    const selectCell = document.createElement('td');
    selectCell.className = 'col-select';
    const checkbox = document.createElement('input');
    checkbox.type = 'checkbox';
    checkbox.name = 'task-account-window';
    checkbox.value = winId;
    checkbox.checked = selectedIds.has(winId);
    if (win.templateId) checkbox.dataset.templateId = String(win.templateId);
    if (win.boundTemplateId) checkbox.dataset.boundTemplateId = String(win.boundTemplateId);
    selectCell.append(checkbox);

    const templateCell = document.createElement('td');
    const templateSelect = document.createElement('select');
    templateSelect.className = 'cell-template-select';
    templateSelect.setAttribute('aria-label', `${win.name} 的任务模板`);
    const knownTemplate = availableTemplates.find(template => String(template.id) === String(win.templateId));
    for (const template of availableTemplates) {
      templateSelect.append(new Option(template.name, String(template.id)));
    }
    if (win.templateId && !knownTemplate && win.templateName) {
      templateSelect.append(new Option(win.templateName, String(win.templateId)));
    }
    templateSelect.value = win.templateId ? String(win.templateId) : '';
    templateSelect.disabled = busy;
    templateSelect.addEventListener('click', event => event.stopPropagation());
    templateSelect.addEventListener('change', () => {
      const templateID = Number(templateSelect.value);
      if (!templateID) {
        templateSelect.value = win.templateId ? String(win.templateId) : '';
        return;
      }
      void run(templateSelect, 'task-account-status', async () => {
        await invoke('bindWindowTaskTemplate', { windowIds: [win.id], templateId: templateID });
        win.templateId = templateID;
        win.templateName = availableTemplates.find(template => template.id === templateID)?.name;
        const selected = selectedTaskAccounts().find(input => input.value === winId);
        if (selected) selected.dataset.templateId = String(templateID);
        message('task-account-status', `已为窗口「${win.name}」保存任务模板。`);
        await refreshTaskAccounts();
      });
    });
    templateCell.append(templateSelect);

    const statusCell = document.createElement('td');
    const statusTag = document.createElement('span');
    const stateText = member ? ({
      waiting: member.queued ? '排队中' : '等待直播间',
      prepared: '等待参与',
      joined: '等待开奖',
      won: '已中奖',
      lost: '未中奖',
      unconfirmed: '开奖未确认',
      failed: '任务失败',
      stopped: '任务已停止',
      completed: '任务完成',
    }[member.status] ?? member.status) : '等待启动任务';
    statusTag.className = 'status-tag' + (
      member && liveLotteryMemberActive(member) ? ' status-tag--running'
        : member && ['failed', 'unconfirmed'].includes(member.status) ? ' status-tag--error'
        : member?.status === 'won' ? ' status-tag--running' : ''
    );
    statusTag.textContent = stateText;
    statusCell.append(statusTag);

    const tagsCell = document.createElement('td');
    tagsCell.className = 'col-tags';
    const tags = Array.isArray(win.exceptionTags) ? win.exceptionTags : [];
    if (tags.length === 0) {
      tagsCell.textContent = '—';
    } else {
      const tagList = document.createElement('div');
      tagList.className = 'exception-tags';
      for (const tag of tags) {
        const chip = document.createElement('span');
        chip.className = 'exception-tag';
        chip.textContent = exceptionTagLabels[tag] ?? tag;
        tagList.append(chip);
      }
      tagsCell.append(tagList);
    }

    let countdown = '—';
    const endTime = Number(member?.endTime);
    if (member && liveLotteryMemberActive(member) && Number.isFinite(endTime) && endTime > 0) {
      const remaining = Math.max(0, endTime * 1000 - Date.now());
      const seconds = Math.floor(remaining / 1000);
      const hours = Math.floor(seconds / 3600);
      const minutes = Math.floor(seconds % 3600 / 60);
      countdown = [hours, minutes, seconds % 60].map(value => String(value).padStart(2, '0')).join(':');
    }

    const wallet = Number(win.walletDiamonds || 0);
    tr.append(
      selectCell,
      cell(String(index + 1), 'col-seq'),
      cell(win.name),
      cell(group.name),
      templateCell,
      statusCell,
      tagsCell,
      cell(countdown, 'col-num col-countdown'),
      cell(Number.isFinite(wallet) ? String(win.walletDiamonds || 0) : '0', 'col-num'),
      cell(String(stats.lotteryParticipationCount), 'col-num'),
      cell(String(stats.winningCount), 'col-num'),
      cell(String(stats.totalDiamonds), 'col-num col-earned'),
      cell(String(stats.spendDiamond), 'col-num'),
      cell(String(stats.redBagParticipationCount), 'col-num'),
      cell(String(stats.redBagWinningCount), 'col-num'),
      cell(String(stats.redBagTotalDiamonds), 'col-num col-earned'),
      cell(String(stats.redBagSpendDiamond), 'col-num'),
    );
    rows.push(tr);
  }

  if (tbody) {
    if (rows.length === 0) {
      const tr = document.createElement('tr');
      tr.className = 'ag-empty-row';
      const td = document.createElement('td');
      td.colSpan = 17;
      td.textContent = '暂无数据';
      tr.append(td);
      tbody.replaceChildren(tr);
    } else {
      tbody.replaceChildren(...rows);
    }
  }

  if (get('board-selected-meta')) {
    get('board-selected-meta').textContent = `${selectedTaskAccountGroups().length} 个`;
  }
  const total = key => loadedStats.reduce((sum, entry) => sum + entry.stats[key], 0);
  const formatted = value => Number.isInteger(value) ? String(value) : String(Math.round(value * 100) / 100);
  if (get('summary-windows')) get('summary-windows').textContent = String(loaded.length);
  if (get('summary-participation')) {
    get('summary-participation').textContent = formatted(total('lotteryParticipationCount') + total('redBagParticipationCount'));
  }
  if (get('summary-lottery-wins')) get('summary-lottery-wins').textContent = formatted(total('winningCount'));
  if (get('summary-lottery-diamonds')) get('summary-lottery-diamonds').textContent = formatted(total('totalDiamonds'));
  if (get('summary-lottery-spend')) get('summary-lottery-spend').textContent = formatted(total('spendDiamond'));
  if (get('summary-redbag-diamonds')) get('summary-redbag-diamonds').textContent = formatted(total('redBagTotalDiamonds'));
  if (get('summary-redbag-wins')) get('summary-redbag-wins').textContent = formatted(total('redBagWinningCount'));
  if (get('summary-redbag-spend')) get('summary-redbag-spend').textContent = formatted(total('redBagSpendDiamond'));
  if (get('summary-wallet')) {
    get('summary-wallet').textContent = formatted(loaded.reduce((sum, entry) => {
      const value = Number(entry.window.walletDiamonds);
      return sum + (Number.isFinite(value) ? value : 0);
    }, 0));
  }
}

function syncActiveTemplateCard() {
  const list = get('template-list');
  if (!list) return;
  const items = [...list.children];
  items.forEach((li, index) => {
    const tpl = availableTemplates[index];
    li.classList.toggle('is-active', Boolean(tpl && tpl.id === selectedTemplateId));
  });
}

get('auth-tab-login')?.addEventListener('click', () => {
  if (busy || !registerMode) return;
  setAuthMode(false);
  void restoreRememberedLogin();
});
get('auth-tab-register')?.addEventListener('click', () => {
  if (busy || registerMode) return;
  setAuthMode(true);
});

for (const [btnId, targetView] of [
  ['board-open-schedules', 'task-schedules'],
]) {
  get(btnId)?.addEventListener('click', () => {
    openPanelView(targetView);
  });
}

// Interactive drag-to-resize splitters in 面板 (AccountWorkspace.vue)
(function initWorkspaceSplitters() {
  const layout = get('account-layout');
  const colSplitter = get('account-splitter');
  const groupPanel = get('group-panel');
  const rowSplitter = get('group-height-splitter');
  if (layout && colSplitter) {
    colSplitter.addEventListener('dblclick', () => layout.style.removeProperty('--group-panel-width'));
    colSplitter.addEventListener('pointerdown', event => {
      event.preventDefault();
      colSplitter.setPointerCapture(event.pointerId);
      const startX = event.clientX;
      const startW = groupPanel.getBoundingClientRect().width;
      const onMove = e => {
        const next = Math.max(170, Math.min(380, Math.round(startW + (e.clientX - startX))));
        layout.style.setProperty('--group-panel-width', `${next}px`);
      };
      const onUp = () => {
        colSplitter.removeEventListener('pointermove', onMove);
        colSplitter.removeEventListener('pointerup', onUp);
      };
      colSplitter.addEventListener('pointermove', onMove);
      colSplitter.addEventListener('pointerup', onUp);
    });
  }
  if (groupPanel && rowSplitter) {
    rowSplitter.addEventListener('dblclick', () => groupPanel.style.removeProperty('--group-list-share'));
    rowSplitter.addEventListener('pointerdown', event => {
      event.preventDefault();
      rowSplitter.setPointerCapture(event.pointerId);
      const rect = groupPanel.getBoundingClientRect();
      const onMove = e => {
        const ratio = Math.max(28, Math.min(78, Math.round(((e.clientY - rect.top - 38) / Math.max(1, rect.height - 44)) * 100)));
        groupPanel.style.setProperty('--group-list-share', `${ratio}%`);
      };
      const onUp = () => {
        rowSplitter.removeEventListener('pointermove', onMove);
        rowSplitter.removeEventListener('pointerup', onUp);
      };
      rowSplitter.addEventListener('pointermove', onMove);
      rowSplitter.addEventListener('pointerup', onUp);
    });
  }
})();

// Session uptime timer (RunTime.vue)
(function initUptimeClock() {
  const el = get('app-uptime');
  if (!el) return;
  const startedAt = Date.now();
  const pad = n => String(n).padStart(2, '0');
  setInterval(() => {
    const secs = Math.floor((Date.now() - startedAt) / 1000);
    const h = Math.floor(secs / 3600);
    const m = Math.floor((secs % 3600) / 60);
    const s = secs % 60;
    el.textContent = `${pad(h)}:${pad(m)}:${pad(s)}`;
  }, 1000);
})();
