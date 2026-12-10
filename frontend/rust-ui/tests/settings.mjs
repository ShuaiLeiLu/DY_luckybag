import assert from 'node:assert/strict';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';
import { readFileSync } from 'node:fs';
import { bindings, source, workbenchModule } from './wasm-fixture.mjs';

const bridge = readFileSync(source('../../web/core-bridge.js'),'utf8');

function fixture() {
  const nodes = new Map();
  const document = { querySelector(key) {
    if (!nodes.has(key)) {
      const classes = new Set();
      nodes.set(key, { classes, options:[{value:'last7Days'}], value:'', classList: {
        toggle(name, active) { if (active) classes.add(name); else classes.delete(name); },
      }, setAttribute(name, value) { this[name] = value; } });
    }
    return nodes.get(key);
  } };
  const rules = runInContext(bindings + '\nworkbenchRules.settings', createContext({TextDecoder, document, workbenchModule}));
  return {rules, nodes};
}

test('each settings tab selects its control and reveals only its own panel', () => {
  const {rules,nodes} = fixture();
  const tabs = ['global','notifications','account'];
  for (const tab of [...tabs,'unknown']) {
    rules.tab(tab);
    for (const name of tabs) {
      const button = nodes.get(`[data-settings-tab="${name}"]`);
      assert.equal(button.classes.has('is-active'), name === tab);
      assert.equal(button['aria-selected'], String(name === tab));
      assert.equal(nodes.get(`[data-settings-panel="${name}"]`).hidden, name !== tab);
    }
  }
});

test('notification schedule accepts strict ASCII HH:mm and enables controls only for an active daily report', () => {
  const {rules,nodes} = fixture();
  for (const input of ['00:00','23:59','24:00','0:10','01:60','００:００','',null]) {
    rules.notificationForm({dailyReportTime:input});
    assert.equal(nodes.get('#feishu-daily-time').value, ['00:00','23:59'].includes(input) ? input : '20:00');
  }
  for (const ready of [true,false]) for (const checked of [true,false]) {
    rules.daily(ready,checked);
    for (const id of ['#feishu-daily-time','#feishu-daily-range']) {
      assert.equal(nodes.get(id).disabled, !(ready && checked));
    }
  }
});

test('settings password errors follow the original order and count UTF-16 units', () => {
  const {rules} = fixture();
  for (const [old,next,confirm,code] of [
    ['','a','b',1], ['123456','a','b',2], ['123456','123456','',3],
    ['x'.repeat(20),'💡💡💡','💡💡💡',0], ['x'.repeat(21),'123456','123456',1],
  ]) assert.equal(rules.password(old,next,confirm), code);
});

test('notification preferences keep all thirteen existing keys on read, edit and save', () => {
  const {rules,nodes} = fixture();
  const keys = ['playWinSound','playErrorSound','notifyLotteryWin','notifyRedBagWin','notifyOnCaptcha',
    'notifyOnOffline','notifyOnMuted','notifyOnMissingLottery','notifyOnInsufficientBalance',
    'notifyOnScheduleStart','notifyOnScheduleEnd','notifyOnScheduleEndStatistics','dailyReportEnabled'];
  const stored = Object.fromEntries(keys.map((key,i)=>[key, [false,true,'true',null][i%4]]));
  rules.notificationForm({...stored,dailyReportRange:'last7Days'});
  const {feishuWebhook,dailyReportTime,dailyReportRange,...fields} = rules.notificationDraft();
  assert.deepEqual(fields,Object.fromEntries(keys.map(key=>[key,stored[key]===true])));
  assert.deepEqual([feishuWebhook,dailyReportTime,dailyReportRange],['','20:00','last7Days']);
  nodes.get('#feishu-daily-report').checked = true;
  rules.notificationReady(false,true);
  assert.equal(nodes.get('#feishu-daily-time').disabled,true);
  rules.notificationReady(true,true);
  for (const node of nodes.values()) assert.equal(node.disabled,false);
  assert.equal(rules.notificationDraft().dailyReportEnabled,true);
});

function settingsPage() {
  const nodes = new Map(), pending = [], effects = [];
  const field = id => {
    if (!nodes.has(id)) nodes.set(id, {
      value:'', options:[], elements:[], listeners:{}, checked:false,
      addEventListener(type, fn) { this.listeners[type] = fn; },
      querySelector() { return field('submit'); }, reset() {}, focus() {},
      setAttribute() {}, classList:{toggle() {}},
    });
    return nodes.get(id);
  };
  let confirm;
  const context = createContext({
    TextDecoder, workbenchModule,
    document:{
      getElementById:field, querySelector:key=>field(key.slice(1)), querySelectorAll:()=>[], addEventListener() {},
    },
    window:{mygo:{call:(method,action,payload) => new Promise(resolve => pending.push({method,action,payload,resolve}))}},
    ZUI:{confirm:()=>new Promise(resolve=>{confirm=resolve;})},
    templateObject:value=>value && typeof value==='object', effects,
    showAuth:()=>effects.push('auth'), clearRememberedPasswordOnly:()=>effects.push('clear'),
  });
  const run = code=>runInContext(code,context);
  run(bindings); run(bridge); run("workbenchRules.shell.startPage('settings')");
  run("authenticated=true; message=()=>{};showToast=text=>effects.push(text)");
  return {field,pending,run,effects,confirm:value=>confirm(value),
    switchAccount() { run('authenticated=false; ZApp.runResets(); authenticated=true'); },
    submit(id) {
      const form = field(id);
      return form.listeners.submit({currentTarget:form,submitter:field('submit'),preventDefault() {}});
    },
  };
}

test('diagnostics ignore older reads and only the latest toggle can roll back its checkbox',async()=>{
  const f=settingsPage(), input=f.field('show-account-diagnostics');
  const read=f.run('window.loadDiagnosticsSettings');
  const old=read(), latest=read();
  assert.equal(f.pending[0].action,'getDiagnostics');
  f.pending[1].resolve({code:200,data:{enabled:false,customLegacy:'keep'}});
  assert.deepEqual({...await latest},{enabled:false,customLegacy:'keep'});
  f.pending[0].resolve({code:401});
  assert.equal(await old,null);
  assert.deepEqual(f.effects,[]);

  const toggle=value=>{
    input.checked=value;
    input.listeners.change({currentTarget:input});
  };
  toggle(true);toggle(false);toggle(true);
  const writes=f.pending.slice(2,5);
  assert.deepEqual(writes.map(r=>[r.action,r.payload.value.enabled,r.payload.value.customLegacy]),[
    ['saveDiagnostics',true,'keep'],['saveDiagnostics',false,'keep'],['saveDiagnostics',true,'keep'],
  ]);
  writes[0].resolve({code:500,message:'previous toggle'});
  writes[1].resolve({code:200});
  await new Promise(setImmediate);
  assert.equal(input.checked,true);
  assert.deepEqual(f.effects,[]);
  writes[2].resolve({code:500,message:'latest toggle'});
  await new Promise(setImmediate);
  assert.equal(input.checked,false);
  assert.deepEqual(f.effects,['latest toggle']);

  toggle(true);
  f.switchAccount();
  toggle(true);
  f.pending[5].resolve({code:401});
  f.pending[6].resolve({code:200});
  await new Promise(setImmediate);
  assert.equal(input.checked,true);
  assert.deepEqual(f.effects,['latest toggle']);
});

test('notification settings and expired responses do not cross accounts', async () => {
  const f = settingsPage();
  for (const stale of [{code:200,data:{feishuWebhook:'previous-account'}},{code:401}]) {
    const load = f.run('window.loadNotificationSettings()');
    f.switchAccount();
    f.field('feishu-notification-webhook').value='current-account';
    f.pending.shift().resolve(stale);
    await load;
    assert.equal(f.field('feishu-notification-webhook').value,'current-account');
    assert.deepEqual(f.effects,[]);
  }
});

test('background sound preferences skip signed-out reads and ignore a previous account reply',async()=>{
  const f=settingsPage();
  f.run("authenticated=false; workbenchRules.settings.soundPrefs=()=>effects.push('applied')");
  await f.run('window.refreshNotificationSoundPrefs()');
  assert.equal(f.pending.length,0);
  f.run('authenticated=true');
  const stale=f.run('window.refreshNotificationSoundPrefs()');
  f.switchAccount();
  f.pending.shift().resolve({code:200,data:{playWinSound:true}});
  await stale;
  assert.deepEqual(f.effects,[]);
  const fresh=f.run('window.refreshNotificationSoundPrefs()');
  f.pending.shift().resolve({code:200,data:{playWinSound:false}});
  await fresh;
  assert.deepEqual(f.effects,['applied']);
});

test('a pending password change cannot clear credentials or log out the next account', async () => {
  const f = settingsPage();
  for(const id of ['account-old-password','account-new-password','account-confirm-password']) f.field(id).value='Sample01';
  f.submit('account-password-form');
  assert.equal(f.pending[0].action,'changePassword');
  f.switchAccount();
  f.pending[0].resolve({code:200,data:{}});
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(f.effects,[]);
});

test('confirming device unbinding after switching accounts never submits a request', async () => {
  const f = settingsPage();
  f.field('account-unbind-password').value='Sample01';
  const submitted = f.submit('account-unbind-form');
  f.switchAccount(); f.confirm(true);
  await submitted;
  assert.deepEqual(f.pending,[]);
});

test('sound settings preserve truthy legacy flags, source replacement, cache reuse and logout stops', () => {
  const players=[];
  class Audio {
    constructor(url) { this.url=url; this.paused=true; this.currentTime=12; this.plays=0; this.stops=0; players.push(this); }
    pause() { this.paused=true; this.stops++; }
    play() { this.paused=false; this.plays++; return Promise.resolve(); }
  }
  const prefs=runInContext(bindings+'\nworkbenchRules.settings',createContext({Audio,TextDecoder,workbenchModule,document:{querySelector:()=>({})}}));
  const win=()=>prefs.playSound('playWinSound',true), err=()=>prefs.playSound('playErrorSound',true);
  win();err();assert.equal(players.length,0);
  prefs.soundPrefs({playWinSound:'false',playErrorSound:1});
  prefs.playSound('playWinSound',false);prefs.playSound('unknown',true);
  prefs.playSound('playwinsound',true);prefs.playSound(new String('playWinSound'),true);
  assert.equal(players.length,0);
  win();win();err();assert.deepEqual(players.map(p=>[p.url,p.plays,p.currentTime]),[['./win.mp3',1,0],['./error.mp3',1,0]]);
  players[0].paused=true;win();assert.equal(players[0].plays,2);
  prefs.soundSources({playWinSound:'data:audio/wav;base64,X',playErrorSound:'data:audio/mpeg;base64,AA'});
  win();err();assert.equal(players.length,3);assert.equal(players[2].url,'data:audio/mpeg;base64,AA');
  prefs.soundPrefs({playErrorSound:true});assert.equal(players[0].stops,1);assert.equal(players[2].stops,0);
  prefs.reset();err();assert.equal(players[2].stops,1);assert.equal(players[2].plays,1);
});

test('notification draft retains the trimmed input spelling and the original URL error messages', () => {
  const fields=new Map();
  const document={querySelector(selector){if(!fields.has(selector)) fields.set(selector,{});return fields.get(selector);}};
  const rules=runInContext(bindings+'\nworkbenchRules.settings',createContext({URL,document,TextDecoder,workbenchModule}));
  const hook=document.querySelector('#feishu-notification-webhook');
  document.querySelector('#feishu-daily-time').value='08:15';
  document.querySelector('#feishu-daily-range').value='last7Days';
  hook.value='\uFEFF\u3000 HTTPS://Example.Test:443/robot/%41 \u3000';
  const draft=rules.notificationDraft();
  assert.equal(draft.feishuWebhook,'HTTPS://Example.Test:443/robot/%41');
  assert.equal(draft.dailyReportTime,'08:15');
  assert.equal(draft.dailyReportRange,'last7Days');
  hook.value=' /relative ';assert.throws(()=>rules.notificationDraft(),/请输入有效的 HTTPS Webhook 地址/);
  hook.value='http://example.test';assert.throws(()=>rules.notificationDraft(),/Webhook 地址必须使用 HTTPS/);
  hook.value='　 ';assert.equal(rules.notificationDraft().feishuWebhook,'');
});

test('device rules merge partial responses, retain the original version type and reset between sessions', () => {
  const {rules,nodes}=fixture();
  assert.equal(rules.unbindVersion(),1);
  rules.updateUnbind({deductHours:'02.5', ruleVersion:'007',maxCount:null});
  rules.updateUnbind({minIntervalMinutes:5,windowHours:'24\ud800'});
  assert.equal(nodes.get('#unbind-rule-limit').textContent,'24\ud800 小时内最多解绑 null 次。');
  assert.equal(nodes.get('#unbind-rule-interval').textContent,'两次解绑至少间隔 5 分钟。');
  assert.equal(rules.unbindPrompt(),'确认解除账号的设备绑定？解绑成功后扣除 02.5 小时有效期，当前登录会话将失效。');
  assert.equal(rules.unbindVersion(),'007');
  rules.updateUnbind({deductHours:0});
  assert.equal(rules.unbindPrompt(),'确认解除账号的设备绑定？解绑成功后不扣除有效期，当前登录会话将失效。');
  rules.reset();
  assert.equal(nodes.get('#unbind-rule-deduct').textContent,'每次解绑扣除 2 小时有效期。');
  assert.equal(rules.unbindVersion(),1);
});

test('unbind sends the current rule version and 409 reloads the rule without signing out', async () => {
  const f=settingsPage();
  f.run("workbenchRules.settings.updateUnbind({ruleVersion:'003'})");
  f.field('account-unbind-password').value='Fixture1';
  const submitted=f.submit('account-unbind-form');
  f.confirm(true); await submitted;
  const request=f.pending.shift();
  assert.equal(request.action,'unbindDevice');
  assert.deepEqual({...request.payload},{password:'Fixture1',ruleVersion:'003'});
  request.resolve({code:409,message:'conflict'});
  await new Promise(setImmediate);
  const reload=f.pending.shift();
  assert.equal(reload.action,'unbindRule');
  reload.resolve({code:200,data:{deductHours:0,ruleVersion:4}});
  await new Promise(setImmediate);
  assert.equal(f.field('unbind-rule-deduct').textContent,'每次解绑扣除 0 小时有效期。');
  assert.deepEqual(f.effects,['解绑规则已更新，请重新确认']);
});

test('account panels keep only the opened card expanded and reload rules only in a signed-in session', () => {
  const cards=['','', 'account-unbind-panel'].map(id=>({id,open:false,addEventListener(type,fn){this[type]=fn;}}));
  const context=createContext({TextDecoder,workbenchModule,document:{querySelectorAll:()=>cards}, authenticated:true});
  const rules=runInContext(bindings+'\nworkbenchRules.settings',context);
  let loads=0;
  rules.bindAccountCards(()=>{loads++;});
  const inserted={id:'extra',open:true};
  cards.push(inserted);
  for(const card of cards.slice(0,3)){card.open=true;card.toggle();}
  assert.deepEqual(cards.map(card=>card.open),[false,false,true,false]);
  cards[2].open=false;cards[2].toggle();assert.equal(loads,1);
  context.authenticated=false;cards[2].open=true;cards[2].toggle();assert.equal(loads,1);
});

test('invite and unbind validation preserve UTF-16 boundaries and first error', () => {
  const {rules}=fixture();
  assert.equal(rules.inviteError('短',''),'密码长度在 6 到 20 个字符');
  assert.equal(rules.inviteError('💎💎💎',''),'请输入有效的邀请码');
  assert.equal(rules.inviteError('p'.repeat(20),'💎'.repeat(64)),'');
  assert.equal(rules.inviteError('p'.repeat(20),'💎'.repeat(64)+'a'),'请输入有效的邀请码');
  assert.equal(rules.unbindError('p'.repeat(21)),'请输入当前账号密码');
  assert.equal(rules.unbindError('💎💎💎'),'');
});
