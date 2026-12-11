import assert from 'node:assert/strict';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';
import { readFileSync } from 'node:fs';
import { bindings, source, workbenchModule } from './wasm-fixture.mjs';

test('decoding a session expiry preserves the outer error across another reply',()=>{
  const ctx=createContext({workbenchModule,TextDecoder});
  runInContext(bindings,ctx);
  runInContext(readFileSync(source('../../web/core-bridge.js'),'utf8'),ctx);
  const decode=runInContext('authenticated=true;unwrap',ctx);
  const notices=[];
  ctx.showAuth=(message,failed)=>{
    notices.push([message,failed]);
    assert.throws(()=>decode({code:'401'}),e=>e.code==='401' && e.message==='本地服务请求失败。');
    assert.equal(decode({code:200,data:0}),0);
  };
  assert.throws(()=>decode({code:401,message:'原始错误'}),e=>e.code===401 && e.message==='原始错误');
  assert.deepEqual(notices,[['会话已过期，请重新登录。',true]]);
  assert.throws(()=>decode({code:'200'}),e=>e.code==='200' && e.message==='本地服务请求失败。');
});

test('shared request transport retires stale replies and preserves current payloads and errors',async()=>{
  const requests=[], alerts=[];
  const window={mygo:{call:(...args)=>new Promise((resolve,reject)=>requests.push({args,resolve,reject}))}};
  const ctx=createContext({workbenchModule,TextDecoder,window,showAuth:(...args)=>alerts.push(args)});
  runInContext(bindings,ctx);
  runInContext(readFileSync(source('../../web/core-bridge.js'),'utf8'),ctx);
  const invoke=runInContext('authenticated=true;invoke',ctx);
  let current=true;
  const stale=invoke('fixture',null,()=>current);
  assert.equal(requests[0].args[0],'Workspace.Request');
  assert.equal(requests[0].args[1],'fixture');
  assert.deepEqual({...requests[0].args[2]},{});
  current=false;
  requests[0].resolve({code:401});
  assert.equal(await stale,undefined);
  assert.deepEqual(alerts,[]);
  const failed=invoke('fixture',{page:1});
  const error=new Error('fixture transport');
  requests[1].reject(error);
  await assert.rejects(failed,reason=>reason===error);
  const live=invoke('fixture',false,()=>true);
  assert.equal(requests[2].args[2],false);
  requests[2].resolve({code:200,data:0});
  assert.equal(await live,0);
});

test('sign-out retires a shared operation without allowing its late failure to release an active schedule save',()=>{
  const events=[];
  const imports=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  imports.operation_busy=value=>events.push(['busy',!!value]);
  imports.operation_acquire_button=()=>events.push('lock');
  imports.operation_release_button=()=>events.push('unlock');
  imports.operation_status=()=>events.push('status');
  imports.operation_update_controls=()=>events.push('refresh');
  imports.shell_call_reset=index=>events.push(['reset',index]);
  imports.schedule_save_acquire=()=>events.push('schedule');
  imports.schedule_save_release=refresh=>events.push(['schedule refresh',!!refresh]);
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view:imports});
  ui.shell_register_reset();
  const old=ui.operation_begin(false);
  assert.notEqual(old,0n);
  ui.operation_start_feedback(false);
  assert.equal(ui.schedule_save_begin(false,false,false),0n);
  ui.auth_show_login(false,false);
  assert.deepEqual(events,[['busy',true],'lock','unlock',['busy',false],['reset',0]]);
  const schedule=ui.schedule_save_begin(false,false,false);
  assert.notEqual(schedule,0n);
  ui.operation_failure(old,true,true);
  ui.operation_finish(old,true);
  assert.equal(ui.schedule_save_current(schedule,true),1);
  assert.equal(ui.operation_begin(false),0n);
  assert.deepEqual(events.slice(5),[['busy',true],'schedule']);
  ui.schedule_save_finish(schedule);
  assert.deepEqual(events.slice(7),['unlock',['busy',false],['schedule refresh',true]]);
});

test('page cleanup retains registration order, including callbacks registered during cleanup',()=>{
  const ctx=createContext({workbenchModule,TextDecoder});
  runInContext(bindings,ctx);
  runInContext(readFileSync(source('../../web/core-bridge.js'),'utf8'),ctx);
  const app=runInContext('ZApp',ctx), events=[];
  let added=false;
  app.registerReset(()=> {
    events.push('first');
    if (!added) {
      added=true;
      app.registerReset(()=>events.push('late'));
    }
  });
  app.registerReset(null);
  app.registerReset(()=>events.push('second'));
  app.runResets();
  app.runResets();
  assert.deepEqual(events,['first','second','late','first','second','late']);
});

test('the Rust workspace bootstrap registers every page before restoring login or hiding the loader',()=>{
  const phases=[];
  let ui;
  const view=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  for (const [callback,phase] of [
    ['shell_register_runtime_api','shell'],['shell_mount_auth','auth'],
    ['collection_mount_api','collection'],['manager_register_api','ck-manager'],
    ['board_page_install_bridge','task-board'],['shell_mount_templates','templates'],
    ['shell_register_history_api','history'],['backpack_view_present','backpack'],
    ['settings_register_page','settings'],['shell_listen_preparing','preparing'],
    ['shell_reset_template','reset template'],['shell_restore_login','restore login'],
    ['shell_focus_auth','focus auth'],['shell_hide_loading_after','hide loader'],
  ]) view[callback]=()=>{phases.push(phase);return 0;};
  view.shell_loading_visible=()=>true;
  view.shell_run_mount=index=>ui.shell_mount_at(index);
  ({exports:ui}=new WebAssembly.Instance(workbenchModule,{view}));
  ui.shell_start_workspace();
  assert.deepEqual(phases,['shell','auth','collection','ck-manager','task-board','templates','history',
    'backpack','settings','preparing','reset template','restore login','focus auth','hide loader']);
});

test('the view registry retains exact handler keys and the previous current-view API',()=>{
  const ctx=createContext({workbenchModule,TextDecoder});
  runInContext(bindings,ctx);
  runInContext(readFileSync(source('../../web/core-bridge.js'),'utf8'),ctx);
  const app=runInContext('ZApp',ctx);
  assert.equal(app.getCurrentView(),'task-board');
  const first={onEnter(){}}, second={onEnter(){}}, custom='旧页\ud800';
  app.onView(custom,first);
  app.onView('旧页\ufffd',second);
  assert.equal(app.getViewHandler(custom),first);
  app.onView(custom,second);
  assert.equal(app.getViewHandler(custom),second);
  assert.equal(app.getViewHandler('missing'),undefined);
  app.onView(-0,first);
  assert.equal(app.getViewHandler(0),first);
  app.setCurrentView(-0);
  assert.equal(Object.is(app.getCurrentView(),-0),true);
  app.setCurrentView(0);
  assert.equal(Object.is(app.getCurrentView(),0),true);
  app.setCurrentView(custom);
  assert.equal(app.getCurrentView(),custom);
});

test('floating notifications retain literal content and retiring nodes cannot remove newer messages',()=>{
  const timers=new Map(), cancelled=[], items=[];
  let mounted=true,hostLookups=0;
  const host={replaceChildren(item){this.current=item;}};
  const clone=()=>{
    const item={classList:{add(name){item.leaving=name;}},remove(){if(host.current===item)host.current=null;}};
    items.push(item);return item;
  };
  const ctx=createContext({workbenchModule,TextDecoder,
    document:{getElementById(id){
      if(id==='toast-container'){hostLookups++;return mounted?host:null;}
      return {content:{firstElementChild:{cloneNode:clone}}};
    }},
    clearTimeout:key=>cancelled.push(key),setTimeout:(fn,ms)=>{const key=timers.size+1;timers.set(key,{fn,ms});return key;},
  });
  runInContext(bindings,ctx);
  runInContext(readFileSync(source('../../web/core-bridge.js'),'utf8'),ctx);
  runInContext("showToast('<提示>');showToast('')",ctx);
  assert.equal(hostLookups,1);
  assert.equal(host.current.textContent,'<提示>');assert.equal(host.current.className,'floating-toast');
  assert.equal(timers.get(1).ms,2400);
  timers.get(1).fn();
  assert.equal(items[0].leaving,'is-leaving');assert.equal(timers.get(2).ms,180);
  runInContext("showToast('错误',true)",ctx);
  assert.equal(host.current.className,'floating-toast is-error');assert.equal(host.current.textContent,'错误');
  timers.get(2).fn();assert.equal(host.current,items[1]);
  mounted=false;runInContext("showToast('无容器')",ctx);
  assert.deepEqual(cancelled,[0,1]);
  timers.get(3).fn();timers.get(4).fn();assert.equal(host.current,null);
});

test('Rust starts the workspace in order and installs a wall-clock timer only when visible',()=>{
  for(const hasClock of [true,false]){
    const calls=[], uptime={}, notices=[], pin={checked:false,disabled:true};
    let now=10000,tick,notify;
    let loader={hidden:false,classList:{toggle(name,on){assert.equal(on,true);calls.push(name);}}},finish;
    const initialLoader=loader;
    const ctx=createContext({workbenchModule,TextDecoder,Date:{now:()=>now},
      document:{querySelector:selector=>selector==='#loadingPage' ? loader
        : selector==='#window-pin' ? pin : selector==='#app-uptime' && hasClock ? uptime : null},
      window:{mygo:{on(event,fn){calls.push(event);notify=fn;},call(method){calls.push(method);return Promise.resolve(true);}}},
      unwrap:reply=>reply,
      showToast:msg=>notices.push(msg),setInterval(fn,ms){calls.push(ms);tick=fn;},
      setTimeout(fn,ms){calls.push(ms);finish=fn;},
    });
    for(const name of ['resetTemplate','restoreRememberedLogin','focusAuthEntry']){
      ctx[name]=()=>calls.push(name);
    }
    runInContext(bindings,ctx);
    runInContext('workbenchRules.shell.startPage()',ctx);
    assert.deepEqual(calls,['zhisuan-runtime-preparing',...(hasClock?[1000]:[]),
      'resetTemplate','restoreRememberedLogin','focusAuthEntry','Workspace.WindowAlwaysOnTop','is-leaving',180]);
    assert.equal(loader.hidden,false);
    loader={hidden:false};finish();
    assert.equal(initialLoader.hidden,true);assert.equal(loader.hidden,false);
    for(const absent of [null,{hidden:true}]){
      loader=absent;calls.length=0;
      runInContext("workbenchRules.shell.startPage('unknown-page')",ctx);
      assert.ok(calls.includes('resetTemplate'));
      assert.equal(calls.includes(180),false);
    }
    if(hasClock){
      assert.equal(uptime.textContent,'0天00小时00分钟00秒');
      for(const [delta,expected] of [
        [999,'0天00小时00分钟00秒'],[60000,'0天00小时01分钟00秒'],
        [3600000,'0天01小时00分钟00秒'],[90061000,'1天01小时01分钟01秒'],
        [-1,'-1天-1小时-1分钟-1秒'],
      ]){
        now=10000+delta;tick();assert.equal(uptime.textContent,expected);
      }
    }
    for(const part of ['browsers','driver',null])notify(part);
    assert.deepEqual(notices,['正在准备 Chromium，完成后将打开浏览器。','正在准备浏览器驱动，请稍候。','正在准备浏览器驱动，请稍候。']);
  }
});

function fixture() {
  const nodes = new Map();
  const document = { querySelector(selector) {
    if (!nodes.has(selector)) {
      const classes = new Set();
      nodes.set(selector, { classes, classList: {
        toggle(key, enabled) { if (enabled) classes.add(key); else classes.delete(key); },
      } });
    }
    return nodes.get(selector);
  } };
  const context = createContext({ workbenchModule, TextDecoder, document });
  const rules = runInContext(bindings + '\nworkbenchRules.shell', context);
  runInContext(readFileSync(source('../../web/core-bridge.js'),'utf8'),context);
  return { rules, nodes };
}

test('device clock status preserves the warning boundary, wording and last known title', () => {
  const { rules, nodes } = fixture();
  for (const [server, label, warning] of [
    [5000, '☑️设备时间与北京时间完全一致☑️', false],
    [3000, '⚠️设备时间快了2000毫秒⚠️', false],
    [7000, '⚠️设备时间慢了2000毫秒⚠️', false],
    [2999.5, '⚠️设备时间快了2000.5毫秒⚠️，建议同步电脑时间', true],
    [7001, '⚠️设备时间慢了2001毫秒⚠️，建议同步电脑时间', true],
  ]) {
    assert.equal(rules.clock(5000, server), warning);
    const node = nodes.get('#statusbar-beijing-time');
    assert.equal(node.textContent, label);
    assert.equal(node.title, label);
    assert.equal(node.classes.has('is-warn'), warning);
    assert.equal(node.hidden, false);
  }
  const node = nodes.get('#statusbar-beijing-time');
  const title = node.title;
  for (const invalid of [0, -1, Infinity, NaN]) {
    assert.equal(rules.clock(5000, invalid), false);
    assert.equal(node.title, title);
    assert.equal(node.textContent, '无法获取到北京时间');
    assert.equal(node.classes.has('is-warn'), false);
  }
});

test('late clock and notice replies after a logout cannot replace a new session', async () => {
  const pending = [], notifications = [], resetters = [];
  const nodes = new Map();
  const get = id => {
    if (!nodes.has(id)) nodes.set(id, {
      classList: { toggle() {}, remove() {} }, querySelectorAll: () => [],
      content:{firstElementChild:{cloneNode:()=>({title:'',lastElementChild:{firstElementChild:{},lastElementChild:{remove(){}}}})}},
      addEventListener() {}, replaceChildren(node) { this.rendered=node; }, close() {},
    });
    return nodes.get(id);
  };
  const context = createContext({
    TextDecoder, workbenchModule, get, authenticated: true,
    document: { querySelector: selector => get(selector.slice(1)), querySelectorAll: () => [] },
    ZUI: { el() {} }, ZApp: { registerReset: fn => resetters.push(fn) },
    clearInterval() {}, clearTimeout() {}, showToast: text => notifications.push(text),
    window: { mygo: { call: () => new Promise((resolve,reject) => pending.push({resolve,reject})) } },
  });
  const run = code => runInContext(code, context);
  run(bindings);
  run("workbenchRules.shell.startPage('shell')");
  run('updateCurrentUserMeta = () => {};');
  for (const lateFails of [false, true]) {
    pending.length = 0;
    const oldClock = run('checkBeijingTimeDeviation()'), oldAd = run('window.refreshStatusbarAd()');
    run('authenticated = false');
    resetters.forEach(fn => fn());
    run('authenticated = true');
    const newClock = run('checkBeijingTimeDeviation()'), newAd = run('window.refreshStatusbarAd()');
    pending[2].resolve({code:200,data:{serverTime:Date.now()}});
    pending[3].resolve({code:200,data:[{content:'current'}]});
    await Promise.all([newClock, newAd]);
    const label = get('statusbar-beijing-time').textContent;
    if (lateFails) {
      pending[0].reject(new Error('old clock'));
      pending[1].reject(new Error('old ad'));
    } else {
      pending[0].resolve({code:200,data:{serverTime:1}});
      pending[1].resolve({code:200,data:[{content:'old'}]});
    }
    await Promise.all([oldClock, oldAd]);
    assert.equal(get('statusbar-center').rendered.title, 'current');
    assert.equal(get('statusbar-beijing-time').textContent, label);
    assert.deepEqual(notifications, []);
  }
});

function runtimeFixture() {
  const nodes=new Map(), requests=[], decoded=[], notices=[], runs=[], resets=[];
  const get=id=>{
    if(!nodes.has(id)) nodes.set(id,{
      value:'',textContent:'',classList:{toggle(){}},replaceChildren(){},querySelectorAll:()=>[],
      addEventListener(event,listener){this[event]=listener;},
      showModal(){this.open=true;},close(){this.open=false;this.closed?.();},
    });
    return nodes.get(id);
  };
  const dialog=get('browser-runtime-dialog');
  dialog.addEventListener=(event,listener)=>{if(event==='close')dialog.closed=listener;};
  const call=(...args)=>new Promise((resolve,reject)=>requests.push({args,resolve,reject}));
  const unwrap=reply=>{decoded.push(reply);if(reply.error)throw new Error(reply.error);return reply.data;};
  const context=createContext({
    workbenchModule,TextDecoder,get,authenticated:true,window:{mygo:{call}},unwrap,
    document:{querySelector:selector=>get(selector.slice(1)),querySelectorAll(selector){
      if(selector.includes('#close-browser-runtime'))return [get('close-browser-runtime')];
      return selector.startsWith('#') ? [get(selector.slice(1))] : [];
    }},
    ZApp:{registerReset:callback=>resets.push(callback)},showToast:(...args)=>notices.push(args),
    run(_button,_status,work){const done=work();runs.push(done);return done;},
    invoke:async(command,payload,current)=>{
      try {
        const reply=await call('Workspace.Request',command,payload);
        return current() ? unwrap(reply) : undefined;
      } catch (error) { if (current()) throw error; }
    },
    setTimeout:()=>1,clearTimeout(){},setInterval:()=>1,clearInterval(){},
  });
  const shell=runInContext(bindings+"\nworkbenchRules.shell.startPage('shell'); workbenchRules.shell",context);
  assert.equal(typeof context.window.ZUI?.confirm,'function');
  return {shell,context,get,dialog,requests,decoded,notices,runs,resets};
}

test('browser configuration keeps saved field types and trims only host and port when preparing a draft',()=>{
  const {shell,get}=runtimeFixture();
  const saved={host:'',port:8788,token:null,enabled:false,extra:'legacy'};
  assert.deepEqual({...shell.configFields(saved)},saved);
  assert.equal(get('browser-api-host').value,'127.0.0.1');
  assert.equal(get('browser-api-port').value,8788);
  assert.equal(get('browser-api-token').value,'');
  get('browser-api-host').value='\u3000\uFEFF';
  get('browser-api-port').value='\u3000 0042 \uFEFF';
  get('browser-api-token').value=' \uD800 ';
  assert.deepEqual({...shell.configFields({},true)},{
    host:'127.0.0.1',port:'0042',token:' \uD800 ',enabled:true,
  });
});

test('closing a browser configuration dialog retires its saved fields and draft probe',async()=>{
  const {shell,get,dialog,requests,decoded,notices}=runtimeFixture();
  get('browser-runtime-status').click();
  assert.deepEqual(requests[0].args.slice(0,2),['Workspace.Request','getValue']);
  dialog.close();
  get('browser-runtime-status').click();
  const current={data:{host:'current',port:'8788',token:'synthetic'}};
  requests[1].resolve(current);
  await new Promise(setImmediate);
  requests[0].resolve({code:401,error:'retired read'});
  await new Promise(setImmediate);
  assert.equal(get('browser-api-host').value,'current');
  assert.deepEqual(decoded,[current]);
  shell.showRuntimeStatus(true,'已确认的连接','http://confirmed:8788');
  get('browser-api-host').value=' draft ';
  get('browser-api-port').value=' 4567 ';
  get('browser-api-token').value=' synthetic ';
  const checking=shell.probe(true,true,false,false);
  assert.equal(requests[2].args[0],'Workspace.CheckBrowserApiStatus');
  assert.deepEqual({...requests[2].args[1]},{host:'draft',port:'4567',token:' synthetic ',enabled:true});
  assert.equal(get('browser-runtime-result').textContent,'正在检测连接…');
  assert.equal(get('browser-runtime-baseurl').textContent,'http://draft:4567');
  dialog.close();
  assert.equal(get('browser-runtime-result').textContent,'已确认的连接');
  assert.equal(get('browser-runtime-baseurl').textContent,'http://confirmed:8788');
  assert.equal(get('check-browser-runtime').disabled,false);
  requests[2].resolve({code:401,error:'retired probe'});
  assert.equal(await checking,false);
  assert.deepEqual(decoded,[current]);
  assert.deepEqual(notices,[]);
});

test('saving browser configuration still checks the persisted connection without closing a newer dialog',async()=>{
  const {get,dialog,requests,notices,runs}=runtimeFixture();
  get('browser-runtime-status').click();
  requests[0].resolve({data:{host:'',port:8788,token:'synthetic',enabled:false}});
  await new Promise(setImmediate);
  assert.equal(get('browser-api-host').value,'127.0.0.1');
  // A real input exposes its value as a string after saved data is displayed.
  get('browser-api-port').value='8788';
  get('save-browser-runtime').click();
  assert.deepEqual(requests[1].args.slice(0,2),['Workspace.Request','setValue']);
  assert.equal(requests[1].args[2].key,'browser_api_config');
  assert.deepEqual({...requests[1].args[2].value},{host:'127.0.0.1',port:'8788',token:'synthetic',enabled:true});
  dialog.close();
  get('browser-runtime-status').click();
  requests[2].resolve({data:{host:'new',port:'4567'}});
  requests[1].resolve({data:null});
  await new Promise(setImmediate);
  assert.deepEqual(requests[3].args,['Workspace.CheckBrowserRuntime']);
  requests[3].resolve({data:{available:true,message:'connected'}});
  await runs[0];
  assert.equal(dialog.open,true);
  assert.equal(get('browser-api-host').value,'new');
  assert.equal(get('browser-runtime-result').textContent,'connected');
  assert.equal(notices.at(-1)[0],'配置已保存，连接成功');
});

test('navigation preserves leave order, repeated entry, duplicate tabs and busy click handling', () => {
  const events=[];
  const section=id=>({id,hidden:false});
  const tab=view=>({dataset:{view},current:null,addEventListener(_,fn){this.click=fn;},
    setAttribute(key,value){assert.equal(key,'aria-current');this.current=value;},
    removeAttribute(key){assert.equal(key,'aria-current');this.current=null;}});
  const sections=['task-board','custom\ud800','custom\ufffd'].map(section);
  const tabs=['custom\ud800','custom\ud800','custom\ufffd','diagnostics'].map(tab);
  const context=createContext({workbenchModule,TextDecoder,authenticated:true,busy:false,
    clearTimeout:id=>events.push('stop '+id),leaveCollectionView:()=>events.push('leave'),
    closeSettingsDrawer:()=>events.push('close'),openSettingsDrawer:()=>events.push('drawer'),
    ZApp:{getViewHandler:v=>({onEnter:()=>events.push(['enter',v])})},
    document:{querySelectorAll:s=>s.includes('section')?sections:tabs}});
  const shell=runInContext(bindings+'\nworkbenchRules.shell',context);
  shell.bindNavigation();
  context.busy=true;tabs[0].click();assert.deepEqual(events,[]);
  assert.equal(shell.getCurrentView(),'task-board');
  shell.openView('custom\ud800');
  assert.deepEqual(events,['stop undefined','leave','close','stop undefined',['enter','custom\ud800']]);
  assert.deepEqual(sections.map(s=>s.hidden),[true,false,true]);
  assert.deepEqual(tabs.map(t=>t.current),['page','page',null,null]);
  assert.equal(shell.getCurrentView(),'custom\ud800');
  assert.equal(runInContext('workbenchRules.boardRefresh.version()',context),1n);
  assert.equal(runInContext('workbenchRules.scheduleEditor.pollVersion()',context),1n);
  context.busy=false;events.length=0;tabs[3].click();assert.deepEqual(events,['drawer']);
  assert.equal(shell.getCurrentView(),'custom\ud800');
  events.length=0;tabs[0].click();assert.deepEqual(events.at(-1),['enter','custom\ud800']);
  context.authenticated=false;events.length=0;shell.openView('unknown');
  assert.equal(shell.getCurrentView(),'unknown');
  assert.ok(sections.every(s=>s.hidden));assert.ok(tabs.every(t=>!t.current));
  assert.deepEqual(events,['stop undefined','leave','close','stop undefined']);
  events.length=0;shell.openView('custom\ud800');
  assert.deepEqual(sections.map(s=>s.hidden),[true,false,true]);
  assert.equal(events.some(event=>Array.isArray(event)),false);
});

test('notice rotation skips blanks, checks the untrimmed URL prefix and ignores retired intervals', () => {
  let rows = [], active = '', timer, shown;
  const view=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  Object.assign(view,{
    notice_text_length:i=>{ const c=rows[i]?.content; active=typeof c==='string'?c:''; return active.length; },
    notice_row_type:i=>Number(rows[i]?.type),
    notice_url:i=>{ const u=rows[i]?.url; active=typeof u==='string'?u:''; return active.length; },
    code_unit:i=>active.charCodeAt(i),
    notice_show:(i,_ts,_te,_us,urlEnd)=>{shown=[i,!!urlEnd];},
    notice_interval:(generation,ms)=>{timer=[generation,ms];},
  });
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view});
  rows=[null,{content:'　'},{content:'一',type:'2',url:'hTTps://example.test/a '},
    {content:'二',type:2,url:' https://example.test'},{content:'三',type:1,url:'http://example.test'}];
  ui.notice_replace(rows.length);assert.deepEqual(shown,[2,true]);assert.equal(timer[1],10000);
  const old=timer[0];
  ui.notice_tick(old);assert.deepEqual(shown,[3,false]);ui.notice_tick(old);assert.deepEqual(shown,[4,false]);
  ui.notice_tick(old);assert.deepEqual(shown,[2,true]);
  rows=[{content:'新',type:2,url:'http://example.test'}];ui.notice_replace(1);
  assert.equal(timer[1],0);assert.deepEqual(shown,[0,true]);
  rows=[];ui.notice_replace(0);assert.deepEqual(shown,[-1,false]);
  ui.notice_tick(old);assert.deepEqual(shown,[-1,false]);
});

test('a pending notice refresh keeps the previous rotation until the newest reply is accepted', () => {
  const view = Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  let payload=[], rows=[], active='', generation, shown;
  Object.assign(view,{
    notice_commit: ok => {rows=ok ? payload : []; return rows.length;},
    notice_text_length: i => { active=String(rows[i] ?? ''); return active.length; },
    notice_row_type: () => NaN,
    code_unit: i => active.charCodeAt(i),
    notice_show: index => {shown=rows[index] ?? 'declaration';},
    notice_interval: token => {generation=token;},
  });
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view});
  payload=['old one','old two'];
  ui.notice_response(ui.shell_request(false),true,true);
  const old=ui.shell_request(false), newer=ui.shell_request(false);
  ui.notice_tick(generation);assert.equal(shown,'old two');
  payload=['expired'];ui.notice_response(old,true,true);assert.equal(shown,'old two');
  payload=['current'];ui.notice_response(newer,true,true);assert.equal(shown,'current');
  ui.notice_response(old,true,false);assert.equal(shown,'current');
  const retired=ui.shell_request(false);ui.shell_reset();
  ui.notice_response(retired,true,false);assert.equal(shown,'current');
  ui.notice_response(ui.shell_request(false),false,false);assert.equal(shown,'current');
  ui.notice_response(ui.shell_request(false),true,false);assert.equal(shown,'declaration');
});

test('account header masks UTF-16 units only in the status bar and hides invalid expiration', () => {
  const {rules,nodes}=fixture();
  const value=id=>nodes.get('#'+id).textContent;
  for (const [name,masked] of [[null,'-'],['　 ','****'],['abc','***'],['12345','1****'],
    [' 12345678901 ','123****8901'],['ＡＢＣＤＥＦＧＨＩＪＫ','ＡＢＣＤ****ＩＪＫ'],['💎1234','\ud83d****4']]) {
    rules.accountMeta({userName:name,expireTime:NaN});
    assert.equal(value('statusbar-account-masked'),masked);
    assert.equal(value('summary-username'),name || '-');
    assert.equal(value('account-settings-name'),name || '-');
    assert.equal(value('statusbar-expire-time'),'');
    assert.equal(value('account-settings-expiry'),'-');
    assert.equal(nodes.get('#statusbar-expire-item').hidden,true);
  }
  rules.accountMeta({userName:'abc',expireTime:'1000'});
  assert.equal(value('summary-expire-time'),'1970-01-01 08:00:01');
  assert.equal(nodes.get('#statusbar-expire-item').title,'到期时间：1970-01-01 08:00:01');
  assert.equal(nodes.get('#statusbar-expire-item').hidden,false);
  rules.accountMeta({expireTime:8640000000000001});
  assert.equal(nodes.get('#statusbar-expire-item').title,'');
});
