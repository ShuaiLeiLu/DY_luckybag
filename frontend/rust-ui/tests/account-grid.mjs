import assert from 'node:assert/strict';
import test from 'node:test';
import {createContext,runInContext} from 'node:vm';
import {bindings,workbenchModule} from './wasm-fixture.mjs';

function fixture() {
  const fields=new Map();
  const node=id=>{
    if(!fields.has(id)) fields.set(id,{});
    return fields.get(id);
  };
  const grid=runInContext(bindings+'\nworkbenchRules.accountGrid',createContext({
    workbenchModule,TextDecoder,document:{querySelector:node},
  }));
  return {grid,node};
}

function boardBridge(globals = {}) {
  const context = createContext({
    workbenchModule,TextDecoder,window:{},get:()=>null,
    taskAccountCatalog:[],loadedTaskAccountGroupIds:[],...globals,
  });
  runInContext(bindings,context);
  if (globals.checkBrowserRuntime) context.checkBrowserRuntime = globals.checkBrowserRuntime;
  if (globals.showBrowserRuntimeStatus) context.showBrowserRuntimeStatus = globals.showBrowserRuntimeStatus;
  runInContext("workbenchRules.shell.startPage('task-board')",context);
  return context;
}

function tableRow(){
  const cells=[];
  return {cells,insertCell(){ const cell={}; cells.push(cell); return cell; }};
}

test('workbench mounts controls and child panels in order and resets pending refreshes',()=>{
  const events=[], buttons=new Map(), page='task-board';
  const decoder=new TextDecoder();
  let ui;
  const text=(offset,length)=>decoder.decode(new Uint8Array(ui.memory.buffer,offset,length));
  const view=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(entry=>[entry.name,()=>0]));
  Object.assign(view,{
    code_unit:index=>page.charCodeAt(index),
    board_page_present:()=>true,
    board_preference_listen:(s,n)=>events.push(text(s,n)),
    board_page_listen(s,n,e,m,index){
      const selector=text(s,n);
      buttons.set(selector,index);
      events.push([selector,text(e,m)]);
    },
    board_page_bind_panels:()=>events.push('child panels'),
    board_page_register:()=>events.push('register'),
    board_page_dispatch:(p,n)=>events.push(text(p,n)),
    board_page_refresh_catalog:()=>events.push('catalog'),
    board_page_refresh_live:()=>events.push('live'),
    board_page_refresh_schedules:()=>events.push('schedules'),
    board_page_enter_collection:()=>events.push('collection'),
    board_live_timer:delay=>events.push(['timer',delay]),
    board_page_clear_live:()=>events.push('clear live'),
    board_page_clear_groups:()=>events.push('clear groups'),
    board_page_clear_catalog:()=>events.push('clear catalog'),
    board_page_redraw:()=>events.push('redraw'),
  });
  ({exports:ui}=new WebAssembly.Instance(workbenchModule,{view}));
  ui.shell_start_page(page.length);
  assert.deepEqual(events.slice(0,3),['#board-task-concurrency','#save-board-task-concurrency','#window-pin']);
  assert.ok(events.findIndex(row=>Array.isArray(row)&&row[0]==='#start-live-lottery')<events.indexOf('child panels'));
  assert.ok(events.findIndex(row=>Array.isArray(row)&&row[0]==='#account-grid-select-all')>events.indexOf('child panels'));
  assert.equal(events.at(-1),'register');
  events.length=0;
  ui.board_page_event(buttons.get('#refresh-task-accounts'),true);
  ui.board_page_event(buttons.get('#task-account-open'),true);
  ui.board_page_event(buttons.get('#task-account-open'),false);
  assert.deepEqual(events,['loadGroups']);
  events.length=0;
  ui.board_page_enter();
  assert.deepEqual(events,['catalog','live','schedules','collection']);
  events.length=0;
  const catalog=ui.board_catalog_begin(), live=ui.board_live_version();
  ui.board_page_reset();
  assert.deepEqual(events,[['timer',0],'clear live','clear groups','clear catalog','redraw']);
  assert.equal(Boolean(ui.board_catalog_current(catalog,true)),false);
  assert.notEqual(ui.board_live_version(),live);
});

function refreshFixture() {
  const wire=[],decoded=[],published=[],runtime=[],notices=[],timers=new Map();
  let nextTimer=0;
  const call=(...args)=>new Promise((resolve,reject)=>wire.push({args,resolve,reject}));
  const unwrap=reply=>{
    decoded.push(reply);
    if (reply.error) throw new Error(reply.error);
    return reply.data;
  };
  const context=createContext({
    workbenchModule,TextDecoder,authenticated:true,window:{mygo:{call}},unwrap,
    invoke:async(method,data,current)=>{
      try {
        const reply=await call('Workspace.Request',method,data);
        return current() ? unwrap(reply) : undefined;
      } catch (error) { if (current()) throw error; }
    },
    get:()=>({hidden:false}),liveLotteryActive:()=>true,
    renderTaskAccounts:groups=>published.push(['catalog',groups]),
    showLiveLotteryTask:task=>published.push(['live',task]),
    showBrowserRuntimeStatus:(...args)=>runtime.push(args),
    checkBrowserRuntime:()=>runtime.push('probe'),
    showToast:(...args)=>notices.push(args),
    clearTimeout:id=>timers.delete(id),
    setTimeout:(callback,delay)=>{const id=++nextTimer;timers.set(id,{callback,delay});return id;},
  });
  const refresh=runInContext(bindings+'\nworkbenchRules.boardRefresh',context);
  context.showBrowserRuntimeStatus=(...args)=>runtime.push(args);
  context.checkBrowserRuntime=()=>runtime.push('probe');
  return {refresh,context,wire,decoded,published,runtime,notices,timers};
}

test('workbench catalog ignores stale native replies and falls back to the stored catalog in order',async()=>{
  const {refresh,wire,decoded,published,runtime,notices}=refreshFixture();
  const old=refresh.catalog(), current=refresh.catalog();
  assert.deepEqual(wire.map(item=>item.args),[['Workspace.SyncBrowserCatalog'],['Workspace.SyncBrowserCatalog']]);
  wire[0].resolve({code:401,error:'stale'});
  await old;
  assert.equal(decoded.length,0);
  assert.equal(wire.length,2);
  wire[1].resolve({data:{available:false}});
  await new Promise(setImmediate);
  assert.deepEqual(wire[2].args,['Workspace.Request','listBrowserGroups',undefined]);
  wire[2].resolve({data:[{id:2}]});
  await current;
  assert.deepEqual(published,[['catalog',[{id:2}]]]);
  assert.deepEqual(runtime,['probe']);
  const synced=refresh.catalog();
  wire[3].resolve({data:{available:true,baseUrl:'fixture',groups:[]}});
  await synced;
  assert.equal(wire.length,4);
  assert.deepEqual(runtime,['probe',[true,'连接成功','fixture']]);
  assert.deepEqual(published.at(-1),['catalog',[]]);
  assert.deepEqual(notices,[]);
});

test('only the current workbench task reply can publish state or schedule another poll',async()=>{
  const {refresh,context,wire,decoded,published,notices,timers}=refreshFixture();
  const old=refresh.live(), current=refresh.live();
  assert.deepEqual(wire.map(item=>item.args),[['Workspace.LiveLotteryRunStatus'],['Workspace.LiveLotteryRunStatus']]);
  wire[0].resolve({code:401,error:'stale status'});
  await old;
  assert.equal(decoded.length,0);
  assert.equal(timers.size,0);
  const task={tasks:[{status:'waiting'}]};
  wire[1].resolve({data:task});
  await current;
  assert.deepEqual(published,[['live',task]]);
  assert.deepEqual(Array.from(timers.values(),timer=>timer.delay),[1500]);
  const leaving=refresh.live();
  context.authenticated=false;
  wire[2].reject(new Error('inactive'));
  await leaving;
  assert.deepEqual(notices,[]);
  assert.equal(timers.size,0);
  await refresh.live();
  assert.equal(wire.length,3);
});

test('task startup uses the confirmed route and keeps the existing IPC and refresh order',async()=>{
  const events=[];
  let status='idle', usable=[];
  const ctx=createContext({workbenchModule,TextDecoder,get:()=>({}),availableTemplates:[],authenticated:true,
    loadedTaskAccountWindows:()=>[{window:{id:1}}],
    availableCollectionCookies:()=>{events.push('usable');return usable;},
    collectionCookieList:()=>[{status:2}],
    run:(_button,_status,operation)=>operation(),
    window:{
      mygo:{call:async(...args)=>{
        events.push(JSON.parse(JSON.stringify(args)));
        if (args[0]==='Workspace.LotteryCollectionStatus') return {status};
        return {id:'reply'};
      }},
      confirmStartWithAccountCookies:async prompt=>{events.push(prompt);return false;},
      stopTasksAndCollectionAfterCancelledStart:async()=>events.push('cancel'),
    },
    unwrap:reply=>reply,
    invoke:async(action,body)=>{events.push([action,JSON.parse(JSON.stringify(body))]);return {scope:{id:'scope'}};},
    showLiveLotteryTask:reply=>events.push(['publish',reply.id]),
    refreshLiveLotteryTask:()=>events.push('refresh'),
    enterCollectionView:()=>events.push('enter'),
  });
  const grid=runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  const start=()=>grid.startSelected([{value:'01',dataset:{templateId:'3'}}]);
  await start();
  assert.deepEqual(events.splice(0),[
    ['Workspace.LotteryCollectionStatus'],'usable',
    '可用采集 CK 为 0，是否继续使用当前运行的账号 CK 进行采集并开始任务？','cancel',
  ]);
  status='stopping';
  await start();
  const accounts=[{windowId:1,templateId:3}];
  assert.deepEqual(events.splice(0),[
    ['Workspace.LotteryCollectionStatus'],['liveCollectionScope',{accounts,taskType:'bound'}],
    ['Workspace.SetLotteryCollectionScope',{id:'scope'}],['Workspace.StartBoundLiveTasks',accounts],
    ['publish','reply'],'refresh','enter',
  ]);
  status='idle'; usable=['fixture'];
  await start();
  assert.deepEqual(events,[
    ['Workspace.LotteryCollectionStatus'],'usable','usable',
    ['Workspace.StartLiveTasksUsingGroupCollection',accounts,'bound',['fixture']],['publish','reply'],'refresh','enter',
  ]);
  events.length=0;
  let resolveLate;
  ctx.window.mygo.call=method=>new Promise(resolve=>{events.push(method);resolveLate=resolve;});
  const late=start();
  ctx.authenticated=false;
  resolveLate({status:'running'});
  await late;
  assert.deepEqual(events,['Workspace.LotteryCollectionStatus']);
});

test('collecting the selected windows keeps exact IDs and valid group numbers in catalog order',()=>{
  const selected=['01','\ud800'], emitted=[];
  const groups=[
    {id:8,windows:['1']},{id:3,windows:['01']},{id:3,windows:['\ud800']},
    {id:0,windows:['01']},{id:2.5,windows:['01']},{id:Infinity,windows:['01']},
    {id:7,windows:['\ufffd']},{id:4,windows:['01','01']},
  ];
  let active='';
  const view=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(entry=>[entry.name,()=>0]));
  Object.assign(view,{
    code_unit:i=>active.charCodeAt(i),
    workspace_selected_window_id(i){active=selected[i];return active.length;},
    workspace_window_count:i=>groups[i].windows.length,
    workspace_window_id(g,w){active=groups[g].windows[w];return active.length;},
    workspace_group_number:i=>groups[i].id,
    workspace_emit_group_number:id=>emitted.push(id),
  });
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view});
  ui.workspace_groups_for_windows(groups.length,selected.length);
  assert.deepEqual(emitted,[3,3,4]);
});

test('native group and window menus keep their original labels, actions and order',()=>{
  const {grid}=fixture();
  const items=group=>Array.from(grid.menu(group),item=>[item.label,item.action]);
  assert.deepEqual(items(true),[['加载窗口','group-load'],['移除窗口','group-remove']]);
  assert.deepEqual(items(false),[['打开窗口','open'],['开始任务','start'],['停止任务','stop'],['移除窗口','remove']]);
});

test('menu actions resolve current DOM rows and remove only loaded windows in the selected group',async()=>{
  const input = {value:'\ud800',checked:false};
  const notices=[], events=[];
  const ctx = createContext({workbenchModule,TextDecoder,authenticated:true,busy:false,
    get:()=>({querySelectorAll:()=>[input]}),
    loadedTaskAccountWindows:()=>[
      {group:{id:'\ud800'},window:{id:7}},{group:{id:'\ufffd'},window:{id:8}},
      {group:{id:'\ud800'},window:{id:'07'}},
    ],
    loadTaskAccountGroups:options=>{ events.push(JSON.parse(JSON.stringify(options))); return true; },
    run:(_,__,operation)=>operation(),
    window:{mygo:{call:async(method,windows)=>{
      assert.equal(method,'Workspace.RemoveTaskWindows');
      events.push(Array.from(windows));
      return {cleanupFailed:false};
    }}},
    unwrap:reply=>reply,persistTaskAccountLoadState:()=>{},syncAccountWorkspaceView:()=>{},
    updateTaskAccountControls:()=>{},refreshLiveLotteryTask:async()=>{},
    showToast:(message,failed)=>notices.push([message,failed]),
  });
  const grid = runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  const group = {contextType:'group',group:{id:'\ud800',name:'甲{error}'}};
  await grid.menuAction(group,'group-load');
  assert.equal(input.checked,true);
  await grid.menuAction(group,'group-remove');
  await grid.menuAction({contextType:'window',window:{id:'\ufffd'}},'stop');
  await grid.menuAction({...group,group:{id:'\ufffd'}},'group-load');
  ctx.busy = true;
  await grid.menuAction(group,'group-remove');
  assert.deepEqual(events,[{append:true,groupIds:['\ud800']},[7,'07']]);
  assert.deepEqual(notices,[['已加载分组「甲{error}」的窗口',false],['已移除 2 个窗口并停止任务',false],
    ['请勾选窗口',true],['分组已不存在，请刷新分组列表',true]]);
});

test('stopping idle selections only marks the exact loaded window ID and redraws',async()=>{
  const first={id:'01'}, second={id:1}, redraws=[];
  const ctx=createContext({workbenchModule,TextDecoder,
    liveLotteryTask:[], liveLotteryMembers:task=>task,
    selectedTaskAccounts:()=>[{value:'01'}],
    loadedTaskAccountWindows:()=>[{window:first},{window:second}],
    syncAccountWorkspaceView:()=>redraws.push('redraw'),
  });
  const grid=runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  await grid.stopSelected();
  assert.equal(first.localStopped,true);
  assert.equal(second.localStopped,undefined);
  assert.deepEqual(redraws,['redraw']);
});

test('task start preflight validates only saved configurations and keeps selected account order',()=>{
  const messages=[], events=[], saved={rounds:1};
  const ctx=createContext({workbenchModule,TextDecoder,
    availableTemplates:[{id:9,name:'模板甲',savedPayload:saved,payload:{rounds:2}}],
    rememberEditorInTemplate:()=>events.push('remember'),
    loadedTaskAccountWindows:()=>[{window:{id:1}}],
    validateTemplateConfig:(config,id)=>{events.push(['validate',config,id]);return '';},
    showToast:(message,failed)=>messages.push([message,failed]),
  });
  const grid=runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  const selected=(value,templateId)=>({value,dataset:{templateId}});
  assert.equal(grid.prepareStart([selected('1','')]),undefined);
  assert.deepEqual(JSON.parse(JSON.stringify(grid.prepareStart([
    selected('01','9'),selected('2','9'),selected('3','999'),
  ]))),[{windowId:1,templateId:9},{windowId:2,templateId:9},{windowId:3,templateId:999}]);
  assert.deepEqual(events,['remember','remember',['validate',saved,9]]);
  assert.deepEqual(messages,[['请先为所选窗口选择任务模板',true],
    ['模板「模板甲」有未保存的修改，本次启动使用已保存的配置',false]]);
});

test('template assignment keeps row IDs and commits cache before syncing or refreshing',async()=>{
  const events=[], cache = {};
  const picker = {value:''};
  const selected = [{value:'01'}];
  const ctx = createContext({workbenchModule,TextDecoder,
    get:()=>picker,selectedTaskAccounts:()=>selected,
    availableTemplates:[{id:'9',name:'ignored'},{id:9,name:'甲{template}'}],
    readTaskWindowTemplateCache:()=>cache,
    writeTaskWindowTemplateCache:value=>events.push(['cache',{...value}]),
    syncTemplateWithRunning:async template=>{events.push(['sync',template.id]);return {result:{queued:[1]}};},
    refreshTaskAccounts:async()=>events.push('refresh'),
    syncAccountWorkspaceView:()=>events.push('redraw'),
    liveLotteryMembers:task=>task,
    liveLotteryTask:[
      {windowId:'01',templateId:4,status:'waiting'},
      {windowId:2,templateId:'6',status:'joined'},
      {windowId:3,templateId:8,status:'completed'},
      {windowId:4,templateId:0,status:'prepared'},
    ],
    unwrap:reply=>reply,
    window:{mygo:{call:async(name,payload)=>{
      events.push(payload ? [name,payload] : name);
      return name === 'Workspace.LotteryCollectionStatus' ? {status:'stopping'} : {};
    }}},
    invoke:async(name,payload)=>{
      events.push([name,JSON.parse(JSON.stringify(payload))]);
      return name === 'liveCollectionScope' ? {scope:{id:7}} : {};
    },
    run:(_,__,operation)=>operation(),
    showToast:(message,failed)=>events.push([message,failed]),
  });
  const grid = runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  const win = {id:'01',templateId:4};
  await grid.assignWindowTemplate(picker,win);
  assert.equal(picker.value,'4');
  assert.deepEqual(events,[]);
  picker.value = '9';
  await grid.assignWindowTemplate(picker,win);
  assert.deepEqual(win,{id:'01',templateId:9,templateName:'甲{template}'});
  assert.deepEqual(events,[['bindWindowTaskTemplate',{windowIds:['01'],templateId:9}],
    ['cache',{'01':9}],['sync',9],'redraw']);
  events.length=0;
  await grid.assignSelectedTemplate({});
  assert.deepEqual(JSON.parse(JSON.stringify(events)),[
    ['bindWindowTaskTemplate',{windowIds:[1],templateId:9}],['cache',{'1':9,'01':9}],['sync',9],
    'Workspace.LotteryCollectionStatus',['liveCollectionScope',{accounts:[{windowId:1,templateId:9},
      {windowId:2,templateId:6}],taskType:'bound'}],['Workspace.SetLotteryCollectionScope',{id:7}],
    'refresh',['已将“甲{template}”分配给 1 个窗口',false],
  ]);
});

test('grid redraw pairs exact string IDs and selects the last member for duplicate IDs',()=>{
  const events=[], members=['1','01','1','\ufffd'], windows=['01','1','\ud800'];
  let active='';
  const view=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  Object.assign(view,{
    code_unit:index=>active.charCodeAt(index),
    grid_view_member_id(index){active=members[index];return active.length;},
    grid_view_window_id(index){active=windows[index];return active.length;},
    grid_view_draw_window:(index,member,found)=>events.push([index,found ? member : null]),
    grid_view_publish:()=>events.push('publish'),
  });
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view});
  ui.grid_redraw(windows.length,members.length,0,false);
  assert.deepEqual(events,[[0,1],[1,2],[2,null],'publish']);
});

test('grid copies trimmed cell text and silently ignores placeholders, controls and denied writes',async()=>{
  const writes=[], notices=[];
  const ctx=createContext({workbenchModule,TextDecoder,showToast:label=>notices.push(label),
    navigator:{clipboard:{async writeText(value){writes.push(value);if(value==='denied') throw Error('denied');}}}});
  const grid=runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  function copy(value,select=false,control=false) {
    const cell={textContent:value,classList:{contains:()=>select}};
    grid.copyCell({target:{closest:selector=>selector==='td'?cell:control}});
  }
  copy('　- ');copy(' 暂无数据');copy('　');copy('选中',true);copy('按钮',false,true);
  copy('　甲\ud800💎 乙\t');copy('denied');
  await new Promise(setImmediate);
  assert.deepEqual(writes,['甲\ud800💎 乙','denied']);
  assert.deepEqual(notices,['复制成功']);
});

test('row clicks notify once and select-all skips disabled rows with a single control update',()=>{
  const changes=[];
  const ctx=createContext({workbenchModule,TextDecoder,Event,
    updateTaskAccountControls:()=>changes.push('refresh')});
  const grid=runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  const input={checked:false,disabled:false,dispatchEvent:event=>changes.push([event.type,event.bubbles])};
  const row={querySelector:()=>input};
  grid.clickRow({target:{closest:()=>true}},row);
  assert.equal(input.checked,false);
  grid.clickRow({target:{closest:()=>null}},row);
  assert.equal(input.checked,true);
  const locked={checked:true,disabled:true};
  grid.selectAll([input,locked],false);
  assert.equal(input.checked,false);
  assert.equal(locked.checked,true);
  assert.deepEqual(changes,[['change',true],'refresh']);
});

test('grid sequence and wallet cells retain legacy formatting and numeric fallbacks',()=>{
  const {grid}=fixture();
  const row={cells:Array.from({length:8},()=>({}))};
  for(const [seq,wallet,expectedSeq,expectedWallet] of [
    ['003','0007','003','0007'],[0,Infinity,'4','0'],['0',' 2 ','0',' 2 '],
    [null,'bad','4','0'],[false,0,'4','0'],
  ]) {
    grid.identity(row,{seq,walletDiamonds:wallet,name:'<窗口>'},{name:0},3);
    assert.deepEqual([1,2,3,7].map(i=>row.cells[i].textContent),[expectedSeq,'<窗口>','0',expectedWallet]);
  }
});

test('grid refresh preserves the focused template selector until all rows disappear',()=>{
  const focus={classList:{contains:name=>name==='cell-template-select'}};
  const document={activeElement:focus};
  const changes=[];
  const container={contains:node=>node===focus,replaceChildren:(...rows)=>changes.push(rows)};
  const ctx=createContext({workbenchModule,TextDecoder,document,
    get:id=>({content:{cloneNode:()=>id}})});
  const grid=runInContext(bindings+'\nworkbenchRules.accountGrid',ctx);
  grid.publish(container,['new']);
  grid.publish(null,['new']);
  assert.deepEqual(changes,[]);
  grid.publish(container,[]);
  document.activeElement=null;
  grid.publish(container,['first','second']);
  assert.deepEqual(changes,[['account-grid-empty-view'],['first','second']]);
});

test('group projection persists valid saved ids even when the group container is absent',()=>{
  const events=[], groupKey='zhisuan-task-account-groups:qa';
  const ctx=boardBridge({
    currentUserInfo:{userName:'qa'},busy:true,
    localStorage:{
      getItem:key=>{ events.push(['read',key]); return null; },
      setItem:(key,value)=>events.push(['write',key,JSON.parse(value)]),
    },
  });
  ctx.restoreTaskAccountLoadState();
  events.length=0;
  ctx.loadedTaskAccountGroupIds=['08',7,'removed','08'];
  ctx.updateTaskAccountControls=()=>events.push('controls');
  ctx.renderBackpackAccounts=()=>events.push('backpack');
  ctx.renderTaskAccounts([{id:7},{id:'08'}]);
  assert.deepEqual(events,[['write',groupKey,['08',7,'08']],
    ['write','zhisuan-task-removed-windows:qa',[]],'controls','backpack']);
});

test('group loads remain isolated by account and restore removed ids even when the group record is malformed',()=>{
  const storage = new Map([
    ['zhisuan-task-account-groups:first','[7,"07",7]'],
    ['zhisuan-task-removed-windows:first','[1,"1","02"]'],
    ['zhisuan-task-account-groups:second','{bad'],
    ['zhisuan-task-removed-windows:second','[77]'],
  ]);
  const context = createContext({TextDecoder,workbenchModule,localStorage:{
    getItem:key => storage.get(key) ?? null,setItem:(key,value) => storage.set(key,value),
  }});
  const run = code => runInContext(code,context);
  run(bindings);
  run("let currentUserInfo={userName:'first'},loadedTaskAccountGroupIds=[]");
  const cache = run('workbenchRules.workspaceStorage');
  cache.restoreGroups();
  assert.deepEqual(Array.from(run('loadedTaskAccountGroupIds')),['7','07','7']);
  cache.removeWindows(['02','\ud800','\ufffd']);
  run("loadedTaskAccountGroupIds.push('edited')");
  cache.restoreGroups();
  cache.saveGroups();
  assert.deepEqual(JSON.parse(storage.get('zhisuan-task-account-groups:first')),['7','07','7','edited']);
  assert.deepEqual(JSON.parse(storage.get('zhisuan-task-removed-windows:first')),['1','02','\ud800','\ufffd']);
  run("currentUserInfo.userName='second'");
  cache.restoreGroups();
  assert.deepEqual(Array.from(run('loadedTaskAccountGroupIds')),[]);
  cache.saveGroups();
  assert.deepEqual(JSON.parse(storage.get('zhisuan-task-removed-windows:second')),['77']);
  assert.equal(cache.templateKey(),'zhisuan-task-window-templates:second');
  const legacyAccount = '用户\ud800';
  storage.set('zhisuan-task-account-groups:'+legacyAccount,'["old"]');
  run('currentUserInfo.userName='+JSON.stringify(legacyAccount));
  cache.restoreGroups();
  assert.deepEqual(Array.from(run('loadedTaskAccountGroupIds')),['old']);
  assert.equal(cache.templateKey(),'zhisuan-task-window-templates:'+legacyAccount);
  run('currentUserInfo=null');
  assert.equal(cache.templateKey(),'');
});

test('reloading a group restores its windows and a subsequent removal is saved last',()=>{
  const storage = new Map();
  const context = createContext({TextDecoder,workbenchModule,localStorage:{
    setItem:(key,value) => storage.set(key,value),
  }});
  const run = code => runInContext(code,context);
  run(bindings);
  run("let currentUserInfo={userName:'qa'},loadedTaskAccountGroupIds=['g']");
  run("let taskAccountCatalog=[{id:'g',windows:[{id:1},{id:'01'}]}]");
  const rules = run('workbenchRules');
  rules.workspaceStorage.removeWindows([1,'other','1']);
  assert.deepEqual(Array.from(rules.workspaceWindows(),row=>row.window.id),['01']);
  rules.loadWorkspaceGroups(['g'],true);
  assert.deepEqual(Array.from(rules.workspaceWindows(),row=>row.window.id),[1,'01']);
  rules.workspaceStorage.removeWindows([1]);
  rules.workspaceStorage.saveGroups();
  assert.deepEqual(JSON.parse(storage.get('zhisuan-task-removed-windows:qa')),['other','1']);
});

test('appending groups retains the first raw ID of each type and appends validated selections in order',()=>{
  const events=[], same={id:'old'}, distinct={id:'old'};
  const ctx=boardBridge({
    currentUserInfo:{userName:'qa'},
    loadedTaskAccountGroupIds:[7,'7',7,'07',NaN,NaN,-0,0,same,same,distinct],
    taskAccountCatalog:[{id:7},{id:'8'},{id:'9'}],
    localStorage:{setItem:(key,value)=>events.push([key,JSON.parse(value)])},
    checkBrowserRuntime:()=>events.push('runtime'),
    showToast:message=>events.push(message),
  });
  ctx.updateTaskAccountControls=()=>events.push('controls');
  assert.equal(ctx.loadTaskAccountGroups({append:true,groupIds:['9',8,'9','7','missing']}),true);
  assert.deepEqual(Array.from(ctx.loadedTaskAccountGroupIds),[7,'7','07',NaN,0,same,distinct,'9','8']);
  assert.equal(ctx.loadedTaskAccountGroupIds[5],same);
  assert.equal(ctx.loadedTaskAccountGroupIds[6],distinct);
  assert.deepEqual(events,[['zhisuan-task-account-groups:qa',[7,'7','07',null,0,same,distinct,'9','8']],
    ['zhisuan-task-removed-windows:qa',[]],'controls','runtime']);
  events.length=0;
  assert.equal(ctx.loadTaskAccountGroups({append:true,groupIds:['missing']}),false);
  assert.deepEqual(events,['请先选择窗口分组']);
});

test('catalog refresh discards late results and checks runtime only for a visible fallback',async()=>{
  const pending = [], events = [];
  const board = {hidden:false};
  const context = createContext({TextDecoder,workbenchModule,authenticated:true,
    window:{mygo:{call:()=>new Promise(resolve=>pending.push(resolve))}},
    unwrap:reply=>reply,invoke:async action=>{events.push(action);return ['stored'];},
    renderTaskAccounts:rows=>events.push(rows),get:()=>board,checkBrowserRuntime:()=>events.push('check'),
    showBrowserRuntimeStatus:(ok,msg,url)=>events.push([ok,msg,url]),showToast:msg=>events.push(msg),
  });
  const refresh = runInContext(bindings+'\nworkbenchRules.boardRefresh',context);
  context.checkBrowserRuntime = () => events.push('check');
  context.showBrowserRuntimeStatus = (ok,msg,url) => events.push([ok,msg,url]);
  const old = refresh.catalog(), latest = refresh.catalog();
  pending[1]({groups:[],available:true});
  await latest;
  pending[0]({groups:['old']});
  await old;
  assert.deepEqual(events,[[true,'连接成功',''],[]]);
  for (const hidden of [false,true]) {
    board.hidden = hidden;
    events.length = 0;
    const fallback = refresh.catalog();
    pending.at(-1)({});
    await fallback;
    assert.deepEqual(events,hidden ? ['listBrowserGroups',['stored']] : ['listBrowserGroups',['stored'],'check']);
  }
});

test('only the current task reply is applied and active tasks retain the polling interval',async()=>{
  const pending = [], events = [];
  const context = createContext({TextDecoder,workbenchModule,authenticated:true,
    window:{mygo:{call:()=>new Promise((resolve,reject)=>pending.push({resolve,reject}))}},
    unwrap:reply=>reply,clearTimeout:id=>events.push(['clear',id]),
    setTimeout:(_,delay)=>{events.push(['timer',delay]);return 7;},
    showLiveLotteryTask:task=>events.push(task),liveLotteryActive:()=>true,
    showToast:(message,failed)=>events.push([message,failed]),
  });
  const refresh = runInContext(bindings+'\nworkbenchRules.boardRefresh',context);
  context.checkBrowserRuntime = () => events.push('check');
  context.showBrowserRuntimeStatus = (ok,msg,url) => events.push([ok,msg,url]);
  const old = refresh.live(), latest = refresh.live();
  pending[1].resolve('current');
  await latest;
  pending[0].reject(new Error('old failure'));
  await old;
  assert.deepEqual(events,[['clear',undefined],['clear',undefined],'current',['clear',undefined],['timer',1500]]);
  const failed = refresh.live();
  pending[2].reject(new Error(''));
  await failed;
  assert.deepEqual(events.slice(-4),[['clear',7],['无法读取直播任务状态。',true],['clear',undefined],['timer',1500]]);
  const signedOut = refresh.live();
  context.authenticated = false;
  pending[3].reject(new Error(''));
  await signedOut;
  assert.deepEqual(events.slice(-1),[['clear',7]]);
});

test('active members preserve order and checked numeric IDs use SameValueZero',()=>{
  const {grid} = fixture();
  const members = [
    {id:'number',windowId:1,status:'waiting'},
    {id:'string',windowId:'1',status:'prepared'},
    {id:'zero',windowId:-0,status:'joined'},
    {id:'nan',windowId:NaN,status:'joined'},
    {id:'done',windowId:1,status:'won'},
  ];
  assert.equal(grid.hasActiveMembers(members),true);
  assert.equal(grid.hasActiveMembers(members.slice(-1)),false);
  assert.deepEqual(Array.from(grid.activeMembers(members),row=>row.id),['number','string','zero','nan']);
  assert.deepEqual(Array.from(grid.activeMembers(members,['01','0','invalid'].map(value=>({value}))),
    row=>row.id),['number','zero','nan']);
});

test('grid refresh keeps only previously checked IDs, including duplicate rows and exact UTF-16 IDs',()=>{
  const {grid,node}=fixture();
  const header=node('#account-grid-select-all');
  grid.begin(['01','\ud800','missing']);
  for(const [id,checked] of [['01',true],['1',false],['01',true],['\ud800',true],['\ufffd',false]])
    assert.equal(grid.row(tableRow(),id,{}),checked);
  grid.finish(false,2);
  assert.deepEqual(header,{disabled:false,checked:false,indeterminate:true});
  assert.equal(node('#board-selected-meta').textContent,'2 个');
  grid.begin(['1']);
  grid.row(tableRow(),'1',{});grid.finish(true,0);
  assert.deepEqual(header,{disabled:true,checked:true,indeterminate:false});
  grid.begin(['gone']);grid.finish(false,0);
  assert.deepEqual(header,{disabled:true,checked:false,indeterminate:false});
});

test('account totals combine participation columns after summation and round each display once',()=>{
  const {grid,node}=fixture();
  grid.begin([]);
  const sample={lotteryParticipationCount:2,redBagParticipationCount:3,totalDiamonds:0.004,redBagSpendDiamond:-0.125};
  grid.row(tableRow(),'a',{...sample,walletDiamonds:'0007'});
  grid.row(tableRow(),'b',{totalDiamonds:0.004,walletDiamonds:Infinity});
  grid.finish(false,0);
  for(const [id,text] of [['windows','2'],['participation','5'],['lottery-diamonds','0.01'],
      ['redbag-spend','-0.12'],['wallet','7'],['lottery-wins','0']])
    assert.equal(node('#summary-'+id).textContent,text);
});

test('grid cell values prefer current metrics and preserve numeric classes and order',()=>{
  const {grid}=fixture(),row=tableRow();
  grid.begin(['a\ud800']);
  assert.equal(grid.row(row,'a\ud800',{winningCount:3,totalDiamonds:'12.75',redBagSpendDiamond:4},
    {winningCount:0,totalDiamonds:null,redBagParticipationCount:'not numeric',redBagTotalDiamonds:2.5}),true);
  assert.deepEqual(row.cells.map(c=>c.textContent),['0','0','12.75','0','0','0','2.5','4']);
  assert.deepEqual(row.cells.map(c=>c.className),Array.from({length:8},(_,i)=>[2,6].includes(i)?'col-num col-earned':'col-num'));
  grid.finish(false,0);
});

test('account groups preserve saved ID order and duplicates, retain catalog order, and disable empty or busy rows', () => {
  const container={replaceChildren(...rows){this.rows=rows;}};
  const row=()=>({dataset:{},children:[{dataset:{}},{},{}],addEventListener(){}});
  const nodes={
    'task-account-groups':container,
    'account-group-row-view':{content:{firstElementChild:{cloneNode:row}}},
    'account-group-empty-view':{content:{cloneNode:()=>({empty:true})}},
  };
  const ctx=boardBridge({get:id=>nodes[id],currentUserInfo:null});
  ctx.updateTaskAccountControls=()=>{};
  ctx.renderBackpackAccounts=()=>{};
  const project=(groups,saved,busy)=>{
    ctx.loadedTaskAccountGroupIds=saved;
    ctx.busy=busy;
    ctx.renderTaskAccounts(groups);
    return {loaded:ctx.loadedTaskAccountGroupIds,rows:container.rows};
  };
  const catalog = [{id: 1, windows:[{}]}, {id:'01'}, {id:1, windows:[]}, {id:'\ud800', windows:[{},{}]}];
  const saved = ['01', 'missing', 1, '01', '\ufffd'];
  const {loaded, rows} = project(catalog, saved, false);
  assert.deepEqual(Array.from(loaded), ['01', 1, '01']);
  assert.deepEqual(Array.from(rows, ({children:[input]}) => [input.checked,input.disabled,input.dataset.empty==='true']), [
    [true,false,false], [true,true,true], [true,true,true], [false,false,false],
  ]);
  assert.deepEqual(Array.from(rows,r=>r.children[2].textContent),['(1)','(0)','(0)','(2)']);
  assert.ok(project(catalog, ['\ud800'], true).rows.every(r => r.children[0].disabled));
  assert.deepEqual(Array.from(project([], saved, false).loaded), []);
});

test('busy and idle transitions enable the same buttons and preserve disabled empty groups', () => {
  const nodes = new Map();
  const groups = [{dataset:{empty:'true'}}, {dataset:{empty:'false'}}], windows = [{}];
  const document = {
    querySelector(selector) {
      if (!nodes.has(selector)) nodes.set(selector, {});
      return nodes.get(selector);
    },
    querySelectorAll(selector) {
      return selector.includes('task-account-group') ? groups.filter(row =>
        (row.dataset.empty === 'true') !== selector.includes(':not(')) : windows;
    },
  };
  const grid = runInContext(bindings + '\nworkbenchRules.accountGrid', createContext({workbenchModule, TextDecoder, document}));
  for (const busy of [true,false]) {
    grid.controls(busy);
    assert.equal(nodes.size,5);
    assert.ok([...nodes.values()].every(button => button.disabled === busy));
    assert.deepEqual(groups.map(row => row.disabled), [true,busy]);
    assert.equal(windows[0].disabled,busy);
  }
});

test('task badges preserve unknown text, completion precedence, rest prefixes and active-only deadlines', () => {
  const {grid} = fixture();
  const now = 120000;
  const read = (member, stopped=false) => {
    const {label,tone,countdown} = grid.status(member,stopped,now);
    return [label,tone,countdown];
  };
  assert.deepEqual(read(null,true), ['已停止任务','neutral','-']);
  assert.deepEqual(read({status:'waiting',queued:true,endTime:180.001}), ['排队中','running','01:01']);
  assert.deepEqual(read({status:'joined',message:'休息中：掉线',progress:{fill:true},endTime:120}), ['休息中：掉线','error','-']);
  assert.deepEqual(read({status:'prepared',progress:{fill:true},endTime:'120.001'}), ['休息中：等待参与','running','00:01']);
  assert.deepEqual(read({status:'failed',message:'掉线后任务完成'}), ['掉线后任务完成','neutral','-']);
  assert.deepEqual(read({status:'won',endTime:900}), ['已中奖','running','-']);
  assert.deepEqual(read({status:'扩展\ud800状态'}), ['扩展\ud800状态','neutral','-']);
  assert.deepEqual(read({status:'waiting',message:'\ud800',progress:{fill:true}}), ['休息中：\ud800','running','-']);
  assert.deepEqual(read({status:'joined',endTime:now/1000+123*60+5}),['等待开奖','running','123:05']);
  assert.deepEqual(read({status:'waiting',message:17}),[17,'running','-']);
  assert.deepEqual(read({status:'waiting',message:17,progress:{fill:true}}),['休息中：17','running','-']);
  const win={localStopped:true};
  grid.status({status:'failed'},win.localStopped,now,win);
  assert.equal(win.localStopped,true);
  grid.status({status:'prepared'},win.localStopped,now,win);
  assert.equal(win.localStopped,false);
  assert.equal(grid.hasActiveMembers([{status:'joined'}]),true);
  assert.equal(grid.hasActiveMembers([{status:'won'}]),false);
});

test('audio transitions coalesce per refresh, retain exact messages, and forget absent windows', () => {
  const {grid} = fixture();
  const row = (windowId,status,message='',winningCount=0) => ({windowId,status,message,winningCount});
  const play = (...rows) => {
    const events=[];
    grid.sounds(rows, event => events.push(event));
    return events;
  };
  assert.deepEqual(play(row('01','failed','首次失败'),row(1,'waiting')), []);
  assert.deepEqual(play(row('01','failed','首次失败'), row(1,'won','',1),row(2,'lost')), ['playWinSound']);
  assert.deepEqual(play(row(1,'won','',2),row(2,'unconfirmed'),row(2,'failed','失败\ud800')),
    ['playWinSound','playErrorSound']);
  assert.deepEqual(play(row(2,'failed','失败\udfff')), ['playErrorSound']);
  assert.deepEqual(play(row(2,'failed','任务完成，曾失败')), []);
  assert.deepEqual(play(), []);
  assert.deepEqual(play(row(2,'won'),row('01','failed','再次出现')), []);
});

test('board template selectors preserve option order, invalid payload handling and legacy selections', () => {
  class Option {
    constructor(label,value) { this.label=String(label); this.value=String(value); }
  }
  const document={createDocumentFragment:()=>({items:[],append(option){this.items.push(option);}})};
  const project=runInContext(bindings+'\nworkbenchRules.boardTemplates',createContext({workbenchModule,TextDecoder,Option,document,
    templateObject: v => v && typeof v==='object' && !Array.isArray(v) ? v : null}));
  const rows=[{id:'01',name:'旧',payload:null},{id:1,name:'红',payload:{taskType:{value:'redBag'}}},
    {id:'1',name:'重',payload:{}},{id:3,name:'其他',payload:[]}];
  const select={value:'01',replaceChildren(fragment){this.options=fragment.items;}};
  const labels=()=>select.options.map(o=>[o.label,o.value]);
  project(select,rows);
  assert.deepEqual(labels(),[['红包 · 红','1'],['福袋 · 重','1']]);
  assert.equal(select.value,'1');
  project(select,rows,{templateId:'01',templateName:'存档'});
  assert.equal(labels().length,4);assert.equal(select.value,'01');
  project(select,rows,{templateId:8,templateName:'存档\ud800'});
  assert.deepEqual(labels().at(-1),['存档\ud800','8']);assert.equal(select.value,'8');
  project(select,[],{templateId:0,templateName:'跳过'});assert.deepEqual(labels(),[]);assert.equal(select.value,'');
  project(select,[]);assert.deepEqual(labels(),[['请选择任务模板','']]);assert.equal(select.value,'');
});

test('template resolution retains the original binding and honors scheduled windows and cache updates', () => {
  const rows=[{id:'01',name:'first'},{id:1,name:'numeric'},{id:'1',name:'duplicate'}];
  const windows=[{id:5,templateId:'1'},{id:5,templateId:'gone'},{id:6,scheduleActive:true,templateId:'gone'},
    {id:7,templateId:'gone',boundTemplateId:null},{id:8,templateId:'gone'}].map(window=>({window}));
  const cache={5:'01',6:'1',7:'01',8:'missing'};
  const ctx=boardBridge({availableTemplates:rows}), events=[];
  ctx.readTaskWindowTemplateCache=()=>{events.push('read');return cache;};
  ctx.loadedTaskAccountWindows=()=>{events.push('windows');return windows;};
  ctx.writeTaskWindowTemplateCache=value=>events.push({...value});
  ctx.resolveTaskWindowTemplates();
  assert.deepEqual(windows.map(({window:w})=>[w.templateId,w.templateName,w.boundTemplateId]),[
    [1,'numeric','1'],[1,'numeric','gone'],['gone',undefined,undefined],['01','first',null],['01','first','gone']
  ]);
  assert.deepEqual(cache,{5:1,6:'1',7:'01',8:'01'});
  assert.deepEqual(events,['read','windows',{5:1,6:'1',7:'01',8:'01'}]);
  ctx.availableTemplates=[];
  events.length=0;
  ctx.resolveTaskWindowTemplates();
  assert.deepEqual(events,[]);
});

test('deleting a template replaces both direct and cached matches without changing window labels or binding history', () => {
  const windows=[{id:1,templateId:4,templateName:'旧名'}, {id:2,templateId:'04',scheduleActive:true},
    {id:3,templateId:'04',boundTemplateId:4}].map(window=>({window}));
  const cache={1:'missing',2:'4',3:'04'};
  const ctx=boardBridge(), events=[];
  ctx.readTaskWindowTemplateCache=()=>{events.push('read');return cache;};
  ctx.loadedTaskAccountWindows=()=>{events.push('windows');return windows;};
  ctx.writeTaskWindowTemplateCache=value=>events.push({...value});
  ctx.replaceDeletedTaskWindowTemplate('4',0);
  assert.deepEqual(events,[]);
  ctx.replaceDeletedTaskWindowTemplate('4',7);
  assert.deepEqual(windows.map(e=>e.window),[{id:1,templateId:7,templateName:'旧名'},
    {id:2,templateId:7,scheduleActive:true},{id:3,templateId:'04',boundTemplateId:4}]);
  assert.deepEqual(cache,{1:7,2:7,3:'04'});
  assert.deepEqual(events,['read','windows',{1:7,2:7,3:'04'}]);
});

test('the board selector and edit button follow the current option value together', () => {
  const fields=new Map();
  const document={querySelector(id){if(!fields.has(id)) fields.set(id,{}); return fields.get(id);}};
  const controls=runInContext(bindings+'\nworkbenchRules.boardTemplateControls',createContext({workbenchModule,TextDecoder,document}));
  for (const value of ['', '0', '01', '']) {
    controls(value);
    assert.equal(fields.get('#test-bag-start-template').disabled,!value);
    assert.equal(fields.get('#edit-selected-template').disabled,!value);
  }
});
test('shared status badges keep exact tone matching, literal text and optional class spacing',()=>{
  const badge=()=>({id:'',className:'',textContent:''});
  const document={getElementById:id=>id==='status-badge-view' ? {content:{firstElementChild:{cloneNode:badge}}} : null};
  const ctx=createContext({workbenchModule,TextDecoder,document,window:{}});
  runInContext(bindings,ctx);
  runInContext('workbenchRules.mountUi()',ctx);
  for(const [tone,expected] of [['running','status-tag status-tag--running'],['warning','status-tag status-tag--warning'],
    ['error','status-tag status-tag--error'],['Running','status-tag'],['','status-tag'],[null,'status-tag']]){
    ctx.tone=tone;
    const row=runInContext("window.ZUI.StatusBadge({tone,id:'row',text:'<状态>'})",ctx);
    assert.equal(row.className,expected);assert.equal(row.id,'row');assert.equal(row.textContent,'<状态>');
  }
  assert.equal(runInContext("window.ZUI.StatusBadge({className:'custom',text:0}).className",ctx),'status-tag  custom');
  assert.equal(runInContext("window.ZUI.StatusBadge({text:0}).textContent",ctx),'0');
});

test('removed windows preserve insertion order and UTF-16 surrogates, and nested string calls restore outer state',()=>{
  const storage = new Map();
  const ctx = createContext({
    workbenchModule,TextDecoder,
    currentUserInfo:{userName:'user\ud800qa'},
    loadedTaskAccountGroupIds:['g1'],
    taskAccountCatalog:[{id:'g1',windows:[{id:'01'},{id:'1'},{id:'w\ud800a'},{id:'keep'}]}],
    localStorage:{
      getItem:k=>storage.has(k)?storage.get(k):null,
      setItem:(k,v)=>storage.set(k,v),
    },
    document:{querySelector:()=>null,getElementById:()=>null},
    get:()=>null,
    showToast(){},
    updateTaskAccountControls(){},
    checkBrowserRuntime(){},
  });
  runInContext(bindings,ctx);
  runInContext("workbenchRules.workspaceStorage.removeWindows(['w\\ud800a','01','1','01'])",ctx);
  runInContext('workbenchRules.workspaceStorage.saveGroups()',ctx);
  const removedKey = 'zhisuan-task-removed-windows:user\ud800qa';
  assert.deepEqual(JSON.parse(storage.get(removedKey)),['w\ud800a','01','1']);
  const remaining = JSON.parse(JSON.stringify(runInContext('workbenchRules.workspaceWindows()',ctx)));
  assert.deepEqual(remaining.map(r=>r.window.id),['keep']);
  // Nested string call inside re-entrant callback must restore outer active text.
  const nested = [];
  const doc = {
    getElementById(id){
      if(id==='status-badge-view') return {content:{firstElementChild:{cloneNode:()=>({id:'',className:'',textContent:''})}}};
      return null;
    },
  };
  const nestedCtx = createContext({workbenchModule,TextDecoder,document:doc,window:{}});
  runInContext(bindings,nestedCtx);
  runInContext('workbenchRules.mountUi()',nestedCtx);
  const outer = runInContext(`(() => {
    const inner = window.ZUI.StatusBadge({tone:'warning',className:'inner'});
    return [inner.className, workbenchRules.templateDialog.isRedBag('redBag'), workbenchRules.templateDialog.isRedBag('lottery')];
  })()`,nestedCtx);
  nested.push(...outer);
  assert.deepEqual(nested,['status-tag status-tag--warning inner',true,false]);
});
