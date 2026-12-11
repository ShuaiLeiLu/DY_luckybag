// Compare two source checkouts on the same Chromium installation. All bridge
// requests and HTTP assets in these scenarios are served by local fixtures.
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const { existsSync, readFileSync, writeFileSync, mkdirSync, mkdtempSync, rmSync } = require('node:fs');
const { tmpdir } = require('node:os');
const path = require('node:path');

const origin = 'http://workbench.localhost';
const mime = { '.html':'text/html', '.js':'text/javascript', '.css':'text/css', '.mp3':'audio/mpeg' };

function compileModule(root) {
  const temp = mkdtempSync(path.join(tmpdir(), 'workbench-parity-'));
  try {
    const wasm = path.join(temp, 'ui.wasm');
    execFileSync(process.env.RUSTC || 'rustc', ['--edition=2024','--target=wasm32-unknown-unknown',
      '--crate-type=cdylib','-Copt-level=z','-Cpanic=abort','-Cstrip=symbols','-Clto',
      path.join(root,'frontend/rust-ui/src/lib.rs'),'-o',wasm]);
    const encoded = readFileSync(wasm).toString('base64');
    const loader = path.join(root,'backend/rust-desktop/src/native/ui-module.js');
    if (existsSync(loader)) return readFileSync(loader,'utf8').replace('__WORKBENCH_WASM_BASE64__',encoded);
    return `const workbenchModule = new WebAssembly.Module(Uint8Array.from(atob('${encoded}'), c => c.charCodeAt(0)));`;
  } finally { rmSync(temp, {recursive:true, force:true}); }
}

// Serialized by Playwright into the isolated page. No real account, browser
// profile, backend or gift transaction is used.
function installBridge() {
  window.fixtureCalls = { history: [], gifts: [], shell: [], arrangement: [], settings: [], schedules: [], scheduleActions: [], templates: [], templateActions: [] };
  window.mygo = {
    on(name,listener) { if (name === 'zhisuan-alert-audio') window.fixtureAudioSources = listener; },
    async call(method, ...args) {
      if (method === 'Workspace.SetWindowAutoArrangeConfig' || method === 'Workspace.ArrangeAccountWindows') {
        window.fixtureCalls.arrangement.push([method,...args]);
        return {code:200,data:null};
      }
      if (method === 'Workspace.Request' && ['duplicateTemplate','deleteTemplate'].includes(args[0])) {
        window.fixtureCalls.templateActions.push(args);
        if (args[0] === 'deleteTemplate') return {code:200,data:null};
        return {code:200,data:{...window.fixtureCalls.templates.at(-1),...args[1],id:14,revision:1}};
      }
      if (method === 'Workspace.Request' && args[0] === 'saveTemplate') {
        const dto = JSON.parse(JSON.stringify(args[1]));
        window.fixtureCalls.templates.push(dto);
        return {code:200,data:{...dto,id:dto.id ?? 13,revision:(dto.revision ?? 0)+1}};
      }
      if (method === 'Workspace.Request' && args[0] === 'syncLiveTemplate') {
        return {code:200,data:{updated:[],queued:[]}};
      }
      if (method === 'Workspace.Request' && ['setTaskScheduleEnabled','removeTaskSchedule'].includes(args[0])) {
        window.fixtureCalls.scheduleActions.push(args);
        if (args[0] === 'removeTaskSchedule') return {code:200,data:[]};
        return {code:200,data:[{...window.fixtureCalls.schedules.at(-1),...args[1],
          state:'running',liveWindowCount:'02',browserGroupNames:['甲','乙'],templateName:'合成福袋模板'}]};
      }
      if (method === 'Workspace.Request' && args[0] === 'saveTaskSchedule') {
        const draft = JSON.parse(JSON.stringify(args[1]));
        window.fixtureCalls.schedules.push(draft);
        return {code:200,data:[{...draft,id:71,revision:3,enabled:false,state:'disabled',
          browserGroupNames:['QA'],templateName:'合成福袋模板'}]};
      }
      if (method === 'Workspace.Request' && args[0] === 'getNotificationSettings') {
        return {code:200,data:{dailyReportTime:'07:35',dailyReportRange:'last3Days'}};
      }
      if (method === 'Workspace.Request' && args[0] === 'unbindRule') {
        return {code:200,data:{deductHours:4,minIntervalMinutes:60,windowHours:48,maxCount:2,ruleVersion:2}};
      }
      if (method === 'Workspace.Request' && args[0] === 'saveNotificationSettings') {
        window.fixtureCalls.settings.push(args);
        return {code:200,data:args[1]};
      }
      if (method === 'Workspace.CheckBrowserApiStatus' || method === 'Workspace.CheckBrowserRuntime' ||
          (method === 'Workspace.Request' && args[1]?.key === 'browser_api_config')) {
        window.fixtureCalls.shell.push([method, ...args]);
        if (method === 'Workspace.Request' && args[0] === 'getValue') {
          return {code:200,data:{host:'fixture.localhost',port:'9091'}};
        }
        return {code:200,data:{available:method === 'Workspace.CheckBrowserRuntime'}};
      }
      if (method === 'Workspace.SyncBrowserCatalog') {
        return {code:200,data:{available:true,groups:[
          {id:3,name:'QA',windows:[{id:1,name:'甲'},{id:2,name:'乙'}]},
        ]}};
      }
      if (method === 'Workspace.ReadAccountBackpack') {
        const gifts = args[0] === 1 ? [{name:'星（限时）',key:'gift',count:2,diamondCount:5,nextExpire:0}] : [];
        return {code:200,data:{diamonds:16,gifts}};
      }
      if (method === 'Workspace.ClearBackpackGifts') {
        window.fixtureCalls.gifts.push(args);
        return {code:200,data:{clickedCount:2,sentDiamondTotal:10,sentByGift:{星:2}}};
      }
      if (method === 'Workspace.Request' && args[0] === 'listHistory') {
        const query = args[1];
        window.fixtureCalls.history.push(query);
        const details = {window_seq:1,window_name:'甲',date:'2026-10-09',first_active_date:'2026-10-01',
          last_active_date:'2026-10-09',lottery_participant_count:3,lottery_win_count:1,
          lottery_spend_diamond_count:5,lottery_win_diamond_count:'0.004',red_bag_win_diamond_count:0.004,
          wallet_diamonds:'0009',stay_duration_seconds:'3661',gift_name:'星',win_time:1791504000000,send_date:'1791504000000'};
        return {code:200,data:{total:31,page:query.page,pageSize:query.pageSize,
          records:[{group:'QA',item:'道具',quantity:2,occurredAt:1791504000000,legacyDetails:details}],
          dailyOverview:{accountCount:1,lotteryParticipations:3,lotteryWins:1,lotterySpent:5},
          winningOverview:{physicalCount:1},giftStatistics:{summary:{diamonds:4}}}};
      }
      return {code:200,data:null};
    },
  };
}

async function exercise(page, shot) {
  const sharedControls = await page.evaluate(() => {
    const form = document.createElement('form');
    const priorFocus = document.activeElement;
    let changes = 0;
    const check = ZUI.Checkbox({id:'fixture-check',name:'group',value:'01',checked:true,
      dataset:{group:'001'},label:'<组>',onChange:() => changes++});
    form.append(check);
    const result = {structure:Array.from(check.children,node=>node.localName),label:check.lastChild.textContent};
    document.body.append(form);
    try {
      const input=check.firstElementChild;
      result.initial=[input.checked,input.defaultChecked,input.value,input.dataset.group];
      input.click();form.reset();
      result.reset=[input.checked,input.defaultChecked,changes];
    } finally {
      form.remove();
      priorFocus?.focus({preventScroll:true});
    }
    return result;
  });
  assert.deepEqual(sharedControls,{structure:['input','span'],label:'<组>',
    initial:[true,false,'01','001'],reset:[false,false,1]});
  const badgeRows=await page.evaluate(()=>['running','warning','error','ERROR',null].map(tone=>{
    const node=ZUI.StatusBadge({id:'fixture-badge',text:'<状态>',tone,className:'extra'});
    return [node.localName,node.id,node.className,node.textContent,node.childElementCount];
  }));
  assert.deepEqual(badgeRows,['status-tag--running','status-tag--warning','status-tag--error','',''].map(tone=>
    ['span','fixture-badge',`status-tag ${tone} extra`,'<状态>',0]));
  await page.locator('#auth-form').waitFor();
  await page.waitForFunction(() => get('loadingPage').hidden);
  await page.evaluate(() => {
    get('loadingPage').classList.remove('is-leaving');
    get('loadingPage').hidden = false;
  });
  await shot('loading','#loadingPage');
  await page.evaluate(() => {
    get('loadingPage').classList.add('is-leaving');
    get('loadingPage').hidden = true;
  });
  await shot('login','#auth');
  await page.click('#auth-tab-register');
  await page.fill('#username','Fixture1');
  await page.fill('#password','Fixture42');
  await page.click('#toggle-password-visibility');
  await page.click('#auth-submit');
  await shot('registration-error','#auth');
  await page.click('#auth-tab-login');
  await shot('return-to-login','#auth');

  await page.evaluate(() => {
    authenticated = true;
    get('auth').hidden = true;
    get('workspace').hidden = false;
    taskAccountCatalog = [{id:3,name:'QA',windows:[{id:1,name:'甲'},{id:2,name:'乙'}]}];
    renderTemplates([
      {id:1,revision:1,name:'合成福袋模板',payload:{taskType:{value:'lottery'}}},
      {id:2,revision:1,name:'合成红包模板',payload:{taskType:{value:'redBag'}}},
    ]);
    renderTaskSchedules([{id:1,name:'合成计划',state:'running',enabled:true,startTime:'09:00',
      endTime:'11:00',browserGroupIds:[3],browserGroupNames:['QA'],templateId:1,templateName:'合成福袋模板'}]);
  });
  await shot('workspace-nav','#workspace-topbar');
  await shot('workspace-status','#app-statusbar');
  await page.click('#browser-runtime-status');
  await page.waitForFunction(() => get('browser-api-host').value === 'fixture.localhost');
  await shot('browser-config','#browser-runtime-dialog');
  await page.click('#close-browser-runtime');
  await page.click('#browser-runtime-status');
  await page.click('#browser-runtime-dialog .icon-btn');
  await page.click('#browser-runtime-status');
  await page.fill('#browser-api-port',' 9092 ');
  await page.click('#check-browser-runtime');
  await page.waitForFunction(() => get('browser-runtime-result').textContent === '浏览器控制接口不可用');
  await shot('browser-config-checked','#browser-runtime-dialog');
  await page.click('#save-browser-runtime');
  await page.waitForFunction(() => !get('browser-runtime-dialog').open);
  await page.click('#board-open-settings');
  await page.waitForFunction(() => !get('diagnostics').hidden);
  await page.click('#close-settings');
  await page.waitForFunction(() => get('diagnostics').hidden && !get('diagnostics').contains(document.activeElement));
  await shot('task-board','#task-board');
  await exerciseCookieManager(page,shot);
  await page.click('#new-task-schedule');
  await shot('schedule-editor','#task-schedule-modal');
  const templateOptions = await page.evaluate(() => {
    const previous = availableTemplates;
    const field = get('task-schedule-template');
    try {
      availableTemplates = [{id:1,name:'<甲>'},{id:'1',name:'乙'},{id:'01',name:'零一'}];
      return ['01','001',null].map(templateId => {
        editTaskSchedule(templateId ? {templateId} : undefined);
        return {selected:field.value, index:field.selectedIndex,
          options:Array.from(field.options,option => [option.value,option.textContent])};
      });
    } finally {
      availableTemplates = previous;
      editTaskSchedule();
    }
  });
  const options = [['','请选择已保存的模板'],['1','<甲>'],['1','乙'],['01','零一']];
  assert.deepEqual(templateOptions,[
    {selected:'01',index:3,options},
    {selected:'001',index:4,options:[...options,['001','模板已失效']]},
    {selected:'',index:0,options},
  ]);
  const groupOptions = await page.evaluate(() => {
    const previousLive = scheduleBrowserGroups, previousCatalog = taskAccountCatalog;
    const snapshot = ids => {
      editTaskSchedule({browserGroupIds:ids});
      return Array.from(get('task-schedule-browser-groups').querySelectorAll('input'),
        input => [input.value,input.checked,input.closest('label').textContent.trim()]);
    };
    try {
      taskAccountCatalog = [{id:'01',name:'最初'},{id:1,name:'甲'},{id:'01',name:'替换'}];
      scheduleBrowserGroups = [];
      const fallback = snapshot(['1','001','001']);
      scheduleBrowserGroups = [{id:'2',name:'实时'}];
      return [fallback,snapshot([])];
    } finally {
      scheduleBrowserGroups = previousLive;
      taskAccountCatalog = previousCatalog;
      editTaskSchedule();
    }
  });
  assert.deepEqual(groupOptions,[
    [['01',false,'替换'],['1',true,'甲'],['001',true,'分组 #001 不可用']],
    [['2',false,'实时']],
  ]);
  const saveSchedule = page.locator('#task-schedule-form [type=submit]');
  await saveSchedule.click();
  assert.equal(await page.locator('#task-schedule-error').textContent(),'请填写名称、分组、模板及起止时间');
  await shot('schedule-required','#task-schedule-modal');
  await page.fill('#task-schedule-name','  跨日计划  ');
  await page.check('#task-schedule-browser-groups input[value="3"]');
  await page.selectOption('#task-schedule-template','1');
  await page.fill('#task-schedule-start','23:00');
  await page.fill('#task-schedule-end','23:00');
  await saveSchedule.click();
  assert.equal(await page.locator('#task-schedule-error').textContent(),'开始时间和结束时间不能相同');
  await page.fill('#task-schedule-end','02:00');
  await page.evaluate(() => {
    const tpl=availableTemplates.find(t=>String(t.id)==='1');
    window.fixtureTemplatePayload=tpl.payload;
    tpl.payload={...tpl.payload,lotteryRange:{value:'custom'}};
  });
  await saveSchedule.click();
  assert.equal(await page.locator('#task-schedule-error').textContent(),'合成福袋模板：自定义福袋范围需要填写最小值和最大值');
  assert.equal(await page.evaluate(()=>fixtureCalls.schedules.length),0);
  await page.evaluate(() => {
    availableTemplates.find(t=>String(t.id)==='1').payload=window.fixtureTemplatePayload;
    delete window.fixtureTemplatePayload;
  });
  await page.uncheck('#task-schedule-enabled');
  await saveSchedule.click();
  await page.waitForFunction(()=>get('task-schedule-modal').hidden && !busy);
  const created = {name:'跨日计划',templateId:'1',browserGroupIds:['3'],startTime:'23:00',endTime:'02:00',enabled:false};
  assert.deepEqual(await page.evaluate(()=>fixtureCalls.schedules[0]),created);
  await page.locator('#task-schedules-list').getByRole('button',{name:'编辑'}).click();
  await shot('schedule-edit','#task-schedule-modal');
  await page.fill('#task-schedule-end','02:30');
  await saveSchedule.click();
  await page.waitForFunction(()=>get('task-schedule-modal').hidden && !busy);
  const {enabled,...unchanged}=created;
  assert.deepEqual(await page.evaluate(()=>fixtureCalls.schedules[1]),{id:71,revision:3,...unchanged,endTime:'02:30'});
  await page.click('[data-schedule-filter="running"]');
  assert.equal(await page.locator('#task-schedules-empty').textContent(),'暂无运行中的任务');
  assert.equal(await page.locator('#task-schedules-empty').isVisible(),true);
  await shot('schedule-running-empty','#task-schedules');
  await page.click('[data-schedule-filter="all"]');
  assert.equal(await page.locator('#task-schedules-list li').count(),1);
  const scheduleList = page.locator('#task-schedules-list');
  await scheduleList.getByRole('checkbox').check();
  await page.waitForFunction(()=>!busy && get('task-schedules-list').querySelector('.is-running'));
  await shot('schedule-running-card','#task-schedules');
  const removePlan = scheduleList.getByRole('button',{name:'删除'});
  await removePlan.click();
  assert.equal(await page.getByRole('alertdialog').getByRole('heading').textContent(),'停止当前执行并删除此定时任务？');
  await page.getByRole('alertdialog').getByRole('button',{name:'取消',exact:true}).click();
  assert.equal(await page.evaluate(()=>fixtureCalls.scheduleActions.length),1);
  await removePlan.click();
  await page.getByRole('alertdialog').getByRole('button',{name:'删除',exact:true}).click();
  await page.waitForFunction(()=>!busy && get('task-schedules-list').children.length === 0);
  assert.deepEqual(await page.evaluate(()=>fixtureCalls.scheduleActions),[
    ['setTaskScheduleEnabled',{id:71,enabled:true}],['removeTaskSchedule',{id:71}],
  ]);
  await page.click('#new-task-schedule');
  const defaults=await page.evaluate(()=>{
    get('task-schedule-form').reset();
    return [get('task-schedule-start').value,get('task-schedule-end').value,get('task-schedule-enabled').checked];
  });
  assert.deepEqual(defaults,['','',false]);
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => get('task-schedule-modal').hidden);
  await page.click('#workspace-topbar [data-view="templates"]');
  await shot('template-lottery','#templates');
  await page.click('[data-lottery-range="custom"]');
  assert.equal(await page.locator('#template-lottery-average-fields').isVisible(),true);
  assert.equal(await page.evaluate(()=>readStructuredTemplate().lotteryRange.value),'custom');
  await shot('template-custom-range','#templates');
  const priorBounds=await page.locator('#template-payload').inputValue();
  for(const [id,key,raw,wanted] of [
    ['template-lottery-average-min','minAverageDiamond','7.6',8],
    ['template-lottery-average-max','maxAverageDiamond','1000010',1000000],
    ['template-lottery-average-min','minAverageDiamond','',''],
  ]) {
    await page.fill('#'+id,raw);
    await page.locator('#'+id).press('Tab');
    assert.equal(await page.evaluate(key=>readStructuredTemplate()[key].value,key),wanted);
  }
  await page.evaluate(value=>{
    get('template-payload').value=value;
    get('template-payload').dispatchEvent(new Event('input'));
  },priorBounds);
  await page.click('[data-lottery-range="all"]');
  assert.equal(await page.locator('#template-lottery-average-fields').isVisible(),false);
  await page.check('#template-lottery-scope-free');
  await page.uncheck('#template-lottery-scope-paid');
  const freeOnly=await page.locator('#template-payload').inputValue();
  await page.click('#template-lottery-scope-free');
  assert.equal(await page.locator('#template-lottery-scope-free').isChecked(),true);
  assert.equal(await page.locator('#template-payload').inputValue(),freeOnly);
  await page.check('#template-lottery-scope-paid');
  await page.selectOption('#template-lottery-strategy','pattern');
  await page.fill('#template-lottery-pattern','免付ffP');
  assert.equal(await page.locator('#template-lottery-pattern-preview').textContent(),'执行顺序：1 免 → 1 付 → 2 免 → 1 付 → 循环');
  await page.locator('#template-lottery-pattern').press('Tab');
  assert.equal(await page.evaluate(()=>readStructuredTemplate().bagMixPattern.value),'FPFFP');
  await shot('template-pattern','#templates');
  await page.click('#template-list [data-template-id="2"]');
  await shot('template-red','#templates');
  await page.click('#reset-template');
  assert.equal(await page.locator('#template-dialog-confirm').isDisabled(),true);
  assert.equal(await page.inputValue('#template-dialog-type'),'redBag');
  await shot('template-create','#template-dialog');
  const validationOrder=await page.evaluate(async()=>{
    const field=get('template-dialog-name'), form=get('template-dialog-form');
    const priorBusy=busy, observed=[];
    try {
      busy=true;
      for (const value of ['　\ufeff','　合成红包模板　','允许的新名称']) {
        field.value=value;
        field.dispatchEvent(new Event('input'));
        get('template-dialog-cancel').focus();
        form.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));
        observed.push([get('toast-container').textContent,document.activeElement===field,
          get('template-dialog').hidden,fixtureCalls.templates.length]);
      }
    } finally { busy=priorBusy; }
    return observed;
  });
  assert.deepEqual(validationOrder,[
    ['请输入模板名称',true,false,0],['任务模板名称不能重复',true,false,0],['任务模板名称不能重复',false,false,0],
  ]);
  await page.fill('#template-dialog-name','合成红包模板');
  await page.click('#template-dialog-confirm');
  assert.equal(await page.locator('#toast-container .floating-toast').textContent(),'任务模板名称不能重复');
  assert.equal(await page.evaluate(()=>fixtureCalls.templates.length),0);
  await page.click('[data-dialog-task-type="lottery"]');
  await page.click('[data-dialog-task-type="redBag"]');
  await page.fill('#template-dialog-name','　新模板💎　');
  assert.equal(await page.locator('#template-dialog-name-count').textContent(),'7 / 30');
  await page.click('#template-dialog-confirm');
  await page.waitForFunction(()=>get('template-dialog').hidden && !busy);
  assert.equal(await page.locator('#template-editor-title').textContent(),'新模板💎');
  const createdToast=page.locator('#toast-container .floating-toast');
  assert.equal(await createdToast.textContent(),'任务模板已创建');
  await createdToast.waitFor({state:'detached'});
  await page.evaluate(()=>{
    const field=get('template-payload');
    field.value=JSON.stringify({...JSON.parse(field.value),qaDraft:true});
    field.dispatchEvent(new Event('input'));
  });
  // Exercise keyboard activation with the pointer away from the blurred editor toolbar.
  // The later Escape scenario covers opening this same dialog with a mouse click.
  await page.mouse.move(1,1);
  await page.locator('#rename-template').focus();
  await page.keyboard.press('Enter');
  assert.deepEqual(await page.locator('#template-dialog-name').evaluate(n=>[n.selectionStart,n.selectionEnd]),[0,5]);
  await page.evaluate(async()=>{
    await new Promise(requestAnimationFrame);
    const finite=document.getAnimations().filter(a=>a.playState==='running' &&
      Number.isFinite(a.effect?.getComputedTiming().endTime));
    await Promise.allSettled(finite.map(a=>a.finished));
    await new Promise(requestAnimationFrame);
  });
  await shot('template-rename','#template-dialog');
  await page.fill('#template-dialog-name','已重命名');
  await page.click('#template-dialog-confirm');
  await page.waitForFunction(()=>get('template-dialog').hidden && !busy);
  const tplCalls=await page.evaluate(()=>fixtureCalls.templates);
  assert.equal(tplCalls.length,2);
  assert.equal(tplCalls[0].name,'新模板💎');
  assert.equal(tplCalls[0].payload.taskType.value,'redBag');
  assert.equal(tplCalls[1].id,13);
  assert.equal(tplCalls[1].revision,1);
  assert.equal(tplCalls[1].name,'已重命名');
  assert.deepEqual(tplCalls[1].payload,tplCalls[0].payload);
  assert.equal(await page.evaluate(()=>readStructuredTemplate().qaDraft),true);
  await page.click('#rename-template');
  await page.keyboard.press('Escape');
  await page.waitForFunction(()=>get('template-dialog').hidden);
  await page.click('#rename-template');
  await page.locator('#template-dialog-title').click();
  assert.equal(await page.locator('#template-dialog').isVisible(),true);
  await page.locator('#template-dialog').dispatchEvent('click');
  await page.waitForFunction(()=>get('template-dialog').hidden);
  await page.locator('#toast-container .floating-toast').waitFor({state:'detached'});
  await page.click('#duplicate-template');
  await page.waitForFunction(()=>!busy && selectedTemplateId===14);
  assert.equal(await page.locator('#template-editor-title').textContent(),'已重命名 副本');
  await page.click('#delete-template');
  await page.getByRole('alertdialog').getByRole('button',{name:'取消',exact:true}).click();
  assert.equal(await page.evaluate(()=>fixtureCalls.templateActions.length),1);
  await page.click('#delete-template');
  await page.getByRole('alertdialog').getByRole('button',{name:'删除',exact:true}).click();
  await page.waitForFunction(()=>!busy && selectedTemplateId===1);
  assert.deepEqual(await page.evaluate(()=>fixtureCalls.templateActions),[
    ['duplicateTemplate',{id:13,name:'已重命名 副本'}],['deleteTemplate',{id:14}],
  ]);
  await page.locator('#toast-container .floating-toast').waitFor({state:'detached'});
  await page.evaluate(() => {
    get('templates').hidden=true;
    get('diagnostics').hidden=false;
    get('settings-backdrop').hidden=false;
    openSettingsTab('global');
  });
  for (const tab of ['global','notifications','account']) {
    await page.click(`[data-settings-tab="${tab}"]`);
    await shot('settings-'+tab,'#diagnostics');
    if (tab === 'notifications') {
      await page.check('#feishu-daily-report');
      await page.fill('#feishu-daily-time','12:45');
      await page.selectOption('#feishu-daily-range','last7Days');
      await page.click('#notification-sounds-form button[type=submit]');
      await page.waitForFunction(() => fixtureCalls.settings.length === 1 && !busy);
      const saved = await page.evaluate(() => fixtureCalls.settings[0][1]);
      assert.equal(saved.dailyReportTime,'12:45');
      assert.equal(saved.dailyReportRange,'last7Days');
      assert.equal(saved.dailyReportEnabled,true);
      const receipt = page.locator('#toast-container .floating-toast');
      assert.equal(await receipt.textContent(),'通知设置已保存');
      await shot('settings-saved-notifications','#diagnostics');
      await receipt.waitFor({state:'detached'});
      await page.evaluate(() => get('notification-sounds-form').reset());
      assert.equal(await page.inputValue('#feishu-daily-time'),'');
    } else if (tab === 'account') {
      await page.fill('#account-old-password','FixtureOld');
      await page.fill('#account-new-password','FixtureNew');
      await page.fill('#account-confirm-password','Different');
      await page.click('#account-password-form [type=submit]');
      await page.waitForFunction(() => get('account-password-status').textContent === '两次输入的新密码不一致');
      await shot('settings-password-error','#diagnostics');
      await page.click('#account-unbind-panel summary');
      await page.waitForFunction(() => get('unbind-rule-limit').textContent === '48 小时内最多解绑 2 次。');
      await shot('settings-unbind-rules','#diagnostics');
      await page.fill('#account-unbind-password','FixtureOld');
      await page.click('#account-unbind-form [type=submit]');
      await page.getByRole('alertdialog').waitFor();
      await page.keyboard.press('Escape');
      assert.equal(await page.getByRole('alertdialog').count(),0);
      assert.equal(await page.locator('#diagnostics').isVisible(),true);
    }
  }
  await page.click('#close-settings');
  await page.waitForFunction(() => get('diagnostics').hidden && !get('diagnostics').contains(document.activeElement));
  await page.click('#workspace-topbar [data-view="backpack"]');
  await page.locator('#backpack-query-groups option[value="3"]').waitFor({state:'attached'});
  await shot('backpack-empty','#backpack');
  const groupStates = await page.evaluate(() => {
    const field = get('backpack-query-groups'), key = 'fuqi-backpack-query-groups';
    const catalog = taskAccountCatalog, saved = localStorage.getItem(key);
    const options = Array.from(field.options), snapshot = () =>
      Array.from(field.options,o => [o.text,o.value,o.selected,o.defaultSelected]);
    try {
      taskAccountCatalog = [{id:'01',name:'甲'},{id:1,name:'乙'},{id:'01',name:'重复'}];
      localStorage.setItem(key,'["01"]');
      field.replaceChildren();
      renderBackpackGroups();
      const restored = snapshot();
      field.selectedIndex = -1;
      renderBackpackGroups();
      return [restored,snapshot()];
    } finally {
      taskAccountCatalog = catalog;
      if (saved === null) localStorage.removeItem(key);
      else localStorage.setItem(key,saved);
      field.replaceChildren(...options);
      renderBackpackGroups();
    }
  });
  const restoredOptions = [['甲','01',true,false],['乙','1',false,false],['重复','01',true,false]];
  assert.deepEqual(groupStates,[restoredOptions,restoredOptions.map(([label,id])=>[label,id,false,false])]);
  await page.selectOption('#backpack-query-groups','3');
  await page.fill('#backpack-gift-filter','星');
  await page.click('#backpack-query-backpack');
  await page.waitForFunction(() => get('backpack-summary-success').textContent === '2');
  await shot('backpack-summary','#backpack');
  const firstWindowCheck=page.locator('#backpack-account-list input').first();
  await firstWindowCheck.uncheck();
  assert.equal(await page.locator('#backpack-aggregate-pane').isVisible(),true);
  await firstWindowCheck.check();
  const selectedWindows = () => page.locator('#backpack-account-list input:checked').evaluateAll(inputs=>inputs.map(input=>input.value));
  await page.locator('#backpack-check-all').check();
  assert.deepEqual(await selectedWindows(),['1','2']);
  await page.locator('#backpack-check-gifts').uncheck();
  assert.deepEqual(await selectedWindows(),['2']);
  assert.equal(await page.locator('#backpack-check-all').evaluate(input=>input.indeterminate),true);
  await page.click('#backpack-account-tab-gifts-text');
  assert.equal(await page.locator('#backpack-account-list input').count(),1);
  await page.click('#backpack-account-tab-all-text');
  await page.locator('#backpack-check-all').check();
  await page.locator('#backpack-check-all').uncheck();
  await page.locator('#backpack-check-gifts').check();
  assert.deepEqual(await selectedWindows(),['1']);
  await page.locator('.backpack-sidebar-item__btn').first().click();
  await shot('backpack-detail','#backpack');
  const prices = await page.evaluate(() => {
    const account = get('backpack-account-list').querySelector('.is-active input').value, record = backpackInventories.get(account);
    try {
      const gifts = [null,'00','02','{price}'].map(diamondCount => ({diamondCount,count:'02',nextExpire:0}));
      backpackInventories.set(account,{...record,gifts});
      renderBackpackRightPane();
      return Array.from(get('backpack-detail-gifts').children,card=>[
        card.querySelector('.backpack-gift-card__title strong').textContent,
        card.querySelector('small').textContent,card.querySelector('.backpack-gift-card__qty').textContent,
      ]);
    } finally {
      backpackInventories.set(account,record);
      renderBackpackRightPane();
    }
  });
  assert.deepEqual(prices,['价值未知','免费','02 钻','{price} 钻'].map(p=>['未知道具',p+' · 长期有效','×02']));
  await page.fill('#backpack-room-probe-url','https://example.test/fixture');
  await page.click('#backpack-detail-clean-single');
  await page.waitForFunction(() => get('backpack-clean-summary').textContent.includes('已送出 2 个'));
  await shot('backpack-completed','#backpack');
  assert.deepEqual(await page.evaluate(() => fixtureCalls.gifts),
    [[1,'https://example.test/fixture',['星'],true]]);
  const completedToast = page.locator('#toast-container .floating-toast').filter({hasText:'送礼完成：成功 1，失败 0，送出 2 件'});
  await completedToast.waitFor({state:'visible'});
  await completedToast.waitFor({state:'detached'});

  await page.evaluate(async () => {
    get('backpack').hidden = true;
    get('history').hidden = false;
    get('history-from').value = '2026-10-01';
    get('history-through').value = '2026-10-09';
    await loadHistory();
  });
  await shot('history-daily','#history');
  await page.click('[data-history-granularity="account"]');
  const first = page.locator('#history-thead .is-sortable').first();
  for (const name of ['descending','ascending','unsorted']) {
    await first.click();
    await shot('history-' + name,'#history');
  }
  await page.click('[data-history-mode="winning"]');
  await shot('history-winning','#history');
  assert.equal(await page.locator('#history-rows tr').first().locator('td').last().textContent(),'1时1分1秒');
  await page.fill('#history-keyword','星');
  await page.selectOption('#history-groups','QA');
  await page.fill('#history-window','　001　');
  await page.locator('#history-filter [type=submit]').click();
  await page.click('[data-history-mode="gift"]');
  await shot('history-gift','#history');
  await page.fill('#history-keyword','尚未提交');
  await page.click('#history-next');
  const submitted = await page.evaluate(()=>fixtureCalls.history.at(-1));
  assert.deepEqual({page:submitted.page,keyword:submitted.keyword,groups:submitted.groupNames,window:submitted.windowName},
    {page:2,keyword:'星',groups:['QA'],window:'001'});
  await page.click('#history-prev');
  await page.fill('#history-jump-input','2');
  await page.locator('#history-jump-input').press('Enter');
  await page.click('#history-reset');
  const resetQuery = await page.evaluate(()=>fixtureCalls.history.at(-1));
  assert.deepEqual(resetQuery,{kind:'daily',page:1,pageSize:20,from:'2026-10-09',through:'2026-10-09',granularity:'daily'});
  const templateTab = page.locator('#workspace-topbar [data-view="templates"]');
  await page.evaluate(() => { busy = true; });
  await templateTab.click();
  assert.equal(await page.locator('#history').isVisible(), true);
  await page.evaluate(() => { busy = false; });
  await templateTab.click();
  assert.equal(await templateTab.getAttribute('aria-current'), 'page');
  assert.equal(await page.locator('#templates').isVisible(), true);
  assert.equal(await page.locator('#history').isVisible(), false);
  // Run the arrangement interactions after the other visual scenarios so their
  // toolbar focus, saved bounds and account rows do not affect later screenshots.
  await page.evaluate(() => { get('templates').hidden = true; get('task-board').hidden = false; });
  await exerciseArrangement(page,shot);
  await exerciseSplitters(page,shot);
  await exerciseConfirmation(page,shot);
  await page.evaluate(async () => {
    const previous = window.mygo.call;
    window.mygo.call = (method,...args) => method === 'Workspace.GetAd'
      ? Promise.resolve({code:200,data:[{content:' 工作台公告 <&> ',type:'2',url:'https://example.test/notice'}]})
      : previous(method,...args);
    try { await window.refreshStatusbarAd(); } finally { window.mygo.call = previous; }
  });
  await shot('statusbar-notice','#statusbar-center');
  await page.evaluate(() => window.refreshStatusbarAd());
  const savedAccount = await page.evaluate(() => {
    const old=currentUserInfo;
    updateCurrentUserMeta({userName:'13900001234',expireTime:Date.UTC(2027,0,1,16,1,2)});
    return old;
  });
  await shot('account-expiration','.statusbar-meta');
  await page.evaluate(old=>{currentUserInfo=old;updateCurrentUserMeta({});},savedAccount);
  await page.evaluate(() => { get('task-board').hidden = true; get('templates').hidden = false; });
  return page.evaluate(() => window.fixtureCalls);
}

async function exerciseCookieManager(page,shot) {
  const saved = await page.evaluate(() => {
    const old = localStorage.getItem('cookieList');
    const focus = document.activeElement?.id;
    localStorage.setItem('cookieList',JSON.stringify([
      {key:1,seq:'01',groupName:'样例分组',ck:'<样例甲>',status:1},
      {key:'1',groupName:'',ck:'<样例乙>',status:'1'},
    ]));
    return {old,focus};
  });
  try {
    await page.click('#manage-collection-ck');
    await page.waitForFunction(() => get('ck-browser-groups').options.length === 1);
    assert.equal(await page.evaluate(() => document.activeElement.id),'close-ck-manager');
    assert.deepEqual(await page.locator('#ck-list tr').evaluateAll(rows=>rows.map(row=>[
      row.cells[0].firstElementChild.getAttribute('aria-label'),...Array.from(row.cells).slice(1,5).map(cell=>cell.textContent),
    ])),[
      ['选择 样例分组','01','样例分组','<样例甲>','可用'],['选择 CK','-','-','<样例乙>','未知'],
    ]);
    await shot('ck-manager','#ck-manager-modal .mac-sheet');
    await page.click('#ck-manager-title');
    assert.equal(await page.locator('#ck-manager-modal').isVisible(),true);
    await page.click('#manual-add-ck');
    assert.equal(await page.evaluate(() => document.activeElement.id),'ck-manual-value');
    assert.equal(await page.locator('#add-manual-ck').isDisabled(),true);
    await shot('ck-manual','#ck-manual-modal .mac-sheet');
    await page.fill('#ck-manual-value','样例文本');
    assert.equal(await page.locator('#add-manual-ck').isEnabled(),true);
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('#ck-manual-modal').isHidden(),true);
    assert.equal(await page.locator('#ck-manager-modal').isVisible(),true);
    await page.locator('#ck-list input[type="checkbox"]').first().check();
    assert.equal(await page.locator('#ck-select-all').evaluate(box=>box.indeterminate),true);
    await page.click('#delete-selected-ck');
    assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('cookieList')).map(record=>record.key)),['1']);
    await page.click('#close-ck-manager');
    assert.equal(await page.locator('#ck-manager-modal').isHidden(),true);
  } finally {
    await page.evaluate(async snapshot => {
      if (snapshot.old === null) localStorage.removeItem('cookieList');
      else localStorage.setItem('cookieList',snapshot.old);
      await window.loadBoardCollectionSnapshot?.();
      if (snapshot.focus) get(snapshot.focus)?.focus({preventScroll:true});
    },saved);
  }
}

async function legacyDailyRows() {
  const samples = [undefined,null,false,true,0,-1,'0','0009','1e6',0.004,0.125,1/3,
    'bad','',NaN,Infinity,-Infinity,1e21,Number.MAX_VALUE];
  const fields = ['lottery_participant_count','lottery_win_count','lottery_win_diamond_count',
    'lottery_spend_diamond_count','red_bag_participant_count','red_bag_win_count',
    'red_bag_win_diamond_count','red_bag_spend_diamond_count','wallet_diamonds'];
  const records = [];
  for (let left = 0; left < samples.length; left++) {
    for (let right = 0; right < samples.length; right++) {
      const names = [undefined,0,'0','','<旧窗口 & A>'];
      const dates = [null,'','2026-10-01','2026-10-02',1,'1'];
      const details = {
        date:dates[left%dates.length],first_active_date:dates[left%dates.length],
        last_active_date:dates[right%dates.length],window_seq:names[left%names.length],
        window_name:names[right%names.length],group_name:names[(right+1)%names.length],
      };
      fields.forEach((key, index) => {
        details[key] = samples[(index % 2 ? right + index : left + index) % samples.length];
      });
      records.push({item:names[(left+2)%names.length],group:names[(left+3)%names.length],
        occurredAt:['invalid',null,'2026-10-09T17:00:00Z'][right%3],legacyDetails:details});
    }
  }
  const snapshots = [];
  for (const granularity of ['daily','account']) {
    const button = document.querySelector(`[data-history-granularity="${granularity}"]`);
    button.click();
    for (let frame=0; busy && frame<120; frame++) await new Promise(requestAnimationFrame);
    if (busy) throw Error('History granularity request did not finish');
    if (button.getAttribute('aria-pressed') !== 'true') throw Error('Expected granularity '+granularity);
    renderHistory({records,page:1,pageSize:records.length,total:records.length});
    for (const row of get('history-rows').rows) {
      if (row.cells.length !== 14) throw Error('Expected the daily history table');
      snapshots.push(row.outerHTML);
    }
  }
  return snapshots;
}

async function legacySummaryStates() {
  const samples = [null,undefined,false,0,'','0002',3,-4,0.004,0.125,1e21,NaN,Infinity,'bad','{page}'];
  const states = [];
  const detailRows = [];
  for (const mode of ['daily','winning','gift']) {
    await loadHistory({kind:mode,page:1,pageSize:20});
    for (let a=0; a<samples.length; a++) {
      for (let b=0; b<samples.length; b++) {
        const x=samples[a], y=samples[b];
        const dailyOverview = {accountCount:x,lotteryParticipations:y,lotteryWins:x,
          lotteryEarned:x,lotterySpent:y,redpacketParticipations:x,redpacketWins:y,
          redpacketEarned:x,redpacketSpent:y,walletDiamonds:y};
        const result = {total:x,page:y,pageSize:samples[(a+b)%samples.length],dailyOverview,
          winningOverview:{physicalCount:x,totalDiamonds:y,lotteryCount:y,redBagCount:x},
          giftStatistics:{summary:{diamondTotal:x,diamonds:y}},records:[]};
        renderHistory(result);
        const jump=get('history-jump-input');
        states.push([mode,a,b,get('history-footer-summary').textContent,get('history-total-count').textContent,
          get('history-page').textContent,get('history-prev').disabled,get('history-next').disabled,
          jump.disabled,jump.max,jump.placeholder,jump.value,get('daily-statistics').hidden,
          ...['accounts','participations','wins','win-rate','wallet','earned','spent','net'].map(k=>get('kpi-'+k).textContent),
          get('kpi-net').className]);
      }
    }
    if (mode !== 'daily') {
      const values = [undefined,null,false,0,1,'0','','<测试 & 数据>',[],['组合']];
      const urls = [null,'invalid','https://fixture.invalid/asset','javascript:void(0)'];
      const records = [];
      for (const [i,x] of values.entries()) for (const [j,y] of values.entries()) {
        records.push({item:y,group:x,quantity:y,occurredAt:1791504000000,legacyDetails:{
          window_seq:x,window_name:y,group_name:y,room_title:x,web_rid:y,room_id:'fixture',
          task_type:i%3 ? null : 'redBag',source:j%3 ? 'liveRedBag' : 'other',
          participation_command:x,command:y,prize_name:x,prize_count:x,
          anchor_home_url:urls[i%4],anchor_name:y,enter_time:x,win_time:y,
          stay_duration_seconds:x,stay_seconds:3661,gift_name:x,gift_count:x,
          gift_id:y,gift_image_url:urls[j%4],unit_diamond:y,send_date:x,account_code:y,account_nickname:x,
        }});
      }
      renderHistory({records,total:records.length,page:1,pageSize:records.length});
      for (const row of get('history-rows').rows) {
        if (row.cells.length !== (mode === 'winning' ? 10 : 9)) throw Error('Unexpected detail columns');
        detailRows.push(row.outerHTML);
      }
    }
  }
  return {summaries:states,detailRows};
}

function scheduleCardMatrix() {
  const plans=[];
  for (const state of ['starting','running','stopping','completed','skipped','interrupted','error','failed','disabled','unknown'])
    for (const enabled of [true,false])
      for (const message of [null,'警告','执行失败']) {
        const i=plans.length;
        plans.push({id:i+1,name:i%4 ? '计划 <A>' : undefined,state,enabled,message,
          startTime:i%3?'09:00':null,endTime:'01:00',browserGroupNames:[undefined,[],['甲','乙']][i%3],
          groupIds:[2,'旧'],templateName:i%2?'模板 {groups}':'',liveWindowCount:[0,'02',-1,null][i%4]});
      }
  renderTaskSchedules(plans);
  function read() {
    return Array.from(get('task-schedules-list').children,row=>{
      const input=row.querySelector('input');
      return [row.outerHTML,input.checked,input.defaultChecked];
    });
  }
  const all=read();
  document.querySelector('[data-schedule-filter="running"]').click();
  return {all,running:read()};
}

async function assertRetiredScheduleConfirmation(page) {
  const previous = await page.evaluate(() => {
    const count = fixtureCalls.scheduleActions.length;
    get('task-schedules-list').querySelector('button.danger').click();
    authenticated = false;
    resetTaskSchedulesView();
    authenticated = true;
    return count;
  });
  await page.getByRole('alertdialog').getByRole('button',{name:'删除',exact:true}).click();
  assert.equal(await page.evaluate(()=>fixtureCalls.scheduleActions.length),previous);
  const name = await page.evaluate(async () => {
    const call = window.mygo.call;
    let finish;
    window.mygo.call = (method,...args) => method === 'Workspace.Request' && args[0] === 'setTaskScheduleEnabled'
      ? new Promise(resolve=>{ finish=resolve; }) : call(method,...args);
    try {
      renderTaskSchedules([{id:1,name:'原账号',state:'disabled',enabled:false}]);
      get('task-schedules-list').querySelector('input').click();
      if (!finish) throw Error('Expected an in-flight schedule update');
      authenticated=false;
      resetTaskSchedulesView();
      authenticated=true;
      renderTaskSchedules([{id:2,name:'新账号',state:'waiting',enabled:true}]);
      finish({code:200,data:[{id:1,name:'旧响应',enabled:true}]});
      for (let frame=0; busy && frame<120; frame++) await new Promise(requestAnimationFrame);
      if (busy) throw Error('Schedule update did not finish');
      return get('task-schedules-list').querySelector('strong').textContent;
    } finally { window.mygo.call=call; }
  });
  assert.equal(name,'新账号');
}

function templateListMatrix() {
  const templates=[];
  const add=payload=>templates.push({id:templates.length+100,revision:1,name:'模板 <'+templates.length+'>',payload});
  for(const range of ['all','small','large','custom',null,'legacy','toString','__proto__',['small']])
    add({taskType:{value:'lottery'},lotteryRange:{value:range}});
  for(const index of Array.from({length:64},(_,i)=>i)){
    const types=templateRedBagTypes.all.filter((_,bit)=>index & (1<<bit));
    const values=['unknown',...types,...types,null];
    add({taskType:{value:'redBag'},redBagSubTypes:index%2 ? values : {value:values}});
  }
  add({taskType:{value:'other'}}); add(null);
  renderTemplates(templates);
  const rows=()=>Array.from(get('template-list').children,li=>li.outerHTML);
  const cards=rows();
  get('template-list').lastElementChild.querySelector('button').click();
  if (selectedTemplateId!==templates.at(-1).id) throw Error('Template card did not select its record');
  renderTemplates(templates.slice().reverse());
  if (!get('template-list').firstElementChild.classList.contains('is-active')) throw Error('Selection lost on reorder');
  const reordered=rows();
  renderTemplates(templates.slice(0,1));
  const single=[selectedTemplateId,get('delete-template').disabled];
  const first={id:7,name:'数字',payload:{x:1}},textId={id:'7',name:'文本',payload:{x:2}};
  const duplicate={id:7,name:'副本',payload:{x:3}};
  renderTemplates([first,textId,duplicate]);
  get('template-payload').value='{"edited":true}';
  get('template-list').children[1].querySelector('button').click();
  const savedDraft=availableTemplates[0].payload;
  renderTemplates([duplicate,first,textId]);
  const afterReorder=[selectedTemplateId,editingTemplate.name,rows()];
  get('template-payload').value='{';
  renderTemplates([duplicate,first,{...textId,name:'更新',payload:{x:4}}]);
  const invalid=[editingTemplate.payload,get('template-payload').value,get('template-editor-title').textContent];
  renderTemplates([duplicate,first]);
  const fallback=[selectedTemplateId,editingTemplate.name,rows()];
  renderTemplates([]);
  return {cards,reordered,single,savedDraft,afterReorder,invalid,fallback,
    empty:[get('template-empty').textContent,get('template-empty').hidden]};
}

function templateValidationMatrix(){
  const out=[];
  const samples=[undefined,null,'',0,'0','4',2,4.5,-1,1000000,1000001,'bad',[],false];
  for (const min of samples) for (const max of samples) {
    out.push(validateTemplateConfig({lotteryRange:'custom',minAverageDiamond:{value:min},maxAverageDiamond:{value:max}}));
    for(const key of ['redBagTotalDiamonds','redBagSingleAverageFilter'])
      out.push(validateTemplateConfig({taskType:{value:'redBag'},[key]:{enabled:1,value:min,max}}));
  }
  renderTemplates([{id:77,name:'原',aliases:['alias'],payload:{taskType:{value:'lottery'}}},
    {id:78,name:'目标',reference:'alias',payload:{taskType:{value:'redBag'}}}]);
  for(const type of ['redBag','lottery','other']) for(const ref of [null,'',77,' alias ','missing'])
    for (const id of [77,78,undefined]) out.push(validateTemplateConfig({taskType:{value:type},
      cycleRestType:{value:'3'},cycleRestTaskTemplateId:{value:ref}},id));
  return out;
}

function templateFieldMatrix(){
  renderTemplates([
    {id:10,name:'福袋',reference:'old',payload:{taskType:{value:'lottery'}}},
    {id:11,name:'红包甲',aliases:['12','legacy'],payload:{taskType:{value:'redBag'}}},
    {id:12,name:'红包乙',reference:'legacy',payload:{taskType:{value:'redBag'}}},
  ]);
  const results=[],form=get('template-form'),payload=get('template-payload');
  const controls=Array.from(form.querySelectorAll('input,select,button,fieldset')).filter(n=>n.id);
  for(const kind of ['lottery','redBag','legacy']) for(const scope of ['all','freeOnly','fansClubOnly',undefined])
    for(const strategy of ['freeFirst','paidFirst','ratio','pattern','old']) for(const off of [true,false]){
      const i=results.length;
      payload.value=JSON.stringify({taskType:{value:kind},lotteryBagScope:{value:scope},bagMixStrategy:strategy,
        cycleSingleAccountDuration:{enabled:!off,free:12,paid:23},cycleParticipationCount:{enabled:!off},
        lotteryRange:{value:['custom','large','small','old'][i%4]},joinCountMode:{value:i%2?'smart':'fixed'},
        selectLiveRoom:{value:i%2?'2':2},maxAccountsPerRoom:{value:[undefined,0,'4.5',22][i%4]},
        priorityOneThousand:{enabled:i%2===1},allowAdjustment:{enabled:i%3===0},
        bagMixPattern:{value:['　免费pﬀ','P'.repeat(41),'FP'.repeat(18),'无'][i%4]},
        cycleRestType:{value:[1,'3',2,3][i%4]},cycleRestTaskTemplateId:{value:['','12','old','legacy','lost'][i%5]}});
      payload.dispatchEvent(new Event('input'));
      results.push([kind,scope??null,strategy,off,
        controls.map(n=>[n.id,n.value??null,n.checked??null,n.disabled,n.hidden]),
        ...['template-round-summary','template-round-duration-label','template-round-count-label',
          'template-lottery-ratio-note','template-lottery-pattern-preview','template-rest-opposite-label']
          .map(id=>[get(id).hidden,get(id).textContent]),
        Array.from(get('template-rest-template').options,o=>[o.value,o.textContent,o.selected])]);
    }
  return results;
}

function templatePatternEdits() {
  renderTemplates([{id:93,name:'节奏',revision:1,payload:{taskType:{value:'lottery'},
    lotteryBagScope:{value:'all'},bagMixStrategy:{value:'pattern'}}}]);
  const input=get('template-lottery-pattern'),preview=get('template-lottery-pattern-preview');
  const pieces=['免费','付费','免','付','F','p','','　','ﬀ','ﬃ','💎','\ud800','费','fp'.repeat(18),'ﬁﬂﬄ','F'.repeat(31)];
  const edits=[];
  for(const left of pieces) for(const right of pieces){
    input.value=left+right;
    input.dispatchEvent(new Event('input'));
    const before=[preview.hidden,preview.textContent];
    input.dispatchEvent(new Event('change'));
    edits.push([...before,input.value,readStructuredTemplate().bagMixPattern.value,preview.hidden,preview.textContent]);
  }
  return edits;
}

function templateNumericEdits() {
  const form=get('template-form'), payload=get('template-payload'), edits=[];
  const fields=Array.from(form.querySelectorAll('input[type=number][id],input[type=checkbox][id]'));
  for(const kind of ['lottery','redBag']) {
    const config={taskType:{value:kind},lotteryBagScope:{value:'fansClubOnly'},
      cycleSingleAccountDuration:{enabled:1,free:11,paid:'022',oldField:'保留'},
      cycleParticipationCount:{enabled:false},hitRate:{enabled:true,value:-0.005},
      smallMiniMumPackageSize:{enabled:true,value:7},secondInspect:{enabled:true,free:0,value:0.125},
      afterDrawWaitDuration:{enabled:true},afterDrawWaitMinDuration:{value:0}};
    for(const field of fields) {
      const values=field.type==='checkbox' ? [true,false] : ['', '-0.5','0','3.5','102'];
      for(const value of values) {
        payload.value=JSON.stringify(config);
        payload.dispatchEvent(new Event('input'));
        const prior=[field.disabled,field.checked,field.value];
        if(field.type==='checkbox')field.checked=value;
        else field.value=value;
        field.dispatchEvent(new Event('change'));
        edits.push([kind,field.id,value,prior,readStructuredTemplate(),field.checked,field.value,field.disabled]);
      }
    }
  }
  return edits;
}

async function exerciseConfirmation(page, shot) {
  await page.evaluate(() => {
    window.fixtureDialogResults = [];
    const body = document.createElement('p');
    body.className = 'zui-confirm__content';
    const account = document.createElement('strong');
    account.textContent = '示例<&>';
    body.append('确认处理 ', account, ' 吗？');
    // Fix only the generated accessible heading ID for this snapshot.
    const random = Math.random;
    try {
      Math.random = () => 0.125;
      void ZUI.confirm({title:'确认操作',content:body,danger:true,okText:'继续'}).then(v=>fixtureDialogResults.push(v));
    } finally { Math.random = random; }
  });
  const dialog = page.getByRole('alertdialog',{name:'确认操作'});
  assert.equal(await dialog.getByRole('button',{name:'继续'}).evaluate(n=>document.activeElement===n),true);
  await dialog.locator('strong').click();
  await page.keyboard.press('a');
  assert.equal(await dialog.count(),1);
  await page.mouse.move(1,1);
  await shot('confirmation','[role="alertdialog"]:visible');
  await dialog.getByRole('button',{name:'继续'}).click();
  for (const exit of ['cancel','close','backdrop','escape']) {
    await page.evaluate(() => {void ZUI.confirm({content:'第一行\n第二行'}).then(v=>fixtureDialogResults.push(v));});
    assert.equal(await dialog.locator('.mac-sheet__body p').textContent(),'第一行\n第二行');
    if (exit==='escape') await page.keyboard.press('Escape');
    else if (exit==='backdrop') await dialog.click({position:{x:3,y:3}});
    else await dialog.getByRole('button',{name:exit==='close'?'关闭':'取消',exact:true}).click();
    assert.equal(await dialog.count(),0);
  }
  await page.evaluate(() => {
    for (const title of ['第一层','第二层']) void ZUI.confirm({title}).then(v=>fixtureDialogResults.push(v));
  });
  assert.equal(await page.getByRole('alertdialog').count(),2);
  await page.keyboard.press('Escape');
  assert.equal(await page.getByRole('alertdialog').count(),0);
  assert.deepEqual(await page.evaluate(()=>fixtureDialogResults),[true,false,false,false,false,false,false]);
}

async function exerciseSplitters(page, shot) {
  const layout = page.locator('#account-layout'), group = page.locator('#group-panel');
  const col = page.locator('#account-splitter'), row = page.locator('#group-height-splitter');
  const width = () => layout.evaluate(el => el.style.getPropertyValue('--group-panel-width'));
  const share = () => group.evaluate(el => el.style.getPropertyValue('--group-list-share'));
  const storage = () => page.evaluate(() => localStorage.getItem('home_group_panel_height'));
  async function drag(handle, dx, dy) {
    const rect = await handle.boundingBox();
    const x = Math.floor(rect.x + rect.width/2), y = Math.floor(rect.y + rect.height/2);
    await page.mouse.move(x,y);
    await page.mouse.down();
    await page.mouse.move(x+dx,y+dy,{steps:4});
    await page.mouse.up();
  }
  await drag(col,190,0);
  assert.equal(await width(),'360px');
  await drag(col,-250,0);
  assert.equal(await width(),'170px');
  await drag(row,0,500);
  assert.equal(await share(),'78%');
  assert.equal(await storage(),'78%');
  await drag(row,0,-400);
  assert.equal(await share(),'24%');
  await page.mouse.move(1,1);
  await shot('board-splitters','#account-layout');
  await col.dblclick();
  assert.equal(await width(),'');
  assert.equal(await storage(),'24%');
  await row.dblclick();
  assert.equal(await share(),'');
  assert.equal(await storage(),null);
}

async function checkSoundPreferences(context, checkSession) {
  const page = await context.newPage();
  try {
    await page.addInitScript(installBridge);
    await page.goto(origin);
    return await page.evaluate(async (checkSession) => {
      const events=[], forms=[], players=[];
      window.Audio = class {
        constructor(url) { this.url=url; this.paused=true; this.currentTime=11; players.push(this); events.push(['new',url]); }
        pause() { this.paused=true; events.push(['pause',this.url]); }
        play() { this.paused=false; events.push(['play',this.url,this.currentTime]); return Promise.resolve(); }
      };
      let stored;
      const ipc=window.mygo.call;
      window.mygo.call=(method,...args)=> method==='Workspace.Request' && args[0]==='getNotificationSettings'
        ? Promise.resolve({code:200,data:stored}) : ipc(method,...args);
      authenticated=true;
      const win=()=>window.playTaskSound('playWinSound'), error=()=>window.playTaskSound('playErrorSound');
      win(); error();
      for (const [flag,time,range] of [[undefined,null,null],[true,'07:05','yesterday'],
        ['false','24:00','unknown'],[0,'00:00','last7Days'],[{},'０７:２０','today']]) {
        stored={playWinSound:flag,playErrorSound:true,dailyReportEnabled:flag,dailyReportTime:time,dailyReportRange:range};
        await window.loadNotificationSettings();
        forms.push(['play-win-sound','play-error-sound','feishu-daily-time','feishu-daily-range']
          .map(id=>[get(id).value,get(id).checked,get(id).disabled]));
        win();win();error();
      }
      const supportsCustomAudio = typeof window.fixtureAudioSources === 'function';
      if (supportsCustomAudio) {
        window.fixtureAudioSources({playWinSound:'data:audio/wav;base64,AA',playErrorSound:'data:audio/mpeg;base64,AA'});
      }
      error();win();
      authenticated=false;error();
      authenticated=true;players.at(-1).paused=true;error();
      ZApp.runResets();win();error();
      let finish;
      window.mygo.call=(method,...args)=>method==='Workspace.Request' && args[0]==='getNotificationSettings'
        ? new Promise(resolve=>{finish=resolve;}) : ipc(method,...args);
      const refresh=window.refreshNotificationSoundPrefs();
      authenticated=false;ZApp.runResets();authenticated=true;
      finish({code:200,data:{playWinSound:true,playErrorSound:true}});
      await refresh;
      const oldCount=events.length;
      win();error();
      if (checkSession && events.length!==oldCount) throw Error('An older session re-enabled its notification sounds');
      return {events,forms,supportsCustomAudio};
    }, checkSession);
  } finally { await page.close(); }
}

async function checkNotificationPlayback(context,root) {
  const page = await context.newPage();
  try {
    await page.addInitScript(installBridge);
    await page.goto(origin);
    await page.waitForFunction(()=>get('loadingPage').hidden);
    const encoded = 'data:audio/mpeg;base64,' + readFileSync(path.join(root,'frontend/web/error.mp3')).toString('base64');
    await page.evaluate(async encoded => {
      const NativeAudio = window.Audio;
      const tracks = window.fixtureTracks = [];
      window.Audio = function (url) {
        const audio = new NativeAudio(url);
        audio.muted = true;
        tracks.push(audio);
        return audio;
      };
      const call = window.mygo.call;
      window.mygo.call=(method,...args)=>method==='Workspace.Request' && args[0]==='getNotificationSettings'
        ? Promise.resolve({code:200,data:{playWinSound:true,playErrorSound:true}}) : call(method,...args);
      authenticated=true;
      await window.refreshNotificationSoundPrefs();
      const supportsCustomAudio = typeof window.fixtureAudioSources === 'function';
      if (supportsCustomAudio) window.fixtureAudioSources({playErrorSound:encoded});
      get('auth-tab-login').addEventListener('click',()=>{
        window.playTaskSound('playWinSound');
        window.playTaskSound('playErrorSound');
      },{once:true});
      return supportsCustomAudio;
    },encoded);
    await page.locator('#auth-tab-login').click();
    await page.waitForFunction(()=>fixtureTracks.length===2 && fixtureTracks.every(track=>track.currentTime>0));
    const types=await page.evaluate(()=>fixtureTracks.map(track=>[track.duration>0,track.src.startsWith('data:audio/mpeg;base64,')]));
    assert.deepEqual(types,[[true,false],[true,await page.evaluate(()=>typeof window.fixtureAudioSources==='function')]]);
    await page.evaluate(()=>ZApp.runResets());
    await page.waitForFunction(()=>fixtureTracks.every(track=>track.paused && track.currentTime===0));
  } finally { await page.close(); }
}

async function checkUnbindRules(context) {
  const page = await context.newPage();
  try {
    await page.addInitScript(installBridge);
    await page.goto(origin);
    return await page.evaluate(async () => {
      authenticated = true;
      const panel = get('account-unbind-panel'), form = get('account-unbind-form');
      const cards = [...document.querySelectorAll('.account-settings-card')];
      const labels = () => [...panel.querySelectorAll('[id^="unbind-rule-"]')].map(n => n.textContent);
      const requests = [], states = [];
      let rule, reads = 0;
      const nextFrame = () => new Promise(requestAnimationFrame);
      const wait = async predicate => {
        for (let i=0;i<120;i++) { if (predicate()) return; await nextFrame(); }
        throw Error('Account settings did not settle');
      };
      const previous = window.mygo.call;
      window.mygo.call = async (method,action,payload) => {
        if (method === 'Workspace.Request' && action === 'unbindRule') {
          reads++;
          return {code:200,data:rule};
        }
        if (method === 'Workspace.Request' && action === 'unbindDevice') {
          requests.push(payload.ruleVersion);
          rule = {deductHours:0,ruleVersion:9};
          return {code:409,message:'fixture conflict'};
        }
        return previous(method,action,payload);
      };
      for (const patch of [{deductHours:'02.5',ruleVersion:'007',windowHours:48},
          {minIntervalMinutes:0,maxCount:null},{deductHours:-2},{deductHours:'0'}]) {
        const before = reads;
        rule = patch;
        panel.open = true;
        await wait(() => reads > before);
        await nextFrame();
        get('account-unbind-password').value = 'Fixture1';
        form.requestSubmit();
        const sheet = document.querySelector('body > [role="alertdialog"]');
        states.push([labels(),cards.map(card=>card.open),sheet.querySelector('.mac-sheet__body').textContent]);
        sheet.querySelector('.mac-sheet__footer button:first-child').click();
        panel.open = false;
        await nextFrame();
      }
      form.requestSubmit();
      document.querySelector('body > [role="alertdialog"] .mac-sheet__footer button:last-child').click();
      await wait(() => requests.length > 0 && !busy);
      const conflict = get('toast-container').textContent;
      form.requestSubmit();
      document.querySelector('body > [role="alertdialog"] .mac-sheet__footer button:last-child').click();
      await wait(() => requests.length === 2 && !busy);
      ZApp.runResets();
      return {states,requests,conflict,defaults:labels()};
    });
  } finally { await page.close(); }
}

async function checkNotices(browser,routeAssets) {
  // Playwright virtual time affects the entire context, including pages created later.
  const context = await browser.newContext({serviceWorkers:'block'});
  const page = await context.newPage();
  try {
    await context.route('**/*',routeAssets);
    await page.addInitScript(installBridge);
    await page.goto(origin);
    await page.waitForFunction(() => get('loadingPage').hidden);
    await page.clock.install();
    await page.clock.pauseAt(new Date(Date.now()+60_000));
    await page.evaluate(() => {
      authenticated=true;
      const call=window.mygo.call;
      window.mygo.call=(method,...args)=>method==='Workspace.GetAd'
        ? Promise.resolve(window.fixtureNoticeReply) : call(method,...args);
    });
    const show = data => page.evaluate(async data => {
      window.fixtureNoticeReply={code:200,data};
      await window.refreshStatusbarAd();
    },data);
    const read = () => page.locator('#statusbar-center').evaluate(host => {
      const item=host.firstElementChild, link=item.querySelector('a');
      return {type:item.className,title:item.title,text:item.textContent,
        link:link && [link.textContent,link.getAttribute('href'),link.target,link.rel]};
    });
    const result=[await read()];
    await show([null,{content:24},{content:'　'},{content:'　甲 <&> ',type:'2',url:'HtTpS://example.test/notice  '},
      {content:'乙',type:2,url:' https://example.test'},{content:'丙',type:2,url:'about:blank'}]);
    const first=await read();
    assert.equal(first.title,'甲 <&>');
    assert.deepEqual(first.link,['HtTpS://example.test/notice','HtTpS://example.test/notice','_blank','noopener noreferrer']);
    await page.clock.runFor(9999);
    assert.deepEqual(await read(),first);
    result.push(first);
    for (const title of ['乙','丙','甲 <&>']) {
      await page.clock.runFor(result.length===2 ? 1 : 10000);
      const item=await read();
      assert.equal(item.title,title);
      if (title!==first.title) assert.equal(item.link,null);
      result.push(item);
    }
    await show([{content:'替换',type:1,url:'https://example.test'}]);
    await page.clock.runFor(20000);
    const single=await read();
    assert.equal(single.title,'替换');
    assert.equal(single.link,null);
    result.push(single);
    await page.evaluate(async()=>{window.fixtureNoticeReply={code:503};await window.refreshStatusbarAd();});
    assert.deepEqual(await read(),result[0]);
    await show([{content:'旧甲'},{content:'旧乙'}]);
    await page.evaluate(()=>{authenticated=false;ZApp.runResets();});
    await page.clock.runFor(10000);
    assert.deepEqual(await read(),result[0]);
    return result;
  } finally { await context.close(); }
}

async function checkSchedulePolling(context) {
  const page=await context.newPage();
  try {
    await page.addInitScript(installBridge);
    await page.goto(origin);
    await page.waitForFunction(()=>get('loadingPage').hidden);
    return await page.evaluate(async()=>{
      authenticated=true;
      const oldCall=window.mygo.call, pending=[], snapshots=[];
      window.mygo.call=(method,action,...args)=>method==='Workspace.Request' && action==='listTaskSchedules'
        ? new Promise(resolve=>pending.push(resolve)) : oldCall(method,action,...args);
      const timers=new Map(), start=window.setTimeout, stop=window.clearTimeout;
      let next=-1;
      window.setTimeout=(fn,ms,...args)=>{
        if (fn!==refreshTaskSchedules) return start(fn,ms,...args);
        const id=next--; timers.set(id,ms); return id;
      };
      window.clearTimeout=id=>{if (!timers.delete(id)) stop(id);};
      const plan=(name,state)=>({id:1,name,state,enabled:true,startTime:'08:00',endTime:'09:00'});
      const state=()=>[...['task-schedules-error','task-schedules-empty'].map(id=>get(id).hidden),
        get('task-schedules-error-text').textContent,...[...get('task-schedules-list').children].map(n=>n.querySelector('strong').textContent),
        [...timers.values()]];
      const read=async reply=>{
        const result=refreshTaskSchedules();
        pending.shift()(reply);
        await result;
        snapshots.push(state());
      };
      try {
        const slow=refreshTaskSchedules(), late=pending.shift();
        await read({code:200,data:[plan('甲','running'),plan('乙','completed')]});
        late({code:401});await slow;
        if(!authenticated) throw Error('stale schedule response signed out the user');
        document.querySelector('[data-schedule-filter="running"]').click();
        const card=get('task-schedules-list').firstElementChild;
        document.querySelector('[data-schedule-filter="running"]').click();
        if (card!==get('task-schedules-list').firstElementChild) throw Error('unchanged filter rebuilt rows');
        snapshots.push(state());
        await read({code:500,message:'读取失败 <&>'});
        busy=true;await refreshTaskSchedules();busy=false;
        if (pending.length!==0) throw Error('busy poll issued a read');
        snapshots.push(state());
        await read({code:200,data:[]});
        const retired=refreshTaskSchedules(), resolve=pending.shift();
        openView('templates');resolve({code:200,data:[plan('已离开','running')]});
        await retired;snapshots.push(state());
        return snapshots;
      } finally {
        resetTaskSchedulesView();
        window.mygo.call=oldCall;window.setTimeout=start;window.clearTimeout=stop;
      }
    });
  } finally {await page.close();}
}

async function checkWorkspaceNavigation(context) {
  const page = await context.newPage();
  try {
    await page.addInitScript(installBridge);
    await page.goto(origin);
    await page.waitForFunction(() => get('loadingPage').hidden);
    await page.evaluate(() => {
      authenticated = true;
      get('auth').hidden = true;
      get('workspace').hidden = false;
      window.fixtureEntries = [];
      for (const tab of document.querySelectorAll('#workspace-topbar [data-view]')) {
        ZApp.onView(tab.dataset.view,{onEnter:() => fixtureEntries.push(
          document.querySelector('.workspace-frame > section.view:not([hidden])')?.id)});
      }
    });
    const snapshot = () => page.evaluate(() => ({
      view:document.querySelector('.workspace-frame > section.view:not([hidden])')?.id,
      sections:[...document.querySelectorAll('.workspace-frame > section.view')].filter(n=>!n.hidden).map(n=>n.id),
      selected:[...document.querySelectorAll('[data-view][aria-current="page"]')].map(n=>n.dataset.view),
      focus:document.activeElement.dataset.view ?? document.activeElement.id,
      entries:[...fixtureEntries], drawer:!get('diagnostics').hidden,
      generations:[typeof liveLotteryGeneration === 'number' ? liveLotteryGeneration : Number(workbenchRules.boardRefresh.version()),
        typeof taskScheduleGeneration === 'number' ? taskScheduleGeneration : Number(workbenchRules.scheduleEditor.pollVersion())],
    }));
    const states=[];
    for (const route of ['templates','history','backpack','task-board']) {
      const tab=page.locator('#workspace-topbar [data-view="'+route+'"]');
      await tab.focus();
      await tab.press('Enter');
      const current=await snapshot();
      assert.deepEqual([current.view,current.focus,...current.sections,...current.selected],[route,route,route,route]);
      states.push(current);
    }
    await page.evaluate(()=>{busy=true;});
    await page.locator('#workspace-topbar [data-view="history"]').click();
    assert.equal((await snapshot()).view,'task-board');
    await page.evaluate(()=>openView('history'));
    states.push(await snapshot());
    await page.evaluate(()=>{busy=false;openView('diagnostics');});
    const drawer=await snapshot();
    assert.equal(drawer.view,'history');
    assert.equal(drawer.drawer,true);
    assert.deepEqual(drawer.generations,states.at(-1).generations);
    states.push(drawer);
    await page.evaluate(()=>openView('history'));
    await page.waitForFunction(() => get('diagnostics').hidden && !get('diagnostics').contains(document.activeElement));
    states.push(await snapshot());
    await page.evaluate(()=>{authenticated=false;openView('unknown-view');});
    const unknown=await snapshot();
    assert.deepEqual(unknown.sections,[]);
    assert.deepEqual(unknown.selected,[]);
    assert.deepEqual(unknown.entries,states.at(-1).entries);
    states.push(unknown);
    return states;
  } finally { await page.close(); }
}

async function checkStoredSplitter(context) {
  const page = await context.newPage();
  try {
    await page.addInitScript(installBridge);
    await page.goto(origin);
    await page.evaluate(() => localStorage.setItem('home_group_panel_height', '81.75%'));
    await page.reload();
    const share = () => page.locator('#group-panel').evaluate(n=>n.style.getPropertyValue('--group-list-share'));
    assert.equal(await share(),'81.75%');
    await page.evaluate(() => {
      get('group-height-splitter').dispatchEvent(new MouseEvent('dblclick',{bubbles:true}));
    });
    assert.equal(await share(),'');
    await page.reload();
    assert.equal(await share(),'');
    assert.equal(await page.evaluate(()=>localStorage.getItem('home_group_panel_height')),null);
  } finally { await page.close(); }
}

async function exerciseArrangement(page, shot) {
  const original = await page.evaluate(() => {
    const saved = [localStorage.getItem('home_ui_state'),loadedTaskAccountGroupIds,taskAccountCatalog];
    localStorage.setItem('home_ui_state',JSON.stringify({extra:42,windowAutoArrangeEnabled:true,
      windowBoundsConfig:{width:700,col:213.5,offsetY:'40',orderBy:'desc'}}));
    taskAccountCatalog = [{id:3,name:'QA',windows:[{id:1,name:'甲'},{id:2,name:'乙'}]}];
    loadedTaskAccountGroupIds = ['3'];
    return saved;
  });
  const toggle = page.locator('#window-arrange-toggle'), panel = page.locator('#window-arrange-panel');
  await toggle.click();
  const col = panel.locator('#window-arrange-columns');
  assert.equal(await col.inputValue(),'213.5');
  await shot('arrangement','#window-arrange-panel');
  await col.fill('0');
  await col.press('Tab');
  assert.equal(await col.inputValue(),'213.5');
  assert.equal(await page.locator('#toast-container').textContent(),'每行列数须为 1–200 的整数。');
  await col.fill('6');
  await col.press('Tab');
  await panel.locator('#window-arrange-auto').uncheck();
  for (const id of ['apply','one-key','diagonal']) {
    await panel.locator('#window-arrange-'+id).click();
    await page.waitForFunction(() => !busy);
  }
  const {calls, saved} = await page.evaluate(() => ({
    calls:fixtureCalls.arrangement.filter(([m])=>m==='Workspace.ArrangeAccountWindows').map(([,v])=>v),
    saved:JSON.parse(localStorage.getItem('home_ui_state')),
  }));
  assert.deepEqual(calls.map(v=>[v.mode,v.ids,v.col,v.width,v.height]),[
    ['box',[1,2],6,700,378],['flexable',[1,2],6,700,378],['diagonal',[1,2],6,800,600],
  ]);
  assert.equal(saved.extra,42);
  assert.equal(saved.windowAutoArrangeEnabled,false);
  await page.keyboard.press('Escape');
  assert.equal(await panel.isHidden(),true);
  assert.equal(await toggle.evaluate(n=>n===document.activeElement),true);
  await toggle.click();
  await page.locator('#task-board-title').click();
  assert.equal(await panel.isHidden(),true);
  assert.equal(await toggle.getAttribute('aria-expanded'),'false');
  await page.evaluate(([storage,groups,catalog])=>{
    if(storage===null) localStorage.removeItem('home_ui_state'); else localStorage.setItem('home_ui_state',storage);
    taskAccountCatalog=catalog;
    loadedTaskAccountGroupIds=groups;
    updateTaskAccountControls();
  },original);
  await page.locator('#toast-container .floating-toast').waitFor({state:'detached'});
}

function accountHeaderMatrix() {
  const previous=currentUserInfo, snapshots=[];
  const ids=['statusbar-account-masked','summary-username','account-settings-name','statusbar-expire-time',
    'summary-expire-time','account-settings-expiry'];
  const read=()=>snapshots.push([...ids.map(id=>get(id).textContent),
    get('statusbar-expire-item').title,get('statusbar-expire-item').hidden]);
  try {
    for(const userName of [undefined,null,false,0,true,12345678901,[],{},'','　','abcd','12345',
      '12345678901',' 12345678901 ','１２３４５６７８９０１','💎1234','\ud800abcde','x'.repeat(64)]) {
      updateCurrentUserMeta({userName,expireTime:1});read();
    }
    for(const expireTime of [undefined,null,false,true,'','bad',0,-1,NaN,Infinity,0.5,1,1000,
      '1000',Date.UTC(1990,5,12),Date.UTC(2026,0,1),8640000000000000,8640000000000001]) {
      updateCurrentUserMeta({expireTime});read();
    }
    updateCurrentUserMeta({userName:'新账号'});read();
    return snapshots;
  } finally {currentUserInfo=previous;updateCurrentUserMeta({});}
}

function accountGridMatrix() {
  const snapshots=[];
  const groups=[
    {id:1,name:'甲组',windows:[{id:'01',name:'A',walletDiamonds:'0009',totalDiamonds:0.004},
      {id:'1',name:'B',winningCount:'4',spendDiamond:-0.125,totalDiamonds:0.004}]},
    {id:2,name:'乙组',windows:[{id:'01',name:'C',walletDiamonds:'bad',redBagParticipationCount:3}]},
  ];
  const rows=get('account-grid-rows'),header=get('account-grid-select-all');
  const read=label=>snapshots.push([label,header.checked,header.indeterminate,header.disabled,
    [...loadedTaskAccountGroupIds],
    Array.from(get('task-account-groups').children, row => {
      const [input,name,count]=row.children;
      return input ? [row.className,row.getAttribute('role'),row.dataset.groupId,input.value,
        input.checked,input.disabled,input.dataset.empty,name.textContent,name.getAttribute('title'),count.textContent]
        : [row.className,row.textContent];
    }),
    Array.from(rows.rows,r=>[r.outerHTML,r.querySelector('input')?.checked]),
    ...['windows','participation','lottery-wins','lottery-diamonds','lottery-spend','wallet',
        'redbag-wins','redbag-diamonds','redbag-spend'].map(k=>get('summary-'+k).textContent),
    get('board-selected-meta').textContent]);
  loadedTaskAccountGroupIds=['1'];renderTaskAccounts(groups);
  read('initial');
  const previousContext = showTaskAccountContextMenu;
  const previousLoad = loadTaskAccountGroups;
  const contexts = [], loads = [];
  try {
    showTaskAccountContextMenu = (event, context) => contexts.push(context);
    loadTaskAccountGroups = () => loads.push(selectedTaskAccountGroups().map(input => input.value));
    const [first, second] = get('task-account-groups').children;
    second.querySelector('.group-table__name').dispatchEvent(new MouseEvent('contextmenu', {bubbles:true}));
    if (contexts.length !== 1 || contexts[0].group !== groups[1] || contexts[0].contextType !== 'group')
      throw Error('Wrong group context menu target');
    second.querySelector('input').click();
    first.querySelector('input').click();
    get('task-account-open').click();
    if (loads.length !== 1 || JSON.stringify(loads[0]) !== '["2"]') throw Error('Wrong load button selection');
    if (get('test-bag-start-form').dispatchEvent(new Event('submit', {cancelable:true})))
      throw Error('Task assignment form submitted natively');
    first.querySelector('input').click();
    second.querySelector('input').click();
  } finally {
    showTaskAccountContextMenu = previousContext;
    loadTaskAccountGroups = previousLoad;
  }
  rows.querySelector('input').click();read('one');
  loadedTaskAccountGroupIds=['1','2'];renderTaskAccounts(groups);read('duplicate ID');
  header.click();read('all');
  header.click();read('none');
  rows.querySelector('input[value="1"]').disabled=true;
  header.click();read('skip disabled');
  if(rows.querySelector('input[value="1"]').checked) throw Error('Select all changed a disabled row');
  const board=get('task-board'),wasHidden=board.hidden;
  board.hidden=false;
  const select=rows.querySelector('.cell-template-select');
  select.focus();
  if (document.activeElement!==select) throw Error('Expected focused template selector');
  groups[0].windows[0].totalDiamonds=13;
  syncAccountWorkspaceView();
  if(rows.querySelector('.cell-template-select')!==select) throw Error('Focused row replaced');
  read('editing template');
  select.blur();
  syncAccountWorkspaceView();
  if(rows.querySelector('.cell-template-select')===select) throw Error('Blurred row not refreshed');
  read('after blur');
  board.hidden=wasHidden;
  header.click();header.click();
  busy=true;updateTaskAccountControls();read('busy');
  busy=false;loadedTaskAccountGroupIds=['2'];renderTaskAccounts(groups);read('other group');
  busy=true;
  loadedTaskAccountGroupIds=['01',1,'missing','01'];
  renderTaskAccounts([...groups,{id:'01',name:'空<&>'},{id:1,name:'同 ID',windows:[]}]);
  read('busy group refresh');
  busy=false;
  renderTaskAccounts([]);read('empty');
  return snapshots;
}

function accountMetricMatrix() {
  const values=[undefined,null,false,true,'','bad','0007',0,1,-1,0.004,0.125,-0.125,19.995,1e21,Number.MAX_VALUE,Infinity,-Infinity,NaN];
  const keys=['lotteryParticipationCount','winningCount','totalDiamonds','spendDiamond',
    'redBagParticipationCount','redBagWinningCount','redBagTotalDiamonds','redBagSpendDiamond'];
  const result=[],previous=liveLotteryTask;
  try {
    for (let batch=0;batch<values.length;batch++){
      const windows=[],members=[];
      for(let i=0;i<values.length;i++){
        const w={id:i+1,name:'夹具'+i,walletDiamonds:values[(i+batch)%values.length]};
        const m={windowId:w.id,status:'completed',message:'任务完成'};
        keys.forEach((key,k)=>{
          w[key]=values[(i+k+batch)%values.length];
          m[key]=values[(batch+k)%values.length];
        });
        windows.push(w);
        if(i%3!==0) members.push(m);
      }
      liveLotteryTask={tasks:members};
      loadedTaskAccountGroupIds=['8'];
      renderTaskAccounts([{id:8,name:'合成',windows}]);
      const rows=Array.from(get('account-grid-rows').rows,r=>Array.from(r.cells).slice(7).map(c=>[c.textContent,c.className]));
      if(rows.length!==19 || rows.some(c=>c.length!==9)) throw Error('Expected wallet and eight metric columns');
      const totals=['windows','participation','lottery-wins','lottery-diamonds','lottery-spend','wallet','redbag-wins','redbag-diamonds','redbag-spend']
        .map(key=>get('summary-'+key).textContent);
      result.push({rows,totals});
    }
  } finally {
    liveLotteryTask=previous;
    renderTaskAccounts([]);
  }
  return result;
}

function accountStatusMatrix() {
  const now = Date.now() / 1000;
  const deadlines = [undefined, 0, now, now + .001, String(now + 60.001), now + 7200, NaN, Infinity, 1e25];
  const states = ['waiting','prepared','joined','won','lost','unconfirmed','failed','stopped','completed','扩展\ud800'];
  const messages = ['', '任务完成', '掉线', '休息中：等候', '失败后任务完成', '原样显示\ud800', '任务异常'];
  const rows = [], sounds = [];
  const savedSound = window.playTaskSound, savedTask = liveLotteryTask;
  try {
    window.playTaskSound = sound => sounds.push(sound);
    showLiveLotteryTask(null);
    let id = 0;
    for (const status of states) {
      const windows = [], tasks = [];
      for (const message of messages) for (const fill of [true,false]) for (const queued of [true,false]) {
        id++;
        windows.push({id, name:'合成', localStopped:true});
        tasks.push({windowId:id, status, message, progress:{fill}, queued, endTime:deadlines[id % deadlines.length]});
      }
      windows.push({id:++id, localStopped:true},{id:++id, localStopped:false});
      loadedTaskAccountGroupIds=['8'];
      liveLotteryTask={tasks};
      renderTaskAccounts([{id:8,name:'合成分组',windows}]);
      rows.push(...Array.from(get('account-grid-rows').rows, (row,i) =>
        [row.cells[5].textContent,row.cells[5].firstElementChild.className,row.cells[6].textContent,windows[i].localStopped]));
    }
    let pass=0;
    for (const status of ['waiting','won','failed','failed','completed','failed']) {
      showLiveLotteryTask({tasks:[{windowId:1,status,message:status==='failed' ? '失败'+pass : '',winningCount:pass}]});
      pass++;
    }
    showLiveLotteryTask(null);
    showLiveLotteryTask({tasks:[{windowId:1,status:'won'}]});
    return {rows,sounds};
  } finally {
    showLiveLotteryTask(null);
    window.playTaskSound=savedSound;
    liveLotteryTask=savedTask;
    renderTaskAccounts([]);
  }
}

function boardTemplateMatrix() {
  const toolbar = get('test-bag-start-template');
  const saved = availableTemplates;
  const result = [];
  const read = select => [select.value, select.selectedIndex, select.disabled,
    Array.from(select.options, option => [option.value, option.text, option.selected])];
  const ids = [undefined, null, false, 0, '0', 1, '01', 'missing', '\ud800'];
  const catalog = [
    {id:1, name:'空配置', payload:null}, {id:'1', name:'重号红包', payload:{taskType:{value:'redBag'}}},
    {id:'01', name:'普通<&>', payload:{}}, {id:0, name:'零', payload:{taskType:{value:'unknown'}}},
    {id:'\ud800', name:'旧模板', payload:[]},
  ];
  try {
    for (const templates of [catalog, catalog.slice(0,1), []]) {
      availableTemplates = templates;
      for (const id of ids) {
        toolbar.replaceChildren(new Option('原值', String(id)));
        syncTestBagStartChoices();
        const windows = [undefined,'','存档\udfff'].map((templateName,i) => ({
          id:i+1, name:'夹具', scheduleActive:true, templateId:id, templateName,
        }));
        loadedTaskAccountGroupIds=['8'];
        renderTaskAccounts([{id:8,name:'分组',windows}]);
        result.push([read(toolbar), get('edit-selected-template').disabled,
          ...Array.from(get('account-grid-rows').querySelectorAll('.cell-template-select'), read)]);
      }
    }
    return result;
  } finally {
    availableTemplates = saved;
    renderTaskAccounts([]);
    syncTestBagStartChoices();
  }
}

function windowTemplateAssignments() {
  const saved = [currentUserInfo,availableTemplates,taskAccountCatalog,loadedTaskAccountGroupIds];
  currentUserInfo = {userName:'qa-window-template-assignment'};
  const key = taskWindowTemplateCacheKey(), oldCache = localStorage.getItem(key);
  const ids = [undefined,null,0,'0',1,'01','missing','\ud800'];
  const catalog = [{id:'01',name:'首项'}, {id:1,name:'数值'}, {id:'1',name:'重复'},
    {id:'0',name:'零'}, {id:'\ud800',name:'保留原值'}];
  const cases = [];
  try {
    for (const rows of [catalog,[]]) for (const cached of ids) {
      const windows = [], cache = {};
      for (const templateId of ids) for (const boundTemplateId of [undefined,null,'原绑定']) {
        const id = 'qa-'+windows.length;
        windows.push({id,templateId,boundTemplateId,scheduleActive:false},
          {id,templateId:'missing',scheduleActive:false}, {id,templateId,scheduleActive:true});
        cache[id] = cached;
      }
      availableTemplates = rows;
      taskAccountCatalog = [{id:'qa',windows}];
      loadedTaskAccountGroupIds = ['qa'];
      localStorage.setItem(key,JSON.stringify(cache));
      resolveTaskWindowTemplates();
      const resolved = [JSON.stringify(windows),localStorage.getItem(key)];
      replaceDeletedTaskWindowTemplate(cached, '后备');
      cases.push([...resolved,JSON.stringify(windows),localStorage.getItem(key)]);
    }
    return cases;
  } finally {
    [currentUserInfo,availableTemplates,taskAccountCatalog,loadedTaskAccountGroupIds] = saved;
    if (oldCache === null) localStorage.removeItem(key);
    else localStorage.setItem(key,oldCache);
  }
}

function templateCacheMatrix() {
  const key=templateCacheKey;
  templateCacheKey='fixture-template-cache';
  try {
    const numbers=[null,'1',false,0,-1,1.5,1,Number.MAX_SAFE_INTEGER,Number.MAX_SAFE_INTEGER+1];
    const input=[];
    for(const id of numbers) for(const revision of numbers) for(const name of ['',null,'旧模板'])
      for(const payload of [undefined,null,{unknown:true}]) input.push({id,revision,name,payload,ordinal:input.length});
    localStorage.setItem(templateCacheKey,JSON.stringify(input));
    const accepted=readTemplateCache().map(t=>t.ordinal);
    const groups=[];
    for (const dirty of [false,true]) for(const exists of [false,true]) for(const duplicate of [false,true]) {
      const first={id:4,revision:1,name:'甲',payload:{custom:{value:1}}};
      const second={id:5,revision:1,name:'乙',payload:{custom:{value:2}}};
      renderTemplates([first,second]); editTemplate(first);
      if (dirty) {
        updateStructuredTemplate(c=>{c.custom.value=19;});
        rememberEditorInTemplate();
      }
      if (duplicate) availableTemplates.push({...first,payload:{sentinel:true}});
      const incoming=exists?[{...first,revision:2,payload:{custom:{value:8}}},second]:[second];
      const merged=normalizeLoadedTemplates(incoming);
      groups.push([dirty,exists,duplicate,merged]);
    }
    return {accepted,groups};
  } finally {
    localStorage.removeItem(templateCacheKey);
    templateCacheKey=key;
  }
}

async function assertRetiredTemplateSave(page) {
  const result=await page.evaluate(async ()=>{
    const call=window.mygo.call, pending=[];
    window.mygo.call=(method,...args)=>method==='Workspace.Request' && args[0]==='saveTemplate'
      ? new Promise(resolve=>pending.push({resolve,draft:args[1]})) : call(method,...args);
    const submit=name=>{
      openTemplateDialog('create');
      get('template-dialog-name').value=name;
      get('template-dialog-name').dispatchEvent(new Event('input'));
      return confirmTemplateDialog({preventDefault(){}});
    };
    try {
      const first=submit('旧账号模板');
      authenticated=false;
      templateCacheKey=undefined;
      ZApp.runResets();
      authenticated=true;
      const second=submit('新账号模板');
      if (pending.length!==2) throw Error('Expected two independent template requests');
      pending[0].resolve({code:401});
      await first;
      const protectedSave=authenticated && busy && !get('template-dialog').hidden &&
        get('template-dialog-confirm').disabled && get('template-dialog-name').value==='新账号模板';
      await confirmTemplateDialog({preventDefault(){}});
      if (pending.length!==2) throw Error('Repeated template submit reached the bridge');
      pending[1].resolve({code:500,message:'合成保存错误'});
      await second;
      if (get('template-dialog').hidden || get('template-dialog-confirm').disabled || busy ||
          get('template-dialog-name').value!=='新账号模板' ||
          get('toast-container').textContent!=='合成保存错误') throw Error('Failed save did not permit retry');
      const retry=confirmTemplateDialog({preventDefault(){}});
      if(pending.length!==3 || pending[2].draft.name!=='新账号模板') throw Error('Missing template retry');
      pending[2].resolve({code:200,data:{...pending[2].draft,id:17,revision:1}});
      await retry;
      return [protectedSave,get('template-editor-title').textContent,get('template-dialog').hidden,busy];
    } finally {window.mygo.call=call;}
  });
  assert.deepEqual(result,[true,'新账号模板',true,false]);
}

async function assertTemplateMutationIsolation(page) {
  const count=await page.evaluate(()=>{
    const templates=[{id:1,name:'旧',revision:1,payload:{}},{id:2,name:'乙',revision:1,payload:{}}];
    renderTemplates(templates);
    void deleteCurrentTemplate();
    authenticated=false; ZApp.runResets(); authenticated=true;
    renderTemplates(templates);
    return fixtureCalls.templateActions.length;
  });
  await page.getByRole('alertdialog').getByRole('button',{name:'删除',exact:true}).click();
  assert.equal(await page.evaluate(()=>fixtureCalls.templateActions.length),count);
  const state=await page.evaluate(async()=>{
    const call=window.mygo.call,pending=[];
    window.mygo.call=(method,...args)=>method==='Workspace.Request' && args[0]==='duplicateTemplate'
      ? new Promise(resolve=>pending.push(resolve)) : call(method,...args);
    try {
      duplicateCurrentTemplate();
      authenticated=false; ZApp.runResets(); authenticated=true;
      renderTemplates([{id:3,name:'新账号',revision:1,payload:{}}]);
      duplicateCurrentTemplate();
      if (pending.length!==2) throw Error('Expected independent template copies');
      pending[0]({code:401});
      await new Promise(requestAnimationFrame);
      const protectedCopy=authenticated && busy && get('duplicate-template').disabled && selectedTemplateId===3;
      pending[1]({code:200,data:{id:4,name:'新副本',revision:1,payload:{}}});
      for(let frame=0;busy && frame<120;frame++) await new Promise(requestAnimationFrame);
      return [protectedCopy,busy,selectedTemplateId,get('template-editor-title').textContent];
    } finally { window.mygo.call=call; }
  });
  assert.deepEqual(state,[true,false,4,'新副本']);
}

async function checkTemplateSaveRetry(page) {
  await page.evaluate(()=>{
    authenticated=true;
    const base={id:72,name:'保存测试',revision:3,payload:{x:0}};
    let fail=true,server=base;
    const calls=[];
    const original=window.mygo.call;
    window.mygo.call=async(method,action,payload)=>{
      if (method!=='Workspace.Request' || !['saveTemplate','listTemplates','setValue','syncLiveTemplate'].includes(action))
        return original(method,action,payload);
      calls.push(action);
      if (action==='saveTemplate') {
        if (fail) {fail=false;return {code:409,message:'版本冲突'};}
        server={...payload,revision:4};return {code:200,data:server};
      }
      if (action==='listTemplates') return {code:200,data:[server]};
      if (action==='syncLiveTemplate') return {code:200,data:{updated:[]}};
      return {code:200};
    };
    window.templateRetryFixture={calls,original};
    renderTemplates([base]);editTemplate(base);
    updateStructuredTemplate(config=>{config.x=1;});
    get('template-form').dispatchEvent(new Event('submit',{cancelable:true}));
  });
  await page.waitForFunction(()=>!busy && get('toast-container').textContent==='版本冲突');
  const readDirty = () => typeof templateStore === 'undefined' ? templateDirty : templateStore.dirty;
  assert.deepEqual(await page.evaluate(()=>[typeof templateStore==='undefined'?templateDirty:templateStore.dirty,readStructuredTemplate().x,editingTemplate.revision]),[true,1,3]);
  await page.evaluate(()=>get('template-form').dispatchEvent(new Event('submit',{cancelable:true})));
  await page.waitForFunction(()=>!busy && editingTemplate.revision===4);
  assert.deepEqual(await page.evaluate(()=>[typeof templateStore==='undefined'?templateDirty:templateStore.dirty,readStructuredTemplate().x,...templateRetryFixture.calls]),
    [false,1,'saveTemplate','saveTemplate','setValue','syncLiveTemplate','listTemplates']);
  await page.evaluate(()=>{updateStructuredTemplate(config=>{config.x=2;});get('refresh-templates').click();});
  await page.getByRole('alertdialog').getByRole('button',{name:'取消',exact:true}).click();
  assert.deepEqual(await page.evaluate(()=>[templateRetryFixture.calls.length,typeof templateStore==='undefined'?templateDirty:templateStore.dirty,readStructuredTemplate().x]),[5,true,2]);
  await page.evaluate(()=>get('refresh-templates').click());
  await page.getByRole('alertdialog').getByRole('button',{name:'继续刷新',exact:true}).click();
  await page.waitForFunction(()=>!busy && get('toast-container').textContent==='模板列表已更新');
  assert.deepEqual(await page.evaluate(()=>{
    window.mygo.call=templateRetryFixture.original;
    return [templateRetryFixture.calls.length,typeof templateStore==='undefined'?templateDirty:templateStore.dirty,readStructuredTemplate().x];
  }),[6,false,1]);
}

async function capture(browser, root, dir, checkSession = false) {
  let script;
  const context = await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:1,
    locale:'zh-CN',timezoneId:'Asia/Shanghai',serviceWorkers:'block'});
  try {
    const page = await context.newPage();
    const errors = [], states = new Map();
    page.on('pageerror', error => errors.push(error.message));
    await page.clock.setFixedTime(new Date('2026-10-09T04:00:00Z'));
    await page.addInitScript(installBridge);
    const routeAssets = route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin) return route.abort();
      const name = url.pathname.slice(1) || 'index.html';
      if (name === 'ui-module.js') {
        script ??= compileModule(root);
        return route.fulfill({contentType:'text/javascript',body:script});
      }
      const contentType = mime[path.extname(name)];
      if (!contentType || path.basename(name) !== name) return route.fulfill({status:404});
      return route.fulfill({contentType,path:path.join(root,'frontend/web',name)});
    };
    await context.route('**/*',routeAssets);
    await page.goto(origin);
    mkdirSync(dir,{recursive:true});
    await exercise(page,async (name, selector) => {
      const view = page.locator(selector);
      const dom = await view.evaluate(root => ({
        focus: document.activeElement.id,
        elements: Array.from(root.querySelectorAll('*'), node => ({
          tag:node.tagName, children:node.childElementCount,
          attributes:[...node.attributes].map(a=>[a.name,a.value]).sort(),
          text:node.childElementCount ? null : node.textContent,
          value:node.value, defaultValue:node.defaultValue, checked:node.checked,
          defaultChecked:node.defaultChecked, disabled:node.disabled, indeterminate:node.indeterminate,
        })),
      }));
      const pixels = await view.screenshot({path:path.join(dir,name+'.png'),animations:'disabled',caret:'hide'});
      states.set(name,{dom,pixels});
    });
    const groupOptions = await page.evaluate(()=>{
      const catalog=taskAccountCatalog, select=get('history-groups'), options=[...select.options];
      try {
        select.replaceChildren(new Option('2','2',false,true),new Option('旧','旧',false,true));
        taskAccountCatalog=[2,'','2','新','新','　'].map(name=>({name}));
        renderHistoryGroupOptions();
        return [...select.options].map(o=>[o.value,o.selected]);
      } finally { taskAccountCatalog=catalog;select.replaceChildren(...options); }
    });
    assert.deepEqual(groupOptions,[['2',false],['2',true],['新',false],['　',false]]);
    const dailyRows = await page.evaluate(legacyDailyRows);
    assert.equal(dailyRows.length,722);
    const {summaries,detailRows} = await page.evaluate(legacySummaryStates);
    assert.equal(summaries.length,675);
    assert.equal(detailRows.length,200);
    const cards=await page.evaluate(scheduleCardMatrix);
    assert.equal(cards.all.length,60);
    assert.equal(cards.running.length,18);
    const templateList=await page.evaluate(templateListMatrix);
    // Compare the editable JSON verbatim, including field and property order.
    const templateDefaults=await page.evaluate(()=>{
      const payload=get('template-payload');
      const before=payload.value, dirty=typeof templateStore==='undefined'?templateDirty:templateStore.dirty;
      const snapshots=[defaultTemplateConfig(),defaultTemplateConfig('redBag'),defaultTemplateConfig('legacy'),
        typeof templateFilterDefaults === 'undefined' ? templateDialog.filterDefaults() : templateFilterDefaults
      ].map(config=>JSON.stringify(config));
      try {
        payload.value=JSON.stringify({taskType:{value:'lottery'},custom:{value:'原文'},hitRate:{value:0},
          smallLimitOnlineTotal:false,secondInspect:null});
        get('templates').querySelector('[data-lottery-range="custom"]').click();
        if (JSON.parse(payload.value).bagMixPattern?.value!=='FFFP') throw Error('Lottery range did not fill legacy defaults');
        snapshots.push(payload.value);
        payload.value=JSON.stringify({taskType:{value:'redBag'},redBagRange:{value:'gift'},
          redBagSubTypes:['common_gift',null,'legacy','common_gift']});
        payload.dispatchEvent(new Event('input'));
        get('templates').querySelector('[data-red-subtype="like_diamond"]').click();
        if (JSON.parse(payload.value).redBagRange?.value!=='all') throw Error('Mixed subtype range was not applied');
        snapshots.push(payload.value);
        const choices=Array.from(get('templates').querySelectorAll('[data-red-subtype]'));
        const checked=()=>choices.filter(input=>input.checked).map(input=>input.dataset.redSubtype);
        choices.find(input=>input.dataset.redSubtype==='common_gift').click();
        const lastChoice=payload.value;
        choices.find(input=>input.dataset.redSubtype==='like_diamond').click();
        if (payload.value!==lastChoice || checked().join(',')!=='like_diamond') throw Error('Last subtype was removed');
        snapshots.push(lastChoice);
        payload.value=JSON.stringify({taskType:{value:'redBag'},redBagSubTypes:{value:['legacy',null]}});
        payload.dispatchEvent(new Event('input'));
        snapshots.push(JSON.stringify(checked()));
        payload.value=JSON.stringify({taskType:{value:'lottery'},cycleRestType:{value:2,old:true},
          cycleRestTaskTemplateId:{value:'001',extra:1}});
        payload.dispatchEvent(new Event('input'));
        const rest=get('template-rest-opposite'), beforeUnchecked=payload.value;
        rest.dispatchEvent(new Event('change'));
        if (payload.value!==beforeUnchecked) throw Error('Inactive rest radio changed the draft');
        rest.click();
        const select=get('template-rest-template');
        if (select.disabled || select.value!=='001') throw Error('Legacy rest target was not shown');
        select.dispatchEvent(new Event('change'));
        const draft=JSON.parse(payload.value);
        if (draft.cycleRestType.value!==3 || draft.cycleRestTaskTemplateId.value!=='001' ||
            !draft.cycleRestType.old || draft.cycleRestTaskTemplateId.extra!==1) throw Error('Rest draft changed shape');
        snapshots.push(payload.value);
        return snapshots;
      } finally {
        payload.value=before;
        templateValueChanged();
        if (typeof templateStore==='undefined') templateDirty=dirty; else templateStore.dirty=dirty;
      }
    });
    const validations=await page.evaluate(templateValidationMatrix);
    const templateFields=await page.evaluate(templateFieldMatrix);
    const patternEdits=await page.evaluate(templatePatternEdits);
    const cache=await page.evaluate(templateCacheMatrix);
    const accountGrid=await page.evaluate(accountGridMatrix);
    const accountHeader=await page.evaluate(accountHeaderMatrix);
    assert.equal(accountHeader.length,37);
    const accountMetrics=await page.evaluate(accountMetricMatrix);
    const accountStatus=await page.evaluate(accountStatusMatrix);
    const boardTemplates=await page.evaluate(boardTemplateMatrix);
    const assignments=await page.evaluate(windowTemplateAssignments);
    assert.equal(assignments.length,16);
    assert.equal(boardTemplates.length,27);
    assert.equal(accountStatus.rows.length,300);
    assert.equal(accountStatus.sounds.filter(sound => sound==='playErrorSound').length,3);
    assert.equal(accountMetrics.length,19);
    assert.deepEqual(accountGrid.map(row=>row.slice(1,4)),[
      [false,false,false],[false,true,false],[false,true,false],[true,false,false],
      [false,false,false],[false,true,false],[false,true,false],[false,true,false],
      [false,false,true],[false,false,false],[false,false,true],[false,false,true],
    ]);
    assert.equal(cache.accepted.length,16);
    const numericEdits=await page.evaluate(templateNumericEdits);
    assert.ok(numericEdits.length>400);
    assert.equal(patternEdits.length,256);
    assert.equal(templateList.cards.length,75);
    assert.deepEqual(templateList.single,[100,true]);
    assert.deepEqual(templateList.empty,['暂无任务模板',false]);
    assert.equal(validations.length,633);
    assert.equal(templateFields.length,120);
    const calls = await page.evaluate(() => window.fixtureCalls);
    await checkStoredSplitter(context);
    const audioPrefs = await checkSoundPreferences(context, checkSession);
    const unbindRules = await checkUnbindRules(context);
    const navigation = await checkWorkspaceNavigation(context);
    const notices = await checkNotices(browser,routeAssets);
    if (checkSession) {
      const schedulePolling = await checkSchedulePolling(context);
      assert.deepEqual(schedulePolling,[
        [true,true,'','甲','乙',[5000]], [true,true,'','甲',[5000]],
        [false,true,'读取失败 <&>','甲',[5000]], [false,true,'读取失败 <&>','甲',[5000]],
        [true,false,'',[5000]], [true,false,'',[]],
      ]);
    }
    assert.deepEqual(unbindRules.requests,['007',9]);
    assert.equal(unbindRules.conflict,'解绑规则已更新，请重新确认');
    assert.equal(unbindRules.states.length,4);
    await checkNotificationPlayback(context,root);
    assert.equal(audioPrefs.forms.length,5);
    if (checkSession) assert.equal(audioPrefs.supportsCustomAudio,true,'Candidate must support zhisuan-alert-audio');
    assert.deepEqual(audioPrefs.events.filter(e=>e[0]==='new').map(e=>e[1]),
      audioPrefs.supportsCustomAudio ? ['./error.mp3','./win.mp3','data:audio/mpeg;base64,AA'] : ['./error.mp3','./win.mp3']);
    await checkTemplateSaveRetry(page);
    if (checkSession) {
      await assertRetiredScheduleConfirmation(page);
      await assertRetiredTemplateSave(page);
      await assertTemplateMutationIsolation(page);
    }
    assert.deepEqual(errors,[]);
    writeFileSync(path.join(dir,'daily-rows.json'),JSON.stringify(dailyRows));
    writeFileSync(path.join(dir,'summaries.json'),JSON.stringify(summaries));
    writeFileSync(path.join(dir,'detail-rows.json'),JSON.stringify(detailRows));
    writeFileSync(path.join(dir,'schedule-cards.json'),JSON.stringify(cards));
    writeFileSync(path.join(dir,'template-list.json'),JSON.stringify(templateList));
    writeFileSync(path.join(dir,'template-validation.json'),JSON.stringify(validations));
    writeFileSync(path.join(dir,'template-fields.json'),JSON.stringify(templateFields));
    writeFileSync(path.join(dir,'template-pattern-edits.json'),JSON.stringify(patternEdits));
    writeFileSync(path.join(dir,'template-cache.json'),JSON.stringify(cache));
    writeFileSync(path.join(dir,'account-grid.json'),JSON.stringify(accountGrid));
    writeFileSync(path.join(dir,'account-header.json'),JSON.stringify(accountHeader));
    writeFileSync(path.join(dir,'account-metrics.json'),JSON.stringify(accountMetrics));
    writeFileSync(path.join(dir,'account-status.json'),JSON.stringify(accountStatus));
    writeFileSync(path.join(dir,'board-templates.json'),JSON.stringify(boardTemplates));
    writeFileSync(path.join(dir,'window-assignments.json'),JSON.stringify(assignments));
    writeFileSync(path.join(dir,'audio-prefs.json'),JSON.stringify(audioPrefs));
    writeFileSync(path.join(dir,'unbind-rules.json'),JSON.stringify(unbindRules));
    writeFileSync(path.join(dir,'navigation.json'),JSON.stringify(navigation));
    writeFileSync(path.join(dir,'notices.json'),JSON.stringify(notices));
    writeFileSync(path.join(dir,'template-numeric-edits.json'),JSON.stringify(numericEdits));
    writeFileSync(path.join(dir,'calls.json'),JSON.stringify(calls,null,2));
    writeFileSync(path.join(dir,'dom.json'),JSON.stringify(Object.fromEntries([...states].map(([name,s])=>[name,s.dom]))));
    return {states,calls,dailyRows,summaries,detailRows,cards,templateList,templateDefaults,validations,templateFields,patternEdits,numericEdits,cache,accountGrid,accountMetrics,accountStatus,boardTemplates,assignments,audioPrefs,unbindRules,navigation,notices,accountHeader};
  } finally { await context.close(); }
}

async function main() {
  const [reference,candidate,runtime,output] = process.argv.slice(2);
  if (!(reference && candidate && runtime && output)) {
    throw Error('Usage: node scripts/check-ui-parity.cjs <reference checkout> <candidate checkout> <Playwright runtime> <output directory>');
  }
  process.env.PLAYWRIGHT_BROWSERS_PATH = path.resolve(runtime,'browsers');
  const { chromium } = require(path.resolve(runtime,'driver/package'));
  // Fully rasterize each frame in the same order on both checkouts. The modal's
  // backdrop samples gradients from the toolbar behind it.
  const browser = await chromium.launch({executablePath:chromium.executablePath(),headless:true,
    args:['--disable-gpu','--disable-partial-raster','--num-raster-threads=1','--run-all-compositor-stages-before-draw']});
  try {
    const before = await capture(browser,path.resolve(reference),path.join(output,'reference'));
    const after = await capture(browser,path.resolve(candidate),path.join(output,'candidate'),true);
    assert.deepEqual(after.templateDefaults,before.templateDefaults,'Template defaults or field order differed');
    assert.deepEqual(after.templateList,before.templateList,'Template cards or selection differed; see template-list.json');
    assert.deepEqual(after.validations,before.validations,'Template validation differed; see template-validation.json');
    for(const [i,fields] of before.templateFields.entries())
      assert.deepEqual(after.templateFields[i],fields,`Template fields differed in case ${i}; see template-fields.json`);
    assert.deepEqual(after.patternEdits,before.patternEdits,'Pattern edits differed; see template-pattern-edits.json');
    assert.deepEqual(after.cache,before.cache,'Template cache or draft merge differed; see template-cache.json');
    assert.deepEqual(after.accountGrid,before.accountGrid,'Account grid state differed; see account-grid.json');
    for(const [i,batch] of before.accountMetrics.entries())
      assert.deepEqual(after.accountMetrics[i],batch,`Account metrics differed in batch ${i}; see account-metrics.json`);
    assert.deepEqual(after.accountStatus,before.accountStatus,'Task badges, deadlines or sounds differed; see account-status.json');
    assert.deepEqual(after.boardTemplates,before.boardTemplates,'Board template selections differed; see board-templates.json');
    assert.deepEqual(after.assignments,before.assignments,'Window bindings or persisted cache differed; see window-assignments.json');
    assert.deepEqual(after.audioPrefs.forms,before.audioPrefs.forms,'Notification form differed; see audio-prefs.json');
    if (before.audioPrefs.supportsCustomAudio) {
      assert.deepEqual(after.audioPrefs.events,before.audioPrefs.events,'Audio events differed; see audio-prefs.json');
    }
    assert.deepEqual(after.unbindRules,before.unbindRules,'Account rule labels, prompts or conflict recovery differed');
    assert.deepEqual(after.navigation,before.navigation,'Navigation focus, accessibility state or entry sequence differed');
    assert.deepEqual(after.notices,before.notices,'Notice text, link or rotation sequence differed');
    assert.deepEqual(after.accountHeader,before.accountHeader,'Account masking or expiration fields differed');
    assert.equal(after.numericEdits.length,before.numericEdits.length);
    for(const [i,edit] of before.numericEdits.entries())
      assert.deepEqual(after.numericEdits[i],edit,`Numeric field change ${i} differed; see template-numeric-edits.json`);
    for (const mode of ['all','running']) {
      assert.equal(after.cards[mode].length,before.cards[mode].length,`Schedule card count differed for ${mode}`);
      for (const [i,row] of before.cards[mode].entries()) {
        assert.deepEqual(after.cards[mode][i],row,`Schedule card ${mode}[${i}] differed; see schedule-cards.json`);
      }
    }
    assert.deepEqual(after.calls,before.calls,'Desktop requests differed; see calls.json');
    for (const [index,row] of before.dailyRows.entries()) {
      assert.equal(after.dailyRows[index],row,`Daily report row ${index} differed; see daily-rows.json`);
    }
    for (const [index,summary] of before.summaries.entries()) {
      assert.deepEqual(after.summaries[index],summary,`Summary case ${index} differed; see summaries.json`);
    }
    for (const [index,row] of before.detailRows.entries()) {
      assert.equal(after.detailRows[index],row,`Detail row ${index} differed; see detail-rows.json`);
    }
    for (const [name,previous] of before.states) {
      const current = after.states.get(name);
      assert.deepEqual(current.dom,previous.dom,name+' controls or focus differed; see dom.json');
      assert.ok(current.pixels.equals(previous.pixels),name+' screenshot differed');
    }
    console.log(`PASS ${after.states.size} views, ${after.calls.history.length} history queries, ${after.calls.gifts.length} synthetic gift request, ${after.calls.settings.length} notification save and ${after.calls.shell.length} shell requests (Chromium ${browser.version()})`);
  } finally { await browser.close(); }
}
main().catch(error=>{console.error(error);process.exitCode=1;});
