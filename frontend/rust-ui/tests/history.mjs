import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';
import { bindings, source, workbenchModule } from './wasm-fixture.mjs';

const core = readFileSync(source('../../web/core-bridge.js'), 'utf8');

function fixture(mounted=false) {
  const pending = [], rendered = [], authAlerts = [];
  const fields = { 'history-from':{value:'2026-10-01'}, 'history-through':{value:'2026-10-09'} };
  if (mounted) Object.assign(fields,{'history-filter':{},'history-page-size':{}});
  const context = createContext({
    TextDecoder, workbenchModule, rendered,
    Option:class { constructor(text,value,defaultSelected,selected) {
      Object.assign(this,{text:String(text),value:String(value),defaultSelected,selected});
    } },
    ZUI:{el:(tag,props)=>({tag,...props,children:[],append(child){this.children.push(child);},
      replaceWith(child){this.replacement=child;}}),StatusBadge:props=>({tag:'badge',...props})},
    document: { getElementById: key => fields[key], querySelector: key => fields[key.slice(1)], querySelectorAll: () => [],
      createElement:tag=>({tag,children:[],append(child){this.children.push(child);},
        addEventListener(name,callback){this[name]=callback;}}) },
    window: { mygo: { call: (...args) => new Promise((resolve,reject) => pending.push({args,resolve,reject})) } },
    showAuth: (...args) => authAlerts.push(args),
  });
  runInContext(bindings, context);
  runInContext(core, context);
  runInContext("workbenchRules.shell.startPage('history')",context);
  runInContext('authenticated=true; const renderReportTable=renderHistory; renderHistory=result=>rendered.push(result);',context);
  runInContext(`function fixtureRow(details, record={}) {
    const cells=[];
    const row={insertCell() {
      const td={children:[],append(...nodes){this.children.push(...nodes)}};
      cells.push(td); return td;
    }};
    historyView.renderRow(row,{...record,legacyDetails:details},0);
    return cells;
  }`, context);
  return { fields, pending, rendered, authAlerts, run: code => runInContext(code,context) };
}

test('shared Beijing date display preserves empty timestamps, historical summer time and midnight rollover',()=>{
  const f=fixture();
  for (const value of ['0',"''",'null',"'not-a-date'","'2026-13-99'"]) {
    assert.equal(f.run('formatDateTimeBeijing('+value+')'),'-');
  }
  assert.equal(f.run("formatDateTimeBeijing('1990-07-01T00:00:00Z')"),'1990-07-01 09:00:00');
  assert.equal(f.run("formatDateTimeBeijing('2026-10-09T16:00:00Z')"),'2026-10-10 00:00:00');
  assert.equal(f.run('formatDateTimeBeijing(new Date(0))'),'1970-01-01 08:00:00');
});

test('report groups retain catalog order and selections by raw name identity',()=>{
  const f=fixture();
  const field={selectedOptions:[{value:'2'},{value:'甲'},{value:'removed'}],
    replaceChildren(...options){this.options=options;}};
  f.fields['history-groups']=field;
  f.run(`const repeat={}; taskAccountCatalog=['甲',2,'2',false,0,null,'','　','甲',repeat,repeat,{}]
    .map(name=>({name})); renderHistoryGroupOptions();`);
  assert.deepEqual(field.options.map(o=>[o.value,o.selected]),[
    ['甲',true],['2',false],['2',true],['　',false],['[object Object]',false],['[object Object]',false],
  ]);
  f.run('taskAccountCatalog=[];renderHistoryGroupOptions()');
  assert.equal(field.options.length,0);
});

test('report group reload emits a repeated name once and discards selection absent from the catalog',()=>{
  const f=fixture();
  const field={selectedOptions:[{value:'2'},{value:'旧组'},{value:'2'}],
    replaceChildren(...options){this.options=options;}};
  f.fields['history-groups']=field;
  f.run("taskAccountCatalog=Array.from({length:4096},(_,i)=>({name:i%2?'2':2}));renderHistoryGroupOptions()");
  assert.deepEqual(field.options.map(o=>[o.value,o.selected]),[['2',false],['2',true]]);
});

test('report table replaces old rows, spans visible headers and requests images only for nonempty gift results',()=>{
  const f=fixture();
  const rows={items:[],replaceChildren(){this.items=[];},insertRow(){
    const row={insertCell:()=>row.cell={}};this.items.push(row);return row;
  }};
  f.fields['history-rows']=rows;
  f.run(`const events=[];
    historyView.renderRow=(row,record,index)=>{row.item=record;events.push(index)};
    historyView.loadImages=()=>events.push('images');`);
  for(const [mode,count] of [['daily',14],['winning',10],['gift',9]]){
    f.run(`historyView.mode='${mode}';renderReportTable({records:[]})`);
    assert.deepEqual(rows.items.map(row=>row.cell),[{colSpan:count,className:'empty',textContent:'暂无数据'}]);
    f.run('events.length=0;renderReportTable({records:["B","A"]})');
    assert.deepEqual(rows.items.map(row=>row.item),['B','A']);
    assert.deepEqual(Array.from(f.run('events')),mode==='gift'?[0,1,'images']:[0,1]);
  }
  f.run('events.length=0;renderReportTable()');
  assert.equal(f.run('events.length'),0);
});

test('report pager keeps original labels and resets the jump field for each result', () => {
  const f = fixture();
  for (const id of ['footer-summary','total-count','page','prev','next','jump-input']) f.fields['history-'+id] = {};
  for (const [input, total, page, max, prev, next, jump] of [
    ['undefined','0','1','1',true,true,true],
    ['{page:1,total:41,pageSize:20}','41','1','3',true,false,false],
    ['{page:"02",total:"0041",pageSize:"20"}','0041','02','3',false,false,false],
    ['{page:3,total:41,pageSize:20}','41','3','3',false,true,false],
    ['{page:1,total:1,pageSize:0}','1','1','Infinity',true,false,false],
  ]) {
    f.fields['history-jump-input'].value = '9';
    f.run(`historyView.footer(${input})`);
    assert.equal(f.fields['history-total-count'].textContent, `共 ${total} 条`);
    assert.equal(f.fields['history-page'].textContent, `${page} / ${max} 页`);
    assert.equal(f.fields['history-prev'].disabled,prev);
    assert.equal(f.fields['history-next'].disabled,next);
    assert.deepEqual(f.fields['history-jump-input'],{value:'',disabled:jump,max,placeholder:page});
  }
});

test('report controls keep busy tabs inert, apply signed-out page size, and handle only Enter for a jump',()=>{
  const f=fixture();
  f.fields['history-page-size']={};
  f.run(`const controls={}, submitted=[];
    document.querySelectorAll=id=>[controls[id]={id,dataset:{},addEventListener(type,fn){this[type]=fn}}];
    historyView.mount(true);
    run=button=>submitted.push(button.id);
    const fire=(id,type,extra={})=>{
      const event={currentTarget:controls[id],type,preventDefault(){this.prevented=true},...extra};
      controls[id][type](event);return !!event.prevented;
    };
    const mode=controls['[data-history-mode]'];mode.dataset.historyMode='gift';
    busy=true;fire(mode.id,'click');busy=false;`);
  assert.equal(f.run('historyView.mode'),'daily');
  f.run("fire(mode.id,'click');fire(mode.id,'click')");
  assert.equal(f.run('historyView.mode'),'gift');
  assert.deepEqual(Array.from(f.run('submitted')),['[data-history-mode]']);
  f.run("authenticated=false;controls['#history-page-size'].value='50';fire('#history-page-size','change')");
  assert.equal(f.run('historyView.pageSize'),50);
  assert.equal(f.run('submitted.length'),1);
  assert.equal(f.run("fire('#history-filter','submit',{submitter:{id:'explicit'}})"),true);
  assert.equal(f.run("fire('#history-jump-input','keydown',{key:'Tab'})"),false);
  assert.equal(f.run("fire('#history-jump-input','keydown',{key:'Enter'})"),true);
  assert.deepEqual(Array.from(f.run('submitted')),['[data-history-mode]','explicit']);
});

test('all footer summaries preserve raw amounts, finite counts, and the optional physical prize text', () => {
  const f = fixture();
  for (const id of ['footer-summary','total-count','page','prev','next','jump-input']) f.fields['history-'+id] = {};
  for (const [mode,input,expected] of [
    ['daily','{dailyOverview:{accountCount:"2",lotteryParticipations:3,lotteryWins:1,lotteryEarned:"0009",redpacketWins:Infinity}}',
      '合计 2 个账号 ｜ 福袋 参与 3 中奖 1 中奖率 33.33% 获得 0009 消耗 0 ｜ 红包 参与 0 中奖 0 中奖率 0.00% 获得 0 消耗 0'],
    ['winning','{winningOverview:{totalDiamonds:"",physicalCount:"2"}}','奖品总价值  钻 · 福袋 0 / 红包 0 · 实物 2 件'],
    ['winning','{winningOverview:{physicalCount:"bad"}}','奖品总价值 0 钻 · 福袋 0 / 红包 0'],
    ['gift','{giftStatistics:{summary:{diamondTotal:0,diamonds:12}}}','折合 0 钻'],
    ['gift','{giftStatistics:{summary:{diamonds:"0012"}}}','折合 0012 钻'],
  ]) {
    f.run(`historyView.mode='${mode}';historyView.footer(${input})`);
    assert.equal(f.fields['history-footer-summary'].textContent,expected);
  }
});

test('gift footer uses legacy amounts while pagination reads only top-level fields', () => {
  const f = fixture();
  for (const id of ['footer-summary','total-count','page','prev','next','jump-input']) f.fields['history-'+id] = {};
  f.run("historyView.mode='gift';historyView.footer({page:'02',total:'0041',pageSize:20,giftStatistics:{summary:{page:8,total:9,diamondTotal:null,diamonds:'0003'}}})");
  assert.equal(f.fields['history-footer-summary'].textContent,'折合 0003 钻');
  assert.equal(f.fields['history-page'].textContent,'02 / 3 页');
  assert.equal(f.fields['history-total-count'].textContent,'共 0041 条');
  assert.equal(f.fields['history-jump-input'].placeholder,'02');
});

test('daily overview preserves net loss, rate precision and the last daily values while hidden', () => {
  const f = fixture();
  const keys = ['accounts','participations','wins','win-rate','wallet','earned','spent','net'];
  for (const key of keys) f.fields['kpi-'+key] = {};
  const classes = new Set();
  f.fields['kpi-net'].classList = {toggle(key,on) { if(on) classes.add(key); else classes.delete(key); }};
  f.fields['daily-statistics'] = {};
  f.run("historyView.overview({accountCount:'bad',lotteryParticipations:3,redpacketWins:1,walletDiamonds:'0007',lotteryEarned:0.004,redpacketEarned:0.004,redpacketSpent:2})");
  assert.deepEqual(keys.map(key=>f.fields['kpi-'+key].textContent),['0','3','1','33.33%','0007','0.01','2','-1.99']);
  assert.deepEqual([...classes],['net-loss']);
  f.run("historyView.mode='gift';historyView.overview({})");
  assert.equal(f.fields['daily-statistics'].hidden,true);
  assert.equal(f.fields['kpi-wallet'].textContent,'0007');
  f.run("historyView.mode='daily';historyView.overview(null)");
  assert.equal(f.fields['daily-statistics'].hidden,false);
  assert.deepEqual([...classes],['net-nonloss']);
});

test('winning report retains duration units at minute and hour boundaries, including legacy string values', () => {
  const f = fixture();
  f.run("historyView.mode='winning'");
  for (const [input,label] of [
    ['undefined','-'], ['NaN','-'], ['-9','-'], ['0.5','-'], ['59.9','59秒'],
    ['"60"','1分0秒'], ['3599','59分59秒'], ['3600','1时0分0秒'],
    ['86461','24时1分1秒'], ['Infinity','Infinity时NaN分NaN秒'],
  ]) assert.equal(f.run(`fixtureRow({stay_seconds:${input}}).at(-1).textContent`), label);
});

test('daily report renders all legacy numeric columns in order with their original precision and classes', () => {
  const f = fixture();
  const cells = f.run(`(() => {
    const cells = fixtureRow({
      lottery_participant_count:'3',lottery_win_count:1,lottery_win_diamond_count:0.004,
      lottery_spend_diamond_count:Infinity,red_bag_participant_count:0,red_bag_win_count:2,
      red_bag_win_diamond_count:0.004,red_bag_spend_diamond_count:-2,wallet_diamonds:'0009'
    });
    return cells.slice(2);
  })()`);
  assert.deepEqual(Array.from(cells, c=>c.textContent),
    ['3','1','33.33%','0.004','0','0','2','0.00%','0.004','-2','0.01','0009']);
  assert.deepEqual(Array.from(cells, c=>c.className),
    Array.from({length:12}, (_,i)=>[3,8,10].includes(i)?'col-num col-earned':'col-num'));
});

test('daily window and date cells preserve legacy fallbacks and strict date comparison', () => {
  const f = fixture();
  const read = (d,r) => f.run(`(() => {
    const [name,date]=fixtureRow(${JSON.stringify(d)},${JSON.stringify(r)});
    return [name.children[0].text,name.children[1].text,date.textContent];
  })()`);
  assert.deepEqual(Array.from(read({window_seq:0,group_name:'old'}, {item:'item',occurredAt:'2026-10-09T17:00:00Z'})), ['item','old','2026-10-10']);
  f.run("historyView.granularity='account'");
  assert.deepEqual(Array.from(read({window_seq:'0',window_name:'A',first_active_date:1,last_active_date:'1'}, {group:'B'})), ['0 · A','B','1 至 1']);
  assert.equal(read({first_active_date:'2026-10-01',last_active_date:'2026-10-01'}, {})[2], '2026-10-01');
  assert.equal(read({first_active_date:'2026-10-01',last_active_date:''}, {})[2], '2026-10-01');
  assert.deepEqual(Array.from(read({},{})), ['-','-','-']);
});

test('winning report chooses its badge using the original exact task type and source strings',()=>{
  const f=fixture();
  f.run("historyView.mode='winning'");
  for (const [details, label] of [
    [{task_type:'redBag'},'红包'], [{source:'liveRedBag'},'红包'],
    [{task_type:'other',source:'liveRedBag'},'红包'],
    [{task_type:['redBag'],source:'LiveRedBag'},'福袋'], [{},'福袋'],
  ]) assert.equal(f.run(`fixtureRow(${JSON.stringify(details)})[3].children[0].text`),label);
});

test('history media preserves the original case-insensitive HTTP prefix check', () => {
  const f=fixture();
  f.run("historyView.mode='winning'");
  for (const [value,expected] of [
    ['https://',true],['Http://fixture.test',true],['HTTPS://例.test',true],
    ['https:/',false],[' https://example.test',false],['Ｈttp://example.test',false],
    ['javascript:void(0)',false],[['https://example.test'],false],[null,false],
  ]) assert.equal(f.run(`fixtureRow({anchor_home_url:${JSON.stringify(value)}})[7].children.length===1`),expected);
});

test('gift report renders literal anchor names, image failures and missing-image IDs through the row entry point',()=>{
  const f=fixture();
  f.run("historyView.mode='gift'");
  const row=f.run(`fixtureRow({gift_name:'<礼>',gift_image_url:'HTTPS://fixture.test/i',
    anchor_home_url:'http://fixture.test/a',anchor_name:'<主播>'})`);
  const img=row[3].children[0].children[0], anchor=row[6].children[0];
  assert.equal(img.alt,'<礼>');assert.equal(img.attrs.referrerpolicy,'no-referrer');
  img.on.error();
  assert.deepEqual([img.replacement.tag,img.replacement.className,img.replacement.text],['span','gift-cell__fallback','礼']);
  assert.deepEqual([anchor.text,anchor.title,anchor.href,anchor.attrs.rel],['<主播>','打开主播【<主播>】的主页','http://fixture.test/a','noreferrer']);
  for(const [id,wanted] of [[0,{}],['007',{missingGiftImage:'007',giftName:'旧礼'}]]) {
    const fallback=f.run(`fixtureRow({gift_id:${JSON.stringify(id)},gift_image_url:['https://invalid'],anchor_home_url:'file://bad'},{item:'旧礼'})`);
    assert.deepEqual({...fallback[3].children[0].children[0].dataset},wanted);
    assert.equal(fallback[6].textContent,'-');
  }
});

test('report labels preserve UTF-16 units, raw wallet text and nullish fallbacks', () => {
  const f = fixture();
  const gift = '礼💡'.repeat(1500) + '\ud800';
  const anchor = '\udc00<主播>';
  const details = {gift_id:'007',gift_name:gift,gift_count:0,anchor_name:anchor,anchor_home_url:'https://fixture.test'};
  f.run("historyView.mode='gift'");
  const row = f.run('fixtureRow(' + JSON.stringify(details) + ')');
  const [placeholder,caption] = row[3].children[0].children;
  assert.equal(placeholder.dataset.giftName,gift);
  assert.equal(caption.text,gift + ' × 0');
  assert.equal(row[6].children[0].text,anchor);
  assert.equal(row[6].children[0].title,'打开主播【' + anchor + '】的主页');

  const amount = '0006\ud800';
  f.fields['history-footer-summary'] = {};
  f.run('historyView.footer({giftStatistics:{summary:{diamondTotal:' + JSON.stringify(amount) + '}}})');
  assert.equal(f.fields['history-footer-summary'].textContent,'折合 ' + amount + ' 钻');

  f.run("historyView.mode='daily'");
  for (const [value,expected] of [['null','0'],['false','false'],["'0009\\ud800'",'0009\ud800']]) {
    assert.equal(f.run('fixtureRow({wallet_diamonds:' + value + '}).at(-1).textContent'),expected);
  }
});

test('history image lookup deduplicates IDs and only replaces connected placeholders in the current view', async () => {
  const f=fixture();
  f.run(`const replacements=[];
    let currentImageView=true;
    const placeholder=(id,isConnected)=>({dataset:{missingGiftImage:id,giftName:'旧礼物'},isConnected,
      replaceWith(img){replacements.push([id,img.src,img.alt]);}});
    const missing=[placeholder('A',true),placeholder('A',false),placeholder('B',true)];
    const table={querySelectorAll:()=>missing};`);
  const fetchImages=()=>f.run('historyView.loadImages(table,()=>currentImageView)');
  fetchImages();
  assert.deepEqual(Array.from(f.pending[0].args[1]),['A','B']);
  f.pending[0].resolve({code:200,data:{A:'HTTPS://fixture.test/a',B:'data:text/plain,invalid'}});
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(f.run('JSON.stringify(replacements)'),JSON.stringify([['A','HTTPS://fixture.test/a','旧礼物']]));
  fetchImages();
  f.run('currentImageView=false');
  f.pending[1].resolve({code:401});
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(f.authAlerts.length,0);
  assert.equal(f.run('replacements.length'),1);
});

test('a failed image lookup leaves the placeholder available to a subsequent render', async () => {
  const f=fixture();
  f.run(`const shown=[];
    const placeholder={dataset:{missingGiftImage:'gift'},isConnected:true,replaceWith(img){shown.push(img.src)}};
    const table={querySelectorAll:()=>[placeholder]};`);
  const load=()=>f.run('historyView.loadImages(table,()=>true)');
  const failed=load();
  f.pending.shift().reject(new Error('offline'));
  await failed;
  const malformed=load();
  f.pending.shift().resolve({code:200,data:null});
  await malformed;
  assert.equal(f.run('shown.length'),0);
  const retry=load();
  f.pending.shift().resolve({code:200,data:{gift:'https://fixture.test/gift'}});
  await retry;
  assert.deepEqual(Array.from(f.run('shown')),['https://fixture.test/gift']);
});

test('clicking a sortable report header reloads the first page with the new sort direction',()=>{
  const f=fixture();
  const head=f.fields['history-thead']={replaceChildren(row){this.row=row;}};
  f.run("const queries=[];run=(_button,_status,submit)=>submit(); loadHistory=query=>queries.push(query);renderHistoryHeaders()");
  assert.equal(head.row.children[0].click,undefined);
  const column=head.row.children[2];
  column.click();column.click();column.click();
  assert.deepEqual(Array.from(f.run('queries'),q=>[q.page,q.sortField,q.sortOrder]),[
    [1,'lottery_participation_count','descend'],[1,'lottery_participation_count','ascend'],[1,undefined,undefined],
  ]);
});

test('date and account reports retain their sort state across the winning and gift tabs', () => {
  const f = fixture();
  f.run("historyView.granularity='account';historyView.pageSize=50;historyView.sort(2)");
  const filter = () => JSON.parse(JSON.stringify(f.run('currentHistoryFilter(2)')));
  assert.deepEqual(filter(),{kind:'daily',page:2,pageSize:50,from:'2026-10-01',through:'2026-10-09',
    granularity:'account',sortField:'lottery_participation_count',sortOrder:'descend'});
  const head=f.fields['history-thead']={replaceChildren(row){this.row=row;}};
  f.run('renderHistoryHeaders()');
  assert.equal(head.row.children[12].textContent,'累计获得');
  assert.equal(head.row.children[2].textContent,'福袋参与 ↓');
  for (const [mode, length] of [['winning',10],['gift',9]]) {
    f.run(`historyView.mode='${mode}'`);
    assert.equal(f.run('renderHistoryHeaders()'), length);
    assert.equal(filter().sortOrder,undefined);
  }
  f.run("historyView.mode='daily';historyView.sort(2)");
  assert.equal(filter().sortOrder,'ascend');
  f.run('historyView.sort(2)');
  assert.equal(filter().sortField,undefined);
});

test('overlapping report image lookups retain their own placeholders and original URL values',async()=>{
  const f=fixture();
  f.run(`const applied=[];
    const cell=(id,label)=>({isConnected:true,dataset:{missingGiftImage:id,giftName:''},
      replaceWith(img){applied.push([label,img.src,img.alt]);}});
    const tableFor=(...nodes)=>({querySelectorAll:()=>nodes});
    const first=cell('💎','old'),second=cell('💎','new');
    historyView.loadImages(tableFor(cell('','empty')),()=>true);
    historyView.loadImages(tableFor(first),()=>true);
    historyView.loadImages(tableFor(second),()=>true);`);
  assert.equal(f.pending.length,2);
  f.pending[1].resolve({code:200,data:{'💎':['https://fixture.test/new']}});
  await new Promise(resolve=>setImmediate(resolve));
  f.pending[0].resolve({code:200,data:{'💎':'https://fixture.test/old'}});
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(JSON.parse(f.run('JSON.stringify(applied)')),[
    ['new',['https://fixture.test/new'],'礼物'],['old','https://fixture.test/old','礼物'],
  ]);
});

test('reading a second report filter during a date read preserves both query objects',()=>{
  const f=fixture();
  let nested,reading=false;
  Object.defineProperty(f.fields['history-from'],'value',{get(){
    if(reading) return 'inner-date';
    reading=true;
    try { nested=f.run("currentHistoryFilter('03')"); }
    finally { reading=false; }
    return 'outer-date';
  }});
  const outer=f.run("currentHistoryFilter('02')");
  assert.deepEqual([outer.page,outer.from,outer.through],['02','outer-date','2026-10-09']);
  assert.deepEqual([nested.page,nested.from,nested.through],['03','inner-date','2026-10-09']);
});

test('history filters preserve group order and omit empty and inactive inputs', () => {
  const f = fixture();
  f.fields['history-groups'] = {selectedOptions:[{value:'乙'},{value:''},{value:'甲'}]};
  f.fields['history-window'] = {value:'　001　'};
  f.fields['history-keyword'] = {value:'  礼物  '};
  const filter = () => JSON.parse(JSON.stringify(f.run('currentHistoryFilter("02")')));
  const base = {page:'02',pageSize:20,from:'2026-10-01',through:'2026-10-09',
    groupNames:['乙','甲'],windowName:'001'};
  assert.deepEqual(filter(),{...base,kind:'daily',granularity:'daily'});
  for (const mode of ['winning','gift']) {
    f.run(`historyView.mode='${mode}'`);
    assert.deepEqual(filter(),{...base,kind:mode,keyword:'礼物'});
  }
  f.fields['history-window'].value=' ';
  f.fields['history-keyword'].value='　';
  f.fields['history-groups'].selectedOptions=[];
  delete f.fields['history-from'];
  assert.deepEqual(filter(),{kind:'gift',page:'02',pageSize:20,from:'',through:'2026-10-09'});
});

test('history filter trims ECMAScript whitespace and preserves raw UTF-16 and repeated group values',()=>{
  const f=fixture();
  f.fields['history-groups']={selectedOptions:[' A ','',' A ','　'].map(value=>({value}))};
  f.fields['history-window']={value:'\ufeff　\ud800\u0085💎\udc00\u2029'};
  f.fields['history-keyword']={value:'\u200b\u180e\u200b'};
  f.run("historyView.mode='gift'");
  const query=f.run('currentHistoryFilter(1)');
  assert.deepEqual(Array.from(query.groupNames),[' A ',' A ','　']);
  assert.equal(query.windowName,'\ud800\u0085💎\udc00');
  assert.equal(query.keyword,'\u200b\u180e\u200b');
});

test('page controls reuse the applied query and preserve legacy raw page types', async () => {
  const f=fixture();
  const jump=f.fields['history-jump-input']={value:'initial'};
  f.fields['history-page-size']={};
  f.run(`const pager={};
    document.querySelectorAll=id=>[pager[id]={dataset:{},addEventListener(type,callback){this[type]=callback}}];
    historyView.mount(true);
    let navigation;
    run=(button,status,operation)=>{navigation=operation()};
    function turnPage(id,input,locked) {
      const button=pager['#history-'+id];
      button.valueAsNumber=input;
      busy=locked;
      const event={currentTarget:button,key:'Enter',preventDefault(){}};
      try { (id==='jump-input' ? button.keydown : button.click)(event); }
      finally { busy=false; }
    }`);
  const action=async(kind,input,busy=false)=>{
    f.run(`turnPage('${kind}',${input},${busy})`);
    const request=f.pending.shift();
    if (!request) return;
    request.resolve({code:200,data:{}});
    await f.run('navigation');
    return request.args[2];
  };
  f.run('historyView.observePage({total:41,page:2,pageSize:20})');
  assert.equal(await action('next',0),undefined);
  const initial=f.run("loadHistory({kind:'winning',keyword:'旧筛选',extension:17})");
  f.pending.shift().resolve({code:200,data:{}});
  await initial;
  f.fields['history-keyword']={value:'未提交的筛选'};
  f.run('historyView.observePage({total:41,page:2,pageSize:20});historyView.pageSize=50');
  assert.deepEqual({...await action('next',0)},{kind:'winning',keyword:'旧筛选',extension:17,page:3,pageSize:50});
  assert.equal((await action('prev',0)).page,1);
  assert.equal((await action('jump-input',99)).page,3);
  assert.equal(await action('jump-input',2,true),undefined);
  assert.equal(jump.value,'initial');
  assert.equal(await action('jump-input',2),undefined);
  assert.equal(jump.value,'');
  f.run('historyView.observePage({total:41,page:"02",pageSize:20})');
  assert.equal((await action('prev',0)).page,1);
  assert.equal((await action('next',0)).page,'021');
  assert.equal((await action('jump-input',2)).page,2);
  f.run('historyView.observePage({total:41,page:1});historyView.pageSize=10');
  assert.equal((await action('jump-input',99)).page,5);
  f.run('resetHistory();historyView.observePage({total:41,page:2,pageSize:20})');
  assert.equal(await action('next',0),undefined);
});

test('Today uses Shanghai midnight and only a full reset discards the applied filter', () => {
  const f=fixture();
  const option={value:'QA',selected:true};
  f.fields['history-groups']={options:[option]};
  f.fields['history-keyword']={value:'星'};
  f.fields['history-window']={value:'001'};
  f.fields['history-page-size']={value:'50'};
  f.run(`const OriginalDate=Date;
    globalThis.Date=class extends OriginalDate {
      constructor(...args) { super(...(args.length ? args : ['2026-10-09T16:00:00Z'])); }
    };
    historyView.pageSize=50;historyView.mode='gift';const stamp=historyView.beginQuery({kind:'gift'});
    historyView.today()`);
  assert.equal(f.fields['history-from'].value,'2026-10-10');
  assert.equal(f.fields['history-through'].value,'2026-10-10');
  assert.equal(f.fields['history-keyword'].value,'星');
  assert.equal(option.selected,true);
  assert.equal(f.run("historyView.mode==='gift' && historyView.current(stamp)"),1);
  f.run('resetHistory()');
  assert.equal(f.run('historyView.current(stamp)'),0);
  assert.equal(f.run('historyView.mode'),'daily');
  assert.equal(f.fields['history-window'].value,'');
  assert.equal(f.fields['history-keyword'].value,'');
  assert.equal(f.fields['history-page-size'].value,'20');
  assert.equal(option.selected,false);
});

test('overlapping queries render the latest response only', async () => {
  const f = fixture();
  const first = f.run('loadHistory()');
  const second = f.run("loadHistory({kind:'winning'})");
  f.pending[1].resolve({code:200,data:{id:'new'}});
  await second;
  f.pending[0].resolve({code:200,data:{id:'old'}});
  await first;
  assert.deepEqual(f.rendered,[{id:'new'}]);
});

test('mount initializes date and page size, registers entry and reset, and waits for navigation to query',async()=>{
  const absent=fixture();
  assert.equal(absent.run("ZApp.getViewHandler('history')"),undefined);
  const f=fixture(true);
  assert.equal(f.fields['history-page-size'].value,'20');
  assert.equal(f.fields['history-from'].value,f.fields['history-through'].value);
  assert.equal(f.pending.length,0);
  f.run("ZApp.getViewHandler('history').onEnter()");
  assert.equal(f.pending.length,1);
  f.run("historyView.pageSize=50;ZApp.runResets()");
  assert.equal(f.run('historyView.pageSize'),20);
  assert.equal(f.rendered.length,1);
  f.pending[0].resolve({code:200,data:{}});
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(f.rendered,[undefined]);
});

test('entering reports refreshes group choices before reading dates and awaits the first page',async()=>{
  const f=fixture();
  f.run(`const order=[];
    renderHistoryGroupOptions=()=>order.push('groups');
    historyView.today=()=>{order.push('today');get('history-from').value='today'};
    const filter=currentHistoryFilter;
    currentHistoryFilter=page=>{order.push('filter');return filter(page)};`);
  for(const date of ['prior','']) {
    f.fields['history-from'].value=date;
    f.run('order.length=0');
    const done=f.run('window.refreshStatisticsTab()');
    const req=f.pending.shift();
    assert.deepEqual(Array.from(f.run('order')),date?['groups','filter','groups']:['groups','today','filter','groups']);
    assert.equal(req.args[2].from,date || 'today');
    assert.equal(req.args[2].page,1);
    req.resolve({code:200,data:{records:[]}});
    await done;
  }
});

test('history queries default falsy kinds and preserve unknown truthy kinds without switching tabs',async()=>{
  const f=fixture();
  f.run("historyView.mode='winning'");
  for (const [value,expected,mode] of [
    ["''",'winning','winning'],['0','winning','winning'],
    ["'archived'",'archived','winning'],["['gift']",['gift'],'winning'],
    ["'gift'",'gift','gift'],['null','gift','gift'],
  ]) {
    const load=f.run(`loadHistory({kind:${value},page:'02',extension:17})`);
    const request=f.pending.shift();
    const payload=JSON.parse(JSON.stringify(request.args[2]));
    assert.deepEqual(payload,{kind:expected,page:'02',extension:17});
    assert.equal(f.run('historyView.mode'),mode);
    request.resolve({code:200,data:{records:[]}});
    await load;
    assert.deepEqual(JSON.parse(f.run('JSON.stringify(historyQuery)')),payload);
  }
});

test('a transport error from a previous account is ignored while current errors reach the caller', async () => {
  const f = fixture();
  const retired = f.run('loadHistory()');
  f.run('resetHistory()');
  const current = f.run('loadHistory()');
  f.pending[0].reject(new Error('retired transport'));
  await retired;
  f.pending[1].reject(new Error('current transport'));
  await assert.rejects(current, /current transport/);
  // Reset clears the old rows once. Neither transport failure renders a view.
  assert.deepEqual(f.rendered, [undefined]);
  assert.deepEqual(f.authAlerts, []);
});

test('a retired request cannot expire a new session but a current 401 still does', async () => {
  const f = fixture();
  const old = f.run('loadHistory()');
  f.run('resetHistory()');
  f.pending[0].resolve({code:401});
  await old;
  assert.equal(f.authAlerts.length,0);
  f.run('showAuth = (...args) => { resetHistory(); rendered.push(args); }');
  const current = f.run('loadHistory()');
  f.pending[1].resolve({code:401});
  await assert.rejects(current,e=>e.code===401);
  assert.deepEqual(Array.from(f.rendered.at(-1)), ['会话已过期，请重新登录。', true]);
});
