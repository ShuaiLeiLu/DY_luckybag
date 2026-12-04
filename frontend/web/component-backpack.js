'use strict';

let backpackAccountFilter = 'all';
let backpackInventories = new Map();
let backpackQueriedAccounts = [];
let selectedBackpackWindowId = null;
let backpackCheckedIds = new Set();
let backpackRoomProbe;
let backpackOpBusy = false;

function backpackNormalizeGiftName(value) {
  return String(value || '')
    .normalize('NFKC')
    .replace(/\s+/g, '')
    .replace(/[（(][^）)]*[）)]$/, '')
    .trim();
}

function backpackGiftFilterNames() {
  return String(get('backpack-gift-filter')?.value || '')
    .split(/[|,，、\n\r]+/)
    .map(name => name.trim())
    .filter(Boolean);
}

function formatBackpackExpiry(sec) {
  const ts = Number(sec) || 0;
  if (ts <= 0) return '长期有效';
  const d = new Date(ts * 1000);
  if (Number.isNaN(d.getTime())) return '长期有效';
  const pad = n => String(n).padStart(2, '0');
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function backpackCleanableGiftCount(inventory, giftNames) {
  const filters = (giftNames || []).map(backpackNormalizeGiftName).filter(Boolean);
  let total = 0;
  for (const gift of inventory?.gifts || []) {
    const count = Number(gift.count) || 0;
    if (count <= 0) continue;
    if (!filters.length) {
      total += count;
      continue;
    }
    const name = backpackNormalizeGiftName(gift.name);
    if (filters.some(filter => name === filter || name.includes(filter) || filter.includes(name))) {
      total += count;
    }
  }
  return total;
}

function backpackHasGift(windowId) {
  const inv = backpackInventories.get(String(windowId));
  return inv?.status === 'success' && (inv.gifts || []).some(g => Number(g.count) > 0);
}

function backpackCheckedAccounts() {
  return backpackQueriedAccounts
    .filter(acc => backpackCheckedIds.has(String(acc.id)) && backpackInventories.get(String(acc.id))?.status === 'success')
    .map(acc => ({ value: String(acc.id), dataset: { windowName: acc.name, groupName: acc.groupName } }));
}

function appendBackpackLog(text, isError = false) {
  const list = get('backpack-room-probe-results');
  if (!list) return;
  const empty = list.querySelector('.backpack-log-empty');
  if (empty) empty.remove();
  const hhmmss = new Date().toLocaleTimeString('zh-CN', { hour12: false });
  const li = ZUI.el('li', { className: isError ? 'is-error' : '', text: `[${hhmmss}] ${text}` });
  list.append(li);
  list.scrollTop = list.scrollHeight;
}

function updateBackpackRunHeader({ total = 0, success = 0, failed = 0, skipped = 0, sentCount = 0, sentDiamonds = 0 } = {}) {
  const summary = get('backpack-clean-summary');
  if (summary) {
    summary.textContent = `共 ${total} 个窗口（成功 ${success} · 失败 ${failed} · 跳过 ${skipped}） 已送出 ${sentCount} 个礼物 · 折合 ${sentDiamonds} 钻`;
  }
  const bar = get('backpack-clean-progress');
  if (bar) {
    const done = success + failed + skipped;
    bar.value = total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 0;
  }
}

function validateBackpackLiveRoomUrl(raw) {
  const url = String(raw || '').trim();
  if (!url) return { error: '请填写直播间地址，例如 https://live.douyin.com/123456' };
  if (!/^https?:\/\/live\.douyin\.com\/\d+/i.test(url) && !/^https?:\/\//i.test(url)) {
    return { error: '请输入有效的抖音直播间地址，例如 https://live.douyin.com/123456' };
  }
  return { url };
}

function syncBackpackCleanControls() {
  const select = get('backpack-query-groups');
  const queryBtn = get('backpack-query-backpack');
  if (queryBtn && select) queryBtn.disabled = busy || [...select.selectedOptions].length === 0;
  const running = Boolean(backpackRoomProbe);
  const startBtn = get('start-backpack-room-probe');
  const stopBtn = get('stop-backpack-room-probe');
  const checkedCount = backpackCheckedAccounts().length;
  if (startBtn) {
    startBtn.hidden = running;
    startBtn.textContent = `开始清空（${checkedCount}）`;
    startBtn.disabled = busy || running || checkedCount === 0;
  }
  if (stopBtn) {
    stopBtn.hidden = !running;
    stopBtn.disabled = Boolean(backpackRoomProbe?.stopping);
  }
}

async function startBackpackClear(accounts, roomUrl, giftNames, closeAfterRun, concurrency) {
  const check = validateBackpackLiveRoomUrl(roomUrl);
  if (check.error) { showToast(check.error, true); return; }
  if (!accounts.length) { showToast('请先查询背包并勾选要清空的窗口', true); return; }
  const runnable = [];
  let skipped = 0;
  for (const acc of accounts) {
    const inv = backpackInventories.get(String(acc.value));
    if (inv?.status !== 'success') {
      skipped++;
      appendBackpackLog(`${acc.dataset.windowName}：未查询成功，已跳过`);
      continue;
    }
    if (backpackCleanableGiftCount(inv, giftNames) <= 0) {
      skipped++;
      appendBackpackLog(`${acc.dataset.windowName}：无匹配礼物，已跳过`);
      continue;
    }
    runnable.push(acc);
  }
  const total = accounts.length;
  updateBackpackRunHeader({ total, skipped });
  if (!runnable.length) {
    showToast(giftNames.length ? '勾选的窗口没有命中指定礼物' : '勾选的窗口暂无可清空礼物', true);
    return;
  }

  const probe = { stopping: false };
  backpackRoomProbe = probe;
  syncBackpackCleanControls();
  get('backpack-clean-panel')?.classList.remove('is-collapsed');

  let next = 0, success = 0, failed = 0, sentCount = 0, sentDiamonds = 0;
  const current = () => authenticated && backpackRoomProbe === probe;

  async function worker() {
    while (current() && !probe.stopping && next < runnable.length) {
      const acc = runnable[next++];
      const name = acc.dataset.windowName;
      appendBackpackLog(`${name}：开始进入直播间送礼…`);
      try {
        const reply = await window.mygo.call('Workspace.ClearBackpackGifts', Number(acc.value), check.url, giftNames, closeAfterRun);
        if (!current()) return;
        const info = unwrap(reply);
        if (info.skipped) {
          skipped++;
          appendBackpackLog(`${name}：${reply.message || '已跳过'}`);
        } else {
          const count = Number(info.clickedCount) || 0;
          const value = Number(info.sentDiamondTotal) || 0;
          sentCount += count;
          sentDiamonds += value;
          success++;
          const gifts = Object.entries(info.sentByGift || {})
            .filter(([, q]) => Number(q) > 0)
            .map(([g, q]) => `${g}×${q}`)
            .join('、');
          appendBackpackLog(`${name}：送出 ${count} 件（折合 ${value} 钻）${gifts ? ' · ' + gifts : ''}`);
        }
      } catch (error) {
        if (!current()) return;
        failed++;
        appendBackpackLog(`${name}：失败 - ${error.message || '未知错误'}`, true);
      }
      updateBackpackRunHeader({ total, success, failed, skipped, sentCount, sentDiamonds });
      if (!probe.stopping) await new Promise(r => setTimeout(r, 500));
    }
  }

  try {
    await Promise.all(Array.from({ length: Math.max(1, Math.min(concurrency, runnable.length)) }, worker));
    if (!current()) return;
    showToast(probe.stopping ? '已停止送礼任务' : `送礼完成：成功 ${success}，失败 ${failed}，送出 ${sentCount} 件`);
  } finally {
    if (backpackRoomProbe === probe) {
      backpackRoomProbe = undefined;
      syncBackpackCleanControls();
    }
  }
}

function renderBackpackGroups() {
  const select = get('backpack-query-groups');
  if (!select) return;
  const savedIds = (() => {
    try { return new Set((JSON.parse(localStorage.getItem('fuqi-backpack-query-groups')) || []).map(String)); }
    catch { return new Set(); }
  })();
  const prev = select.options.length ? new Set([...select.selectedOptions].map(o => o.value)) : savedIds;
  select.replaceChildren(...taskAccountCatalog.map(group =>
    new Option(group.name, String(group.id), false, prev.has(String(group.id)))
  ));
  syncBackpackCleanControls();
}

function aggregateBackpackData() {
  const groups = new Map();
  let totalValue = 0, unknownPriceCount = 0, totalGifts = 0, nextExpiry = Infinity, successCount = 0, failedCount = 0;

  for (const acc of backpackQueriedAccounts) {
    const inv = backpackInventories.get(String(acc.id));
    if (!inv) continue;
    if (inv.status !== 'success') { failedCount++; continue; }
    successCount++;
    for (const gift of inv.gifts || []) {
      const quantity = Number(gift.count);
      if (!Number.isFinite(quantity) || quantity <= 0) continue;
      const key = String(gift.propDefId || gift.giftId || gift.name || gift.key);
      if (!groups.has(key)) {
        const imageList = Array.isArray(gift.imageList) ? gift.imageList.filter(u => typeof u === 'string' && u) : [];
        groups.set(key, { name: gift.name || '未知道具', total: 0, accounts: new Set(), batches: new Map(), price: undefined, imageList });
      }
      const group = groups.get(key);
      if (!group.imageList.length && Array.isArray(gift.imageList) && gift.imageList.length) {
        group.imageList = gift.imageList.filter(u => typeof u === 'string' && u);
      }
      group.total += quantity;
      totalGifts += quantity;
      group.accounts.add(String(acc.id));
      const price = gift.diamondCount;
      const unitValue = Number(price);
      if (price != null && price !== '' && Number.isFinite(unitValue)) {
        totalValue += quantity * unitValue;
        if (group.price === undefined) group.price = unitValue;
      } else {
        unknownPriceCount += quantity;
      }
      const timestamp = Number(gift.nextExpire) || 0;
      if (timestamp > 0) nextExpiry = Math.min(nextExpiry, timestamp);
      group.batches.set(timestamp, (group.batches.get(timestamp) ?? 0) + quantity);
    }
  }
  const items = [...groups.values()].sort((a, b) => b.total - a.total || a.name.localeCompare(b.name, 'zh-CN'));
  return { items, totalValue, unknownPriceCount, totalGifts, nextExpiry, successCount, failedCount };
}

function renderBackpackRightPane() {
  const agg = aggregateBackpackData();
  const kindCountEl = get('backpack-summary-switch-count');
  if (kindCountEl) kindCountEl.textContent = `${agg.items.length} 种`;

  const aggregatePane = get('backpack-aggregate-pane');
  const detailPane = get('backpack-detail-pane');
  if (!aggregatePane || !detailPane) return;

  if (selectedBackpackWindowId === null) {
    aggregatePane.hidden = false;
    detailPane.hidden = true;
    get('backpack-summary-windows').textContent = String(backpackQueriedAccounts.length);
    get('backpack-summary-success').textContent = String(agg.successCount);
    const failedWrap = get('backpack-summary-failed-wrap');
    if (failedWrap) {
      failedWrap.hidden = agg.failedCount === 0;
      get('backpack-summary-failed').textContent = String(agg.failedCount);
    }
    get('backpack-summary-kinds').textContent = String(agg.items.length);
    get('backpack-summary-count').textContent = String(agg.totalGifts);
    get('backpack-summary-value-label').textContent = agg.unknownPriceCount > 0 ? '已知礼物价值' : '礼物总价值';
    get('backpack-summary-value').textContent = `${agg.totalValue} 钻`;
    get('backpack-summary-expiry').textContent = agg.totalGifts === 0
      ? '-'
      : Number.isFinite(agg.nextExpiry) ? formatBackpackExpiry(agg.nextExpiry) : '长期有效';

    const grid = get('task-backpack-gifts');
    if (!agg.items.length) {
      grid.replaceChildren(ZUI.el('p', {
        className: 'empty',
        text: backpackQueriedAccounts.length ? '查询窗口暂无背包礼物' : '选择窗口分组后点击“查询背包”',
      }));
      return;
    }
    const giftIconNode = (imageUrl, name) => {
      if (typeof imageUrl === 'string' && /^https?:\/\//i.test(imageUrl)) {
        const wrap = ZUI.el('span', { className: 'backpack-gift-card__icon' });
        const img = ZUI.el('img', {
          className: 'backpack-gift-card__img',
          src: imageUrl,
          alt: name || '礼物',
          attrs: { loading: 'lazy', referrerpolicy: 'no-referrer' },
          on: { error: () => wrap.replaceChildren('礼') },
        });
        wrap.append(img);
        return wrap;
      }
      return ZUI.el('span', { className: 'backpack-gift-card__icon', text: '礼' });
    };
    grid.replaceChildren(...agg.items.map(item => {
      const batches = ZUI.el('ul', { className: 'backpack-gift-card__batches' });
      for (const [ts, count] of [...item.batches].sort(([a], [b]) => (a || Infinity) - (b || Infinity))) {
        batches.append(ZUI.el('li', { text: `${formatBackpackExpiry(ts)} ×${count}` }));
      }
      return ZUI.el('li', { className: 'backpack-gift-card' },
        ZUI.el('div', { className: 'backpack-gift-card__head' },
          giftIconNode(item.imageList?.[0], item.name),
          ZUI.el('div', { className: 'backpack-gift-card__title' },
            ZUI.el('strong', { text: item.name }),
            ZUI.el('small', { text: item.price === undefined ? '价值未知' : item.price === 0 ? '免费' : `${item.price} 钻` })
          ),
          ZUI.el('strong', { className: 'backpack-gift-card__qty', text: `×${item.total}` })
        ),
        ZUI.el('div', { className: 'backpack-gift-card__sub', text: `来自 ${item.accounts.size} 个账号 · 小计 ${item.price ? item.price * item.total : 0} 钻` }),
        batches
      );
    }));
    return;
  }

  aggregatePane.hidden = true;
  detailPane.hidden = false;
  const acc = backpackQueriedAccounts.find(a => String(a.id) === String(selectedBackpackWindowId));
  if (!acc) {
    selectedBackpackWindowId = null;
    renderBackpackRightPane();
    return;
  }
  const inv = backpackInventories.get(String(acc.id));
  get('backpack-detail-title').textContent = `窗口：${acc.name} · 序号：#${acc.seq} · 分组：${acc.groupName}`;
  const statusTag = get('backpack-detail-status');
  statusTag.className = 'status-tag ' + (inv?.status === 'success' ? 'status-tag--running' : 'status-tag--error');
  statusTag.textContent = inv?.status === 'success' ? '查询成功' : '查询失败';
  get('backpack-detail-wallet').textContent = `钱包钻石 ${inv?.diamonds ?? 0}`;

  const body = get('backpack-detail-gifts');
  if (inv?.status !== 'success') {
    body.replaceChildren(ZUI.el('p', {
      className: 'empty message',
      dataset: { error: 'true' },
      text: inv?.message || '该窗口背包查询失败',
    }));
    return;
  }
  const gifts = (inv.gifts || []).filter(g => Number(g.count) > 0);
  if (!gifts.length) {
    body.replaceChildren(ZUI.el('p', { className: 'empty', text: '该账号暂无礼物' }));
    return;
  }
  body.replaceChildren(...gifts.map(gift => {
    const price = gift.diamondCount == null ? '价值未知' : Number(gift.diamondCount) === 0 ? '免费' : `${gift.diamondCount} 钻`;
    const imageUrl = Array.isArray(gift.imageList) ? gift.imageList[0] : '';
    const iconEl = typeof imageUrl === 'string' && /^https?:\/\//i.test(imageUrl)
      ? (() => {
          const wrap = ZUI.el('span', { className: 'backpack-gift-card__icon' });
          wrap.append(ZUI.el('img', {
            className: 'backpack-gift-card__img',
            src: imageUrl,
            alt: gift.name || '礼物',
            attrs: { loading: 'lazy', referrerpolicy: 'no-referrer' },
            on: { error: () => wrap.replaceChildren('礼') },
          }));
          return wrap;
        })()
      : ZUI.el('span', { className: 'backpack-gift-card__icon', text: '礼' });
    return ZUI.el('li', { className: 'backpack-gift-card' },
      ZUI.el('div', { className: 'backpack-gift-card__head' },
        iconEl,
        ZUI.el('div', { className: 'backpack-gift-card__title' },
          ZUI.el('strong', { text: gift.name || '未知道具' }),
          ZUI.el('small', { text: `${price} · ${formatBackpackExpiry(gift.nextExpire)}` })
        ),
        ZUI.el('strong', { className: 'backpack-gift-card__qty', text: `×${gift.count}` })
      )
    );
  }));
}

function renderBackpackAccounts() {
  renderBackpackGroups();
  const list = get('backpack-account-list');
  if (!list) return;

  const allQueryable = backpackQueriedAccounts.filter(acc => backpackInventories.get(String(acc.id))?.status === 'success');
  const giftAccounts = backpackQueriedAccounts.filter(acc => backpackHasGift(acc.id));
  get('backpack-account-tab-all-text').textContent = `全部（${backpackQueriedAccounts.length}）`;
  get('backpack-account-tab-gifts-text').textContent = `有礼物（${giftAccounts.length}）`;

  const checkAll = get('backpack-check-all');
  if (checkAll) {
    const checkedAll = allQueryable.filter(a => backpackCheckedIds.has(String(a.id))).length;
    checkAll.disabled = allQueryable.length === 0;
    checkAll.checked = allQueryable.length > 0 && checkedAll === allQueryable.length;
    checkAll.indeterminate = checkedAll > 0 && checkedAll < allQueryable.length;
  }
  const checkGifts = get('backpack-check-gifts');
  if (checkGifts) {
    const checkedGifts = giftAccounts.filter(a => backpackCheckedIds.has(String(a.id))).length;
    checkGifts.disabled = giftAccounts.length === 0;
    checkGifts.checked = giftAccounts.length > 0 && checkedGifts === giftAccounts.length;
    checkGifts.indeterminate = checkedGifts > 0 && checkedGifts < giftAccounts.length;
  }

  get('backpack-summary-switch')?.classList.toggle('is-active', selectedBackpackWindowId === null);

  if (!backpackQueriedAccounts.length) {
    list.replaceChildren(ZUI.el('p', { className: 'empty', text: '选择窗口分组后点击“查询背包”' }));
    renderBackpackRightPane();
    syncBackpackCleanControls();
    return;
  }

  const visible = backpackAccountFilter === 'gifts' ? giftAccounts : backpackQueriedAccounts;
  if (!visible.length) {
    list.replaceChildren(ZUI.el('p', { className: 'empty', text: '当前筛选下没有账号' }));
    renderBackpackRightPane();
    syncBackpackCleanControls();
    return;
  }

  list.replaceChildren(...visible.map(acc => {
    const inv = backpackInventories.get(String(acc.id));
    const failed = inv?.status !== 'success';
    const totalCount = failed ? 0 : (inv.gifts || []).reduce((s, g) => s + (Number(g.count) || 0), 0);
    const cb = ZUI.el('input', {
      type: 'checkbox',
      name: 'backpack-account-window',
      value: String(acc.id),
      disabled: failed,
      checked: !failed && backpackCheckedIds.has(String(acc.id)),
      on: {
        click: e => e.stopPropagation(),
        change: () => {
          if (cb.checked) backpackCheckedIds.add(String(acc.id));
          else backpackCheckedIds.delete(String(acc.id));
          renderBackpackAccounts();
        },
      },
    });
    const btn = ZUI.el('button', {
      type: 'button',
      className: 'backpack-sidebar-item__btn',
      on: {
        click: () => {
          selectedBackpackWindowId = acc.id;
          renderBackpackAccounts();
        },
      },
    },
      ZUI.el('span', { className: 'backpack-sidebar-item__seq', text: `#${acc.seq}` }),
      ZUI.el('span', { className: 'backpack-sidebar-item__meta' },
        ZUI.el('strong', { text: acc.name }),
        ZUI.el('small', { text: acc.groupName })
      ),
      ZUI.el('span', { className: `backpack-account-badge${failed ? ' is-error' : ''}`, text: failed ? '-' : `${totalCount} 件` })
    );
    return ZUI.el('div', {
      className: `backpack-sidebar-item${String(selectedBackpackWindowId) === String(acc.id) ? ' is-active' : ''}`,
    }, cb, btn);
  }));

  renderBackpackRightPane();
  syncBackpackCleanControls();
}

async function queryBackpackForAccounts(accounts, preserveExisting = false) {
  if (!preserveExisting) {
    backpackInventories = new Map();
    backpackQueriedAccounts = accounts;
    backpackCheckedIds.clear();
    selectedBackpackWindowId = null;
  }
  const filterNames = backpackGiftFilterNames();
  for (const [idx, acc] of accounts.entries()) {
    appendBackpackLog(`正在查询窗口 ${acc.name} (${idx + 1}/${accounts.length})…`);
    try {
      const inv = unwrap(await window.mygo.call('Workspace.ReadAccountBackpack', Number(acc.id)));
      if (!authenticated) return;
      const gifts = Array.isArray(inv.gifts) ? inv.gifts : [];
      const record = { diamonds: inv.diamonds ?? 0, gifts, status: 'success' };
      backpackInventories.set(String(acc.id), record);
      if (backpackCleanableGiftCount(record, filterNames) > 0) backpackCheckedIds.add(String(acc.id));
      else backpackCheckedIds.delete(String(acc.id));
    } catch (error) {
      if (!authenticated) return;
      backpackInventories.set(String(acc.id), { diamonds: 0, gifts: [], status: 'error', message: error.message });
      backpackCheckedIds.delete(String(acc.id));
      appendBackpackLog(`${acc.name}：查询失败 - ${error.message}`, true);
    }
    renderBackpackAccounts();
  }
  showToast(`背包查询完成（共 ${accounts.length} 个窗口）`);
}

async function runBackpackAction(button, fn) {
  if (backpackOpBusy) return;
  backpackOpBusy = true;
  if (button) button.disabled = true;
  try {
    await fn();
  } catch (error) {
    if (authenticated) showToast(error.message || '操作失败', true);
  } finally {
    backpackOpBusy = false;
    if (button) button.disabled = false;
    syncBackpackCleanControls();
  }
}

function resetBackpackView() {
  backpackRoomProbe = undefined;
  backpackAccountFilter = 'all';
  backpackInventories = new Map();
  backpackQueriedAccounts = [];
  selectedBackpackWindowId = null;
  backpackCheckedIds = new Set();
  get('backpack-room-probe-form')?.reset();
  get('backpack-room-probe-results')?.replaceChildren(
    ZUI.el('li', { className: 'backpack-log-empty muted', text: '等待开始…' })
  );
  renderBackpackAccounts();
}

(function mountBackpackView() {
  const { el, Button, Switch, StatusBadge } = ZUI;
  const host = get('backpack');
  if (!host) return;

  const toolbarForm = el('form', {
    id: 'backpack-room-probe-form',
    className: 'backpack-unified-toolbar',
    on: {
      submit: event => {
        event.preventDefault();
        const accounts = backpackCheckedAccounts();
        if (accounts.length === 0 || busy) return;
        const button = get('start-backpack-room-probe');
        const roomUrl = get('backpack-room-probe-url').value.trim();
        const giftNames = backpackGiftFilterNames();
        const closeAfterRun = get('backpack-room-probe-close').checked;
        const concurrency = Math.min(accounts.length, 20, get('backpack-room-probe-concurrency').valueAsNumber || 3);
        void runBackpackAction(button, () => startBackpackClear(accounts, roomUrl, giftNames, closeAfterRun, concurrency));
      },
    },
  },
    el('div', { className: 'mac-toolbar backpack-toolbar__left' },
      el('h2', { className: 'mac-toolbar__title', text: '我的背包' }),
      el('label', { className: 'backpack-group-picker' }, '分组',
        el('select', {
          id: 'backpack-query-groups',
          multiple: true,
          size: 1,
          title: '请选择窗口分组',
          on: {
            change: () => {
              try {
                const ids = [...get('backpack-query-groups').selectedOptions].map(o => o.value);
                localStorage.setItem('fuqi-backpack-query-groups', JSON.stringify(ids));
              } catch { /* ignore */ }
              syncBackpackCleanControls();
            },
          },
        })
      ),
      Button({
        id: 'backpack-query-backpack',
        label: '查询背包',
        variant: 'primary',
        size: 'sm',
        disabled: true,
        onClick: event => {
          const groupIds = new Set([...get('backpack-query-groups').selectedOptions].map(o => String(o.value)));
          if (!groupIds.size || backpackOpBusy) return;
          const accounts = [];
          let seq = 1;
          for (const group of taskAccountCatalog) {
            if (!groupIds.has(String(group.id))) continue;
            for (const win of group.windows || []) {
              const actualSeq = Number(win.seq) > 0 ? Number(win.seq) : seq;
              seq++;
              accounts.push({ id: win.id, seq: actualSeq, name: win.name, groupId: group.id, groupName: group.name });
            }
          }
          if (!accounts.length) { showToast('所选分组暂无窗口', true); return; }
          void runBackpackAction(event.currentTarget, () => queryBackpackForAccounts(accounts, false));
        },
      })
    ),
    el('div', { className: 'backpack-toolbar__right' },
      el('label', {}, '礼物名称', el('input', { id: 'backpack-gift-filter', placeholder: '多个用 | 分隔；留空=全部免费礼物' })),
      el('label', {}, '并发', el('input', { id: 'backpack-room-probe-concurrency', type: 'number', min: '1', max: '20', value: '3', required: true })),
      el('label', { className: 'backpack-room-field' }, '直播间', el('input', { id: 'backpack-room-probe-url', placeholder: 'https://live.douyin.com/123456' })),
      el('label', { className: 'checkbox-row' },
        Switch({ id: 'backpack-room-probe-close', checked: true }),
        el('span', { text: '跑完关闭窗口' })
      ),
      Button({ id: 'start-backpack-room-probe', type: 'submit', label: '开始清空（0）', variant: 'secondary', disabled: true }),
      Button({
        id: 'stop-backpack-room-probe',
        label: '停止',
        variant: 'danger',
        size: 'sm',
        hidden: true,
        onClick: () => {
          if (!backpackRoomProbe || backpackRoomProbe.stopping) return;
          backpackRoomProbe.stopping = true;
          get('stop-backpack-room-probe').disabled = true;
          showToast('正在停止送礼任务…');
        },
      })
    )
  );

  const sidebar = el('aside', { className: 'backpack-account-panel' },
    el('div', { className: 'backpack-sidebar__title', text: '查看范围' }),
    el('button', {
      id: 'backpack-summary-switch',
      type: 'button',
      className: 'backpack-summary-switch is-active',
      on: {
        click: () => {
          selectedBackpackWindowId = null;
          renderBackpackAccounts();
        },
      },
    },
      el('span', { text: '全部窗口礼物' }),
      el('strong', { id: 'backpack-summary-switch-count', text: '0 种' })
    ),
    el('div', { className: 'backpack-account-tabs', attrs: { role: 'tablist', 'aria-label': '背包账号筛选' } },
      el('button', {
        id: 'backpack-account-tab-all',
        type: 'button',
        className: 'backpack-account-tab is-active',
        dataset: { backpackFilter: 'all' },
        attrs: { 'aria-selected': 'true' },
      },
        el('input', {
          id: 'backpack-check-all',
          type: 'checkbox',
          disabled: true,
          attrs: { 'aria-label': '全选全部窗口' },
          on: {
            change: event => {
              const targets = backpackQueriedAccounts.filter(a => backpackInventories.get(String(a.id))?.status === 'success');
              for (const acc of targets) {
                if (event.currentTarget.checked) backpackCheckedIds.add(String(acc.id));
                else backpackCheckedIds.delete(String(acc.id));
              }
              renderBackpackAccounts();
            },
          },
        }),
        el('span', { id: 'backpack-account-tab-all-text', text: '全部（0）' })
      ),
      el('button', {
        id: 'backpack-account-tab-gifts',
        type: 'button',
        className: 'backpack-account-tab',
        dataset: { backpackFilter: 'gifts' },
        attrs: { 'aria-selected': 'false' },
      },
        el('input', {
          id: 'backpack-check-gifts',
          type: 'checkbox',
          disabled: true,
          attrs: { 'aria-label': '全选有礼物窗口' },
          on: {
            change: event => {
              const targets = backpackQueriedAccounts.filter(a => backpackHasGift(a.id));
              for (const acc of targets) {
                if (event.currentTarget.checked) backpackCheckedIds.add(String(acc.id));
                else backpackCheckedIds.delete(String(acc.id));
              }
              renderBackpackAccounts();
            },
          },
        }),
        el('span', { id: 'backpack-account-tab-gifts-text', text: '有礼物（0）' })
      )
    ),
    el('div', { id: 'backpack-account-list', className: 'account-list', attrs: { role: 'group', 'aria-label': '已查询窗口' } })
  );

  const selectedAccount = () => backpackQueriedAccounts.find(a => String(a.id) === String(selectedBackpackWindowId));
  const content = el('div', { className: 'backpack-content' },
    el('div', { id: 'backpack-aggregate-pane' },
      el('div', { className: 'backpack-summary-grid', attrs: { 'aria-label': '背包查询汇总' } },
        el('div', {}, el('span', { text: '窗口' }), el('strong', { id: 'backpack-summary-windows', text: '0' })),
        el('div', {}, el('span', { text: '查询成功' }), el('strong', { id: 'backpack-summary-success', text: '0' })),
        el('div', { id: 'backpack-summary-failed-wrap', hidden: true }, el('span', { text: '查询失败' }), el('strong', { id: 'backpack-summary-failed', text: '0' })),
        el('div', {}, el('span', { text: '礼物种类' }), el('strong', { id: 'backpack-summary-kinds', text: '0' })),
        el('div', {}, el('span', { text: '礼物总数' }), el('strong', { id: 'backpack-summary-count', text: '0' })),
        el('div', {}, el('span', { id: 'backpack-summary-value-label', text: '礼物总价值' }), el('strong', { id: 'backpack-summary-value', text: '0 钻' })),
        el('div', {}, el('span', { text: '最近到期' }), el('strong', { id: 'backpack-summary-expiry', text: '-' }))
      ),
      el('div', { className: 'backpack-section-header' }, el('strong', { text: '全部礼物' })),
      el('ul', { id: 'task-backpack-gifts', className: 'backpack-gift-grid', attrs: { 'aria-label': '礼物汇总' } })
    ),
    el('div', { id: 'backpack-detail-pane', hidden: true },
      el('div', { className: 'backpack-detail-header' },
        el('div', { className: 'backpack-detail-header__left' },
          el('strong', { id: 'backpack-detail-title', text: '窗口详情' }),
          StatusBadge({ id: 'backpack-detail-status', text: '查询成功' }),
          Button({
            id: 'backpack-detail-requery', label: '重新查询该窗口', size: 'xs',
            onClick: event => {
              const acc = selectedAccount();
              if (!acc || backpackOpBusy) return;
              void runBackpackAction(event.currentTarget, () => queryBackpackForAccounts([acc], true));
            },
          })
        ),
        el('div', { className: 'backpack-detail-header__right' },
          el('strong', { id: 'backpack-detail-wallet', text: '钱包钻石 0' }),
          Button({
            id: 'backpack-detail-open-window', label: '打开窗口', size: 'xs',
            onClick: event => {
              const acc = selectedAccount();
              if (!acc) return;
              void runBackpackAction(event.currentTarget, async () => {
                const info = unwrap(await window.mygo.call('Workspace.OpenAccountPage', Number(acc.id), 'https://www.douyin.com/user/self'));
                if (info?.success !== true) throw new Error(info?.msg || info?.message || '打开窗口失败');
                showToast(`窗口「${acc.name}」已打开`);
              });
            },
          }),
          Button({
            id: 'backpack-detail-open-room', label: '打开直播间', size: 'xs',
            onClick: event => {
              const acc = selectedAccount();
              if (!acc) return;
              const check = validateBackpackLiveRoomUrl(get('backpack-room-probe-url').value);
              if (check.error) { showToast(check.error, true); return; }
              void runBackpackAction(event.currentTarget, async () => {
                const info = unwrap(await window.mygo.call('Workspace.OpenAccountRoom', Number(acc.id), check.url));
                if (info?.success !== true) throw new Error(info?.msg || info?.message || '打开直播间失败');
                showToast(`窗口「${acc.name}」已打开直播间`);
              });
            },
          }),
          Button({
            id: 'backpack-detail-clean-single', label: '清空该窗口礼物', size: 'xs', variant: 'danger',
            onClick: event => {
              const acc = selectedAccount();
              if (!acc || backpackOpBusy) return;
              void runBackpackAction(event.currentTarget, () => startBackpackClear(
                [{ value: String(acc.id), dataset: { windowName: acc.name, groupName: acc.groupName } }],
                get('backpack-room-probe-url').value.trim(), backpackGiftFilterNames(), get('backpack-room-probe-close').checked, 1
              ));
            },
          })
        )
      ),
      el('ul', { id: 'backpack-detail-gifts', className: 'backpack-gift-grid', attrs: { 'aria-label': '单窗口礼物列表' } })
    )
  );

  const cleanPanel = el('div', { id: 'backpack-clean-panel', className: 'backpack-clean-panel is-collapsed' },
    el('div', { className: 'backpack-clean-panel__header' },
      Button({
        id: 'backpack-clean-toggle',
        label: '送礼执行记录',
        size: 'xs',
        onClick: () => get('backpack-clean-panel')?.classList.toggle('is-collapsed'),
      }),
      el('progress', { id: 'backpack-clean-progress', max: '100', value: '0' }),
      el('span', { id: 'backpack-clean-summary', className: 'muted', text: '共 0 个窗口（成功 0 · 失败 0 · 跳过 0） 已送出 0 个礼物 · 折合 0 钻' })
    ),
    el('ul', { id: 'backpack-room-probe-results', className: 'backpack-clean-log' },
      el('li', { className: 'backpack-log-empty muted', text: '等待开始…' })
    )
  );

  host.replaceChildren(toolbarForm, el('div', { className: 'backpack-workspace' }, sidebar, content), cleanPanel);

  for (const button of document.querySelectorAll('[data-backpack-filter]')) {
    button.addEventListener('click', event => {
      if (event.target.matches('input[type="checkbox"]')) return;
      backpackAccountFilter = button.dataset.backpackFilter;
      for (const item of document.querySelectorAll('[data-backpack-filter]')) {
        item.classList.toggle('is-active', item === button);
        item.setAttribute('aria-selected', String(item === button));
      }
      renderBackpackAccounts();
    });
  }

  renderBackpackGroups();
  renderBackpackAccounts();
  ZApp.onView('backpack', {
    onEnter() {
      if (typeof refreshTaskAccounts === 'function') void refreshTaskAccounts();
    },
  });
  ZApp.registerReset(resetBackpackView);
})();
