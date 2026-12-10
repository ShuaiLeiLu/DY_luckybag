'use strict';

const get = id => document.getElementById(id);

let authenticated = false;
let currentUserInfo = null;
let busy = false;

let availableTemplates = [];
let editingTemplate;
let selectedTemplateId;
let templateCacheKey;

let taskAccountCatalog = [];
let loadedTaskAccountGroupIds = [];

let liveLotteryTask;

const ZApp = {
  registerReset: workbenchRules.shell.registerReset,
  runResets: workbenchRules.shell.runResets,
  onView: workbenchRules.shell.registerView,
  getViewHandler: workbenchRules.shell.getViewHandler,
  getCurrentView: workbenchRules.shell.getCurrentView,
  setCurrentView: workbenchRules.shell.setCurrentView,
};

function showToast(text, failed = false) {
  workbenchRules.shell.feedback(text,failed);
}

function message(id, text, failed = false) {
  workbenchRules.shell.message(id ? get(id) : null,text,failed,false,true);
}

function formatDateTimeBeijing(value) {
  return workbenchRules.shell.dateTime(value);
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

async function invoke(action, payload, isCurrent) {
  return workbenchRules.invokeRequest(action,payload,isCurrent);
}

function unwrap(result) {
  return workbenchRules.unwrapReply(result);
}

function run(button,status,operation,ownsRun) {
  return workbenchRules.runOperation(button,status,operation,ownsRun);
}

if (typeof document !== 'undefined' && document.currentScript?.dataset?.workspace === 'start') {
  workbenchRules.shell.startWorkspace();
}
