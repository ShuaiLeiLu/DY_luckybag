'use strict';

const get = id => document.getElementById(id);
const views = [...document.querySelectorAll('[data-view]')];
const historyDetailFields = [...document.querySelectorAll('[data-history-kinds]')];
const diagnosticsToggles = {
  'auto-pause-live': 'autoPauseLive',
  'close-browser-after-draw': 'closeBrowserAfterBagOpen',
  'window-auto-arrange': 'windowAutoArrangeEnabled',
};
const arrangementNumberFields = {
  'arrange-start-x': ['startX', 0],
  'arrange-start-y': ['startY', 0],
  'arrange-width': ['width', 431],
  'arrange-height': ['height', 378],
  'arrange-columns': ['col', 5],
  'arrange-space-x': ['spaceX', 5],
  'arrange-space-y': ['spaceY', 5],
};
const diagnosticsSeconds = {
  'lottery-find-timeout': 'lotteryFindTimeoutSeconds',
  'red-bag-find-timeout': 'redBagFindTimeoutSeconds',
};
const diagnosticsActions = {
  'live-captcha-action': 'captchaAction',
  'live-offline-action': 'offlineAction',
  'lottery-insufficient-balance-action': 'insufficientBalanceAction',
};
let registerMode = false;
let authenticated = false;
let diagnosticsLoaded = false;
let diagnosticsReadGeneration = 0;
let loginFormGeneration = 0;
let restoredPasswordFor;
const rememberedLoginKey = 'qihang-remembered-login';
let editingTemplate;
let selectedTemplateId;
let availableTemplates = [];
let templateCacheKey;
let editingTaskSchedule;
let taskSchedulePoll;
let taskScheduleGeneration = 0;
let scheduleBrowserGroups = [];
let busy = false;
let historyQuery;
let historyResult;
let testBagTask;
let testBagPoll;
let testBagGeneration = 0;
let bagBatchGeneration = 0;
let browserGroups = [];
let taskAccountCatalog = [];
let backpackRoomProbe;
let editingBrowserGroup;
let editingBrowserWindow;
let taskAccountGeneration = 0;
let roomAssignment;
let lotteryCollectionPoll;
let lotteryCollectionGeneration = 0;
let lotteryCollectionSourceGeneration = 0;
let lotteryCollectionState;
let liveLotteryTask;
let liveLotteryPoll;
let liveLotteryGeneration = 0;
let viewedLiveSchedule;
const roomRecheckInterval = 5000;
const roomRetrySeconds = [5, 10, 20, 30];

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
  get('live-room-form').reset();
  clearTimeout(lotteryCollectionPoll);
  lotteryCollectionGeneration++;
  lotteryCollectionSourceGeneration++;
  get('lottery-collection-source').replaceChildren(new Option('独立采集窗口', ''));
  message('lottery-collection-source-status', '');
  showLotteryCollection();
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  viewedLiveSchedule = undefined;
  showLiveLotteryTask();
  message('live-template-sync-status', '');
  taskAccountGeneration++;
  get('task-account-groups').replaceChildren();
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
  renderBrowserGroups([]);
  get('template-list').replaceChildren();
  availableTemplates = [];
  selectedTemplateId = undefined;
  syncTestBagStartChoices();
  clearTimeout(taskSchedulePoll);
  taskScheduleGeneration++;
  scheduleBrowserGroups = [];
  get('task-schedules-list').replaceChildren();
  get('task-schedules-empty').hidden = false;
  editTaskSchedule();
  get('template-empty').hidden = true;
  get('bag-round-form').reset();
  get('bag-round-diagnostics').open = false;
  showTestBagTask(null);
  bagBatchGeneration++;
  get('test-bag-batch').open = false;
  get('test-bag-batch-targets').replaceChildren();
  get('test-bag-batch-template').replaceChildren();
  message('test-bag-batch-status', '');
  diagnosticsReadGeneration++;
  diagnosticsLoaded = false;
  setDiagnosticsControls(false);
  renderDiagnostics({});
  get('notification-sounds-form').reset();
  setNotificationSoundControls(false);
  get('store-key').value = '';
  get('store-value').value = 'null';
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
  button.disabled = true;
  message(status, '正在处理…');
  try {
    await operation();
  } catch (error) {
    message(status, error.message || '操作失败。', true);
  } finally {
    button.disabled = false;
    busy = false;
    updateTaskAccountControls();
  }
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

function openView(view, scheduleId) {
  clearTimeout(taskSchedulePoll);
  clearTimeout(lotteryCollectionPoll);
  lotteryCollectionGeneration++;
  clearTimeout(liveLotteryPoll);
  liveLotteryGeneration++;
  viewedLiveSchedule = view === 'task-board' ? scheduleId : undefined;
  taskScheduleGeneration++;
  for (const button of views) {
    const selected = button.dataset.view === view;
    get(button.dataset.view).hidden = !selected;
    if (selected) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
  }
  message('workspace-message', '');
  if (view === 'task-board' && authenticated) {
    void refreshTaskAccounts();
    void refreshLiveLotteryTask();
    void loadPanelSchedulesPreview();
    void loadBoardCollectionSnapshot();
  }
  if (view === 'live-room' && authenticated) {
    void refreshLotteryCollection();
    void loadLotteryCollectionSources();
  }
  if (view === 'diagnostics' && authenticated) {
    get('read-notification-sounds').click();
    void readLiveTaskConcurrency();
    if (!diagnosticsLoaded) {
      void loadDiagnostics().catch(error => message('workspace-message', error.message, true));
    }
  }
}

function showLotteryCollection(state) {
  lotteryCollectionState = state;
  const running = state?.status === 'running';
  const stopping = state?.status === 'stopping';
  const threads = get('lottery-collection-thread-count');
  threads.disabled = running || stopping;
  threads.value = String(state?.threadCount ?? 5);
  const scope = get('lottery-collection-scope');
  scope.disabled = stopping || (running && state.automatic);
  scope.value = state?.scope ?? 'all';
  const source = get('lottery-collection-source');
  source.disabled = running || stopping;
  if (source.disabled) source.value = String(state?.sourceWindowId ?? '');
  get('start-lottery-collection').disabled = running || stopping;
  get('stop-lottery-collection').disabled = !running;
  const counts = `已检查 ${state?.checked ?? 0} 个直播间，提交 ${state?.submitted ?? 0} 条活动。`;
  const account = state?.accountSession === 'offline' ? '采集窗口尚未登录，请在采集窗口登录。'
    : state?.accountSession === 'online' ? '采集窗口已连接。' : '';
  const sources = state?.sourceCount ? `已验证 ${state.sourceCount} 个采集会话。` : '';
  const text = {
    running: `${state?.automatic ? '正在随直播任务采集。' : '采集中。'}${account}${sources}${counts}`,
    stopping: `正在停止采集。${counts}`,
    stopped: `采集已停止。${counts}`,
    failed: state?.message || '直播活动采集失败。',
  }[state?.status] ?? '';
  const status = get('lottery-collection-status');
  const failed = state?.status === 'failed';
  if (status.textContent !== text || status.dataset.error !== String(failed)) {
    message('lottery-collection-status', text, failed);
  }
  syncCollectionUi(state);
}

async function loadLotteryCollectionSources() {
  const generation = ++lotteryCollectionSourceGeneration;
  try {
    const catalog = await invoke('listBrowserGroups');
    if (generation !== lotteryCollectionSourceGeneration || !authenticated || get('live-room').hidden) return;
    const source = get('lottery-collection-source');
    const active = ['running', 'stopping'].includes(lotteryCollectionState?.status);
    const selected = active ? String(lotteryCollectionState?.sourceWindowId ?? '') : source.value;
    const groups = catalog.filter(group => group.windows.length > 0).map(group => {
      const options = document.createElement('optgroup');
      options.label = group.name;
      options.append(...group.windows.map(windowRecord => new Option(windowRecord.name, String(windowRecord.id))));
      return options;
    });
    source.replaceChildren(new Option('独立采集窗口', ''), ...groups);
    source.value = [...source.options].some(option => option.value === selected) ? selected : '';
    message('lottery-collection-source-status', '');
  } catch (error) {
    if (generation === lotteryCollectionSourceGeneration && authenticated && !get('live-room').hidden) {
      message('lottery-collection-source-status', error.message || '无法读取账号窗口。', true);
    }
  }
}

async function refreshLotteryCollection(method = 'LotteryCollectionStatus', ...values) {
  clearTimeout(lotteryCollectionPoll);
  const generation = ++lotteryCollectionGeneration;
  if (method !== 'LotteryCollectionStatus') {
    get('start-lottery-collection').disabled = true;
    get('stop-lottery-collection').disabled = true;
    get('lottery-collection-thread-count').disabled = true;
    get('lottery-collection-scope').disabled = true;
    get('lottery-collection-source').disabled = true;
  }
  try {
    const state = unwrap(await window.mygo.call(`Workspace.${method}`, ...values));
    if (generation !== lotteryCollectionGeneration) return;
    showLotteryCollection(state);
    if (state.status === 'running' || state.status === 'stopping') {
      lotteryCollectionPoll = setTimeout(refreshLotteryCollection, 1500);
    }
  } catch (error) {
    if (generation !== lotteryCollectionGeneration) return;
    showLotteryCollection(lotteryCollectionState);
    message('lottery-collection-status', error.message || '无法读取采集状态。', true);
  }
}

function parseJSON(id) {
  try { return JSON.parse(get(id).value); }
  catch { throw new Error('请输入有效的 JSON。'); }
}

function resetHistory() {
  historyQuery = undefined;
  get('history-filter').reset();
  get('history-detail-filters').open = false;
  syncHistoryDetailFilters();
  get('history-import').reset();
  get('sqlite-import').reset();
  get('gift-dimension').value = 'day';
  get('winning-dimension').value = 'prize';
  renderHistory();
}

const dailyMetricLabels = new Map([
  ['lottery_participant_count', '福袋参与次数'], ['lottery_win_count', '福袋中奖次数'],
  ['lottery_spend_diamond_count', '福袋消耗钻石'], ['lottery_win_diamond_count', '福袋获得钻石'],
  ['red_bag_participant_count', '红包参与次数'], ['red_bag_win_count', '红包中奖次数'],
  ['red_bag_spend_diamond_count', '红包消耗钻石'], ['red_bag_win_diamond_count', '红包钻石及礼物折算'],
  ['physical_count', '实物数量'],
]);

function renderDailyStatistics(result) {
  const panel = get('daily-statistics');
  const list = get('daily-metrics');
  list.replaceChildren();
  panel.hidden = !result?.statistics?.length;
  if (panel.hidden) {
    panel.open = false;
    get('daily-coverage').textContent = '';
    return;
  }
  get('daily-coverage').textContent = `筛选命中 ${result.total} 条日报。各指标只汇总有记录的数值。`;
  appendDailyMetrics(list, result.statistics);
}

function appendDailyMetrics(list, statistics) {
  for (const metric of statistics) {
    const title = dailyMetricLabels.get(metric.field);
    if (!title) continue;
    const cell = document.createElement('div');
    cell.className = 'summary-kpi-item';
    const name = document.createElement('dt');
    const value = document.createElement('dd');
    name.textContent = title;
    if (metric.count) {
      value.textContent = BigInt(metric.total).toLocaleString('zh-CN');
      const note = document.createElement('small');
      note.textContent = `（${metric.count} 条有记录）`;
      value.append(note);
    } else {
      value.textContent = '未记录';
    }
    cell.append(name, value);
    list.append(cell);
  }
}

const reportTimestamp = value => new Date(value).toLocaleString('zh-CN', { timeZone: 'Asia/Shanghai' });

function renderDailySchedule(schedule) {
  get('report-enabled').checked = schedule.enabled;
  get('report-time').value = schedule.time;
  get('report-days').value = schedule.days;
  get('report-group').value = schedule.group;
  get('report-next').textContent = schedule.nextRun ? `下次生成：${reportTimestamp(schedule.nextRun)}（北京时间）` : '当前未启用。';
}

async function loadDailyReports() {
  const schedule = await invoke('getDailySchedule');
  const reports = await invoke('listDailyReports');
  renderDailySchedule(schedule);
  const list = get('report-runs');
  list.replaceChildren();
  get('reports-empty').hidden = reports.length !== 0;
  for (const entry of reports) {
    const { report } = entry;
    const item = document.createElement('li');
    const details = document.createElement('details');
    const title = document.createElement('summary');
    title.textContent = `${reportTimestamp(entry.scheduledAt)} · ${report.from} 至 ${report.through} · ${report.total} 条日报`;
    const info = document.createElement('p');
    info.className = 'muted';
    info.textContent = `分组：${report.group || '全部'}；生成于 ${reportTimestamp(entry.generatedAt)}（北京时间）。`;
    const metrics = document.createElement('dl');
    metrics.className = 'report-metrics';
    appendDailyMetrics(metrics, report.statistics);
    details.append(title, info, metrics);
    item.append(details);
    list.append(item);
  }
}

function refreshDailyReports() {
  return run(get('refresh-reports'), 'workspace-message', async () => {
    await loadDailyReports();
    message('workspace-message', '定时日报已刷新。');
  });
}

function renderGiftStatistics(result) {
  const panel = get('gift-statistics');
  const table = get('gift-buckets');
  const coverage = get('gift-coverage');
  const limit = get('gift-limit');
  const statistics = result?.giftStatistics;
  table.replaceChildren();
  panel.hidden = !statistics;
  if (!statistics) {
    panel.open = false;
    coverage.textContent = '';
    limit.textContent = '';
    return;
  }

  const { summary, groups } = statistics;
  const dimension = get('gift-dimension').value;
  const knownValueCount = bucket => bucket.knownValueCount ?? bucket.recorded;
  const diamondTotal = bucket => {
    if (!knownValueCount(bucket) && !bucket.unknownValueCount) return '未记录';
    const [integer, fraction] = (bucket.diamondTotal ?? bucket.diamonds).split('.');
    const whole = BigInt(integer).toLocaleString('zh-CN');
    if (!fraction) return whole;
    return `${integer === '-0' ? '-' : ''}${whole}.${fraction}`;
  };
  const sortOrder = { day: '按最近日期排序', room: '按钻石合计、记录数排序', gift: '按记录数、钻石合计排序' };
  coverage.textContent = `匹配 ${summary.records} 条明细，${knownValueCount(summary)} 条单价已知，${summary.unknownValueCount ?? 0} 条单价未知，钻石合计 ${diamondTotal(summary)}。`;
  limit.textContent = `最多显示 ${statistics.limit} 组，${sortOrder[dimension]}。上方合计覆盖所有匹配记录。`;
  for (const bucket of groups[dimension] ?? []) {
    const row = table.insertRow();
    for (const value of [bucket.label, bucket.records, knownValueCount(bucket), diamondTotal(bucket)]) {
      row.insertCell().textContent = value;
    }
  }
}

get('gift-dimension').addEventListener('change', () => renderGiftStatistics(historyResult));

function renderWinningStatistics(result) {
  const panel = get('winning-statistics');
  const table = get('winning-buckets');
  const coverage = get('winning-coverage');
  const limit = get('winning-limit');
  const statistics = result?.winningStatistics;
  table.replaceChildren();
  panel.hidden = !statistics;
  if (!statistics) {
    panel.open = false;
    coverage.textContent = '';
    limit.textContent = '';
    return;
  }
  const { summary, groups } = statistics;
  const dimension = get('winning-dimension').value;
  const prizeTotal = bucket => bucket.recorded ? BigInt(bucket.quantity).toLocaleString('zh-CN') : '未记录';
  coverage.textContent = `匹配 ${summary.records} 条明细，${summary.recorded} 条有数量，已记录数量合计 ${prizeTotal(summary)}。`;
  limit.textContent = `最多显示 ${statistics.limit} 组，${dimension === 'day' ? '按最近日期排序' : '按记录数排序'}。上方合计不受分页限制。`;
  for (const bucket of groups[dimension] ?? []) {
    const row = table.insertRow();
    for (const value of [bucket.label, bucket.records, bucket.recorded, prizeTotal(bucket)]) {
      row.insertCell().textContent = value;
    }
  }
}

get('winning-dimension').addEventListener('change', () => renderWinningStatistics(historyResult));

function renderHistory(result) {
  historyResult = result;
  const summary = get('history-summary');
  const rows = get('history-rows');
  rows.replaceChildren();
  get('history-results').hidden = !result?.records.length;
  get('history-nav').hidden = !result?.total;
  renderDailyStatistics(result);
  renderGiftStatistics(result);
  renderWinningStatistics(result);
  if (!result) { summary.textContent = ''; return; }
  summary.textContent = !result.total ? '没有符合条件的本地记录。' : result.winningStatistics
    ? `共 ${result.total} 条中奖记录` : `共 ${result.total} 条 · 数量合计 ${result.quantity}`;
  for (const record of result.records) {
    const row = rows.insertRow();
    const liveWin = record.kind === 'winning' && ['liveLottery', 'liveRedBag'].includes(record.legacyDetails?.source);
    const liveDaily = record.kind === 'daily' && record.legacyDetails?.source === 'liveActivity';
    const quantity = liveWin && record.legacyDetails.prize_count == null ? '未记录' : record.quantity;
    const timeLabel = liveDaily ? record.legacyDetails.date
      : new Date(record.occurredAt).toLocaleString('zh-CN', { timeZone: 'Asia/Shanghai' });
    let item = record.item;
    if (liveDaily && record.legacyDetails.window_name) {
      item += ` · ${record.legacyDetails.window_name}`;
    } else if (liveWin && record.legacyDetails.gift_unit_diamond != null) {
      item += `（${record.legacyDetails.gift_unit_diamond} 钻/件）`;
    }
    for (const value of [timeLabel, record.group || '—', item, quantity]) {
      row.insertCell().textContent = value;
    }
    if (record.legacyDetails) {
      const details = document.createElement('details');
      const label = document.createElement('summary');
      label.textContent = liveDaily ? '日报明细' : liveWin ? '场次详情' : '旧库原字段';
      const contents = document.createElement('pre');
      contents.textContent = JSON.stringify(record.legacyDetails, null, 2);
      details.append(label, contents);
      row.cells[2].append(details);
    }
  }
  const pages = Math.max(1, Math.ceil(result.total / result.pageSize));
  get('history-page').textContent = `${result.page} / ${pages} 页`;
  syncHistoryPaging();
}

function syncHistoryPaging() {
  get('history-prev').disabled = !historyResult || historyResult.page === 1;
  get('history-next').disabled = !historyResult || historyResult.page * historyResult.pageSize >= historyResult.total;
}

async function loadHistory(query) {
  const result = await invoke('listHistory', query);
  historyQuery = query;
  renderHistory(result);
}

function currentHistoryFilter() {
  const filter = { kind: get('history-kind').value, group: get('history-group').value,
    from: get('history-from').value, through: get('history-through').value, page: 1 };
  for (const label of historyDetailFields) {
    const input = label.querySelector('input');
    if (!input.disabled && input.value.trim()) filter[input.name] = input.value.trim();
  }
  return filter;
}

function syncHistoryDetailFilters() {
  const kind = get('history-kind').value;
  get('history-detail-filters').hidden = kind === 'gift_batch';
  for (const label of historyDetailFields) {
    label.hidden = !label.dataset.historyKinds.split(' ').includes(kind);
    label.querySelector('input').disabled = label.hidden;
  }
}

function resetTemplate() {
  editingTemplate = undefined;
  get('template-editor-title').textContent = '新建模板';
  get('template-name').value = '';
  const config = { taskType: { value: 'lottery' } };
  addMissingTemplateFields(config, lotteryTemplateDefaults);
  addMissingTemplateFields(config, outcomeFilterDefaults);
  get('template-payload').value = JSON.stringify(config, null, 2);
  get('template-json').open = false;
  templateValueChanged();
  syncActiveTemplateCard();
}

function editTemplate(template) {
  editingTemplate = template;
  selectedTemplateId = template.id;
  get('template-editor-title').textContent = '编辑模板';
  get('template-name').value = template.name;
  get('template-payload').value = JSON.stringify(template.payload, null, 2);
  templateValueChanged();
  syncActiveTemplateCard();
}

function clearBagPlan() {
  get('bag-plan-result').hidden = true;
  get('bag-plan-values').replaceChildren();
  clearBagRound();
}

function clearBagRound() {
  get('bag-round-result').hidden = true;
  get('bag-round-outcome').textContent = '';
  get('bag-round-output').textContent = '';
}

function renderBagRound(result) {
  const { round, state, spendGuard } = result;
  const slotName = slot => slot === 'paid' ? '付费' : slot === 'free' ? '免费' : '无';
  const reasonName = { duration: '时长额度用完', participation: '参与次数用完' }[round.reason];
  const spendMessage = { total: '已达到总钻石消耗上限。', cycle: '已达到本轮钻石消耗上限。' }[spendGuard];
  get('bag-round-outcome').textContent = spendMessage || (round.finished
    ? `轮次结束。${reasonName}。上一槽位为${slotName(round.lastSlot)}。`
    : `下一槽位为${slotName(round.slot)}。${reasonName ? `上一槽位${reasonName}。` : ''}`);
  get('bag-round-output').textContent = JSON.stringify(state, null, 2);
  get('bag-round-result').hidden = false;
}

function renderBagPlan(plan) {
  const scope = { all: '全部', freeOnly: '仅免费', fansClubOnly: '仅粉丝团' }[plan.scope];
  const strategy = { freeFirst: '免费优先', paidFirst: '付费优先', ratio: '按比例', pattern: '按序列' }[plan.mix.strategy];
  const pattern = plan.mix.pattern.map(slot => slot === 'free' ? '免费' : '付费');
  const values = get('bag-plan-values');
  const amount = value => value === null ? '超出范围' : value;
  const rows = [
    ['范围', scope], ['策略', strategy], ['配置槽位', pattern.join(' → ')], ['基础权重（免费 : 付费）', `${amount(plan.mix.free)} : ${amount(plan.mix.paid)}`],
  ];
  for (const [label, budget] of [['单账号轮次时长（毫秒）', plan.time], ['单轮参与次数', plan.count]]) {
    if (budget === undefined) continue;
    rows.push([label, budget === null ? '未启用' : `免费 ${amount(budget.free)} / 付费 ${amount(budget.paid)}`]);
  }
  for (const [label, text] of rows) {
    const term = document.createElement('dt');
    const value = document.createElement('dd');
    term.textContent = label;
    value.textContent = text;
    values.append(term, value);
  }
  get('bag-plan-result').hidden = false;
}

function recordButton(label, handler, className) {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = label;
  if (className) button.className = className;
  button.addEventListener('click', () => handler(button));
  return button;
}

function setTestBagStatus(text) {
  const status = get('test-bag-status');
  if (status.textContent !== text) status.textContent = text;
}

const testRedBagLabels = {
  common_diamond: '普通钻石红包', heart_diamond: '送小心心钻石红包', like_diamond: '点赞钻石红包',
  common_gift: '普通礼物红包', popular_gift: '送人气票礼物红包', fansclub_gift: '送灯牌团粉礼物红包',
};

const templateRedBagTypes = {
  diamond: ['common_diamond', 'heart_diamond', 'like_diamond'],
  gift: ['common_gift', 'popular_gift', 'fansclub_gift'],
  all: Object.keys(testRedBagLabels),
};
const templateRedChoices = new Map();
const redTimeSwitch = 'redBagRemainTimeSeconds';
const redTimeBounds = ['redBagRemainMinTimeSeconds', 'redBagRemainMaxTimeSeconds'];
const lotteryTimeSwitch = 'smallRemainTimeSeconds';
const lotteryTimeBounds = ['smallRemainMinTimeSeconds', 'smallRemainMaxTimeSeconds'];
const redFilterDefaults = {
  redBagSingleAverageFilter: { enabled: true, value: 5, max: null },
  redBagTotalDiamonds: { enabled: true, value: 80, max: null },
  redBagCopiesCount: { enabled: false, value: 1 },
  redBagGrabFirst: { enabled: true, value: 90, label: '领取前复核面板剩余时间' },
  [redTimeSwitch]: { enabled: true, value: 90 },
  [redTimeBounds[0]]: { enabled: true, value: 40 },
  [redTimeBounds[1]]: { enabled: true, value: 180 },
};
const redFilterInputs = [
  ['template-red-average-enabled', 'redBagSingleAverageFilter', 'enabled'],
  ['template-red-average-min', 'redBagSingleAverageFilter', 'value'],
  ['template-red-average-max', 'redBagSingleAverageFilter', 'max'],
  ['template-red-total-enabled', 'redBagTotalDiamonds', 'enabled'],
  ['template-red-total-min', 'redBagTotalDiamonds', 'value'],
  ['template-red-total-max', 'redBagTotalDiamonds', 'max'],
  ['template-red-copies-enabled', 'redBagCopiesCount', 'enabled'],
  ['template-red-copies-min', 'redBagCopiesCount', 'value'],
  ['template-red-time-enabled', redTimeSwitch, 'enabled'],
  ['template-red-time-min', redTimeBounds[0], 'value'],
  ['template-red-time-max', redTimeBounds[1], 'value'],
  ['template-red-panel-time-enabled', 'redBagGrabFirst', 'enabled'],
  ['template-red-panel-time-max', 'redBagGrabFirst', 'value'],
];
const roundBudgetDefaults = {
  cycleSingleAccountDuration: { enabled: true, free: 30, paid: 30, label: '本轮运行时长' },
  cycleParticipationCount: { enabled: true, free: 25, paid: 25, label: '本轮参与次数' },
  cycleSingleAccountDurationRest: { enabled: true, value: 1, label: '本轮运行后休息' },
  cycleParticipationCountRest: { enabled: true, value: 1, label: '本轮参与达到次数后休息' },
};
const lotteryBudgetDefaults = {
  [lotteryTimeSwitch]: { enabled: true, value: 90, label: '福袋剩余时间范围是否开启' },
  [lotteryTimeBounds[0]]: { enabled: true, value: 70, label: '福袋选择直播间最短时间' },
  [lotteryTimeBounds[1]]: { enabled: true, value: 120, label: '福袋选择直播间最长时间' },
  smallLimitOnlineTotal: { enabled: false, value: 9999, label: '福袋限制在线人数' },
  smallMiniMumPackageSize: { enabled: false, value: 2, label: '过滤包数' },
  hitRate: { enabled: true, value: 0.1, label: '初筛概率' },
  secondInspect: { enabled: true, free: 0.05, paid: 0.05, label: '二次概率筛选' },
  spendDiamondLimit: { enabled: true, value: 30, label: '福袋限制单号总消耗上限' },
  cycleLargeSpendDiamondLimit: { enabled: true, value: 5, label: '福袋限制每轮消耗上限' },
};
const beforeJoinDefaults = {
  beforeJoinWait: { enabled: false, label: '参与前等待' },
  beforeJoinWaitMinSeconds: { value: 5, label: '最短等待秒数' },
  beforeJoinWaitMaxSeconds: { value: 10, label: '最长等待秒数' },
};
const preciseJoinDefaults = {
  preciseSecondJoin: { enabled: true, value: 12, label: '卡秒参与' },
  preciseMinSecondJoin: { enabled: true, value: 8, label: '最短剩余秒数' },
  preciseMaxSecondJoin: { enabled: true, value: 12, label: '最长剩余秒数' },
};
const afterDrawDefaults = {
  afterDrawWaitDuration: { enabled: true, value: 10, label: '开奖后等待' },
  afterDrawWaitMinDuration: { enabled: true, value: 10, label: '开奖后最短等待' },
  afterDrawWaitMaxDuration: { enabled: true, value: 20, label: '开奖后最长等待' },
};
const afterDrawLegacyBounds = { afterDrawWaitMinDuration: 5, afterDrawWaitMaxDuration: 10 };
const activityTimingInputs = [
  ['template-before-join-enabled', 'beforeJoinWait', 'enabled'],
  ['template-before-join-min', 'beforeJoinWaitMinSeconds', 'value'],
  ['template-before-join-max', 'beforeJoinWaitMaxSeconds', 'value'],
  ['template-precise-join-enabled', 'preciseSecondJoin', 'enabled'],
  ['template-precise-join-min', 'preciseMinSecondJoin', 'value'],
  ['template-precise-join-max', 'preciseMaxSecondJoin', 'value'],
  ['template-after-draw-enabled', 'afterDrawWaitDuration', 'enabled'],
  ['template-after-draw-min', 'afterDrawWaitMinDuration', 'value'],
  ['template-after-draw-max', 'afterDrawWaitMaxDuration', 'value'],
];
const timingFieldSwitches = {
  beforeJoinWaitMinSeconds: 'beforeJoinWait',
  beforeJoinWaitMaxSeconds: 'beforeJoinWait',
  preciseMinSecondJoin: 'preciseSecondJoin',
  preciseMaxSecondJoin: 'preciseSecondJoin',
  afterDrawWaitMinDuration: 'afterDrawWaitDuration',
  afterDrawWaitMaxDuration: 'afterDrawWaitDuration',
};
const lotteryTemplateDefaults = {
  lotteryBagScope: { value: 'all', label: '福袋类型' },
  bagMixStrategy: { value: 'freeFirst', label: '交替方式' },
  bagMixPattern: { value: 'FFFP', label: '自定义节奏' },
  ...roundBudgetDefaults,
  ...lotteryBudgetDefaults,
  ...beforeJoinDefaults,
  ...preciseJoinDefaults,
  ...afterDrawDefaults,
};
const lotteryProbabilityFields = new Set(['hitRate', 'secondInspect']);
const lotteryFilterInputs = [
  ['template-lottery-remain-enabled', lotteryTimeSwitch, 'enabled'],
  ['template-lottery-remain-min', lotteryTimeBounds[0], 'value'],
  ['template-lottery-remain-max', lotteryTimeBounds[1], 'value'],
  ['template-lottery-online-enabled', 'smallLimitOnlineTotal', 'enabled'],
  ['template-lottery-online-max', 'smallLimitOnlineTotal', 'value'],
  ['template-lottery-lucky-enabled', 'smallMiniMumPackageSize', 'enabled'],
  ['template-lottery-lucky-min', 'smallMiniMumPackageSize', 'value'],
  ['template-lottery-hit-enabled', 'hitRate', 'enabled'],
  ['template-lottery-hit-min', 'hitRate', 'value'],
  ['template-lottery-second-inspect-enabled', 'secondInspect', 'enabled'],
  ['template-lottery-second-inspect-free', 'secondInspect', 'free'],
  ['template-lottery-second-inspect-paid', 'secondInspect', 'paid'],
  ['template-lottery-spend-total-enabled', 'spendDiamondLimit', 'enabled'],
  ['template-lottery-spend-total', 'spendDiamondLimit', 'value'],
  ['template-lottery-spend-cycle-enabled', 'cycleLargeSpendDiamondLimit', 'enabled'],
  ['template-lottery-spend-cycle', 'cycleLargeSpendDiamondLimit', 'value'],
];
const roundFilterInputs = [
  ['template-lottery-duration-enabled', 'cycleSingleAccountDuration', 'enabled'],
  ['template-lottery-duration-free', 'cycleSingleAccountDuration', 'free'],
  ['template-lottery-duration-paid', 'cycleSingleAccountDuration', 'paid'],
  ['template-lottery-count-enabled', 'cycleParticipationCount', 'enabled'],
  ['template-lottery-count-free', 'cycleParticipationCount', 'free'],
  ['template-lottery-count-paid', 'cycleParticipationCount', 'paid'],
  ['template-duration-rest-enabled', 'cycleSingleAccountDurationRest', 'enabled'],
  ['template-duration-rest', 'cycleSingleAccountDurationRest', 'value'],
  ['template-participation-rest-enabled', 'cycleParticipationCountRest', 'enabled'],
  ['template-participation-rest', 'cycleParticipationCountRest', 'value'],
];
const lotteryChoiceInputs = [
  ['template-lottery-scope', 'lotteryBagScope'],
  ['template-lottery-strategy', 'bagMixStrategy'],
  ['template-lottery-pattern', 'bagMixPattern'],
];
const outcomeFilterDefaults = {
  singleAccountDuration: { enabled: true, value: 999, label: '账号总运行时长' },
  participationCount: { enabled: true, value: 999, label: '账号总参与次数' },
  winStop: { enabled: false, value: 999, label: '账号总中奖' },
  cycleWinStop: { enabled: false, value: 1, label: '本轮中奖次数' },
  cycleNoWinCount: { enabled: false, value: 1, label: '本轮连续参与不中奖' },
  cycleWinStopRest: { enabled: true, value: 1, label: '达到中奖次数后休息' },
  cycleNoWinCountRest: { enabled: true, value: 1, label: '达到未中奖次数后休息' },
  cycleCount: { enabled: true, value: 999, label: '循环执行' },
  cycleRestType: { enabled: true, value: 2, label: '本轮休息类型' },
  cycleRestTaskTemplateId: { enabled: true, value: '', label: '休息任务模板' },
};
const outcomeFilterInputs = [
  ['template-account-time-enabled', 'singleAccountDuration', 'enabled'],
  ['template-account-time', 'singleAccountDuration', 'value'],
  ['template-account-count-enabled', 'participationCount', 'enabled'],
  ['template-account-count', 'participationCount', 'value'],
  ['template-account-wins-enabled', 'winStop', 'enabled'],
  ['template-account-wins', 'winStop', 'value'],
  ['template-win-limit-enabled', 'cycleWinStop', 'enabled'],
  ['template-win-limit', 'cycleWinStop', 'value'],
  ['template-no-win-limit-enabled', 'cycleNoWinCount', 'enabled'],
  ['template-no-win-limit', 'cycleNoWinCount', 'value'],
  ['template-win-rest-enabled', 'cycleWinStopRest', 'enabled'],
  ['template-win-rest', 'cycleWinStopRest', 'value'],
  ['template-no-win-rest-enabled', 'cycleNoWinCountRest', 'enabled'],
  ['template-no-win-rest', 'cycleNoWinCountRest', 'value'],
  ['template-cycle-count-enabled', 'cycleCount', 'enabled'],
  ['template-cycle-count', 'cycleCount', 'value'],
];
const templateFilterDefaults = {
  ...redFilterDefaults, ...lotteryBudgetDefaults, ...roundBudgetDefaults, ...outcomeFilterDefaults,
  ...beforeJoinDefaults, ...preciseJoinDefaults, ...afterDrawDefaults,
};

function addMissingTemplateFields(config, defaults) {
  for (const [key, field] of Object.entries(defaults)) if (config[key] === undefined) config[key] = { ...field };
}

function templateObject(value) {
  return value && typeof value === 'object' && !Array.isArray(value) ? value : null;
}

function readStructuredTemplate() {
  try { return templateObject(JSON.parse(get('template-payload').value)); }
  catch { return null; }
}

function selectedRedBagSubtypes(config) {
  const types = templateChoiceValue(config.redBagSubTypes);
  return Array.isArray(types)
    ? [...new Set(types.filter(type => typeof type === 'string' && Object.hasOwn(testRedBagLabels, type)))]
    : [];
}

function templateRedRange(config, types = selectedRedBagSubtypes(config)) {
  const value = templateChoiceValue(config.redBagRange);
  if (typeof value === 'string' && Object.hasOwn(templateRedBagTypes, value) &&
      types.every(type => templateRedBagTypes[value].includes(type))) return value;
  if (!types.some(type => templateRedBagTypes.gift.includes(type))) return 'diamond';
  return types.some(type => templateRedBagTypes.diamond.includes(type)) ? 'all' : 'gift';
}

function displayOptionalTemplateNumber(raw) {
  if (raw == null || raw === '') return '';
  try {
    const value = Number(raw);
    return Number.isFinite(value) ? String(value) : '';
  } catch { return ''; }
}

function syncTemplateFilterInputs(config, inputs) {
  const master = templateObject(config[redTimeSwitch]);
  const timeEnabled = Boolean(master?.enabled);
  const isRed = config.taskType?.value === 'redBag';
  for (const [id, key, member] of inputs) {
    const input = get(id);
    const saved = templateObject(config[key]);
    const isRoundBudget = key === 'cycleSingleAccountDuration' || key === 'cycleParticipationCount';
    const isLotteryTimeBound = lotteryTimeBounds.includes(key);
    const isRedTimeBound = redTimeBounds.includes(key);
    const timingSwitch = timingFieldSwitches[key];
    const enabled = timingSwitch ? Boolean(config[timingSwitch]?.enabled)
      : isLotteryTimeBound ? Boolean(config[lotteryTimeSwitch]?.enabled)
      : key === redTimeSwitch || isRedTimeBound ? timeEnabled
      : isRoundBudget && !isRed ? saved?.enabled === true : Boolean(saved?.enabled);
    input.disabled = (member !== 'enabled' && !enabled) || (isRed && member === 'paid');
    if (member === 'enabled') input.checked = enabled;
    else {
      const stored = (saved ?? templateFilterDefaults[key])[member];
      const legacyBound = afterDrawLegacyBounds[key];
      const raw = legacyBound !== undefined && config.afterDrawWaitDuration && !(Number(saved?.[member]) > 0)
        ? legacyBound : stored;
      const value = key === 'secondInspect' && !(Number(raw) > 0) ? saved?.value ?? raw : raw;
      const text = displayOptionalTemplateNumber(value);
      if (text === '' || !lotteryProbabilityFields.has(key)) {
        input.value = text;
      } else {
        const [digits, exponent = '0'] = text.split('e');
        input.value = String(Math.round(Number(`${digits}e${Number(exponent) + 2}`)));
      }
    }
  }
}

function templateChoiceValue(value) {
  const box = templateObject(value);
  return box ? box.value : value;
}

function templateRoomAccountLimit(value) {
  const number = Number(displayOptionalTemplateNumber(templateChoiceValue(value)));
  return Math.max(1, Math.min(20, Math.round(number)));
}

function syncLotteryTemplate(config) {
  const scope = templateChoiceValue(config.lotteryBagScope);
  const strategy = templateChoiceValue(config.bagMixStrategy);
  const pattern = templateChoiceValue(config.bagMixPattern);
  const selectedStrategy = ['paidFirst', 'ratio', 'pattern'].includes(strategy) ? strategy : 'freeFirst';
  get('template-lottery-scope').value = ['freeOnly', 'fansClubOnly'].includes(scope) ? scope : 'all';
  get('template-lottery-strategy').value = selectedStrategy;
  get('template-lottery-pattern-fields').hidden = selectedStrategy !== 'pattern';
  get('template-lottery-pattern').value = Array.isArray(pattern)
    ? pattern.filter(item => typeof item === 'string').join(', ')
    : typeof pattern === 'string' ? pattern : lotteryTemplateDefaults.bagMixPattern.value;
  syncTemplateFilterInputs(config, lotteryFilterInputs);
}

function syncRestTemplate(config) {
  const mode = get('template-rest-type');
  mode.value = Number(config.cycleRestType?.value) === 3 ? '3' : '2';
  const select = get('template-rest-template');
  const shown = mode.value === '3';
  get('template-rest-choice').hidden = !shown;
  select.disabled = !shown;
  if (!shown) return;
  const makeOption = (value, title) => {
    const option = document.createElement('option');
    option.value = value;
    option.textContent = title;
    return option;
  };
  const selected = String(config.cycleRestTaskTemplateId?.value ?? '');
  const optionValue = template => template.reference ?? String(template.id);
  const match = availableTemplates.find(template => optionValue(template) === selected || template.aliases?.includes(selected))
    ?? availableTemplates.find(template => String(template.id) === selected);
  const options = availableTemplates.map(template => makeOption(optionValue(template), template.name));
  if (selected && !match) options.push(makeOption(selected, '模板不可用'));
  select.replaceChildren(makeOption('', '未选择'), ...options);
  select.value = match ? optionValue(match) : selected;
}

function templateValueChanged() {
  clearBagPlan();
  const config = readStructuredTemplate();
  const kind = get('template-kind');
  const savedType = config?.taskType?.value;
  kind.disabled = !config;
  kind.value = savedType === 'redBag' ? 'redBag' : savedType == null || savedType === 'lottery' ? 'lottery' : '';
  get('template-red-fields').hidden = kind.value !== 'redBag';
  const showsLottery = Boolean(config) && kind.value === 'lottery';
  const showsOutcomeFilters = showsLottery || kind.value === 'redBag';
  const roomAccountLimit = get('template-room-account-limit');
  get('template-room-account-limit-field').hidden = !showsOutcomeFilters;
  roomAccountLimit.disabled = !showsOutcomeFilters;
  roomAccountLimit.value = String(templateRoomAccountLimit(config?.maxAccountsPerRoom));
  const roomSelection = get('template-room-selection');
  get('template-room-selection-field').hidden = !showsOutcomeFilters;
  roomSelection.disabled = !showsOutcomeFilters;
  roomSelection.value = config?.selectLiveRoom?.value === 2 ? '2' : '1';
  get('template-lottery-fields').hidden = !showsLottery;
  get('template-activity-timing').hidden = !showsOutcomeFilters;
  get('template-activity-timing').disabled = !showsOutcomeFilters;
  get('template-precise-join-fields').hidden = !showsLottery;
  get('template-round-fields').hidden = !showsOutcomeFilters;
  for (const id of ['template-outcome-filters', 'template-account-limits']) {
    get(id).hidden = !showsOutcomeFilters;
    get(id).disabled = !showsOutcomeFilters;
  }
  for (const id of ['template-lottery-match', 'template-lottery-spend']) get(id).disabled = !showsLottery;
  for (const id of ['template-red-average', 'template-red-total', 'template-red-time']) get(id).disabled = kind.value !== 'redBag';
  get('preview-bag-plan').hidden = !showsLottery;
  if (!config) get('template-json').open = true;
  if (showsOutcomeFilters) {
    get('template-round-duration-label').textContent = showsLottery ? '免费（分钟）' : '运行时长（分钟）';
    get('template-round-count-label').textContent = showsLottery ? '免费次数' : '参与次数';
    get('template-round-duration-paid').hidden = !showsLottery;
    get('template-round-count-paid').hidden = !showsLottery;
    syncTemplateFilterInputs(config, roundFilterInputs);
    syncTemplateFilterInputs(config, activityTimingInputs);
    syncTemplateFilterInputs(config, outcomeFilterInputs);
    syncRestTemplate(config);
  }
  if (showsLottery) syncLotteryTemplate(config);
  if (kind.value !== 'redBag') return;
  const savedTypes = selectedRedBagSubtypes(config);
  const range = templateRedRange(config, savedTypes);
  const allowed = templateRedBagTypes[range];
  const selected = savedTypes.length ? savedTypes : allowed;
  get('template-red-range').value = range;
  for (const [type, { checkbox, label }] of templateRedChoices) {
    label.hidden = !allowed.includes(type);
    checkbox.checked = selected.includes(type);
  }
  syncTemplateFilterInputs(config, redFilterInputs);
}

function setTemplateField(config, key, value) {
  config[key] = { ...templateObject(config[key]), value };
}

function updateStructuredTemplate(update) {
  const config = readStructuredTemplate();
  if (!config) return;
  update(config);
  get('template-payload').value = JSON.stringify(config, null, 2);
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

for (const [type, title] of Object.entries(testRedBagLabels)) {
  const checkbox = document.createElement('input');
  const label = document.createElement('label');
  checkbox.type = 'checkbox';
  label.className = 'checkbox-row';
  label.append(checkbox, title);
  get('template-red-subtypes').append(label);
  templateRedChoices.set(type, { checkbox, label });
  checkbox.addEventListener('change', () => updateStructuredTemplate(config => {
    const list = selectedRedBagSubtypes(config);
    const range = templateRedRange(config, list);
    const types = list.length ? list : templateRedBagTypes[range];
    const next = checkbox.checked ? [...new Set([...types, type])] : types.filter(item => item !== type);
    setTemplateField(config, 'redBagSubTypes', next);
  }));
}

function canSyncTemporaryTemplate(task) {
  const cycle = task?.progress.cycle;
  return task?.status === 'running' && Boolean(cycle?.filling && task.progress.fill && new Date(cycle.resumeAt).getTime() > Date.now());
}

function syncTestBagTemplateChoices(task, selected) {
  const select = get('test-bag-sync-template');
  const target = get('test-bag-sync-target');
  const restAvailable = canSyncTemporaryTemplate(task);
  get('test-bag-sync-target-label').hidden = !restAvailable;
  if (!restAvailable || target.value !== 'rest') target.value = 'main';
  const currentID = target.value === 'rest' ? task.progress.fill.templateId : task?.templateId;
  const choices = populateBagSyncTemplates(select, selected, currentID);
  get('test-bag-sync').hidden = task?.status !== 'running' || choices === 0;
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
  const running = testBagTask?.status === 'running';
  const select = get('test-bag-start-template');
  select.disabled = running || !select.value || Boolean(roomAssignment?.opening);
  const start = get('start-test-bag');
  start.hidden = running;
  start.disabled = !select.value;
  updateTaskAccountControls();
}

function selectedTaskAccounts() {
  return [...get('task-account-groups').querySelectorAll('input[name="task-account-window"]:checked')];
}

function selectedTaskAccount() {
  const [first, second] = selectedTaskAccounts();
  return second ? undefined : first;
}

function selectedLiveTaskIsRedBag() {
  const template = availableTemplates.find(entry => String(entry.id) === get('test-bag-start-template').value);
  return template?.payload.taskType?.value === 'redBag';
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
  get('task-account-open').disabled = selected.length === 0 || locked;
  get('task-account-close').disabled = selected.length === 0 || locked;
  get('task-account-wallet').disabled = selected.length === 0 || locked;
  get('task-account-backpack').disabled = selected.length === 0 || locked;
  get('remove-task-windows').disabled = selected.length === 0 || locked;
  get('start-backpack-room-probe').disabled = selected.length === 0 || locked;
  for (const group of get('task-account-groups').querySelectorAll('.task-account-group')) {
    const selectGroup = group.querySelector('input[name="task-account-group"]');
    const windows = [...group.querySelectorAll('input[name="task-account-window"]')];
    const checked = windows.filter(input => input.checked).length;
    selectGroup.checked = checked === windows.length;
    selectGroup.indeterminate = checked > 0 && checked < windows.length;
    selectGroup.disabled = locked;
    for (const input of windows) input.disabled = locked;
  }
  const assign = get('assign-room');
  assign.textContent = roomAssignment && !opening ? '停止等待分房' : '分配直播间';
  assign.disabled = live || opening || (!roomAssignment && (busy || !account || !template));
  const start = get('start-live-lottery');
  const bound = selected.some(input => input.dataset.templateId);
  start.textContent = bound ? '按窗口模板启动' : selectedLiveTaskIsRedBag() ? '启动红包' : '启动福袋';
  start.disabled = live || locked || selected.length === 0 || (!bound && !template);
  get('bind-window-template').disabled = locked || selected.length === 0 || !template;
  const stopSelected = get('stop-selected-live-lottery');
  stopSelected.hidden = !live || !liveLotteryTask?.batchId;
  stopSelected.disabled = locked || selectedLiveTasks(selected).length === 0;
  updateLiveTemplateSync();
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

function selectedLiveTemplateTasks() {
  return selectedLiveTasks().filter(task => task.progress);
}

function updateLiveTemplateSync() {
  const form = get('live-template-sync');
  const target = get('live-template-sync-target');
  const choice = get('live-template-sync-choice');
  const tasks = selectedLiveTemplateTasks();
  const hasRest = tasks.some(task => task.progress.fill);
  if (!hasRest) target.value = 'main';
  target.options[1].disabled = !hasRest;
  form.hidden = !liveLotteryMembers(liveLotteryTask).some(task => task.progress && liveLotteryMemberActive(task));
  const choices = availableTemplates.filter(template => templateObject(template.payload));
  const previous = choice.value;
  const values = choices.map(template => String(template.id));
  if (choice.options.length !== choices.length || choices.some((template, index) =>
    choice.options[index].value !== values[index] || choice.options[index].textContent !== template.name)) {
    choice.replaceChildren(...choices.map(template => new Option(template.name, String(template.id))));
    if (values.includes(previous)) choice.value = previous;
  }
  get('live-template-sync-submit').disabled = busy || !choice.value || tasks.length === 0;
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
  const stop = get('stop-live-lottery');
  stop.hidden = !liveLotteryActive();
  const members = liveLotteryMembers(task);
  const activity = members[0]?.taskType === 'redBag' ? '红包' : '福袋';
  const mixed = members.some(member => member.taskType !== members[0].taskType);
  stop.textContent = task?.batchId && Array.isArray(task.tasks) ? `停止整批${mixed ? '任务' : activity}` : `停止${activity}`;
  const batch = members.length > 1;
  const running = members.filter(liveLotteryMemberActive).length;
  const status = batch ? `${members.length} 个账号窗口，${running} 个执行中。` : describeLiveLotteryTask(members[0]);
  const details = get('live-lottery-members');
  details.hidden = !batch;
  details.replaceChildren(...(batch ? members.map(member => {
    const item = document.createElement('li');
    item.textContent = `${member.windowName || `窗口 ${member.windowId}`} · ${describeLiveLotteryTask(member)}`;
    return item;
  }) : []));
  if (get('live-lottery-status').textContent !== status) {
    message('live-lottery-status', status, members.some(member => ['failed', 'unconfirmed'].includes(member.status)));
  }
  updateTaskAccountControls();
}

async function refreshLiveLotteryTask() {
  clearTimeout(liveLotteryPoll);
  const generation = ++liveLotteryGeneration;
  try {
    const response = viewedLiveSchedule
      ? await window.mygo.call('Workspace.LiveScheduledTaskStatus', viewedLiveSchedule)
      : await window.mygo.call('Workspace.LiveLotteryRunStatus');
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
  const selected = new Set(selectedTaskAccounts().map(input => input.value));
  taskAccountCatalog = catalog.filter(group => group.windows.length > 0);
  get('task-account-groups').replaceChildren(...taskAccountCatalog.map(group => {
    const section = document.createElement('section');
    section.className = 'task-account-group';
    const heading = document.createElement('h4');
    heading.id = `task-account-group-${group.id}`;
    section.setAttribute('aria-labelledby', heading.id);
    const groupLabel = document.createElement('label');
    groupLabel.className = 'checkbox-row';
    const selectGroup = document.createElement('input');
    selectGroup.type = 'checkbox';
    selectGroup.name = 'task-account-group';
    groupLabel.append(selectGroup, group.name);
    heading.append(groupLabel);
    section.append(heading);
    for (const windowRecord of group.windows) {
      const label = document.createElement('label');
      label.className = 'checkbox-row task-account-window';
      const input = document.createElement('input');
      input.type = 'checkbox';
      input.name = 'task-account-window';
      input.value = String(windowRecord.id);
      input.checked = selected.has(input.value);
      input.dataset.windowName = windowRecord.name;
      if (windowRecord.templateId) input.dataset.templateId = String(windowRecord.templateId);
      const name = windowRecord.templateName ? `${windowRecord.name} · ${windowRecord.templateName}` : windowRecord.name;
      label.append(input, name);
      section.append(label);
    }
    return section;
  }));
  if (!selectedTaskAccount()) clearRoomAssignmentStatus();
  updateTaskAccountControls();
}

async function refreshTaskAccounts() {
  const generation = ++taskAccountGeneration;
  try {
    const catalog = await invoke('listBrowserGroups');
    if (generation !== taskAccountGeneration || !authenticated || get('task-board').hidden) return;
    renderTaskAccounts(catalog);
    message('task-account-status', taskAccountCatalog.length ? '' : '请先添加账号窗口。');
  } catch (error) {
    if (generation === taskAccountGeneration && authenticated && !get('task-board').hidden) {
      message('task-account-status', error.message, true);
    }
  }
}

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

async function startTestBag(templateId) {
  const task = await invoke('startTestBagTask', { mode: 'localTest', templateId });
  get('test-bag-start-template').value = String(templateId);
  openView('task-board');
  showTestBagTask(task);
  get('task-board-title').focus();
  message('workspace-message', '本地测试任务已启动。');
}

function showTestBagTask(task) {
  clearTimeout(testBagPoll);
  const generation = ++testBagGeneration;
  const changedCycle = testBagTask?.progress.cycle?.completed !== task?.progress.cycle?.completed;
  if (testBagTask?.id !== task?.id || changedCycle) get('test-bag-sync-target').value = 'main';
  if (testBagTask?.id !== task?.id || testBagTask?.status !== task?.status || testBagTask?.templateId !== task?.templateId || changedCycle ||
      get('test-bag-sync-target-label').hidden === canSyncTemporaryTemplate(task)) {
    syncTestBagTemplateChoices(task);
  }
  testBagTask = task;
  updateTestBagStartControls();
  const running = task?.status === 'running';
  get('stop-test-bag').hidden = !running;
  if (running && get('test-bag-drawer')) get('test-bag-drawer').open = true;
  const rows = get('test-bag-results');
  rows.replaceChildren();
  if (!task) {
    setTestBagStatus('当前没有测试任务。');
    return;
  }
  const states = { running: '运行中', completed: '已完成', stopped: '已停止' };
  const reasons = {
    fixtureComplete: '测试活动已处理完', noMatchingActivities: '模板内没有可测试的红包子类型',
    duration: '达到时长限制', participation: '达到参与次数限制', totalSpend: '达到总钻石上限', cycleSpend: '达到单轮钻石上限',
    winCount: '达到本轮中奖次数', noWinCount: '达到本轮连续未中奖次数', cycleCount: '已达到总循环轮数', scheduleEnded: '定时时段已结束',
    accountParticipation: '已达到总参与次数', accountDuration: '已达到总运行时间', accountWins: '已达到总中奖次数',
  };
  const stages = {
    discovered: running ? '已发现' : '已发现，未参与', joined: running ? '已登记参与' : '已登记，开奖未确认',
    won: '已中奖', lost: '未中奖', skipped: '已跳过',
  };
  const { activities, joined, reason, kind, cycle, fill } = task.progress;
  const kindName = kind === 'redBag' ? '红包' : '福袋';
  const prior = task.progress.archive?.progress;
  const priorFill = fill?.archive?.progress;
  const drawn = activities.filter(activity => activity.stage === 'won' || activity.stage === 'lost').length;
  const wins = activities.filter(activity => activity.stage === 'won').length;
  const detail = reasons[reason] ? `，${reasons[reason]}` : '';
  const resumeAt = new Date(cycle?.resumeAt);
  const resting = running && resumeAt.getTime() > Date.now();
  const state = resting && cycle?.filling && fill ? `休息中，执行临时任务「${fill.templateName}」` : resting ? '休息中' : states[task.status];
  const match = resting ? (cycle?.filling ? fill : null) : task.progress;
  const matchMessage = running && match?.matchStatus === 'no_match' ? '暂无符合条件的候选，等待匹配。' : '';
  const rounds = cycle ? `已完成 ${cycle.completed} 轮。` : '';
  const resume = resting ? `预计 ${resumeAt.toLocaleTimeString('zh-CN')} 继续。` : '';
  const fillSummary = fill ? `临时任务已登记 ${fill.joined} 次。` : '';
  const relatedFill = [fill, priorFill].find(item => item && (item.kind ?? 'lottery') === (kind ?? 'lottery'));
  const fillWins = relatedFill?.activities.filter(activity => activity.stage === 'won').length ?? 0;
  const accountSummary = relatedFill ? `账号合计登记 ${joined + relatedFill.joined} 次，中奖 ${wins + fillWins} 次。` : '';
  const scope = fill ? '主任务' : '';
  setTestBagStatus(`「${task.templateName}」${kindName}任务${state}${detail}。${rounds}${resume}${matchMessage}${scope}已发现 ${activities.length} 个，已登记 ${joined} 次，已开奖 ${drawn} 次，中奖 ${wins} 次。${fillSummary}${accountSummary}`);
  const activityGroups = [[task.progress, ''], [prior, ''], [fill, '临时任务'], [priorFill, '临时任务']];
  for (const [activity, source, activityKind] of activityGroups.flatMap(([run, source]) =>
    (run?.activities ?? []).map(activity => [activity, source, run.kind]))) {
    const row = document.createElement('li');
    const title = document.createElement('strong');
    const details = document.createElement('small');
    const category = testRedBagLabels[activity.subtype];
    const price = activity.slot === 'paid' ? '付费' : '免费';
    const type = prior || priorFill ? (activityKind === 'redBag' ? '红包' : '福袋') : '';
    title.textContent = [source, type, activity.room, category, price, stages[activity.stage]].filter(Boolean).join(' · ');
    details.className = 'muted';
    const average = Number.isFinite(activity.averageDiamond) ? `单份均值 ${activity.averageDiamond} 钻石` : '';
    const metrics = activity.redBagMetrics;
    const lottery = activity.lotteryMetrics;
    const facts = metrics ? [`${metrics.copies} 包`, `总价值 ${metrics.totalDiamonds}`, `剩余 ${metrics.remainingSeconds} 秒`]
      : lottery ? [`${lottery.luckyCount} 包`, `在线 ${lottery.onlineTotal} 人`, `初筛概率 ${lottery.hitRate}`, `剩余 ${lottery.remainingSeconds} 秒`] : [];
    const skip = {
      averageDiamondRange: '均值超出模板范围', copiesCount: '包数低于下限', totalDiamondsRange: '总价值超出模板范围', remainingTimeRange: '剩余时间超出模板范围',
      onlineTotal: '在线人数超过上限', luckyCount: '包数低于下限', hitRate: '初筛概率低于下限',
    }[activity.skipReason];
    details.textContent = [activity.id, average, ...facts, skip, activity.receipt && `回执 ${activity.receipt}`, activity.prize].filter(Boolean).join(' · ');
    row.append(title, details);
    rows.append(row);
  }
  if (running && authenticated) {
    const poll = async () => {
      try {
        const latest = await invoke('getTestBagTask', { taskId: task.id });
        if (generation === testBagGeneration) showTestBagTask(latest);
      } catch {
        if (generation !== testBagGeneration) return;
        setTestBagStatus('暂时无法刷新测试任务，将重新连接。');
        testBagPoll = setTimeout(poll, 2000);
      }
    };
    testBagPoll = setTimeout(poll, 650);
  }
}

async function loadTestBagTask() {
  const generation = testBagGeneration;
  try {
    const task = await invoke('getTestBagTask');
    if (generation === testBagGeneration) showTestBagTask(task);
  } catch (error) {
    if (generation === testBagGeneration) setTestBagStatus(error.message);
  }
}

async function loadBagBatchTargets() {
  const generation = ++bagBatchGeneration;
  const targets = await invoke('listTestTaskSyncTargets');
  if (!authenticated || generation !== bagBatchGeneration) return;
  const rows = get('test-bag-batch-targets');
  rows.replaceChildren(...targets.map(task => {
    const label = document.createElement('label');
    label.className = 'checkbox-row';
    const input = document.createElement('input');
    input.type = 'checkbox';
    input.value = String(task.id);
    if (task.restCycle != null) input.dataset.restCycle = String(task.restCycle);
    label.append(input, `${task.group ?? '手动任务'} · ${task.name} · ${task.restCycle != null ? '当前临时任务' : '主任务'}`);
    return label;
  }));
  if (!targets.length) {
    const empty = document.createElement('p');
    empty.className = 'muted';
    empty.textContent = '当前没有运行中的测试任务。';
    rows.append(empty);
  }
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

function renderTemplates(templates) {
  availableTemplates = templates;
  if (!templates.some(template => template.id === selectedTemplateId)) selectedTemplateId = undefined;
  syncTestBagStartChoices();
  syncTestBagTemplateChoices(testBagTask, get('test-bag-sync-template').value);
  const batchTemplate = get('test-bag-batch-template');
  populateBagSyncTemplates(batchTemplate, batchTemplate.value);
  const config = readStructuredTemplate();
  if (config && !get('template-outcome-filters').hidden) syncRestTemplate(config);
  const rows = templates.map(template => {
    const row = document.createElement('li');
    row.className = 'row';
    const description = document.createElement('div');
    const name = document.createElement('strong');
    name.textContent = template.name;
    const revision = document.createElement('small');
    revision.className = 'muted';
    revision.textContent = `版本 ${template.revision}`;
    description.append(name, revision);
    const controls = document.createElement('div');
    controls.className = 'actions';
    controls.append(
      recordButton('启动测试', button => run(button, 'workspace-message', () => startTestBag(template.id))),
      recordButton('编辑', () => {
        if (busy) return;
        editTemplate(template);
        get('template-name').focus();
      }),
      recordButton('复制', button => run(button, 'workspace-message', async () => {
        const cacheKey = templateCacheKey;
        const suffix = ' 副本';
        const name = Array.from(template.name).slice(0, 120 - suffix.length).join('') + suffix;
        const copied = await invoke('duplicateTemplate', { id: template.id, name });
        if (!authenticated || templateCacheKey !== cacheKey) return;
        updateTemplateList([copied, ...availableTemplates]);
        editTemplate(copied);
        const refreshed = await refreshTemplatesWithCache();
        if (!authenticated || templateCacheKey !== cacheKey) return;
        message('workspace-message', refreshed ? '模板副本已保存。' : '模板副本已保存，列表同步失败。');
      })),
      recordButton('删除', button => {
        if (templates.length === 1) {
          message('workspace-message', '至少需要保留一个任务模板。', true);
          return;
        }
        if (!window.confirm(`确定删除模板「${template.name}」？`)) return;
        void run(button, 'workspace-message', async () => {
          const cacheKey = templateCacheKey;
          await invoke('deleteTemplate', { id: template.id });
          if (!authenticated || templateCacheKey !== cacheKey) return;
          updateTemplateList(availableTemplates.filter(item => item.id !== template.id));
          const refreshed = await refreshTemplatesWithCache();
          if (!authenticated || templateCacheKey !== cacheKey) return;
          const replacement = availableTemplates[0];
          selectedTemplateId = replacement?.id;
          if (!editingTemplate) syncActiveTemplateCard();
          else if (replacement) editTemplate(replacement);
          else resetTemplate();
          message('workspace-message', refreshed ? '模板已删除。' : '模板已删除，列表同步失败。');
        });
      }, 'danger'),
    );
    row.append(description, controls);
    return row;
  });
  get('template-list').replaceChildren(...rows);
  get('template-empty').hidden = rows.length !== 0;
  if (get('template-sidebar-count')) get('template-sidebar-count').textContent = `${rows.length} 个模板`;
  syncActiveTemplateCard();
}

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
      unwrap(await window.mygo.call('Workspace.OpenAccountBrowser', windowRecord.id));
      message('workspace-message', '已打开该账号的 Playwright 浏览器。');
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

get('check-health').addEventListener('click', checkHealth);
const taskConcurrencyInput = get('live-task-concurrency');
const taskConcurrencySave = get('save-task-runtime');
let savedTaskConcurrency;
function updateTaskConcurrencySave() {
  taskConcurrencySave.disabled = taskConcurrencyInput.disabled || savedTaskConcurrency === undefined ||
    taskConcurrencyInput.valueAsNumber === savedTaskConcurrency;
}

async function readLiveTaskConcurrency() {
  taskConcurrencyInput.disabled = taskConcurrencySave.disabled = true;
  savedTaskConcurrency = undefined;
  try {
    const value = unwrap(await window.mygo.call('Workspace.LiveTaskConcurrency'));
    if (authenticated) taskConcurrencyInput.value = savedTaskConcurrency = value;
  } catch (error) {
    if (authenticated) message('workspace-message', error.message || '无法读取任务调度设置。', true);
  } finally {
    taskConcurrencyInput.disabled = false;
    updateTaskConcurrencySave();
  }
}

taskConcurrencyInput.addEventListener('input', updateTaskConcurrencySave);
get('task-runtime-form').addEventListener('submit', event => {
  event.preventDefault();
  if (taskConcurrencySave.disabled) return;
  void run(taskConcurrencySave, 'workspace-message', async () => {
    const value = taskConcurrencyInput.valueAsNumber;
    taskConcurrencyInput.disabled = true;
    try {
      taskConcurrencyInput.value = savedTaskConcurrency = unwrap(await window.mygo.call('Workspace.SetLiveTaskConcurrency', value));
      message('workspace-message', '任务调度设置已保存。');
    } finally {
      taskConcurrencyInput.disabled = false;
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
    void loadTestBagTask();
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
  const templateId = get('test-bag-start-template').value;
  if (!templateId || testBagTask?.status === 'running') return;
  void run(get('start-test-bag'), 'workspace-message', () => startTestBag(templateId));
});
get('task-account-groups').addEventListener('change', event => {
  if (event.target.name === 'task-account-group') {
    for (const input of event.target.closest('.task-account-group').querySelectorAll('input[name="task-account-window"]')) {
      input.checked = event.target.checked;
    }
  }
  clearRoomAssignmentStatus();
  updateTaskAccountControls();
});
get('test-bag-start-template').addEventListener('change', () => {
  clearRoomAssignmentStatus();
  updateTaskAccountControls();
});
get('refresh-task-accounts').addEventListener('click', () => { if (!busy) void refreshTaskAccounts(); });
get('remove-task-windows').addEventListener('click', event => {
  const windows = selectedTaskAccounts().map(input => Number(input.value));
  if (busy || windows.length === 0) return;
  void run(event.currentTarget, 'task-account-status', async () => {
    const { cleanupFailed } = unwrap(await window.mygo.call('Workspace.RemoveTaskWindows', windows));
    if (!authenticated || get('task-board').hidden) return;
    taskAccountGeneration++;
    const removed = new Set(windows);
    renderTaskAccounts(taskAccountCatalog.map(group => ({
      ...group,
      windows: group.windows.filter(account => !removed.has(account.id)),
    })));
    const outcome = cleanupFailed ? '，部分浏览器清理失败。' : '并停止任务。';
    message('task-account-status', `已移除 ${windows.length} 个窗口${outcome}`, cleanupFailed);
    await refreshLiveLotteryTask();
  });
});
get('manage-task-accounts').addEventListener('click', () => {
  views.find(button => button.dataset.view === 'browser-accounts').click();
});
get('stop-backpack-room-probe').addEventListener('click', () => {
  if (!backpackRoomProbe || backpackRoomProbe.stopping) return;
  backpackRoomProbe.stopping = true;
  get('stop-backpack-room-probe').disabled = true;
  message('backpack-room-probe-status', '已请求停止，等待当前窗口收尾…');
});
get('backpack-room-probe-form').addEventListener('submit', event => {
  event.preventDefault();
  const accounts = selectedTaskAccounts();
  if (accounts.length === 0 || busy) return;
  const button = get('start-backpack-room-probe');
  const stop = get('stop-backpack-room-probe');
  const status = 'backpack-room-probe-status';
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

for (const [id, method, label] of [
  ['task-account-wallet', 'Workspace.ReadAccountWallet', '钱包'],
  ['task-account-backpack', 'Workspace.ReadAccountBackpack', '钱包与背包'],
]) get(id).addEventListener('click', event => {
  const accounts = selectedTaskAccounts();
  if (accounts.length === 0 || busy) return;
  void run(event.currentTarget, 'task-account-status', async () => {
    updateTaskAccountControls();
    const results = get('task-wallet-results');
    results.replaceChildren();
    results.hidden = true;
    renderBackpackSummary([]);
    if (get('task-wallet-box')) get('task-wallet-box').hidden = true;
    const inventories = [];
    let confirmed = 0;
    for (const [index, account] of accounts.entries()) {
      message('task-account-status', `正在查询${label} ${index + 1}/${accounts.length}…`);
      const row = document.createElement('li');
      const name = account.dataset.windowName;
      try {
        const inventory = unwrap(await window.mygo.call(method, Number(account.value)));
        if (!authenticated) return;
        const heading = document.createElement('strong');
        heading.textContent = `${name} · ${inventory.diamonds} 钻`;
        row.append(heading);
        if (inventory.gifts) inventories.push({ accountId: account.value, gifts: inventory.gifts });
        if (inventory.gifts?.length === 0) {
          row.append(' · 暂未读到礼物');
        } else if (inventory.gifts) {
          const gifts = document.createElement('ul');
          for (const gift of inventory.gifts) {
            const item = document.createElement('li');
            const price = gift.diamondCount === undefined ? '' : ` · 单价 ${gift.diamondCount} 钻`;
            item.textContent = `${gift.name} × ${gift.count}${price}`;
            gifts.append(item);
          }
          row.append(gifts);
        }
        confirmed++;
      } catch (error) {
        if (!authenticated) return;
        row.textContent = `${name} · ${error.message}`;
      }
      results.append(row);
      results.hidden = false;
      if (get('task-wallet-box')) get('task-wallet-box').hidden = false;
    }
    renderBackpackSummary(inventories);
    const summary = id === 'task-account-wallet'
      ? `已确认 ${confirmed}/${accounts.length} 个钱包余额。`
      : `已完成 ${confirmed}/${accounts.length} 个账号的钱包与背包查询。`;
    message('task-account-status', summary, confirmed !== accounts.length);
  });
});
for (const [id, method, action, success] of [
  ['task-account-open', 'Workspace.OpenAccountBrowser', '打开', '已打开所选账号的 Playwright 浏览器。'],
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
get('live-room-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? get('live-room-form').querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    unwrap(await window.mygo.call('Workspace.OpenLiveRoom', get('live-room-address').value));
    message('workspace-message', '已在 Playwright 浏览器打开直播间。');
  });
});
get('start-lottery-collection').addEventListener('click', () => {
  const selected = get('lottery-collection-source').value;
  if (selected) void refreshLotteryCollection('StartWindowLotteryCollection', Number(selected));
  else void refreshLotteryCollection('StartLotteryCollection');
});
get('stop-lottery-collection').addEventListener('click', () => void refreshLotteryCollection('StopLotteryCollection'));
get('lottery-collection-thread-count').addEventListener('change', event => {
  const value = event.currentTarget.valueAsNumber;
  void refreshLotteryCollection('SetLotteryCollectionThreadCount', Number.isNaN(value) ? 1 : value);
});
get('lottery-collection-scope').addEventListener('change', event => {
  void refreshLotteryCollection('SetLotteryCollectionScope', event.currentTarget.value);
});
get('bind-window-template').addEventListener('click', () => {
  const windowIds = selectedTaskAccounts().map(input => Number(input.value));
  const templateId = Number(get('test-bag-start-template').value);
  if (windowIds.length === 0 || !templateId) return;
  void run(get('bind-window-template'), 'workspace-message', async () => {
    await invoke('bindWindowTaskTemplate', { windowIds, templateId });
    await refreshTaskAccounts();
    message('workspace-message', `已为 ${windowIds.length} 个窗口保存任务模板。`);
    const tasks = selectedLiveTemplateTasks().map(task => ({ id: task.id }));
    if (tasks.length > 0) await syncLiveTaskTemplates(templateId, tasks);
  });
});
get('start-live-lottery').addEventListener('click', () => {
  const checked = selectedTaskAccounts();
  const accounts = checked.map(input => Number(input.value));
  const bound = checked.some(input => input.dataset.templateId);
  const template = Number(get('test-bag-start-template').value);
  if (accounts.length === 0 || (!bound && !template) || liveLotteryActive()) return;
  const redBag = selectedLiveTaskIsRedBag();
  void run(get('start-live-lottery'), 'live-lottery-status', async () => {
    const collection = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
    const useAccountForCollection = ['idle', 'stopped', 'failed'].includes(collection?.status);
    if (useAccountForCollection) {
      if (!window.confirm('采集尚未运行。是否使用所选窗口所属分组中已登录的账号会话采集并启动任务？')) {
        message('live-lottery-status', '已取消启动。');
        return;
      }
    }
    clearRoomAssignmentStatus();
    message('live-template-sync-status', '');
    viewedLiveSchedule = undefined;
    const kind = bound ? 'bound' : redBag ? 'redBag' : 'lottery';
    const result = useAccountForCollection && accounts.length > 1
      ? await window.mygo.call('Workspace.StartLiveTasksUsingGroupCollection', accounts, template, kind)
      : useAccountForCollection
      ? await window.mygo.call('Workspace.StartLiveTaskUsingWindowCollection', accounts[0], template, kind)
      : bound
      ? await window.mygo.call('Workspace.StartBoundLiveTasks', accounts)
      : redBag
      ? await window.mygo.call('Workspace.StartLiveRedBagTask', accounts, template)
      : accounts.length === 1
      ? await window.mygo.call('Workspace.StartLiveLotteryTask', accounts[0], template)
      : await window.mygo.call('Workspace.StartLiveLotteryBatch', accounts, template);
    showLiveLotteryTask(unwrap(result));
    void refreshLiveLotteryTask();
  });
});
get('live-template-sync-target').addEventListener('change', updateLiveTemplateSync);
async function syncLiveTaskTemplates(templateId, tasks) {
  const result = await invoke('syncLiveTemplate', { templateId, tasks });
  const summary = [`已同步 ${result.updated.length} 个窗口。`];
  if (result.queued.length) summary.push(`${result.queued.length} 个窗口将在当前活动结算后同步。`);
  if (result.skipped.length) summary.push(`已跳过 ${result.skipped.length} 个窗口。`, ...new Set(result.skipped.map(skip => skip.message)));
  message('live-template-sync-status', summary.join(''), result.skipped.length > 0);
  await refreshLiveLotteryTask();
}
get('live-template-sync').addEventListener('submit', event => {
  event.preventDefault();
  const templateId = Number(get('live-template-sync-choice').value);
  const template = availableTemplates.find(entry => entry.id === templateId);
  if (!template) return;
  const temporary = get('live-template-sync-target').value === 'rest';
  const tasks = selectedLiveTemplateTasks().filter(task => !temporary || task.progress.fill)
    .map(task => temporary ? { id: task.id, restCycle: task.progress.rounds } : { id: task.id });
  if (tasks.length === 0) return;
  void run(get('live-template-sync-submit'), 'live-template-sync-status', () => syncLiveTaskTemplates(templateId, tasks));
});
get('stop-live-lottery').addEventListener('click', () => {
  const task = liveLotteryTask;
  if (!liveLotteryActive()) return;
  void run(get('stop-live-lottery'), 'live-lottery-status', () => task.batchId
    ? stopLiveTask('StopLiveLotteryBatch', task.batchId)
    : stopLiveTask('StopLiveLotteryTask', liveLotteryMembers(task)[0].id));
});

get('stop-selected-live-lottery').addEventListener('click', event => {
  const batchId = liveLotteryTask?.batchId;
  const windows = selectedLiveTasks().map(task => task.windowId);
  if (!batchId || windows.length === 0) return;
  void run(event.currentTarget, 'live-lottery-status', () => stopLiveTask('StopSelectedLiveLotteryTasks', batchId, windows));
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

get('refresh-reports').addEventListener('click', refreshDailyReports);
get('report-schedule-form').addEventListener('submit', event => {
  event.preventDefault();
  const form = event.currentTarget;
  const submit = event.submitter ?? form.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    const schedule = await invoke('saveDailySchedule', {
      enabled: get('report-enabled').checked,
      time: get('report-time').value,
      days: Number(get('report-days').value),
      group: get('report-group').value,
    });
    renderDailySchedule(schedule);
    message('workspace-message', schedule.enabled ? '定时日报计划已保存。' : '定时日报已停用。');
  });
});
get('refresh-templates').addEventListener('click', () => run(get('refresh-templates'), 'workspace-message', async () => {
  if (!await refreshTemplatesWithCache()) {
    message('workspace-message', '模板同步失败，正在显示上次加载的模板。', true);
    return;
  }
  if (editingTemplate) {
    const selected = availableTemplates.find(template => template.id === editingTemplate.id) ?? availableTemplates[0];
    if (selected) editTemplate(selected);
    else resetTemplate();
  }
  void loadTestBagTask();
  message('workspace-message', '模板列表已更新。');
}));
get('stop-test-bag').addEventListener('click', () => {
  if (testBagTask?.status !== 'running') return;
  void run(get('stop-test-bag'), 'workspace-message', async () => {
    const task = await invoke('stopTestBagTask', { mode: 'localTest', taskId: testBagTask.id });
    showTestBagTask(task);
    message('workspace-message', task.status === 'stopped' ? '本地测试任务已停止。' : '本地测试任务已完成。');
  });
});
get('test-bag-sync-target').addEventListener('change', () => syncTestBagTemplateChoices(testBagTask));
get('test-bag-sync').addEventListener('submit', event => {
  event.preventDefault();
  if (testBagTask?.status !== 'running') return;
  const taskId = testBagTask.id;
  const templateId = get('test-bag-sync-template').value;
  const target = get('test-bag-sync-target').value;
  const restCycle = target === 'rest' ? testBagTask.progress.cycle?.completed : undefined;
  void run(get('sync-test-bag'), 'workspace-message', async () => {
    const task = await invoke('syncTestTaskTemplate', { mode: 'localTest', taskId, templateId, target, restCycle });
    if (testBagTask?.id === taskId) showTestBagTask(task);
    message('workspace-message', target === 'rest' ? '临时模板已同步。' : '主模板已同步。');
  });
});
get('test-bag-batch').addEventListener('toggle', event => {
  if (event.currentTarget.open && authenticated) void run(get('refresh-bag-batch'), 'test-bag-batch-status', async () => {
    await loadBagBatchTargets();
    message('test-bag-batch-status', '');
  });
});
get('refresh-bag-batch').addEventListener('click', () => {
  void run(get('refresh-bag-batch'), 'test-bag-batch-status', async () => {
    await loadBagBatchTargets();
    message('test-bag-batch-status', '');
  });
});
get('test-bag-batch-form').addEventListener('submit', event => {
  event.preventDefault();
  const checked = [...get('test-bag-batch-targets').querySelectorAll('input:checked')];
  if (!checked.length) {
    message('test-bag-batch-status', '请至少选择一个任务。', true);
    return;
  }
  const tasks = checked.map(input => ({ id: input.value, restCycle: input.dataset.restCycle }));
  const templateId = get('test-bag-batch-template').value;
  void run(get('sync-bag-batch'), 'test-bag-batch-status', async () => {
    const result = await invoke('syncTestTaskTemplate', { mode: 'localTest', templateId, tasks });
    const skipped = result.skipped.map(item => {
      const label = checked.find(input => input.value === String(item.taskId))?.parentElement.textContent;
      return `${label ?? `任务 ${item.taskId}`}。${item.message}`;
    });
    const status = [`已同步 ${result.updated.length} 个任务。`, ...skipped].join(' ');
    try {
      await loadBagBatchTargets();
      message('test-bag-batch-status', status, skipped.length > 0);
    } catch {
      message('test-bag-batch-status', `${status} 任务列表暂未刷新。`, true);
    }
  });
});
get('reset-template').addEventListener('click', () => { if (!busy) resetTemplate(); });
get('template-payload').addEventListener('input', templateValueChanged);
get('template-kind').addEventListener('change', event => updateStructuredTemplate(config => {
  const type = event.currentTarget.value;
  setTemplateField(config, 'taskType', type);
  if (type === 'redBag' || type === 'lottery') addMissingTemplateFields(config, outcomeFilterDefaults);
  if (type === 'redBag') {
    const range = templateRedRange(config);
    setTemplateField(config, 'redBagRange', range);
    if (!Array.isArray(config.redBagSubTypes?.value)) setTemplateField(config, 'redBagSubTypes', templateRedBagTypes[range]);
    addMissingTemplateFields(config, redFilterDefaults);
    addMissingTemplateFields(config, roundBudgetDefaults);
    addMissingTemplateFields(config, beforeJoinDefaults);
    addMissingTemplateFields(config, afterDrawDefaults);
  } else if (type === 'lottery') {
    addMissingTemplateFields(config, lotteryTemplateDefaults);
  }
}));
get('template-red-range').addEventListener('change', event => updateStructuredTemplate(config => {
  const range = event.currentTarget.value;
  setTemplateField(config, 'redBagRange', range);
  setTemplateField(config, 'redBagSubTypes', templateRedBagTypes[range]);
}));
for (const [id, key] of [['template-rest-type', 'cycleRestType'], ['template-rest-template', 'cycleRestTaskTemplateId']]) {
  get(id).addEventListener('change', event => updateStructuredTemplate(config => {
    const selected = event.currentTarget.value;
    const value = key === 'cycleRestType' ? Number(selected) : selected;
    config[key] = { ...outcomeFilterDefaults[key], ...templateObject(config[key]), value };
  }));
}
for (const [id, key] of lotteryChoiceInputs) {
  get(id).addEventListener('change', event => updateStructuredTemplate(config => {
    const stored = config[key];
    const value = event.currentTarget.value;
    if (stored === undefined) config[key] = { ...lotteryTemplateDefaults[key], value };
    else if (templateObject(stored)) setTemplateField(config, key, value);
    else config[key] = value;
  }));
}
for (const [id, key, member] of [...redFilterInputs, ...lotteryFilterInputs, ...roundFilterInputs, ...outcomeFilterInputs, ...activityTimingInputs]) {
  get(id).addEventListener('change', event => {
    const input = event.currentTarget;
    let value = member === 'enabled' ? input.checked : Number.isFinite(input.valueAsNumber) ? input.valueAsNumber : null;
    if (member !== 'enabled' && lotteryProbabilityFields.has(key)) {
      value = value === null ? 0 : Math.min(99, Math.max(1, value)) / 100;
    }
    setTemplateFilter(key, member, value);
  });
}
get('template-room-account-limit').addEventListener('change', event => {
  const limit = templateRoomAccountLimit(event.currentTarget.valueAsNumber);
  updateStructuredTemplate(config => setTemplateField(config, 'maxAccountsPerRoom', limit));
});
get('template-room-selection').addEventListener('change', event => {
  const mode = Number(event.currentTarget.value);
  updateStructuredTemplate(config => setTemplateField(config, 'selectLiveRoom', mode));
});
const bagRoundInputIDs = ['template-payload', 'bag-round-state'];
const bagRoundSnapshot = () => bagRoundInputIDs.map(id => get(id).value).join('\u0000');
get('bag-round-form').addEventListener('input', clearBagRound);
get('bag-round-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? get('bag-round-form').querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    clearBagRound();
    const snapshot = bagRoundSnapshot();
    const result = await invoke('inspectBagRound', {
      config: parseJSON('template-payload'),
      state: parseJSON('bag-round-state'),
    });
    if (snapshot !== bagRoundSnapshot()) {
      message('workspace-message', '测试输入已变化，请重新计算。');
      return;
    }
    renderBagRound(result);
    message('workspace-message', '已完成一次离线轮次计算。');
  });
});
get('preview-bag-plan').addEventListener('click', () => run(get('preview-bag-plan'), 'workspace-message', async () => {
  clearBagPlan();
  const source = get('template-payload').value;
  const config = parseJSON('template-payload');
  const plan = await invoke('previewBagPlan', { config });
  if (get('template-payload').value !== source) {
    message('workspace-message', '模板内容已变化，请重新预览。');
    return;
  }
  renderBagPlan(plan);
  message('workspace-message', '已生成只读预览。');
}));
for (const [id, method] of [['import-templates', 'ImportTemplates'], ['import-legacy-templates', 'ImportLegacyTemplateDirectory']]) {
  const button = get(id);
  button.addEventListener('click', () => run(button, 'workspace-message', async () => {
    const result = unwrap(await window.mygo.call(`Workspace.${method}`));
    if (result.cancelled || result.empty) {
      message('workspace-message', result.cancelled ? '已取消导入。' : '所选旧库没有可迁移的模板。');
      return;
    }
    await loadTemplates();
    message('workspace-message', `导入 ${result.inserted} 个模板，跳过 ${result.duplicates} 个重复项。`);
  }));
}
get('export-templates').addEventListener('click', () => run(get('export-templates'), 'workspace-message', async () => {
  const result = unwrap(await window.mygo.call('Workspace.ExportTemplates'));
  message('workspace-message', result.cancelled ? '已取消保存。' : '模板备份已保存。');
}));
get('template-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    const cacheKey = templateCacheKey;
    const existing = editingTemplate;
    const name = get('template-name').value.trim();
    if (availableTemplates.some(template => template.name === name && template.id !== selectedTemplateId)) {
      throw new Error('任务模板名称不能重复');
    }
    const saved = await invoke('saveTemplate', {
      id: existing?.id,
      revision: existing?.revision,
      name,
      payload: parseJSON('template-payload'),
    });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const confirmed = { ...availableTemplates.find(template => template.id === saved.id), ...saved };
    updateTemplateList([confirmed, ...availableTemplates.filter(template => template.id !== saved.id)]);
    editTemplate(confirmed);
    let syncError = '';
    if (existing) {
      try {
        const result = await invoke('syncLiveTemplate', { templateId: saved.id, boundTemplateRevision: saved.revision });
        if (result.updated.length || result.queued.length) void refreshLiveLotteryTask();
      } catch (error) {
        syncError = error.message;
      }
    }
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const refreshed = await refreshTemplatesWithCache();
    if (!authenticated || templateCacheKey !== cacheKey) return;
    if (syncError) {
      message('workspace-message', `模板已保存，运行窗口同步失败。${syncError}`, true);
      return;
    }
    message('workspace-message', refreshed ? '模板已保存。' : '模板已保存，列表同步失败。');
  });
});
function renderDiagnostics(settings) {
  get('diagnostics-value').value = JSON.stringify(settings, null, 2);
  syncDiagnosticsFields(settings);
}

const notificationCheckboxes = {
  'play-win-sound': 'playWinSound',
  'play-error-sound': 'playErrorSound',
  'feishu-notify-lottery-win': 'notifyLotteryWin',
  'feishu-notify-redbag-win': 'notifyRedBagWin',
  'feishu-notify-captcha': 'notifyOnCaptcha',
  'feishu-notify-offline': 'notifyOnOffline',
  'feishu-notify-insufficient-balance': 'notifyOnInsufficientBalance',
  'feishu-notify-schedule-start': 'notifyOnScheduleStart',
  'feishu-notify-schedule-end': 'notifyOnScheduleEnd',
  'feishu-notify-schedule-stats': 'notifyOnScheduleEndStatistics',
  'feishu-daily-report': 'dailyReportEnabled',
};

function setNotificationSoundControls(ready) {
  for (const id of Object.keys(notificationCheckboxes)) get(id).disabled = !ready;
  get('feishu-notification-webhook').disabled = !ready;
  get('feishu-daily-time').disabled = !ready;
  get('feishu-daily-range').disabled = !ready;
  get('test-feishu-notification').disabled = !ready;
  get('notification-sounds-form').querySelector('[type=submit]').disabled = !ready;
}

function renderNotificationSounds(sounds) {
  for (const [id, key] of Object.entries(notificationCheckboxes)) get(id).checked = sounds[key] === true;
  get('feishu-notification-webhook').value = sounds.feishuWebhook ?? '';
  get('feishu-daily-time').value = /^([01]\d|2[0-3]):[0-5]\d$/.test(sounds.dailyReportTime ?? '') ? sounds.dailyReportTime : '20:00';
  const range = get('feishu-daily-range');
  range.value = Array.from(range.options).some(option => option.value === sounds.dailyReportRange) ? sounds.dailyReportRange : 'today';
  setNotificationSoundControls(true);
}

get('read-notification-sounds').addEventListener('click', event => run(event.currentTarget, 'workspace-message', async () => {
  renderNotificationSounds(await invoke('getNotificationSettings'));
  message('workspace-message', '通知设置已读取。');
}));

get('test-feishu-notification').addEventListener('click', event => run(event.currentTarget, 'workspace-message', async () => {
  await invoke('testFeishuNotification', {feishuWebhook: get('feishu-notification-webhook').value});
  message('workspace-message', '飞书测试消息已发送。');
}));

get('notification-sounds-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    const settings = {
      feishuWebhook: get('feishu-notification-webhook').value,
      dailyReportTime: get('feishu-daily-time').value,
      dailyReportRange: get('feishu-daily-range').value,
    };
    for (const [id, key] of Object.entries(notificationCheckboxes)) settings[key] = get(id).checked;
    renderNotificationSounds(await invoke('saveNotificationSettings', settings));
    message('workspace-message', '通知设置已保存。');
  });
});

function syncDiagnosticsFields(settings) {
  for (const [id, field] of Object.entries(diagnosticsToggles)) {
    get(id).checked = id === 'window-auto-arrange' ? Boolean(settings?.[field]) : settings?.[field] === true;
  }
  const bounds = settings?.windowBoundsConfig;
  for (const [id, [key, fallback]] of Object.entries(arrangementNumberFields)) {
    const input = get(id);
    const value = Number(bounds?.[key]);
    input.value = Number.isFinite(value) ? Math.min(Number(input.max), Math.max(Number(input.min), Math.round(value))) : fallback;
  }
  get('arrange-order').value = bounds?.orderBy === 'desc' ? 'desc' : 'asc';
  for (const [id, field] of Object.entries(diagnosticsSeconds)) {
    const seconds = settings?.[field];
    get(id).value = Number.isSafeInteger(seconds) && seconds > 0 ? seconds : '';
  }
  for (const [id, field] of Object.entries(diagnosticsActions)) {
    const select = get(id);
    const action = settings?.[field];
    select.value = [...select.options].some(option => option.value === action) ? action : 'stop-close';
  }
}

function setDiagnosticsControls(ready) {
  for (const field of get('diagnostics-form').elements) field.disabled = !ready;
}

async function loadDiagnostics() {
  const generation = ++diagnosticsReadGeneration;
  if (!diagnosticsLoaded) setDiagnosticsControls(false);
  const settings = await invoke('getDiagnostics');
  if (!authenticated || generation !== diagnosticsReadGeneration) return false;
  renderDiagnostics(settings);
  diagnosticsLoaded = true;
  setDiagnosticsControls(true);
  return true;
}

get('read-diagnostics').addEventListener('click', () => run(get('read-diagnostics'), 'workspace-message', async () => {
  if (await loadDiagnostics()) message('workspace-message', '设置已读取。');
}));
get('diagnostics-value').addEventListener('input', () => {
  try {
    syncDiagnosticsFields(parseJSON('diagnostics-value'));
  } catch {
    syncDiagnosticsFields();
  }
});
for (const [id, field] of Object.entries(diagnosticsToggles)) {
  get(id).addEventListener('change', event => {
    const input = event.currentTarget;
    try {
      const settings = parseJSON('diagnostics-value');
      if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
      settings[field] = input.checked;
      renderDiagnostics(settings);
      message('workspace-message', '');
    } catch (error) {
      input.checked = !input.checked;
      message('workspace-message', error.message, true);
    }
  });
}
for (const [id, [key]] of Object.entries({ ...arrangementNumberFields, 'arrange-order': ['orderBy'] })) {
  get(id).addEventListener('change', event => {
    const input = event.currentTarget;
    try {
      const settings = parseJSON('diagnostics-value');
      if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
      if (!input.validity.valid) throw new Error('请输入范围内的窗口排列参数。');
      const bounds = templateObject(settings.windowBoundsConfig) ? { ...settings.windowBoundsConfig } : {};
      if (input.value === '') delete bounds[key];
      else bounds[key] = input.type === 'number' ? input.valueAsNumber : input.value;
      settings.windowBoundsConfig = bounds;
      renderDiagnostics(settings);
      message('workspace-message', '');
    } catch (error) {
      message('workspace-message', error.message, true);
    }
  });
}
for (const [id, field] of Object.entries(diagnosticsSeconds)) {
  const input = get(id);
  input.addEventListener('change', () => {
    try {
      const settings = parseJSON('diagnostics-value');
      if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
      if (input.value === '') {
        delete settings[field];
      } else {
        const seconds = input.valueAsNumber;
        if (!Number.isSafeInteger(seconds) || seconds < 1) throw new Error('查找时间须为正整数秒。');
        settings[field] = seconds;
      }
      renderDiagnostics(settings);
      message('workspace-message', '');
    } catch (error) {
      message('workspace-message', error.message, true);
    }
  });
}
for (const [id, field] of Object.entries(diagnosticsActions)) {
  const select = get(id);
  select.addEventListener('change', () => {
    try {
      const settings = parseJSON('diagnostics-value');
      if (!templateObject(settings)) throw new Error('诊断设置必须是 JSON 对象。');
      settings[field] = select.value;
      renderDiagnostics(settings);
      message('workspace-message', '');
    } catch (error) {
      message('workspace-message', error.message, true);
    }
  });
}
get('diagnostics-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    await invoke('saveDiagnostics', { value: parseJSON('diagnostics-value') });
    message('workspace-message', '本地设置已保存。');
  });
});
get('storage-form').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    await invoke('setValue', { key: get('store-key').value, value: parseJSON('store-value') });
    message('workspace-message', '数据已保存。');
  });
});
get('history-kind').addEventListener('change', syncHistoryDetailFilters);
get('history-filter').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    await loadHistory(currentHistoryFilter());
    message('workspace-message', '查询完成。');
  });
});
get('export-daily').addEventListener('click', () => {
  if (historyQuery?.kind !== 'daily' || !historyResult?.statistics?.length) return;
  void run(get('export-daily'), 'workspace-message', async () => {
    const { group, from, through, windowName, accountCode, accountNickName } = historyQuery;
    const result = await window.mygo.call('Workspace.ExportDaily', { group, from, through, windowName, accountCode, accountNickName });
    if (result.code === 401 && authenticated) showAuth('会话已过期，请重新登录。', true);
    if (result.code !== 200) throw new Error(result.message || '导出失败。');
    message('workspace-message', result.data.cancelled ? '已取消导出。' : '日报汇总已保存。');
  });
});
for (const [id, direction] of [['history-prev', -1], ['history-next', 1]]) {
  get(id).addEventListener('click', async () => {
    if (!historyQuery || !historyResult || busy) return;
    await run(get(id), 'workspace-message', async () => {
      await loadHistory({ ...historyQuery, page: historyResult.page + direction });
      message('workspace-message', '查询完成。');
    });
    syncHistoryPaging();
  });
}
get('history-file').addEventListener('change', event => {
  const input = event.currentTarget;
  const file = input.files[0];
  if (!file) return;
  void run(input, 'workspace-message', async () => {
    if (file.size > 1000 * 1024) throw new Error('JSON 文件超过单批大小上限，请拆分文件。');
    const content = await file.text();
    get('history-value').value = content.replace(/^\uFEFF/, '');
    message('workspace-message', '文件已读取，请确认后点击导入。');
  });
});
async function refreshImportedHistory(result) {
  const text = result.inserted || result.duplicates ? `已导入 ${result.inserted} 条，跳过重复记录 ${result.duplicates} 条。` : '备份中没有可导入的历史记录。';
  try {
    await loadHistory(currentHistoryFilter());
  } catch {
    if (authenticated) message('workspace-message', `${text}列表未刷新，请重新查询。`, true);
    return;
  }
  message('workspace-message', text);
}

get('history-import').addEventListener('submit', event => {
  event.preventDefault();
  const form = event.currentTarget;
  const submit = event.submitter ?? form.querySelector('[type=submit]');
  void run(submit, 'workspace-message', async () => {
    const records = parseJSON('history-value');
    if (!Array.isArray(records) || !records.length || records.length > 1000) throw new Error('每次导入 1–1000 条记录。');
    const result = await invoke('importHistory', { records });
    form.reset();
    await refreshImportedHistory(result);
  });
});
get('sqlite-import').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? get('sqlite-import-backup');
  const useDefaultLocation = submit.id === 'sqlite-import-default';
  if (busy || (useDefaultLocation && !window.confirm('请确认旧版启航已退出。是否将本机旧库中的历史记录迁移到当前账号？'))) return;
  void run(submit, 'workspace-message', async () => {
    const result = unwrap(await window.mygo.call('Workspace.ImportSQLite', useDefaultLocation));
    if (result.cancelled) {
      message('workspace-message', '已取消迁移。');
      return;
    }
    await refreshImportedHistory(result);
  });
});
get('read-value').addEventListener('click', () => {
  if (!get('store-key').reportValidity()) return;
  void run(get('read-value'), 'workspace-message', async () => {
    get('store-value').value = JSON.stringify(await invoke('getValue', { key: get('store-key').value }), null, 2);
    message('workspace-message', '已读取；不存在的键返回 null。');
  });
});
get('delete-value').addEventListener('click', () => {
  if (!get('store-key').reportValidity() || !window.confirm(`确定删除键「${get('store-key').value}」？`)) return;
  void run(get('delete-value'), 'workspace-message', async () => {
    await invoke('deleteValue', { key: get('store-key').value });
    get('store-value').value = 'null';
    message('workspace-message', '数据已删除。');
  });
});

resetTemplate();
void restoreRememberedLogin();
void readWindowPin();
void checkHealth();

/* ==================== QIHANG 2.0.6 WORKSPACE UI SYNC ==================== */
function syncCollectionUi(state) {
  const statusMap = { running: '采集中', stopping: '停止中', stopped: '已停止', failed: '采集异常' };
  const label = statusMap[state?.status] ?? '未启动';
  const running = state?.status === 'running';
  const failed = state?.status === 'failed';
  const checked = state?.checked ?? 0;
  const submitted = state?.submitted ?? 0;
  const session = state?.accountSession === 'online' ? '已连接'
    : state?.accountSession === 'offline' ? '未登录' : '待连接';

  for (const id of ['board-collect-dot', 'collect-page-dot']) {
    const dot = get(id);
    if (!dot) continue;
    dot.classList.toggle('active', running);
    dot.classList.toggle('error', failed);
  }
  if (get('board-collect-state')) get('board-collect-state').textContent = running ? `采集中 · ${state?.threadCount ?? 5} 线程` : label;
  if (get('board-collect-metrics')) {
    get('board-collect-metrics').textContent = state?.status
      ? `已检查 ${checked} 个直播间 · 已提交 ${submitted} 条活动 · 会话 ${session}`
      : '就绪 · 随直播任务自动协同采集';
  }
  if (get('collect-metric-status')) get('collect-metric-status').textContent = label;
  if (get('collect-metric-checked')) get('collect-metric-checked').textContent = String(checked);
  if (get('collect-metric-submitted')) get('collect-metric-submitted').textContent = String(submitted);
  if (get('collect-metric-session')) get('collect-metric-session').textContent = session;
  if (get('summary-collect-state')) get('summary-collect-state').textContent = label;
}

function syncAccountWorkspaceView() {
  const tbody = get('account-grid-rows');
  const selectedInputs = selectedTaskAccounts();
  const selectedIds = new Set(selectedInputs.map(input => input.value));
  const members = liveLotteryMembers(liveLotteryTask);
  const memberByWindow = new Map(members.map(member => [String(member.windowId), member]));
  const rows = [];
  let seq = 0;

  for (const group of taskAccountCatalog) {
    for (const win of group.windows) {
      seq++;
      const winId = String(win.id);
      const member = memberByWindow.get(winId);
      const tr = document.createElement('tr');
      if (selectedIds.has(winId)) tr.className = 'is-selected';
      tr.addEventListener('click', () => {
        const checkbox = get('task-account-groups').querySelector(`input[name="task-account-window"][value="${winId}"]`);
        if (checkbox && !checkbox.disabled) {
          checkbox.checked = !checkbox.checked;
          checkbox.dispatchEvent(new Event('change', { bubbles: true }));
        }
      });

      const seqCell = document.createElement('td');
      seqCell.className = 'col-seq';
      seqCell.textContent = String(seq);

      const nameCell = document.createElement('td');
      nameCell.textContent = win.name;

      const groupCell = document.createElement('td');
      groupCell.textContent = group.name;

      const tplCell = document.createElement('td');
      if (win.templateName) {
        const tag = document.createElement('span');
        tag.className = 'status-tag status-tag--info';
        tag.textContent = win.templateName;
        tplCell.append(tag);
      } else {
        tplCell.textContent = '跟随上方选择';
      }

      const statusCell = document.createElement('td');
      const statusTag = document.createElement('span');
      const stateText = member ? ({
        waiting: member.queued ? '排队中' : '等待分房',
        prepared: '等待确认',
        joined: '等待开奖',
        won: '已中奖',
        lost: '未中奖',
        unconfirmed: '未确认',
        failed: '任务失败',
        stopped: '已停止',
        completed: '已完成',
      }[member.status] ?? member.status) : '空闲';
      statusTag.className = 'status-tag' + (
        member && liveLotteryMemberActive(member) ? ' status-tag--running'
          : member && ['failed', 'unconfirmed'].includes(member.status) ? ' status-tag--error'
          : member?.status === 'won' ? ' status-tag--running' : ''
      );
      statusTag.textContent = stateText;
      statusCell.append(statusTag);

      const roomCell = document.createElement('td');
      roomCell.textContent = member?.webRid && member.status !== 'stopped' ? member.webRid : '—';

      const statsCell = document.createElement('td');
      statsCell.className = 'col-num';
      statsCell.textContent = member?.progress ? `${member.progress.joined} / ${member.progress.wins}` : '0 / 0';

      tr.append(seqCell, nameCell, groupCell, tplCell, statusCell, roomCell, statsCell);
      rows.push(tr);
    }
  }

  if (tbody) {
    if (rows.length === 0) {
      const tr = document.createElement('tr');
      tr.className = 'ag-empty-row';
      const td = document.createElement('td');
      td.colSpan = 7;
      td.textContent = '暂无账号窗口，请在左侧刷新或在「账号分组」中创建';
      tr.append(td);
      tbody.replaceChildren(tr);
    } else {
      tbody.replaceChildren(...rows);
    }
  }

  if (get('board-selected-meta')) get('board-selected-meta').textContent = `已勾选 ${selectedIds.size} 个窗口`;
  if (get('summary-windows')) get('summary-windows').textContent = String(seq);
  if (get('summary-selected')) get('summary-selected').textContent = String(selectedIds.size);
  if (get('summary-running')) get('summary-running').textContent = String(members.filter(liveLotteryMemberActive).length);
  const liveJoined = members.reduce((sum, m) => sum + (m.progress?.joined ?? 0), 0);
  const liveWins = members.reduce((sum, m) => sum + (m.progress?.wins ?? 0), 0);
  if (get('summary-live-joined')) get('summary-live-joined').textContent = String(liveJoined);
  if (get('summary-live-wins')) get('summary-live-wins').textContent = String(liveWins);

  const testActs = testBagTask?.progress?.activities ?? [];
  if (get('summary-test-found')) get('summary-test-found').textContent = String(testActs.length);
  if (get('summary-test-joined')) get('summary-test-joined').textContent = String(testBagTask?.progress?.joined ?? 0);
  if (get('summary-test-wins')) get('summary-test-wins').textContent = String(testActs.filter(a => a.stage === 'won').length);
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

async function loadBoardCollectionSnapshot() {
  try {
    const state = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
    if (authenticated) syncCollectionUi(state);
  } catch {
    // Keep current toolbar badge if background fetch fails.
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

function syncHistoryModePills() {
  const kind = get('history-kind')?.value;
  for (const pill of document.querySelectorAll('[data-history-mode]')) {
    pill.classList.toggle('is-active', pill.dataset.historyMode === kind);
  }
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
  ['board-open-collect', 'live-room'],
  ['board-open-schedules', 'task-schedules'],
  ['board-open-settings', 'diagnostics'],
]) {
  get(btnId)?.addEventListener('click', () => {
    views.find(button => button.dataset.view === targetView)?.click();
  });
}

for (const pill of document.querySelectorAll('[data-history-mode]')) {
  pill.addEventListener('click', () => {
    const select = get('history-kind');
    if (!select || select.value === pill.dataset.historyMode) return;
    select.value = pill.dataset.historyMode;
    select.dispatchEvent(new Event('change'));
  });
}
get('history-kind')?.addEventListener('change', syncHistoryModePills);
syncHistoryModePills();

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
