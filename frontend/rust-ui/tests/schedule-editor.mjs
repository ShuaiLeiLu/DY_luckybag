import assert from 'node:assert/strict';
import test from 'node:test';
import {createContext,runInContext} from 'node:vm';
import {readFileSync} from 'node:fs';
import {bindings,source,workbenchModule} from './wasm-fixture.mjs';

function editor() {
  const fields = new Map();
  const get = selector => {
    if (!fields.has(selector)) fields.set(selector,{setAttribute(){},classList:{toggle(){}}});
    return fields.get(selector);
  };
  const context=createContext({
    workbenchModule,TextDecoder,document:{querySelector:get},availableTemplates:[],
  });
  const view = runInContext(bindings+'\nworkbenchRules.scheduleEditor',context);
  context.selectedScheduleBrowserGroupIds=()=>get('#task-schedule-browser-groups').ids;
  function draft(fields,plan) {
    for (const [id,key] of [['name','name'],['template','templateId'],['start','startTime'],['end','endTime']]) {
      get('#task-schedule-'+id).value=fields[key];
    }
    get('#task-schedule-enabled').checked=fields.enabled;
    get('#task-schedule-browser-groups').ids=fields.browserGroupIds;
    return view.readForm(plan);
  }
  return {view,get,draft,context};
}

const sample={name:'晚间',templateId:'001',browserGroupIds:['03','2'],startTime:'23:00',endTime:'02:00',enabled:false};

test('schedule modal binds live defaults and dismisses only eligible events',()=>{
  const nodes=new Map();
  function target(){return {addEventListener(type,handler){this[type]=handler;}};}
  const document=target();
  document.querySelector=selector=>{
    if(!nodes.has(selector)) nodes.set(selector,target());
    return nodes.get(selector);
  };
  const context=createContext({workbenchModule,TextDecoder,document,busy:false});
  const view=runInContext(bindings+'\nworkbenchRules.scheduleEditor',context);
  const modal=document.querySelector('#task-schedule-modal');
  view.bindModal(modal);
  assert.equal(document.querySelector('#task-schedule-start').value,'09:00');
  assert.equal(document.querySelector('#task-schedule-end').value,'11:00');
  assert.equal(document.querySelector('#task-schedule-enabled').checked,true);
  for(const [target,type,event] of [
    [modal,'click',{target:modal}],[document,'keydown',{key:'Escape'}],
    ...['cancel-task-schedule','close-task-schedule-modal'].map(id=>[document.querySelector('#'+id),'click',{}]),
  ]){
    modal.hidden=false;
    context.busy=true;target[type](event);assert.equal(modal.hidden,false);
    context.busy=false;target[type](event);assert.equal(modal.hidden,true);
  }
  modal.hidden=false;
  modal.click({target:{}});
  document.keydown({key:'Enter'});
  assert.equal(modal.hidden,false);
});

test('schedule template picker retains ordered duplicates, exact IDs and missing selections',()=>{
  const field={replaceChildren(...items){this.items=items;}};
  class Option {
    constructor(label,value){this.label=label;this.value=value;}
  }
  const view=runInContext(bindings+'\nworkbenchRules.scheduleEditor',createContext({
    workbenchModule,TextDecoder,Option,document:{querySelector:()=>field},
  }));
  const templates=[{id:1,name:'<甲>'},{id:'1',name:'乙'},{id:'01',name:'零一'}];
  const rows=[['','请选择已保存的模板'],['1','<甲>'],['1','乙'],['01','零一']];
  for(const selected of ['','01','1','001']){
    view.templateChoices(templates,selected);
    assert.deepEqual(field.items.map(item=>[item.value,item.label]),
      selected==='001' ? [...rows,['001','模板已失效']] : rows);
    assert.equal(field.value,selected);
  }
  view.templateChoices([],'');
  assert.deepEqual(field.items.map(item=>[item.value,item.label]),rows.slice(0,1));
});

test('schedule cards preserve classes, accessible labels, legacy null text and literal user data',()=>{
  const nodes=new Map(), classes=new Map();
  const row={classList:{toggle:(name,value)=>classes.set(name,value)},querySelector(selector){
    if(!nodes.has(selector)) nodes.set(selector,{
      setAttribute(k,v){this[k]=v;},replaceWith(node){this.replacement=node;},
    });
    return nodes.get(selector);
  }};
  const view=runInContext(bindings+'\nworkbenchRules.scheduleEditor',createContext({
    workbenchModule,TextDecoder,document:{createTextNode:value=>({value})},
  }));
  const state={label:'等待开始',running:false,disabled:false,problem:false};
  view.renderCard(row,{name:'{windows}',enabled:true,startTime:'09:00',endTime:'11:00',
    groupIds:[2,'甲'],templateName:'<测试>',liveWindowCount:'02'},state);
  const get=selector=>row.querySelector(selector);
  assert.equal(get('input')['aria-label'],'{windows} 启用开关');
  assert.equal(get('input').checked,true);
  assert.equal(get('strong').textContent,'{windows}');
  assert.equal(get('.schedule-sidebar-card__meta').textContent,'09:00–11:00 · 每天');
  assert.equal(get('.schedule-sidebar-card__meta + .schedule-sidebar-card__meta').textContent,'2、甲 · <测试>');
  assert.equal(get('.schedule-card__state').textContent,'等待开始 · 02 个窗口');
  assert.equal(get('.schedule-card__problem').replacement.value,'null');
  nodes.clear();
  view.renderCard(row,{browserGroupNames:[],groupIds:['旧分组'],liveWindowCount:0,message:'<&>'},{...state,disabled:true,problem:true});
  assert.equal(get('.schedule-sidebar-card__meta + .schedule-sidebar-card__meta').textContent,'分组已失效 · 模板已失效');
  assert.equal(get('.schedule-card__state').textContent,'等待开始');
  assert.equal(get('.schedule-card__state').title,'<&>');
  assert.equal(get('.schedule-card__problem').textContent,'<&>');
  assert.equal(get('.schedule-sidebar-card__meta').textContent,'undefined–undefined · 每天');
  assert.equal(get('strong').textContent,'');
  assert.deepEqual([...classes],[['is-running',false],['is-disabled',true]]);

  const unusual = '分组\ud800';
  view.renderCard(row,{name:unusual,browserGroupNames:[unusual,null,0],templateName:'模板'},state);
  assert.equal(get('strong').textContent,unusual);
  assert.equal(get('.schedule-sidebar-card__meta + .schedule-sidebar-card__meta').textContent,unusual+'、、0 · 模板');
});

test('schedule groups retain first position, last label and unavailable selected IDs',()=>{
  const nodes=new Map();
  const get=id=>{
    if(!nodes.has(id)) nodes.set(id,{replaceChildren(...items){this.items=items;}});
    return nodes.get(id);
  };
  const view=runInContext(bindings+'\nworkbenchRules.scheduleEditor',createContext({
    workbenchModule,TextDecoder,document:{querySelector:s=>get(s.slice(1))},ZUI:{Checkbox:props=>({...props})},
  }));
  const catalog=[{id:2,name:'旧'},{id:'01',name:'甲'},{id:'2',name:'新'}];
  const list=get('task-schedule-browser-groups'),empty=get('task-schedule-no-groups');
  view.groupChoices([],catalog,['01','404','404',7]);
  assert.deepEqual(list.items.map(v=>[v.value,v.label,v.checked]),[
    ['2','新',false],['01','甲',true],['404','分组 #404 不可用',true],
    ['7','分组 #7 不可用',true],
  ]);
  view.groupChoices([{id:'9',name:'实时'}],catalog,[]);
  assert.deepEqual(list.items.map(v=>[v.value,v.label,v.checked]),[['9','实时',false]]);
  assert.equal(empty.hidden,true);
  view.groupChoices([],[],[]);
  assert.equal(empty.hidden,false);
});

test('schedule validation retains required-field precedence and permits an overnight period',()=>{
  const {draft,get}=editor();
  for (const patch of [{name:''},{templateId:''},{browserGroupIds:[]},{startTime:''},{endTime:''}]) {
    assert.equal(draft({...sample,endTime:'23:00',...patch}),null);
    assert.equal(get('#task-schedule-error').textContent,'请填写名称、分组、模板及起止时间');
  }
  assert.equal(draft({...sample,endTime:'23:00'}),null);
  assert.equal(get('#task-schedule-error').textContent,'开始时间和结束时间不能相同');
  assert.deepEqual({...draft(sample)},sample);
});

test('schedule submission trims the name and validates only the first exact template match',()=>{
  const {draft,get,context}=editor(),seen=[];
  context.availableTemplates=[{id:1,name:'数字',payload:'valid'},{id:'001',name:'<模板>',payload:'invalid'},{id:'001',name:'重复',payload:'valid'}];
  context.templateObject=value=>value;
  context.validateTemplateConfig=value=>{seen.push(value);return value==='invalid'?'配置错误':'';};
  assert.equal(draft({...sample,name:'　 '}),null);
  assert.deepEqual(seen,[]);
  assert.equal(draft(sample),null);
  assert.equal(get('#task-schedule-error').textContent,'<模板>：配置错误');
  assert.deepEqual({...draft({...sample,name:'　晚间　',templateId:'1'})},{...sample,templateId:'1'});
  assert.equal(get('#task-schedule-error').hidden,true);
  assert.deepEqual({...draft({...sample,templateId:'过期'})},{...sample,templateId:'过期'});
  assert.deepEqual(seen,['invalid','valid']);
});

test('schedule edits carry the existing revision and keep enablement out of the update',()=>{
  const {view,get,draft}=editor();
  view.load({name:'原计划',startTime:'',enabled:false});
  assert.equal(get('#task-schedule-editor-title').textContent,'编辑定时任务');
  assert.equal(get('#task-schedule-start').value,'');
  assert.equal(get('#task-schedule-end').value,'11:00');
  assert.equal(get('#task-schedule-create-enabled').hidden,true);
  const {enabled,...rest}=sample;
  assert.deepEqual({...draft(sample,{id:9,revision:0})},{id:9,revision:0,...rest});
  view.load();
  assert.equal(get('#task-schedule-editor-title').textContent,'新增定时任务');
  assert.equal(get('#task-schedule-start').value,'09:00');
  assert.equal(get('#task-schedule-enabled').checked,true);
});

test('older group lookups cannot replace the current editor choices or expire the new session',async()=>{
  const pending=[],notices=[];
  const context=createContext({workbenchModule,TextDecoder,notices, showAuth:()=>notices.push('auth'),
    window:{mygo:{call:()=>new Promise(resolve=>pending.push(resolve))}}});
  const run=code=>runInContext(code,context);
  run(bindings);
  run(readFileSync(source('../../web/core-bridge.js'),'utf8'));
  run('authenticated=true; renderScheduleBrowserGroupChoices=()=>{};showToast=msg=>notices.push(msg);');
  for (const reply of [{code:200,data:[{id:1}]},{code:401}]) {
    const old=run('refreshScheduleBrowserGroups()'), current=run('refreshScheduleBrowserGroups()');
    pending.pop()({code:200,data:[{id:2}]}); await current;
    pending.pop()(reply); await old;
    assert.equal(run('scheduleBrowserGroups[0].id'),2);
    assert.deepEqual(notices,[]);
  }
});

test('a retired save cannot close the next editor or release its submit button',async()=>{
  const fields=new Map(),pending=[],saved=[],errors=[];
  const get=id=>{
    if (!fields.has(id)) fields.set(id,{value:'',listeners:{},disabled:false,
      addEventListener(type,fn){this.listeners[type]=fn;},replaceChildren(){},querySelectorAll(){return [];}});
    return fields.get(id);
  };
  const timers=[];
  const context=createContext({workbenchModule,TextDecoder,clearTimeout(){},setTimeout:(_callback,delay)=>timers.push(delay),saved,errors,
    document:{getElementById:get,querySelector:s=>get(s.slice(1)),addEventListener(){}},
    window:{mygo:{call:(...args)=>new Promise(resolve=>pending.push({args,resolve}))}},
    showAuth:()=>errors.push('expired')});
  get('schedule-card-view').content={querySelectorAll:()=>[]};
  const run=code=>runInContext(code,context);
  run(bindings);
  run(readFileSync(source('../../web/core-bridge.js'),'utf8'));
  run(`authenticated=true;
    closeTaskScheduleEditorModal=()=>saved.push('closed');
    editTaskSchedule=()=>{};renderTaskSchedules=()=>saved.push('rendered');
    selectedScheduleBrowserGroupIds=()=>['03'];showToast=()=>{};
    workbenchRules.scheduleEditor.mount(get('task-schedules'),get('task-schedule-modal'));`);
  const button=get('save-button');
  const submit=()=>get('task-schedule-form').listeners.submit({preventDefault(){},submitter:button});
  get('task-schedule-name').value='计划'; get('task-schedule-template').value='1';
  submit();
  submit();
  assert.equal(pending.length,1);
  run('authenticated=false; ZApp.runResets(); authenticated=true');
  saved.length=0;
  submit();
  assert.equal(pending.length,2);
  pending[0].resolve({code:401}); await new Promise(r=>setImmediate(r));
  assert.deepEqual(saved,[]);
  assert.deepEqual(errors,[]);
  assert.equal(button.disabled,true);
  assert.equal(run('busy'),true);
  pending[1].resolve({code:500,message:'保存失败 <&>'}); await new Promise(r=>setImmediate(r));
  assert.deepEqual(saved,[]);
  assert.equal(get('task-schedule-error').textContent,'保存失败 <&>');
  assert.equal(button.disabled,false);
  assert.equal(run('busy'),false);
  const stalePoll=run('refreshTaskSchedules()');
  submit();
  assert.equal(get('task-schedule-error').textContent,'');
  assert.equal(pending[2].args[1],'listTaskSchedules');
  assert.equal(pending[3].args[1],'saveTaskSchedule');
  pending[3].resolve({code:200,data:[]}); await new Promise(r=>setImmediate(r));
  pending[2].resolve({code:401}); await stalePoll;
  assert.deepEqual(saved,['closed','rendered']);
  assert.deepEqual(errors,[]);
  assert.deepEqual(timers,[5000]);
  assert.equal(button.disabled,false);
  assert.equal(run('busy'),false);
});

test('the save command preserves legacy group comparisons and matches the exact plan ID',async()=>{
  const pending=[], notices=[], submit={};
  const context=createContext({workbenchModule,TextDecoder,busy:false,authenticated:true,submit,
    document:{querySelector:()=>null},get:()=>({hidden:false}),clearTimeout(){},setTimeout:()=>1,
    invoke:(...args)=>new Promise(resolve=>pending.push({args,resolve})),showToast:(...args)=>notices.push(args),
  });
  runInContext(bindings,context);
  runInContext(`closeTaskScheduleEditorModal=()=>{};editTaskSchedule=()=>{};renderTaskSchedules=()=>{};
    taskSchedulePlans=[{id:'17',state:'idle'},{id:17,state:'running',browserGroupIds:['03',2],templateId:1},
      {id:17,state:'idle'}];`,context);
  const send=groups=>runInContext(`workbenchRules.scheduleEditor.save({id:17,revision:0,templateId:'1',
    browserGroupIds:${JSON.stringify(groups)}},{id:17},submit)`,context);
  const same=send(['03','2']);
  assert.equal(pending[0].args[0],'saveTaskSchedule');
  assert.equal(pending[0].args[1].revision,0);
  assert.equal(submit.disabled,true);
  pending[0].resolve([{id:'17',state:'idle'},{id:17,state:'running'}]);
  await same;
  assert.equal(submit.disabled,false);
  const sameSerializedGroups=send(['03,2']);
  pending[1].resolve([{id:17,state:'running'}]);
  await sameSerializedGroups;
  const changed=send(['2','03']);
  pending[2].resolve([{id:17,state:'running'}]);
  await changed;
  assert.deepEqual(notices,[['已保存，当前执行已改用新的结束时间',false],
    ['已保存，当前执行已改用新的结束时间',false],['已保存，已按新配置重启当前执行',false]]);
});

test('the plan switch recovers its current value when blocked or when the request fails',async()=>{
  const requests=[], notices=[], errors=[];
  let inFlight;
  const context=createContext({workbenchModule,TextDecoder,authenticated:true,busy:true,
    invoke:(...args)=>new Promise((_resolve,reject)=>requests.push({args,reject})),
    run:(_button,_status,work)=>{inFlight=work().catch(error=>errors.push(error));return inFlight;},
    showToast:message=>notices.push(message),
  });
  const view=runInContext(bindings+'\nworkbenchRules.scheduleEditor',context);
  const button=()=>({addEventListener(name,listener){this[name]=listener;}});
  const toggle=button();
  const row={querySelector:()=>toggle,querySelectorAll:()=>[button(),button()]};
  view.bindCard(row,{id:'017',enabled:true},{running:true},0n);
  toggle.checked=false;
  toggle.change();
  assert.equal(toggle.checked,true);
  assert.deepEqual(requests,[]);
  assert.deepEqual(notices,[]);
  context.busy=false;
  toggle.checked=false;
  toggle.change();
  assert.equal(requests[0].args[0],'setTaskScheduleEnabled');
  assert.deepEqual({...requests[0].args[1]},{id:'017',enabled:false});
  const failure=new Error('synthetic failure');
  requests[0].reject(failure);
  await inFlight;
  assert.equal(toggle.checked,true);
  assert.deepEqual(errors,[failure]);
  assert.deepEqual(notices,['已关闭定时任务，正在停止当前执行']);
});

test('Rust schedules one active save and only its owner can finish it',()=>{
  const controls=[], notices=[], errors=[];
  let acquisitions=0;
  const imports=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  imports.schedule_save_release=refresh=>controls.push(Boolean(refresh));
  imports.schedule_save_acquire=()=>{acquisitions++;};
  imports.schedule_save_error=(p,n,original)=>errors.push([
    new TextDecoder().decode(new Uint8Array(ui.memory.buffer,p,n)),!!original,
  ]);
  imports.schedule_save_render=(p,n,warning)=>notices.push([
    new TextDecoder().decode(new Uint8Array(ui.memory.buffer,p,n)),Boolean(warning),
  ]);
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view:imports});
  const first=ui.schedule_save_begin(false,false,true);
  assert.notEqual(first,0n);
  assert.equal(ui.schedule_save_begin(false,false,true),0n);
  assert.equal(ui.schedule_save_current(first,false),0);
  ui.schedule_session_reset();
  assert.deepEqual(controls,[false]);
  assert.equal(ui.schedule_save_begin(true,false,true),0n);
  const second=ui.schedule_save_begin(false,true,false);
  assert.equal(acquisitions,2);
  ui.schedule_save_failed(first,true,true);
  ui.schedule_save_failed(second,false,true);
  assert.deepEqual(errors,[]);
  ui.schedule_save_failed(second,true,false);
  assert.deepEqual(errors,[['定时任务保存失败',false]]);
  ui.schedule_save_success(first,true,true,false);
  ui.schedule_save_success(second,false,true,false);
  assert.deepEqual(notices,[]);
  ui.schedule_save_finish(first);
  assert.equal(ui.schedule_save_current(second,true),1);
  ui.schedule_save_success(second,true,true,false);
  assert.deepEqual(notices,[['已保存，已按新配置重启当前执行',false]]);
  ui.schedule_save_finish(second);
  ui.schedule_save_finish(second);
  assert.deepEqual(controls,[false,true]);
});

test('schedule selection retains input order and duplicate ids, and updates counts before presenting rows',()=>{
  const fields=new Map();
  const document={querySelector(id){if(!fields.has(id)) fields.set(id,{setAttribute(k,v){this[k]=v;},classList:{toggle(){}}});return fields.get(id);}};
  const view=runInContext(bindings+'\nworkbenchRules.scheduleEditor',createContext({TextDecoder,document,workbenchModule}));
  const plans=[{id:1,state:'completed'},{id:1,state:'starting',message:'执行失败'},
    {id:2,state:'stopping'},{id:2,state:'error',enabled:true},{id:1,state:'running'}];
  function rows(plans,error=false){
    const output=[];
    view.message(true,error?'读取失败':'');
    view.eachVisible(plans,(plan,card)=>{
      assert.equal(fields.get('[data-schedule-filter="all"]').textContent,'全部 ('+plans.length+')');
      output.push([plans.indexOf(plan),card.label,card.problem]);
    });
    return output;
  }
  assert.deepEqual(rows(plans),[[0,'未启用',false],[1,'启动中',true],[2,'停止中',false],[3,'异常',false],[4,'运行中',false]]);
  const button={dataset:{scheduleFilter:'running'},addEventListener(type,fn){this[type]=fn;}};
  let changes=0;
  view.bindFilters({querySelectorAll:()=>[button]},()=>changes++);
  button.click();button.click();assert.equal(changes,1);
  assert.deepEqual(rows(plans),[[1,'启动中',true],[2,'停止中',false],[4,'运行中',false]]);
  assert.equal(fields.get('[data-schedule-filter="running"]').textContent,'运行中 (3)');
  assert.deepEqual(rows([],true),[]);
  assert.equal(fields.get('#task-schedules-empty').hidden,true);
  rows([]);assert.equal(fields.get('#task-schedules-empty').hidden,false);
});

test('schedule loading errors suppress only the list empty state and form errors preserve literal text',()=>{
  const {view,get}=editor();
  view.message(true,'载入失败 <&>\ud800');
  assert.equal(get('#task-schedules-error').hidden,false);
  assert.equal(get('#task-schedules-error-text').textContent,'载入失败 <&>\ud800');
  view.message(false,'表单错误');
  assert.equal(get('#task-schedule-error').textContent,'表单错误');
  view.message(true,'');
  assert.equal(get('#task-schedules-error').hidden,true);
  assert.equal(get('#task-schedule-error').hidden,false);
});

test('group reads discard stale successes and errors without starting another read on reset',()=>{
  const reads=[],events=[];
  const imports=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  imports.schedule_fetch_groups=(id,p,n)=>reads.push([id,new TextDecoder().decode(new Uint8Array(ui.memory.buffer,p,n))]);
  imports.schedule_group_error=()=>events.push('error');
  imports.schedule_update_groups=()=>events.push('update');
  imports.schedule_paint_groups=()=>events.push('paint');
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view:imports});
  ui.schedule_group_read();
  ui.schedule_session_reset();
  ui.schedule_group_read();
  const [[first],[latest]]=reads;
  ui.schedule_group_result(first,true,false);
  ui.schedule_group_result(first,true,true);
  ui.schedule_group_result(latest,false,false);
  ui.schedule_group_result(latest,true,false);
  assert.deepEqual(reads.map(read=>read[1]),['listBrowserGroups','listBrowserGroups']);
  assert.deepEqual(events,['update','paint']);
});

test('schedule polling keeps the five-second cadence while busy and retires outstanding reads on navigation',()=>{
  const delays=[], reads=[];
  const imports=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  imports.schedule_poll_timer=ms=>delays.push(ms);
  imports.schedule_poll_fetch=(id,p,n)=>reads.push([id,new TextDecoder().decode(new Uint8Array(ui.memory.buffer,p,n))]);
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view:imports});
  assert.equal(ui.schedule_poll_begin(false,false),0);
  assert.equal(ui.schedule_poll_begin(true,false),1); const old=ui.schedule_poll_version();
  assert.ok(old>0n);
  assert.equal(ui.schedule_poll_begin(true,true),0);
  assert.equal(ui.schedule_poll_current(old,true),0);
  assert.deepEqual(delays,[0,0,0,5000]);
  assert.equal(ui.schedule_poll_begin(true,false),1); const current=ui.schedule_poll_version();
  assert.deepEqual(reads,[[old,'listTaskSchedules'],[current,'listTaskSchedules']]);
  assert.equal(ui.schedule_poll_current(current,false),0);
  assert.equal(ui.schedule_poll_current(current,true),1);
  ui.schedule_poll_finish(old,true);
  assert.equal(delays.at(-1),0);
  ui.schedule_poll_finish(current,true);assert.equal(delays.at(-1),5000);
  ui.schedule_poll_invalidate();
  assert.equal(ui.schedule_poll_current(current,true),0);
});

test('schedule card problem flag detects 失败 in Rust and Escape key closes modal only when idle',()=>{
  const {view,get,context}=editor();
  const seen=[];
  view.eachVisible([
    {state:'waiting',enabled:true,message:'同步失败：超时'},
    {state:'waiting',enabled:true,message:'已就绪'},
    {state:'waiting',enabled:true,message:123},
  ],(plan,state)=>seen.push([plan.message,state.problem]));
  assert.deepEqual(seen,[['同步失败：超时',true],['已就绪',false],[123,false]]);
  const listeners={};
  context.document.addEventListener=(ev,fn)=>{listeners[ev]=fn;};
  const modal=get('#task-schedule-modal');
  modal.hidden=false;
  view.bindModal(null);
  context.busy=true;
  listeners.keydown({key:'Escape'});
  assert.equal(modal.hidden,false);
  context.busy=false;
  listeners.keydown({key:'Enter'});
  assert.equal(modal.hidden,false);
  listeners.keydown({key:'Escape'});
  assert.equal(modal.hidden,true);
});
