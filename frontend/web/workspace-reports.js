'use strict';

let historyMode = 'daily';
let historyGranularity = 'daily';
let historySortField = '';
let historySortOrder = '';
let historyPageSize = 20;

function shanghaiTodayString() {
  return new Intl.DateTimeFormat('sv-SE', { timeZone: 'Asia/Shanghai' }).format(new Date());
}

function formatDateTimeBeijing(value) {
  if (!value) return '-';
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return '-';
  return new Intl.DateTimeFormat('sv-SE', {
    timeZone: 'Asia/Shanghai',
    year: 'numeric', month: '2-digit', day: '2-digit',
    hour: '2-digit', minute: '2-digit', second: '2-digit',
    hour12: false,
  }).format(d);
}

function formatDurationStay(sec) {
  const n = Math.floor(Number(sec) || 0);
  if (n <= 0) return '-';
  const h = Math.floor(n / 3600);
  const m = Math.floor((n % 3600) / 60);
  const s = n % 60;
  if (h > 0) return `${h}时${m}分${s}秒`;
  if (m > 0) return `${m}分${s}秒`;
  return `${s}秒`;
}

function formatWinRate(wins, joins) {
  const j = Number(joins) || 0;
  const w = Number(wins) || 0;
  if (j <= 0) return '0.00%';
  return `${((w / j) * 100).toFixed(2)}%`;
}

function parseSafeNumber(val) {
  const n = Number(val);
  return Number.isFinite(n) ? n : 0;
}

function renderHistoryGroupOptions() {
  const select = get('history-groups');
  if (!select) return;
  const prev = new Set([...select.selectedOptions].map(o => o.value));
  const names = [...new Set(taskAccountCatalog.map(g => g.name).filter(Boolean))];
  select.replaceChildren(...names.map(name => new Option(name, name, false, prev.has(name))));
}

function setHistoryTodayRange() {
  const today = shanghaiTodayString();
  get('history-from').value = today;
  get('history-through').value = today;
}

function syncHistoryModePills() {
  for (const pill of document.querySelectorAll('[data-history-mode]')) {
    const active = pill.dataset.historyMode === historyMode;
    pill.classList.toggle('is-active', active);
    pill.setAttribute('aria-pressed', String(active));
  }
  const granWrap = get('history-granularity-wrap');
  if (granWrap) granWrap.hidden = historyMode !== 'daily';
  for (const btn of document.querySelectorAll('[data-history-granularity]')) {
    const active = btn.dataset.historyGranularity === historyGranularity;
    btn.classList.toggle('is-active', active);
    btn.setAttribute('aria-pressed', String(active));
  }
  const kwWrap = get('history-keyword-wrap');
  const kwInput = get('history-keyword');
  if (kwWrap && kwInput) {
    kwWrap.hidden = historyMode === 'daily';
    kwInput.placeholder = historyMode === 'winning' ? '奖品/直播间/主播' : '礼物/直播间/房间ID';
  }
  const overview = get('daily-statistics');
  if (overview) overview.hidden = historyMode !== 'daily';
}

function resetHistory() {
  historyQuery = undefined;
  historyResult = undefined;
  historyMode = 'daily';
  historyGranularity = 'daily';
  historySortField = '';
  historySortOrder = '';
  historyPageSize = 20;
  if (get('history-page-size')) get('history-page-size').value = '20';
  if (get('history-window')) get('history-window').value = '';
  if (get('history-keyword')) get('history-keyword').value = '';
  if (get('history-groups')) {
    for (const opt of get('history-groups').options) opt.selected = false;
  }
  setHistoryTodayRange();
  syncHistoryModePills();
  renderHistory();
}

function currentHistoryFilter(page = 1) {
  const groupNames = [...(get('history-groups')?.selectedOptions ?? [])].map(o => o.value).filter(Boolean);
  const filter = {
    kind: historyMode,
    page,
    pageSize: historyPageSize,
    from: get('history-from')?.value || '',
    through: get('history-through')?.value || '',
  };
  if (groupNames.length) filter.groupNames = groupNames;
  const winName = get('history-window')?.value.trim();
  if (winName) filter.windowName = winName;
  if (historyMode === 'daily') {
    filter.granularity = historyGranularity;
    if (historySortField && historySortOrder) {
      filter.sortField = historySortField;
      filter.sortOrder = historySortOrder;
    }
  } else {
    const keyword = get('history-keyword')?.value.trim();
    if (keyword) filter.keyword = keyword;
  }
  return filter;
}

function renderDailyOverviewCards(overview) {
  const panel = get('daily-statistics');
  if (!panel) return;
  panel.hidden = historyMode !== 'daily';
  if (historyMode !== 'daily') return;
  const ov = overview || {};
  const lotJoin = parseSafeNumber(ov.lotteryParticipations);
  const redJoin = parseSafeNumber(ov.redpacketParticipations);
  const totalJoin = lotJoin + redJoin;
  const lotWin = parseSafeNumber(ov.lotteryWins);
  const redWin = parseSafeNumber(ov.redpacketWins);
  const totalWin = lotWin + redWin;
  const earned = parseSafeNumber(ov.lotteryEarned) + parseSafeNumber(ov.redpacketEarned);
  const spent = parseSafeNumber(ov.lotterySpent) + parseSafeNumber(ov.redpacketSpent);
  const net = Math.round((earned - spent) * 100) / 100;

  get('kpi-accounts').textContent = String(parseSafeNumber(ov.accountCount));
  get('kpi-participations').textContent = String(totalJoin);
  get('kpi-wins').textContent = String(totalWin);
  get('kpi-win-rate').textContent = formatWinRate(totalWin, totalJoin);
  get('kpi-wallet').textContent = String(ov.walletDiamonds ?? '0');
  get('kpi-earned').textContent = String(Math.round(earned * 100) / 100);
  get('kpi-spent').textContent = String(Math.round(spent * 100) / 100);
  const netEl = get('kpi-net');
  netEl.textContent = String(net);
  netEl.classList.toggle('net-nonloss', net >= 0);
  netEl.classList.toggle('net-loss', net < 0);
}

function renderHistoryHeaders() {
  const thead = get('history-thead');
  if (!thead) return;
  const tr = document.createElement('tr');

  if (historyMode === 'daily') {
    const multiDayAccount = historyGranularity === 'account' &&
      get('history-from')?.value !== get('history-through')?.value;
    const cols = [
      ['窗口信息', ''],
      ['日期 / 范围', ''],
      ['福袋参与', 'lottery_participation_count'],
      ['福袋中奖', 'lottery_win_count'],
      ['福袋中奖率', 'lottery_win_rate'],
      ['福袋获得', 'lottery_earned_diamonds'],
      ['福袋消耗', 'lottery_spent_diamonds'],
      ['🧧参与', 'redpacket_participation_count'],
      ['🧧中奖', 'redpacket_win_count'],
      ['🧧中奖率', 'redpacket_win_rate'],
      ['🧧获得', 'redpacket_earned_diamonds'],
      ['🧧消耗', 'redpacket_spent_diamonds'],
      [multiDayAccount ? '累计获得' : '当日获得', 'daily_total_earned_diamonds'],
      ['钱包钻石', 'wallet_diamonds'],
    ];
    for (const [label, sortKey] of cols) {
      const th = document.createElement('th');
      if (!sortKey) {
        th.textContent = label;
      } else {
        th.className = 'is-sortable';
        const arrow = historySortField === sortKey ? (historySortOrder === 'ascend' ? ' ↑' : ' ↓') : '';
        th.textContent = `${label}${arrow}`;
        th.addEventListener('click', () => {
          if (historySortField !== sortKey) {
            historySortField = sortKey;
            historySortOrder = 'descend';
          } else if (historySortOrder === 'descend') {
            historySortOrder = 'ascend';
          } else {
            historySortField = '';
            historySortOrder = '';
          }
          void run(null, null, () => loadHistory(currentHistoryFilter(1)));
        });
      }
      tr.append(th);
    }
  } else if (historyMode === 'winning') {
    for (const label of ['序号', '窗口名称', '分组名称', '类型', '参与口令', '奖品', '直播间', '主播', '进房时间', '停留时长']) {
      const th = document.createElement('th');
      th.textContent = label;
      tr.append(th);
    }
  } else {
    for (const label of ['序号', '窗口名称', '分组名称', '礼物', '单价', '直播间', '主播', '送礼时间', '账号']) {
      const th = document.createElement('th');
      th.textContent = label;
      tr.append(th);
    }
  }
  thead.replaceChildren(tr);
}

function appendCell(row, text, className = '') {
  const td = row.insertCell();
  if (className) td.className = className;
  td.textContent = text;
  return td;
}

function renderHistory(result) {
  historyResult = result;
  renderHistoryHeaders();
  renderDailyOverviewCards(result?.dailyOverview);

  const rows = get('history-rows');
  rows.replaceChildren();
  const records = result?.records ?? [];
  const colCount = historyMode === 'daily' ? 14 : historyMode === 'winning' ? 10 : 9;

  if (!records.length) {
    const tr = rows.insertRow();
    const td = tr.insertCell();
    td.colSpan = colCount;
    td.className = 'empty';
    td.textContent = '暂无数据';
  } else if (historyMode === 'daily') {
    for (const record of records) {
      const d = record.legacyDetails ?? {};
      const row = rows.insertRow();
      const seqPrefix = d.window_seq ? `${d.window_seq} · ` : '';
      const winTitle = `${seqPrefix}${d.window_name || record.item || '-'}`;
      const winCell = row.insertCell();
      const winStrong = document.createElement('strong');
      winStrong.textContent = winTitle;
      const grpSmall = document.createElement('div');
      grpSmall.className = 'muted';
      grpSmall.textContent = record.group || d.group_name || '-';
      winCell.append(winStrong, grpSmall);

      const rangeText = historyGranularity === 'account'
        ? (d.first_active_date && d.last_active_date && d.first_active_date !== d.last_active_date
            ? `${d.first_active_date} 至 ${d.last_active_date}`
            : d.last_active_date || d.first_active_date || '-')
        : (d.date || formatDateTimeBeijing(record.occurredAt).slice(0, 10));
      appendCell(row, rangeText);

      const lotJ = parseSafeNumber(d.lottery_participant_count);
      const lotW = parseSafeNumber(d.lottery_win_count);
      const lotE = parseSafeNumber(d.lottery_win_diamond_count);
      const lotS = parseSafeNumber(d.lottery_spend_diamond_count);
      const redJ = parseSafeNumber(d.red_bag_participant_count);
      const redW = parseSafeNumber(d.red_bag_win_count);
      const redE = parseSafeNumber(d.red_bag_win_diamond_count);
      const redS = parseSafeNumber(d.red_bag_spend_diamond_count);
      const totalE = Math.round((lotE + redE) * 100) / 100;

      appendCell(row, String(lotJ), 'col-num');
      appendCell(row, String(lotW), 'col-num');
      appendCell(row, formatWinRate(lotW, lotJ), 'col-num');
      appendCell(row, String(lotE), 'col-num col-earned');
      appendCell(row, String(lotS), 'col-num');
      appendCell(row, String(redJ), 'col-num');
      appendCell(row, String(redW), 'col-num');
      appendCell(row, formatWinRate(redW, redJ), 'col-num');
      appendCell(row, String(redE), 'col-num col-earned');
      appendCell(row, String(redS), 'col-num');
      appendCell(row, String(totalE), 'col-num col-earned');
      appendCell(row, String(d.wallet_diamonds ?? 0), 'col-num');
    }
  } else if (historyMode === 'winning') {
    for (const [idx, record] of records.entries()) {
      const d = record.legacyDetails ?? {};
      const row = rows.insertRow();
      appendCell(row, String(d.window_seq ?? idx + 1), 'col-num');
      appendCell(row, d.window_name || '-');
      appendCell(row, record.group || d.group_name || '-');
      const isRed = d.task_type === 'redBag' || d.source === 'liveRedBag';
      const typeCell = row.insertCell();
      const badge = document.createElement('span');
      badge.className = isRed ? 'status-tag status-tag--error' : 'status-tag status-tag--running';
      badge.textContent = isRed ? '红包' : '福袋';
      typeCell.append(badge);
      appendCell(row, d.participation_command || d.command || '-');
      const prizeName = d.prize_name || record.item || '-';
      const count = d.prize_count ?? record.quantity ?? 1;
      appendCell(row, `${prizeName} × ${count}`);
      const roomLabel = [d.room_title, d.web_rid].filter(Boolean).join(' · ') || d.room_id || '-';
      appendCell(row, roomLabel);
      appendCell(row, d.anchor_name || '-');
      appendCell(row, formatDateTimeBeijing(d.enter_time || d.win_time || record.occurredAt));
      appendCell(row, formatDurationStay(d.stay_duration_seconds || d.stay_seconds));
    }
  } else {
    for (const [idx, record] of records.entries()) {
      const d = record.legacyDetails ?? {};
      const row = rows.insertRow();
      appendCell(row, String(d.window_seq ?? idx + 1), 'col-num');
      appendCell(row, d.window_name || '-');
      appendCell(row, record.group || d.group_name || '-');
      const giftName = d.gift_name || record.item || '-';
      appendCell(row, `礼 ${giftName} × ${d.gift_count ?? record.quantity ?? 1}`);
      appendCell(row, d.unit_diamond != null ? `${d.unit_diamond} 钻` : '未知', 'col-num');
      appendCell(row, [d.room_title, d.web_rid].filter(Boolean).join(' · ') || d.room_id || '-');
      appendCell(row, d.anchor_name || '-');
      appendCell(row, formatDateTimeBeijing(d.send_date ? Number(d.send_date) : record.occurredAt));
      appendCell(row, d.account_nickname || d.account_code || '-');
    }
  }

  renderHistoryFooter(result);
}

function renderHistoryFooter(result) {
  const footerSummary = get('history-footer-summary');
  const total = result?.total ?? 0;
  const pageSize = result?.pageSize ?? historyPageSize;
  const page = result?.page ?? 1;
  const pages = Math.max(1, Math.ceil(total / pageSize));

  if (historyMode === 'daily') {
    const ov = result?.dailyOverview ?? {};
    const lotJ = parseSafeNumber(ov.lotteryParticipations);
    const lotW = parseSafeNumber(ov.lotteryWins);
    const redJ = parseSafeNumber(ov.redpacketParticipations);
    const redW = parseSafeNumber(ov.redpacketWins);
    footerSummary.textContent = `合计 ${parseSafeNumber(ov.accountCount)} 个账号 ｜ 福袋 参与 ${lotJ} 中奖 ${lotW} 中奖率 ${formatWinRate(lotW, lotJ)} 获得 ${ov.lotteryEarned ?? 0} 消耗 ${ov.lotterySpent ?? 0} ｜ 红包 参与 ${redJ} 中奖 ${redW} 中奖率 ${formatWinRate(redW, redJ)} 获得 ${ov.redpacketEarned ?? 0} 消耗 ${ov.redpacketSpent ?? 0}`;
  } else if (historyMode === 'winning') {
    const w = result?.winningOverview ?? {};
    const phys = parseSafeNumber(w.physicalCount);
    footerSummary.textContent = `奖品总价值 ${w.totalDiamonds ?? 0} 钻 · 福袋 ${parseSafeNumber(w.lotteryCount)} / 红包 ${parseSafeNumber(w.redBagCount)}${phys > 0 ? ` · 实物 ${phys} 件` : ''}`;
  } else {
    const g = result?.giftStatistics?.summary;
    footerSummary.textContent = `折合 ${g?.diamondTotal ?? g?.diamonds ?? 0} 钻`;
  }

  get('history-total-count').textContent = `共 ${total} 条`;
  get('history-page').textContent = `${page} / ${pages} 页`;
  get('history-prev').disabled = !result || page <= 1;
  get('history-next').disabled = !result || page * pageSize >= total;
}

async function loadHistory(query = currentHistoryFilter(1)) {
  renderHistoryGroupOptions();
  const effective = { ...query, kind: query.kind || historyMode };
  if (effective.kind !== historyMode && ['daily', 'winning', 'gift'].includes(effective.kind)) {
    historyMode = effective.kind;
    syncHistoryModePills();
  }
  const result = await invoke('listHistory', effective);
  historyQuery = effective;
  renderHistory(result);
}

async function refreshStatisticsTab() {
  renderHistoryGroupOptions();
  if (!get('history-from').value) setHistoryTodayRange();
  await loadHistory(currentHistoryFilter(1));
}
window.refreshStatisticsTab = refreshStatisticsTab;

for (const pill of document.querySelectorAll('[data-history-mode]')) {
  pill.addEventListener('click', () => {
    if (pill.dataset.historyMode === historyMode || busy) return;
    historyMode = pill.dataset.historyMode;
    syncHistoryModePills();
    void run(pill, null, () => loadHistory(currentHistoryFilter(1)));
  });
}

for (const btn of document.querySelectorAll('[data-history-granularity]')) {
  btn.addEventListener('click', () => {
    if (btn.dataset.historyGranularity === historyGranularity || busy) return;
    historyGranularity = btn.dataset.historyGranularity;
    syncHistoryModePills();
    void run(btn, null, () => loadHistory(currentHistoryFilter(1)));
  });
}

get('history-filter').addEventListener('submit', event => {
  event.preventDefault();
  const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
  void run(submit, null, () => loadHistory(currentHistoryFilter(1)));
});

get('history-today')?.addEventListener('click', event => {
  setHistoryTodayRange();
  void run(event.currentTarget, null, () => loadHistory(currentHistoryFilter(1)));
});

get('history-reset')?.addEventListener('click', event => {
  resetHistory();
  void run(event.currentTarget, null, () => loadHistory(currentHistoryFilter(1)));
});

get('history-page-size')?.addEventListener('change', event => {
  historyPageSize = Number(event.currentTarget.value) || 20;
  if (!authenticated) return;
  void run(event.currentTarget, null, () => loadHistory(currentHistoryFilter(1)));
});

for (const [id, direction] of [['history-prev', -1], ['history-next', 1]]) {
  get(id).addEventListener('click', async () => {
    if (!historyQuery || !historyResult || busy) return;
    await run(get(id), null, () => loadHistory({ ...historyQuery, page: historyResult.page + direction, pageSize: historyPageSize }));
  });
}

setHistoryTodayRange();
syncHistoryModePills();
