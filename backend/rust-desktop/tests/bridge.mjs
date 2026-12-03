import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const source = readFileSync(new URL('../src/native/bridge.js', import.meta.url), 'utf8');

function page(postMessage, timers = { clearTimeout, setTimeout }) {
  const events = new EventTarget();
  const window = {
    ipc: { postMessage },
    addEventListener: events.addEventListener.bind(events),
    dispatchEvent: events.dispatchEvent.bind(events),
  };
  runInNewContext(source, { window, crypto: webcrypto, ...timers });
  return window;
}

test('the desktop promise assembles only the response sent to its document and call', async () => {
  const sent = [];
  const before = page(message => sent.push(JSON.parse(message)));
  const after = page(message => sent.push(JSON.parse(message)));
  const oldLogin = before.mygo.call('Workspace.Request', 'login', {});
  const list = after.mygo.call('Workspace.Request', 'listTemplates', {});
  assert.equal(sent[0].id, sent[1].id);
  assert.notEqual(sent[0].page, sent[1].page);
  after.__zhisuanReceive(sent[0].page, sent[1].id, '{"code":401}', true);
  before.__zhisuanReceive(sent[0].page, sent[0].id, '{"code":200}', true);
  after.__zhisuanReceive(sent[1].page, sent[1].id, '{"code":200,"data":"中文', false);
  after.__zhisuanReceive(sent[1].page, sent[1].id, '模板"}', true);
  assert.equal((await oldLogin).code, 200);
  assert.equal((await list).data, '中文模板');
});

test('bridge rejects a transport error or malformed response', async () => {
  const disconnected = page(() => { throw new Error('disconnected'); });
  await assert.rejects(disconnected.mygo.call('Workspace.Request', 'listTemplates', {}), /disconnected/);
  let request;
  const connected = page(message => { request = JSON.parse(message); });
  const promise = connected.mygo.call('Workspace.WindowAlwaysOnTop');
  connected.__zhisuanReceive(request.page, request.id, 'invalid', true);
  await assert.rejects(promise, { name: 'SyntaxError' });
});

test('the bridge waits for the native result regardless of how long the command takes', async () => {
  const deadlines = [];
  let request;
  const window = page(message => { request = JSON.parse(message); }, {
    setTimeout: callback => deadlines.push(callback),
    clearTimeout: () => {},
  });
  const arranged = window.mygo.call('Workspace.ArrangeAccountWindows', {});
  for (const elapsed of deadlines) elapsed();
  window.__zhisuanReceive(request.page, request.id, '{"code":200}', true);
  assert.equal((await arranged).code, 200);
});

test('restoring a cached document rejects old calls and still accepts new calls', async () => {
  const sent = [];
  const window = page(message => sent.push(JSON.parse(message)));
  function show(persisted) {
    window.dispatchEvent(Object.assign(new Event('pageshow'), { persisted }));
  }
  const initial = window.mygo.call('Workspace.WindowAlwaysOnTop');
  show(false);
  window.__zhisuanReceive(sent[0].page, sent[0].id, '{"code":200}', true);
  assert.equal((await initial).code, 200);

  const old = window.mygo.call('Workspace.WindowAlwaysOnTop');
  show(true);
  window.__zhisuanReceive(sent[1].page, sent[1].id, '{"code":200}', true);
  await assert.rejects(old, {
    name: 'CallError',
    method: 'Workspace.WindowAlwaysOnTop',
    message: 'the page was left before the call returned',
  });
  const current = window.mygo.call('Workspace.WindowAlwaysOnTop');
  window.__zhisuanReceive(sent[2].page, sent[2].id, '{"code":200,"data":true}', true);
  assert.equal((await current).data, true);
});
