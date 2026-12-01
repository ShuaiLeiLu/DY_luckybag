'use strict';

let backpackAccountFilter = 'all';
let backpackInventories = new Map();
let backpackGroupIds = new Set();

function backpackNormalizeGiftName(value) {
  return String(value || '')
    .normalize('NFKC')
    .replace(/\s+/g, '')
    .replace(/[（(][^）)]*[）)]$/, '')
    .trim();
}

function backpackGiftFilterNames() {
  return String(get('backpack-gift-filter').value || '')
    .split(/[|,，、\n\r]+/)
    .map(name => name.trim())
    .filter(Boolean);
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

function backpackClearPlan(accounts, giftNames, probeOnly) {
  const rows = accounts.map(account => {
    const inventory = backpackInventories.get(String(account.value));
    return {
      account,
      inventory,
      cleanable: inventory?.status === 'success' ? backpackCleanableGiftCount(inventory, giftNames) : 0,
    };
  });
  const successful = rows.filter(item => item.inventory?.status === 'success');
  if (successful.length === 0) {
    return { error: '请先查询背包并勾选要清空的窗口' };
  }
  const runnable = probeOnly ? successful : successful.filter(item => item.cleanable > 0);
  if (runnable.length === 0) {
    return { error: giftNames.length ? '勾选的窗口背包里没有命中这些礼物，无需清空' : '勾选的窗口背包里都没有礼物，无需清空' };
  }
  return {
    rows,
    runnable,
    skipped: rows.filter(item => !runnable.includes(item)),
  };
}

async function startBackpackClear(accounts, roomUrl, giftNames, closeAfterRun, concurrency) {
  const stop = get('stop-backpack-room-probe');
  const status = 'backpack-room-probe-status';
  roomUrl = String(roomUrl || '').trim();
  if (!roomUrl) {
    message(status, '请填写直播间地址，例如 https://live.douyin.com/123456', true);
    return;
  }
  if (!/^https?:\/\//i.test(roomUrl)) {
    message(status, '直播间地址需要以 http:// 或 https:// 开头', true);
    return;
  }
  const probeOnly = get('backpack-clean-probe-only').checked;
  const plan = backpackClearPlan(accounts, giftNames, probeOnly);
  if (plan.error) {
    message(status, plan.error, true);
    return;
  }
  const probe = { stopping: false };
  backpackRoomProbe = probe;
  stop.disabled = false;
  updateTaskAccountControls();
  const results = get('backpack-room-probe-results');
  const rows = plan.rows.map(item => {
    const row = document.createElement('li');
    row.textContent = `${item.account.dataset.windowName} · 等待执行`;
    return row;
  });
  const rowByAccount = new Map(plan.rows.map((item, index) => [String(item.account.value), rows[index]]));
  for (const item of plan.skipped) {
    const row = rowByAccount.get(String(item.account.value));
    if (!row) continue;
    row.textContent = item.inventory?.status === 'success'
      ? `${item.account.dataset.windowName} · 没有可用礼物，已跳过`
      : `${item.account.dataset.windowName} · 背包未查询成功，已跳过`;
  }
  results.replaceChildren(...rows);
  results.hidden = false;
  const current = () => authenticated && backpackRoomProbe === probe;
  let next = 0;
  let completed = plan.skipped.length;
  let confirmed = 0;
  let diamonds = 0;
  let unconfirmed = 0;
  let stockOut = 0;
  let failed = 0;
  message(status, `正在${probeOnly ? '探测' : '清空'} ${completed}/${rows.length} 个窗口…`);
  async function worker() {
    while (current() && !probe.stopping && next < plan.runnable.length) {
      const index = next++;
      const account = plan.runnable[index].account;
      const row = rowByAccount.get(String(account.value));
      const name = account.dataset.windowName;
      if (row) row.textContent = `${name} · 正在${probeOnly ? '探测' : '清空'}`;
      try {
        const reply = await window.mygo.call('Workspace.ClearBackpackGifts', Number(account.value), roomUrl, giftNames, closeAfterRun);
        if (!current()) return;
        const info = unwrap(reply);
        if (info.skipped) {
          if (row) row.textContent = `${name} · ${reply.message}`;
        } else {
          const title = document.createElement('strong');
          title.textContent = name;
          const count = Number(info.clickedCount) || 0;
          const total = Number(info.clickCount) || 0;
          const missing = Number(info.unconfirmedCount) || 0;
          const empty = Number(info.stockOutCount) || 0;
          const value = Number(info.sentDiamondTotal) || 0;
          if (row) row.replaceChildren(title, ` · 平台确认 ${count}/${total} 件 · ${value} 钻 · 未确认 ${missing} · 库存不足 ${empty}`);
          const gifts = Object.entries(info.sentByGift || {})
            .filter(([, quantity]) => Number(quantity) > 0)
            .map(([gift, quantity]) => `${gift}×${quantity}`)
            .join('、');
          if (gifts && row) row.append(` · ${gifts}`);
          if (reply.message && row) row.append(` · ${reply.message}`);
          confirmed += count;
          diamonds += value;
          unconfirmed += missing;
          stockOut += empty;
        }
      } catch (error) {
        if (!current()) return;
        if (row) row.textContent = `${name} · ${error.message}`;
        failed++;
      }
      completed++;
      if (!probe.stopping) {
        message(status, `正在${probeOnly ? '探测' : '清空'} ${completed}/${rows.length} 个窗口…`);
        await new Promise(resolve => setTimeout(resolve, 800));
      }
    }
  }
  try {
    await Promise.all(Array.from({ length: Math.max(1, Math.min(concurrency, plan.runnable.length)) }, worker));
    if (!current()) return;
    for (let index = next; index < plan.runnable.length; index++) {
      const account = plan.runnable[index].account;
      const row = rowByAccount.get(String(account.value));
      if (row) row.textContent = `${account.dataset.windowName} · 未开始`;
    }
    const prefix = probe.stopping ? `已停止${probeOnly ? '探测' : '清空'}` : `${probeOnly ? '探测' : '清空'}结束`;
    message(status, `${prefix}，完成 ${completed}/${rows.length} 个窗口；平台确认 ${confirmed} 件，${diamonds} 钻；未确认 ${unconfirmed}，库存不足 ${stockOut}${failed ? `，失败 ${failed}` : ''}。`, failed > 0 || unconfirmed > 0 || stockOut > 0);
  } finally {
    if (backpackRoomProbe === probe) {
      backpackRoomProbe = undefined;
      stop.disabled = true;
    }
  }
}

function backpackCheckedAccounts() {
  return [...get('backpack-account-list').querySelectorAll('input[name="backpack-account-window"]:checked')];
}

function backpackAccountsForGroups() {
  if (!backpackGroupIds.size) return backpackCheckedAccounts();
  return [...get('backpack-account-list').querySelectorAll('input[name="backpack-account-window"]')]
    .filter(input => backpackGroupIds.has(String(input.dataset.groupId)));
}

function backpackHasGift(accountId) {
  const inventory = backpackInventories.get(String(accountId));
  return inventory?.status === 'success' && inventory.gifts.some(gift => Number(gift.count) > 0);
}

function renderBackpackGroups() {
  const select = get('backpack-query-groups');
  if (!select) return;
  const previous = new Set([...select.selectedOptions].map(option => option.value));
  select.replaceChildren(...taskAccountCatalog.map(group => new Option(group.name, String(group.id), false, previous.has(String(group.id)))));
  backpackGroupIds = new Set([...select.selectedOptions].map(option => option.value));
  get('backpack-selected-groups').textContent = `已选 ${backpackGroupIds.size} 个分组`;
}

function applyBackpackGroupSelection() {
  const groupIds = new Set([...get('backpack-query-groups').selectedOptions].map(option => option.value));
  backpackGroupIds = groupIds;
  for (const input of get('backpack-account-list').querySelectorAll('input[name="backpack-account-window"]')) {
    input.checked = groupIds.has(String(input.dataset.groupId));
  }
  get('backpack-selected-groups').textContent = `已选 ${groupIds.size} 个分组`;
  syncBackpackCleanControls();
}

function renderBackpackAccounts() {
  const list = get('backpack-account-list');
  if (!list) return;
  renderBackpackGroups();
  const selected = new Set(backpackCheckedAccounts().map(input => input.value));
  let allCount = 0;
  let giftCount = 0;
  const nodes = [];
  for (const group of taskAccountCatalog) {
    const groupWindows = group.windows.filter(windowRecord =>
      backpackAccountFilter !== 'gifts' || backpackHasGift(windowRecord.id)
    );
    if (backpackAccountFilter === 'gifts' && groupWindows.length === 0) continue;
    const heading = document.createElement('h4');
    heading.textContent = group.name;
    nodes.push(heading);
    for (const windowRecord of groupWindows) {
      allCount++;
      if (backpackHasGift(windowRecord.id)) giftCount++;
      const inventory = backpackInventories.get(String(windowRecord.id));
      const entry = document.createElement('div');
      entry.className = 'backpack-account-entry';
      const label = document.createElement('label');
      label.className = 'checkbox-row backpack-account-row';
      const input = document.createElement('input');
      input.type = 'checkbox';
      input.name = 'backpack-account-window';
      input.value = String(windowRecord.id);
      input.checked = selected.has(input.value);
      input.dataset.windowName = windowRecord.name;
      input.dataset.groupId = String(group.id);
      input.addEventListener('change', syncBackpackCleanControls);
      const text = document.createElement('span');
      text.textContent = windowRecord.name;
      label.append(input, text);
      if (inventory) {
        const badge = document.createElement('small');
        badge.className = inventory.status === 'success' ? 'backpack-account-badge' : 'backpack-account-badge is-error';
        badge.textContent = inventory.status === 'success'
          ? `${inventory.diamonds} 钻 · ${inventory.gifts.length} 种`
          : '查询失败';
        label.append(badge);
      }
      entry.append(label);
      const actions = document.createElement('span');
      actions.className = 'backpack-account-actions';
      const openWindow = recordButton('打开窗口', button => {
        if (busy) return;
        void run(button, 'backpack-room-probe-status', async () => {
          const info = unwrap(await window.mygo.call('Workspace.OpenAccountPage', Number(windowRecord.id), 'https://www.douyin.com/user/self'));
          if (info?.success !== true) throw new Error(info?.msg || info?.message || '打开窗口失败');
          if (info.focused === false) {
            message('backpack-room-probe-status', `窗口「${windowRecord.name}」已打开，但置前台失败：${info.focusError || '未知错误'}`, true);
            return;
          }
          message('backpack-room-probe-status', `窗口「${windowRecord.name}」已打开。`);
        });
      }, 'btn-xs');
      const openRoom = recordButton('打开直播间', button => {
        if (busy) return;
        const roomUrl = get('backpack-room-probe-url').value.trim();
        if (!roomUrl) {
          message('backpack-room-probe-status', '请先在上方填写直播间地址', true);
          return;
        }
        if (!/^https?:\/\//i.test(roomUrl)) {
          message('backpack-room-probe-status', '直播间地址需要以 http:// 或 https:// 开头', true);
          return;
        }
        void run(button, 'backpack-room-probe-status', async () => {
          const info = unwrap(await window.mygo.call('Workspace.OpenAccountRoom', Number(windowRecord.id), roomUrl));
          if (info?.success !== true) throw new Error(info?.msg || info?.message || '打开直播间失败');
          if (info.focused === false) {
            message('backpack-room-probe-status', `窗口「${windowRecord.name}」已打开直播间，但置前台失败：${info.focusError || '未知错误'}`, true);
            return;
          }
          message('backpack-room-probe-status', `窗口「${windowRecord.name}」已打开直播间。`);
        });
      }, 'btn-xs');
      openRoom.dataset.backpackRoom = 'true';
      const clearWindow = recordButton(get('backpack-clean-probe-only').checked ? '探测该窗口' : '清空该窗口', () => {
        if (busy) return;
        for (const item of get('backpack-account-list').querySelectorAll('input[name="backpack-account-window"]')) {
          item.checked = item === input;
        }
        syncBackpackCleanControls();
        get('backpack-room-probe-form').requestSubmit();
      }, 'btn-xs');
      clearWindow.dataset.backpackClear = 'true';
      for (const button of [openWindow, openRoom, clearWindow]) {
        button.addEventListener('click', event => {
          event.preventDefault();
          event.stopPropagation();
        });
      }
      actions.append(openWindow, openRoom, clearWindow);
      entry.append(actions);
      nodes.push(entry);
    }
  }
  if (!nodes.length) {
    const empty = document.createElement('p');
    empty.className = 'empty';
    empty.textContent = taskAccountCatalog.length ? '当前筛选下没有账号。' : '暂无账号窗口。';
    nodes.push(empty);
  }
  list.replaceChildren(...nodes);
  get('backpack-account-tab-all').textContent = `全部（${taskAccountCatalog.reduce((sum, group) => sum + group.windows.length, 0)}）`;
  get('backpack-account-tab-gifts').textContent = `有礼物（${giftCount}）`;
  message('backpack-account-status', taskAccountCatalog.length ? '' : '请先在面板添加账号窗口。');
  syncBackpackCleanControls();
}

function syncBackpackCleanControls() {
  const count = backpackCheckedAccounts().length;
  const probeOnly = get('backpack-clean-probe-only').checked;
  const start = get('start-backpack-room-probe');
  start.textContent = `${probeOnly ? '开始探测' : '开始清空'}（${count}）`;
  start.disabled = busy || count === 0;
  start.title = probeOnly ? '' : '按原版逐件点击礼物并等待平台消耗回执；未确认和库存不足会如实计数';
  get('stop-backpack-room-probe').textContent = '停止';
  get('backpack-selected-groups').textContent = `已选 ${backpackGroupIds.size} 个分组`;
  for (const button of document.querySelectorAll('[data-backpack-clear]')) {
    button.textContent = probeOnly ? '探测该窗口' : '清空该窗口';
  }
  const hasRoomURL = Boolean(get('backpack-room-probe-url').value.trim());
  for (const button of document.querySelectorAll('[data-backpack-room]')) {
    button.disabled = !hasRoomURL;
  }
}

function syncBackpackSelection(accounts) {
  const ids = new Set(accounts.map(account => account.value));
  for (const input of get('backpack-account-list').querySelectorAll('input[name="backpack-account-window"]')) {
    input.checked = ids.has(input.value);
  }
  syncBackpackCleanControls();
}

function renderBackpackAccountDetail(inventory, account) {
  const row = document.createElement('li');
  const heading = document.createElement('strong');
  heading.textContent = `${account.dataset.windowName} · ${inventory.diamonds} 钻`;
  row.append(heading);
  if (!inventory.gifts.length) {
    row.append(' · 暂未读到礼物');
    return row;
  }
  const gifts = document.createElement('ul');
  for (const gift of inventory.gifts) {
    const item = document.createElement('li');
    const price = gift.diamondCount === undefined ? '' : ` · 单价 ${gift.diamondCount} 钻`;
    const expiry = Number(gift.nextExpire) > 0 ? ` · ${reportTimestamp(Number(gift.nextExpire) * 1000)} 到期` : '';
    item.textContent = `${gift.name} × ${gift.count}${price}${expiry}`;
    gifts.append(item);
  }
  row.append(gifts);
  return row;
}

async function queryAccountAssets(accounts, method, label, statusId) {
  const results = get('task-wallet-results');
  results.replaceChildren();
  results.hidden = true;
  backpackInventories = new Map();
  renderBackpackSummary([]);
  get('task-wallet-box').hidden = true;
  let confirmed = 0;
  for (const [index, account] of accounts.entries()) {
    message(statusId, `正在查询${label} ${index + 1}/${accounts.length}…`);
    const name = account.dataset.windowName;
    try {
      const inventory = unwrap(await window.mygo.call(method, Number(account.value)));
      if (!authenticated) return;
      const gifts = Array.isArray(inventory.gifts) ? inventory.gifts : [];
      const normalized = { diamonds: inventory.diamonds ?? 0, gifts };
      backpackInventories.set(account.value, { ...normalized, status: 'success' });
      results.append(renderBackpackAccountDetail(normalized, account));
      confirmed++;
    } catch (error) {
      if (!authenticated) return;
      backpackInventories.set(account.value, { diamonds: 0, gifts: [], status: 'error', message: error.message });
      const row = document.createElement('li');
      row.textContent = `${name} · ${error.message}`;
      results.append(row);
    }
  }
  results.hidden = false;
  get('task-wallet-box').hidden = false;
  renderBackpackSummary([...backpackInventories].map(([accountId, inventory]) => ({ accountId, gifts: inventory.gifts })));
  renderBackpackAccounts();
  const summary = label === '钱包'
    ? `已确认 ${confirmed}/${accounts.length} 个钱包余额。`
    : `已完成 ${confirmed}/${accounts.length} 个账号的钱包与背包查询。`;
  message(statusId, summary, confirmed !== accounts.length);
}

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
  const rows = [...groups.values()].sort((left, right) => right.total - left.total || left.name.localeCompare(right.name, 'zh-CN'));
  list.replaceChildren(...rows.map(group => {
    const row = document.createElement('li');
    const title = document.createElement('strong');
    title.textContent = `${group.name} × ${group.total}`;
    row.append(title, ` · ${group.accounts.size} 个账号`);
    if (group.price !== undefined) row.append(` · 单价 ${group.price} 钻`);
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
  get('backpack-summary-windows').textContent = String(inventories.length);
  get('backpack-summary-success').textContent = String([...backpackInventories.values()].filter(value => value.status === 'success').length);
  get('backpack-summary-kinds').textContent = String(rows.length);
  get('backpack-summary-count').textContent = String(totalGifts);
  get('backpack-summary-value').textContent = `${totalValue} 钻`;
  get('backpack-summary-expiry').textContent = expiry;
}

for (const button of document.querySelectorAll('[data-backpack-filter]')) {
  button.addEventListener('click', () => {
    backpackAccountFilter = button.dataset.backpackFilter;
    for (const item of document.querySelectorAll('[data-backpack-filter]')) {
      item.setAttribute('aria-selected', String(item === button));
    }
    renderBackpackAccounts();
  });
}
get('backpack-query-groups').addEventListener('change', applyBackpackGroupSelection);
get('backpack-select-all-groups').addEventListener('click', () => {
  for (const option of get('backpack-query-groups').options) option.selected = true;
  applyBackpackGroupSelection();
});
get('backpack-clear-groups').addEventListener('click', () => {
  for (const option of get('backpack-query-groups').options) option.selected = false;
  applyBackpackGroupSelection();
  for (const input of get('backpack-account-list').querySelectorAll('input[name="backpack-account-window"]')) input.checked = false;
  syncBackpackCleanControls();
});
get('backpack-clean-probe-only').addEventListener('change', syncBackpackCleanControls);
get('backpack-room-probe-url').addEventListener('input', syncBackpackCleanControls);
get('refresh-backpack-accounts').addEventListener('click', () => { if (!busy) void refreshTaskAccounts(); });

for (const [id, method, label] of [
  ['task-account-wallet', 'Workspace.ReadAccountWallet', '钱包'],
  ['task-account-backpack', 'Workspace.ReadAccountBackpack', '钱包与背包'],
]) get(id)?.addEventListener('click', () => {
  const accounts = selectedTaskAccounts();
  if (accounts.length === 0 || busy) return;
  openView('backpack');
  renderBackpackAccounts();
  syncBackpackSelection(accounts);
  void run(get(id === 'task-account-wallet' ? 'backpack-query-backpack' : 'backpack-query-backpack'), 'backpack-status',
    () => queryAccountAssets(accounts, method, label, 'backpack-status'));
});

get('backpack-query-backpack').addEventListener('click', event => {
  const accounts = backpackAccountsForGroups();
  if (accounts.length === 0) {
    message('backpack-status', '请选择分组或勾选账号。', true);
    return;
  }
  if (busy) return;
  void run(event.currentTarget, 'backpack-status', () => queryAccountAssets(accounts, 'Workspace.ReadAccountBackpack', '钱包与背包', 'backpack-status'));
});

renderBackpackGroups();
renderBackpackAccounts();
