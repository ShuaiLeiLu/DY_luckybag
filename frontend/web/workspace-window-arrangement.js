'use strict';

(function () {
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
  };
  const host = get('window-arrange');
  const toggle = get('window-arrange-toggle');
  const panel = get('window-arrange-panel');
  const auto = get('window-arrange-auto');
  const offsetX = get('window-arrange-offset-x');
  const offsetY = get('window-arrange-offset-y');
  const columns = get('window-arrange-columns');
  let config = { ...defaults };
  let loading = false;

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

  function read(value) {
    const saved = templateObject(value?.windowBoundsConfig) ? value.windowBoundsConfig : {};
    config = {
      ...defaults,
      ...saved,
      auto: value?.windowAutoArrangeEnabled === true,
    };
    for (const key of ['startX', 'startY', 'width', 'height', 'col', 'spaceX', 'spaceY', 'offsetX', 'offsetY']) {
      config[key] = finiteOrDefault(config[key], defaults[key]);
    }
    config.orderBy = config.orderBy === 'desc' ? 'desc' : 'asc';
    render();
  }

  async function load() {
    if (loading) return;
    loading = true;
    toggle.disabled = true;
    try {
      const latest = await window.loadDiagnosticsSettings();
      if (latest) read(latest);
      message('window-arrange-status', '');
    } catch (error) {
      message('window-arrange-status', error.message || '无法读取窗口排列设置。', true);
    } finally {
      loading = false;
      toggle.disabled = false;
    }
  }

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

  async function save() {
    const saved = await window.patchDiagnosticsSettings({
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
      windowAutoArrangeEnabled: config.auto === true,
    });
    if (saved) read(saved);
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
    if (open && authenticated) void load();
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

  auto.addEventListener('change', () => run(auto, 'window-arrange-status', async () => {
    config.auto = auto.checked;
    await save();
    message('window-arrange-status', '');
  }));

  for (const [input, key, label] of [
    [offsetX, 'offsetX', 'X 轴偏移'],
    [offsetY, 'offsetY', 'Y 轴偏移'],
    [columns, 'col', '每行列数'],
  ]) {
    input.addEventListener('change', () => run(input, 'window-arrange-status', async () => {
      readNumber(input, key, key === 'col' ? 1 : 0, 200, defaults[key], label);
      await save();
      message('window-arrange-status', '');
    }));
  }

  for (const [id, mode] of [
    ['window-arrange-apply', 'box'],
    ['window-arrange-one-key', 'flexable'],
    ['window-arrange-diagonal', 'diagonal'],
  ]) {
    get(id).addEventListener('click', event => run(event.currentTarget, 'window-arrange-status', async () => {
      if (loadedTaskAccountWindows().length === 0) {
        showToast('请先加载窗口', true);
        return;
      }
      await save();
      unwrap(await window.mygo.call('Workspace.ArrangeAccountWindows', arrangementPayload(mode)));
      message('window-arrange-status', '');
    }));
  }

  render();
})();
