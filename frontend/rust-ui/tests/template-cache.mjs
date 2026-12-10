import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';
import {createContext,runInContext} from 'node:vm';
import {bindings,source,workbenchModule} from './wasm-fixture.mjs';

function fixture(extraIds=[]) {
  const storage=new Map(),pending=[],alerts=[];
  let confirm;
  const nodes=new Map(['template-payload','template-editor-title',...extraIds].map(id=>[id,{focus(){},select(){}}]));
  const context=createContext({TextDecoder,workbenchModule,document:{
    getElementById:id=>nodes.get(id),querySelector:key=>nodes.get(key.slice(1)),
  },localStorage:{getItem:key=>storage.get(key) ?? null,setItem:(key,val)=>storage.set(key,val)},
  window:{mygo:{call:(...args)=>new Promise((resolve,reject)=>pending.push({args,resolve,reject}))}},
  ZUI:{confirm:()=>new Promise(resolve=>{confirm=resolve;})},
  showAuth:msg=>alerts.push(msg)});
  const run=code=>runInContext(code,context);
  run(bindings);
  run(readFileSync(source('../../web/core-bridge.js'),'utf8'));
  run("workbenchRules.shell.startPage('templates')");
  run("authenticated=true;templateCacheKey='cache';templateValueChanged=()=>{};renderTemplates=rows=>{availableTemplates=rows;};");
  return {run,storage,pending,alerts,confirm:value=>confirm(value)};
}

test('fresh template defaults and legacy lottery backfill keep field shapes and saved overrides',()=>{
  const {run}=fixture();
  const fresh=JSON.parse(run("JSON.stringify(defaultTemplateConfig('redBag'))"));
  assert.deepEqual(fresh.taskType,{value:'redBag',label:'任务类型（福袋、红包）'});
  assert.equal(fresh.taskModelVersion,5);
  assert.deepEqual(fresh.redBagSubTypes.value,['common_diamond','heart_diamond','like_diamond']);
  assert.deepEqual(fresh.redBagSingleAverageFilter,{enabled:true,value:5,max:null,label:'红包单份均值范围'});
  assert.deepEqual(fresh.secondInspect,{enabled:true,free:0.05,paid:0.05,label:'二次检查'});
  run("const legacy={extension:{old:true},smallLimitOnlineTotal:null,lotteryRange:false,hitRate:{value:0},bagMixPattern:undefined}; workbenchRules.templateDialog.fillLotteryDefaults(legacy)");
  const legacy=JSON.parse(run('JSON.stringify(legacy)'));
  assert.deepEqual(legacy.extension,{old:true});
  assert.equal(legacy.smallLimitOnlineTotal,null);assert.equal(legacy.lotteryRange,false);
  assert.deepEqual(legacy.hitRate,{value:0});assert.equal(legacy.bagMixPattern.value,'FFFP');
  assert.equal('redBagRange' in legacy,false);
  run("legacy.bagMixPattern.value='F'");
  assert.equal(run("defaultTemplateConfig().bagMixPattern.value"),'FFFP');
});

test('cache keeps safe positive numeric IDs and revisions, own payloads and unknown metadata',()=>{
  const {run,storage}=fixture();
  const base={id:1,revision:2,name:'',payload:null,extra:'原样'};
  for (const text of ['', '{}','null','not json']) {
    storage.set('cache',text);
    assert.equal(run('readTemplateCache().length'),0);
  }
  const max=Number.MAX_SAFE_INTEGER;
  storage.set('cache',JSON.stringify([base,null,false,[],{...base,id:'1'},{...base,id:0},{...base,id:1.1},
    {...base,revision:max+1},{...base,name:null},{id:1,name:'a',revision:1},{...base,id:max,revision:max}]));
  assert.deepEqual(JSON.parse(run('JSON.stringify(readTemplateCache())')),[base,{...base,id:max,revision:max}]);
});

test('template cache reads skip storage without an account and recover after unavailable storage',()=>{
  const {run,storage}=fixture();
  storage.set('next',JSON.stringify([{id:3,revision:1,name:'当前',payload:null}]));
  run(`const read=localStorage.getItem;let reads=0;
    localStorage.getItem=key=>{reads++;if(key==='offline') throw new Error('unavailable');return read(key)};
    templateCacheKey=undefined;`);
  assert.equal(run('readTemplateCache().length'),0);
  assert.equal(run('reads'),0);
  assert.equal(run("templateCacheKey='offline';readTemplateCache().length"),0);
  assert.equal(run("templateCacheKey='next';readTemplateCache()[0].name"),'当前');
  assert.equal(run('reads'),2);
});

test('refresh preserves just the selected dirty payload and clones the server snapshot independently',()=>{
  const {run}=fixture();
  run(`const first={id:1,name:'A',payload:{old:1}},second={id:2,name:'B',payload:{old:2}};
    availableTemplates=[first,second];editTemplate(first);
    updateStructuredTemplate(c=>{c.draft=true;});rememberEditorInTemplate();
    const server=[{id:2,name:'B',revision:4,payload:{new:[2]}},{id:1,name:'A',revision:3,payload:{new:[1]}}];
    const merged=normalizeLoadedTemplates(server);`);
  assert.equal(run('merged[1].payload===availableTemplates[0].payload'),true);
  assert.equal(run('merged[1].payload.draft'),true);
  assert.equal(run('merged[1].savedPayload.new[0]'),1);
  run('merged[0].payload.new[0]=99;merged[1].savedPayload.new[0]=88;');
  assert.equal(run('merged[0].savedPayload.new[0]'),2);
  assert.equal(run('server[1].payload.new[0]'),1);
});

test('retired list reads cannot replace the current list, cache or session',async()=>{
  const {run,storage,pending,alerts}=fixture();
  for(const stale of [{code:200,data:[{id:1,name:'旧',revision:1,payload:{}}]},{code:401}]) {
    const old=run('refreshTemplatesWithCache()'),next=run('refreshTemplatesWithCache()');
    pending[1].resolve({code:200,data:[{id:2,name:'新',revision:2,payload:{}}]});
    assert.equal(await next,true);
    pending[0].resolve(stale);
    assert.equal(await old,undefined);
    assert.equal(JSON.parse(storage.get('cache'))[0].id,2);
    assert.equal(run('availableTemplates[0].id'),2);
    assert.deepEqual(alerts,[]);
    pending.length=0;
  }
});

test('editor keeps separate snapshots and writes drafts only to the first strict ID match',()=>{
  const {run}=fixture();
  run(`const nested={list:[1]},first={id:4,payload:nested},duplicate={id:4,payload:{}};
    availableTemplates=[{id:'4'},first,duplicate];
    editTemplate(duplicate);
    get('template-payload').value='{"draft":true}';
    rememberEditorInTemplate();`);
  assert.equal(run('availableTemplates[1]===editingTemplate && availableTemplates[2]===duplicate'),true);
  assert.equal(run('availableTemplates[0].payload'),undefined);
  run("get('template-payload').value='bad'; const before=editingTemplate; rememberEditorInTemplate()");
  assert.equal(run('editingTemplate===before'),true);
  run('busy=true;selectTemplate(first)');
  assert.equal(run('editingTemplate===before'),true);
  run('busy=false;selectTemplate(first);editingTemplate.payload.list[0]=9');
  assert.equal(run('nested.list[0]'),1);
  assert.equal(run('editingTemplate.savedPayload.list[0]'),1);
  assert.equal(run('templateStore.dirty'),false);
  run('editTemplate({savedPayload:false,payload:nested})');
  assert.equal(run('editingTemplate.savedPayload.taskModelVersion'),5);
  assert.equal(run('templateStore.dirty'),true);
  run('editTemplate({savedPayload:nested,payload:null})');
  assert.equal(run('editingTemplate.payload.list[0]'),1);
  assert.equal(run('editingTemplate.payload.list!==editingTemplate.savedPayload.list'),true);
});

test('an editor save retired during the request cannot update the new session or sync the discarded draft',async()=>{
  const f=fixture();
  f.run(`editingTemplate={id:7,revision:3,name:'旧模板'};
    get('template-payload').value='{"note":"draft"}';
    validateTemplateConfig=()=>'';
    submitTemplateEditor({preventDefault(){},submitter:{disabled:false}});`);
  const write=f.pending.shift();
  assert.equal(write.args[1],'saveTemplate');
  assert.deepEqual(JSON.parse(JSON.stringify(write.args[2])),{id:7,revision:3,name:'旧模板',payload:{note:'draft'}});
  f.run("templateStore.reset();editingTemplate={id:8,name:'当前账号'}");
  write.resolve({code:200,data:{id:7,revision:4}});
  await new Promise(setImmediate);
  assert.equal(f.pending.length,0);
  assert.equal(f.run('editingTemplate.id'),8);
});

test('confirming deletion after a new login with the same cache key cannot submit the old operation',async()=>{
  const f=fixture();
  f.run("editingTemplate={id:1,name:'旧'};availableTemplates=[editingTemplate,{id:2}];");
  const action=f.run('deleteCurrentTemplate()');
  f.run('templateStore.reset()');
  f.confirm(true);
  await action;
  assert.equal(f.pending.length,0);
});

test('confirmed deletion removes strict ID matches and clears only references to the deleted template',async()=>{
  const f=fixture();
  f.run(`const link=value=>({custom:true,cycleRestTaskTemplateId:{label:'休息模板',value}});
    const source={id:7,name:'旧',reference:'ref',aliases:['💎','',11]};
    const keep={id:'7',payload:link(7),savedPayload:link('💎')};
    const legacy={id:8,payload:link('11'),savedPayload:link('ref')};
    availableTemplates=[source,keep,{...source},legacy,{id:9,payload:null}];
    editingTemplate=source;
    updateTemplateList=rows=>{availableTemplates=rows};
    const replacements=[];
    globalThis.replaceDeletedTaskWindowTemplate=(...args)=>replacements.push(args);
    showToast=()=>{};`);
  const action=f.run('deleteCurrentTemplate()');
  f.confirm(true);
  await action;
  assert.equal(f.pending.length,1);
  f.pending[0].resolve({code:200});
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(JSON.parse(f.run('JSON.stringify(availableTemplates.map(t=>t.id))')),['7',8,9]);
  assert.deepEqual(JSON.parse(f.run('JSON.stringify(replacements)')),[[7,'7']]);
  assert.equal(f.run('selectedTemplateId'),'7');
  for(const key of ['payload','savedPayload']) {
    assert.deepEqual(JSON.parse(f.run('JSON.stringify(availableTemplates[0].'+key+')')),
      {custom:true,cycleRestTaskTemplateId:{label:'休息模板',value:''}});
  }
  assert.equal(f.run('availableTemplates[1].payload===legacy.payload'),true);
  assert.equal(f.run('availableTemplates[1].savedPayload.cycleRestTaskTemplateId.value'),'');
  assert.equal(f.run('keep.payload.cycleRestTaskTemplateId.value'),7);
  assert.equal(f.run('keep.savedPayload.cycleRestTaskTemplateId.value'),'💎');
  assert.equal(f.run('availableTemplates[2].payload'),null);
});

test('a retired template action cannot unlock a newer operation or display its failure',async()=>{
  const {run}=fixture();
  run(`const btn={disabled:false},notices=[];
    let finish,fail;
    showToast=m=>notices.push(m);
    const old=runTemplateAction(btn,templateSessionGuard(),()=>new Promise((_,reject)=>{fail=reject}));
    templateStore.reset();
    const next=runTemplateAction(btn,templateSessionGuard(),()=>new Promise(resolve=>{finish=resolve}));
    fail(Error('stale'));`);
  await run('old');
  assert.equal(run('btn.disabled && busy'),true);
  assert.equal(run('notices.length'),0);
  run('finish()');
  await run('next');
  assert.equal(run('btn.disabled || busy'),false);
});

test('saving a template waits for the list reload before reporting the runtime sync result',async()=>{
  for(const failed of [false,true]) {
    const {run,pending}=fixture();
    run(`const button={}, events=[], notices=[];
      editingTemplate={id:7,name:'已保存',revision:4,savedPayload:{rounds:1}};
      get('template-payload').value='{"rounds":2}';
      validateTemplateConfig=()=>'';
      templateStore.commit=(kind,record)=>events.push([kind,record.revision,record.savedPayload.rounds]);
      updateTemplateList=(rows,fromRead)=>events.push(['read',rows.length,fromRead]);
      globalThis.refreshLiveLotteryTask=()=>events.push('live');
      showToast=(message,error)=>notices.push([message,error]);
      workbenchRules.templateDialog.saveEditor(button);`);
    const take=()=>pending.shift();
    const save=take();
    assert.equal(save.args[1],'saveTemplate');
    assert.deepEqual(JSON.parse(JSON.stringify(save.args[2])),{id:7,revision:4,name:'已保存',payload:{rounds:2}});
    save.resolve({code:200,data:{id:7,revision:5,name:'已保存'}});
    await new Promise(setImmediate);
    const config=take(),sync=take();
    assert.equal(config.args[1],'setValue');
    assert.equal(config.args[2].key,'douyin_lottery_config');
    config.resolve({code:200});
    assert.equal(sync.args[1],'syncLiveTemplate');
    assert.deepEqual({...sync.args[2]},{templateId:7,boundTemplateRevision:5});
    if(failed) sync.reject(new Error('fixture offline'));
    else sync.resolve({code:200,data:{updated:[1,2]}});
    await new Promise(setImmediate);
    const read=take();
    assert.equal(read.args[1],'listTemplates');
    assert.equal(run('notices.length'),0);
    read.resolve({code:200,data:[]});
    await new Promise(setImmediate);
    const events=JSON.parse(run('JSON.stringify(events)'));
    const expected=[['save',5,2]];
    if(!failed) expected.push('live');
    assert.deepEqual(events,[...expected,['read',0,true]]);
    assert.deepEqual(JSON.parse(run('JSON.stringify(notices)')),[failed
      ? ['模板已保存，运行窗口同步失败：fixture offline',true]
      : ['任务模板保存成功，已同步 2 个任务窗口',false]]);
    assert.equal(run('busy || button.disabled'),false);
  }
});

test('creating a red-bag template submits the original defaults with an independent subtype array',async()=>{
  const {run,pending}=fixture(['template-dialog-name','template-dialog-confirm','template-dialog-type','template-dialog']);
  run(`const commits=[];
    templateStore.commit=(kind,row)=>commits.push([kind,row]);
    showToast=()=>{};
    templateDialog.open('create',false,null,true);
    get('template-dialog-name').value='  红包模板  ';
    const writing=confirmTemplateDialog({preventDefault(){}});`);
  const save=pending.shift();
  assert.equal(save.args[1],'saveTemplate');
  assert.equal(save.args[2].name,'红包模板');
  const payload=save.args[2].payload;
  assert.equal(JSON.stringify(payload),run("JSON.stringify(defaultTemplateConfig('redBag'))"));
  assert.notEqual(payload.redBagSubTypes.value,run("defaultTemplateConfig('redBag').redBagSubTypes.value"));
  save.resolve({code:200,data:{id:4,name:'红包模板',revision:1}});
  await run('writing');
  assert.equal(run('commits[0][0]'),'append');
  assert.equal(run('commits[0][1].savedPayload.taskType.value'),'redBag');
  assert.equal(run("get('template-dialog').hidden"),true);
});

test('renaming a template sends the saved payload and keeps the editor draft when syncing windows',async()=>{
  const {run,pending}=fixture(['template-dialog-name','template-dialog-confirm','template-dialog-type','template-dialog']);
  run(`const commits=[], notices=[];
    editingTemplate={id:7,name:'旧名',revision:4,savedPayload:{rounds:1}};
    get('template-payload').value='{"rounds":2}';
    templateStore.dirty=true;
    templateStore.commit=(kind,row)=>commits.push([kind,row]);
    showToast=message=>notices.push(message);
    templateDialog.open('rename',false,editingTemplate,false);
    get('template-dialog-name').value='新名';
    const writing=confirmTemplateDialog({preventDefault(){}});`);
  const save=pending.shift();
  assert.equal(save.args[1],'saveTemplate');
  assert.deepEqual(JSON.parse(JSON.stringify(save.args[2])),{id:7,revision:4,name:'新名',payload:{rounds:1}});
  save.resolve({code:200,data:{id:7,name:'新名',revision:5}});
  await new Promise(setImmediate);
  const sync=pending.shift();
  assert.equal(sync.args[1],'syncLiveTemplate');
  assert.deepEqual({...sync.args[2]},{templateId:7,boundTemplateRevision:5});
  assert.equal(run('notices.length'),0);
  sync.resolve({code:200,data:{updated:[]}});
  await run('writing');
  assert.equal(run('commits[0][0]'),'rename');
  assert.equal(run('commits[0][1].payload.rounds'),2);
  assert.equal(run('commits[0][1].savedPayload.rounds'),1);
  assert.equal(run('notices[0]'),'任务模板已重命名');
  assert.equal(pending.length,0);
});

test('template sync rejects a changed account before reading the response and refreshes queued windows',async()=>{
  const {run,pending,alerts}=fixture();
  run(`let liveRefreshes=0;globalThis.refreshLiveLotteryTask=()=>liveRefreshes++;
    const oldGuard=templateSessionGuard();`);
  const old=run('syncTemplateWithRunning({id:3,revision:1},oldGuard)');
  run("templateStore.reset();templateCacheKey='other'");
  pending.shift().resolve({code:401});
  assert.deepEqual({...await old},{});
  assert.deepEqual({...await run('syncTemplateWithRunning({id:3,revision:1},oldGuard)')},{});
  assert.equal(pending.length,0);
  assert.equal(run('liveRefreshes'),0);
  assert.deepEqual(alerts,[]);
  const current=run('syncTemplateWithRunning({id:3,revision:2},templateSessionGuard())');
  const result={queued:[7]};
  pending.shift().resolve({code:200,data:result});
  assert.strictEqual((await current).result,result);
  assert.equal(run('liveRefreshes'),1);
});

test('confirmed template changes preserve duplicate order and reopen the correct snapshot after normalization',()=>{
  const {run}=fixture();
  run(`const a={id:1,name:'old'},b={id:'1',name:'text'},c={id:1,name:'duplicate'};
    const incoming={id:1,name:'confirmed',payload:{v:2}};
    const states=[];
    updateTemplateList=rows=>{
      states.push([selectedTemplateId,templateStore.dirty,rows.map(row=>row.name)]);
      availableTemplates=rows.map(row=>({...row,name:row.name+'!'}));
    };
    const check=kind=>{
      selectedTemplateId=undefined; availableTemplates=[a,b,c]; templateStore.dirty=true;
      templateStore.commit(kind,incoming);return editingTemplate.name;
    };`);
  assert.equal(run("check('append')"),'old!');
  assert.equal(run("check('rename')"),'confirmed');
  assert.equal(run("check('save')"),'confirmed!');
  assert.deepEqual(JSON.parse(run('JSON.stringify(states)')),[
    [1,true,['old','text','duplicate','confirmed']],
    [1,true,['confirmed','text','confirmed']],
    [1,false,['confirmed','text','confirmed']],
  ]);
  run("availableTemplates=[b];templateStore.commit('save',incoming)");
  assert.equal(run('editingTemplate.name'),'confirmed');
});

test('a local update retires pending reads and refresh failures keep the existing cache',async()=>{
  const f=fixture();
  const old=f.run('refreshTemplatesWithCache()');
  f.run("updateTemplateList([{id:3,revision:1,name:'本地确认',payload:{label:'留存'}}])");
  f.pending.shift().resolve({code:200,data:[]});
  assert.equal(await old,undefined);
  const cached=f.storage.get('cache');
  const failure=f.run('refreshTemplatesWithCache()');
  f.pending.shift().reject(new Error('offline'));
  assert.equal(await failure,false);
  assert.equal(f.storage.get('cache'),cached);
  f.run('availableTemplates=[]');
  const emptyFailure=f.run('refreshTemplatesWithCache()');
  f.pending.shift().reject(new Error('offline'));
  await assert.rejects(emptyFailure,/offline/);
});

test('cancelling manual refresh or confirming after switching accounts keeps the current draft',async()=>{
  const f=fixture();
  f.run('templateStore.dirty=true');
  const cancelled=f.run('templateStore.refreshEditor()');
  f.confirm(false);
  await cancelled;
  assert.equal(f.pending.length,0);
  assert.equal(f.run('templateStore.dirty'),true);
  const retired=f.run('templateStore.refreshEditor()');
  f.run("templateCacheKey='next-account';templateStore.dirty=true");
  f.confirm(true);
  await retired;
  assert.equal(f.pending.length,0);
  assert.equal(f.run('templateStore.dirty'),true);
});

test('manual refresh reopens a strict match or the first row only for a current successful read',()=>{
  const {run}=fixture();
  run(`const opened=[],toasts=[];
    editTemplate=row=>opened.push(row.name);resetTemplate=()=>opened.push('reset');
    showToast=(msg,failed=false)=>toasts.push([msg,failed]);
    availableTemplates=[{id:'1',name:'first'},{id:1,name:'match'}];editingTemplate={id:1};
    templateStore.finishRefresh(false,true);templateStore.finishRefresh(true,undefined);
    templateStore.finishRefresh(true,false);templateStore.finishRefresh(true,true);
    editingTemplate={id:7};templateStore.finishRefresh(true,true);
    availableTemplates=[];templateStore.finishRefresh(true,true);
    editingTemplate=undefined;templateStore.finishRefresh(true,true);`);
  assert.deepEqual(JSON.parse(run('JSON.stringify(opened)')),['match','first','reset']);
  assert.deepEqual(JSON.parse(run('JSON.stringify(toasts)')),[
    ['模板同步失败，当前使用本地缓存',true],...Array(4).fill(['模板列表已更新',false]),
  ]);
});

test('list reads ignore a changed cache key and preserve the original failure for an unusable response',async()=>{
  const f=fixture();
  const prior=f.run('refreshTemplatesWithCache()');
  f.run("templateCacheKey='next'");
  f.pending.shift().resolve({code:200,data:[{id:1}]});
  assert.equal(await prior,undefined);
  assert.equal(f.storage.size,0);
  const malformed=()=> {
    const p=f.run('refreshTemplatesWithCache()');
    f.pending.shift().resolve({code:200,data:{}});
    return p;
  };
  await assert.rejects(malformed(),/templates.map is not a function/);
  f.run("availableTemplates=[{id:2}]");
  assert.equal(await malformed(),false);
  assert.equal(f.storage.size,0);
  f.run('availableTemplates=[]');
  const err=new Error('offline');
  const failure=f.run('refreshTemplatesWithCache()');
  f.pending.shift().reject(err);
  await assert.rejects(failure,e=>e===err);
});

test('a current 401 still expires the session, but a pre-logout read cannot expire a later login under the same key',async()=>{
  const f=fixture();
  f.run("const originalShow=showAuth;showAuth=msg=>{originalShow(msg);authenticated=false;templateStore.reset()};availableTemplates=[{id:1}];");
  const current=f.run('refreshTemplatesWithCache()');
  f.pending.shift().resolve({code:401});
  await assert.rejects(current,e=>e.code===401);
  assert.equal(f.run('authenticated'),false);
  f.run('authenticated=true');
  const old=f.run('refreshTemplatesWithCache()');
  f.run('templateStore.reset()');
  f.pending.shift().resolve({code:401});
  assert.equal(await old,undefined);
  assert.equal(f.run('authenticated'),true);
  assert.equal(f.alerts.length,1);
});
