import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';
import { bindings, workbenchModule } from './wasm-fixture.mjs';

function toolbar({fallback=false}={}) {
  const nodes = new Map();
  function get(id) {
    if (fallback && id.startsWith('ck-start-confirm-')) return undefined;
    if (!nodes.has(id)) {
      const classes = new Set(), events = new Map();
      nodes.set(id,{
        classes,classList:{toggle(name,on) { if (on) classes.add(name); else classes.delete(name); }},
        addEventListener(type,callback){events.set(type,callback);},
        removeEventListener(type,callback){if(events.get(type)===callback)events.delete(type);},
        emit(type,target=this,fields={}){events.get(type)?.({currentTarget:this,target,...fields});},
        focus(){this.focused=true;},
      });
    }
    return nodes.get(id);
  }
  const requests=[], notices=[], timers=new Map(), prompts=[];
  const sources={all:[{},{}],usable:['fixture']};
  let syncs=0, nextTimer=0;
  const window={
    mygo:{call:(...args)=>new Promise((resolve,reject)=>requests.push({args,resolve,reject}))},
    syncAutoImportedCollectionCookies:()=>{syncs++;},
  };
  const context = createContext({get,workbenchModule,TextDecoder,
    document:{querySelector:selector => get(selector.slice(1)),addEventListener:get('$document').addEventListener},
    window,authenticated:true,unwrap:reply=>reply,ZApp:{registerReset(){}},
    run:async(_button,_status,operation)=>operation(),
    ZUI:{confirm:options=>{prompts.push(options);return Promise.resolve(true);}},
    setTimeout:(callback,delay)=>{const id=++nextTimer;timers.set(id,{callback,delay});return id;},
    clearTimeout:id=>timers.delete(id),
    showToast:(message,failed)=>notices.push([message,failed]),
    collectionCookieList:() => sources.all,availableCollectionCookies:() => sources.usable,
  });
  const rules = runInContext(bindings + "\nworkbenchRules.shell.startPage('collection'); workbenchRules",context);
  return {
    get,window,context,requests,notices,timers,prompts,sources,syncs:()=>syncs,
    manager:rules.collectionManager,preferences:rules.boardPreferences,
  };
}

test('toolbar transitions preserve text, thread defaults, counters and disabled controls', async () => {
  const {get,window,requests,timers} = toolbar();
  for (const [status,toggle,threadsDisabled,toggleDisabled,delay] of [
    ['running','停止采集',true,false,1500],
    ['stopping','开始采集',true,true,1500],
    ['idle','开始采集',false,false,0],
  ]) {
    const refresh=window.enterCollectionView();
    assert.deepEqual(requests.at(-1).args,['Workspace.LotteryCollectionStatus']);
    requests.at(-1).resolve({status,threadCount:3,activeThreadCount:2,message:'fixture',checked:'007'});
    await refresh;
    assert.equal(get('lottery-collection-toggle').textContent,toggle);
    assert.equal(get('lottery-collection-toggle').disabled,toggleDisabled);
    assert.equal(get('lottery-collection-thread-count').disabled,threadsDisabled);
    assert.equal(get('board-collect-state').textContent,status === 'running' ? '采集中 · 2 个线程' : '未启动');
    assert.equal(get('board-collect-state').title,'fixture');
    assert.equal(get('board-collect-scanned').textContent,'007');
    assert.deepEqual(Array.from(timers.values(),timer=>timer.delay),delay ? [delay] : []);
  }
  window.resetCollectionView();
  assert.equal(get('lottery-collection-thread-count').value,'5');
  assert.equal(get('board-collect-state').title,'');
  assert.equal(get('board-collect-available-ck').textContent,'1/2');
});

test('manager selection and counts distinguish numeric status from old string values', () => {
  const {manager,get} = toolbar();
  const rows = [{key:1,status:1},{key:'1',status:2},{key:'a',status:'1'},{key:'b'}];
  manager.changeSelection(1,true);
  manager.changeSelection('a',true);
  manager.summary(rows);
  assert.equal(get('ck-summary').textContent,'共 4 个，可用 1，失效 1，未知 2');
  assert.equal(get('ck-select-all').indeterminate,true);
  assert.equal(manager.selected('1'),false);
  assert.equal(manager.selected(1),true);
  manager.loading(true,true);
  manager.importButton(true);
  assert.equal(get('import-ck').textContent,'导入中...');
  assert.equal(get('close-ck-manager').disabled,true);
  manager.loading(true,false);
  manager.selectAll(rows,true);
  manager.summary(rows);
  assert.equal(get('ck-select-all').checked,true);
  assert.equal(get('ck-select-all').indeterminate,false);
  manager.selectAll([{key:1},{key:'1'},{},{key:undefined}],true);
  assert.equal(manager.selectionCount(),3);
  manager.clearSelection();
  assert.equal(manager.selected(undefined),false);
});

test('manual CK import keeps the first occurrence of each trimmed input',()=>{
  const {manager}=toolbar();
  const existing=[{ck:'saved',status:1},{ck:' spaced ',status:2}];
  let next=0;
  const key=()=>`record-${++next}`;
  const plain=plan=>Array.from(plan.records,row=>({...row}));
  const manual=manager.prepareManual(existing,' saved\r\n first \r\n first\n　second　\n\n',key);
  assert.equal(manual.distinct,3);
  assert.deepEqual(plain(manual),[
    {key:'record-1',seq:'-',groupName:'手动添加',ck:'first',status:0},
    {key:'record-2',seq:'-',groupName:'手动添加',ck:'second',status:0},
  ]);
});

test('group import uses the existing request payloads, preserves raw fields, and rechecks duplicates before saving',async()=>{
  const {manager,hooks,events,requests,replace}=importPanel();
  const existing=[{ck:'known',status:'1'}];
  replace(existing);
  await assert.rejects(manager.importGroups(hooks,[]),/请选择分组/);
  const pending=manager.importGroups(hooks,[4,1]);
  assert.deepEqual(requests[0].args,['Workspace.ImportCollectionCookiesFromGroups',[4,1]]);
  assert.deepEqual(events,[true]);
  const reply={empty:'03',malformed:'missing',detailFailed:2};
  requests[0].resolve({...reply,entries:[
    null,{ck:''},{ck:9},{ck:'known'},{ck:'shared'},{ck:' new ',seq:0,groupName:''},{ck:'failed'},
  ]});
  await new Promise(setImmediate);
  assert.equal(requests[1].args[0],'Workspace.CheckLotteryCookies');
  assert.deepEqual(Array.from(requests[1].args[1]),['shared',' new ','failed']);
  const concurrent={ck:'shared',status:1};
  replace([...existing,concurrent]);
  requests[1].resolve([1,1,2]);
  assert.deepEqual({...await pending},{
    added:2,usable:2,message:'导入完成：新增 2 个，可用 1 个，失效 1 个，空值 3 个，格式错误 0 个，读取失败 2 个，重复 2 个',
  });
  assert.deepEqual(Array.from(hooks.records().slice(2),row=>({...row})),[
    {key:'record-2',seq:0,groupName:'',ck:' new ',status:1},
    {key:'record-3',seq:undefined,groupName:undefined,ck:'failed',status:2},
  ]);
  assert.deepEqual(events,[true,'reload','write','render',false]);
  const empty=manager.importGroups(hooks,[4]);
  requests[2].resolve(reply);
  assert.deepEqual({...await empty},{
    added:0,usable:0,message:'没有获取到可导入的 CK（空值 3 个，格式错误 0 个，读取失败 2 个）',
  });
  assert.equal(requests.length,3);
});

test('both restore entry points retain normalization, status defaults and their own feedback',async()=>{
  const {manager,get,hooks,notices,events,requests,replace}=importPanel();
  replace([{ck:'saved',status:1},{ck:' spaced ',status:2}]);
  get('ck-manager-modal').hidden=true;
  const restored=manager.restoreImports(hooks,false);
  assert.deepEqual(requests[0].args,['Workspace.TakeAutoImportedCollectionCookies']);
  requests[0].resolve({cookies:[
    {ck:' saved '},{ck:' \ufeff '},{ck:' spaced ',seq:0,groupName:'已有名称',status:2},
    {ck:'\ud800 ',seq:null,groupName:'',status:'2'},{ck:'\ud800'},{ck:'pending',status:0},
  ]});
  assert.equal(await restored,3);
  assert.deepEqual(Array.from(hooks.records().slice(2),row=>({...row})),[
    {key:'record-1',seq:0,groupName:'已有名称',ck:'spaced',status:2},
    {key:'record-2',seq:'-',groupName:'自动导入',ck:'\ud800',status:1},
    {key:'record-3',seq:'-',groupName:'自动导入',ck:'pending',status:0},
  ]);
  assert.deepEqual(events,['reload','write','refresh']);
  get('ck-manager-modal').hidden=false;
  const scheduled=manager.restoreImports(hooks,true);
  requests[1].resolve({cookies:[{ck:'new'}]});
  assert.equal(await scheduled,1);
  assert.deepEqual(events.slice(3),['reload','write','render','sync','refresh']);
  assert.deepEqual(notices,[['已恢复 3 个采集 CK',false],['定时任务已自动导入 1 个采集 CK',false]]);
});

test('manager dialogs preserve focus, busy guards, and the Escape closing order',()=>{
  const {get,manager}=toolbar(), events=[];
  let pickerOpen=false;
  const panel={
    isPickerOpen:()=>pickerOpen,
    setPickerOpen(open) { pickerOpen=open; events.push(['picker',open]); },
    reloadRecords:()=>events.push('reload'),
    render:()=>events.push('render'),
    loadGroups:()=>events.push('groups'),
    publish:()=>events.push('publish'),
  };
  const keyboard=get('$document');
  const press=key=>keyboard.emit('keydown',keyboard,{key});
  manager.mountControls(panel);
  const host=get('ck-manager-modal'), manual=get('ck-manual-modal'), textarea=get('ck-manual-value');
  manager.changeSelection('previous',true);
  manager.openPanel(panel);
  assert.deepEqual(events,['reload',['picker',false],'render','groups']);
  assert.equal(manager.selectionCount(),0);
  assert.equal(host.hidden,false);
  assert.equal(get('close-ck-manager').focused,true);
  textarea.value='old';
  manager.openManual();
  assert.equal(textarea.value,'');
  assert.equal(textarea.focused,true);
  assert.equal(get('add-manual-ck').disabled,true);
  assert.equal(manual.hidden,false);
  pickerOpen=true;
  press('Tab');
  assert.equal(pickerOpen,true);
  press('Escape');
  assert.equal(manual.hidden,false);
  assert.deepEqual(events.at(-1),['picker',false]);
  textarea.disabled=true;
  press('Escape');
  assert.equal(manual.hidden,false);
  textarea.disabled=false;
  press('Escape');
  assert.equal(manual.hidden,true);
  assert.equal(host.hidden,false);
  manager.loading(true,true);
  press('Escape');
  assert.equal(host.hidden,false);
  manager.loading(true,false);
  press('Escape');
  assert.equal(host.hidden,true);
  assert.equal(events.at(-1),'publish');
});

test('manager catalog keeps the latest visible lookup and falls back to the stored group list',async()=>{
  const {manager,requests,context,notices}=toolbar();
  const received=[], operations=[];
  context.invoke=async(action,payload,current)=>{
    operations.push(action);
    assert.equal(current(),true);
    return [{id:3}];
  };
  const old=manager.loadGroups(groups=>received.push(groups));
  const latest=manager.loadGroups(groups=>received.push(groups));
  requests[1].resolve({groups:[{id:2}]});
  await latest;
  requests[0].resolve({groups:[{id:1}]});
  await old;
  assert.deepEqual(received,[[{id:2}]]);
  const closing=manager.loadGroups(groups=>received.push(groups));
  manager.closePanel({setPickerOpen(){},publish(){}});
  requests[2].reject(new Error('late failure'));
  await closing;
  assert.deepEqual(notices,[]);
  const fallback=manager.loadGroups(groups=>received.push(groups));
  requests[3].resolve({});
  await fallback;
  assert.deepEqual(operations,['listBrowserGroups']);
  assert.deepEqual(received,[[{id:2}],[{id:3}]]);
});

test('manager review validates a complete receipt before changing rows',()=>{
  const {manager}=toolbar();
  const records=[{status:0},{status:0}];
  assert.throws(()=>manager.applyReview(records,[1]),/CK 检查结果无效/);
  assert.deepEqual(records.map(row=>row.status),[0,0]);
  manager.applyReview(records,[1,'1']);
  assert.deepEqual(records.map(row=>row.status),[1,2]);
});

function reviewPanel() {
  const base=toolbar(), events=[];
  let current=[];
  const panel={setPickerOpen(){},clearAccount(){current=[];},refresh(){events.push('refresh');}};
  const hooks={
    records:()=>current,
    write:rows=>{current=rows; events.push('write');},
    render:()=>events.push('render'),
    loading:loading=>events.push(loading),
  };
  return {...base,panel,hooks,events,replace:rows=>{current=rows;}};
}

function importPanel() {
  const fixture=reviewPanel(), {events,hooks,panel}=fixture;
  let next=0;
  return {...fixture,hooks:{
    ...hooks,makeKey:()=>`record-${++next}`,reload:()=>events.push('reload'),
    sync:()=>events.push('sync'),refresh:panel.refresh,
  }};
}

test('late import detection after sign-out cannot apply results or restyle the new page',async()=>{
  const {manager,panel,hooks,events,requests,context,get}=importPanel();
  const pending=manager.importGroups(hooks,[4]);
  requests[0].resolve({entries:[{ck:'sample'}]});
  await new Promise(setImmediate);
  assert.deepEqual(events,[true,'reload']);
  context.authenticated=false;
  manager.resetAccount(panel);
  let decoded=0;
  context.unwrap=reply=>{decoded++; return reply;};
  requests[1].resolve({code:401});
  await assert.rejects(pending,/登录状态已变更/);
  assert.equal(decoded,0);
  assert.deepEqual(events,[true,'reload']);
  assert.deepEqual(hooks.records(),[]);
  assert.equal(get('ck-loading-overlay').hidden,true);
});

test('manual review retires old account replies without unwrapping them or releasing the new request',async()=>{
  const {manager,get,notices,panel,hooks,events,requests,context}=reviewPanel();
  const entries=[{key:'new',ck:'sample',status:0}];
  get('ck-manual-value').value='sample';
  let decoded=0;
  context.unwrap=reply=>{decoded++; return reply;};
  assert.equal(manager.submitReview(panel,hooks,true,1,[]),undefined);
  assert.deepEqual(notices.splice(0),[['输入的 CK 已存在',true]]);
  const old=manager.submitReview(panel,hooks,true,1,entries);
  assert.equal(get('add-manual-ck').textContent,'检测中...');
  assert.equal(manager.submitReview(panel,hooks,true,1,entries),undefined);
  manager.resetAccount(panel);
  get('ck-manual-value').value='sample';
  const latest=manager.submitReview(panel,hooks,true,1,entries);
  assert.deepEqual(requests.map(({args})=>[args[0],...args[1]]),[
    ['Workspace.CheckLotteryCookies','sample'],['Workspace.CheckLotteryCookies','sample'],
  ]);
  requests[0].resolve({code:401});
  await old;
  assert.equal(decoded,0);
  assert.deepEqual(events,[]);
  assert.equal(get('add-manual-ck').textContent,'检测中...');
  requests[1].resolve([1]);
  await latest;
  assert.equal(decoded,1);
  assert.deepEqual(events,['write','render','refresh']);
  assert.deepEqual(notices,[['新增 1 个 CK，可用 1 个',false]]);
  assert.equal(get('ck-manual-value').value,'');
  assert.equal(get('add-manual-ck').textContent,'添加并检测');
  assert.equal(get('add-manual-ck').disabled,true);
});

test('batch review updates surviving rows after a reload and leaves deleted and newly added rows alone',async()=>{
  const {manager,get,notices,panel,hooks,events,requests,replace}=reviewPanel();
  const before=[{key:1,ck:'keep',status:0},{key:'deleted',ck:'delete',status:0}];
  replace(before);
  const pending=manager.submitReview(panel,hooks,false,before.length,before);
  const latest=[{key:'1',ck:'keep',status:0},{key:1,ck:'keep',status:0},{key:'new',ck:'delete',status:1}];
  replace(latest);
  requests[0].resolve([1,2]);
  await pending;
  assert.deepEqual(Array.from(hooks.records(),row=>row.status),[0,1,1]);
  assert.deepEqual(latest.map(row=>row.status),[0,0,1]);
  assert.deepEqual(events,[true,'write','render','refresh',false]);
  assert.deepEqual(notices,[['检查完成',false]]);
  assert.equal(get('ck-loading-overlay').hidden,true);
});

test('a rejected write during batch review leaves the published records unchanged and clears loading',async()=>{
  const {manager,get,notices,panel,hooks,events,requests,replace}=reviewPanel();
  const before=[{key:'existing',ck:'sample',status:0}];
  replace(before);
  hooks.write=()=>{throw new Error('fixture storage full');};
  const pending=manager.submitReview(panel,hooks,false,before.length,before);
  requests[0].resolve([1]);
  await pending;
  assert.strictEqual(hooks.records(),before);
  assert.equal(before[0].status,0);
  assert.deepEqual(events,[true,false]);
  assert.deepEqual(notices,[['fixture storage full',true]]);
  assert.equal(get('ck-loading-overlay').hidden,true);
});

test('finishing one import does not unlock the manager while another operation is active',()=>{
  const {manager,get}=toolbar();
  manager.loading(false,true);
  manager.loading(true,true);
  manager.loading(true,true);
  manager.loading(true,false);
  assert.equal(get('ck-loading-overlay').hidden,false);
  assert.equal(get('ck-loading-tip').textContent,'正在导入并检测 CK');
  manager.loading(true,false);
  assert.equal(get('ck-loading-overlay').hidden,false);
  assert.equal(get('ck-loading-tip').textContent,'正在检测 CK');
  manager.loading(false,false);
  assert.equal(get('ck-loading-overlay').hidden,true);
});
test('manager draws the stored row order, uses strict key removal, and retains the empty row',()=>{
  const {get,manager}=toolbar(), copies=[], removes=[], changes=[];
  const listeners=()=>({
    addEventListener(name,action){this[name]=action;},
    setAttribute(name,value){this[name]=value;},
  });
  function row() {
    const cell = node=>({firstElementChild:node});
    return {cells:[cell(listeners()),{},{},cell({}),cell({}),{
      firstElementChild:listeners(),lastElementChild:listeners(),
    }]};
  }
  const empty={empty:true};
  get('ck-list-row-view').content={firstElementChild:{cloneNode:row}};
  get('ck-list-empty-view').content={firstElementChild:{cloneNode:()=>empty}};
  const host=get('ck-list');
  host.replaceChildren=(...rows)=>{host.rows=rows;};
  const rows=[
    {key:1,seq:'01',groupName:'样例组',ck:'<样例甲>',status:1},
    {key:'1',groupName:'',ck:'<样例乙>',status:'1'},
    {key:'1',seq:0,ck:'<样例丙>',status:2},
  ];
  const paint=records=>manager.drawRecords(records,record=>copies.push(record),record=>removes.push(record),
    ()=>changes.push(manager.selectionCount()));
  manager.changeSelection('1',true);
  paint(rows);
  assert.deepEqual(Array.from(host.rows,({cells})=>[
    cells[0].firstElementChild.checked,cells[0].firstElementChild['aria-label'],cells[1].textContent,cells[2].textContent,
    cells[3].firstElementChild.title,cells[4].firstElementChild.textContent,
  ]),[
    [false,'选择 样例组','01','样例组','<样例甲>','可用'],
    [true,'选择 CK','-','-','<样例乙>','未知'],
    [true,'选择 CK','0','-','<样例丙>','失效'],
  ]);
  host.rows[0].cells[0].firstElementChild.checked=true;
  host.rows[0].cells[0].firstElementChild.change();
  host.rows[0].cells[5].firstElementChild.click();
  host.rows[1].cells[5].lastElementChild.click();
  assert.deepEqual(changes,[2]);
  assert.deepEqual(copies,[rows[0]]);
  assert.deepEqual(removes,[rows[1]]);
  const keep=manager.removeRecord(rows,1);
  assert.deepEqual(Array.from(keep),rows.slice(1));
  assert.equal(manager.selectionCount(),1);
  const none=manager.removeSelectedRecords(keep);
  assert.deepEqual(Array.from(none),[]);
  assert.equal(manager.selectionCount(),0);
  assert.equal(manager.removeSelectedRecords(rows),undefined);
  paint(none);
  assert.deepEqual(host.rows,[empty]);
  assert.equal(get('ck-summary').textContent,'共 0 个，可用 0，失效 0，未知 0');
});

test('manager binds the real control identifiers and ignores clicks inside a backdrop',()=>{
  const {get,manager,notices}=toolbar(), events=[];
  let rows=[{key:'sample',ck:'fixture',status:1}];
  manager.mountControls({
    setPickerOpen(){},publish:()=>events.push('close'),records:()=>rows,
    write:remaining=>{rows=remaining;events.push('write');},
    renderRecords:()=>events.push('render'),refresh:()=>events.push('refresh'),
  });
  const backdrop=get('ck-manager-modal'), select=get('ck-select-all');
  backdrop.emit('click',get('ck-manager-title'));
  select.checked=true;
  select.emit('change');
  assert.equal(manager.selectionCount(),1);
  get('delete-selected-ck').emit('click');
  assert.equal(rows.length,0);
  assert.equal(manager.selectionCount(),0);
  backdrop.emit('click');
  assert.deepEqual(events,['render','write','render','refresh','close']);
  assert.deepEqual(notices,[['删除CK成功',false]]);
});

test('the shared page entry mounts the manager and imports selected groups through the existing button',async()=>{
  const {get,window,context,requests,notices}=toolbar();
  const root={}, resets=[], options=[], pickerOpen=[];
  let selected=new Set(), placed, refreshes=0;
  get('ck-list').replaceChildren=()=>{};
  get('ck-list-empty-view').content={firstElementChild:{cloneNode:()=>({})}};
  get('import-ck').before=node=>{placed=node;};
  context.collectionCookieList=()=>[];
  context.ZApp.registerReset=reset=>resets.push(reset);
  context.ZUI.MultiSelect=()=>({
    root,getSelected:()=>selected,setOpen:open=>pickerOpen.push(open),isOpen:()=>false,
    setDisabled(){},setOptions:items=>options.push(Array.from(items,item=>({...item}))),
  });
  window.loadBoardCollectionSnapshot=()=>{refreshes++;};
  runInContext("workbenchRules.shell.startPage('ck-manager')",context);
  assert.strictEqual(placed,root);
  assert.equal(resets.length,1);
  window.openCkManagerModal();
  assert.equal(get('ck-manager-modal').hidden,false);
  assert.equal(get('close-ck-manager').focused,true);
  assert.deepEqual(requests[0].args,['Workspace.SyncBrowserCatalog']);
  requests[0].resolve({groups:[{id:'01',name:'有窗口',windows:[{}]},{id:2,name:'空分组'}]});
  await new Promise(setImmediate);
  assert.deepEqual(options.at(-1),[
    {value:'01',label:'有窗口',disabled:false},{value:'2',label:'空分组',disabled:true},
  ]);
  get('import-ck').emit('click');
  assert.equal(requests.length,1);
  assert.deepEqual(notices,[['请选择分组',true]]);
  selected=new Set(['01','1','0','bad','2.5','-3']);
  get('import-ck').emit('click');
  assert.equal(pickerOpen.at(-1),false);
  assert.equal(requests[1].args[0],'Workspace.ImportCollectionCookiesFromGroups');
  assert.deepEqual(Array.from(requests[1].args[1]),[1,1]);
  requests[1].resolve({entries:[]});
  await new Promise(setImmediate);
  assert.equal(get('ck-loading-overlay').hidden,true);
  assert.deepEqual(notices.at(-1),['没有获取到可导入的 CK（空值 0 个，格式错误 0 个，读取失败 0 个）',true]);
  assert.equal(refreshes,1);
  resets[0]();
  assert.equal(get('ck-manager-modal').hidden,true);
  assert.deepEqual(options.at(-1),[]);
});

test('board concurrency keeps the latest read, validates edits, and preserves the confirmed save', async () => {
  const {preferences,get,requests,notices} = toolbar();
  const input=get('board-task-concurrency'), save=get('save-board-task-concurrency');
  const settle=()=>new Promise(setImmediate);
  preferences.mount();
  assert.equal(input.value,'20');
  input.valueAsNumber=20;
  preferences.read();
  preferences.read();
  assert.equal(input.disabled,true);
  assert.equal(save.disabled,true);
  requests[1].resolve(20);
  await settle();
  requests[0].resolve(99);
  await settle();
  assert.equal(input.value,20);
  assert.equal(input.disabled,false);
  assert.equal(save.disabled,true);

  input.valueAsNumber=2.5;
  input.emit('input');
  save.emit('click');
  assert.deepEqual(notices.splice(0),[['同时运行窗口数须为 1–200 的整数',true]]);
  assert.equal(requests.length,2);
  input.valueAsNumber=21;
  input.emit('input');
  assert.equal(save.disabled,false);
  save.emit('click');
  preferences.read();
  assert.equal(requests.length,3);
  assert.deepEqual(requests[2].args,['Workspace.SetLiveTaskConcurrency',21]);
  requests[2].resolve(21);
  await settle();
  assert.equal(input.value,21);
  assert.equal(input.disabled,false);
  assert.equal(save.disabled,true);
  assert.deepEqual(notices.splice(0),[['已设置同时运行窗口数为 21',false]]);

  input.valueAsNumber=20;
  preferences.read();
  requests[3].resolve('20');
  await settle();
  assert.equal(input.value,'20');
  assert.equal(save.disabled,false);
  preferences.read();
  preferences.reset();
  requests[4].resolve(50);
  await settle();
  assert.equal(input.value,'20');
  assert.equal(save.disabled,true);
  assert.deepEqual(notices,[]);
});

test('window pin rolls back on failure and adopts the confirmed local setting on success',async()=>{
  const {preferences,get,requests,notices}=toolbar();
  preferences.mount();
  const pin=get('window-pin');
  pin.checked=true;
  pin.emit('change');
  assert.equal(pin.disabled,true);
  assert.deepEqual(requests[0].args,['Workspace.SetWindowAlwaysOnTop',true]);
  requests[0].reject(new Error(''));
  await new Promise(setImmediate);
  assert.equal(pin.checked,false);
  assert.equal(pin.disabled,false);
  assert.deepEqual(notices,[['设置置顶失败。',true]]);
  pin.checked=true;
  pin.emit('change');
  requests[1].resolve(true);
  await new Promise(setImmediate);
  assert.equal(pin.checked,true);
  assert.equal(pin.disabled,false);
});

test('leaving the toolbar invalidates delayed replies and a newer thread change retires the previous poll', async () => {
  const {get,window,requests,notices,timers,syncs} = toolbar();
  const first = window.enterCollectionView();
  get('lottery-collection-thread-count').valueAsNumber=NaN;
  get('lottery-collection-thread-count').emit('change');
  assert.deepEqual(requests[1].args,['Workspace.SetLotteryCollectionThreadCount',5]);
  assert.equal(get('lottery-collection-toggle').disabled,true);
  requests[1].resolve({status:'running',checked:21});
  await new Promise(setImmediate);
  requests[0].resolve({status:'idle',checked:4});
  await first;
  assert.equal(get('board-collect-scanned').textContent,'21');
  assert.equal(timers.size,1);
  assert.equal(syncs(),1);
  const prior=window.enterCollectionView();
  window.leaveCollectionView();
  requests[2].reject(new Error('late error'));
  await prior;
  assert.equal(timers.size,0);
  assert.deepEqual(notices,[]);
});

test('toolbar keeps the last confirmed state on failure and keeps the original start and stop messages',async()=>{
  const {get,requests,notices,sources,timers} = toolbar();
  const toggle=get('lottery-collection-toggle');
  sources.all=[];
  toggle.emit('click');
  sources.all=[{}];
  sources.usable=[];
  toggle.emit('click');
  assert.equal(requests.length,0);
  assert.deepEqual(notices.splice(0),[
    ['请先点击账号页面的【CK 管理】按钮添加 CK',true],
    ['可用 CK 数量为 0，请先在 CK 管理中检查填写的 CK',true],
  ]);
  sources.usable=['fixture'];
  toggle.emit('click');
  assert.deepEqual(requests[0].args,['Workspace.StartLotteryCollection',['fixture']]);
  requests[0].resolve({status:'running',message:'ready',checked:7});
  await new Promise(setImmediate);
  assert.deepEqual(notices.splice(0),[['ready',false]]);
  assert.equal(timers.size,1);
  toggle.emit('click');
  assert.deepEqual(requests[1].args,['Workspace.StopLotteryCollection']);
  requests[1].reject(new Error('offline'));
  await new Promise(setImmediate);
  assert.equal(toggle.textContent,'停止采集');
  assert.equal(toggle.disabled,false);
  assert.equal(get('board-collect-scanned').textContent,'7');
  assert.deepEqual(notices.splice(0),[['offline',true]]);
  toggle.emit('click');
  requests[2].resolve({status:'stopping'});
  await new Promise(setImmediate);
  assert.deepEqual(notices,[['停止采集成功',false]]);
  assert.equal(toggle.disabled,true);
});

test('the collection confirmation focuses its original button and settles an import once',async()=>{
  const {get,window}=toolbar();
  const modal=get('ck-start-confirm-modal'), ok=get('ck-start-confirm-ok'), cancel=get('ck-start-confirm-cancel');
  let finish, calls=0;
  const pending=window.confirmStartWithAccountCookies('原提示',()=>{
    calls++;
    return new Promise(resolve=>{finish=resolve;});
  });
  assert.equal(modal.hidden,false);
  assert.equal(ok.focused,true);
  assert.equal(get('ck-start-confirm-message').textContent,'原提示');
  ok.emit('click');
  ok.emit('click');
  cancel.emit('click');
  assert.equal(calls,1);
  assert.equal(ok.disabled,true);
  assert.equal(cancel.disabled,true);
  assert.equal(ok.textContent,'导入中...');
  finish();
  assert.equal(await pending,true);
  assert.equal(modal.hidden,true);
  assert.equal(ok.disabled,false);
  assert.equal(ok.textContent,'确定');
  ok.emit('click');
  assert.equal(calls,1);

  const cancelled=window.confirmStartWithAccountCookies('取消',()=>{calls++;});
  cancel.emit('click');
  assert.equal(await cancelled,false);
  assert.equal(calls,1);
});

test('the collection confirmation keeps its generic dialog fallback',async()=>{
  const {window,prompts}=toolbar({fallback:true});
  let calls=0;
  assert.equal(await window.confirmStartWithAccountCookies('原提示',()=>{calls++;}),true);
  assert.equal(calls,1);
  assert.deepEqual(JSON.parse(JSON.stringify(prompts)),[{
    title:'提示',content:'原提示\n\n按确定后，请耐心等待导入CK后自动开始任务',okText:'确定',cancelText:'取消',
  }]);
});

test('core-bridge cookieList and availableCookies filter via Rust with exact JSON compatibility',()=>{
  const core = readFileSync(new URL('../../web/core-bridge.js',import.meta.url),'utf8');
  let raw = null;
  const ctx = createContext({
    workbenchModule,TextDecoder,
    localStorage:{getItem(key){assert.equal(key,'cookieList');return raw;}},
  });
  runInContext(bindings,ctx);
  runInContext(core,ctx);
  assert.deepEqual(JSON.parse(JSON.stringify(runInContext('collectionCookieList()',ctx))),[]);
  raw = '{broken';
  assert.deepEqual(JSON.parse(JSON.stringify(runInContext('collectionCookieList()',ctx))),[]);
  raw = '{"ck":"not-array"}';
  assert.deepEqual(JSON.parse(JSON.stringify(runInContext('collectionCookieList()',ctx))),[]);
  raw = JSON.stringify([
    null,
    {ck:123,status:1},
    {ck:' \u3000\t\n ',status:1},
    {ck:'ck-ok',status:1,extra:'keep'},
    {ck:'ck-str-status',status:'1'},
    {ck:'ck-bool-status',status:true},
    {ck:'ck-invalid',status:2},
    {ck:' ck-spaced ',status:1},
  ]);
  assert.deepEqual(JSON.parse(JSON.stringify(runInContext('collectionCookieList()',ctx))),[
    {ck:'ck-ok',status:1,extra:'keep'},
    {ck:'ck-str-status',status:'1'},
    {ck:'ck-bool-status',status:true},
    {ck:'ck-invalid',status:2},
    {ck:' ck-spaced ',status:1},
  ]);
  assert.deepEqual(JSON.parse(JSON.stringify(runInContext('availableCollectionCookies()',ctx))),[
    'ck-ok',
    ' ck-spaced ',
  ]);
});
