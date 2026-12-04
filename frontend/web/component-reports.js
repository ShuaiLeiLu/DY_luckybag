'use strict';

let historyQuery;
let historyResult;
let historyMode = 'daily';
let historyGranularity = 'daily';
let historySortField = '';
let historySortOrder = '';
let historyPageSize = 20;

function shanghaiTodayString() {
  return new Intl.DateTimeFormat('sv-SE', { timeZone: 'Asia/Shanghai' }).format(new Date());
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
  if (get('history-from')) get('history-from').value = today;
  if (get('history-through')) get('history-through').value = today;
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
      ['红包参与', 'redpacket_participation_count'],
      ['红包中奖', 'redpacket_win_count'],
      ['红包中奖率', 'redpacket_win_rate'],
      ['红包获得', 'redpacket_earned_diamonds'],
      ['红包消耗', 'redpacket_spent_diamonds'],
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

function renderHistoryFooter(result) {
  const footerSummary = get('history-footer-summary');
  if (!footerSummary) return;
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
  const jump = get('history-jump-input');
  if (jump) {
    jump.disabled = !result || pages <= 1;
    jump.max = String(pages);
    jump.placeholder = String(page);
    jump.value = '';
  }
}

function renderHistory(result) {
  historyResult = result;
  renderHistoryHeaders();
  renderDailyOverviewCards(result?.dailyOverview);

  const rows = get('history-rows');
  if (!rows) return;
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
      winCell.append(
        ZUI.el('strong', { text: winTitle }),
        ZUI.el('div', { className: 'muted', text: record.group || d.group_name || '-' })
      );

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
      typeCell.append(ZUI.StatusBadge({ text: isRed ? '红包' : '福袋' }));
      appendCell(row, d.participation_command || d.command || '-');
      const prizeName = d.prize_name || record.item || '-';
      const count = d.prize_count ?? record.quantity ?? 1;
      appendCell(row, `${prizeName} × ${count}`);
      appendCell(row, [d.room_title, d.web_rid].filter(Boolean).join(' · ') || d.room_id || '-');
      const anchorCell = row.insertCell();
      const anchorUrl = typeof d.anchor_home_url === 'string' && /^https?:\/\//i.test(d.anchor_home_url) ? d.anchor_home_url : '';
      if (anchorUrl) {
        anchorCell.append(ZUI.el('a', {
          className: 'anchor-link',
          href: anchorUrl,
          title: `打开主播【${d.anchor_name || ''}】的主页`,
          attrs: { target: '_blank', rel: 'noreferrer' },
          text: d.anchor_name || '主播主页',
        }));
      } else {
        anchorCell.textContent = d.anchor_name || '-';
      }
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
      const giftQty = d.gift_count ?? record.quantity ?? 1;
      const giftId = d.gift_id ? String(d.gift_id) : '';
      const giftCell = row.insertCell();
      const giftWrap = ZUI.el('div', { className: 'gift-cell' });
      const giftImgUrl = typeof d.gift_image_url === 'string' && /^https?:\/\//i.test(d.gift_image_url) ? d.gift_image_url : '';
      if (giftImgUrl) {
        const img = ZUI.el('img', {
          className: 'gift-cell__icon',
          src: giftImgUrl,
          alt: giftName,
          attrs: { loading: 'lazy', referrerpolicy: 'no-referrer' },
          on: { error: () => img.replaceWith(ZUI.el('span', { className: 'gift-cell__fallback', text: '礼' })) },
        });
        giftWrap.append(img);
      } else {
        giftWrap.append(ZUI.el('span', {
          className: 'gift-cell__fallback',
          dataset: giftId ? { missingGiftImage: giftId, giftName } : {},
          text: '礼',
        }));
      }
      giftWrap.append(ZUI.el('span', { text: `${giftName} × ${giftQty}` }));
      giftCell.append(giftWrap);
      appendCell(row, d.unit_diamond != null ? `${d.unit_diamond} 钻` : '未知', 'col-num');
      appendCell(row, [d.room_title, d.web_rid].filter(Boolean).join(' · ') || d.room_id || '-');
      const anchorCell = row.insertCell();
      const anchorUrl = typeof d.anchor_home_url === 'string' && /^https?:\/\//i.test(d.anchor_home_url) ? d.anchor_home_url : '';
      if (anchorUrl) {
        anchorCell.append(ZUI.el('a', {
          className: 'anchor-link',
          href: anchorUrl,
          title: `打开主播【${d.anchor_name || ''}】的主页`,
          attrs: { target: '_blank', rel: 'noreferrer' },
          text: d.anchor_name || '主播主页',
        }));
      } else {
        anchorCell.textContent = d.anchor_name || '-';
      }
      appendCell(row, formatDateTimeBeijing(d.send_date ? Number(d.send_date) : record.occurredAt));
      appendCell(row, d.account_nickname || d.account_code || '-');
    }
    const missingNodes = [...rows.querySelectorAll('[data-missing-gift-image]')];
    const missingIds = [...new Set(missingNodes.map(n => n.dataset.missingGiftImage).filter(Boolean))];
    if (missingIds.length) {
      void (async () => {
        try {
          const map = unwrap(await window.mygo.call('Workspace.GetGiftImages', missingIds));
          if (!map || typeof map !== 'object') return;
          for (const node of missingNodes) {
            const url = map[node.dataset.missingGiftImage];
            if (!url || !/^https?:\/\//i.test(url) || !node.isConnected) continue;
            const img = ZUI.el('img', {
              className: 'gift-cell__icon',
              src: url,
              alt: node.dataset.giftName || '礼物',
              attrs: { loading: 'lazy', referrerpolicy: 'no-referrer' },
              on: { error: () => img.replaceWith(ZUI.el('span', { className: 'gift-cell__fallback', text: '礼' })) },
            });
            node.replaceWith(img);
          }
        } catch { /* ignore */ }
      })();
    }
  }

  renderHistoryFooter(result);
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

(function mountReportsView() {
  const { el, Button, SegmentedControl, KpiStrip } = ZUI;
  const host = get('history');
  if (!host) return;

  const modeSwitcher = SegmentedControl({
    ariaLabel: '统计视图切换',
    datasetKey: 'historyMode',
    value: 'daily',
    items: [
      { value: 'daily', label: '数据' },
      { value: 'winning', label: '中奖' },
      { value: 'gift', label: '送礼' },
    ],
    onChange: (val, btn) => {
      if (val === historyMode || busy) return;
      historyMode = val;
      syncHistoryModePills();
      void run(btn, null, () => loadHistory(currentHistoryFilter(1)));
    },
  });

  const granularitySwitcher = SegmentedControl({
    ariaLabel: '统计粒度',
    datasetKey: 'historyGranularity',
    value: 'daily',
    items: [
      { value: 'daily', label: '按日期' },
      { value: 'account', label: '按账号' },
    ],
    onChange: (val, btn) => {
      if (val === historyGranularity || busy) return;
      historyGranularity = val;
      syncHistoryModePills();
      void run(btn, null, () => loadHistory(currentHistoryFilter(1)));
    },
  });

  const toolbar = el('div', { className: 'mac-toolbar' },
    el('h2', { id: 'history-title', className: 'mac-toolbar__title', text: '统计' }),
    modeSwitcher
  );

  const filterBar = el('div', { className: 'query-toolbar' },
    el('form', {
      id: 'history-filter',
      className: 'query-form',
      on: {
        submit: event => {
          event.preventDefault();
          const submit = event.submitter ?? event.currentTarget.querySelector('[type=submit]');
          void run(submit, null, () => loadHistory(currentHistoryFilter(1)));
        },
      },
    },
      el('label', { className: 'query-item' },
        el('span', { className: 'query-item__label', text: '分组' }),
        el('select', { id: 'history-groups', multiple: true, size: 1, title: '全部分组' })
      ),
      el('label', { className: 'query-item' },
        el('span', { className: 'query-item__label', text: '窗口' }),
        el('input', { id: 'history-window', placeholder: '窗口名称（精确）', attrs: { maxlength: '120' } })
      ),
      el('label', { className: 'query-item' },
        el('span', { className: 'query-item__label', text: '日期' }),
        el('input', { id: 'history-from', type: 'date', min: '1970-01-01', max: '9998-12-31', attrs: { 'aria-label': '开始日期' } }),
        el('span', { className: 'date-sep', text: '–' }),
        el('input', { id: 'history-through', type: 'date', min: '1970-01-01', max: '9998-12-31', attrs: { 'aria-label': '结束日期' } })
      ),
      el('div', { id: 'history-granularity-wrap', className: 'query-item' },
        el('span', { className: 'query-item__label', text: '统计粒度' }),
        granularitySwitcher
      ),
      el('label', { id: 'history-keyword-wrap', className: 'query-item', hidden: true },
        el('span', { className: 'query-item__label', text: '关键词' }),
        el('input', { id: 'history-keyword', placeholder: '奖品/直播间/主播', attrs: { maxlength: '120' } })
      ),
      el('div', { className: 'query-actions' },
        Button({ type: 'submit', label: '查询', variant: 'primary', size: 'sm' }),
        Button({
          id: 'history-today',
          label: '今日',
          size: 'sm',
          onClick: event => {
            setHistoryTodayRange();
            void run(event.currentTarget, null, () => loadHistory(currentHistoryFilter(1)));
          },
        }),
        Button({
          id: 'history-reset',
          label: '重置',
          size: 'sm',
          onClick: event => {
            resetHistory();
            void run(event.currentTarget, null, () => loadHistory(currentHistoryFilter(1)));
          },
        })
      )
    )
  );

  const kpiStrip = KpiStrip({
    id: 'daily-statistics',
    ariaLabel: '汇总概览',
    className: 'summary-overview',
    cells: [
      { label: '账号数', valueId: 'kpi-accounts' },
      { label: '参与次数', valueId: 'kpi-participations' },
      { label: '中奖次数', valueId: 'kpi-wins' },
      { label: '中奖率', valueId: 'kpi-win-rate', initial: '0.00%' },
      { label: '钱包钻石', valueId: 'kpi-wallet' },
      { label: '获得钻石', valueId: 'kpi-earned' },
      { label: '消耗钻石', valueId: 'kpi-spent' },
      { label: '净收益', valueId: 'kpi-net', valueClass: 'net-nonloss' },
    ],
  });
  // Keep KPI strip as direct 8-col grid rather than nested grid wrapper
  kpiStrip.replaceChildren(...kpiStrip.firstElementChild.children);

  const tablePanel = el('div', { className: 'table-panel' },
    el('div', { className: 'table-content' },
      el('div', { id: 'history-results', className: 'history-table' },
        el('table', { className: 'mac-table ag-table', attrs: { 'aria-label': '统计明细表' } },
          el('thead', { id: 'history-thead' }),
          el('tbody', { id: 'history-rows' })
        )
      )
    ),
    el('div', { className: 'table-footer' },
      el('div', { id: 'history-footer-summary', className: 'footer-summary' }),
      el('div', { id: 'history-nav', className: 'footer-pager' },
        el('select', {
          id: 'history-page-size',
          attrs: { 'aria-label': '每页条数' },
          on: {
            change: event => {
              historyPageSize = Number(event.currentTarget.value) || 20;
              if (!authenticated) return;
              void run(event.currentTarget, null, () => loadHistory(currentHistoryFilter(1)));
            },
          },
        },
          el('option', { value: '10', text: '10 条/页' }),
          el('option', { value: '20', selected: true, text: '20 条/页' }),
          el('option', { value: '50', text: '50 条/页' }),
          el('option', { value: '100', text: '100 条/页' })
        ),
        Button({
          id: 'history-prev',
          label: '上一页',
          size: 'xs',
          disabled: true,
          onClick: async () => {
            if (!historyQuery || !historyResult || busy) return;
            await run(get('history-prev'), null, () => loadHistory({ ...historyQuery, page: historyResult.page - 1, pageSize: historyPageSize }));
          },
        }),
        el('span', { id: 'history-page', className: 'page-hint', text: '1 / 1 页' }),
        Button({
          id: 'history-next',
          label: '下一页',
          size: 'xs',
          disabled: true,
          onClick: async () => {
            if (!historyQuery || !historyResult || busy) return;
            await run(get('history-next'), null, () => loadHistory({ ...historyQuery, page: historyResult.page + 1, pageSize: historyPageSize }));
          },
        }),
        el('label', { className: 'footer-pager__jump' },
          el('span', { text: '跳至' }),
          el('input', {
            id: 'history-jump-input',
            type: 'number',
            min: '1',
            step: '1',
            disabled: true,
            attrs: { 'aria-label': '跳转页码' },
            on: {
              keydown: event => {
                if (event.key !== 'Enter') return;
                event.preventDefault();
                if (!historyQuery || !historyResult || busy) return;
                const total = historyResult.total ?? 0;
                const pageSize = historyResult.pageSize ?? historyPageSize;
                const pages = Math.max(1, Math.ceil(total / pageSize));
                const target = Math.max(1, Math.min(pages, Math.floor(event.currentTarget.valueAsNumber || 0)));
                if (!target || target === historyResult.page) { event.currentTarget.value = ''; return; }
                void run(event.currentTarget, null, () => loadHistory({ ...historyQuery, page: target, pageSize: historyPageSize }));
              },
            },
          }),
          el('span', { text: '页' })
        ),
        el('span', { id: 'history-total-count', className: 'muted', text: '共 0 条' })
      )
    )
  );

  host.replaceChildren(toolbar, filterBar, kpiStrip, tablePanel);

  setHistoryTodayRange();
  syncHistoryModePills();
  ZApp.onView('history', { onEnter: () => void refreshStatisticsTab() });
  ZApp.registerReset(resetHistory);
})();
