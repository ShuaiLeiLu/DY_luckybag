import assert from 'node:assert/strict';
import test from 'node:test';
import {createContext,runInContext} from 'node:vm';
import {bindings,workbenchModule} from './wasm-fixture.mjs';

function fixture() {
  const nodes=new Map();
  const document={querySelector(key) {
    if (!nodes.has(key)) nodes.set(key,{value:'',dataset:{},classList:{toggle(){}},
      addEventListener(name,fn){this[name]=fn;},
      setAttribute(name,value){this[name]=value;},focus(){this.focused=true;},select(){this.selected=true;},
      replaceChildren(...options){this.options=options;}});
    return nodes.get(key);
  }};
  const Option=class { constructor(text,value) { this.text=text; this.value=value; } };
  document.getElementById=id=>document.querySelector('#'+id);
  document.addEventListener=(name,fn)=>{document[name]=fn;};
  document.querySelectorAll=selector=>[document.querySelector(selector)];
  const notices=[];
  const rules=runInContext(bindings+'\nworkbenchRules',createContext({workbenchModule,TextDecoder,document,Option,get:document.getElementById,
    showToast:(message,failed)=>notices.push([message,failed])}));
  const node=key=>document.querySelector(key);
  node('#template-card-view').content={firstElementChild:{cloneNode(){
    const fields=new Map();
    return {querySelector(key){
      if (!fields.has(key)) fields.set(key,{dataset:{},addEventListener(){}});
      return fields.get(key);
    }};
  }}};
  return {view:rules.templateDialog,store:rules.templateStore,node,notices,document};
}

test('dialog listeners honor backdrop identity, Escape, UTF-16 name edits and pending submissions',()=>{
  const {view,node,document}=fixture();
  view.bindEvents();
  const dialog=node('#template-dialog'), name=node('#template-dialog-name');
  view.open('create',false,undefined,false);
  name.value='新💎';name.input({currentTarget:name,target:name});
  assert.equal(node('#template-dialog-name-count').textContent,'3 / 30');
  const type=node('#templates [data-dialog-task-type]');
  type.dataset.dialogTaskType='redBag';type.click({currentTarget:type,target:type});
  assert.equal(node('#template-dialog-type').value,'redBag');
  dialog.click({currentTarget:dialog,target:name});
  document.keydown({currentTarget:document,target:name,key:'Enter'});
  assert.equal(dialog.hidden,false);
  const save=view.submitName(name.value,[],null,false);
  document.keydown({currentTarget:document,target:name,key:'Escape'});
  dialog.click({currentTarget:dialog,target:dialog});
  assert.equal(dialog.hidden,false);
  view.finish(save.token,false);
  dialog.click({currentTarget:dialog,target:dialog});
  assert.equal(dialog.hidden,true);
  view.open('create',false,undefined,false);
  document.keydown({currentTarget:document,target:name,key:'Escape'});
  assert.equal(dialog.hidden,true);
  name.value='hidden';
  document.keydown({currentTarget:document,target:name,key:'Escape'});
  assert.equal(name.value,'hidden');
});

test('template actions require a selection and preserve the final remaining template',()=>{
  const {view,node}=fixture();
  for(const busy of [true,false]) for(const selected of [true,false]) for(const size of [0,1,2]) {
    view.actions(busy,selected,size);
    for(const id of ['duplicate-template','rename-template','save-template','delete-template'])
      assert.equal(node('#'+id).disabled,busy || !selected || id==='delete-template' && size<=1);
  }
});

test('choice events retain legacy field shapes and ignore unchecked radios before updating the draft',()=>{
  const controls=new Map();
  const document={querySelectorAll(selector){
    const input={addEventListener(name,handler){this[name]=handler;}};
    controls.set(selector,input);return [input];
  }};
  const view=runInContext(bindings+'\nworkbenchRules.templateDialog',createContext({workbenchModule,TextDecoder,document}));
  const config={cycleRestType:{old:true},cycleRestTaskTemplateId:null,allowAdjustment:{extra:0}};
  let edits=0;
  view.bindChoices(write=>{edits++;write(config);});
  function change(selector,value,checked=true){
    const input=Array.from(controls).find(([key])=>key.includes(selector))[1];
    Object.assign(input,{value,checked,valueAsNumber:Number(value)});input.change();
  }
  change('template-rest-type','3',false);
  assert.equal(edits,0);
  change('template-rest-type','3');
  change('#template-rest-template','001');
  assert.deepEqual({...config.cycleRestType},{enabled:true,value:3,label:'本轮休息类型',old:true});
  assert.deepEqual({...config.cycleRestTaskTemplateId},{enabled:true,value:'001',label:'休息期间执行模板'});
  change('#template-allow-adjustment','on',false);
  assert.deepEqual({...config.allowAdjustment},{extra:0,enabled:false});
  change('template-room-selection','2');assert.deepEqual({...config.selectLiveRoom},{value:2});
  change('template-join-count-mode','smart');assert.deepEqual({...config.joinCountMode},{value:'smart'});
  change('#template-room-account-limit','999');assert.equal(config.maxAccountsPerRoom.value,20);
});

test('saved subtype selection preserves first occurrence and legacy range compatibility',()=>{
  const {view}=fixture();
  const config={redBagSubTypes:{value:['like_diamond','unknown','common_gift','like_diamond',null,1]},
    redBagRange:{value:'gift'}};
  assert.equal(view.changeSubtype(config,'common_gift',true),true);
  assert.deepEqual(Array.from(config.redBagSubTypes.value),['like_diamond','common_gift']);
  config.redBagRange.value='gift';
  assert.equal(view.redRange(config,['common_gift']),'gift');
  assert.equal(view.redRange(config,['common_gift','like_diamond']),'all');
  assert.equal(view.redRange({redBagRange:'all'},[]),'all');
  assert.equal(view.redRange({redBagRange:'all'},['unknown']),'diamond');
  assert.equal(view.changeSubtype({redBagSubTypes:'common_gift'},'common_gift',false),false);
});

test('range controls preserve legacy bounds and reject clearing the final scope before editing',()=>{
  const {view,node}=fixture();
  const config={lotteryBagScope:{value:'all',label:'保留'},minAverageDiamond:{value:'0008',extra:true},maxAverageDiamond:null};
  view.rangeScope(config);
  assert.equal(node('#template-lottery-average-min').value,'8');
  assert.equal(node('#template-lottery-average-max').value,'1000');
  view.writeAverage(config,0,' 7.6 ');
  view.writeAverage(config,1,'');
  assert.deepEqual({...config.minAverageDiamond},{value:8,label:'自定义-最小平均钻石',extra:true});
  assert.equal(config.maxAverageDiamond.value,'');
  for(const [free,paid,expected] of [[true,true,'all'],[false,true,'fansClubOnly'],[true,false,'freeOnly'],[false,false,null]]){
    assert.equal(view.scopeChoice(free,paid),expected);
  }
});

test('subtype edits append once, preserve field metadata and reject removal of the last choice',()=>{
  const {view,node}=fixture();
  const config={redBagSubTypes:{value:['common_gift','old','common_gift'],label:'旧标签'},redBagRange:{value:'gift',extra:1}};
  view.showSubtypes(config);
  const checked=key=>node('[data-red-subtype="'+key+'"]').checked;
  assert.equal(checked('common_gift'),true);
  assert.equal(checked('like_diamond'),false);
  assert.equal(view.changeSubtype(config,'like_diamond',true),true);
  assert.deepEqual(Array.from(config.redBagSubTypes.value),['common_gift','like_diamond']);
  assert.equal(config.redBagSubTypes.label,'旧标签');
  assert.equal(config.redBagRange.value,'all');assert.equal(config.redBagRange.extra,1);
  assert.equal(view.changeSubtype(config,'common_gift',false),true);
  const before=JSON.stringify(config);
  assert.equal(view.changeSubtype(config,'like_diamond',false),false);
  assert.equal(JSON.stringify(config),before);
  view.showSubtypes({redBagSubTypes:['old']});
  assert.equal(checked('common_gift'),false);
  assert.equal(checked('like_diamond'),true);
});

test('template list captions preserve the six subtypes and legacy fallbacks',()=>{
  const {store,node}=fixture();
  for(const [kind,range,types,icon,subtitle] of [
    ['lottery','small',[],'福袋','小包'],['lottery','older',[],'福袋','全部'],
    ['lottery','custom',[],'福袋','自定义'],['other','large',[],'福袋','未设置'],
    ['redBag','all',[],'红包','钻石红包'],['redBag','',['fansclub_gift'],'红包','送灯牌团粉礼物红包'],
    ['redBag','',['like_diamond','common_gift'],'红包','多选2种'],
  ]) {
    store.renderCards([{id:1,payload:{taskType:{value:kind},lotteryRange:{value:range},redBagSubTypes:types}}]);
    const row=node('#template-list').options[0];
    assert.equal(row.querySelector('.template-card__icon').textContent,icon);
    assert.equal(row.querySelector('.template-card__subtitle').textContent,subtitle);
  }
});

test('template validation keeps field error precedence, numeric strings and first matching rest template',()=>{
  const {view}=fixture();
  const validate=(config,templates=[],id)=>view.validate(config,templates,id);
  const custom={taskType:{value:'lottery'},lotteryRange:{value:'custom'}};
  assert.equal(validate(null),'模板配置无效');
  assert.equal(validate(custom),'自定义福袋范围需要填写最小值和最大值');
  assert.equal(validate({...custom,minAverageDiamond:{value:'bad'},maxAverageDiamond:{value:20}}),'自定义福袋范围必须在 0 至 1000000 钻之间');
  assert.equal(validate({...custom,minAverageDiamond:{value:2},maxAverageDiamond:{value:1}}),'自定义福袋范围的最小值不能大于最大值');
  assert.equal(validate({...custom,minAverageDiamond:{value:'0'},maxAverageDiamond:{value:'1000000'}}),'');
  const red={taskType:{value:'redBag'},redBagTotalDiamonds:{enabled:true,value:'8',max:'3'},
    redBagSingleAverageFilter:{enabled:true,value:5,max:1}};
  assert.equal(validate(red),'红包总价值范围的最小值不能大于最大值');
  assert.equal(validate({...red,redBagTotalDiamonds:{enabled:false}}),'红包单份均值范围的最小值不能大于最大值');
  const rest={cycleRestType:{value:'3'},cycleRestTaskTemplateId:{value:' old '}};
  const targets=[{id:1,aliases:['old'],payload:{taskType:{value:'lottery'}}},
    {id:2,reference:'old',payload:{taskType:{value:'redBag'}}}];
  assert.equal(validate(rest,targets),'休息期间执行的目标模板必须是相反任务类型');
  assert.equal(validate(rest,targets,1),'');
  assert.equal(validate(rest),'休息期间执行的目标模板不存在');
  assert.equal(validate({...rest,cycleRestTaskTemplateId:{value:'　'}}),'请选择“休息期间执行”的目标模板');
  const unusual={...rest,cycleRestTaskTemplateId:{value:'\uFEFF 001\ud800　'}};
  const oldChoices=[{id:1,reference:'001\ud800',payload:{taskType:{value:'lottery'}}},
    {id:'001\ud800',payload:{taskType:{value:'redBag'}}}];
  assert.equal(validate(unusual,oldChoices,'1'),'休息期间执行的目标模板必须是相反任务类型');
  assert.equal(validate(unusual,oldChoices,1),'');
});

test('template count uses UTF-16 length while submission trims and limits Unicode code points',()=>{
  const {view,node}=fixture();
  const input='　'+'花'.repeat(29)+'💎尾　';
  view.count(input);
  assert.equal(node('#template-dialog-name-count').textContent,input.length+' / 30');
  assert.equal(node('#template-dialog-confirm').disabled,false);
  const first=view.submitName(input,[],null,false);
  assert.equal(first.name,'花'.repeat(29)+'💎');
  view.finish(first.token);
  const lone='x'.repeat(29)+'\ud800x';
  const second=view.submitName(lone,[],null,false);
  assert.equal(second.name,lone.slice(0,30));
  view.finish(second.token);
  for(const [raw,expected] of [
    ['\ufeff\u00a0名\u3000','名'], ['\u0085名\u0085','\u0085名\u0085'],
    ['　'+'F'.repeat(29)+' 尾','F'.repeat(29)+' '],['\udc00名\ud800','\udc00名\ud800']
  ]){
    const save=view.submitName(raw,[],null,false);
    assert.equal(save.name,expected);view.finish(save.token);
  }
  view.count('　 ');
  assert.equal(node('#template-dialog-confirm').disabled,true);
});

test('rename selects the existing name and a retired save cannot release a new dialog',()=>{
  const {view,node}=fixture();
  view.bindEvents();
  const cancel=node('#template-dialog-cancel');
  view.open('rename',false,undefined,false);
  assert.equal(view.mode,undefined);
  view.open('rename',false,{name:'旧名'},true);
  assert.equal(view.mode,'rename');
  assert.equal(node('#template-dialog-name').selected,true);
  assert.equal(node('#template-dialog-name').value,'旧名');
  assert.equal(node('#template-dialog-type-field').hidden,true);
  const old=view.submitName('旧名',[],{},false).token;
  cancel.click({currentTarget:cancel,target:cancel});
  assert.equal(node('#template-dialog').hidden,false);
  view.reset();
  view.open('create',false,undefined,false);
  const current=view.submitName('新名',[],null,false).token;
  assert.equal(view.finish(old),0);
  assert.equal(view.busy,true);
  assert.equal(view.finish(current),1);
  cancel.click({currentTarget:cancel,target:cancel});
  assert.equal(node('#template-dialog').hidden,true);
  assert.equal(node('#template-dialog-confirm').disabled,true);
});

test('template submission checks normalized names before global busy and ignores repeated submissions',()=>{
  const {view,node,notices}=fixture(),current={id:7,name:'原名'};
  view.open('rename',false,current,false);
  assert.equal(view.submitName('　 ',[],current,true),null);
  assert.deepEqual(notices.pop(),['请输入模板名称',true]);
  assert.equal(node('#template-dialog-name').focused,true);
  const clipped='花'.repeat(29)+'💎';
  assert.equal(view.submitName(' '+clipped+'尾',[{id:'7',name:clipped}],current,true),null);
  assert.deepEqual(notices.pop(),['任务模板名称不能重复',true]);
  assert.equal(view.submitName('原名',[current],current,true),null);
  assert.equal(view.busy,false);
  const submission=view.submitName(' 原名 ',[current],current,false);
  assert.equal(submission.name,'原名');
  assert.equal(view.submitName('',[],current,false),null);
  assert.deepEqual(notices,[]);
  assert.equal(view.finish(submission.token),1);
  view.open('create',false,current,false);
  assert.equal(view.submitName('原名',[current],current,false),null);
  assert.deepEqual(notices.pop(),['任务模板名称不能重复',true]);
});

test('a failed dialog save retains editable text; a successful retry closes and clears the dialog',()=>{
  const {view,node}=fixture();
  view.open('create',false,null,false);
  const field=node('#template-dialog-name');
  field.value='模板💎';
  const failed=view.submitName(field.value,[],null,false);
  node('#template-dialog-confirm').disabled=true;
  view.finish(failed.token,false);
  assert.equal(field.value,'模板💎');
  assert.equal(node('#template-dialog').hidden,false);
  assert.equal(node('#template-dialog-name-count').textContent,'4 / 30');
  assert.equal(node('#template-dialog-confirm').disabled,false);
  const retry=view.submitName(field.value,[],null,false);
  view.finish(retry.token,true);
  assert.equal(node('#template-dialog').hidden,true);
  assert.equal(field.value,'');
});

test('template sections and list empty state handle both types and older unrecognized records',()=>{
  const {view,store,node}=fixture();
  for (const kind of ['lottery','redBag','older',undefined]) {
    const known=kind==='lottery' || kind==='redBag';
    assert.equal(view.sections(kind),known);
    assert.equal(node('#template-lottery-fields').hidden,kind!=='lottery');
    assert.equal(node('#template-red-participation').hidden,kind!=='redBag');
    assert.equal(node('#template-filter-description').textContent,kind==='redBag'?'至少选一种，支持多种':'');
    assert.equal(node('#template-outcome-filters').disabled,!known);
    assert.equal(node('#template-account-limits').hidden,!known);
  }
  for (const empty of [true,false]) {
    store.renderCards(empty ? [] : [{id:1}]);
    assert.equal(node('#template-empty').hidden,!empty);
    assert.equal(node('#template-empty').textContent,empty?'暂无任务模板':'');
  }
});

test('pattern preview normalizes legacy text and caps the saved pattern and visible runs separately',()=>{
  const {view,node}=fixture();
  for(const [input,expected] of [[null,'FFFP'],['付费 fF免X付','PFFFP'],['ﬀ😀P','FFP'],['p'.repeat(39),'P'.repeat(32)],
    ['ﬁﬂﬃﬄp','FFFFFFP'],['f'.repeat(31)+'ﬀp','F'.repeat(32)],['\ud800无','FFFP']]){
    const config={bagMixPattern:{value:'saved',extra:'保留'}};
    view.previewPattern(input);
    assert.equal(config.bagMixPattern.value,'saved');
    view.writePattern(config,input);
    assert.deepEqual({...config.bagMixPattern},{value:expected,extra:'保留'});
  }
  view.previewPattern('FP'.repeat(8));
  const preview=node('#template-lottery-pattern-preview');
  assert.equal(preview.hidden,false);
  assert.equal(preview.textContent,'执行顺序：1 免 → 1 付 → 1 免 → 1 付 → 1 免 → 1 付 → 1 免 → 1 付 → … → 循环');
  view.previewPattern('F',false);
  assert.equal(preview.hidden,true);
  assert.equal(preview.textContent,'执行顺序：1 免 → 循环');
});

test('mixed participation renders the original pattern or default and keeps a hidden input untouched',()=>{
  const {view,node}=fixture();
  const config={taskType:{value:'lottery'},lotteryBagScope:{value:'all'},
    bagMixStrategy:{value:'pattern'},bagMixPattern:{value:' f付\ud800 '}};
  const input=node('#template-lottery-pattern'),preview=node('#template-lottery-pattern-preview');
  view.mix(config);
  assert.equal(input.value,' f付\ud800 ');
  assert.equal(preview.hidden,false);
  assert.equal(preview.textContent,'执行顺序：1 免 → 1 付 → 循环');
  view.mix({...config,bagMixPattern:{value:99}});
  assert.equal(input.value,'FFFP');
  view.mix({...config,lotteryBagScope:{value:'freeOnly'}});
  assert.equal(node('#template-lottery-mix-fields').hidden,true);
  assert.equal(input.value,'FFFP');
});

test('pattern normalization matches the legacy uppercase filter across Unicode',()=>{
  const {view}=fixture();
  const config={};
  for(let start=0;start<=0x10ffff;start+=4096){
    const input=Array.from({length:4096},(_,i)=>String.fromCodePoint(start+i)).join('');
    const expected=input.toUpperCase().replace(/免/g,'F').replace(/付/g,'P').replace(/[^FP]/g,'').slice(0,32);
    view.writePattern(config,input);
    assert.equal(config.bagMixPattern.value,expected || 'FFFP','Unicode block '+start.toString(16));
  }
});

test('match controls distinguish numeric room mode and explicit boolean settings',()=>{
  const {view,node}=fixture();
  const config={joinCountMode:{value:'smart'},selectLiveRoom:{value:'2'},allowAdjustment:{enabled:1},
    priorityOneThousand:{enabled:true},maxAccountsPerRoom:{value:'99'}};
  view.matchFields(config,true,true);
  assert.equal(node('#template-room-account-limit').value,'20');
  assert.equal(node('#template-red-room-account-limit').disabled,true);
  assert.equal(node('#template-room-selection-value').checked,true);
  assert.equal(node('#template-red-allow-adjustment').checked,false);
  assert.equal(node('#template-priority-thousand').disabled,false);
  view.matchFields({...config,selectLiveRoom:{value:2}},false,false);
  assert.equal(node('#template-red-room-selection-smart').checked,true);
  assert.equal(node('#template-red-room-selection-smart').disabled,true);
  assert.equal(node('#template-priority-thousand-field').hidden,true);
});

test('rest choices prefer exact IDs then aliases, preserve missing references, and retain options while hidden',()=>{
  const {view,node}=fixture();
  const plans=[
    {id:1,name:'甲',aliases:['2','旧'],payload:{taskType:{value:'redBag'}}},
    {id:2,name:'乙',reference:'旧',payload:{taskType:{value:'redBag'}}},
    {id:3,name:'丙',payload:{taskType:{value:'lottery'}}},
  ];
  const render=(ref,mode=3)=>view.rest({taskType:{value:'lottery'},cycleRestType:{value:mode},
    cycleRestTaskTemplateId:{value:ref}},plans);
  const select=node('#template-rest-template');
  render('2');
  assert.equal(select.value,'2');
  assert.deepEqual(select.options.map(o=>o.text),['请选择相反任务模板','红包 · 甲','红包 · 乙']);
  render('旧');
  assert.equal(select.value,'1');
  render('丢失');
  assert.equal(select.options.at(-1).text,'模板不可用');
  assert.equal(node('#jump-rest-template').disabled,true);
  const options=select.options;
  render('2',1);
  assert.equal(select.options,options);
  assert.equal(select.disabled,true);
  assert.equal(node('input[name="template-rest-type"][value="1"]').checked,true);
});

test('numeric template writes keep old members and preserve checkbox, blank number and blank percentage semantics',()=>{
  const {view}=fixture();
  const controls=new Map();
  view.eachNumber((id,index)=>controls.set(id,index));
  assert.equal(controls.size,73);
  const config={taskType:{value:'lottery'},lotteryBagScope:{value:'fansClubOnly'},
    cycleSingleAccountDuration:{free:11,paid:12,legacy:'keep'}};
  const change=(id,value,checked=false)=>view.writeNumber(config,controls.get(id),value,checked);
  change('template-lottery-duration-free',31);
  assert.deepEqual({...config.cycleSingleAccountDuration},{free:11,paid:31,legacy:'keep'});
  change('template-lottery-duration-free',NaN);
  assert.equal(config.cycleSingleAccountDuration.paid,null);
  change('template-lottery-hit-min',NaN);
  assert.equal(config.hitRate.value,0);
  change('template-lottery-hit-min',0);
  assert.equal(config.hitRate.value,0.01);
  change('template-lottery-hit-min',150);
  assert.equal(config.hitRate.value,0.99);
  change('template-duration-rest',0);
  assert.equal(config.cycleSingleAccountDurationRest.enabled,true);
  change('template-red-time-enabled',NaN,true);
  assert.equal(config.redBagRemainMinTimeSeconds.value,40);
  assert.equal(config.redBagRemainMaxTimeSeconds.value,180);
});

test('numeric template reads preserve legacy single values, after-draw fallback and percentage rounding',()=>{
  const {view,node}=fixture();
  const config={taskType:{value:'lottery'},lotteryBagScope:{value:'fansClubOnly'},
    cycleSingleAccountDuration:{enabled:1,free:11,paid:'022'},
    smallMiniMumPackageSize:{enabled:true,value:7},secondInspect:{enabled:true,free:0,paid:0.125,value:0.25},
    afterDrawWaitDuration:{enabled:true},afterDrawWaitMinDuration:{value:0},hitRate:{enabled:true,value:-0.005}};
  view.numbers(config);
  assert.equal(node('#template-lottery-duration-free').value,'22');
  assert.equal(node('#template-lottery-duration-free').disabled,true);
  assert.equal(node('#template-after-draw-min').value,'5');
  assert.equal(node('#template-after-draw-max').value,'10');
  assert.equal(node('#template-lottery-lucky-free').value,'7');
  assert.equal(node('#template-lottery-hit-min').value,'0');
  assert.equal(node('#template-lottery-second-inspect-free').value,'25');
  assert.equal(node('#template-lottery-second-inspect-paid').value,'13');
  config.taskType.value='redBag';
  view.numbers(config);
  assert.equal(node('#template-lottery-duration-free').value,'11');
  assert.equal(node('#template-lottery-duration-free').disabled,false);
});

test('custom average bounds keep the empty string and clamp rounded nonempty inputs',()=>{
  const {view}=fixture();
  for (const raw of ['','　','-0.5','-0','0.49999999999999994','0.5','1.5','999999.5','1000050','NaN']) {
    const old=raw.trim()==='' ? '' : Math.max(0,Math.min(1000000,Math.round(Number(raw))));
    const config={};
    view.writeAverage(config,0,raw);
    assert.equal(config.minAverageDiamond.value,old);
  }
});

test('enabling an old timing switch creates only absent fields and preserves an explicit null',()=>{
  const {view}=fixture(), controls=new Map();
  view.eachNumber((id,index)=>controls.set(id,index));
  const config={beforeJoinWaitMinSeconds:null,beforeJoinWait:{label:'旧标签',enabled:false},
    preciseMinSecondJoin:{value:1,extra:true}};
  view.writeNumber(config,controls.get('template-before-join-enabled'),NaN,true);
  assert.equal(config.beforeJoinWaitMinSeconds,null);
  assert.equal(config.beforeJoinWaitMaxSeconds.value,10);
  assert.deepEqual({...config.beforeJoinWait},{label:'旧标签',enabled:true});
  view.writeNumber(config,controls.get('template-precise-join-enabled'),NaN,false);
  assert.equal(Object.hasOwn(config,'preciseMaxSecondJoin'),false);
  view.writeNumber(config,controls.get('template-precise-join-enabled'),NaN,true);
  assert.deepEqual(config.preciseMinSecondJoin,{value:1,extra:true});
  assert.equal(config.preciseMaxSecondJoin.value,12);
});
