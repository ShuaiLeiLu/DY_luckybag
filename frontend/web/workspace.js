'use strict';

const get = id => document.getElementById(id);
const views = [...document.querySelectorAll('[data-view]')];
let registerMode = false;
let authenticated = false;
let currentUserInfo = null;
let browserRuntimeCheck;
let browserApiAvailable = false;
let loginFormGeneration = 0;
let restoredPasswordFor;
const rememberedLoginKey = 'zhisuan-remembered-login';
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
let taskAccountCatalog = [];
let loadedTaskAccountGroupIds = [];
let taskAccountLoadKey;
let backpackRoomProbe;
let taskAccountGeneration = 0;
let liveLotteryTask;
let liveLotteryPoll;
let liveLotteryGeneration = 0;

function dismissLoadingPage() {
  const loader = get('loadingPage');
  if (!loader || loader.hidden) return;
  loader.classList.add('is-leaving');
  setTimeout(() => { loader.hidden = true; }, 180);
}

function showToast(text, failed = false) {
  if (!text) return;
  const host = get('toast-container');
  if (!host) return;
  const item = document.createElement('div');
  item.className = 'floating-toast' + (failed ? ' is-error' : '');
  item.setAttribute('role', 'status');
  item.textContent = text;
  host.append(item);
  setTimeout(() => {
    item.classList.add('is-leaving');
    setTimeout(() => item.remove(), 180);
  }, 2600);
}

function message(id, text, failed = false) {
  const element = id ? get(id) : null;
  if (element) {
    element.textContent = text;
    element.dataset.error = String(failed);
    return;
  }
  if (text) showToast(text, failed);
}

function maskUserName(name) {
  const s = String(name || '').trim();
  if (!s) return '****';
  if (/^\d{11}$/.test(s)) return `${s.slice(0, 3)}****${s.slice(7)}`;
  if (s.length <= 4) return '*'.repeat(s.length);
  const head = Math.ceil((s.length - 4) / 2);
  const tail = s.length - 4 - head;
  return `${s.slice(0, head)}****${tail > 0 ? s.slice(s.length - tail) : ''}`;
}

function formatExpireDate(ms) {
  const ts = Number(ms);
  if (!Number.isFinite(ts) || ts <= 0) return '-';
  const d = new Date(ts);
  if (Number.isNaN(d.getTime())) return '-';
  return new Intl.DateTimeFormat('sv-SE', {
    timeZone: 'Asia/Shanghai',
    year: 'numeric', month: '2-digit', day: '2-digit',
    hour: '2-digit', minute: '2-digit', second: '2-digit',
    hour12: false,
  }).format(d);
}

function updateCurrentUserMeta(patch) {
  currentUserInfo = { ...(currentUserInfo || {}), ...patch };
  const userName = currentUserInfo?.userName || '';
  const expireFormatted = formatExpireDate(currentUserInfo?.expireTime);
  if (get('statusbar-account-masked')) {
    get('statusbar-account-masked').textContent = userName ? maskUserName(userName) : '-';
  }
  if (get('statusbar-expire-time')) {
    get('statusbar-expire-time').textContent = expireFormatted !== '-' ? expireFormatted : '';
    get('statusbar-expire-item').title = expireFormatted !== '-' ? `到期时间：${expireFormatted}` : '';
    get('statusbar-expire-item').hidden = expireFormatted === '-';
  }
  if (get('summary-username')) get('summary-username').textContent = userName || '-';
  if (get('summary-expire-time')) get('summary-expire-time').textContent = expireFormatted;
  if (get('account-settings-name')) get('account-settings-name').textContent = userName || '-';
  if (get('account-settings-expiry')) get('account-settings-expiry').textContent = expireFormatted;
}

function setAuthMode(registering) {
  loginFormGeneration++;
  restoredPasswordFor = undefined;
  registerMode = registering;
  get('auth-submit').textContent = registering ? '完成注册' : '立即登录';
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
  password.type = 'password';
  const inviteField = get('invite-code-field');
  if (inviteField) inviteField.hidden = !registering;
  if (get('invite-code')) get('invite-code').value = '';
  if (get('auth-options')) get('auth-options').hidden = registering;
  if (registering) get('remember-password').checked = false;
  password.autocomplete = registering ? 'new-password' : 'current-password';
  message('auth-message', '');
}

function readRememberedLogin() {
  try {
    const saved = JSON.parse(localStorage.getItem(rememberedLoginKey));
    if (typeof saved?.userName === 'string' && /^[A-Za-z0-9]{6,20}$/.test(saved.userName)) return saved;
  } catch { /* ignore */ }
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

function clearRememberedPasswordOnly() {
  const saved = readRememberedLogin();
  if (saved) writeRememberedLogin({ userName: saved.userName, rememberPassword: false });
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
  currentUserInfo = null;
  browserRuntimeCheck = undefined;
  browserApiAvailable = false;
  get('browser-runtime-dialog')?.close();
  get('check-browser-runtime').disabled = false;
  showBrowserRuntimeStatus(false, '尚未检测');
  templateCacheKey = undefined;
  get('workspace').hidden = true;
  get('auth').hidden = false;
  updateCurrentUserMeta({});
  if (typeof resetCollectionView === 'function') resetCollectionView();
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  showLiveLotteryTask();
  taskAccountGeneration++;
  get('task-account-groups').replaceChildren();
  loadedTaskAccountGroupIds = [];
  if (typeof removedTaskWindowIds !== 'undefined') removedTaskWindowIds.clear();
  taskAccountLoadKey = undefined;
  backpackRoomProbe = undefined;
  get('backpack-room-probe-form')?.reset();
  taskAccountCatalog = [];
  syncAccountWorkspaceView();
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
  closeTaskScheduleEditorModal();
  editTaskSchedule();
  get('template-empty').hidden = true;
  closeTemplateDialog();
  if (typeof resetSettingsView === 'function') resetSettingsView();
  resetHistory();
  resetTemplate();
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
  if (status) message(status, '正在处理…');
  try {
    await operation();
  } catch (error) {
    const errMsg = error.message || '操作失败。';
    if (status) message(status, errMsg, true);
    else showToast(errMsg, true);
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

function showBrowserRuntimeStatus(available, detail, baseUrl = '') {
  browserApiAvailable = Boolean(available);
  get('browser-runtime-label').textContent = `浏览器 API ${browserApiAvailable ? '已连接' : '未连接'}`;
  for (const dot of [get('browser-api-top-dot'), get('browser-api-modal-dot')]) {
    if (dot) dot.classList.toggle('connected', browserApiAvailable);
  }
  const statusBox = get('browser-api-config-status');
  if (statusBox) statusBox.classList.toggle('connected', browserApiAvailable);
  if (get('browser-runtime-result')) {
    get('browser-runtime-result').textContent = detail || (browserApiAvailable ? '连接成功' : '尚未检测');
  }
  if (get('browser-runtime-baseurl')) {
    get('browser-runtime-baseurl').textContent = baseUrl;
    get('browser-runtime-baseurl').hidden = !baseUrl;
  }
}

async function loadBrowserApiConfig() {
  let cfg = { host: '127.0.0.1', port: '', token: '', enabled: true };
  try {
    const saved = await invoke('getValue', { key: 'browser_api_config' });
    if (saved && typeof saved === 'object') cfg = { ...cfg, ...saved };
  } catch { /* ignore */ }
  get('browser-api-host').value = cfg.host || '127.0.0.1';
  get('browser-api-port').value = cfg.port || '';
  get('browser-api-token').value = cfg.token || '';
  return cfg;
}

async function checkBrowserRuntime(toastResult = false, useDraft = false, force = false) {
  if (!authenticated || (browserRuntimeCheck && !force)) return false;
  const check = Symbol();
  browserRuntimeCheck = check;
  const button = get('check-browser-runtime');
  button.disabled = true;
  const draft = useDraft
    ? {
        host: (get('browser-api-host')?.value || '127.0.0.1').trim() || '127.0.0.1',
        port: (get('browser-api-port')?.value || '').trim(),
        token: get('browser-api-token')?.value || '',
        enabled: true,
      }
    : {};
  const previewBase = draft.port ? `http://${draft.host}:${draft.port}` : '';
  showBrowserRuntimeStatus(browserApiAvailable, '正在检测连接…', previewBase);
  try {
    const result = useDraft
      ? await window.mygo.call('Workspace.CheckBrowserApiStatus', draft)
      : await window.mygo.call('Workspace.CheckBrowserRuntime');
    if (browserRuntimeCheck !== check) return false;
    const status = unwrap(result) || {};
    const available = status.available === true;
    const baseUrl = status.baseUrl || previewBase;
    const detail = status.message || (available ? '连接成功' : '浏览器控制接口不可用');
    showBrowserRuntimeStatus(available, detail, baseUrl);
    if (toastResult) showToast(available ? '浏览器 API 连接成功' : detail, !available);
    return available;
  } catch (error) {
    if (browserRuntimeCheck === check) {
      const msg = error.message || '浏览器 API 未连接';
      showBrowserRuntimeStatus(false, msg, previewBase);
      if (toastResult) showToast(msg, true);
    }
    return false;
  } finally {
    if (browserRuntimeCheck === check) {
      browserRuntimeCheck = undefined;
      button.disabled = false;
    }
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
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  taskScheduleGeneration++;
  for (const section of document.querySelectorAll('.workspace-frame > section.view')) {
    section.hidden = section.id !== view;
  }
  markCurrent(views, view, 'view');
  if (view === 'task-board' && authenticated) {
    void refreshTaskAccounts();
    void refreshLiveLotteryTask();
    void refreshTaskSchedules();
    if (typeof enterCollectionView === 'function') void enterCollectionView();
    else void loadBoardCollectionSnapshot();
  }
  if (view === 'history' && authenticated && typeof window.refreshStatisticsTab === 'function') {
    void window.refreshStatisticsTab();
  }
  if (view === 'backpack' && authenticated) {
    void refreshTaskAccounts();
  }
}

function openSettingsDrawer() {
  if (!authenticated) return;
  get('diagnostics').hidden = false;
  get('settings-backdrop').hidden = false;
  updateCurrentUserMeta({});
  if (typeof openSettingsTab === 'function') openSettingsTab('global');
  get('read-notification-sounds').click();
  void readLiveTaskConcurrency();
  void ensureDiagnosticsLoaded().catch(error => showToast(error.message, true));
  void invoke('userInfo').then(info => { if (info) updateCurrentUserMeta(info); }).catch(() => {});
  get('close-settings').focus();
}

function closeSettingsDrawer() {
  get('diagnostics').hidden = true;
  get('settings-backdrop').hidden = true;
}

get('close-settings').addEventListener('click', closeSettingsDrawer);
get('settings-backdrop').addEventListener('click', closeSettingsDrawer);
get('board-open-settings').addEventListener('click', openSettingsDrawer);
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !get('diagnostics').hidden) closeSettingsDrawer();
});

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

function validateTemplateConfig(config, currentId) {
  if (!config) return '模板配置无效';
  const kind = config.taskType?.value === 'redBag' ? 'redBag' : 'lottery';
  if (kind === 'lottery' && templateChoiceValue(config.lotteryRange) === 'custom') {
    const minVal = config.minAverageDiamond?.value;
    const maxVal = config.maxAverageDiamond?.value;
    if (minVal === '' || minVal == null || maxVal === '' || maxVal == null) {
      return '自定义福袋范围需要填写最小值和最大值';
    }
    const minN = Number(minVal);
    const maxN = Number(maxVal);
    if (!Number.isInteger(minN) || !Number.isInteger(maxN) || minN < 0 || maxN > 1000000) {
      return '自定义福袋范围必须在 0 至 1000000 钻之间';
    }
    if (minN > maxN) return '自定义福袋范围的最小值不能大于最大值';
  }
  if (kind === 'redBag') {
    if (config.redBagTotalDiamonds?.enabled) {
      const minT = config.redBagTotalDiamonds.value;
      const maxT = config.redBagTotalDiamonds.max;
      if (minT != null && minT !== '' && maxT != null && maxT !== '' && Number(minT) > Number(maxT)) {
        return '红包总价值范围的最小值不能大于最大值';
      }
    }
    if (config.redBagSingleAverageFilter?.enabled) {
      const minA = config.redBagSingleAverageFilter.value;
      const maxA = config.redBagSingleAverageFilter.max;
      if (minA != null && minA !== '' && maxA != null && maxA !== '' && Number(minA) > Number(maxA)) {
        return '红包单份均值范围的最小值不能大于最大值';
      }
    }
  }
  if (Number(config.cycleRestType?.value) === 3) {
    const restId = String(config.cycleRestTaskTemplateId?.value ?? '').trim();
    if (!restId) return '请选择“休息期间执行”的目标模板';
    const target = availableTemplates.find(t =>
      (String(t.id) === restId || t.reference === restId || t.aliases?.includes(restId)) && t.id !== currentId
    );
    if (!target) return '休息期间执行的目标模板不存在';
    const opposite = kind === 'redBag' ? 'lottery' : 'redBag';
    if (templateObject(target.payload)?.taskType?.value !== opposite) {
      return '休息期间执行的目标模板必须是相反任务类型';
    }
  }
  return '';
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
  const savedCopy = JSON.parse(JSON.stringify(templateObject(template.savedPayload ?? template.payload) ?? defaultTemplateConfig()));
  const activeCopy = JSON.parse(JSON.stringify(templateObject(template.payload) ?? savedCopy));
  editingTemplate = { ...template, savedPayload: savedCopy, payload: activeCopy };
  selectedTemplateId = template.id;
  templateDirty = JSON.stringify(activeCopy) !== JSON.stringify(savedCopy);
  get('template-editor-title').textContent = template.name;
  get('template-payload').value = JSON.stringify(activeCopy, null, 2);
  templateValueChanged();
  updateTemplateActionState();
  syncActiveTemplateCard();
}

function rememberEditorInTemplate() {
  const config = readStructuredTemplate();
  if (!config || !editingTemplate) return;
  const savedPayload = editingTemplate.savedPayload ?? templateObject(editingTemplate.payload) ?? config;
  editingTemplate = { ...editingTemplate, savedPayload, payload: config };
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
    const isRestMinutes = key === 'cycleSingleAccountDurationRest' || key === 'cycleParticipationCountRest';
    const splitRound = isRoundBudget && config.taskType?.value === 'lottery' &&
      templateChoiceValue(config.lotteryBagScope) === 'all';
    const isLotteryTimeBound = lotteryTimeBounds.includes(key);
    const isRedTimeBound = redTimeBounds.includes(key);
    const timingSwitch = timingFieldSwitches[key];
    const enabled = isRestMinutes ? true
      : timingSwitch ? Boolean(config[timingSwitch]?.enabled)
      : isLotteryTimeBound ? Boolean(config[lotteryTimeSwitch]?.enabled)
      : key === redTimeSwitch || isRedTimeBound ? timeEnabled
      : isRoundBudget && !isRed ? saved?.enabled === true : Boolean(saved?.enabled);
    input.disabled = member !== 'enabled' && !enabled;
    if (member === 'enabled') input.checked = enabled;
    else {
      const readMember = member === 'free' && isRoundBudget && !splitRound ? activeTemplateSlot(config) : member;
      let stored = (saved ?? templateFilterDefaults[key])[readMember];
      if (key === 'smallMiniMumPackageSize' && stored === undefined) {
        stored = saved?.value ?? 2;
      }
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
  for (const btn of document.querySelectorAll('[data-lottery-range]')) {
    const active = btn.dataset.lotteryRange === range;
    btn.classList.toggle('is-active', active);
    btn.setAttribute('aria-pressed', String(active));
  }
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
  const ratioNote = get('template-lottery-ratio-note');
  if (ratioNote) {
    ratioNote.hidden = selected !== 'ratio';
    ratioNote.textContent = count?.enabled === false
      ? '每次参与随机抽免费/付费，两类时长各自封顶'
      : '按上面免费和付费额度随机打乱';
  }
  const pattern = templateChoiceValue(config.bagMixPattern);
  get('template-lottery-pattern').value = typeof pattern === 'string' ? pattern : lotteryTemplateDefaults.bagMixPattern.value;
  renderTemplatePatternPreview();
  if (selected !== 'pattern') get('template-lottery-pattern-preview').hidden = true;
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
  const selected = String(config.cycleRestTaskTemplateId?.value ?? '');
  const opposite = kind === 'redBag' ? 'lottery' : 'redBag';
  const choices = availableTemplates.filter(template => templateObject(template.payload)?.taskType?.value === opposite);
  const match = choices.find(template => String(template.id) === selected)
    ?? choices.find(template => template.reference === selected || template.aliases?.includes(selected));
  const options = choices.map(template => {
    const icon = opposite === 'redBag' ? '🧧 ' : '🎁 ';
    return new Option(`${icon}${template.name}`, String(template.id));
  });
  if (selected && !match) options.push(new Option('模板不可用', selected));
  select.replaceChildren(new Option('请选择相反任务模板', ''), ...options);
  select.value = match ? String(match.id) : selected;
  if (get('jump-rest-template')) get('jump-rest-template').disabled = !match;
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
  const filterDesc = get('template-filter-description');
  filterDesc.hidden = kind !== 'redBag';
  filterDesc.textContent = kind === 'redBag' ? '至少选一种，支持多种' : '';
  get('template-participation-title').textContent = '参与规则';
  const partDesc = get('template-participation-description');
  partDesc.hidden = kind !== 'redBag';
  partDesc.textContent = kind === 'redBag' ? '红包参与、消耗与开奖后行为' : '';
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

  const splitRound = kind === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'all';
  if (splitRound) {
    const strategy = templateChoiceValue(config.bagMixStrategy);
    get('template-round-summary').textContent = strategy === 'paidFirst'
      ? '先付费后免费：付费额度用完转免费，两类都用完即结束本轮'
      : strategy === 'ratio' || strategy === 'pattern'
        ? '按所选节奏交替执行：某一类额度用尽后自动退出，两类都用完即结束本轮'
        : '先免费后付费：免费额度用完转付费，两类都用完即结束本轮';
  } else {
    get('template-round-summary').textContent = '任一条件先达到即结束本轮，并使用该条件对应的休息时间；休息时间为 0 时不休息';
  }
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
    if (key === 'cycleSingleAccountDurationRest' || key === 'cycleParticipationCountRest') {
      config[key].enabled = true;
    }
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
    const isRed = template.payload.taskType?.value === 'redBag';
    return new Option(`${isRed ? '🧧 ' : '🎁 '}${template.name}`, String(template.id));
  }));
  const current = choices.find(template => String(template.id) === selected) ?? choices.find(template => template.id === currentID) ?? choices[0];
  select.value = current ? String(current.id) : '';
  return choices.length;
}

function syncTestBagStartChoices() {
  const select = get('test-bag-start-template');
  const choices = populateBagSyncTemplates(select, select.value);
  if (!choices) select.replaceChildren(new Option('请选择任务模板', ''));
  updateTestBagStartControls();
}

function updateTestBagStartControls() {
  const select = get('test-bag-start-template');
  select.disabled = !select.value;
  if (get('edit-selected-template')) get('edit-selected-template').disabled = !select.value;
  updateTaskAccountControls();
}

function updateTaskAccountControls() {
  const locked = busy;
  get('task-account-open').disabled = locked;
  get('remove-task-windows').disabled = locked;
  get('bind-window-template').disabled = locked;
  get('start-live-lottery').disabled = locked;
  get('stop-selected-live-lottery').disabled = locked;
  if (typeof syncBackpackCleanControls === 'function') syncBackpackCleanControls();
  for (const input of get('task-account-groups').querySelectorAll('input[name="task-account-group"]')) {
    input.disabled = locked || input.dataset.empty === 'true';
  }
  for (const input of get('account-grid-rows').querySelectorAll('input[name="task-account-window"]')) {
    input.disabled = locked;
  }
  syncAccountWorkspaceView();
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

function showLiveLotteryTask(task) {
  liveLotteryTask = task;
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
    showToast(error.message || '无法读取直播任务状态。', true);
  }
  if (authenticated && liveLotteryActive()) liveLotteryPoll = setTimeout(refreshLiveLotteryTask, 1500);
}

function renderTaskAccounts(catalog) {
  restoreTaskAccountLoadState();
  taskAccountCatalog = Array.isArray(catalog) ? catalog : [];
  const knownGroups = new Set(taskAccountCatalog.map(group => String(group.id)));
  loadedTaskAccountGroupIds = loadedTaskAccountGroupIds.filter(id => knownGroups.has(String(id)));
  persistTaskAccountLoadState();

  const container = get('task-account-groups');
  if (taskAccountCatalog.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'group-empty';
    empty.textContent = '暂无分组，请先刷新';
    container.replaceChildren(empty);
  } else {
    const loadedSet = new Set(loadedTaskAccountGroupIds.map(String));
    container.replaceChildren(...taskAccountCatalog.map(group => {
      const row = document.createElement('label');
      row.className = 'task-account-group group-table__row';
      row.setAttribute('role', 'row');

      const selectGroup = document.createElement('input');
      selectGroup.type = 'checkbox';
      selectGroup.name = 'task-account-group';
      selectGroup.value = String(group.id);
      selectGroup.checked = loadedSet.has(String(group.id));
      selectGroup.dataset.empty = String((group.windows?.length ?? 0) === 0);
      selectGroup.disabled = (group.windows?.length ?? 0) === 0 || busy;

      const name = document.createElement('span');
      name.className = 'group-table__name';
      name.title = group.name;
      name.textContent = group.name;

      const count = document.createElement('span');
      count.className = 'group-table__count';
      count.textContent = `(${group.windows?.length ?? 0})`;

      row.dataset.groupId = String(group.id);
      row.append(selectGroup, name, count);
      row.addEventListener('contextmenu', event => {
        showTaskAccountContextMenu(event, { contextType: 'group', group });
      });
      return row;
    }));
  }
  updateTaskAccountControls();
  if (typeof renderBackpackAccounts === 'function') renderBackpackAccounts();
}

async function refreshTaskAccounts() {
  const generation = ++taskAccountGeneration;
  try {
    let catalog;
    let statusUpdated = false;
    try {
      const synced = unwrap(await window.mygo.call('Workspace.SyncBrowserCatalog'));
      if (generation !== taskAccountGeneration || !authenticated) return;
      if (Array.isArray(synced?.groups)) {
        catalog = synced.groups;
        showBrowserRuntimeStatus(synced.available === true, synced.message || (synced.available ? '连接成功' : '尚未检测'), synced.baseUrl || '');
        statusUpdated = true;
      }
    } catch { /* fall back to local catalog */ }
    if (!catalog) {
      catalog = await invoke('listBrowserGroups');
      if (generation !== taskAccountGeneration || !authenticated) return;
    }
    renderTaskAccounts(catalog);
    if (!statusUpdated && !get('task-board').hidden) void checkBrowserRuntime();
  } catch (error) {
    if (generation === taskAccountGeneration && authenticated) {
      showToast(error.message, true);
    }
  }
}
window.refreshTaskAccounts = refreshTaskAccounts;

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

function normalizeLoadedTemplates(templates) {
  return templates.map(tpl => {
    const existing = availableTemplates.find(item => item.id === tpl.id);
    const savedPayload = JSON.parse(JSON.stringify(templateObject(tpl.payload) ?? defaultTemplateConfig()));
    if (existing && templateDirty && selectedTemplateId === tpl.id) {
      return { ...tpl, savedPayload, payload: existing.payload };
    }
    return { ...tpl, savedPayload, payload: JSON.parse(JSON.stringify(savedPayload)) };
  });
}

function updateTemplateList(templates) {
  renderTemplates(normalizeLoadedTemplates(templates));
  if (!templateCacheKey) return;
  try {
    localStorage.setItem(templateCacheKey, JSON.stringify(templates));
  } catch { /* ignore */ }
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
    const isRed = templateObject(template.payload)?.taskType?.value === 'redBag';
    const row = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'template-card';
    button.dataset.templateId = String(template.id);
    const icon = document.createElement('span');
    icon.className = 'template-card__icon';
    icon.textContent = isRed ? '🧧' : '🎁';
    const name = document.createElement('span');
    name.className = 'template-card__name';
    name.textContent = template.name;
    const subtitle = document.createElement('span');
    subtitle.className = 'template-card__subtitle';
    subtitle.textContent = templateListSubtitle(template);
    button.append(icon, name, subtitle);
    button.addEventListener('click', () => selectTemplate(template));
    row.append(button);
    return row;
  });
  get('template-list').replaceChildren(...rows);
  get('template-empty').hidden = rows.length !== 0;
  get('template-empty').textContent = rows.length === 0 ? '暂无任务模板' : '';
  const selected = templates.find(template => template.id === selectedTemplateId);
  if (selected) {
    if (!editingTemplate || editingTemplate.id !== selected.id) editTemplate(selected);
    else {
      editingTemplate = { ...selected, payload: readStructuredTemplate() ?? selected.payload };
      get('template-editor-title').textContent = selected.name;
    }
  } else {
    resetTemplate();
  }
  updateTemplateActionState();
  syncActiveTemplateCard();
  syncAccountWorkspaceView();
}

get('browser-runtime-status').addEventListener('click', () => {
  void loadBrowserApiConfig();
  get('browser-runtime-dialog').showModal();
});
get('close-browser-runtime').addEventListener('click', () => get('browser-runtime-dialog').close());
get('check-browser-runtime').addEventListener('click', () => void checkBrowserRuntime(true, true));
get('save-browser-runtime').addEventListener('click', event => run(event.currentTarget, null, async () => {
  const cfg = {
    host: get('browser-api-host').value.trim() || '127.0.0.1',
    port: get('browser-api-port').value.trim(),
    token: get('browser-api-token').value,
    enabled: true,
  };
  await invoke('setValue', { key: 'browser_api_config', value: cfg });
  const ok = await checkBrowserRuntime(false, false, true);
  showToast(ok ? '配置已保存，连接成功' : '配置已保存');
  get('browser-runtime-dialog').close();
  if (ok) void refreshTaskAccounts();
}));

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
    if (authenticated) showToast(error.message || '无法读取任务调度设置。', true);
  } finally {
    boardTaskConcurrencyInput.disabled = false;
    updateTaskConcurrencySave();
  }
}

boardTaskConcurrencyInput.addEventListener('input', updateTaskConcurrencySave);
boardTaskConcurrencySave.addEventListener('click', () => {
  if (boardTaskConcurrencySave.disabled) return;
  const value = boardTaskConcurrencyInput.valueAsNumber;
  if (!Number.isSafeInteger(value) || value < 1 || value > 200) {
    showToast('同时运行窗口数须为 1–200 的整数', true);
    return;
  }
  void run(boardTaskConcurrencySave, null, async () => {
    boardTaskConcurrencyInput.disabled = true;
    try {
      boardTaskConcurrencyInput.value = savedTaskConcurrency =
        unwrap(await window.mygo.call('Workspace.SetLiveTaskConcurrency', value));
      showToast(`已设置同时运行窗口数为 ${savedTaskConcurrency}`);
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
    showToast(error.message || '设置置顶失败。', true);
  } finally {
    windowPin.disabled = false;
  }
});

get('toggle-password-visibility')?.addEventListener('click', () => {
  const input = get('password');
  input.type = input.type === 'password' ? 'text' : 'password';
});

get('auth-reset-account')?.addEventListener('click', () => {
  const userName = get('username').value.trim();
  const password = get('password').value;
  if (!userName) { message('auth-message', '请输入用户名', true); return; }
  if (userName.length < 6 || userName.length > 20) { message('auth-message', '用户名长度在 6 到 20 个字符', true); return; }
  if (!/^[a-zA-Z0-9]+$/.test(userName)) { message('auth-message', '用户名只能包含英文字母和数字', true); return; }
  if (!password) { message('auth-message', '请输入密码', true); return; }
  if (password.length < 6 || password.length > 20) { message('auth-message', '密码长度在 6 到 20 个字符', true); return; }
  if (!window.confirm(`确定重置账号 ${userName} 吗？`)) return;
  void run(get('auth-reset-account'), 'auth-message', async () => {
    await invoke('unbindByCredentials', { userName, password });
    message('auth-message', '');
    showToast('账号重置成功，请重新登录');
  });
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
  if (!event.currentTarget.checked) clearRememberedPasswordOnly();
});

get('auth-form').addEventListener('submit', event => {
  event.preventDefault();
  const userName = get('username').value.trim();
  const password = get('password').value;
  if (!userName) { message('auth-message', '请输入用户名', true); return; }
  if (userName.length < 6 || userName.length > 20) { message('auth-message', '用户名长度在 6 到 20 个字符', true); return; }
  if (!/^[a-zA-Z0-9]+$/.test(userName)) { message('auth-message', '用户名只能包含英文字母和数字', true); return; }
  if (!password) { message('auth-message', '请输入密码', true); return; }
  if (password.length < 6 || password.length > 20) { message('auth-message', '密码长度在 6 到 20 个字符', true); return; }
  const inviteCode = get('invite-code')?.value ?? '';
  if (registerMode) {
    if (!inviteCode.trim()) { message('auth-message', '请输入邀请码', true); return; }
    if (inviteCode.trim().length > 64) { message('auth-message', '邀请码格式不正确', true); return; }
  }
  void run(get('auth-submit'), 'auth-message', async () => {
    if (registerMode) {
      await invoke('register', { userName, password, inviteCode: inviteCode.trim() });
      setAuthMode(false);
      get('username').value = userName;
      get('password').value = password;
      get('auth-submit').focus();
      message('auth-message', '');
      showToast('注册成功，请登录');
      return;
    }
    const rememberPassword = get('remember-password').checked;
    const account = await invoke('login', { userName, password, rememberPassword });
    unwrap(await window.mygo.call('Workspace.SetScheduledCollectionCookies', availableCollectionCookies()));
    const remember = rememberPassword && get('remember-password').checked;
    const protectedPassword = remember ? account.protectedPassword : undefined;
    writeRememberedLogin({ userName: account.userName, rememberPassword: remember, protectedPassword });
    get('password').value = '';
    restoredPasswordFor = undefined;
    authenticated = true;
    templateCacheKey = `zhisuan-task-templates:${account.userName}`;
    updateCurrentUserMeta(account);
    get('auth').hidden = true;
    get('workspace').hidden = false;
    void checkBrowserRuntime();
    openView('task-board');
    void readLiveTaskConcurrency();
    const cachedTemplates = readTemplateCache();
    if (cachedTemplates.length) renderTemplates(normalizeLoadedTemplates(cachedTemplates));
    try {
      const refreshed = await refreshTemplatesWithCache();
      if (!refreshed) showToast('任务模板同步失败，当前使用本地缓存', true);
    } catch (error) {
      if (!authenticated) return;
      showToast(error.message || '任务模板同步失败', true);
    }
  });
});

for (const button of views) button.addEventListener('click', () => {
  if (busy) return;
  openView(button.dataset.view);
});
get('test-bag-start-form').addEventListener('submit', event => event.preventDefault());
get('task-account-groups').addEventListener('change', event => {
  if (event.target.name === 'task-account-group') updateTaskAccountControls();
});
get('account-grid-rows').addEventListener('change', event => {
  if (event.target.name !== 'task-account-window') return;
  const row = event.target.closest('tr');
  if (row) row.classList.toggle('is-selected', event.target.checked);
  updateTaskAccountControls();
});
get('account-grid-select-all')?.addEventListener('change', event => {
  const checked = event.currentTarget.checked;
  for (const input of get('account-grid-rows').querySelectorAll('input[name="task-account-window"]')) {
    if (!input.disabled) input.checked = checked;
  }
  updateTaskAccountControls();
});
get('account-grid-rows').addEventListener('dblclick', async event => {
  const td = event.target.closest('td');
  if (!td || td.classList.contains('col-select') || event.target.closest('select,input,button')) return;
  const text = td.textContent.trim();
  if (!text || text === '-' || text === '暂无数据') return;
  try {
    await navigator.clipboard.writeText(text);
    showToast('复制成功');
  } catch { /* ignore */ }
});
get('test-bag-start-template').addEventListener('change', updateTestBagStartControls);
get('edit-selected-template')?.addEventListener('click', () => {
  const id = Number(get('test-bag-start-template').value);
  const tpl = availableTemplates.find(item => item.id === id);
  if (!tpl || busy) return;
  openView('templates');
  selectTemplate(tpl);
});
get('refresh-task-accounts').addEventListener('click', () => { if (!busy) void refreshTaskAccounts(); });
get('task-account-open').addEventListener('click', () => {
  if (busy) return;
  loadTaskAccountGroups();
});
get('remove-task-windows').addEventListener('click', event => {
  if (busy) return;
  const windows = selectedTaskAccounts().map(input => Number(input.value));
  if (windows.length === 0) {
    showToast('请勾选要移除的窗口', true);
    return;
  }
  void run(event.currentTarget, null, () => removeTaskAccountWindows(windows));
});

get('stop-backpack-room-probe').addEventListener('click', () => {
  if (!backpackRoomProbe || backpackRoomProbe.stopping) return;
  backpackRoomProbe.stopping = true;
  get('stop-backpack-room-probe').disabled = true;
  showToast('正在停止送礼任务…');
});
get('backpack-room-probe-form').addEventListener('submit', event => {
  event.preventDefault();
  const accounts = typeof backpackCheckedAccounts === 'function' ? backpackCheckedAccounts() : [];
  if (accounts.length === 0 || busy) return;
  const button = get('start-backpack-room-probe');
  const roomUrl = get('backpack-room-probe-url').value.trim();
  const giftNames = backpackGiftFilterNames();
  const closeAfterRun = get('backpack-room-probe-close').checked;
  const concurrency = Math.min(accounts.length, 20, get('backpack-room-probe-concurrency').valueAsNumber || 3);
  if (typeof runBackpackAction === 'function') {
    void runBackpackAction(button, () => startBackpackClear(accounts, roomUrl, giftNames, closeAfterRun, concurrency));
  } else {
    void run(button, null, () => startBackpackClear(accounts, roomUrl, giftNames, closeAfterRun, concurrency));
  }
});

get('bind-window-template').addEventListener('click', () => {
  const templateId = Number(get('test-bag-start-template').value);
  if (!templateId) { showToast('请先选择任务模板', true); return; }
  const windowIds = selectedTaskAccounts().map(input => Number(input.value));
  if (windowIds.length === 0) { showToast('请勾选需要分配模板的窗口', true); return; }
  const tpl = availableTemplates.find(t => t.id === templateId);
  void run(get('bind-window-template'), null, async () => {
    await invoke('bindWindowTaskTemplate', { windowIds, templateId });
    const cache = readTaskWindowTemplateCache();
    for (const id of windowIds) cache[id] = templateId;
    writeTaskWindowTemplateCache(cache);
    const sync = tpl ? await syncTemplateWithRunning(tpl) : {};
    try {
      const col = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
      if (['running', 'stopping'].includes(col?.status)) {
        const accounts = windowIds.map(windowId => ({ windowId, templateId }));
        const { scope } = await invoke('liveCollectionScope', { accounts, taskType: 'bound' });
        if (scope) unwrap(await window.mygo.call('Workspace.SetLotteryCollectionScope', scope));
      }
    } catch { /* ignore */ }
    await refreshTaskAccounts();
    const updated = sync.result?.updated?.length ?? 0;
    showToast(`已将“${tpl?.name ?? '模板'}”分配给 ${windowIds.length} 个窗口${updated > 0 ? `，${updated} 个任务窗口已立即更新` : ''}`);
  });
});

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
  rememberEditorInTemplate();
  if (loadedTaskAccountWindows().length === 0) {
    showToast('请先选择有窗口的分组', true);
    return;
  }
  if (checked.length === 0) {
    showToast('请勾选窗口', true);
    return;
  }
  const accounts = checked.map(input => ({
    windowId: Number(input.value),
    templateId: Number(input.dataset.templateId) || 0,
  }));
  if (accounts.some(account => account.templateId <= 0)) {
    showToast('请先为所选窗口选择任务模板', true);
    return;
  }
  const usedTemplateIds = new Set(accounts.map(a => a.templateId));
  for (const tplId of usedTemplateIds) {
    const tpl = availableTemplates.find(item => item.id === tplId);
    if (!tpl) continue;
    const savedCfg = tpl.savedPayload ?? templateObject(tpl.payload);
    const err = validateTemplateConfig(savedCfg, tpl.id);
    if (err) {
      showToast(`${tpl.name}：${err}`, true);
      return;
    }
    if (JSON.stringify(tpl.payload) !== JSON.stringify(savedCfg)) {
      showToast(`模板「${tpl.name}」有未保存的修改，本次启动使用已保存的配置`);
    }
  }
  void run(get('start-live-lottery'), null, async () => {
    const collection = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
    const collecting = ['running', 'stopping'].includes(collection?.status);
    if (!collecting && availableCollectionCookies().length === 0) {
      const promptText = collectionCookieList().length ? '可用采集 CK 为 0，是否继续使用当前运行的账号 CK 进行采集并开始任务？' : '未添加采集 CK，是否继续使用当前运行的账号 CK 进行采集并开始任务？';
      if (!window.confirm(`${promptText}\n\n按确定后，请耐心等待导入CK后自动开始任务`)) return window.stopTasksAndCollectionAfterCancelledStart();
      await importCollectionCookiesForTask(checked);
    }
    if (collecting) {
      const { scope } = await invoke('liveCollectionScope', { accounts, taskType: 'bound' });
      unwrap(await window.mygo.call('Workspace.SetLotteryCollectionScope', scope));
    }
    const result = collecting
      ? await window.mygo.call('Workspace.StartBoundLiveTasks', accounts)
      : await window.mygo.call('Workspace.StartLiveTasksUsingGroupCollection', accounts, 'bound', availableCollectionCookies());
    showLiveLotteryTask(unwrap(result));
    void refreshLiveLotteryTask();
    if (typeof enterCollectionView === 'function') void enterCollectionView();
  });
}

async function stopLiveTaskSelection(checked) {
  if (checked.length === 0) {
    showToast('请勾选窗口', true);
    return;
  }
  const members = selectedLiveTasks(checked);
  if (members.length === 0) {
    for (const input of checked) {
      const winId = String(input.value);
      for (const { window: win } of loadedTaskAccountWindows()) {
        if (String(win.id) === winId) win.localStopped = true;
      }
    }
    syncAccountWorkspaceView();
    return;
  }
  const batchId = liveLotteryTask?.batchId;
  await run(get('stop-selected-live-lottery'), null, async () => {
    if (batchId) {
      await stopLiveTask('StopSelectedLiveLotteryTasks', batchId, members.map(task => task.windowId));
    } else {
      for (const member of members) await window.mygo.call('Workspace.StopLiveLotteryTask', member.id);
      await refreshLiveLotteryTask();
    }
  });
}

get('start-live-lottery').addEventListener('click', () => {
  startLiveTaskSelection(selectedTaskAccounts());
});

get('stop-selected-live-lottery').addEventListener('click', () => {
  void stopLiveTaskSelection(selectedTaskAccounts());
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

function setDialogTaskType(kind) {
  get('template-dialog-type').value = kind;
  for (const btn of document.querySelectorAll('[data-dialog-task-type]')) {
    const active = btn.dataset.dialogTaskType === kind;
    btn.classList.toggle('is-active', active);
    btn.setAttribute('aria-pressed', String(active));
  }
}

function openTemplateDialog(mode) {
  if (busy || !['create', 'rename'].includes(mode)) return;
  if (mode === 'rename' && !editingTemplate) return;
  templateDialogMode = mode;
  const creating = mode === 'create';
  get('template-dialog-title').textContent = creating ? '新建任务模板' : '重命名任务模板';
  get('template-dialog-type-field').hidden = !creating;
  setDialogTaskType(readStructuredTemplate()?.taskType?.value === 'redBag' ? 'redBag' : 'lottery');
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
  const val = get('template-dialog-name').value;
  get('template-dialog-name-count').textContent = `${val.length} / 30`;
  get('template-dialog-confirm').disabled = templateDialogBusy || !val.trim();
}

function templateNameExists(name, exceptID) {
  return availableTemplates.some(template => template.name === name && template.id !== exceptID);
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
    showToast('请输入模板名称', true);
    get('template-dialog-name').focus();
    return;
  }
  const mode = templateDialogMode;
  const existing = editingTemplate;
  if (templateNameExists(name, mode === 'rename' ? existing?.id : undefined)) {
    showToast('任务模板名称不能重复', true);
    get('template-dialog-name').focus();
    return;
  }
  templateDialogBusy = true;
  try {
    await run(get('template-dialog-confirm'), null, async () => {
      const cacheKey = templateCacheKey;
      if (mode === 'create') {
        const kind = get('template-dialog-type').value === 'redBag' ? 'redBag' : 'lottery';
        const config = defaultTemplateConfig(kind);
        if (kind === 'redBag') {
          setTemplateField(config, 'redBagSubTypes', [...templateRedBagTypes.diamond]);
          setTemplateField(config, 'redBagRange', 'diamond');
        }
        const saved = await invoke('saveTemplate', { name, payload: config });
        if (!authenticated || templateCacheKey !== cacheKey) return;
        const confirmed = { ...saved, savedPayload: config };
        selectedTemplateId = confirmed.id;
        updateTemplateList([...availableTemplates, confirmed]);
        editTemplate(availableTemplates.find(template => template.id === confirmed.id) ?? confirmed);
        showToast('任务模板已创建');
      } else if (mode === 'rename' && existing) {
        const savedConfig = existing.savedPayload ?? templateObject(existing.payload);
        if (!savedConfig) throw new Error('当前模板内容无效。');
        const unsavedDraft = readStructuredTemplate();
        const wasDirty = templateDirty;
        const saved = await invoke('saveTemplate', {
          id: existing.id,
          revision: existing.revision,
          name,
          payload: savedConfig,
        });
        if (!authenticated || templateCacheKey !== cacheKey) return;
        const confirmed = { ...existing, ...saved, savedPayload: savedConfig, payload: wasDirty && unsavedDraft ? unsavedDraft : savedConfig };
        selectedTemplateId = confirmed.id;
        updateTemplateList(availableTemplates.map(template => template.id === confirmed.id ? confirmed : template));
        editTemplate(confirmed);
        const sync = await syncTemplateWithRunning(confirmed);
        if (!authenticated || templateCacheKey !== cacheKey) return;
        if (sync.error) showToast(`任务模板已重命名，运行窗口同步失败：${sync.error}`, true);
        else showToast('任务模板已重命名');
      }
      templateDialogBusy = false;
      closeTemplateDialog();
    });
  } finally {
    templateDialogBusy = false;
    updateTemplateDialogCount();
  }
}

function duplicateCurrentTemplate() {
  if (busy || !editingTemplate) return;
  rememberEditorInTemplate();
  const source = editingTemplate;
  void run(get('duplicate-template'), null, async () => {
    const cacheKey = templateCacheKey;
    const copied = await invoke('duplicateTemplate', { id: source.id, name: `${source.name} 副本` });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    selectedTemplateId = copied.id;
    updateTemplateList([...availableTemplates, copied]);
    editTemplate(availableTemplates.find(template => template.id === copied.id) ?? copied);
    showToast('任务模板已复制');
  });
}

function deleteCurrentTemplate() {
  if (busy || !editingTemplate) return;
  if (availableTemplates.length <= 1) {
    showToast('至少需要保留一个任务模板', true);
    return;
  }
  const source = editingTemplate;
  if (!window.confirm(`确定删除“${source.name}”吗？已绑定窗口会自动改用第一个模板。`)) return;
  void run(get('delete-template'), null, async () => {
    const cacheKey = templateCacheKey;
    await invoke('deleteTemplate', { id: source.id });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const deletedRefs = new Set([String(source.id), source.reference, ...(source.aliases ?? [])].filter(Boolean));
    const remaining = availableTemplates.filter(template => template.id !== source.id).map(tpl => {
      const next = { ...tpl };
      for (const field of ['payload', 'savedPayload']) {
        const obj = templateObject(next[field]);
        if (obj && deletedRefs.has(String(obj.cycleRestTaskTemplateId?.value ?? ''))) {
          next[field] = { ...obj, cycleRestTaskTemplateId: { ...obj.cycleRestTaskTemplateId, value: '' } };
        }
      }
      return next;
    });
    replaceDeletedTaskWindowTemplate(source.id, remaining[0]?.id);
    selectedTemplateId = remaining[0]?.id;
    updateTemplateList(remaining);
    if (remaining[0]) editTemplate(remaining[0]);
    showToast('任务模板已删除');
  });
}

get('refresh-templates').addEventListener('click', () => {
  if (templateDirty && !window.confirm('当前模板有未保存的修改，刷新会以服务端为准、丢弃这些修改，确定继续吗？')) return;
  templateDirty = false;
  void run(get('refresh-templates'), null, async () => {
    if (!await refreshTemplatesWithCache()) {
      showToast('模板同步失败，当前使用本地缓存', true);
      return;
    }
    if (editingTemplate) {
      const selected = availableTemplates.find(template => template.id === editingTemplate.id) ?? availableTemplates[0];
      if (selected) editTemplate(selected);
      else resetTemplate();
    }
    showToast('模板列表已更新');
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
for (const btn of document.querySelectorAll('[data-dialog-task-type]')) {
  btn.addEventListener('click', () => setDialogTaskType(btn.dataset.dialogTaskType));
}
get('template-dialog-name').addEventListener('input', updateTemplateDialogCount);
get('template-dialog-form').addEventListener('submit', event => void confirmTemplateDialog(event));
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !get('template-dialog').hidden) closeTemplateDialog();
});

get('template-payload').addEventListener('input', () => {
  templateDirty = true;
  templateValueChanged();
});
for (const btn of document.querySelectorAll('[data-lottery-range]')) {
  btn.addEventListener('click', () => updateStructuredTemplate(config => {
    setTemplateField(config, 'lotteryRange', btn.dataset.lotteryRange);
    addMissingTemplateFields(config, lotteryTemplateDefaults);
  }));
}
get('template-lottery-range').addEventListener('change', event => updateStructuredTemplate(config => {
  setTemplateField(config, 'lotteryRange', event.currentTarget.value);
  addMissingTemplateFields(config, lotteryTemplateDefaults);
}));
for (const input of document.querySelectorAll('#template-lottery-scope-free, #template-lottery-scope-paid')) {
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
    const raw = event.currentTarget.value.trim();
    const value = raw === '' ? '' : Math.max(0, Math.min(1000000, Math.round(Number(raw))));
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
get('jump-rest-template')?.addEventListener('click', () => {
  const id = Number(get('template-rest-template').value);
  const target = availableTemplates.find(item => item.id === id);
  if (target && !busy) selectTemplate(target);
});
for (const [id, key, member] of [
  ...redFilterInputs, ...redActivityTimingInputs, ...lotteryFilterInputs, ...roundFilterInputs,
  ...outcomeFilterInputs, ...activityTimingInputs,
]) {
  const el = get(id);
  if (!el) continue;
  el.addEventListener('change', event => {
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
    showToast('请先选择一个任务模板', true);
    return;
  }
  const config = readStructuredTemplate();
  const validationError = validateTemplateConfig(config, editingTemplate.id);
  if (validationError) {
    showToast(validationError, true);
    return;
  }
  const submit = event.submitter ?? get('save-template');
  void run(submit, null, async () => {
    const cacheKey = templateCacheKey;
    const existing = editingTemplate;
    const saved = await invoke('saveTemplate', {
      id: existing.id,
      revision: existing.revision,
      name: existing.name,
      payload: config,
    });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const confirmed = { ...existing, ...saved, savedPayload: config, payload: config };
    templateDirty = false;
    selectedTemplateId = confirmed.id;
    updateTemplateList(availableTemplates.map(template => template.id === confirmed.id ? confirmed : template));
    editTemplate(availableTemplates.find(template => template.id === confirmed.id) ?? confirmed);
    void invoke('setValue', { key: 'douyin_lottery_config', value: config }).catch(() => {});
    const sync = await syncTemplateWithRunning(confirmed);
    if (!authenticated || templateCacheKey !== cacheKey) return;
    await refreshTemplatesWithCache();
    if (!authenticated || templateCacheKey !== cacheKey) return;
    if (sync.error) {
      showToast(`模板已保存，运行窗口同步失败：${sync.error}`, true);
      return;
    }
    const updated = sync.result?.updated?.length ?? 0;
    showToast(`任务模板保存成功${updated > 0 ? `，已同步 ${updated} 个任务窗口` : ''}`);
  });
});

const statusErrorKeywords = [
  '滑块', '掉线', '禁言', '看不到福袋', '未找到福袋', '余额不足',
  '浏览器被主动关闭', '浏览器断开连接', '意外退出', '线程清理失败',
  '窗口关闭失败', '任务异常', '启动浏览器失败', '失败',
];

function formatCountdownMMSS(secondsFloat) {
  if (!Number.isFinite(secondsFloat) || secondsFloat <= 0) return '-';
  const totalSec = Math.ceil(secondsFloat);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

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
    if (member && liveLotteryMemberActive(member)) win.localStopped = false;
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
      const isRed = templateObject(template.payload)?.taskType?.value === 'redBag';
      templateSelect.append(new Option(`${isRed ? '🧧 ' : '🎁 '}${template.name}`, String(template.id)));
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
      void run(templateSelect, null, async () => {
        await invoke('bindWindowTaskTemplate', { windowIds: [win.id], templateId: templateID });
        win.templateId = templateID;
        win.templateName = availableTemplates.find(template => template.id === templateID)?.name;
        const cache = readTaskWindowTemplateCache();
        cache[win.id] = templateID;
        writeTaskWindowTemplateCache(cache);
        const tpl = availableTemplates.find(item => item.id === templateID);
        if (tpl) await syncTemplateWithRunning(tpl);
        syncAccountWorkspaceView();
      });
    });
    templateCell.append(templateSelect);

    const statusCell = document.createElement('td');
    const statusTag = document.createElement('span');
    let stateText = member ? (member.message || ({
      waiting: member.queued ? '排队中' : '等待直播间',
      prepared: '等待参与',
      joined: '等待开奖',
      won: '已中奖',
      lost: '未中奖',
      unconfirmed: '开奖未确认',
      failed: '任务失败',
      stopped: '已停止任务',
      completed: '任务完成',
    }[member.status] ?? member.status)) : (win.localStopped ? '已停止任务' : '等待启动任务');
    if (member?.progress?.fill && liveLotteryMemberActive(member) && !stateText.startsWith('休息中：')) {
      stateText = `休息中：${stateText}`;
    }
    const isErr = !stateText.includes('任务完成') && (
      ['failed', 'unconfirmed'].includes(member?.status) ||
      statusErrorKeywords.some(kw => stateText.includes(kw))
    );
    statusTag.className = 'status-tag' + (
      isErr ? ' status-tag--error'
        : member && (liveLotteryMemberActive(member) || member.status === 'won') ? ' status-tag--running' : ''
    );
    statusTag.textContent = stateText;
    statusCell.append(statusTag);

    let countdown = '-';
    const endTime = Number(member?.endTime);
    if (member && liveLotteryMemberActive(member) && Number.isFinite(endTime) && endTime > 0) {
      const remainingSec = (endTime * 1000 - Date.now()) / 1000;
      countdown = formatCountdownMMSS(remainingSec);
    }

    const wallet = Number(win.walletDiamonds || 0);
    tr.append(
      selectCell,
      cell(String(win.seq || index + 1), 'col-seq'),
      cell(win.name),
      cell(group.name),
      templateCell,
      statusCell,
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
    const active = document.activeElement;
    const editingRowSelect = active && tbody.contains(active) && active.classList?.contains('cell-template-select');
    if (rows.length === 0) {
      const tr = document.createElement('tr');
      tr.className = 'ag-empty-row';
      const td = document.createElement('td');
      td.colSpan = 16;
      td.textContent = '暂无数据';
      tr.append(td);
      tbody.replaceChildren(tr);
    } else if (!editingRowSelect) {
      tbody.replaceChildren(...rows);
    }
  }

  const selectAll = get('account-grid-select-all');
  if (selectAll) {
    const checkedCount = loaded.filter(e => selectedIds.has(String(e.window.id))).length;
    selectAll.disabled = loaded.length === 0 || busy;
    selectAll.checked = loaded.length > 0 && checkedCount === loaded.length;
    selectAll.indeterminate = checkedCount > 0 && checkedCount < loaded.length;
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
  [...list.children].forEach((li, index) => {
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
    const savedShare = localStorage.getItem('home_group_panel_height');
    if (savedShare) groupPanel.style.setProperty('--group-list-share', savedShare);
    rowSplitter.addEventListener('dblclick', () => {
      groupPanel.style.removeProperty('--group-list-share');
      localStorage.removeItem('home_group_panel_height');
    });
    rowSplitter.addEventListener('pointerdown', event => {
      event.preventDefault();
      rowSplitter.setPointerCapture(event.pointerId);
      const rect = groupPanel.getBoundingClientRect();
      const onMove = e => {
        const ratio = Math.max(24, Math.min(78, Math.round(((e.clientY - rect.top - 38) / Math.max(1, rect.height - 44)) * 100)));
        const val = `${ratio}%`;
        groupPanel.style.setProperty('--group-list-share', val);
        try { localStorage.setItem('home_group_panel_height', val); } catch { /* ignore */ }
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

(function initUptimeClock() {
  const el = get('app-uptime');
  if (!el) return;
  const startedAt = Date.now();
  const pad = n => String(n).padStart(2, '0');
  const tick = () => {
    const secs = Math.floor((Date.now() - startedAt) / 1000);
    const days = Math.floor(secs / 86400);
    const h = Math.floor((secs % 86400) / 3600);
    const m = Math.floor((secs % 3600) / 60);
    const s = secs % 60;
    el.textContent = `${days}天${pad(h)}小时${pad(m)}分钟${pad(s)}秒`;
  };
  tick();
  setInterval(tick, 1000);
})();

resetTemplate();
void restoreRememberedLogin();
void readWindowPin();
dismissLoadingPage();
