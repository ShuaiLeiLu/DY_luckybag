use super::*;
use gtk::prelude::*;
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requires a GTK display and WebKitGTK"]
fn packaged_login_dispatches_the_original_request() {
    gtk::init().unwrap();
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    window.add(&container);
    let mut context = WebContext::new(None);
    let status = Rc::new(RefCell::new(None));
    let observed = status.clone();
    let _view = workbench_page(&mut context, &DocumentLifetime::default())
        .with_initialization_script_for_main_only(
            r#"
            window.addEventListener('error', e => window.ipc.postMessage('qa-error:' + e.message));
            window.addEventListener('load', () => {
                const find = id => document.getElementById(id);
                const freshTemplate=defaultTemplateConfig('redBag');
                const subtypeDraft={redBagRange:'gift',redBagSubTypes:['common_gift','legacy','common_gift']};
                templateDialog.showSubtypes(subtypeDraft);
                const giftType=document.querySelector('[data-red-subtype="common_gift"]');
                const diamondType=document.querySelector('[data-red-subtype="like_diamond"]');
                if (!giftType.checked || diamondType.checked) throw Error('saved subtype checkboxes');
                if (!templateDialog.changeSubtype(subtypeDraft,'like_diamond',true) ||
                    subtypeDraft.redBagSubTypes.value.join(',')!=='common_gift,like_diamond' ||
                    subtypeDraft.redBagRange.value!=='all') throw Error('subtype edit');
                if (Object.keys(freshTemplate).length!==57 || freshTemplate.taskModelVersion!==5 ||
                    freshTemplate.redBagSubTypes.value.join(',')!=='common_diamond,heart_diamond,like_diamond' ||
                    freshTemplate.redBagTotalDiamonds.max!==null) throw Error('template default schema');
                const priorTemplate={smallLimitOnlineTotal:false,secondInspect:null,customLegacy:0};
                templateDialog.previewPattern('ﬄ付');
                if (find('template-lottery-pattern-preview').textContent!=='执行顺序：2 免 → 1 付 → 循环')
                    throw Error('template pattern preview');
                const rhythm={bagMixPattern:{value:'legacy',extra:0}};
                templateDialog.writePattern(rhythm,'无');
                if (rhythm.bagMixPattern.value!=='FFFP' || rhythm.bagMixPattern.extra!==0)
                    throw Error('template pattern fallback');
                templateDialog.rangeScope({lotteryBagScope:'fansClubOnly',minAverageDiamond:{value:'008'}});
                if (find('template-lottery-scope-free').checked || !find('template-lottery-scope-paid').checked ||
                    find('template-lottery-average-min').value!=='8' || find('template-lottery-average-max').value!=='1000')
                    throw Error('legacy range controls');
                templateDialog.fillLotteryDefaults(priorTemplate);
                if (priorTemplate.smallLimitOnlineTotal!==false || priorTemplate.secondInspect!==null ||
                    priorTemplate.customLegacy!==0 || priorTemplate.bagMixPattern.value!=='FFFP' ||
                    'redBagTotalDiamonds' in priorTemplate) throw Error('template legacy backfill');
                const warningBadge=ZUI.StatusBadge({id:'badge-test',tone:'warning',text:'<状态>'});
                if (warningBadge.localName!=='span' || warningBadge.id!=='badge-test' ||
                    warningBadge.className!=='status-tag status-tag--warning' ||
                    warningBadge.textContent!=='<状态>' || warningBadge.childElementCount)
                    throw Error('shared status badge');
                for (const [part,expected] of [['browsers','正在准备 Chromium，完成后将打开浏览器。'],
                    ['driver','正在准备浏览器驱动，请稍候。']]) {
                    window.__zhisuanEmit('zhisuan-runtime-preparing',part);
                    if (find('toast-container').textContent!==expected) throw Error('workspace preparing notification');
                }
                showToast('<保留原文>',true);
                const toast=find('toast-container').firstElementChild;
                if (toast.className!=='floating-toast is-error' || toast.getAttribute('role')!=='status' ||
                    toast.childElementCount!==0 || toast.textContent!=='<保留原文>') throw Error('error notification');
                const oldMeta = currentUserInfo;
                updateCurrentUserMeta({userName:' 13900001234 ',expireTime:'1000'});
                if (find('statusbar-account-masked').textContent!=='139****1234' ||
                    find('account-settings-name').textContent!==' 13900001234 ' ||
                    find('statusbar-expire-item').hidden ||
                    find('summary-expire-time').textContent!=='1970-01-01 08:00:01')
                    throw Error('account header');
                updateCurrentUserMeta({expireTime:0});
                if (!find('statusbar-expire-item').hidden || find('statusbar-expire-item').title ||
                    find('account-settings-expiry').textContent!=='-') throw Error('account expiration reset');
                currentUserInfo=oldMeta; updateCurrentUserMeta({});
                const historyTab=document.querySelector('#workspace-topbar [data-view="history"]');
                busy=true;historyTab.click();
                if (ZApp.getCurrentView()!=='task-board') throw Error('busy navigation');
                busy=false;historyTab.click();
                if (find('history').hidden || !find('task-board').hidden || historyTab.getAttribute('aria-current')!=='page')
                    throw Error('history navigation');
                openView('task-board');
                if (historyTab.hasAttribute('aria-current') || find('task-board').hidden) throw Error('board navigation');
                localStorage.setItem('home_ui_state',JSON.stringify({windowBoundsConfig:{col:213.5}}));
                const arrangeToggle=find('window-arrange-toggle'), arrangePanel=find('window-arrange-panel');
                arrangeToggle.click();
                if (arrangePanel.hidden || arrangeToggle.getAttribute('aria-expanded')!=='true' ||
                    find('window-arrange-columns').value!=='213.5') throw Error('arrangement open');
                find('window-arrange-columns').click();
                if (arrangePanel.hidden) throw Error('click inside arrangement');
                document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}));
                if (!arrangePanel.hidden || arrangeToggle.getAttribute('aria-expanded')!=='false')
                    throw Error('arrangement dismissal');
                localStorage.removeItem('home_ui_state');
                loadedTaskAccountGroupIds=['gone','1'];
                renderTaskAccounts([{id:1,name:'合成分组',windows:[
                    {id:'01',name:'A',totalDiamonds:0.004},{id:'1',name:'B',totalDiamonds:0.004}
                ]},{id:'01',name:'空分组'}]);
                const groups=find('task-account-groups').querySelectorAll('input');
                if (groups.length!==2 || !groups[0].checked || groups[1].checked || !groups[1].disabled ||
                    loadedTaskAccountGroupIds.join()!=='1') throw Error('account group projection');
                busy=true; updateTaskAccountControls();
                if (!groups[0].disabled || !find('task-account-open').disabled) throw Error('busy board');
                busy=false; updateTaskAccountControls();
                if (groups[0].disabled || !groups[1].disabled || find('task-account-open').disabled)
                    throw Error('idle board');
                find('account-grid-rows').querySelector('input').click();
                if (!find('account-grid-select-all').indeterminate ||
                    find('summary-lottery-diamonds').textContent!=='0.01') throw Error('account grid selection');
                find('account-grid-select-all').click();
                if (find('account-grid-rows').querySelectorAll('input:checked').length!==2)
                    throw Error('account grid select all');
                const previousSound = window.playTaskSound, sounds = [];
                window.playTaskSound = sound => sounds.push(sound);
                showLiveLotteryTask({tasks:[{windowId:'01',status:'prepared',progress:{fill:true}}]});
                const statusCell = () => find('account-grid-rows').rows[0].cells[5];
                if (statusCell().textContent !== '休息中：等待参与' ||
                    !statusCell().firstElementChild.classList.contains('status-tag--running')) throw Error('rest badge');
                showLiveLotteryTask({tasks:[{windowId:'01',status:'failed',message:'掉线'}]});
                if (sounds.join() !== 'playErrorSound' || statusCell().textContent !== '掉线' ||
                    !statusCell().firstElementChild.classList.contains('status-tag--error')) throw Error('error badge');
                showLiveLotteryTask(null);
                window.playTaskSound = previousSound;
                availableTemplates=[{id:'01',name:'旧项',payload:null},{id:1,name:'红包',payload:{taskType:{value:'redBag'}}}];
                syncTestBagStartChoices();
                const toolbar=find('test-bag-start-template');
                if (toolbar.options.length!==1 || toolbar.selectedOptions[0].text!=='红包 · 红包')
                    throw Error('toolbar template choices');
                const scheduled={id:'1',scheduleActive:true,templateId:9,templateName:'旧计划'};
                const manual={id:'2',templateId:'gone'};
                loadedTaskAccountGroupIds=['1'];
                renderTaskAccounts([{id:'1',name:'分组',windows:[scheduled,manual]}]);
                const selectors=find('account-grid-rows').querySelectorAll('.cell-template-select');
                if (selectors[0].selectedOptions[0].text!=='旧计划' || selectors[0].value!=='9' ||
                    selectors[1].value!=='01' || manual.boundTemplateId!=='gone') throw Error('row template fallback');
                replaceDeletedTaskWindowTemplate('01',1);
                if (manual.templateId!==1 || scheduled.templateId!==9) throw Error('deleted template fallback');
                availableTemplates=[];
                renderTaskAccounts([]);
                templateCacheKey='fixture-template-cache';
                localStorage.setItem(templateCacheKey,JSON.stringify([
                    {id:'1',revision:1,name:'跳过',payload:{}},
                    {id:2,revision:1,name:'保留',payload:{custom:true}}
                ]));
                const cached=readTemplateCache();
                const normalized=normalizeLoadedTemplates(cached);
                if (normalized.length!==1 || normalized[0].id!==2 || normalized[0].savedPayload===normalized[0].payload)
                    throw Error('template cache');
                localStorage.removeItem(templateCacheKey);
                templateCacheKey=undefined;
                if (find('templates').querySelectorAll('input,select,button,textarea').length !== 121)
                    throw Error('template controls');
                renderTemplates([{id:1,name:'旧模板',revision:1,payload:{taskType:{value:'redBag'},
                    redBagSubTypes:{value:['like_diamond','like_diamond','unknown']}}}]);
                if (find('template-list').querySelector('.template-card__subtitle').textContent !== '点赞钻石红包')
                    throw Error('template list subtype');
                const duplicateRows=[{id:7,name:'甲',payload:{x:1}},{id:'7',name:'乙',payload:{x:2}},
                    {id:7,name:'丙',payload:{x:3}}];
                renderTemplates(duplicateRows);
                if (find('template-list').querySelectorAll('.is-active').length!==2)
                    throw Error('duplicate template selection');
                find('template-payload').value='{"draft":true}';
                find('template-list').children[1].querySelector('button').click();
                if (selectedTemplateId!=='7' || !availableTemplates[0].payload.draft || availableTemplates[2].payload.x!==3)
                    throw Error('draft switch');
                find('template-payload').value='{';
                renderTemplates([{id:'7',name:'更新',payload:{x:4}}]);
                if (editingTemplate.payload.x!==4 || find('template-payload').value!=='{' ||
                    find('template-editor-title').textContent!=='更新') throw Error('unparseable editor refresh');
                templateStore.commit('save',{id:'7',name:'已保存',payload:{x:5}});
                if (readStructuredTemplate().x!==5 || templateStore.dirty ||
                    find('template-list').querySelector('.template-card__name').textContent!=='已保存')
                    throw Error('confirmed template save');
                const survivor={id:8,payload:{cycleRestTaskTemplateId:{label:'引用',value:'别名💎'}}};
                const kept=templateStore.remove([editingTemplate,survivor],{id:'7',aliases:['别名💎']});
                if (kept.length!==1 || kept[0].payload.cycleRestTaskTemplateId.value!=='' ||
                    kept[0].payload.cycleRestTaskTemplateId.label!=='引用' ||
                    survivor.payload.cycleRestTaskTemplateId.value!=='别名💎') throw Error('deleted template alias');
                if (validateTemplateConfig({lotteryRange:'custom'}) !== '自定义福袋范围需要填写最小值和最大值')
                    throw Error('template validation');
                renderTemplates([{id:2,name:'混合',revision:1,payload:{taskType:{value:'lottery'},
                    lotteryBagScope:{value:'all'},lotteryRange:{value:'custom'},bagMixStrategy:{value:'pattern'},
                    bagMixPattern:{value:'免费f付费'},joinCountMode:{value:'smart'}}}]);
                if (find('template-lottery-mix-fields').hidden || find('template-lottery-average-fields').hidden ||
                    !find('template-room-account-limit').disabled ||
                    find('template-lottery-pattern-preview').textContent !== '执行顺序：2 免 → 1 付 → 循环')
                    throw Error('template mix pattern');
                find('template-lottery-duration-enabled').click();
                const duration=find('template-lottery-duration-free');
                if (duration.disabled) throw Error('template budget enablement');
                duration.value='42';
                duration.dispatchEvent(new Event('change'));
                if (readStructuredTemplate().cycleSingleAccountDuration.free !== 42)
                    throw Error('template numeric write');
                find('template-rest-opposite').click();
                if (readStructuredTemplate().cycleRestType.value!==3 || find('template-rest-template').disabled)
                    throw Error('rest type did not update');
                const restTarget=find('template-rest-template');
                restTarget.append(new Option('旧模板','001'));
                restTarget.value='001';
                restTarget.dispatchEvent(new Event('change'));
                if (readStructuredTemplate().cycleRestTaskTemplateId.value!=='001')
                    throw Error('rest target lost its original identifier');
                renderTemplates([]);
                openTemplateDialog('create');
                find('template-dialog-name').value = '新💎';
                find('template-dialog-name').dispatchEvent(new Event('input'));
                if (find('template-dialog').hidden || find('template-dialog-confirm').disabled ||
                    find('template-dialog-name-count').textContent !== '3 / 30') throw Error('template name input');
                const nameInput=find('template-dialog-name');
                nameInput.value='　';
                find('template-dialog-form').dispatchEvent(new Event('submit',{cancelable:true}));
                if (find('toast-container').textContent!=='请输入模板名称' || find('template-dialog').hidden)
                    throw Error('empty template submission');
                find('template-dialog-cancel').click();
                if (!find('template-dialog').hidden || find('template-dialog-name').value !== '')
                    throw Error('template dialog cancel');
                find('reset-template').click();
                find('template-dialog-title').click();
                if (find('template-dialog').hidden) throw Error('dialog content click dismissed');
                find('template-dialog').click();
                if (!find('template-dialog').hidden) throw Error('dialog backdrop click ignored');
                renderTaskSchedules([{id:1,name:'合成计划',state:'running',enabled:true,startTime:'23:00',
                    endTime:'01:00',groupIds:['旧分组'],liveWindowCount:'02'}]);
                const card=find('task-schedules-list').firstElementChild;
                if (!card.classList.contains('is-running') || !card.querySelector('input').checked ||
                    card.querySelectorAll('.schedule-sidebar-card__meta')[1].textContent !== '旧分组 · 模板已失效' ||
                    card.querySelector('.schedule-card__state').textContent !== '运行中 · 02 个窗口')
                    throw Error('schedule card state and metadata');
                renderTaskSchedules([{id:1,name:'等待',state:'waiting',enabled:true},
                    {id:1,name:'停止中',state:'stopping',enabled:false}]);
                const runningFilter=document.querySelector('[data-schedule-filter="running"]');
                runningFilter.click();
                const runningList=find('task-schedules-list');
                if (runningFilter.textContent!=='运行中 (1)' || runningList.children.length!==1 ||
                    runningList.querySelector('strong').textContent!=='停止中')
                    throw Error('schedule running filter');
                const selectedCard=runningList.firstElementChild;
                runningFilter.click();
                if (runningList.firstElementChild!==selectedCard) throw Error('schedule filter repeated');
                workbenchRules.scheduleEditor.message(true,'读取失败');
                renderTaskSchedules([]);
                if (!find('task-schedules-empty').hidden || find('task-schedules-error').hidden)
                    throw Error('schedule load error');
                workbenchRules.scheduleEditor.message(true,'');
                document.querySelector('[data-schedule-filter="all"]').click();
                editTaskSchedule({name:'跨日计划',startTime:'23:00',endTime:'02:00',enabled:false});
                if (find('task-schedule-editor-title').textContent !== '编辑定时任务' ||
                    find('task-schedule-end').value !== '02:00' ||
                    !find('task-schedule-create-enabled').hidden) throw Error('schedule edit');
                editTaskSchedule();
                find('task-schedule-form').requestSubmit();
                if (find('task-schedule-error').textContent !== '请填写名称、分组、模板及起止时间' ||
                    find('task-schedule-start').value !== '09:00') throw Error('schedule validation');
                const legacyPlan={id:7,revision:0,name:'　跨日💎　',browserGroupIds:['03','7'],
                    templateId:'001',startTime:'22:00',endTime:'03:00',enabled:false};
                editTaskSchedule(legacyPlan);
                const planDraft=workbenchRules.scheduleEditor.readForm(legacyPlan);
                if (!planDraft || planDraft.name!=='跨日💎' || planDraft.id!==7 || planDraft.revision!==0 ||
                    planDraft.templateId!=='001' || planDraft.browserGroupIds.join(',')!=='03,7' ||
                    planDraft.startTime!=='22:00' || planDraft.endTime!=='03:00' || 'enabled' in planDraft ||
                    !find('task-schedule-error').hidden) throw Error('schedule legacy edit payload');
                editTaskSchedule();
                renderHistory({total:41,page:'02',pageSize:20,
                    dailyOverview:{accountCount:1,lotteryEarned:0.5,lotterySpent:1},
                    records:[{legacyDetails:{
                    date:'2026-10-09',lottery_participant_count:'3',lottery_win_count:1,
                    wallet_diamonds:'0009'
                }}]});
                const cells = find('history-rows').rows[0].cells;
                if (cells.length !== 14 || cells[4].textContent !== '33.33%' ||
                    cells[13].textContent !== '0009') throw Error('daily history metrics');
                if (find('history-page').textContent !== '02 / 3 页' || find('history-next').disabled ||
                    find('history-jump-input').max !== '3' || find('kpi-net').textContent !== '-0.5' ||
                    !find('kpi-net').classList.contains('net-loss')) throw Error('daily history summary');
                busy=true;
                document.querySelector('[data-history-mode="gift"]').click();
                busy=false;
                if (historyView.mode!=='daily') throw Error('busy report mode switched');
                for (const [kind,count] of [['daily',14],['winning',10],['gift',9]]) {
                    historyView.mode=kind;
                    renderHistory({records:[]});
                    const empty=find('history-rows').rows[0].cells[0];
                    if (empty.colSpan!==count || empty.className!=='empty' || empty.textContent!=='暂无数据')
                        throw Error('report empty row '+kind);
                }
                for (const [mode,expected] of [['winning','1时1分1秒'],['gift','本地账号']]) {
                    workbenchRules.history.mode = mode;
                    renderHistory({records:[{item:'测试',legacyDetails:{
                        stay_seconds:'3661',account_nickname:'本地账号',gift_count:0
                    }}]});
                    const row = find('history-rows').rows[0];
                    if (row.lastElementChild.textContent !== expected) throw Error(mode+' detail row');
                    if (mode === 'gift' && !row.cells[3].textContent.includes('测试 × 0'))
                        throw Error('zero gift count');
                }
                const fallbackQuery={kind:0,page:'02'};
                historyView.beginQuery(fallbackQuery);
                if (fallbackQuery.kind!=='gift' || fallbackQuery.page!=='02') throw Error('history query fallback');
                historyView.beginQuery({kind:'archived'});
                if (historyView.mode!=='gift') throw Error('unknown history kind changed tab');
                renderHistory({records:[{item:'原名',legacyDetails:{gift_id:'007',anchor_name:'<主播>',
                    gift_image_url:['https://invalid'],anchor_home_url:'HTTPS://fixture.test/anchor'}}]});
                const giftRow=find('history-rows').rows[0];
                const link=giftRow.querySelector('a.anchor-link');
                if (link?.textContent!=='<主播>' || link.title!=='打开主播【<主播>】的主页' ||
                    giftRow.querySelector('.gift-cell__fallback')?.dataset.missingGiftImage!=='007')
                    throw Error('report media fallback');
                workbenchRules.history.mode = 'daily';
                const oldCatalog=taskAccountCatalog, groupFilter=find('history-groups');
                groupFilter.replaceChildren(new Option('1','1',false,true));
                taskAccountCatalog=[{name:1},{name:'1'},{name:'甲'},{name:'甲'},{name:''}];
                renderHistoryGroupOptions();
                if (JSON.stringify(Array.from(groupFilter.options,o=>[o.value,o.selected]))!==
                    JSON.stringify([['1',false],['1',true],['甲',false]])) throw Error('history group names');
                taskAccountCatalog=oldCatalog;
                renderHistoryGroupOptions();
                find('history-window').value = ' 001 ';
                find('history-keyword').value = '不用于日报';
                const dailyQuery = currentHistoryFilter(2);
                if (dailyQuery.windowName !== '001' || dailyQuery.page !== 2 ||
                    dailyQuery.granularity !== 'daily' || 'keyword' in dailyQuery)
                    throw Error('history query fields');
                resetHistory();
                if (find('history-window').value || find('history-keyword').value ||
                    find('history-from').value !== find('history-through').value)
                    throw Error('history reset');
                document.querySelector('[data-settings-tab="notifications"]').click();
                if (document.querySelector('[data-settings-panel="notifications"]').hidden ||
                    find('feishu-daily-time').value !== '20:00') throw Error('notification initial state');
                find('feishu-daily-report').click();
                if (find('feishu-daily-time').disabled || find('feishu-daily-range').disabled)
                    throw Error('daily report controls');
                workbenchRules.settings.notificationForm({playWinSound:'legacy',dailyReportEnabled:false,
                    feishuWebhook:'  HTTPS://example.test/fixture  ',dailyReportRange:'unknown',dailyReportTime:'25:00'});
                const draft=workbenchRules.settings.notificationDraft();
                if (draft.feishuWebhook!=='HTTPS://example.test/fixture' || draft.dailyReportRange!=='today' ||
                    draft.dailyReportTime!=='20:00' || draft.playWinSound || !find('feishu-daily-range').disabled)
                    throw Error('notification legacy form');
                find('feishu-notification-webhook').value='http://example.test/fixture';
                let validation='';
                try { workbenchRules.settings.notificationDraft(); } catch (err) { validation=err.message; }
                if (validation!=='Webhook 地址必须使用 HTTPS') throw Error('notification URL validation');
                find('notification-sounds-form').reset();
                if (find('feishu-daily-time').value !== '') throw Error('notification reset');
                if (!find('backpack-room-probe-form') || find('backpack-room-probe-concurrency').value !== '3' ||
                    !find('backpack-room-probe-close').checked) throw Error('backpack control defaults');
                const pack = workbenchRules.backpack;
                const groupSelect=document.createElement('select');
                groupSelect.multiple=true;
                groupSelect.append(new Option('保留','01',false,true));
                const groupsForPicker=[{id:1,name:'甲',windows:[{id:0}]},{id:'01',name:'乙',windows:[
                    {id:'007',seq:'09',name:'一'},{id:'007',seq:0,name:'二'}]}];
                pack.groupOptions(groupSelect,groupsForPicker);
                const selectedGroups=pack.groupWindows(groupSelect,groupsForPicker);
                if (groupSelect.selectedIndex!==1 || groupSelect.options[1].defaultSelected ||
                    selectedGroups.length!==2 || selectedGroups[0].seq!==9 || selectedGroups[1].seq!==2 ||
                    selectedGroups[1].id!=='007') throw Error('backpack group selection and sequence');
                const windowRow=find('backpack-window-view').content.firstElementChild.cloneNode(true);
                pack.fillWindowRow(windowRow,{id:'009',name:'<甲>',seq:'01',groupName:'组'},
                    {status:'success',gifts:[{count:'04'},{count:-1}]},true,true);
                if (!windowRow.classList.contains('is-active') || !windowRow.querySelector('input').checked ||
                    windowRow.querySelector('input').value!=='009' || windowRow.querySelector('strong').textContent!=='<甲>' ||
                    windowRow.querySelector('.backpack-account-badge').textContent!=='3 件')
                    throw Error('inventory window row');
                pack.detailHeader({name:'{seq}',seq:'01',groupName:'<组>'},{status:'success',diamonds:'0009'});
                if (find('backpack-detail-title').textContent!=='窗口：{seq} · 序号：#01 · 分组：<组>' ||
                    find('backpack-detail-wallet').textContent!=='钱包钻石 0009' ||
                    find('backpack-detail-status').className!=='status-tag status-tag--running')
                    throw Error('inventory detail header');
                const giftCard=backpackGiftCard('礼物 <A>','',pack.cardLabels(true,'02','03',0,'长期有效'));
                if (giftCard.querySelector('.backpack-gift-card__title strong').textContent!=='礼物 <A>' ||
                    giftCard.querySelector('small').textContent!=='02 钻 · 长期有效' ||
                    giftCard.querySelector('.backpack-gift-card__qty').textContent!=='×03')
                    throw Error('gift card labels');
                pack.pane(false,2,true);
                pack.emptyDetail(false,'<窗口出错>');
                const inventoryProblem=find('backpack-detail-gifts').firstElementChild;
                if (!find('backpack-aggregate-pane').hidden || find('backpack-detail-pane').hidden ||
                    find('backpack-summary-switch-count').textContent!=='2 种' ||
                    inventoryProblem.dataset.error!=='true' || inventoryProblem.textContent!=='<窗口出错>' ||
                    inventoryProblem.childElementCount!==0) throw Error('inventory detail pane');
                const giftIcon=pack.giftIcon('HTTPS://example.test/icon','合成礼物');
                if (giftIcon.firstElementChild.alt!=='合成礼物') throw Error('gift icon alt');
                giftIcon.firstElementChild.dispatchEvent(new Event('error'));
                if (giftIcon.textContent!=='礼' || giftIcon.childElementCount) throw Error('gift icon fallback');
                pack.pane(true,0,true);
                pack.initialProgress(8,1);
                if (find('backpack-clean-progress').value!==13 ||
                    find('backpack-clean-summary').textContent!=='共 8 个窗口（成功 0 · 失败 0 · 跳过 1） 已送出 0 个礼物 · 折合 0 钻')
                    throw Error('initial backpack progress');
                pack.showSummary(3,{items:[{}],successCount:2,failedCount:1,totalGifts:2.5,
                    totalValue:4.5,unknownPriceCount:1,nextExpiry:new Date(2027,0,2,3,4).getTime()/1000});
                if (find('backpack-summary-failed-wrap').hidden || find('backpack-summary-failed').textContent!=='1' ||
                    find('backpack-summary-value-label').textContent!=='已知礼物价值' ||
                    find('backpack-summary-value').textContent!=='4.5 钻' ||
                    find('backpack-summary-expiry').textContent!=='01-02 03:04') throw Error('backpack summary');
                if (pack.count([{name:'Ａ星（限时）',count:2}], ['A星']) !== 2)
                    throw Error('backpack gift matching');
                find('auth-tab-register').click();
                find('auth-submit').click();
                if (find('username-error').textContent !== '请输入用户名' ||
                    document.activeElement !== find('username')) throw Error('register field validation');
                find('password').value = 'Fixture42';
                find('password').dispatchEvent(new Event('input'));
                if (find('password-strength').dataset.level !== 'strong') throw Error('password indicator');
                find('toggle-password-visibility').click();
                if (find('password').type !== 'text') throw Error('password visibility');
                find('auth-tab-login').click();
                if (!find('confirm-password-field').hidden || find('password').value ||
                    find('password').type !== 'password') throw Error('login mode restoration');
                find('username').value = 'linuxqa01';
                find('password').value = 'Fixture42';
                const answered = ZUI.confirm({title:'合成确认',content:'校验文本',okText:'继续',danger:true});
                const sheet = document.querySelector('body > [role="alertdialog"]');
                const ok = sheet.querySelector('.mac-sheet__footer .danger');
                if (document.activeElement!==ok || sheet.querySelector('.zui-confirm__content').textContent!=='校验文本')
                    throw Error('confirmation body or focus');
                sheet.querySelector('h3').click();
                if (!sheet.isConnected) throw Error('confirmation closed on interior click');
                document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}));
                if (sheet.isConnected) throw Error('confirmation still open');
                answered.then(value=>{
                    if (value!==false) window.ipc.postMessage('qa-error:confirmation returned wrong result');
                    else find('auth-submit').click();
                });
            });
        "#,
            true,
        )
        .with_ipc_handler(move |request| {
            let uri = request.uri().to_string();
            if request.body().starts_with("qa-error:") {
                *observed.borrow_mut() = Some(Err(request.body().clone()));
            } else if let Some(call) = Call::parse(&uri, request.body())
                && call.method == "Workspace.Request"
                && call.args.first() == Some(&json!("login"))
            {
                *observed.borrow_mut() = Some(Ok(call.args[1].clone()));
            }
        })
        .build_gtk(&container)
        .unwrap();
    window.show_all();
    let deadline = Instant::now() + Duration::from_secs(15);
    while status.borrow().is_none() && Instant::now() < deadline {
        gtk::main_iteration_do(false);
        std::thread::sleep(Duration::from_millis(5));
    }
    let result = status
        .take()
        .expect("no login request from the real page")
        .unwrap();
    assert_eq!(result["userName"], "linuxqa01");
    assert_eq!(result["password"], "Fixture42");
}
