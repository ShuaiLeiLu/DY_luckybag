'use strict';

const get = id => document.getElementById(id);

let registerMode = false;
let authenticated = false;
let currentUserInfo = null;
let busy = false;

let availableTemplates = [];
let editingTemplate;
let selectedTemplateId;
let templateCacheKey;
let templateDirty = false;

let taskAccountCatalog = [];
let loadedTaskAccountGroupIds = [];
let taskAccountLoadKey;
let taskAccountGeneration = 0;

let liveLotteryTask;
let liveLotteryPoll;
let liveLotteryGeneration = 0;

const ZApp = (() => {
  const resetters = [];
  const viewHandlers = new Map();
  let currentView = 'task-board';

  return {
    registerReset(fn) {
      if (typeof fn === 'function') resetters.push(fn);
    },
    runResets() {
      for (const fn of resetters) fn();
    },
    onView(view, handlers) {
      viewHandlers.set(view, handlers);
    },
    getViewHandler(view) {
      return viewHandlers.get(view);
    },
    getCurrentView() {
      return currentView;
    },
    setCurrentView(view) {
      currentView = view;
    },
  };
})();

let activeToastTimer = 0;

function showToast(text, failed = false) {
  if (!text) return;
  const host = get('toast-container');
  if (!host) return;
  clearTimeout(activeToastTimer);
  const item = document.createElement('div');
  item.className = 'floating-toast' + (failed ? ' is-error' : '');
  item.setAttribute('role', 'status');
  item.textContent = text;
  host.replaceChildren(item);
  activeToastTimer = setTimeout(() => {
    item.classList.add('is-leaving');
    setTimeout(() => item.remove(), 180);
  }, 2400);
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

function formatExpireDate(ms) {
  const ts = Number(ms);
  if (!Number.isFinite(ts) || ts <= 0) return '-';
  return formatDateTimeBeijing(ts);
}

function formatCountdownMMSS(secondsFloat) {
  if (!Number.isFinite(secondsFloat) || secondsFloat <= 0) return '-';
  const totalSec = Math.ceil(secondsFloat);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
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

async function invoke(action, payload) {
  return unwrap(await window.mygo.call('Workspace.Request', action, payload ?? {}));
}

function unwrap(result) {
  if (result.code === 401 && authenticated && typeof showAuth === 'function') {
    showAuth('会话已过期，请重新登录。', true);
  }
  if (result.code !== 200) {
    const error = new Error(result.message || '本地服务请求失败。');
    error.code = result.code;
    throw error;
  }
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
    if (typeof updateTaskAccountControls === 'function') updateTaskAccountControls();
    if (typeof updateTemplateActionState === 'function') updateTemplateActionState();
  }
}
