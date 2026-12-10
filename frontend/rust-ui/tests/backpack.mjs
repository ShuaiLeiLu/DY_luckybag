import assert from 'node:assert/strict';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';
import { bindings, workbenchModule } from './wasm-fixture.mjs';

test('account list redraw keeps its empty message and refreshes the right pane before controls',()=>{
  let count=-1;
  const events=[];
  const view=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  Object.assign(view,{
    inventory_sidebar_start(){events.push('groups');return count;},
    inventory_window_visible(){events.push('row');},
    inventory_empty(){events.push('empty');},
    inventory_prepare_window_rows(){events.push('row template');},
    inventory_render_window_row(index){events.push(['render',index]);},
    inventory_publish_visible(){events.push('publish');},
    inventory_paint_right_pane(){events.push('detail');},
    inventory_sync_clean_controls(){events.push('controls');},
  });
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view});
  for(const [size,expected] of [[-1,['groups']],[0,['groups','empty','detail','controls']],
    [1,['groups','row','row template',['render',0],'publish','detail','controls']]]) {
    count=size; events.length=0;
    ui.inventory_render_accounts();
    assert.deepEqual(events,expected);
  }
});

test('group changes save live values in order and refresh controls after an unavailable store',()=>{
  const events=[],select={selectedOptions:[{value:'07'},{value:'7'},{value:'07'}]};
  let unavailable=false;
  const ctx=createContext({workbenchModule,TextDecoder,get:()=>select,
    localStorage:{setItem(key,value){events.push([key,value]);if(unavailable) throw Error('offline');}},
    onRefresh(){events.push('refresh');}});
  const view=runInContext(bindings+'\nsyncBackpackCleanControls = onRefresh; workbenchRules.backpack',ctx);
  view.groupChanged();
  unavailable=true;
  select.selectedOptions=[];
  view.groupChanged();
  assert.deepEqual(events,[['fuqi-backpack-query-groups','["07","7","07"]'],'refresh',
    ['fuqi-backpack-query-groups','[]'],'refresh']);
});

test('backpack detail selection retains raw UTF-16 ids and the legacy numeric comparison',()=>{
  const ctx=createContext({workbenchModule,TextDecoder});
  const view=runInContext(bindings+'\nworkbenchRules.backpack',ctx);
  assert.equal(view.isSummary,true);
  view.selectWindow(7);
  assert.equal(view.matchesWindow('7'),true);
  assert.equal(view.matchesWindow('07'),false);
  view.selectWindow('\ud800');
  assert.equal(view.matchesWindow('\ufffd'),false);
  assert.equal(view.matchesWindow('\ud800'),true);
  view.selectWindow(null);
  assert.equal(view.isSummary,true);
  assert.equal(view.matchesWindow('null'),true);
});

test('backpack log preserves literal messages and restores its empty row after reset',()=>{
  const empty={remove(){list.children=[];}};
  const list={children:[empty],scrollHeight:41,querySelector(){return this.children.includes(empty)?empty:null;},
    append(row){this.children.push(row);},replaceChildren(row){this.children=[row];}};
  const ctx=createContext({workbenchModule,TextDecoder,
    get:id=>id==='backpack-room-probe-results'?list:{content:{cloneNode:()=>empty}},
    Date:class {toLocaleTimeString(locale,opts){assert.equal(locale,'zh-CN');assert.equal(opts.hour12,false);return '01:02:03';}},
    ZUI:{el:(tag,props)=>({tag,...props})}});
  const view=runInContext(bindings+'\nworkbenchRules.backpack',ctx);
  view.log('<旧窗口>',true);
  assert.deepEqual(list.children,[{tag:'li',className:'is-error',text:'[01:02:03] <旧窗口>'}]);
  assert.equal(list.scrollTop,41);
  view.log('',false,true);
  assert.deepEqual(list.children,[empty]);
});

test('aggregate cards keep expiry batches attached to their original gift in display order', () => {
  const calls=[];
  let ui, active='';
  const batches=[[['01-01 07:15','04'],['长期有效','2']],[],[['01-02 08:00','1']]];
  const view = Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  Object.assign(view,{
    inventory_summary_card(i){calls.push(['card',i]);return batches[i].length;},
    inventory_batch_field(i,j,expiry){active=batches[i][j][expiry?0:1];return active.length;},
    view_copy_text(p,n){
      const buffer=new Uint16Array(ui.memory.buffer,p,n);
      for(let i=0;i<n;i++) buffer[i]=active.charCodeAt(i);
    },
    inventory_batch_line(p,n){calls.push(['batch',String.fromCharCode(...new Uint16Array(ui.memory.buffer,p,n))]);},
    inventory_commit_cards(detail){calls.push(['commit',!!detail]);},
  });
  ({exports:ui}=new WebAssembly.Instance(workbenchModule,{view}));
  ui.inventory_draw_pane(true,3,1,true);
  assert.deepEqual(calls,[['card',0],['batch','01-01 07:15 ×04'],['batch','长期有效 ×2'],
    ['card',1],['card',2],['batch','01-02 08:00 ×1'],['commit',false]]);
});

function fixture(call) {
  const logs = [], notices = [];
  const summary = {}, progress = {}, filter = { value: '星' };
  const stop = {disabled:false};
  const context = createContext({
    TextDecoder, workbenchModule, authenticated: true, busy: false, ZUI: {},
    document:{querySelector:selector=>selector === '#stop-backpack-room-probe' ? stop : null},
    get: id => ({ 'backpack-clean-summary': summary, 'backpack-clean-progress': progress,
      'backpack-gift-filter': filter })[id],
    window: { mygo: { call } }, showToast: (text, error) => notices.push({ text, error }),
    unwrap: reply => reply, setTimeout: resolve => queueMicrotask(resolve),
  });
  runInContext(bindings, context);
  context.logs = logs;
  runInContext('renderBackpackAccounts = () => {}; appendBackpackLog = text => logs.push(text);', context);
  return { context, notices, summary, progress, stop, run: code => runInContext(code, context) };
}

test('the Rust backpack entry binds existing controls and ignores an open reply after reset',async()=>{
  const ids=[
    'backpack-room-probe-form','backpack-query-groups','backpack-query-backpack','stop-backpack-room-probe',
    'backpack-summary-switch','backpack-check-all','backpack-check-gifts','backpack-detail-requery',
    'backpack-detail-open-window','backpack-detail-open-room','backpack-detail-clean-single','backpack-clean-toggle',
    'backpack-room-probe-concurrency','backpack-room-probe-close','backpack-room-probe-url','start-backpack-room-probe',
  ];
  const nodes=new Map(ids.map(id=>[id,{
    addEventListener(type,fn){this[type]=fn;},
    replaceChildren(){},value:'',checked:false,
  }]));
  const get=id=>nodes.get(id);
  Object.assign(get('backpack-query-groups'),{options:[],selectedOptions:[]});
  get('backpack-room-probe-form').reset=()=>{
    get('backpack-room-probe-concurrency').value='';
    get('backpack-room-probe-close').checked=false;
  };
  const requests=[], notices=[];
  let reset, decoded=0;
  const ctx=createContext({workbenchModule,TextDecoder,get,authenticated:true,busy:false,taskAccountCatalog:[],
    document:{querySelector:s=>get(s.slice(1)),querySelectorAll:()=>[]},
    ZApp:{onView(name){assert.equal(name,'backpack');},registerReset(fn){reset=fn;}},
    window:{mygo:{call:(...args)=>new Promise(resolve=>requests.push({args,resolve}))}},
    unwrap:reply=>{decoded++;return reply;},showToast:(message,failed)=>notices.push([message,failed]),
  });
  const run=code=>runInContext(code,ctx);
  run(bindings+"\nworkbenchRules.shell.startPage('backpack')");
  assert.equal(get('backpack-room-probe-concurrency').value,'3');
  assert.equal(get('backpack-room-probe-close').checked,true);
  const select=()=>run("backpackQueriedAccounts=[{id:'07',name:'窗口甲'}];backpackRun.selectWindow('07')");
  select();
  const openWindow=get('backpack-detail-open-window');
  openWindow.click({currentTarget:openWindow});
  assert.deepEqual(requests[0].args,['Workspace.OpenAccountPage',7,'https://www.douyin.com/user/self']);
  assert.equal(openWindow.disabled,true);
  reset();
  requests[0].resolve({success:true});
  await new Promise(setImmediate);
  assert.equal(openWindow.disabled,false);
  assert.equal(decoded,0);
  assert.deepEqual(notices,[]);
  assert.equal(get('backpack-room-probe-concurrency').value,'');
  assert.equal(get('backpack-room-probe-close').checked,false);

  select();
  const openRoom=get('backpack-detail-open-room');
  openRoom.click({currentTarget:openRoom});
  assert.equal(requests.length,1);
  assert.deepEqual(notices,[['请填写直播间地址，例如 https://live.douyin.com/123456',true]]);
  get('backpack-room-probe-url').value='　HTTPS://example.test/room  ';
  openRoom.click({currentTarget:openRoom});
  assert.deepEqual(requests[1].args,['Workspace.OpenAccountRoom',7,'HTTPS://example.test/room']);
  requests[1].resolve({success:true});
  await new Promise(setImmediate);
  assert.equal(openRoom.disabled,false);
  assert.equal(decoded,1);
  assert.deepEqual(notices.at(-1),['窗口「窗口甲」已打开直播间',undefined]);
});

test('clicking a backpack filter changes tabs while a checkbox click keeps the active filter', () => {
  let redraws=0;
  const buttons=['all','gifts'].map(value=>({dataset:{backpackFilter:value},
    addEventListener(type,fn){this[type]=fn;},setAttribute(key,value){this[key]=value;},
    classList:{toggle(){}},
  }));
  const context=createContext({workbenchModule,TextDecoder,get:()=>null,document:{querySelectorAll:()=>buttons},
    onRedraw:()=>{redraws++;}});
  const view=runInContext(bindings+'\nrenderBackpackAccounts = onRedraw; workbenchRules.backpack',context);
  view.bindFilters();
  buttons[1].click({target:{matches:()=>false}});
  assert.equal(view.giftsOnly,true);
  assert.deepEqual(buttons.map(button=>button['aria-selected']),['false','true']);
  buttons[0].click({target:{matches:()=>true}});
  assert.equal(view.giftsOnly,true);
  assert.equal(redraws,1);
  view.resetView();
  assert.equal(view.giftsOnly,false);
});

test('gift filters retain duplicates, interior whitespace and original UTF-16 values', () => {
  const f = fixture();
  f.context.raw = ' 礼🎁，a b、礼🎁|\ud800, \r\n';
  assert.deepEqual(Array.from(f.run('backpackRun.filterNames(raw)')),['礼🎁','a b','礼🎁','\ud800']);
});

test('backpack progress preserves initial skips, rounding and browser number formatting', async () => {
  let reply=()=>({skipped:true});
  const f=fixture(()=>reply());
  f.run(`const account = value => ({value,dataset:{windowName:'QA'}});
    const ready = account('1'), missing = account('2');
    backpackInventories.set(ready.value,{status:'success',gifts:[{count:1}]});
    const clear = accounts => backpackRun.clear(accounts,'https://example.test/room',[],false,1);`);
  const one=f.run('clear([ready])');
  assert.equal(f.progress.value,0);
  await one;
  const several=f.run('clear([...Array(7).fill(ready),missing])');
  assert.equal(f.progress.value,13);
  await several;
  await f.run('clear([missing,missing,missing])');
  assert.equal(f.progress.value,100);
  assert.equal(f.summary.textContent,'共 3 个窗口（成功 0 · 失败 0 · 跳过 3） 已送出 0 个礼物 · 折合 0 钻');
  let first=true;
  reply=()=>{
    if (!first) throw new Error();
    first=false;
    return {clickedCount:1e21,sentDiamondTotal:1.25};
  };
  await f.run('clear([ready,missing,ready])');
  assert.equal(f.progress.value,100);
  assert.equal(f.summary.textContent,'共 3 个窗口（成功 1 · 失败 1 · 跳过 1） 已送出 1e+21 个礼物 · 折合 1.25 钻');
});

test('room input preserves the legacy prefix rule, trimmed raw text and both validation messages',()=>{
  const f = fixture();
  for (const [raw,key,expected] of [
    [' \ufeff　','error','请填写直播间地址，例如 https://live.douyin.com/123456'],
    ['//example.test','error','请输入有效的抖音直播间地址，例如 https://live.douyin.com/123456'],
    ['　HTtPs://example.test/\ud800　','url','HTtPs://example.test/\ud800'],
    ['http://','url','http://'],
  ]) {
    f.context.raw = raw;
    assert.equal(f.run('backpackRun.validateRoom(raw)')[key],expected);
  }
});

test('inventory group selection preserves stored ids only before live options exist',()=>{
  const f=fixture();
  const select={options:[],get selectedOptions(){return this.options.filter(o=>o.selected);},
    replaceChildren(...options){this.options=options;}};
  const catalog=[
    {id:'01',name:'旧',windows:[{id:'09',seq:'2.5',name:'甲'},{id:9,seq:-1,name:'乙'}]},
    {id:1,name:'新',windows:[{id:7,seq:0,name:'丙'}]},
    {id:'01',name:'重复',windows:[{id:'09',seq:'',name:'丁'}]},
  ];
  Object.assign(f.context,{catalog,select,localStorage:{getItem:()=>'["01",9]'},
    Option:class {constructor(text,value,defaultSelected,selected){Object.assign(this,{text,value,defaultSelected,selected});}}});
  f.run('backpackRun.groupOptions(select,catalog)');
  assert.deepEqual(select.options.map(o=>[o.value,o.defaultSelected,o.selected]),[['01',false,true],['1',false,false],['01',false,true]]);
  const accounts=()=>JSON.parse(JSON.stringify(f.run('backpackRun.groupWindows(select,catalog)')));
  assert.deepEqual(accounts().map(a=>[a.id,a.seq,a.groupName]),[['09',2.5,'旧'],[9,2,'旧'],['09',3,'重复']]);
  for(const o of select.options) o.selected=false;
  f.run('backpackRun.groupOptions(select,catalog)');
  assert.deepEqual(accounts(),[]);
  select.options[1].selected=true;
  assert.deepEqual(accounts(),[{id:7,seq:1,name:'丙',groupId:1,groupName:'新'}]);
  select.options=[];f.context.localStorage.getItem=()=>'{invalid';
  f.run('backpackRun.groupOptions(select,catalog)');
  assert.deepEqual(accounts(),[]);
});

test('inventory window rows preserve raw labels, signed gift totals and failed checkbox state',()=>{
  const f=fixture(),fields=new Map();
  const node=key=>{
    if(!fields.has(key)) fields.set(key,{classList:{toggle(name,on){this[name]=on;}}});
    return fields.get(key);
  };
  f.context.row={classList:node('row').classList,querySelector:node};
  f.context.account={id:'001',seq:'02',name:'{seq}\ud800',groupName:'<组>'};
  f.run("backpackRun.fillWindowRow(row,account,{status:'success',gifts:[{count:'03'},{count:-1},{count:'bad'}]},true,true)");
  assert.equal(node('input').value,'001');
  assert.equal(node('input').checked,true);
  assert.equal(node('.backpack-sidebar-item__seq').textContent,'#02');
  assert.equal(node('strong').textContent,'{seq}\ud800');
  assert.equal(node('small').textContent,'<组>');
  assert.equal(node('.backpack-account-badge').textContent,'2 件');
  assert.equal(node('row').classList['is-active'],true);
  f.run('backpackRun.fillWindowRow(row,account,undefined,true,false)');
  assert.equal(node('input').checked,false);
  assert.equal(node('input').disabled,true);
  assert.equal(node('.backpack-account-badge').classList['is-error'],true);
  assert.equal(node('.backpack-account-badge').textContent,'-');
});

test('inventory sidebar retains duplicate windows and counts eligible checked rows in each filter',()=>{
  const f=fixture(),nodes=new Map();
  const node=id=>{
    if(!nodes.has(id)) nodes.set(id,{classList:{toggle(){}},replaceChildren(child){this.child=child;}});
    return nodes.get(id);
  };
  f.context.document={querySelector:node};f.context.ZUI.el=(_,props)=>props;
  const source=[{id:9},{id:2},{id:'9'},{id:3}];
  Object.assign(f.context,{source,records:new Map([
    ['9',{status:'success',gifts:[{count:'01'}]}],['2',{status:'success',gifts:[]}],['3',{status:'failed',gifts:[{count:4}]}],
  ])});
  f.run("backpackRun.setChecked('9',true);backpackRun.setChecked('3',true)");
  const selected=()=>Array.from(f.run("[3,9,2].filter(id=>backpackRun.checked(id))"));
  const rows=gifts=>Array.from(f.run('backpackRun.sidebar(source,records,'+gifts+',true)'));
  assert.deepEqual(rows(false),source);
  assert.deepEqual(rows(true),[source[0],source[2]]);
  assert.equal(node('#backpack-account-tab-all-text').textContent,'全部（4）');
  assert.equal(node('#backpack-account-tab-gifts-text').textContent,'有礼物（2）');
  assert.equal(node('#backpack-check-all').indeterminate,true);
  assert.equal(node('#backpack-check-gifts').checked,true);
  f.run('backpackRun.selectWindows(source,records,true,false)');
  assert.deepEqual(selected(),[3]);
  f.run('backpackRun.selectWindows(source,records,false,true)');
  assert.deepEqual(selected(),[3,9,2]);
  f.context.records.clear();
  assert.deepEqual(rows(true),[]);
  assert.equal(node('#backpack-check-gifts').disabled,true);
  assert.equal(node('#backpack-account-list').child.text,'当前筛选下没有账号');
  f.context.source=[];
  assert.deepEqual(rows(false),[]);
  assert.equal(node('#backpack-account-list').child.text,'选择窗口分组后点击“查询背包”');
});

test('inventory detail header preserves literal names, original identifiers and wallet strings',()=>{
  const f=fixture(), nodes=new Map();
  const get=id=>{if(!nodes.has(id)) nodes.set(id,{});return nodes.get(id);};
  f.context.document={querySelector:get};
  assert.equal(f.run("backpackRun.detailHeader({name:'{seq} <甲>',seq:'01',groupName:''},{status:'success',diamonds:'0000'})"),true);
  assert.equal(get('#backpack-detail-title').textContent,'窗口：{seq} <甲> · 序号：#01 · 分组：');
  assert.equal(get('#backpack-detail-wallet').textContent,'钱包钻石 0000');
  assert.equal(get('#backpack-detail-status').className,'status-tag status-tag--running');
  assert.equal(get('#backpack-detail-status').textContent,'查询成功');
  assert.equal(f.run("backpackRun.detailHeader({name:null},undefined)"),false);
  assert.equal(get('#backpack-detail-title').textContent,'窗口：null · 序号：#undefined · 分组：undefined');
  assert.equal(get('#backpack-detail-wallet').textContent,'钱包钻石 0');
  assert.equal(get('#backpack-detail-status').className,'status-tag status-tag--error');
  assert.equal(get('#backpack-detail-status').textContent,'查询失败');
});

test('gift card labels preserve legacy price coercion and displayed quantities',()=>{
  const f=fixture();
  for(const [value,expected] of [[null,'价值未知'],[undefined,'价值未知'],['00','免费'],['  ','免费'],['02','02 钻'],['{price}','{price} 钻']]){
    f.context.price=value;
    const labels=f.run("backpackRun.cardLabels(true,price,'02',0,'长期有效')");
    assert.equal(labels.price,expected+' · 长期有效');
    assert.equal(labels.quantity,'×02');
  }
  const labels=f.run("backpackRun.cardLabels(false,2.5,3,2,'')");
  assert.equal(labels.price,'2.5 钻');
  assert.equal(labels.quantity,'×3');
  assert.equal(labels.subtotal,'来自 2 个账号 · 小计 7.5 钻');
});

test('both inventory views share the same gift icon and failed-image fallback',()=>{
  const f=fixture();
  f.context.ZUI.el=(tag,props)=>({tag,...props,append(child){this.child=child;},replaceChildren(value){this.child=value;}});
  for (const src of ['','data:image/png,x',' http://example.test/a','xhttps://example.test']){
    f.context.src=src;
    assert.equal(f.run("backpackRun.giftIcon(src,'').text"),'礼');
  }
  for(const src of ['HTTP://example.test/a','hTTpS://example.test/b']){
    f.context.src=src;
    const icon=f.run("backpackRun.giftIcon(src,'')");
    assert.equal(icon.child.src,src);assert.equal(icon.child.alt,'礼物');
    assert.equal(icon.child.attrs.referrerpolicy,'no-referrer');
    assert.equal(icon.child.attrs.loading,'lazy');
    icon.child.on.error();assert.equal(icon.child,'礼');
  }
});

test('inventory pane keeps the switch count and renders distinct empty and failed states',()=>{
  const f=fixture(),nodes=new Map();
  const node=selector=>{
    if(!nodes.has(selector)) nodes.set(selector,{replaceChildren(child){this.child=child;}});
    return nodes.get(selector);
  };
  f.context.document={querySelector:node};
  f.context.ZUI.el=(tag,props)=>({tag,...props});
  f.run('backpackRun.pane(false,1,true)');
  assert.equal(node('#backpack-summary-switch-count').textContent,'1 种');
  assert.equal(node('#backpack-aggregate-pane').hidden,true);
  assert.equal(node('#backpack-detail-pane').hidden,false);
  f.run('backpackRun.pane(true,0,true)');
  assert.equal(node('#backpack-detail-pane').hidden,true);
  for(const [queried,label] of [[false,'选择窗口分组后点击“查询背包”'],[true,'查询窗口暂无背包礼物']]){
    f.context.queried=queried; f.run('backpackRun.emptySummary(queried)');
    assert.equal(node('#task-backpack-gifts').child.text,label);
  }
  f.run("backpackRun.emptyDetail(false,'<&>')");
  assert.equal(node('#backpack-detail-gifts').child.text,'<&>');
  assert.equal(node('#backpack-detail-gifts').child.dataset.error,'true');
  f.run("backpackRun.emptyDetail(false,'')");
  assert.equal(node('#backpack-detail-gifts').child.text,'该窗口背包查询失败');
  f.run("backpackRun.emptyDetail(true,'')");
  assert.equal(node('#backpack-detail-gifts').child.text,'该账号暂无礼物');
});

test('inventory expiry uses local calendar parts and distinguishes empty stock from permanent gifts', () => {
  const f=fixture(), fields=new Map();
  f.context.document={querySelector(selector){
    if (!fields.has(selector)) fields.set(selector,{});
    return fields.get(selector);
  }};
  for(const value of [0,-1,null,'invalid',Infinity,8.64e12+1]){
    f.context.seconds=value;
    assert.equal(f.run('backpackRun.expiry(seconds)'),'长期有效');
  }
  for(const instant of [new Date(2026,0,2,0,4),new Date(2026,11,31,23,59)]){
    f.context.seconds=String(instant.getTime()/1000+0.75);
    assert.equal(f.run('backpackRun.expiry(seconds)'),instant.getMonth()===0?'01-02 00:04':'12-31 23:59');
  }
  const summary={items:[],successCount:1,failedCount:0,totalGifts:0,totalValue:0,unknownPriceCount:0,nextExpiry:Infinity};
  f.context.summary=summary;
  f.run('backpackRun.showSummary(2,summary)');
  const val=id=>fields.get('#backpack-summary-'+id);
  assert.equal(val('expiry').textContent,'-');
  assert.equal(val('failed-wrap').hidden,true);
  assert.equal(val('value-label').textContent,'礼物总价值');
  Object.assign(summary,{items:[{}],failedCount:1,totalGifts:2.5,totalValue:3.5,unknownPriceCount:1});
  f.run('backpackRun.showSummary(2,summary)');
  assert.equal(val('expiry').textContent,'长期有效');
  assert.equal(val('failed-wrap').hidden,false);
  assert.equal(val('value-label').textContent,'已知礼物价值');
  assert.equal(val('value').textContent,'3.5 钻');
  assert.equal(val('count').textContent,'2.5');
});

test('queries select matching windows and clear only eligible synthetic inventory', async () => {
  const sent = [];
  const f = fixture(async (method, id, ...args) => {
    if (method === 'Workspace.ReadAccountBackpack') {
      if (id === 3) throw new Error('fixture offline');
      return { gifts: [{ name: id === 2 ? '花' : '星（限时）', count: id }] };
    }
    assert.equal(method, 'Workspace.ClearBackpackGifts');
    sent.push([id, ...args]);
    return { clickedCount: 2, sentDiamondTotal: 5, sentByGift: { 星: 2 } };
  });
  await f.run("backpackRun.query([1,2,3].map(id => ({id, name:'QA '+id, groupName:'QA'})))");
  assert.deepEqual(Array.from(f.run('backpackCheckedAccounts().map(a=>a.value)')), ['1']);
  assert.deepEqual(f.context.logs,[
    '正在查询窗口 QA 1 (1/3)…','正在查询窗口 QA 2 (2/3)…','正在查询窗口 QA 3 (3/3)…','QA 3：查询失败 - fixture offline',
  ]);
  await f.run("backpackRun.clear([1,2,3].map(id => ({value:id, dataset:{windowName:'QA '+id}})), 'https://example.test/room', ['星'], true, 2)");
  assert.deepEqual(JSON.parse(JSON.stringify(sent)), [[1, 'https://example.test/room', ['星'], true]]);
  assert.equal(f.context.logs.at(-1),'QA 1：送出 2 件（折合 5 钻） · 星×2');
  assert.equal(f.summary.textContent, '共 3 个窗口（成功 1 · 失败 0 · 跳过 2） 已送出 2 个礼物 · 折合 5 钻');
  assert.equal(f.progress.value, 100);
});

test('inventory aggregation retains first known price, fallback images and expiry order', () => {
  const f = fixture(() => { throw Error('unexpected IPC'); });
  const result = f.run(`backpackRun.inventory([{id:1},{id:2},{id:3},{id:4}], new Map([
    ['1',{status:'success',gifts:[
      {giftId:'1',name:'星',count:'2',diamondCount:'',nextExpire:0,imageList:[null,'']},
      {giftId:1,name:'星',count:2,diamondCount:0,nextExpire:100,imageList:['fixture.png']},
    ]}],
    ['2',{status:'success',gifts:[
      {giftId:1,name:'星',count:1,diamondCount:'4',nextExpire:100},
      {giftId:1,name:'星',count:-1,diamondCount:7,nextExpire:50},
    ]}],
    ['3',{status:'error'}],
  ]))`);
  assert.deepEqual(JSON.parse(JSON.stringify(result)), {
    items: [{ name: '星', batches: [[100,3],[0,2]], imageList:['fixture.png'],
      total: 5, accountCount: 2, price: 0 }],
    totalGifts: 5, totalValue: 4, unknownPriceCount: 2, nextExpiry: 100, successCount: 2, failedCount: 1,
  });
});

test('gift filtering uses NFKC, the original whitespace set and symmetrical substring matching', () => {
  const f = fixture(() => { throw Error('unexpected IPC'); });
  const gifts = [{ name:'Ａ 星（限时）',count:'3' },{ name:'星',count:2 },{name:'其他',count:-1}];
  f.context.gifts = gifts;
  assert.equal(f.run("backpackRun.count(gifts, ['A星'])"), 5);
  assert.equal(f.run("backpackRun.count(gifts, ['不存在'])"), 0);
  assert.equal(f.run("backpackRun.count(gifts, ['\\ufeff', '(单次)'])"), 5);
});

test('inventory orders ties using the WebView locale and counts duplicate window ids once per item', () => {
  const f = fixture();
  const gifts = [
    {propDefId:'ignore',name:'零',count:0},
    {propDefId:1,name:'乙',count:1,imageList:[null]},
    {giftId:'1',name:'同一件',count:1,imageList:['乙.png']},
    {giftId:2,name:'甲',count:2},
    {giftId:3,name:'高',count:5},
  ];
  f.context.gifts = gifts;
  const result = f.run("backpackRun.inventory([{id:7},{id:'7'},{id:8},{id:9}],new Map([['7',{status:'success',gifts}],['8',{status:'error'}]]))");
  assert.deepEqual(Array.from(result.items,item => item.name),
    ['高',...['乙','甲'].sort((a,b) => a.localeCompare(b,'zh-CN'))]);
  assert.deepEqual(Array.from(result.items,item => [item.total,item.accountCount]),[[10,1],[4,1],[4,1]]);
  assert.deepEqual(Array.from(result.items.find(item => item.name === '乙').imageList),['乙.png']);
  assert.equal(result.successCount,2);
  assert.equal(result.failedCount,1);
});

test('an old batch reply cannot update a replacement batch', async () => {
  const requests = [];
  const f = fixture((method, id) => {
    assert.equal(method, 'Workspace.ClearBackpackGifts');
    return new Promise(resolve => requests.push({ id, resolve }));
  });
  const start = id => f.run(`backpackInventories.set('${id}',{status:'success',gifts:[{name:'礼',count:1}]});
    backpackRun.clear([{value:${id},dataset:{windowName:'QA'}}], 'https://example.test/room', [], false, 1)`);
  const old = start(1);
  f.run('backpackRun.resetView()');
  const replacement = start(2);
  requests[0].resolve({ clickedCount: 50, sentDiamondTotal: 999 });
  await old;
  assert.equal(f.notices.length, 0);
  requests[1].resolve({ skipped: true });
  await replacement;
  assert.equal(f.summary.textContent, '共 1 个窗口（成功 0 · 失败 0 · 跳过 1） 已送出 0 个礼物 · 折合 0 钻');
});

test('a late inventory reply after logout cannot populate another session', async () => {
  let reply;
  const f = fixture(() => new Promise(resolve => { reply = resolve; }));
  const querying = f.run("backpackRun.query([{id:1,name:'first user'}])");
  f.run('authenticated = false; backpackRun.resetView(); authenticated = true;');
  let interpreted = false;
  f.context.unwrap = result => { interpreted = true; return result; };
  reply({ code:401 });
  await querying;
  assert.equal(interpreted,false);
  assert.equal(f.run('backpackInventories.size'), 0);
  assert.equal(f.notices.length, 0);
});

test('a superseded backpack read stops before the next window and a single requery keeps the other records', async () => {
  const requests=[], decoded=[];
  const f=fixture((method,id)=>new Promise(resolve=>requests.push({method,id,resolve})));
  f.context.unwrap=reply=>{decoded.push(reply);return reply;};
  const retired=f.run("backpackRun.query([{id:1,name:'旧窗口'},{id:99,name:'旧窗口二'}])");
  const current=f.run("backpackRun.query([{id:2,name:'当前窗口'},{id:3,name:'当前窗口二'}])");
  assert.deepEqual(requests.map(({method,id})=>[method,id]),[
    ['Workspace.ReadAccountBackpack',1],['Workspace.ReadAccountBackpack',2],
  ]);
  requests[0].resolve({code:401});
  await retired;
  assert.equal(decoded.length,0);
  assert.equal(requests.length,2);
  f.context.get('backpack-gift-filter').value='花';
  requests[1].resolve({gifts:[{name:'星',count:1}]});
  await new Promise(setImmediate);
  assert.equal(requests[2].id,3);
  requests[2].resolve({gifts:[{name:'花',count:1}]});
  await current;
  assert.deepEqual(Array.from(f.run('backpackCheckedAccounts().map(a=>a.value)')),['2']);
  const kept=f.run("backpackInventories.get('2')");
  const single=f.run("backpackRun.query([{id:3,name:'当前窗口二'}],true)");
  assert.equal(requests[3].id,3);
  requests[3].resolve({gifts:[{name:'花',count:2}]});
  await single;
  assert.strictEqual(f.run("backpackInventories.get('2')"),kept);
  assert.deepEqual(Array.from(f.run('backpackQueriedAccounts.map(a=>a.id)')),[2,3]);
  assert.deepEqual(Array.from(f.run('backpackCheckedAccounts().map(a=>a.value)')),['2','3']);
  assert.deepEqual(f.notices.map(notice=>notice.text),['背包查询完成（共 2 个窗口）','背包查询完成（共 1 个窗口）']);
});

test('a stopped batch records both outstanding replies without scheduling a third window', async () => {
  const requests = [];
  const f = fixture((method, id) => new Promise((resolve, reject) => requests.push({ id, resolve, reject })));
  const running = f.run(`for (const id of [1,2,3]) backpackInventories.set(String(id),{status:'success',gifts:[{count:1}]});
    backpackRun.clear([1,2,3].map(id=>({value:id,dataset:{windowName:'QA'}})), 'https://example.test/room', [], false, 2)`);
  assert.deepEqual(requests.map(r => r.id), [1, 2]);
  f.run('backpackRun.requestStop(); backpackRun.requestStop()');
  assert.equal(f.stop.disabled,true);
  assert.deepEqual(f.notices.map(notice=>notice.text),['正在停止送礼任务…']);
  requests[1].resolve({ clickedCount: 2, sentDiamondTotal: 6 });
  requests[0].reject(new Error('fixture error'));
  await running;
  assert.equal(requests.length, 2);
  assert.equal(f.progress.value, 67);
  assert.equal(f.summary.textContent, '共 3 个窗口（成功 1 · 失败 1 · 跳过 0） 已送出 2 个礼物 · 折合 6 钻');
  assert.equal(f.notices.at(-1).text, '已停止送礼任务');
});

test('stopping while a completed slot is waiting prevents it from scheduling another window',async()=>{
  const requests=[], timers=[];
  const f=fixture((method,id)=>new Promise(resolve=>requests.push({method,id,resolve})));
  f.context.setTimeout=(callback,delay)=>timers.push({callback,delay});
  const running=f.run(`const accounts=[1,2,3].map(value=>({value,dataset:{windowName:'QA '+value}}));
    for (const {value} of accounts) backpackInventories.set(String(value),{status:'success',gifts:[{count:1}]});
    backpackRun.clear(accounts,'https://example.test/room',[],false,2)`);
  assert.deepEqual(requests.map(({method,id})=>[method,id]),[
    ['Workspace.ClearBackpackGifts',1],['Workspace.ClearBackpackGifts',2],
  ]);
  requests[0].resolve({clickedCount:1,sentDiamondTotal:2});
  await new Promise(setImmediate);
  assert.deepEqual(timers.map(item=>item.delay),[500]);
  assert.equal(requests.length,2);
  f.run('backpackRun.requestStop()');
  requests[1].resolve({skipped:true});
  await new Promise(setImmediate);
  assert.equal(timers.length,1);
  timers[0].callback();
  await running;
  assert.equal(requests.length,2);
  assert.equal(f.progress.value,67);
  assert.equal(f.summary.textContent,'共 3 个窗口（成功 1 · 失败 0 · 跳过 1） 已送出 1 个礼物 · 折合 2 钻');
  assert.equal(f.notices.at(-1).text,'已停止送礼任务');
});
