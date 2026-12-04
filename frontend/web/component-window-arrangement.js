'use strict';

window.mountWindowArrangementPopover = function mountWindowArrangementPopover(host) {
  const { el, Button } = ZUI;
  const HOME_UI_STATE_KEY = 'home_ui_state';
  const defaults = {
    startX: 0,
    startY: 0,
    width: 431,
    height: 378,
    col: 5,
    spaceX: 5,
    spaceY: 5,
    offsetX: 20,
    offsetY: 20,
    orderBy: 'asc',
    auto: false,
  };

  let config = { ...defaults };

  const auto = el('input', { id: 'window-arrange-auto', type: 'checkbox' });
  const offsetX = el('input', { id: 'window-arrange-offset-x', type: 'number', min: '0', max: '200', step: '10' });
  const offsetY = el('input', { id: 'window-arrange-offset-y', type: 'number', min: '0', max: '200', step: '10' });
  const columns = el('input', { id: 'window-arrange-columns', type: 'number', min: '1', max: '200', step: '1' });
  const toggle = Button({
    id: 'window-arrange-toggle',
    label: '窗口排列',
    attrs: { 'aria-expanded': 'false', 'aria-controls': 'window-arrange-panel' },
  });
  const panel = el('div', { id: 'window-arrange-panel', className: 'mac-popover window-arrange-panel', hidden: true },
    el('label', { className: 'checkbox-row' }, auto, el('span', { text: '自动排列' })),
    el('div', { className: 'window-arrange-fields' },
      el('label', {}, 'X 轴偏移', offsetX),
      el('label', {}, 'Y 轴偏移', offsetY),
      el('label', {}, '每行列数', columns)
    ),
    el('div', { className: 'window-arrange-actions' },
      Button({ id: 'window-arrange-apply', label: '应用排列', variant: 'primary', size: 'sm' }),
      Button({ id: 'window-arrange-one-key', label: '一键排列', size: 'sm' }),
      Button({ id: 'window-arrange-diagonal', label: '对角线排列', size: 'sm' })
    )
  );

  host.replaceChildren(toggle, panel);

  function finiteOrDefault(value, fallback) {
    const number = Number(value);
    return Number.isFinite(number) ? number : fallback;
  }

  function render() {
    auto.checked = config.auto === true;
    offsetX.value = String(config.offsetX);
    offsetY.value = String(config.offsetY);
    columns.value = String(config.col);
  }

  function loadFromLocalState() {
    try {
      const saved = JSON.parse(localStorage.getItem(HOME_UI_STATE_KEY) || '{}');
      const bounds = saved && typeof saved.windowBoundsConfig === 'object' ? saved.windowBoundsConfig : {};
      config = {
        ...defaults,
        ...bounds,
        auto: saved?.windowAutoArrangeEnabled === true,
      };
      for (const key of ['startX', 'startY', 'width', 'height', 'col', 'spaceX', 'spaceY', 'offsetX', 'offsetY']) {
        config[key] = finiteOrDefault(config[key], defaults[key]);
      }
      config.orderBy = config.orderBy === 'desc' ? 'desc' : 'asc';
    } catch {
      config = { ...defaults };
    }
    render();
  }

  function persistLocalState() {
    try {
      const prev = JSON.parse(localStorage.getItem(HOME_UI_STATE_KEY) || '{}');
      const next = {
        ...(prev && typeof prev === 'object' ? prev : {}),
        windowAutoArrangeEnabled: config.auto === true,
        windowBoundsConfig: {
          startX: config.startX,
          startY: config.startY,
          width: config.width,
          height: config.height,
          col: config.col,
          spaceX: config.spaceX,
          spaceY: config.spaceY,
          offsetX: config.offsetX,
          offsetY: config.offsetY,
          orderBy: config.orderBy,
        },
      };
      localStorage.setItem(HOME_UI_STATE_KEY, JSON.stringify(next));
    } catch { /* ignore */ }
  }

  async function syncAutoArrangeConfig() {
    persistLocalState();
    if (!authenticated) return;
    try {
      await window.mygo.call('Workspace.SetWindowAutoArrangeConfig', {
        enabled: config.auto === true,
        startX: config.startX,
        startY: config.startY,
        width: config.width,
        height: config.height,
        col: config.col,
        spaceX: config.spaceX,
        spaceY: config.spaceY,
        offsetX: config.offsetX,
        offsetY: config.offsetY,
        orderBy: config.orderBy,
      });
    } catch { /* ignore */ }
  }
  window.syncWindowAutoArrangeConfig = syncAutoArrangeConfig;

  function arrangementPayload(mode) {
    return {
      mode,
      ids: loadedTaskAccountWindows().map(entry => Number(entry.window.id)),
      startX: config.startX,
      startY: config.startY,
      width: mode === 'diagonal' ? 800 : config.width,
      height: mode === 'diagonal' ? 600 : config.height,
      col: config.col,
      spaceX: config.spaceX,
      spaceY: config.spaceY,
      offsetX: config.offsetX,
      offsetY: config.offsetY,
      orderBy: config.orderBy,
    };
  }

  function readNumber(input, key, minimum, maximum, fallback, label) {
    const value = input.valueAsNumber;
    if (!Number.isSafeInteger(value) || value < minimum || value > maximum) {
      input.value = String(config[key] ?? fallback);
      throw new Error(`${label}须为 ${minimum}–${maximum} 的整数。`);
    }
    config[key] = value;
  }

  function setOpen(open) {
    panel.hidden = !open;
    toggle.setAttribute('aria-expanded', String(open));
    if (open) loadFromLocalState();
  }

  toggle.addEventListener('click', () => setOpen(panel.hidden));
  document.addEventListener('click', event => {
    if (!panel.hidden && !host.contains(event.target)) setOpen(false);
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !panel.hidden) {
      setOpen(false);
      toggle.focus();
    }
  });

  auto.addEventListener('change', () => {
    config.auto = auto.checked;
    void syncAutoArrangeConfig();
  });

  for (const [input, key, label] of [
    [offsetX, 'offsetX', 'X 轴偏移'],
    [offsetY, 'offsetY', 'Y 轴偏移'],
    [columns, 'col', '每行列数'],
  ]) {
    input.addEventListener('change', () => {
      try {
        readNumber(input, key, key === 'col' ? 1 : 0, 200, defaults[key], label);
        void syncAutoArrangeConfig();
      } catch (error) {
        showToast(error.message, true);
      }
    });
  }

  for (const [id, mode] of [
    ['window-arrange-apply', 'box'],
    ['window-arrange-one-key', 'flexable'],
    ['window-arrange-diagonal', 'diagonal'],
  ]) {
    get(id).addEventListener('click', event => run(event.currentTarget, null, async () => {
      if (loadedTaskAccountWindows().length === 0) {
        showToast('请先加载窗口', true);
        return;
      }
      await syncAutoArrangeConfig();
      unwrap(await window.mygo.call('Workspace.ArrangeAccountWindows', arrangementPayload(mode)));
    }));
  }

  loadFromLocalState();
};
