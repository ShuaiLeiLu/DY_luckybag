'use strict';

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

function syncHistoryModePills() {
  const kind = get('history-kind')?.value;
  for (const pill of document.querySelectorAll('[data-history-mode]')) {
    pill.classList.toggle('is-active', pill.dataset.historyMode === kind);
  }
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
