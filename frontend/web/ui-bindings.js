'use strict';

function templateObject(value) {
  return value && typeof value === 'object' && !Array.isArray(value) ? value : null;
}

function templateChoiceValue(value) {
  const box = templateObject(value);
  return box ? box.value : value;
}

function displayOptionalTemplateNumber(raw) {
  const empty = raw == null || raw === '';
  let value = NaN;
  if (!empty) {
    try { value = Number(raw); } catch { value = NaN; }
  }
  return workbenchRules.optionalNumberValid(value, empty) ? String(value) : '';
}

let backpackInventories = new Map();
let backpackQueriedAccounts = [];

// Synchronous calls borrow WebView data for the current operation.
const workbenchRules = (() => {
  let active = '';
  let domPopulation, domCheckbox, badge;
  let arrangementStorage, arrangementRequest;
  const decoder = new TextDecoder();
  const text = (offset, length) => decoder.decode(new Uint8Array(exports.memory.buffer, offset, length));
  function utf16Text(ptr,length) {
    const units = new Uint16Array(exports.memory.buffer,ptr,length);
    let value = '';
    for (let i=0; i<length; i+=4096) value += String.fromCharCode(...units.subarray(i,i+4096));
    return value;
  }
  const element = (offset, length) => document.querySelector(text(offset, length));
  let scheduleList, scheduleError;
  let subtypeCatalog, cardList, activeCards;
  let defaultsTarget, defaultsKind;
  let templateSubmission;
  let mutationDetail, templateMutation, templateWrite, templateSync, templateRead;
  let incomingTemplates, cacheRead;
  let dialogEvent;
  let editorEvent, payloadEdit;
  let choiceUpdate, choiceEvent;
  let averageConfig, bindAverage;
  const lotteryScopes = ['all','freeOnly','fansClubOnly'];
  let fieldDefaults, subtypeInput, subtypeSelection;
  let validation, validationError;
  let templateMerge, editorRecord, editorDraft;
  let removal;
  let confirmedChange;
  const templatePayloadKeys = ['payload','savedPayload'];
  let gridRow, gridWindow, gridMember, gridIdentity, selectionInputs, gridMenu;
  let gridBinding, gridView, gridChangeTarget, gridContextAction, gridAction, gridImportError;
  let boardPageEvent;
  const boardPageActions = {
    manager: () => window.openCkManagerModal?.(),
    refresh: () => void refreshTaskAccounts(),
    groupsChanged: event => workbenchRules.accountGrid.selectionChanged(event,true),
    loadGroups: () => loadTaskAccountGroups(),
    remove: event => void workbenchRules.accountGrid.removeSelected(event.currentTarget),
    preventSubmit: event => event.preventDefault(),
    templateChanged: () => updateBoardTemplateControls(),
    editTemplate: () => workbenchRules.accountGrid.editSelectedTemplate(),
    stop: () => void workbenchRules.accountGrid.stopSelected(),
    start: () => void startBoardTasks(selectedTaskAccounts()),
    rowsChanged: event => workbenchRules.accountGrid.selectionChanged(event),
    selectAll(event) {
      const inputs = get('account-grid-rows').querySelectorAll('input[name="task-account-window"]');
      workbenchRules.accountGrid.selectAll(inputs,event.currentTarget.checked);
    },
    copyCell: event => workbenchRules.accountGrid.copyCell(event),
    assignTemplate: event => void workbenchRules.accountGrid.assignSelectedTemplate(event.currentTarget),
  };
  const splitters = [];
  const pageResetCallbacks = [];
  let confirmation;
  let taskMessage, taskDisplay, taskWindow, audioRows, taskAudio;
  let picker;
  let assignment;
  let accountGroups;
  let patternConfig, mixConfig;
  let numericConfig, numericField, bindNumeric;
  let restChoices;
  let schedulePoll, scheduleRead;
  let scheduleReply, scheduleSave;
  let scheduleAction;
  let scheduleMount, schedulePageEvent;
  let scheduleFields, schedulePayload, scheduleTemplatePicker;
  let scheduleGroupPicker;
  let scheduleCard, scheduleCardBinding;
  let boardPreferenceValue;
  let collectionSnapshot, managerRows, managerPanel, managerList, managerRemoval, managerReview, managerNotice;
  let managerImport, managerImportFlow;
  let managerPage, managerGroupProjection, cookieStorage;
  const managerKeys = new Map();
  let collectionReply, collectionPoll, collectionUsable, collectionConfirm;
  const collectionMethods = [
    'Workspace.LotteryCollectionStatus',
    'Workspace.StartLotteryCollection',
    'Workspace.StopLotteryCollection',
    'Workspace.SetLotteryCollectionThreadCount',
  ];
  let loginRestore;
  let rememberedRecord;
  let expiryLabel, inventoryError;
  let giftCard, inventoryDetail, inventorySidebar, inventoryRow;
  let inventoryGroups, backpackFilters, clickedInventoryFilter, backpackLog;
  let inventory, inventorySource;
  // Keep raw JSON values so display coercion and the submitted rule version match the API response.
  const unbindValues = {};
  let unbindPatch, unbindConfirmation, accountError;
  let noticeRows = [], noticePayload, noticeTimer = 0;
  let beijingFormatter, formattedDate;
  let navigation;
  let toastMessage, toastTimer = 0;
  let bannerMessage;
  let notificationFields;
  let audioSourceUpdate;
  const soundSources = [], audioPlayers = [];
  let historyHeaderRow, historyTable, queryInputs, queryResult;
  let historyEvent, historyLoad, historyRefreshPending;
  let reportFrame;
  let historyGroups;
  let editorProjection;
  let inventoryPane;
  let boardGroupProjection, boardGroupSearch, workspaceStorageKey, workspaceTemplateCache;
  let removedSnapshot;
  let boardRead, boardTaskSnapshot, livePoll;
  let liveProjection;
  let inventoryQuery, backpackRoom;
  let backpackEvent, backpackAction, backpackOpenReply, activeBackpackButton;
  let clearBatch;
  let clearResult;
  let currentOperation, operationButton;
  let currentReply, currentRequest;
  let authControlEvent;
  let authEntryMessage, authStatusText, registeredFields, loginSession, submittedAuth;
  let runtimeStatus, runtimeReply, runtimeConfig, runtimeProbe, runtimeConfigRequest, runtimeDraftStatus, runtimeRetryTimer = 0;
  let diagnosticsState = {}, diagnosticsRead;
  let settingsTarget, removedTagCount;
  let diagnosticsRejection;
  let settingsSubmission, settingsFormResult, settingsPayload, unbindDialog, preferenceRead;
  let savedAccountExpiry, cardRuleLoader, toggledAccountCard;
  let settingsDrawerEvent, settingsOpenGuard;
  const diagnosticsFields = [];
  let pickerValues, pickerOptions, pickerSnapshot, pickerDrawing, pickerControl, pickerClick, pickerBinding;
  let historyImages;
  let rawHistoryPage;
  let reportRow, rowDetails, rowRecord, rowCell, giftWrapper;
  let summaryFields, summaryRoot;
  const historyModes = ['daily', 'winning', 'gift'];
  const { exports } = new WebAssembly.Instance(workbenchModule, {
    view: {
      board_write_concurrency() { get('board-task-concurrency').value = boardPreferenceValue; },
      board_preference_notice(p,n,detail,failed) {
        const label = text(p,n);
        showToast(detail ? (failed ? boardPreferenceValue : label + String(boardPreferenceValue)) : label,!!failed);
      },
      board_preference_exists(s,n) { return !!element(s,n); },
      board_preference_disabled(s,n) { return !!element(s,n)?.disabled; },
      board_preference_read_number(s,n) { return element(s,n)?.valueAsNumber ?? NaN; },
      board_preference_checked(s,n) { return !!element(s,n)?.checked; },
      board_preference_listen(s,n,e,m,action) {
        element(s,n)?.addEventListener(text(e,m),() => exports.board_preference_event(action));
      },
      board_request_read_concurrency(request) { void readBoardConcurrency(request); },
      board_request_save_concurrency(value) { void saveBoardConcurrency(value); },
      board_request_pin(saving,requested) { void setBoardPin(!!saving,!!requested); },
      board_page_install_bridge() {
        const catalog = workbenchRules.boardRefresh.catalog;
        const storage = workbenchRules.workspaceStorage;
        Object.assign(globalThis,{
          selectedTaskAccounts:selectedBoardAccounts,
          selectedTaskAccountGroups:selectedBoardGroups,
          restoreTaskAccountLoadState:storage.restoreGroups,
          persistTaskAccountLoadState:storage.saveGroups,
          loadedTaskAccountWindows:workbenchRules.workspaceWindows,
          taskWindowTemplateCacheKey:storage.templateKey,
          readTaskWindowTemplateCache:storage.readTemplates,
          writeTaskWindowTemplateCache:storage.writeTemplates,
          resolveTaskWindowTemplates:resolveBoardTemplateCache,
          replaceDeletedTaskWindowTemplate:replaceBoardTemplateCache,
          importCollectionCookiesForTask:importBoardGroupCookies,
          loadTaskAccountGroups:loadSelectedBoardGroups,
          liveLotteryMembers:boardTaskMembers,
          liveLotteryActive:() => workbenchRules.accountGrid.hasActiveMembers(boardTaskMembers(liveLotteryTask)),
          showLiveLotteryTask:publishBoardTask,
          refreshLiveLotteryTask:refreshLive,
          updateTaskAccountControls:updateBoardControls,
          syncTestBagStartChoices:syncBoardTemplateChoices,
          showTaskAccountContextMenu:showBoardContextMenu,
          renderTaskAccounts:renderBoardCatalog,
          refreshTaskAccounts:catalog,
          syncAccountWorkspaceView:workbenchRules.accountGrid.redraw,
        });
        window.refreshTaskAccounts = catalog;
      },
      board_page_present() { return !!get('task-board'); },
      board_page_listen(s,n,e,m,index) {
        element(s,n)?.addEventListener(text(e,m),event => {
          const previous = boardPageEvent;
          boardPageEvent = event;
          try { exports.board_page_event(index,busy); }
          finally { boardPageEvent = previous; }
        });
      },
      board_page_dispatch(p,n) { boardPageActions[text(p,n)](boardPageEvent); },
      board_page_bind_panels() {
        workbenchRules.arrangement.mount();
        workbenchRules.scheduleEditor.mount(get('task-schedules'),get('task-schedule-modal'));
        workbenchRules.mountSplitters();
      },
      board_page_register() {
        ZApp.onView('task-board',{onEnter:exports.board_page_enter});
        ZApp.registerReset(exports.board_page_reset);
      },
      board_page_refresh_catalog() { void refreshTaskAccounts(); },
      board_page_refresh_live() { void refreshLiveLotteryTask(); },
      board_page_refresh_schedules() { void refreshTaskSchedules(); },
      board_page_enter_collection() {
        if (typeof enterCollectionView === 'function') void enterCollectionView();
        else if (typeof loadBoardCollectionSnapshot === 'function') void loadBoardCollectionSnapshot();
      },
      board_page_clear_live() { showLiveLotteryTask(); },
      board_page_clear_groups() {
        get('task-account-groups')?.replaceChildren();
        loadedTaskAccountGroupIds = [];
      },
      board_page_clear_catalog() { taskAccountCatalog = []; },
      board_page_redraw() { syncAccountWorkspaceView(); },
      collection_field(s,n,k,m,f,l,d,r) {
        const node = element(s,n);
        if (node) node[text(k,m)] = String(collectionSnapshot?.[text(f,l)] ?? text(d,r));
      },
      collection_thread_label(p,n,s,m,f,k) {
        const node = get('board-collect-state');
        if (node) node.textContent = text(p,n) + String(collectionSnapshot?.activeThreadCount ?? collectionSnapshot?.threadCount ?? text(f,k)) + text(s,m);
      },
      manager_cookie_storage(p,n) {
        try {
          const list = JSON.parse(localStorage.getItem(text(p,n)) ?? '[]');
          cookieStorage.source = Array.isArray(list) ? list : [];
        } catch { cookieStorage.source = []; }
        return cookieStorage.source.length;
      },
      manager_cookie_ck(index) {
        const entry = cookieStorage.source[index];
        if (!entry || typeof entry.ck !== 'string') return -1;
        active = entry.ck;
        return active.length;
      },
      manager_cookie_status(index) {
        const status = cookieStorage.source[index].status;
        return typeof status === 'number' ? status : NaN;
      },
      manager_cookie_emit(index,ckOnly) {
        const entry = cookieStorage.source[index];
        cookieStorage.result.push(ckOnly ? entry.ck : entry);
      },
      manager_row_status(index) {
        const status = managerRows[index].status;
        return typeof status === 'number' ? status : NaN;
      },
      manager_row_key(index) { return managerKey(managerRows[index].key); },
      manager_reset_keys() { managerKeys.clear(); },
      manager_picker_open(open) { managerPanel.setPickerOpen(!!open); },
      manager_reload_records() { managerPanel.reloadRecords(); },
      manager_render_panel() { managerPanel.render(); },
      manager_load_panel_groups() { void managerPanel.loadGroups(); },
      manager_publish_closed() { managerPanel.publish(); },
      manager_clear_account_view() { managerPanel.clearAccount(); },
      manager_review_notice(p,n,detail,failed) {
        showToast(detail ? managerReview?.error?.message ?? managerNotice : text(p,n),!!failed);
      },
      manager_review_refresh() { managerPanel.refresh(); },
      manager_review_status(index) {
        const status = managerReview.statuses[index];
        return typeof status === 'number' ? status : NaN;
      },
      manager_review_assign(index,status) { managerReview.entries[index].status = status; },
      manager_review_invalid(p,n) { managerReview.error = new Error(text(p,n)); },
      manager_review_request(manual,request,p,n) {
        const frame = managerReview;
        frame.pending = runManagerReview(frame,!!manual,request,text(p,n));
      },
      manager_review_loading(loading) { managerReview.hooks.loading(!!loading); },
      manager_review_read() {
        try { managerReview.statuses = unwrap(managerReview.reply); }
        catch (error) { managerReview.error = error; return -2; }
        return Array.isArray(managerReview.statuses) ? managerReview.statuses.length : -1;
      },
      manager_review_auth() { return authenticated; },
      manager_review_count() { return managerReview.entries.length; },
      manager_review_commit(manual) {
        const frame = managerReview, rows = frame.hooks.records();
        if (manual) {
          frame.committed = planManagerImport(3,rows,frame.entries).records;
          if (frame.committed.length) {
            frame.hooks.write([...rows,...frame.committed]);
            frame.hooks.render();
          }
          return frame.committed.length;
        }
        frame.current = rows.slice();
        frame.identities = new Map();
        exports.manager_merge_review(frame.current.length,frame.entries.length);
        frame.hooks.write(frame.current);
        frame.hooks.render();
        return frame.current.length;
      },
      manager_review_usable() { return countManagerUsable(managerReview.committed); },
      manager_review_has_error() { return !!managerReview.error?.message; },
      manager_review_identity(checked,index) {
        const frame = managerReview, row = (checked ? frame.entries : frame.current)[index];
        let identities = frame.identities.get(row.key);
        if (!identities) frame.identities.set(row.key,identities = new Map());
        if (!identities.has(row.ck)) identities.set(row.ck,++frame.identityCount);
        return identities.get(row.ck);
      },
      manager_review_copy_status(index,checked) {
        const {current,entries} = managerReview;
        current[index] = {...current[index],status:entries[checked].status};
      },
      manager_attach_view() { managerPage = createManagerPage(); return !!get('ck-manager-modal'); },
      manager_mount_picker() { managerPage.mountPicker(); },
      manager_register_api() { managerPage.register(); },
      manager_listen(s,n,e,m,index) {
        const node = element(s,n), panel = managerPanel ?? managerPage;
        node?.addEventListener(text(e,m),event => {
          withManagerPanel(panel,() => withString('',() =>
            exports.manager_control_event(index,event.target === node,!!node.checked)));
        });
      },
      manager_listen_keys(p,n) {
        const panel = managerPanel ?? managerPage;
        document.addEventListener(text(p,n),event => {
          const key = typeof event.key === 'string' ? event.key : '';
          const manual = get('ck-manual-modal'), manager = get('ck-manager-modal');
          withManagerPanel(panel,() => withString(key,() =>
            exports.manager_escape(key.length,!!panel.isPickerOpen(),!!manual && !manual.hidden,
              !!manager && !manager.hidden,!!get('ck-manual-value')?.disabled)));
        });
      },
      manager_read_manual() { active = get('ck-manual-value')?.value ?? ''; return active.length; },
      manager_manual_disabled() { return !!get('ck-manual-value')?.disabled; },
      manager_submit_control(manual) { void managerPanel.submitReview(!!manual); },
      manager_select_all_control(checked) { workbenchRules.collectionManager.selectAll(managerPanel.records(),!!checked); },
      manager_delete_selected_control() { filterManagerRecords(managerPanel.records(),undefined,true,true); },
      manager_import_selection() { void managerPanel.importSelection(); },
      manager_render_records() { managerPanel.renderRecords(); },
      manager_refresh_board() { managerPanel.refresh(); },
      manager_group_has_windows(index) { return !!managerGroupProjection.groups[index].windows?.length; },
      manager_group_option(index,disabled) {
        const group = managerGroupProjection.groups[index];
        managerGroupProjection.options.push({value:String(group.id),label:group.name,disabled:!!disabled});
      },
      manager_sync_desktop(p,n) {
        void window.mygo.call(text(p,n),availableCollectionCookies()).catch(() => {});
      },
      manager_list_row(index,checked,p,n,c,m) {
        const entry = managerRows[index], {copyRecord,removeRecord,selectionChanged,rows} = managerList;
        const row = get('ck-list-row-view').content.firstElementChild.cloneNode(true);
        const [pick,sequence,group,value,status,actions] = row.cells;
        const checkbox = pick.firstElementChild;
        checkbox.checked = !!checked;
        checkbox.setAttribute('aria-label',`选择 ${entry.groupName || 'CK'}`);
        checkbox.addEventListener('change',() => {
          exports.manager_change_selection(managerKey(entry.key),checkbox.checked);
          selectionChanged();
        });
        sequence.textContent = String(entry.seq ?? '-');
        group.textContent = String(entry.groupName || '-');
        value.firstElementChild.textContent = value.firstElementChild.title = entry.ck;
        status.firstElementChild.textContent = text(p,n);
        status.firstElementChild.className = text(c,m);
        actions.firstElementChild.addEventListener('click',() => void copyRecord(entry));
        actions.lastElementChild.addEventListener('click',() => removeRecord(entry));
        rows.push(row);
      },
      manager_list_empty() { managerList.rows.push(get('ck-list-empty-view').content.firstElementChild.cloneNode(true)); },
      manager_list_commit() { get('ck-list').replaceChildren(...managerList.rows); },
      manager_remove_matches(index) { return managerRows[index].key === managerRemoval.key; },
      manager_keep_record(index) { managerRemoval.rows.push(managerRows[index]); },
      manager_write_removed() { managerPanel.write(managerRemoval.rows); },
      manager_list_feedback(p,n,failed) { showToast(text(p,n),!!failed); },
      manager_import_existing(index) { return importIdentity(managerImport.existing[index].ck); },
      manager_import_candidate(index,manual,trim) {
        const item = managerImport.incoming[index], value = manual ? item : item?.ck;
        const candidate = typeof value === 'string' && trim ? value.trim() : value;
        managerImport.candidate = candidate;
        return importIdentity(candidate);
      },
      manager_import_status(index) {
        const status = managerImport.incoming[index].status;
        return typeof status === 'number' ? status : NaN;
      },
      manager_import_add(index,manual,prepared,p,n,status) {
        const frame = managerImport;
        const item = manual ? {} : frame.incoming[index];
        if (prepared) {
          frame.plan.records.push(item);
          return;
        }
        const key = frame.makeKey();
        const seq = n ? item.seq ?? '-' : item.seq;
        const groupName = n ? item.groupName || text(p,n) : item.groupName;
        frame.plan.records.push({key,seq,groupName,ck:frame.candidate,status});
      },
      manager_import_counts(distinct,duplicates) { Object.assign(managerImport.plan,{distinct,duplicates}); },
      manager_import_metric(p,n) {
        active = String(Number(managerImport.reply?.[text(p,n)]) || 0);
        return active.length;
      },
      manager_import_result(added,usable,p,n) { managerImport.result = {added,usable,message:text(p,n)}; },
      manager_import_auth() { return authenticated; },
      manager_import_started() { managerImportFlow.started = true; },
      manager_import_loading(loading) { managerImportFlow.hooks.loading(!!loading); },
      manager_import_send(stage,p,n) {
        const frame = managerImportFlow;
        frame.next = sendManagerImport(frame,stage,text(p,n));
      },
      manager_import_throw(p,n) { throw new Error(text(p,n)); },
      manager_import_rethrow() { throw managerImportFlow.error; },
      manager_import_decode(restored) {
        const frame = managerImportFlow;
        frame.response = unwrap(frame.reply);
        const entries = restored ? frame.response?.cookies : frame.response?.entries;
        frame.entries = Array.isArray(entries) ? entries : [];
        return frame.entries.length;
      },
      manager_import_plan_response(restored) {
        const frame = managerImportFlow;
        const {hooks,entries} = frame;
        hooks.reload();
        frame.plan = planManagerImport(restored ? 2 : 1,hooks.records(),entries,hooks.makeKey);
        return frame.plan.records.length;
      },
      manager_import_apply_check() {
        const frame = managerImportFlow;
        try { applyManagerReview(frame.plan.records,unwrap(frame.reply)); return true; }
        catch { return false; }
      },
      manager_import_reject_check() { invalidateManagerReview(managerImportFlow.plan.records); },
      manager_import_commit(recheck) {
        const frame = managerImportFlow, {hooks,plan} = frame;
        const existing = hooks.records();
        frame.commit = recheck ? planManagerImport(3,existing,plan.records) : plan;
        const {records} = frame.commit;
        if (records.length) hooks.write([...existing,...records]);
        return records.length;
      },
      manager_import_render() { managerImportFlow.hooks.render(); },
      manager_import_summary() {
        const frame = managerImportFlow;
        frame.result = describeManagerImport(frame.response,frame.plan,frame.commit,frame.hooks.records());
      },
      manager_import_visible() { return !get('ck-manager-modal').hidden; },
      manager_import_sync() { managerImportFlow.hooks.sync(); },
      manager_import_restore_done(count,p,n) {
        const frame = managerImportFlow;
        showToast(text(p,n),false);
        frame.hooks.refresh();
        frame.result = count;
      },
      manager_import_picked_id(index) { return Number(managerImportFlow.picks[index]); },
      manager_import_include_id(id) { managerImportFlow.groups.push(id); },
      manager_import_close_picker() { managerImportFlow.hooks.closePicker(); },
      manager_import_notice(p,n,detail,failed) {
        const {result,error} = managerImportFlow;
        showToast(detail ? result?.message ?? error?.message : text(p,n),!!failed);
      },
      manager_import_refresh() { managerImportFlow.hooks.refresh(); },
      collection_cookie_counts() {
        const cookies = collectionCookieList();
        const node = get('board-collect-available-ck');
        if (node) node.textContent = availableCollectionCookies().length + '/' + cookies.length;
      },
      collection_mount_api() {
        Object.assign(window,{
          leaveCollectionView:exports.collection_leave,
          resetCollectionView:exports.collection_reset,
          enterCollectionView:() => refreshCollection(),
          loadBoardCollectionSnapshot,
          stopTasksAndCollectionAfterCancelledStart,
          confirmStartWithAccountCookies,
        });
        ZApp.registerReset(exports.collection_reset);
      },
      collection_bind_toolbar(s,n,e,m,threads) {
        element(s,n)?.addEventListener(text(e,m),event => {
          if (threads) exports.collection_threads(event.currentTarget.valueAsNumber);
          else exports.collection_toggle();
        });
      },
      collection_timer(delay) {
        if (delay) collectionPoll = setTimeout(refreshCollection,delay);
        else clearTimeout(collectionPoll);
      },
      collection_set_snapshot(reset) { collectionSnapshot = reset ? undefined : collectionReply.value; },
      collection_status(required) {
        const status = required ? collectionSnapshot.status : collectionSnapshot?.status;
        return status === 'running' ? 1 : status === 'stopping' ? 2 : 0;
      },
      collection_sync_cookies() {
        if (typeof window.syncAutoImportedCollectionCookies === 'function') void window.syncAutoImportedCollectionCookies();
      },
      collection_notice(p,n,detail,failed) {
        const message = text(p,n);
        const value = detail ? (failed ? collectionReply.error.message : collectionSnapshot.message) : '';
        showToast(value || message,!!failed);
      },
      collection_source_count() { return collectionCookieList().length; },
      collection_usable_count() {
        collectionUsable = availableCollectionCookies();
        return collectionUsable.length;
      },
      collection_dispatch(operation,threads) {
        const args = operation === 1 ? [collectionUsable] : operation === 3 ? [threads] : [];
        collectionUsable = undefined;
        void refreshCollection(operation,...args);
      },
      collection_confirm_content() { collectionConfirm.messageEl.textContent = collectionConfirm.message; },
      collection_confirm_unlisten() {
        const {ok,cancel,onOk,onCancel} = collectionConfirm;
        ok.removeEventListener('click',onOk);
        cancel.removeEventListener('click',onCancel);
      },
      collection_confirm_controls(disabled,p,n) {
        const {ok,cancel} = collectionConfirm;
        ok.disabled = cancel.disabled = !!disabled;
        ok.textContent = text(p,n);
      },
      collection_confirm_visible(visible) { collectionConfirm.modal.hidden = !visible; },
      collection_confirm_focus() { collectionConfirm.ok.focus(); },
      collection_confirm_fallback(t,n,s,l,o,m,c,k) {
        collectionConfirm.prompt = ZUI.confirm({
          title:text(t,n),content:collectionConfirm.message+text(s,l),okText:text(o,m),cancelText:text(c,k),
        });
      },
      backpack_filter_range(start,end) { backpackFilters.push(active.slice(start,end)); },
      backpack_room_text(start,end) { backpackRoom = {url:active.slice(start,end)}; },
      backpack_room_error(p,n) { backpackRoom = {error:text(p,n)}; },
      backpack_query_reset() {
        backpackInventories = new Map();
        backpackQueriedAccounts = inventoryQuery.accounts;
        backpackRun.clearChecked();
        backpackRun.selectWindow(null);
      },
      backpack_query_log(index,p,n,s,m,failed) {
        const account = inventoryQuery.accounts[index];
        const detail = failed ? String(inventoryQuery.error) : '';
        appendBackpackLog(text(p,n)+account.name+text(s,m)+detail,!!failed);
      },
      backpack_query_set_checked(index,selected) {
        backpackRun.setChecked(inventoryQuery.accounts[index].id,!!selected);
      },
      backpack_query_notice(p,n) { showToast(text(p,n)); },
      backpack_query_auth() { return authenticated; },
      backpack_query_capture_filters() { inventoryQuery.names = backpackGiftFilterNames(); },
      backpack_query_send(index,p,n) {
        const frame = inventoryQuery, method = text(p,n);
        const read = async () => window.mygo.call(method,Number(frame.accounts[index].id));
        frame.pending = {index,reply:read()};
      },
      backpack_query_decode() {
        const frame = inventoryQuery;
        try {
          const value = unwrap(frame.reply);
          frame.record = {diamonds:value.diamonds ?? 0,gifts:Array.isArray(value.gifts) ? value.gifts : [],status:'success'};
          frame.matched = backpackCleanableGiftCount(frame.record,frame.names);
          return true;
        } catch (error) {
          frame.error = error?.message;
          return false;
        }
      },
      backpack_query_store(index,failed) {
        const frame = inventoryQuery;
        const record = failed ? {diamonds:0,gifts:[],status:'error',message:frame.error} : frame.record;
        backpackInventories.set(String(frame.accounts[index].id),record);
      },
      backpack_query_matched() { return inventoryQuery.matched; },
      backpack_query_render() { renderBackpackAccounts(); },
      backpack_clear_readable(index) {
        clearBatch.record = backpackInventories.get(String(clearBatch.accounts[index].value));
        return clearBatch.record?.status === 'success';
      },
      backpack_clear_quantity() { return backpackCleanableGiftCount(clearBatch.record,clearBatch.names); },
      backpack_clear_skip(index,p,n) { appendBackpackLog(String(clearBatch.accounts[index].dataset.windowName)+text(p,n)); },
      backpack_clear_include(index) { clearBatch.runnable.push(clearBatch.accounts[index]); },
      backpack_clear_invalid_room() { showToast(backpackRoom.error,true); },
      backpack_clear_launch(batch,workers) {
        const frame = clearBatch;
        frame.url = backpackRoom.url;
        frame.pending = runClearWorkers(frame,batch,workers);
      },
      backpack_clear_auth() { return authenticated; },
      backpack_clear_select_window(index) {
        const frame = clearResult;
        frame.account = frame.job.runnable[index];
        frame.name = frame.account.dataset.windowName;
        frame.message = undefined;
        frame.displayed = [];
      },
      backpack_clear_send(p,n) {
        const frame = clearResult, method = text(p,n);
        const read = async () => window.mygo.call(method,Number(frame.account.value),frame.job.url,
          frame.job.names,frame.job.closeAfterRun);
        frame.pending = read();
      },
      backpack_clear_decode() {
        const frame = clearResult;
        try {
          const info = unwrap(frame.reply);
          frame.skipped = !!info.skipped;
          if (frame.skipped) frame.message = frame.reply.message;
          else {
            frame.quantity = Number(info.clickedCount) || 0;
            frame.value = Number(info.sentDiamondTotal) || 0;
            frame.gifts = info.sentByGift;
          }
          return true;
        } catch (error) { frame.message = error?.message; return false; }
      },
      backpack_clear_skipped() { return clearResult.skipped; },
      backpack_clear_sent() { return clearResult.quantity; },
      backpack_clear_value() { return clearResult.value; },
      backpack_clear_notice(p,n,failed) { showToast(text(p,n),!!failed); },
      backpack_clear_gift_count() {
        clearResult.entries = Object.entries(clearResult.gifts || {});
        return clearResult.entries.length;
      },
      backpack_clear_gift_quantity(index) { return Number(clearResult.entries[index][1]); },
      backpack_clear_add_gift(index) {
        const [gift,quantity] = clearResult.entries[index];
        clearResult.displayed.push(`${gift}×${quantity}`);
      },
      backpack_clear_log_start(p,n) { appendBackpackLog(String(clearResult.name)+text(p,n)); },
      backpack_clear_log_result(p,n,f,m,outcome) {
        const {name,message,quantity,value,displayed} = clearResult;
        const label = text(p,n);
        if (outcome) {
          appendBackpackLog(`${name}：${label}${message || text(f,m)}`,outcome === 1);
        } else {
          const summary = label.replace('{count}',String(quantity)).replace('{value}',String(value));
          const gifts = displayed.join('、');
          appendBackpackLog(`${name}：${summary}${gifts ? ' · '+gifts : ''}`);
        }
      },
      remembered_fetch(p,n) {
        rememberedRecord.raw = localStorage.getItem(text(p,n));
        return !!rememberedRecord.raw;
      },
      remembered_decode() {
        try { rememberedRecord.value = JSON.parse(rememberedRecord.raw || 'null'); }
        catch { rememberedRecord.value = null; return false; }
        return typeof rememberedRecord.value?.userName === 'string';
      },
      remembered_opted_out() { return rememberedRecord.value.rememberPassword === false; },
      remembered_read_fields(valid,enabled) {
        if (!valid) return;
        const saved = rememberedRecord.value;
        rememberedRecord.result = {
          userName:saved.userName,
          password:enabled && typeof saved.password === 'string' ? saved.password : '',
          protectedPassword:enabled && typeof saved.protectedPassword === 'string' ? saved.protectedPassword : '',
          rememberPassword:!!enabled,
        };
      },
      remembered_windows() { return navigator.platform.startsWith('Win'); },
      remembered_encode(protectedField,plain) {
        const input = rememberedRecord.value;
        rememberedRecord.result = {
          userName:input?.userName || '',
          ...(protectedField ? {protectedPassword:input.protectedPassword} : {password:(plain && input?.password) || ''}),
          rememberPassword:input?.rememberPassword === true,
        };
      },
      remembered_exists(p,n) { return localStorage.getItem(text(p,n)) !== null; },
      remembered_put(p,n,legacy) {
        const record = rememberedRecord.result;
        const {userName, rememberPassword, protectedPassword} = record;
        localStorage.setItem(text(p,n),JSON.stringify(legacy ? {userName,rememberPassword,protectedPassword} : record));
      },
      remembered_prepare_clear(hasOverride) {
        const saved = rememberedRecord.result;
        rememberedRecord.value = {
          userName:hasOverride ? rememberedRecord.overrideUser : saved.userName,
          password:'',
          rememberPassword:saved.rememberPassword,
        };
        return !!saved.rememberPassword;
      },
      settings_register_page() {
        const view = workbenchRules.settings;
        window.mygo?.on?.('zhisuan-alert-audio',view.soundSources);
        window.playTaskSound = kind => view.playSound(kind,authenticated);
        window.refreshNotificationSoundPrefs = () => readPreference(0);
        window.openSettingsDrawer = () => view.openDrawer(view.guard());
        window.closeSettingsDrawer = () => view.drawer(false);
        window.openSettingsTab = view.tab;
        window.ensureDiagnosticsLoaded = window.loadDiagnosticsSettings = view.loadDiagnostics;
        window.loadNotificationSettings = () => readPreference(1);
      },
      settings_fetch_preference(p,n,kind,quiet) {
        const method = text(p,n), frame = preferenceRead;
        const fetch = async () => {
          const session = exports.settings_session();
          const current = () => !!exports.settings_session_current(session,authenticated);
          const result = await invoke(method,{},current);
          const previous = settingsFormResult;
          settingsFormResult = result;
          try { exports.settings_preference_received(kind,session,authenticated); }
          finally { settingsFormResult = previous; }
        };
        frame.pending = quiet ? fetch().catch(() => {}) : run(null,null,fetch);
      },
      settings_apply_sounds() { workbenchRules.settings.soundPrefs(settingsFormResult); },
      settings_apply_notification_form() { workbenchRules.settings.notificationForm(settingsFormResult); },
      settings_apply_unbind_rules() { workbenchRules.settings.updateUnbind(settingsFormResult); },
      settings_bind_account_cards() { workbenchRules.settings.bindAccountCards(loadUnbindRules); },
      account_bind_toggles(s,n,e,m) {
        const load = cardRuleLoader, event = text(e,m);
        for (const card of document.querySelectorAll(text(s,n))) {
          card.addEventListener(event,() => {
            const previous = toggledAccountCard;
            toggledAccountCard = {card,load};
            try { exports.account_toggle_card(card.open,authenticated); }
            finally { toggledAccountCard = previous; }
          });
        }
      },
      account_is_panel(p,n) { return toggledAccountCard.card.id === text(p,n); },
      account_fold_siblings(p,n) {
        const {card} = toggledAccountCard;
        for (const other of document.querySelectorAll(text(p,n))) if (other !== card) other.open = false;
      },
      account_load_rules() { void toggledAccountCard.load(); },
      settings_page_listen(p,n,e,m,index) {
        get(text(p,n)).addEventListener(text(e,m),event => {
          const previous = settingsTarget;
          settingsTarget = event.currentTarget;
          try { exports.settings_page_event(index,!!settingsTarget.checked); }
          finally { settingsTarget = previous; }
        });
      },
      settings_register_reset() { ZApp.registerReset(exports.settings_reset_page); },
      settings_clear_tags_dialog(t,n,o,m,c,k) {
        const target = settingsTarget, current = workbenchRules.settings.guard();
        void ZUI.confirm({title:text(t,n),okText:text(o,m),cancelText:text(c,k),danger:true}).then(confirmed => {
          if (!confirmed || !current()) return;
          void run(target,null,async () => {
            const reply = await window.mygo.call('Workspace.ClearExceptionTags');
            if (!current()) return;
            const result = unwrap(reply);
            if (typeof window.refreshTaskAccounts === 'function') await window.refreshTaskAccounts();
            if (!current()) return;
            const previous = removedTagCount;
            removedTagCount = Number(result?.removed) || 0;
            try { exports.settings_tags_removed(true,removedTagCount); }
            finally { removedTagCount = previous; }
          });
        });
      },
      settings_removed_notice(p,n,s,m,withCount) {
        showToast(text(p,n) + (withCount ? String(removedTagCount) + text(s,m) : ''));
      },
      settings_listen_submit(p,n,index) {
        get(text(p,n))?.addEventListener('submit',event => {
          event.preventDefault();
          const previous = settingsSubmission;
          const submission = {button:event.submitter ?? event.currentTarget.querySelector('[type=submit]')};
          settingsSubmission = submission;
          try { exports.settings_submit_form(index); return submission.confirmation; }
          finally { settingsSubmission = previous; }
        });
      },
      settings_start_submit(c,n,s,m,index,confirmFirst) {
        const command = text(c,n), submit = settingsSubmission.button;
        if (confirmFirst) settingsSubmission.confirmation = submitUnbind(command,submit);
        else void run(submit,m ? text(s,m) : null,() => submitSettingsRequest(index,command));
      },
      settings_show_validation_error() {
        if (accountError) showToast(accountError,true);
        return !!accountError;
      },
      settings_unbind_dialog(t,n,o,m,c,k) {
        unbindDialog = ZUI.confirm({title:text(t,n),content:workbenchRules.settings.unbindPrompt(),
          okText:text(o,m),cancelText:text(c,k),danger:true});
      },
      settings_rule_notice(p,n) { showToast(text(p,n),true); },
      settings_payload_field(p,n,k,m,trim) {
        const value = get(text(p,n)).value;
        const field = trim ? value.trim() : value;
        settingsPayload[text(k,m)] = field;
        return field.length;
      },
      settings_confirm_matches() { return settingsPayload.newPassword === get('account-confirm-password').value; },
      settings_notification_payload() { settingsPayload = workbenchRules.settings.notificationDraft(); },
      settings_diagnostics_payload() { settingsPayload = {value:diagnosticsState}; },
      settings_apply_saved_form(notification) {
        if (notification) workbenchRules.settings.notificationForm(settingsFormResult);
        else renderDiagnostics(settingsFormResult);
      },
      settings_clear_diagnostics_model() { renderDiagnostics({}); },
      settings_reset_form(p,n) { get(text(p,n))?.reset(); },
      settings_clear_password_status() { message('account-password-status',''); },
      editor_attach_view() {
        const host = get('templates');
        if (!host) return false;
        host.replaceChildren(get('template-editor-view').content);
        return true;
      },
      editor_register_reset() { ZApp.registerReset(exports.template_reset_page); },
      editor_reset_action() { templateStore.reset(); },
      editor_clear_rows() {
        get('template-list')?.replaceChildren();
        availableTemplates = [];
        selectedTemplateId = undefined;
      },
      runtime_bind_control(p,n,action) {
        for (const button of document.querySelectorAll(text(p,n))) {
          button.addEventListener('click',() => exports.runtime_control(action));
        }
      },
      runtime_bind_closed() {
        const dialog = document.querySelector('#browser-runtime-dialog');
        dialog?.addEventListener('close',() => {
          if (!dialog.open) exports.runtime_config_closed();
        });
      },
      runtime_config_request(c,n,k,m,save,revision,session) {
        const frame = {command:text(c,n),key:text(k,m),revision,session};
        if (save) {
          void run(get('save-browser-runtime'),null,() => saveRuntimeConfig(frame));
        } else void readRuntimeConfig(frame);
      },
      runtime_config_render() {
        const {saved} = runtimeConfigRequest;
        workbenchRules.shell.configFields(saved && typeof saved === 'object' ? saved : {});
      },
      runtime_check_saved_config() {
        runtimeConfigRequest.probe = checkBrowserRuntime(false,false,true);
      },
      runtime_config_flags(p,n) {
        const key = text(p,n);
        return Number(Object.hasOwn(runtimeConfig,key)) | (Number(!!runtimeConfig[key]) << 1);
      },
      runtime_config_default(k,n,p,m) { runtimeConfig[text(k,n)] = text(p,m); },
      runtime_config_text(k,n,start,end) { runtimeConfig[text(k,n)] = active.slice(start,end); },
      runtime_config_show(s,n,k,m) { element(s,n).value = runtimeConfig[text(k,m)]; },
      runtime_config_set_enabled() { runtimeConfig.enabled = true; },
      runtime_config_preview_part(p,n) {
        active = String(runtimeConfig[text(p,n)]);
        return active.length;
      },
      runtime_probe_preview(p,n) { runtimeProbe.preview = utf16Text(p,n); },
      runtime_probe_pending(p,n,wasAvailable) {
        const pending = text(p,n);
        if (runtimeDraftStatus) runtimeDraftStatus.pending = pending;
        showBrowserRuntimeStatus(!!wasAvailable,pending,runtimeProbe.preview);
      },
      runtime_capture_draft_status(id) {
        runtimeDraftStatus = {id,detail:get('browser-runtime-result')?.textContent,
          base:get('browser-runtime-baseurl')?.textContent};
      },
      runtime_restore_draft_status(id,wasAvailable) {
        if (runtimeDraftStatus?.id === id && get('browser-runtime-result')?.textContent === runtimeDraftStatus.pending) {
          showBrowserRuntimeStatus(!!wasAvailable,runtimeDraftStatus.detail,runtimeDraftStatus.base);
        }
      },
      runtime_forget_draft_status(id) {
        if (runtimeDraftStatus?.id === id) runtimeDraftStatus = undefined;
      },
      runtime_probe_method(p,n,draft) {
        runtimeProbe.args = draft ? [text(p,n),runtimeConfig] : [text(p,n)];
      },
      runtime_probe_auth() { return authenticated; },
      runtime_probe_decode() {
        try { runtimeReply.result = unwrap(runtimeReply.reply); return true; }
        catch (error) { runtimeReply.error = error; return false; }
      },
      runtime_probe_available() { return runtimeReply.result?.available === true; },
      runtime_dialog_open(open) {
        const dialog = get('browser-runtime-dialog');
        if (open) dialog.showModal(); else dialog?.close();
      },
      runtime_check_draft() { void checkBrowserRuntime(true,true); },
      runtime_notice(p,n) { showToast(text(p,n)); },
      runtime_open_settings() { if (typeof openSettingsDrawer === 'function') openSettingsDrawer(); },
      runtime_refresh_accounts() { if (typeof refreshTaskAccounts === 'function') void refreshTaskAccounts(); },
      runtime_clear_notices() { workbenchRules.shell.clearNotices(); },
      runtime_register_reset() { ZApp.registerReset(exports.runtime_reset_page); },
      runtime_reset_status() { showBrowserRuntimeStatus(false,'尚未检测'); },
      runtime_reset_user_meta() { updateCurrentUserMeta({}); },
      runtime_apply_check(available,p,n) {
        const {result,error,preview} = runtimeReply;
        runtimeReply.detail = error?.message || result?.message || text(p,n);
        showBrowserRuntimeStatus(!!available,runtimeReply.detail,result?.baseUrl || preview);
      },
      runtime_check_notice(failed,p,n,detail) {
        showToast(detail ? runtimeReply.detail : text(p,n),!!failed);
      },
      account_clear_saved_password() { clearRememberedPasswordOnly(); },
      account_reset_form(p,n) { get(text(p,n)).reset(); },
      account_update_expiry() { updateCurrentUserMeta({expireTime:savedAccountExpiry}); },
      account_notice(p,n) { showToast(text(p,n)); },
      account_require_login(p,n) { showAuth(text(p,n)); },
      schedule_fetch_groups(request,p,n) {
        const frame = scheduleReply, method = text(p,n);
        const current = () => !!exports.schedule_current_group_read(request,authenticated);
        frame.pending = (async () => {
          try {
            const rows = await invoke(method,{},current);
            withScheduleReply({rows},() => exports.schedule_group_result(request,authenticated,false));
          } catch (error) {
            withScheduleReply({error},() => exports.schedule_group_result(request,authenticated,true));
          }
        })();
      },
      schedule_group_error() { showToast(scheduleReply.error.message,true); },
      schedule_update_groups() { scheduleBrowserGroups = Array.isArray(scheduleReply.rows) ? scheduleReply.rows : []; },
      schedule_paint_groups() { renderScheduleBrowserGroupChoices(); },
      schedule_poll_fetch(request,p,n) {
        const read = scheduleRead, method = text(p,n);
        const current = () => !!exports.schedule_poll_current(request,read.active());
        read.pending = (async () => {
          try {
            const rows = await invoke(method,{},current);
            withScheduleReply({rows},() => exports.schedule_poll_result(request,read.active(),busy,false));
          } catch (error) {
            withScheduleReply({error},() => exports.schedule_poll_result(request,read.active(),busy,true));
          } finally { exports.schedule_poll_finish(request,read.active()); }
        })();
      },
      schedule_poll_message(failed,p,n) {
        workbenchRules.scheduleEditor.message(true,(failed && scheduleReply.error.message) || text(p,n));
      },
      schedule_poll_render(cached) { renderTaskSchedules(cached ? taskSchedulePlans : scheduleReply.rows); },
      schedule_poll_active() { return schedulePollActive(); },
      schedule_previous_match(index) { return scheduleSave.plans[index].id === scheduleSave.plan.id; },
      schedule_previous_state(index) {
        const state = scheduleSave.plans[index].state;
        active = typeof state === 'string' ? state : '';
        return active.length;
      },
      schedule_save_groups(index,previous) {
        const item = previous ? scheduleSave.plans[index] : scheduleSave.draft;
        const groups = item?.browserGroupIds;
        scheduleSave.groups = groups;
        return Array.isArray(groups) ? groups.length : 0;
      },
      schedule_save_group_id(index) {
        active = String(scheduleSave.groups[index] ?? '');
        return active.length;
      },
      schedule_save_template(index,previous) {
        const item = previous ? scheduleSave.plans[index] : scheduleSave.draft;
        active = String(previous ? item?.templateId ?? '' : item.templateId);
        return active.length;
      },
      schedule_save_request(id,p,n) {
        const frame = scheduleSave;
        frame.pending = sendScheduleSave(frame,id,text(p,n));
      },
      schedule_save_matches(index,editing) {
        const row = scheduleReply.rows[index];
        return editing ? row.id === scheduleReply.plan.id : row.name === scheduleReply.draft.name;
      },
      schedule_saved_state(index) {
        const state = scheduleReply.rows[index]?.state;
        active = typeof state === 'string' ? state : '';
        return active.length;
      },
      schedule_save_close() { closeTaskScheduleEditorModal(); },
      schedule_save_list() { renderTaskSchedules(scheduleReply.rows); },
      editor_listen(s,n,e,m,index) {
        const eventName = text(e,m);
        for (const target of document.querySelectorAll(text(s,n))) {
          const subtype = target.dataset.redSubtype;
          target.addEventListener(eventName,event => {
            const previous = editorEvent;
            editorEvent = {event,target,subtype};
            try { exports.template_editor_event(index,busy,availableTemplates.length); }
            finally { editorEvent = previous; }
          });
        }
      },
      template_create_is_red() { return get('template-dialog-type').value === 'redBag'; },
      template_write_create(p,n,red) {
        const payload = projectDefaults({},red ? 'redBag' : 'lottery',() => exports.template_new_defaults(red));
        templateWrite.payload = payload;
        templateWrite.request = invoke(text(p,n),{name:templateWrite.name,payload},templateWrite.current);
      },
      template_write_rename(p,n) {
        const frame = templateWrite, existing = frame.existing;
        const payload = existing.savedPayload ?? templateObject(existing.payload);
        if (!payload) return false;
        frame.payload = payload;
        frame.draft = readStructuredTemplate();
        frame.dirty = templateStore.dirty;
        frame.request = invoke(text(p,n),{id:existing.id,revision:existing.revision,name:frame.name,payload},frame.current);
        return true;
      },
      template_write_invalid(p,n) { throw new Error(text(p,n)); },
      template_write_commit(kind,draft) {
        const frame = templateWrite;
        frame.confirmed = kind === 0 ? {...frame.saved,savedPayload:frame.payload} :
          {...frame.existing,...frame.saved,savedPayload:frame.payload,payload:draft ? frame.draft : frame.payload};
        templateStore.commit(['append','rename','save'][kind],frame.confirmed);
      },
      template_editor_missing(p,n) { showToast(text(p,n),true); },
      template_validate_editor() {
        templateWrite.payload = readStructuredTemplate();
        const error = validateTemplateConfig(templateWrite.payload,editingTemplate.id);
        if (error) showToast(error,true);
        return !error;
      },
      template_start_save(b,bn,c,cn) {
        const frame = templateWrite, command = text(c,cn);
        const button = frame.submitter ?? get(text(b,bn));
        frame.current = templateSessionGuard();
        void runTemplateAction(button,frame.current,async () => {
          frame.existing = editingTemplate;
          const {id,revision,name} = frame.existing;
          frame.saved = await invoke(command,{id,revision,name,payload:frame.payload},frame.current);
          withTemplateWrite(frame,exports.template_save_received,frame.current());
          await frame.sync;
        });
      },
      template_store_config(c,n,k,m) {
        void invoke(text(c,n),{key:text(k,m),value:templateWrite.payload},templateWrite.current).catch(() => {});
      },
      template_write_sync(action) {
        const frame = templateWrite;
        frame.sync = syncWrittenTemplate(frame,action);
      },
      template_write_refresh(action) {
        const frame = templateWrite;
        frame.reload = reloadWrittenTemplate(frame,action);
      },
      template_sync_request(p,n) {
        const frame = templateSync;
        frame.pending = sendTemplateSync(frame,text(p,n));
      },
      template_sync_has_windows(queued) { return !!templateSync.result[queued ? 'queued' : 'updated']?.length; },
      template_read_request(id,p,n) {
        const frame = templateRead;
        frame.pending = sendTemplateRead(frame,id,text(p,n));
      },
      template_apply_read() { updateTemplateList(templateRead.rows,true); },
      template_mutation_capture() {
        templateMutation.source = editingTemplate;
        templateMutation.current = templateSessionGuard();
      },
      template_delete_prompt(t,tn,p,pn,s,sn,o,on,c,cn) {
        const {source} = templateMutation;
        templateMutation.confirmation = ZUI.confirm({title:text(t,tn),content:text(p,pn)+source.name+text(s,sn),
          okText:text(o,on),cancelText:text(c,cn),danger:true});
      },
      template_mutation_request(b,bn,m,mn,s,n) {
        const frame = templateMutation;
        const method = text(m,mn), payload = {id:frame.source.id};
        if (n) payload.name = String(frame.source.name) + text(s,n);
        void runTemplateAction(get(text(b,bn)),frame.current,async () => {
          frame.result = await invoke(method,payload,frame.current);
          withTemplateMutation(frame,() => exports.template_mutation_received(frame.remove,frame.current()));
        });
      },
      template_mutation_remove() { templateStore.remove(availableTemplates,templateMutation.source,true); },
      template_mutation_append() { templateStore.commit('append',templateMutation.result); },
      template_refresh_live_tasks() { if (typeof refreshLiveLotteryTask === 'function') void refreshLiveLotteryTask(); },
      editor_duplicate() { duplicateCurrentTemplate(); },
      editor_delete() { void deleteCurrentTemplate(); },
      editor_range() {
        updateStructuredTemplate(config => {
          setTemplateField(config,'lotteryRange',editorEvent.target.dataset.lotteryRange);
          templateDialog.fillLotteryDefaults(config);
        });
      },
      editor_subtype() {
        const {target,subtype} = editorEvent;
        updateStructuredTemplate(config => {
          if (!templateDialog.changeSubtype(config,subtype,target.checked)) target.checked = true;
        });
      },
      editor_refresh() { void templateStore.refreshEditor(); },
      editor_payload_changed() { templateValueChanged(); },
      editor_write_payload() {
        const {update,config} = payloadEdit;
        update(config);
        get('template-payload').value = JSON.stringify(config,null,2);
      },
      editor_checked(p,n) { return element(p,n).checked; },
      editor_restore_check() { editorEvent.target.checked = true; },
      editor_set_scope(index) { updateStructuredTemplate(config => setTemplateField(config,'lotteryBagScope',lotteryScopes[index])); },
      editor_pattern(preview) {
        const value = editorEvent.target.value;
        if (preview) templateDialog.previewPattern(value);
        else updateStructuredTemplate(config => templateDialog.writePattern(config,value));
      },
      editor_jump_match(index) { return availableTemplates[index].id === Number(get('template-rest-template').value); },
      editor_jump_to(index) { selectTemplate(availableTemplates[index]); },
      editor_submit() { submitTemplateEditor(editorEvent.event); },
      schedule_edit_groups() {
        renderScheduleBrowserGroupChoices(editingTaskSchedule?.browserGroupIds ?? []);
      },
      schedule_edit_templates() {
        const id = editingTaskSchedule?.templateId;
        workbenchRules.scheduleEditor.templateChoices(availableTemplates,id ? String(id) : '');
      },
      schedule_refresh_groups() { void refreshScheduleBrowserGroups(); },
      schedule_refresh_plans() { void refreshTaskSchedules(); },
      schedule_clear_records() { scheduleBrowserGroups = []; taskSchedulePlans = []; },
      schedule_clear_list() { get('task-schedules-list')?.replaceChildren(); },
      schedule_edit_blank() { editTaskSchedule(); },
      schedule_cancel_timer() { clearTimeout(schedulePoll); },
      schedule_clear_load_message() { workbenchRules.scheduleEditor.message(true,''); },
      schedule_bind_filters() {
        workbenchRules.scheduleEditor.bindFilters(scheduleMount.sidebar,() => renderTaskSchedules(taskSchedulePlans));
      },
      schedule_bind_modal() { workbenchRules.scheduleEditor.bindModal(scheduleMount.modal); },
      schedule_bind_page_control(p,n,e,m,index) {
        get(text(p,n))?.addEventListener(text(e,m),event => {
          const previous = schedulePageEvent;
          schedulePageEvent = event;
          try { exports.schedule_page_event(index,busy); }
          finally { schedulePageEvent = previous; }
        });
      },
      schedule_register_reset() { ZApp.registerReset(resetTaskSchedulesView); },
      schedule_submit_prevent() { schedulePageEvent.preventDefault(); },
      schedule_submit_draft() {
        const submit = schedulePageEvent.submitter ?? schedulePageEvent.currentTarget.querySelector('[type=submit]');
        const view = workbenchRules.scheduleEditor, plan = editingTaskSchedule;
        const draft = view.readForm(plan);
        if (!draft) return;
        void view.save(draft,plan,submit);
      },
      settings_attach(s,n,e,m,index) {
        const targets = n ? document.querySelectorAll(text(s,n)) : [document];
        const name = text(e,m);
        for (const target of targets) {
          target.addEventListener(name,event => {
            const previous = settingsDrawerEvent;
            settingsDrawerEvent = event;
            const value = index === 1 ? String(target.dataset?.settingsTab ?? '') : index === 2 ? String(event.key ?? '') : '';
            try {
              withString(value,() => exports.settings_drawer_event(index,value.length,
                !!event.ctrlKey,!!event.altKey,!!event.metaKey,authenticated,!!get('diagnostics')?.hidden));
            } finally { settingsDrawerEvent = previous; }
          });
        }
      },
      settings_key_prevent() { settingsDrawerEvent.preventDefault(); },
      settings_open_from_key() { window.openSettingsDrawer(); },
      settings_user_meta() { updateCurrentUserMeta({}); },
      settings_load_notifications() { void window.loadNotificationSettings(); },
      settings_load_diagnostics() { void window.ensureDiagnosticsLoaded().catch(error => showToast(error.message,true)); },
      settings_refresh_user() {
        const current = settingsOpenGuard;
        void invoke('userInfo',{},current).then(info => { if (current() && info) updateCurrentUserMeta(info); }).catch(() => {});
      },
      template_draw_match(active,lottery) { templateDialog.matchFields(editorProjection,!!active,!!lottery); },
      template_draw_numbers() { templateDialog.numbers(editorProjection); },
      template_draw_rest() { templateDialog.rest(editorProjection,availableTemplates); },
      template_draw_mix() { templateDialog.mix(editorProjection); },
      template_draw_range() { templateDialog.rangeScope(editorProjection); },
      template_draw_subtypes() { templateDialog.showSubtypes(editorProjection); },
      inventory_draw_summary() { backpackRun.showSummary(backpackQueriedAccounts.length,inventoryPane.aggregate); },
      inventory_selected_window(index) { return backpackRun.matchesWindow(backpackQueriedAccounts[index].id); },
      inventory_draw_detail(index) {
        const account = backpackQueriedAccounts[index];
        const record = backpackInventories.get(String(account.id));
        inventoryPane.gifts = record?.gifts || [];
        inventoryError = record?.message;
        return backpackRun.detailHeader(account,record);
      },
      inventory_detail_count() { return inventoryPane.gifts.length; },
      inventory_detail_quantity(i) { return Number(inventoryPane.gifts[i].count); },
      inventory_detail_card(i,p,n) {
        const gift = inventoryPane.gifts[i];
        const labels = backpackRun.cardLabels(true,gift.diamondCount,gift.count,0,backpackRun.expiry(gift.nextExpire));
        const image = Array.isArray(gift.imageList) ? gift.imageList[0] : '';
        inventoryPane.cards.push(backpackGiftCard(gift.name,image,labels,gift.name || text(p,n)));
      },
      inventory_summary_card(i) {
        const item = inventoryPane.aggregate.items[i];
        const labels = backpackRun.cardLabels(false,item.price,item.total,item.accountCount,'');
        const card = backpackGiftCard(item.name,item.imageList?.[0],labels);
        const footer = get('backpack-gift-batches-view').content.cloneNode(true);
        footer.firstElementChild.textContent = labels.subtotal;
        inventoryPane.batches = footer.lastElementChild;
        card.append(footer);
        inventoryPane.cards.push(card);
        return item.batches.length;
      },
      inventory_batch_field(i,j,expiryField) {
        const [expiry,count] = inventoryPane.aggregate.items[i].batches[j];
        active = expiryField ? backpackRun.expiry(expiry) : String(count);
        return active.length;
      },
      inventory_batch_line(p,n) {
        inventoryPane.batches.append(ZUI.el('li',{text:utf16Text(p,n)}));
      },
      inventory_commit_cards(detail) {
        get(detail ? 'backpack-detail-gifts' : 'task-backpack-gifts').replaceChildren(...inventoryPane.cards);
      },
      inventory_return_to_summary() { backpackRun.selectWindow(null); renderBackpackRightPane(); },
      workspace_group_id(source,index) {
        const value = source === 0 ? taskAccountCatalog[index].id
          : source === 1 ? loadedTaskAccountGroupIds[index] : boardGroupProjection.selected[index];
        active = String(value);
        return active.length;
      },
      workspace_window_count(group) { return taskAccountCatalog[group].windows?.length ?? 0; },
      workspace_window_id(g,w) {
        active = String(taskAccountCatalog[g].windows[w].id);
        return active.length;
      },
      workspace_emit_removed(ptr,len) { removedSnapshot.push(utf16Text(ptr,len)); },
      board_live_timer(delay) {
        clearTimeout(livePoll);
        livePoll = delay ? setTimeout(refreshLive,delay) : undefined;
      },
      board_live_publish() { showLiveLotteryTask(boardRead.value); },
      board_live_notice(p,n) { showToast(boardRead.error?.message || text(p,n),true); },
      board_live_active() { return liveLotteryActive(); },
      board_store_task() { liveLotteryTask = boardTaskSnapshot; },
      board_play_task_sounds() {
        workbenchRules.accountGrid.sounds(liveLotteryMembers(boardTaskSnapshot),window.playTaskSound);
      },
      board_update_task_controls() { updateTaskAccountControls(); },
      board_read_authenticated() { return authenticated; },
      board_read_send(stage,request,p,n) {
        const frame = boardRead;
        frame.pending = sendBoardRead(frame,stage,request,text(p,n));
      },
      board_read_decode() {
        try { boardRead.value = unwrap(boardRead.reply); return true; }
        catch (error) { boardRead.error = error; return false; }
      },
      board_catalog_has_groups() { return Array.isArray(boardRead.value?.groups); },
      board_catalog_availability() {
        const value = boardRead.value.available;
        return value === true ? 2 : Number(!!value);
      },
      board_catalog_notice() { showToast(boardRead.error?.message,true); },
      board_member_status(index) {
        active = liveProjection.members[index]?.status ?? '';
        return active.length ?? 0;
      },
      board_selected_window(index) { return Number(liveProjection.accounts[index].value); },
      board_member_window(index) { return liveProjection.members[index].windowId; },
      board_member_has_numeric_window(index) { return typeof liveProjection.members[index].windowId === 'number'; },
      board_emit_active_member(index) { liveProjection.result.push(liveProjection.members[index]); },
      board_catalog_status(available,p,n) {
        try {
          const result = boardRead.value;
          showBrowserRuntimeStatus(!!available,result.message || text(p,n),result.baseUrl || '');
          return true;
        } catch { return false; }
      },
      board_render_catalog(synced) { renderTaskAccounts(synced ? boardRead.value.groups : boardRead.value); },
      board_catalog_visible() { return !get('task-board').hidden; },
      board_check_runtime() { void checkBrowserRuntime(); },
      workspace_emit_window(g,w) {
        const group = taskAccountCatalog[g];
        boardGroupProjection.rows.push({group,window:group.windows[w]});
      },
      workspace_group_identity(source,index) {
        const {identities,selected} = boardGroupProjection;
        const value = (source === 1 ? loadedTaskAccountGroupIds : selected)[index];
        if (!identities.has(value)) identities.set(value,identities.size);
        return identities.get(value);
      },
      workspace_append_group(source,index) {
        const value = (source === 1 ? loadedTaskAccountGroupIds : boardGroupProjection.selected)[index];
        // JavaScript Set used to normalize negative zero during append.
        boardGroupProjection.rows.push(value === 0 ? 0 : value);
      },
      workspace_selected_window_id(index) {
        active = String(boardGroupSearch.checked[index].value);
        return active.length;
      },
      workspace_group_number(index) { return Number(taskAccountCatalog[index].id); },
      workspace_emit_group_number(id) { boardGroupSearch.ids.push(id); },
      workspace_update_controls() { updateTaskAccountControls(); },
      workspace_check_runtime() { void checkBrowserRuntime(); },
      workspace_commit_groups() { loadedTaskAccountGroupIds = boardGroupProjection.rows; },
      workspace_storage_username() {
        const user = currentUserInfo?.userName;
        if (!user) return -1;
        active = String(user);
        return active.length;
      },
      workspace_storage_key(p,n) { workspaceStorageKey = utf16Text(p,n); },
      workspace_read_ids(removed) {
        let ids = [];
        try {
          const saved = JSON.parse(localStorage.getItem(workspaceStorageKey));
          if (Array.isArray(saved)) ids = saved.map(String);
        } catch { /* Older profiles may contain an incomplete write. */ }
        if (removed) {
          exports.workspace_reset_removed();
          removeWorkspaceWindows(ids);
        }
        else loadedTaskAccountGroupIds = ids;
      },
      workspace_write_ids(removed) {
        const previous = removedSnapshot;
        try {
          if (removed) {
            removedSnapshot = [];
            exports.workspace_snapshot_removed();
          }
          localStorage.setItem(workspaceStorageKey,JSON.stringify(removed ? removedSnapshot : loadedTaskAccountGroupIds));
          return true;
        } catch { return false; } finally { removedSnapshot = previous; }
      },
      workspace_template_cache(write) {
        try {
          if (write) localStorage.setItem(workspaceStorageKey,JSON.stringify(workspaceTemplateCache));
          else workspaceTemplateCache = templateObject(JSON.parse(localStorage.getItem(workspaceStorageKey))) ?? {};
        } catch { /* The in-memory default is an empty cache. */ }
      },
      workspace_no_selection(p,n) { showToast(text(p,n),true); },
      schedule_action_notice(p,n) { showToast(text(p,n)); },
      schedule_open_row() { openTaskScheduleEditorModal(scheduleAction.plan); },
      schedule_apply_rows() { renderTaskSchedules(scheduleAction.rows); },
      schedule_confirm_remove(p,n,o,m,c,l) {
        const action = scheduleAction;
        void ZUI.confirm({title:text(p,n),okText:text(o,m),cancelText:text(c,l),danger:true}).then(confirmed =>
          withScheduleAction(action,() => exports.schedule_removed_confirmed(action.session,authenticated,!!confirmed)));
      },
      schedule_restore_toggle() { scheduleAction.button.checked = Boolean(scheduleAction.plan.enabled); },
      schedule_send_change(p,n,remove) {
        const action = scheduleAction, method = text(p,n);
        const current = () => Boolean(exports.schedule_action_current(action.session,authenticated));
        const payload = {id:action.plan.id};
        if (!remove) payload.enabled = action.enabled;
        void run(action.button,null,async () => {
          try {
            action.rows = await invoke(method,payload,current);
            withScheduleAction(action,() => exports.schedule_action_done(action.session,authenticated,
              remove,editingTaskSchedule?.id === action.plan.id,action.enabled));
          } catch (error) {
            if (!current()) return;
            withScheduleAction(action,() => exports.schedule_action_failed(action.session,authenticated,remove));
            throw error;
          }
        },current);
      },
      auth_bind_control(s,n,e,m,index) {
        const control = element(s,n);
        control.addEventListener(text(e,m),event => {
          const previous = authControlEvent;
          authControlEvent = event;
          try { exports.auth_control_event(index,busy,!!control.checked); }
          finally { authControlEvent = previous; }
        });
      },
      auth_switch_tab(register) { setAuthMode(!!register); },
      auth_restore_entry() { void restoreRememberedLogin(true); focusAuthEntry(); },
      auth_has_username() { return !!get('username').value.trim(); },
      auth_toggle_field(confirm) {
        const input = get(confirm ? 'confirm-password' : 'password');
        exports.auth_password_visible(confirm,input.type === 'password');
      },
      auth_forget_password() {
        writeRememberedLogin({userName:get('username').value.trim(),password:'',rememberPassword:false});
      },
      auth_request_reset() { void prepareAuth(true); },
      auth_input_event(field) {
        setAuthStatus('');
        workbenchRules.authInput(field,get('password').value,get('confirm-password').value);
      },
      auth_caps_state() {
        if (typeof authControlEvent.getModifierState !== 'function') return -1;
        return Number(authControlEvent.getModifierState('CapsLock'));
      },
      auth_submit_event() {
        authControlEvent.preventDefault();
        prepareAuth(false);
      },
      auth_form_clear_status() { setAuthStatus(''); },
      auth_form_user() {
        active = submittedAuth.userName = get('username').value.trim();
        return active.length;
      },
      auth_form_password_len() {
        submittedAuth.password = get('password').value;
        return submittedAuth.password.length;
      },
      auth_form_confirmation_len() { return get('confirm-password').value.length; },
      auth_form_password_matches() { return get('confirm-password').value === submittedAuth.password; },
      auth_form_invite() {
        active = submittedAuth.inviteCode = (get('invite-code')?.value ?? '').trim();
        return active.length;
      },
      auth_form_confirm_reset(t,n,o,m,c,k) {
        const frame = submittedAuth;
        const content = get('auth-reset-prompt-view').content.firstElementChild.cloneNode(true);
        content.querySelector('strong').textContent = frame.userName;
        frame.confirmation = ZUI.confirm({title:text(t,n),content,okText:text(o,m),cancelText:text(c,k),danger:true}).then(confirmed => {
          if (confirmed) withAuthForm(frame,() => exports.auth_run_submission(true));
        });
      },
      auth_form_run(p,n,reset) {
        const frame = submittedAuth;
        void run(get(text(p,n)),'auth-message',async () => {
          try {
            withAuthForm(frame,() => exports.auth_start_request(reset));
            await frame.pending;
          } finally { exports.auth_finish_submission(frame.attempt ?? 0n); }
        }).finally(() => {
          exports.auth_finish_focus(frame.attempt ?? 0n,!!frame.registered);
        });
      },
      auth_form_request(p,n,kind,attempt) {
        const command = text(p,n), frame = submittedAuth;
        const {userName,password,inviteCode} = frame;
        frame.attempt = attempt;
        const current = () => !!exports.auth_attempt_current(attempt);
        if (kind === 2) {
          frame.pending = invoke(command,{userName,password},current).then(() => exports.auth_reset_complete(attempt));
        } else if (kind === 1) {
          frame.pending = invoke(command,{userName,password,inviteCode},current).then(() => {
            const previous = registeredFields;
            registeredFields = frame;
            try { frame.registered = !!exports.auth_registration_complete(attempt); }
            finally { registeredFields = previous; }
          });
        } else {
          frame.rememberPassword = get('remember-password').checked;
          frame.savedLogin = readRememberedLogin();
          frame.pending = sendLoginRequest(frame,command,current);
        }
      },
      auth_form_reset_feedback(s,n,t,m) {
        setAuthStatus(text(s,n),'success');
        showToast(text(t,m));
      },
      auth_persist_login() {
        const {account,userName,password,rememberPassword} = loginSession;
        writeRememberedLogin({userName:account.userName || userName,password,protectedPassword:account.protectedPassword,rememberPassword});
      },
      auth_set_account(p,n) {
        authenticated = true;
        templateCacheKey = text(p,n) + loginSession.account.userName;
        updateCurrentUserMeta(loginSession.account);
      },
      auth_check_runtime() { void checkBrowserRuntime(); },
      auth_refresh_ad() { if (typeof window.refreshStatusbarAd === 'function') void window.refreshStatusbarAd(); },
      auth_check_time() { if (typeof window.checkBeijingTimeDeviation === 'function') void window.checkBeijingTimeDeviation(); },
      auth_refresh_audio() { if (typeof window.refreshNotificationSoundPrefs === 'function') void window.refreshNotificationSoundPrefs(); },
      auth_sync_arrangement() { void workbenchRules.arrangement.sync(); },
      auth_open_page(p,n) { openView(text(p,n)); },
      auth_has_template_store() { return typeof readTemplateCache === 'function' && typeof refreshTemplatesWithCache === 'function'; },
      auth_cached_templates() {
        loginSession.templates = readTemplateCache();
        return loginSession.templates.length;
      },
      auth_render_cached_templates() { renderTemplates(normalizeLoadedTemplates(loginSession.templates)); },
      auth_template_warning(p,n,useError) { showToast(useError ? loginSession.templateError.message : text(p,n),true); },
      auth_forget_rejected_login() { clearRememberedPasswordOnly(loginSession.userName); },
      auth_sync_collection(attempt,p,n) {
        const frame = loginSession;
        frame.next = syncLoginCollection(frame,attempt,text(p,n));
      },
      auth_decode_collection_sync() { unwrap(loginSession.collectionReply); },
      auth_refresh_login_templates(attempt) {
        const frame = loginSession;
        frame.next = refreshLoginTemplates(frame,attempt);
      },
      auth_clear_session() { authenticated = false; currentUserInfo = null; templateCacheKey = undefined; },
      auth_restore_saved() { void restoreRememberedLogin(false); },
      auth_entry_status(failed) { setAuthStatus(authEntryMessage,failed ? 'error' : 'info'); },
      auth_focus_restored() { focusAuthEntry(); },
      auth_register_prefill() {
        get('username').value = registeredFields.userName;
        get('password').value = registeredFields.password;
      },
      auth_register_status(p,n) { setAuthStatus(text(p,n),'success'); },
      auth_register_notice(p,n) { showToast(text(p,n)); },
      auth_write_status(failed,success) {
        workbenchRules.shell.message(get('auth-message'),authStatusText,!!failed,!!success,false);
      },
      auth_clear_status() {
        if (typeof setAuthStatus === 'function') setAuthStatus('');
        else workbenchRules.setAuthStatus('');
      },
      auth_has_entry_controls() { return !!(get('username') && get('password') && get('auth-submit')); },
      operation_busy(value) { busy = !!value; },
      operation_acquire_button() { holdOperationButton(currentOperation.button); },
      operation_release_button() {
        const button = operationButton;
        operationButton = undefined;
        if (button) button.disabled = false;
      },
      operation_status(p,n,failed,original) {
        const label = original ? currentOperation.error.message : text(p,n);
        if (currentOperation.status) message(currentOperation.status,label,!!failed);
        else showToast(label,!!failed);
      },
      operation_update_controls() {
        if (typeof updateTaskAccountControls === 'function') updateTaskAccountControls();
        if (typeof updateTemplateActionState === 'function') updateTemplateActionState();
      },
      request_send(p,n) {
        const frame = currentRequest;
        frame.pending = sendWorkspaceRequest(frame,text(p,n));
      },
      request_is_current() {
        const {isCurrent} = currentRequest;
        return !isCurrent || !!isCurrent();
      },
      request_reject() { throw currentRequest.error; },
      request_decode() { currentRequest.data = unwrap(currentRequest.reply); },
      response_expire_session(p,n) { if (typeof showAuth === 'function') showAuth(text(p,n),true); },
      response_error(p,n) {
        const result = currentReply.result;
        const error = new Error(result.message || text(p,n));
        error.code = result.code;
        currentReply.error = error;
      },
      runtime_status_value(p,n,base) {
        const node = element(p,n);
        if (node) node.textContent = base ? runtimeStatus.baseUrl : runtimeStatus.detail;
      },
      runtime_retry_after(delay) {
        if (runtimeRetryTimer) clearTimeout(runtimeRetryTimer);
        runtimeRetryTimer = delay ? setTimeout(() => {
          runtimeRetryTimer = 0;
          exports.runtime_retry_tick(authenticated,!!get('browser-runtime-dialog')?.open);
        },delay) : 0;
      },
      runtime_check_silently() { void checkBrowserRuntime(false,false,false,true); },
      diagnostics_fetch(p,n,request) {
        const method = text(p,n), frame = diagnosticsRead;
        const current = () => !!exports.settings_current_diagnostics(request,authenticated);
        frame.pending = (async () => {
          const result = await invoke(method,{},current);
          const previous = settingsFormResult;
          settingsFormResult = result;
          try {
            return exports.settings_diagnostics_received(request,authenticated) ? {...diagnosticsState} : null;
          } finally { settingsFormResult = previous; }
        })();
      },
      diagnostics_set_enabled(enabled) { diagnosticsState.enabled = !!enabled; },
      diagnostics_save_enabled(p,n,revision,session,enabled) {
        const input = settingsTarget, method = text(p,n);
        const current = () => !!exports.settings_session_current(session,authenticated);
        void invoke(method,{value:{...diagnosticsState}},current).catch(error => {
          const previous = diagnosticsRejection;
          diagnosticsRejection = {input,error};
          try { exports.diagnostics_enable_failed(revision,session,authenticated,enabled,input.checked,!!error?.message); }
          finally { diagnosticsRejection = previous; }
        });
      },
      diagnostics_bind(index,s,n,k,m) {
        const key = text(k,m);
        const nodes = [...document.querySelectorAll(text(s,n))];
        diagnosticsFields[index] = {key,nodes};
        for (const node of nodes) {
          node.addEventListener('change',() => {
            exports.diagnostics_change(index,!!node.checked,node.value === '',node.valueAsNumber);
          });
        }
      },
      diagnostics_read_bool(index) {
        const value = diagnosticsState[diagnosticsFields[index].key];
        return value === true ? 1 : value === false ? 0 : -1;
      },
      diagnostics_read_number(index) {
        const value = diagnosticsState[diagnosticsFields[index].key];
        return typeof value === 'number' ? value : NaN;
      },
      diagnostics_accepts_option(index) {
        const {nodes,key} = diagnosticsFields[index];
        return Array.from(nodes[0]?.options ?? []).some(option => option.value === diagnosticsState[key]);
      },
      diagnostics_check(index,checked) {
        for (const node of diagnosticsFields[index].nodes) node.checked = !!checked;
      },
      diagnostics_show_value(index,useSaved,p,n) {
        const {nodes,key} = diagnosticsFields[index];
        if (nodes[0]) nodes[0].value = useSaved ? diagnosticsState[key] : text(p,n);
      },
      diagnostics_store_bool(index,value) { diagnosticsState[diagnosticsFields[index].key] = !!value; },
      diagnostics_store_number(index,value) { diagnosticsState[diagnosticsFields[index].key] = value; },
      diagnostics_store_choice(index) {
        const {nodes,key} = diagnosticsFields[index];
        diagnosticsState[key] = nodes[0].value;
      },
      diagnostics_remove(index) { delete diagnosticsState[diagnosticsFields[index].key]; },
      diagnostics_error(p,n) { showToast(text(p,n),true); },
      diagnostics_restore_enabled(value,original,p,n) {
        diagnosticsRejection.input.checked = !!value;
        diagnosticsState.enabled = !!value;
        showToast(original ? diagnosticsRejection.error.message : text(p,n),true);
      },
      diagnostics_disable_inputs(disabled) {
        const form = document.getElementById?.('diagnostics-form');
        if (!form) return;
        for (const field of form.elements) field.disabled = !!disabled;
        for (const input of document.querySelectorAll('[data-auto-pause-live]')) input.disabled = !!disabled;
        const clear = document.getElementById?.('clear-exception-tags');
        if (clear) clear.disabled = !!disabled;
      },
      picker_value_length(index) {
        active = pickerOptions ? String(pickerOptions[index].value) : pickerValues[index];
        return active.length;
      },
      picker_option_disabled(index) { return !!pickerOptions[index].disabled; },
      picker_draw_option(index,selected,p,n) { pickerDrawing.option(index,!!selected,active,text(p,n)); },
      picker_tag_label(index) {
        active = '' + pickerOptions[index].label;
        return active.length;
      },
      picker_draw_tag(index,p,n) { pickerDrawing.tag(index,utf16Text(p,n)); },
      picker_draw_placeholder() { pickerDrawing.placeholder(); },
      picker_draw_empty() { pickerDrawing.empty(); },
      picker_emit_value(ptr,length) {
        pickerSnapshot.add(utf16Text(ptr,length));
      },
      picker_set_expanded(open) {
        pickerControl.trigger.setAttribute('aria-expanded',String(!!open));
        pickerControl.menu.hidden = !open;
      },
      picker_set_disabled(disabled) { pickerControl.trigger.disabled = !!disabled; },
      picker_contains_click() { return pickerControl.root.contains(pickerClick.target); },
      picker_stop_click() { pickerClick.stopPropagation(); },
      picker_activate(open) { pickerControl.onTrigger(!!open); },
      picker_bind_click(id,trigger,p,n) {
        const {control,inPicker} = pickerBinding;
        const target = trigger ? control.trigger : document;
        const callback = trigger ? exports.multiselect_trigger_click : exports.multiselect_document_click;
        target.addEventListener(text(p,n),event => inPicker(event,() => callback(id)));
      },
      picker_selection_changed() {
        const control = pickerControl;
        control.render();
        if (typeof control.onChange === 'function') control.onChange(control.selected());
      },
      template_listen(p,n,e,m,index) {
        const targets = n ? document.querySelectorAll(text(p,n)) : [document];
        const eventName = text(e,m);
        for (const target of targets) {
          target.addEventListener(eventName,event => {
            const previousEvent = dialogEvent, previousText = active;
            dialogEvent = event;
            const value = index === 2 ? String(target.dataset?.dialogTaskType ?? '')
              : index === 5 ? String(target.value ?? '')
              : index === 7 ? String(event.key ?? '') : '';
            active = value;
            try {
              exports.template_dialog_event(index,event.target === target,value.length);
            } finally { dialogEvent = previousEvent; active = previousText; }
          });
        }
      },
      template_dialog_visible() { return !get('template-dialog').hidden; },
      template_open_from_event(rename) { openTemplateDialog(rename ? 'rename' : 'create'); },
      template_submit_from_event() { void confirmTemplateDialog(dialogEvent); },
      template_submit_name(start,end) { templateSubmission.name = active.slice(start,end); },
      template_name_conflict(index,rename) {
        const {rows,existing,name} = templateSubmission;
        const row = rows[index];
        return row.name === name && row.id !== (rename ? existing?.id : undefined);
      },
      template_name_error(p,n) { showToast(text(p,n),true); },
      template_bind_choice(p,n,index) {
        const update = choiceUpdate;
        for (const input of document.querySelectorAll(text(p,n))) {
          input.addEventListener('change',() => {
            const previous = choiceEvent;
            choiceEvent = {input,update};
            try {
              exports.template_choice_change(index,Boolean(input.checked),
                input.type === 'number' ? input.valueAsNumber : Number(input.value));
            } finally { choiceEvent = previous; }
          });
        }
      },
      template_choice_text(p,n,defaults) { writeChoice(text(p,n),choiceEvent.input.value,defaults); },
      template_choice_number(p,n,value,defaults) { writeChoice(text(p,n),value,defaults); },
      template_choice_toggle(p,n,checked) {
        const key = text(p,n);
        choiceEvent.update(config => {
          const previous = templateObject(config[key]) ?? filterDefaults()[key];
          config[key] = {...previous,enabled:Boolean(checked)};
        });
      },
      average_control(index,s,n,k,m,bind) {
        const input = element(s,n);
        if (bind) { bindAverage(input,index); return; }
        const key = text(k,m);
        const field = templateObject(averageConfig[key]) ?? filterDefaults()[key];
        input.value = displayOptionalTemplateNumber(field.value);
      },
      average_store(p,n,value,empty) {
        const key = text(p,n);
        averageConfig[key] = {...filterDefaults()[key],...templateObject(averageConfig[key]),value:empty ? '' : value};
      },
      template_subtype_index(index) { return catalog().types.all.indexOf(subtypeInput[index]); },
      template_subtype_keep(index) { subtypeSelection.push(subtypeInput[index]); },
      template_subtype_append(p,n) { subtypeSelection.push(text(p,n)); },
      template_default_missing(p,n) { return defaultsTarget[text(p,n)] === undefined; },
      template_default_header(version,p,n) {
        defaultsTarget.taskModelVersion = version;
        defaultsTarget.taskType = {value:defaultsKind,label:text(p,n)};
      },
      template_default_write(k,n,v,m,copy,diamondTypes) {
        const key = text(k,n);
        if (copy) {
          defaultsTarget[key] = {...filterDefaults()[key]};
          return;
        }
        const field = JSON.parse(text(v,m));
        if (diamondTypes) field.value = [...catalog().types.diamond];
        defaultsTarget[key] = field;
      },
      badge_class_input() {
        active = `${badge.className}`;
        return active.length;
      },
      badge_class(p,n) { badge.node.className = utf16Text(p,n); },
      shell_listen_preparing() {
        window.mygo?.on?.('zhisuan-runtime-preparing',part => exports.shell_preparing(part === 'browsers'));
      },
      shell_now: () => Date.now(),
      shell_interval(ms) { setInterval(exports.shell_tick,ms); },
      shell_toast(p,n) { showToast(text(p,n)); },
      shell_run_mount(index) {
        try { exports.shell_mount_at(index); }
        catch (error) {
          // Each page previously had its own deferred script and error boundary.
          setTimeout(() => { throw error; },0);
        }
      },
      shell_register_runtime_api() {
        mountUi();
        window.refreshStatusbarAd = workbenchRules.shell.refreshNotices;
        window.checkBeijingTimeDeviation = checkBeijingTimeDeviation;
      },
      shell_mount_auth() { mountAuthPage(); },
      shell_mount_templates() { mountTemplatePage(); },
      shell_register_history_api() {
        window.refreshStatisticsTab = refreshStatisticsTab;
        return !!get('history-filter');
      },
      shell_has_uptime() { return !!document.querySelector('#app-uptime'); },
      shell_format_local_time(timestamp,l,n,z,m) {
        beijingFormatter ??= new Intl.DateTimeFormat(text(l,n),{
          timeZone:text(z,m),year:'numeric',month:'2-digit',day:'2-digit',
          hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false,
        });
        formattedDate = beijingFormatter.format(timestamp);
      },
      shell_date_placeholder(p,n) { formattedDate = text(p,n); },
      shell_clock_digits(magnitude) {
        active = String(magnitude);
        return active.length;
      },
      shell_call_reset(index) {
        const reset = pageResetCallbacks[index];
        reset();
      },
      shell_find_toast_host(p,n) {
        toastMessage.host = get(text(p,n));
        return !!toastMessage.host;
      },
      shell_present_toast(p,n,hold,fade) {
        const {host,content} = toastMessage;
        clearTimeout(toastTimer);
        const item = get('floating-toast-view').content.firstElementChild.cloneNode(true);
        item.className = text(p,n);
        item.textContent = content;
        host.replaceChildren(item);
        toastTimer = setTimeout(() => {
          item.classList.add('is-leaving');
          setTimeout(() => item.remove(),fade);
        },hold);
      },
      shell_write_banner(success) {
        const {node,content,failed} = bannerMessage;
        node.textContent = content;
        node.dataset.error = String(failed);
        if (success) node.dataset.tone = 'success';
        else delete node.dataset.tone;
      },
      shell_fallback_toast() { showToast(bannerMessage.content,bannerMessage.failed); },
      shell_reset_template: () => resetTemplate(),
      shell_restore_login: () => restoreRememberedLogin(),
      shell_focus_auth: () => focusAuthEntry(),
      shell_loading_visible() {
        const loader = document.querySelector('#loadingPage');
        return loader != null && !loader.hidden;
      },
      shell_hide_loading_after(ms) {
        const loader = document.querySelector('#loadingPage');
        setTimeout(() => { loader.hidden = true; },ms);
      },
      meta_expiry(timestamp) {
        active = formatDateTimeBeijing(timestamp);
        return active.length;
      },
      meta_present(p,n) { return !!element(p,n); },
      notice_commit(success) {
        noticeRows = success && Array.isArray(noticePayload) ? noticePayload : [];
        return noticeRows.length;
      },
      notice_text_length(i) {
        const content = noticeRows[i]?.content;
        active = typeof content === 'string' ? content : '';
        return active.length;
      },
      notice_row_type(i) { return Number(noticeRows[i]?.type); },
      notice_url(i) {
        const url = noticeRows[i]?.url;
        active = typeof url === 'string' ? url : '';
        return active.length;
      },
      notice_show(i,titleStart,titleEnd,urlStart,urlEnd) {
        active = '';
        const host = get('statusbar-center');
        const template = get(i < 0 ? 'notice-declaration-view' : 'notice-ticker-view');
        if (!host || !template?.content) return;
        const node = template.content.firstElementChild.cloneNode(true);
        if (i >= 0) {
          const slide = node.lastElementChild, anchor = slide.lastElementChild;
            slide.firstElementChild.textContent = node.title = noticeRows[i].content.slice(titleStart,titleEnd);
            if (urlEnd) anchor.href = anchor.textContent = noticeRows[i].url.slice(urlStart,urlEnd);
          else anchor.remove();
        } else node.title = node.textContent;
        host.replaceChildren(node);
      },
      notice_interval(generation,delay) {
        clearInterval(noticeTimer);
        noticeTimer = delay && get('statusbar-center') ? setInterval(() => exports.notice_tick(generation),delay) : 0;
      },
      navigation_bind(p,n) {
        for (const tab of document.querySelectorAll(text(p,n))) {
          tab.addEventListener('click', () => navigate(tab.dataset.view,true));
        }
      },
      navigation_drawer() { if (typeof openSettingsDrawer === 'function') openSettingsDrawer(); },
      navigation_leave() {
        clearTimeout(schedulePoll);
        if (typeof leaveCollectionView === 'function') leaveCollectionView();
        if (typeof closeSettingsDrawer === 'function') closeSettingsDrawer();
        exports.board_live_begin();
        exports.schedule_poll_invalidate();
      },
      navigation_route_token() { return viewToken(navigation.view,true); },
      navigation_default_token(p,n) { return viewToken(text(p,n)); },
      navigation_nodes(p,n) {
        navigation.nodes = document.querySelectorAll(text(p,n));
        return navigation.nodes.length;
      },
      navigation_id(index,tab) {
        const node = navigation.nodes[index];
        active = tab ? node.dataset.view : node.id;
        return active.length;
      },
      navigation_mark(index,tab,selected) {
        const node = navigation.nodes[index];
        if (!tab) node.hidden = !selected;
        else if (selected) node.setAttribute('aria-current','page');
        else node.removeAttribute('aria-current');
      },
      navigation_authenticated() { return authenticated; },
      navigation_enter() {
        const handler = ZApp.getViewHandler(navigation.view);
        if (handler?.onEnter) handler.onEnter();
      },
      account_error(p,n) { accountError = text(p,n); },
      unbind_field(p,n,fallback,reset) {
        const key = text(p,n);
        if (reset) unbindValues[key] = fallback;
        else if (Object.prototype.propertyIsEnumerable.call(unbindPatch,key)) unbindValues[key] = unbindPatch[key];
      },
      unbind_line(s,n,p,m) {
        const line = text(p,m).replace(/\{(\w+)\}/g, (_,key) => String(unbindValues[key]));
        if (n) element(s,n).textContent = line;
        else unbindConfirmation = line;
      },
      unbind_deduct_hours() {
        try { return Number(unbindValues.deductHours); }
        catch { return NaN; }
      },
      audio_source(p,n) {
        const value = audioSourceUpdate?.[text(p,n)];
        active = typeof value === 'string' ? value : '';
        return active.length;
      },
      audio_replace_source(index) {
        soundSources[index] = active;
        audioPlayers[index] = undefined;
      },
      audio_stop(index) {
        const player = audioPlayers[index];
        if (player) { player.pause(); player.currentTime = 0; }
      },
      audio_paused(index,p,n) {
        const player = audioPlayers[index] ??= new Audio(soundSources[index] ?? text(p,n));
        return player.paused;
      },
      audio_play(index) {
        const player = audioPlayers[index];
        player.currentTime = 0;
        player.play().catch(() => {});
      },
      confirm_title() { confirmation.heading.textContent = confirmation.title; },
      confirm_body(isText,t,n,c,m) {
        const {body,content} = confirmation;
        const child = isText ? workbenchRules.populate(document.createElement(text(t,n)),
          {className:text(c,m),text:content}) : content;
        body.append(...filterDomChildren([child]));
      },
      confirm_button(accept) {
        const {ok,cancel,okText,cancelText} = confirmation;
        const label = accept ? okText : cancelText;
        (accept ? ok : cancel).replaceChildren(...filterDomChildren(label ? [label] : []));
      },
      confirm_danger(p,n) { confirmation.ok.className = text(p,n); },
      confirm_listen(source,p,n,keyboard) { confirmation.bind(source,text(p,n),!!keyboard); },
      splitter_attach(h,hn,t,tn,g,gn,p,pn,vertical) {
        const handle = element(h,hn), target = element(t,tn), panel = element(g,gn);
        if (!handle || !target || !panel) return false;
        splitters[vertical] = {handle,target,panel,property:text(p,pn)};
        return true;
      },
      splitter_listen(vertical,action,p,n) {
        const {handle,panel} = splitters[vertical];
        handle.addEventListener(text(p,n),event => {
          switch (action) {
            case 0: exports.splitter_reset(vertical); break;
            case 1: {
              event.preventDefault();
              handle.setPointerCapture(event.pointerId);
              const {width,top,height} = panel.getBoundingClientRect();
              exports.splitter_down(vertical,event.clientX,width,top,height);
              break;
            }
            case 2: withString('',() => exports.splitter_move(vertical,event.clientX,event.clientY)); break;
            case 3: exports.splitter_up(vertical); break;
          }
        });
      },
      splitter_saved(p,n) {
        try { active = localStorage.getItem(text(p,n)) || ''; }
        catch { active = ''; }
        return active.length;
      },
      splitter_write(vertical,p,n) {
        const {target,property} = splitters[vertical];
        target.style.setProperty(property,utf16Text(p,n));
      },
      splitter_store(p,n,v,m) {
        try { localStorage.setItem(text(p,n),utf16Text(v,m)); }
        catch { /* Keep the visual adjustment when storage is unavailable. */ }
      },
      splitter_clear_property(vertical) {
        const {target,property} = splitters[vertical];
        target.style.removeProperty(property);
      },
      splitter_clear_storage(p,n) {
        try { localStorage.removeItem(text(p,n)); }
        catch { /* The visible split remains reset. */ }
      },
      arrange_listen(p,n,e,m,action) {
        const name = text(e,m);
        const node = n ? element(p,n) : document;
        const panel = get('window-arrange-panel'), host = get('window-arrange');
        node.addEventListener(name, event => exports.arrangement_event(action, panel.hidden,
          node === document && name === 'click' && host.contains(event.target), event.key === 'Escape',
          !!node.checked, node.valueAsNumber));
      },
      arrange_show_number(p,n,value) { element(p,n).value = String(value); },
      arrange_input_bound(p,n,upper) {
        active = String(element(p,n)[upper ? 'max' : 'min']);
        return active.length;
      },
      arrange_notice(p,n,failed) {
        if (failed) showToast(utf16Text(p,n),true);
        else showToast(utf16Text(p,n));
      },
      arrange_load_storage(p,n,b,m) {
        try {
          const root = JSON.parse(localStorage.getItem(text(p,n)) || '{}');
          arrangementStorage = {root,bounds:root?.[text(b,m)],invalid:false};
          return true;
        } catch { return false; }
      },
      arrange_saved_number(p,n) {
        try { return Number(arrangementStorage.bounds?.[text(p,n)]); }
        catch { arrangementStorage.invalid = true; return NaN; }
      },
      arrange_saved_options(a,n,o,m) {
        const {root,bounds,invalid} = arrangementStorage;
        return Number(root?.[text(a,n)] === true) | (Number(bounds?.[text(o,m)] === 'desc') << 1)
          | (Number(invalid) << 2);
      },
      arrange_finish_load() { arrangementStorage = undefined; },
      arrange_begin_output() { arrangementRequest.bounds = {}; },
      arrange_output_number(p,n,value) { arrangementRequest.bounds[text(p,n)] = value; },
      arrange_output_order(k,n,v,m) { arrangementRequest.bounds[text(k,n)] = text(v,m); },
      arrange_store_output(p,n,b,m,a,l,enabled) {
        const key = text(p,n);
        try {
          const saved = JSON.parse(localStorage.getItem(key) || '{}');
          localStorage.setItem(key,JSON.stringify({
            ...(saved && typeof saved === 'object' ? saved : {}),
            [text(a,l)]:Boolean(enabled),[text(b,m)]:arrangementRequest.bounds,
          }));
        } catch { /* Storage may be unavailable. */ }
      },
      arrange_signed_in() { return authenticated; },
      arrange_send_preferences(p,n,enabled) {
        const method = text(p,n), bounds = arrangementRequest.bounds;
        arrangementRequest.pending = (async () => {
          try { await window.mygo.call(method,{enabled:Boolean(enabled),...bounds}); }
          catch { /* Keep local settings when the desktop is disconnected. */ }
        })();
      },
      arrange_window_count() {
        arrangementRequest.windows = loadedTaskAccountWindows();
        return arrangementRequest.windows.length;
      },
      arrange_add_window(index) { arrangementRequest.ids.push(Number(arrangementRequest.windows[index].window.id)); },
      arrange_send_windows(p,n) {
        const {mode,ids,bounds} = arrangementRequest;
        const method = text(p,n);
        arrangementRequest.pending = (async () => unwrap(await window.mygo.call(method,{mode,ids,...bounds})))();
      },
      arrange_save() { void arrangement.sync(); },
      arrange_apply(p,n,m,l,diagonal) {
        const frame = {mode:text(m,l),ids:[]};
        void run(element(p,n), null, async () => {
          if (!withArrangement(frame,exports.arrangement_prepare_apply)) return;
          await frame.pending;
          withArrangement(frame,exports.arrangement_dispatch_apply,!!diagonal);
          await frame.pending;
        });
      },
      assignment_id(index,source) {
        if (source === 0) active = String(assignment.rows[index].id);
        else {
          const win = assignment.windows[index].window;
          active = String(source === 1 ? win.templateId : assignment.cache[win.id]);
        }
        return active.length;
      },
      assignment_state(index) {
        const win = assignment.windows[index].window;
        return Number(!!win.scheduleActive) | (Number(!!win.templateId) << 1)
          | (Number(win.boundTemplateId === undefined) << 2);
      },
      assignment_commit(index,selected,remember) {
        const win = assignment.windows[index].window, row = assignment.rows[selected];
        if (remember) win.boundTemplateId = win.templateId;
        win.templateId = assignment.cache[win.id] = row.id;
        win.templateName = row.name;
      },
      assignment_replace(index) {
        const win = assignment.windows[index].window;
        win.templateId = assignment.cache[win.id] = assignment.replacement;
      },
      assignment_read_cache() { assignment.cache = readTaskWindowTemplateCache(); },
      assignment_collect_windows() {
        assignment.windows = loadedTaskAccountWindows();
        return assignment.windows.length;
      },
      assignment_removed_id() {
        active = String(assignment.removed);
        return active.length;
      },
      assignment_write_cache() { writeTaskWindowTemplateCache(assignment.cache); },
      picker_flags(index) {
        const row = picker.rows[index];
        const payload = templateObject(row.payload);
        return Number(!!payload) | (Number(payload?.taskType?.value === 'redBag') << 1)
          | (Number(String(row.id) === picker.value) << 2);
      },
      picker_option(index,p,n) {
        if (index < 0) picker.options.append(new Option(text(p,n), ''));
        else if (index === picker.rows.length) picker.options.append(new Option(picker.win.templateName, picker.value));
        else {
          const row = picker.rows[index];
          picker.options.append(new Option(text(p,n) + row.name, String(row.id)));
        }
      },
      picker_publish(index) {
        const {select,rows,value,options} = picker;
        select.replaceChildren(options);
        select.value = index === -2 ? value : index === -1 ? '' : String(rows[index].id);
      },
      task_message_units() {
        active = String(taskMessage);
        return active.length;
      },
      task_badge(p,n,tone,tlen,raw) {
        taskDisplay.label = raw ? taskMessage : utf16Text(p,n);
        taskDisplay.tone = text(tone,tlen);
      },
      task_clock(p,n) { taskDisplay.countdown = utf16Text(p,n); },
      task_mark_running() { taskWindow.localStopped = false; },
      task_audio_key(index) {
        const row = audioRows[index];
        active = String(row.windowId ?? row.id ?? '');
        return active.length;
      },
      task_audio_status(index) { active = audioRows[index].status ?? ''; return active.length; },
      task_audio_message(index) { active = String(audioRows[index].message || ''); return active.length; },
      task_win_count(index,red) {
        return Number(audioRows[index][red ? 'redBagWinningCount' : 'winningCount']);
      },
      task_play_sound(p,n) {
        // Keep the original unbound callback invocation even for host-supplied players.
        const play = taskAudio;
        play?.(text(p,n));
      },
      disable_inputs(p,n,disabled) {
        for (const input of document.querySelectorAll(text(p,n))) input.disabled = Boolean(disabled);
      },
      group_adopt_catalog() {
        const {incoming} = accountGroups;
        accountGroups.catalog = taskAccountCatalog = Array.isArray(incoming) ? incoming : [];
        accountGroups.saved = loadedTaskAccountGroupIds;
        return taskAccountCatalog.length;
      },
      group_saved_count() { return accountGroups.saved.length; },
      group_update_controls() { updateTaskAccountControls(); },
      group_update_backpack() { renderBackpackAccounts(); },
      group_id(index, saved) {
        active = String(saved ? accountGroups.saved[index] : accountGroups.catalog[index].id);
        return active.length;
      },
      group_keep(index) { accountGroups.loaded.push(accountGroups.saved[index]); },
      group_publish_loaded() { loadedTaskAccountGroupIds = accountGroups.loaded; },
      group_prepare_rows() {
        accountGroups.container = get('task-account-groups');
        if (!accountGroups.container) return false;
        accountGroups.prototype = get('account-group-row-view').content.firstElementChild;
        return true;
      },
      group_show_empty() {
        accountGroups.container.replaceChildren(get('account-group-empty-view').content.cloneNode(true));
      },
      group_publish_rows() { accountGroups.container.replaceChildren(...accountGroups.rows); },
      group_empty(index) { return (accountGroups.catalog[index].windows?.length ?? 0) === 0; },
      group_count_text(index) {
        active = String(accountGroups.catalog[index].windows?.length ?? 0);
        return active.length;
      },
      group_row(index,checked,disabled,empty,p,n) {
        const group = accountGroups.catalog[index], row = accountGroups.prototype.cloneNode(true);
        const [input,name,count] = row.children;
        row.dataset.groupId = input.value = String(group.id);
        input.checked = !!checked;
        input.disabled = !!disabled;
        input.dataset.empty = String(!!empty);
        if (group.name != null) name.title = name.textContent = String(group.name);
        count.textContent = utf16Text(p,n);
        row.addEventListener('contextmenu',event => showTaskAccountContextMenu(event,{contextType:'group',group}));
        accountGroups.rows.push(row);
      },
      grid_identity_field(p,n,group) {
        const source = group ? gridIdentity.group : gridIdentity.win;
        active = String(source[text(p,n)] ?? '');
        return active.length;
      },
      grid_identity_text(index,p,n) {
        gridIdentity.row.cells[index].textContent = utf16Text(p,n);
      },
      grid_selection_disabled(index) { return selectionInputs[index].disabled; },
      grid_set_selection(index,checked,notify) {
        const input = selectionInputs[index];
        input.checked = !!checked;
        if (notify) input.dispatchEvent(new Event('change',{bubbles:true}));
      },
      grid_selection_controls() { updateTaskAccountControls(); },
      grid_selection_class(checked) {
        gridChangeTarget.closest('tr')?.classList.toggle('is-selected',!!checked);
      },
      grid_menu_item(p,n,a,m) { gridMenu.push({label:text(p,n),action:text(a,m)}); },
      grid_menu_context_id() {
        const {context,group} = gridContextAction;
        active = String(group ? context.group.id : context.window.id);
        return active.length;
      },
      grid_menu_checkbox_count(group) {
        const host = get(group ? 'task-account-groups' : 'account-grid-rows');
        gridContextAction.checkboxes = host.querySelectorAll(group
          ? 'input[name="task-account-group"]' : 'input[name="task-account-window"]');
        return gridContextAction.checkboxes.length;
      },
      grid_menu_checkbox_id(index) {
        active = gridContextAction.checkboxes[index].value;
        return active.length;
      },
      grid_menu_load_group(index) {
        const {checkboxes,context} = gridContextAction;
        checkboxes[index].checked = true;
        return loadTaskAccountGroups({append:true,groupIds:[context.group.id]});
      },
      grid_menu_loaded_count() {
        gridContextAction.loaded = loadedTaskAccountWindows();
        return gridContextAction.loaded.length;
      },
      grid_menu_loaded_group(index) {
        active = String(gridContextAction.loaded[index].group.id);
        return active.length;
      },
      grid_menu_append_window(index) {
        gridContextAction.windows.push(gridContextAction.loaded[index].window.id);
      },
      grid_menu_remove(group) {
        const {context,windows} = gridContextAction;
        gridContextAction.pending = removeGridWindows(null,group ? windows : [context.window.id]);
      },
      grid_menu_open() {
        const frame = gridContextAction;
        frame.pending = run(null,null,async () => {
          frame.reply = unwrap(await window.mygo.call('Workspace.OpenAccountBrowser',frame.context.window.id));
          withGridContext(frame,() =>
            exports.grid_menu_open_result(frame.reply?.success === true,frame.reply?.focused === false));
        });
      },
      grid_menu_start(index) { void startBoardTasks([gridContextAction.checkboxes[index]]); },
      grid_menu_stop(index,found) {
        gridContextAction.pending = stopGridWindows(found ? [gridContextAction.checkboxes[index]] : []);
      },
      grid_menu_notice(p,n,failed) {
        const {context,group,reply} = gridContextAction;
        const label = text(p,n).replace(/\{(name|error)\}/g,(_,key) =>
          key === 'name' ? String(group ? context.group.name : context.window.name) : reply.focusError || '未知错误');
        showToast(label,!!failed);
      },
      grid_menu_open_error(p,n) {
        const reply = gridContextAction.reply;
        throw new Error(reply?.msg || reply?.message || text(p,n));
      },
      grid_write_clipboard(start,end,p,n) {
        const value = active.slice(start,end), notice = text(p,n);
        void (async () => {
          try { await navigator.clipboard.writeText(value); showToast(notice); }
          catch { /* The WebView may deny clipboard access. */ }
        })();
      },
      grid_has_live_metric(p,n) { return gridMember?.[text(p,n)] != null; },
      grid_metric_input(p,n,live) { return Number((live ? gridMember : gridWindow)[text(p,n)]); },
      grid_metric_cell(p,n,c,m) {
        const cell=gridRow.insertCell();
        cell.className=text(c,m);
        cell.textContent=utf16Text(p,n);
      },
      grid_view_selected_id(index) {
        active = gridView.checked[index].value;
        return active.length;
      },
      grid_view_member_id(index) {
        active = String(gridView.members[index].windowId);
        return active.length;
      },
      grid_view_window_id(index) {
        active = String(gridView.windows[index].window.id);
        return active.length;
      },
      grid_view_draw_window(index,memberIndex,hasMember,p,n) {
        const {group,window:win} = gridView.windows[index], winId = active;
        const member = hasMember ? gridView.members[memberIndex] : undefined;
        const grid = workbenchRules.accountGrid;
        const row = gridView.prototype.cloneNode(true);
        row.dataset.windowId = winId;
        row.addEventListener('click',event => grid.clickRow(event,row));
        row.addEventListener('contextmenu',event => showTaskAccountContextMenu(event,{contextType:'window',group,window:win}));

        const checkbox = row.cells[0].firstElementChild;
        checkbox.value = winId;
        if (win.templateId) checkbox.dataset.templateId = String(win.templateId);
        if (win.boundTemplateId) checkbox.dataset.boundTemplateId = String(win.boundTemplateId);
        const select = row.cells[4].firstElementChild;
        select.disabled = busy;
        select.setAttribute('aria-label',String(win.name)+text(p,n));
        select.addEventListener('click',event => event.stopPropagation());
        select.addEventListener('change',() => void grid.assignWindowTemplate(select,win));
        workbenchRules.boardTemplates(select,availableTemplates,win);

        const status = grid.status(member,win.localStopped,Date.now(),win);
        grid.identity(row,win,group,index);
        row.cells[5].append(ZUI.StatusBadge({text:status.label,tone:status.tone}));
        row.cells[6].textContent = String(status.countdown ?? '');
        const selected = grid.row(row,winId,win,member);
        row.classList.toggle('is-selected',selected);
        checkbox.checked = selected;
        gridView.rows.push(row);
      },
      grid_view_publish() { workbenchRules.accountGrid.publish(gridView.container,gridView.rows); },
      grid_view_group_count() { return selectedTaskAccountGroups().length; },
      grid_action_feedback(p,n,failed) { showToast(text(p,n),!!failed); },
      grid_action_redraw() { syncAccountWorkspaceView(); },
      grid_remove_id(index) {
        active = String(gridAction.windows[index]);
        return active.length;
      },
      grid_remove_persist() { persistTaskAccountLoadState(); },
      grid_remove_update_controls() { updateTaskAccountControls(); },
      grid_stop_collect_tasks() {
        gridAction.tasks = workbenchRules.accountGrid.activeMembers(liveLotteryMembers(liveLotteryTask),gridAction.checked);
        return gridAction.tasks.length;
      },
      grid_stop_checked_id(index) {
        active = String(gridAction.checked[index].value);
        return active.length;
      },
      grid_action_load_windows() {
        gridAction.loaded = loadedTaskAccountWindows();
        return gridAction.loaded.length;
      },
      grid_stop_loaded_id(index) {
        active = String(gridAction.loaded[index].window.id);
        return active.length;
      },
      grid_stop_mark_local(index) { gridAction.loaded[index].window.localStopped = true; },
      grid_stop_has_batch() {
        gridAction.batch = liveLotteryTask?.batchId;
        return !!gridAction.batch;
      },
      grid_stop_dispatch(batch) {
        const frame = gridAction;
        frame.pending = run(get('stop-selected-live-lottery'),null,async () => {
          if (batch) {
            exports.board_live_begin();
            try {
              const ids = frame.tasks.map(task => task.windowId);
              const reply = await window.mygo.call('Workspace.StopSelectedLiveLotteryTasks',frame.batch,ids);
              showLiveLotteryTask(unwrap(reply));
            } finally { exports.board_live_resume(liveLotteryActive()); }
          } else {
            for (const task of frame.tasks) unwrap(await window.mygo.call('Workspace.StopLiveLotteryTask',task.id));
            await refreshLiveLotteryTask();
          }
        });
      },
      grid_start_remember_editor() {
        if (typeof rememberEditorInTemplate === 'function') rememberEditorInTemplate();
      },
      grid_start_template_count() { return availableTemplates.length; },
      grid_start_window_id(index) { return Number(gridAction.checked[index].value); },
      grid_start_template_id(index) { return Number(gridAction.checked[index].dataset.templateId); },
      grid_start_add_account(windowId,templateId) { gridAction.accounts.push({windowId,templateId}); },
      grid_start_validate(index) {
        const template = availableTemplates[index];
        const saved = template.savedPayload ?? templateObject(template.payload);
        gridAction.template = template;
        gridAction.saved = saved;
        gridAction.error = typeof validateTemplateConfig === 'function' ? validateTemplateConfig(saved,template.id) : '';
        return !gridAction.error;
      },
      grid_start_has_draft() { return JSON.stringify(gridAction.template.payload) !== JSON.stringify(gridAction.saved); },
      grid_start_template_feedback(p,n,failed) {
        const label = text(p,n).replace(/\{(name|error)\}/g,(_,key) =>
          key === 'name' ? String(gridAction.template.name) : gridAction.error);
        showToast(label,!!failed);
      },
      grid_start_cookie_count(usable) {
        return (usable ? availableCollectionCookies() : collectionCookieList()).length;
      },
      grid_start_confirm(p,n) {
        const {checked,current} = gridAction;
        gridAction.confirmation = window.confirmStartWithAccountCookies(text(p,n),async () => {
          if (!current()) return;
          await importCollectionCookiesForTask(checked);
          if (current() && typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
        });
      },
      grid_start_cancel() {
        gridAction.pending = window.stopTasksAndCollectionAfterCancelledStart();
      },
      grid_start_send(collecting) { gridAction.pending = dispatchBoardTaskStart(gridAction,!!collecting); },
      grid_start_publish() { showLiveLotteryTask(unwrap(gridAction.reply)); },
      grid_import_error(p,n) { gridImportError = text(p,n); },
      grid_binding_template_id(index) {
        const id = availableTemplates[index].id;
        return typeof id === 'number' ? id : NaN;
      },
      grid_binding_count() {
        gridBinding.windowIds = gridBinding.win ? [gridBinding.win.id] : selectedTaskAccounts().map(input => Number(input.value));
        return gridBinding.windowIds.length;
      },
      grid_binding_capture_template(index) { gridBinding.template = availableTemplates[index]; },
      grid_binding_edit_template(index) {
        const template = availableTemplates[index];
        openView('templates');
        if (typeof selectTemplate === 'function') selectTemplate(template);
      },
      grid_binding_restore_select() {
        const {button,win} = gridBinding;
        button.value = win.templateId ? String(win.templateId) : '';
      },
      grid_binding_update_window() {
        const {win,templateId,template} = gridBinding;
        win.templateId = templateId;
        win.templateName = template?.name;
      },
      grid_binding_read_cache() { gridBinding.cache = readTaskWindowTemplateCache(); },
      grid_binding_cache_window(index) {
        gridBinding.cache[gridBinding.windowIds[index]] = gridBinding.templateId;
      },
      grid_binding_write_cache() { writeTaskWindowTemplateCache(gridBinding.cache); },
      grid_binding_sync_template() {
        if (gridBinding.template && typeof syncTemplateWithRunning === 'function') {
          gridBinding.sync = syncTemplateWithRunning(gridBinding.template);
        }
      },
      grid_binding_window_id(index) { return gridBinding.windowIds[index]; },
      grid_binding_member_count() {
        gridBinding.members = workbenchRules.accountGrid.activeMembers(liveLotteryMembers(liveLotteryTask));
        return gridBinding.members.length;
      },
      grid_binding_scope_window(index) { return Number(gridBinding.members[index].windowId); },
      grid_binding_scope_template(index) { return Number(gridBinding.members[index].templateId); },
      grid_binding_emit_scope(windowId,templateId) { gridBinding.scopeAccounts.push({windowId,templateId}); },
      grid_binding_refresh(windowRow) {
        if (windowRow) syncAccountWorkspaceView();
        else gridBinding.refresh = refreshTaskAccounts();
      },
      grid_binding_feedback(p,n,failed) {
        const message = text(p,n);
        showToast(failed ? message : message.replace('{template}',() => gridBinding.template?.name ?? '模板'),!!failed);
      },
      template_selected_record(index,previous) {
        return (previous ? templateMerge.previous : templateMerge.rows)[index].id === templateMerge.selectedId;
      },
      template_copy_editor(source,useActive) {
        const clone = value => JSON.parse(JSON.stringify(value));
        const snapshots = [editorRecord.savedPayload,editorRecord.payload];
        const savedPayload = clone(source === 2 ? defaultTemplateConfig() : snapshots[source]);
        const payload = clone(useActive ? editorRecord.payload : savedPayload);
        editingTemplate = {...editorRecord,savedPayload,payload};
        selectedTemplateId = editorRecord.id;
        get('template-editor-title').textContent = editorRecord.name;
        get('template-payload').value = JSON.stringify(payload,null,2);
        return JSON.stringify(payload) !== JSON.stringify(savedPayload);
      },
      template_refresh_editor() {
        templateValueChanged();
        updateTemplateActionState();
        syncActiveTemplateCard();
      },
      template_current_row(index,editing) {
        const row = availableTemplates[index];
        return editing ? !!editingTemplate && row.id === editingTemplate.id : row.id === selectedTemplateId;
      },
      template_keep_draft(source) {
        const savedPayload = [editingTemplate.savedPayload,editingTemplate.payload,editorDraft][source];
        editingTemplate = {...editingTemplate,savedPayload,payload:editorDraft};
      },
      template_replace_draft(index) { availableTemplates[index] = editingTemplate; },
      template_first_selection() { selectedTemplateId = availableTemplates[0]?.id; },
      template_reopen_row(index) { editTemplate(availableTemplates[index]); },
      template_keep_editor(index) {
        const row = availableTemplates[index];
        editingTemplate = {...row,payload:readStructuredTemplate() ?? row.payload};
        get('template-editor-title').textContent = row.name;
      },
      template_clear_editor() { resetTemplate(); },
      template_reset_record() { editingTemplate = selectedTemplateId = undefined; },
      template_default_payload() {
        const field = get('template-payload');
        if (field) field.value = JSON.stringify(defaultTemplateConfig(),null,2);
      },
      template_sync_board_choices() { if (typeof syncTestBagStartChoices === 'function') syncTestBagStartChoices(); },
      template_emit_cards() { templateStore.renderCards(availableTemplates); },
      template_finish_list() {
        updateTemplateActionState();
        syncActiveTemplateCard();
        if (typeof syncAccountWorkspaceView === 'function') syncAccountWorkspaceView();
      },
      template_display_normalized() { renderTemplates(normalizeLoadedTemplates(incomingTemplates)); },
      template_cache_available() { return !!templateCacheKey; },
      template_cache_load() {
        const rows = JSON.parse(localStorage.getItem(templateCacheKey));
        cacheRead.rows = rows;
        return Array.isArray(rows) ? rows.length : 0;
      },
      template_cache_number(index,revision) {
        const value = cacheRead.rows[index]?.[revision ? 'revision' : 'id'];
        return typeof value === 'number' ? value : NaN;
      },
      template_cache_has_name_payload(index) {
        const row = cacheRead.rows[index];
        return typeof row.name === 'string' && Object.hasOwn(row,'payload');
      },
      template_cache_keep(index) { cacheRead.result.push(cacheRead.rows[index]); },
      template_cache_write() {
        try { localStorage.setItem(templateCacheKey,JSON.stringify(incomingTemplates)); } catch { /* Storage unavailable. */ }
      },
      template_remember_current() { rememberEditorInTemplate(); },
      template_confirmed_id_matches(index) { return availableTemplates[index].id === confirmedChange.record.id; },
      template_replace_confirmed(index) { confirmedChange.rows[index] = confirmedChange.record; },
      template_append_confirmed() { confirmedChange.rows.push(confirmedChange.record); },
      template_publish_confirmed() {
        selectedTemplateId = confirmedChange.record.id;
        updateTemplateList(confirmedChange.rows);
        return availableTemplates.length;
      },
      template_open_confirmed() { editTemplate(confirmedChange.record); },
      template_refresh_notice(p,n,failed) { showToast(text(p,n),!!failed); },
      template_action_notice(p,n,s,m,hasDetail,failed) {
        showToast(text(p,n) + (hasDetail ? String(mutationDetail) : '') + text(s,m),!!failed);
      },
      template_refresh_question(t,n,b,m,o,l,c,k) {
        templateWrite.question = ZUI.confirm({title:text(t,n),content:text(b,m),okText:text(o,l),cancelText:text(c,k)});
      },
      template_read_for_editor(p,n) {
        const {current} = templateWrite;
        void runTemplateAction(get(text(p,n)),current,async () => {
          const refreshed = await refreshTemplatesWithCache();
          templateStore.finishRefresh(current(),refreshed);
        });
      },
      template_removed_alias(index) {
        const alias = removal.aliases[index];
        active = typeof alias === 'string' ? alias : '';
        return active.length;
      },
      template_removed_row(index) { return removal.rows[index].id === removal.id; },
      template_rebind_removed_windows() {
        if (typeof replaceDeletedTaskWindowTemplate === 'function') {
          replaceDeletedTaskWindowTemplate(removal.id,removal.output[0]?.id);
        }
      },
      template_publish_survivors() {
        selectedTemplateId = removal.output[0]?.id;
        updateTemplateList(removal.output);
        return !!removal.output[0];
      },
      template_open_first_survivor() { editTemplate(removal.output[0]); },
      template_append_survivor(index) {
        removal.row = {...removal.rows[index]};
        removal.output.push(removal.row);
      },
      template_rest_reference(field) {
        const payload = templateObject(removal.row[templatePayloadKeys[field]]);
        active = String(payload?.cycleRestTaskTemplateId?.value ?? '');
        return active.length;
      },
      template_clear_reference(field) {
        const key = templatePayloadKeys[field];
        const payload = removal.row[key];
        removal.row[key] = {...payload,cycleRestTaskTemplateId:{...payload.cycleRestTaskTemplateId,value:''}};
      },
      template_merge_record(index,draftIndex) {
        const row=templateMerge.rows[index];
        const savedPayload=JSON.parse(JSON.stringify(templateObject(row.payload) ?? defaultTemplateConfig()));
        const payload=draftIndex >= 0 ? templateMerge.previous[draftIndex].payload : JSON.parse(JSON.stringify(savedPayload));
        templateMerge.output.push({...row,savedPayload,payload});
      },
      numeric_bind(index,p,n) { bindNumeric(text(p,n),index); },
      numeric_prepare(i,n,k,m,p,l) {
        const input=document.getElementById(text(i,n));
        if (!input) return false;
        const key=text(k,m), member=text(p,l);
        const saved=templateObject(numericConfig[key]);
        numericField={input,stored:(saved ?? filterDefaults()[key])[member],
          savedMember:saved?.[member],legacy:saved?.value};
        return true;
      },
      numeric_enabled(p,n,strict) {
        const enabled=numericConfig[text(p,n)]?.enabled;
        return strict ? enabled === true : Boolean(enabled);
      },
      numeric_read(source,operation) {
        const {stored,savedMember,legacy}=numericField;
        const raw=source===0 ? stored : source===1 ? savedMember : legacy;
        if (operation===0) return raw === undefined ? 0 : raw === null ? 1 : 2;
        if (operation===1) return Number(raw);
        const formatted=displayOptionalTemplateNumber(raw);
        return formatted === '' ? NaN : Number(formatted);
      },
      numeric_display(enabled,toggle,value) {
        const {input}=numericField;
        input.disabled=!toggle && !enabled;
        if (toggle) input.checked=Boolean(enabled);
        else input.value=Number.isNaN(value) ? '' : String(value);
      },
      numeric_store(k,n,p,m,number,toggle) {
        const key=text(k,n),member=text(p,m);
        const previous=templateObject(numericConfig[key]) ?? filterDefaults()[key];
        const value=toggle ? Boolean(number) : Number.isNaN(number) ? null : number;
        numericConfig[key]={...previous,[member]:value};
      },
      numeric_default(p,n) {
        const key=text(p,n);
        if (numericConfig[key]===undefined) numericConfig[key]={...filterDefaults()[key]};
      },
      template_rest_kind(i) {
        return ['','lottery','redBag'].indexOf(templateObject(restChoices.items[i].payload)?.taskType?.value);
      },
      template_rest_matches(i,id) {
        const t = restChoices.items[i], ref = restChoices.selected;
        return id ? String(t.id) === ref : t.reference === ref || Boolean(t.aliases?.includes(ref));
      },
      template_rest_option(i,p,n) {
        const t = i >= 0 ? restChoices.items[i] : null;
        const label = text(p,n);
        restChoices.options.push(new Option(t ? label + String(t.name) : label,
          t ? String(t.id) : i === -2 ? restChoices.selected : ''));
      },
      template_rest_select(i) {
        const input = document.querySelector('#template-rest-template');
        input.replaceChildren(...restChoices.options);
        input.value = i >= 0 ? String(restChoices.items[i].id) : restChoices.selected;
      },
      template_store_pattern(p,n) {
        const value = n ? text(p,n) : filterDefaults().bagMixPattern.value;
        patternConfig.bagMixPattern = {...templateObject(patternConfig.bagMixPattern),value};
      },
      template_mix_pattern_value(useDefault) {
        const value = useDefault ? filterDefaults().bagMixPattern.value : templateChoiceValue(mixConfig.bagMixPattern);
        if (typeof value !== 'string') return -1;
        active = value;
        return active.length;
      },
      template_bound(p,n,upper,presence) {
        const value = validation.config[text(p,n)]?.[upper ? 'max' : 'value'];
        return presence ? Number(value != null && value !== '') : Number(value);
      },
      template_validation_reference() {
        active = String(validation.config.cycleRestTaskTemplateId?.value ?? '');
        return active.length;
      },
      template_validation_trimmed_reference(start,end) { validation.reference = active.slice(start,end); },
      template_validation_target_count() { return validation.templates.length; },
      template_validation_target_match(index,source) {
        const {templates,reference} = validation;
        const target = templates[index];
        if (source === 0) return String(target.id) === reference;
        if (source === 1) return target.reference === reference;
        return !!target.aliases?.includes(reference);
      },
      template_validation_target_is_current(index) { return validation.templates[index].id === validation.currentId; },
      template_validation_target_kind(index) {
        return ['','lottery','redBag'].indexOf(templateObject(validation.templates[index].payload)?.taskType?.value);
      },
      template_validation_text(p,n) { validationError = text(p,n); },
      template_subtype(k,n,v,m,gift) {
        const key = text(k,n);
        subtypeCatalog.labels[key] = text(v,m);
        subtypeCatalog.types[gift ? 'gift' : 'diamond'].push(key);
        subtypeCatalog.types.all.push(key);
      },
      template_begin_card(index) {
        const template = cardList.records[index];
        const row = cardList.prototype.cloneNode(true);
        const button = row.querySelector('button');
        button.dataset.templateId = String(template.id);
        button.addEventListener('click',() => selectTemplate(template));
        row.querySelector('.template-card__name').textContent = template.name ?? '';
        cardList.rows.push(row);
        cardList.row = row;
        cardList.config = templateObject(template.payload);
        return ['','lottery','redBag'].indexOf(cardList.config?.taskType?.value);
      },
      template_card_subtypes() {
        const values = templateChoiceValue(cardList.config.redBagSubTypes);
        subtypeInput = Array.isArray(values) ? values : [];
        return subtypeInput.length;
      },
      template_card_range() {
        cardList.range = String(cardList.config.lotteryRange?.value);
        return ['all','small','large','custom'].indexOf(cardList.range);
      },
      template_inherited_range() {
        // Historical range labels used ordinary object property lookup.
        if (Object.hasOwn(Object.prototype,cardList.range)) {
          cardList.row.querySelector('.template-card__subtitle').textContent = String(({})[cardList.range]);
        }
      },
      template_card_text(p,n,s,m) {
        cardList.row.querySelector('.template-card__icon').textContent = text(p,n);
        cardList.row.querySelector('.template-card__subtitle').textContent = text(s,m);
      },
      template_commit_cards() { get('template-list').replaceChildren(...cardList.rows); },
      template_mark_card(i,active) { activeCards[i].classList.toggle('is-active',!!active); },
      schedule_card_set(s,n,k,m,p,l) {
        const node = scheduleCard.row.querySelector(text(s,n)), key = text(k,m);
        const value = utf16Text(p,l);
        if (key === 'aria-label') node.setAttribute(key,value);
        else node[key] = value;
      },
      schedule_card_field(p,n,empty) {
        const value = scheduleCard.plan[text(p,n)];
        active = (empty === 1 && value == null) || (empty === 2 && !value) ? '' : String(value);
        return active.length;
      },
      schedule_card_group(index) {
        active = String(scheduleCard.groups[index] ?? '');
        return active.length;
      },
      schedule_card_style(running,disabled,enabled) {
        const {row} = scheduleCard;
        row.classList.toggle('is-running',!!running);
        row.classList.toggle('is-disabled',!!disabled);
        row.querySelector('input').checked = !!enabled;
      },
      schedule_card_placeholder(s,n,p,l) {
        scheduleCard.row.querySelector(text(s,n)).replaceWith(document.createTextNode(text(p,l)));
      },
      schedule_card_listen(action,p,n) {
        const {controls,plan,view,session} = scheduleCardBinding;
        const button = controls[action];
        button.addEventListener(text(p,n),() => {
          const enabled = controls[0].checked;
          withScheduleAction({session,plan,enabled,button},() =>
            exports.schedule_row_action(action,session,authenticated,busy,enabled,view.running));
        });
      },
      schedule_group_id(source,index) {
        const item = scheduleGroupPicker.sources[source][index];
        active = String(source === 2 ? item : item.id);
        return active.length;
      },
      schedule_group_option(source,index,checked,p,n) {
        const item = scheduleGroupPicker.sources[source][index];
        const value = String(source === 2 ? item : item.id);
        const label = n ? utf16Text(p,n) : item.name;
        scheduleGroupPicker.options.push(ZUI.Checkbox({label,value,checked:Boolean(checked)}));
      },
      schedule_template_option(index,p,n) {
        const {templates,selected,options} = scheduleTemplatePicker;
        const value = index >= 0 ? String(templates[index].id) : index === -2 ? selected : '';
        const label = index >= 0 ? templates[index].name : text(p,n);
        options.push(new Option(label,value));
        return value === selected;
      },
      schedule_load_field(s,n,k,m,d,l) {
        const node = element(s,n);
        if (node) node.value = scheduleFields?.[text(k,m)] ?? text(d,l);
      },
      schedule_input_value(s,n) {
        active = element(s,n).value;
        return active.length;
      },
      schedule_write_input(k,n,start,end) { schedulePayload[text(k,n)] = active.slice(start,end); },
      schedule_form_groups() {
        schedulePayload.browserGroupIds = selectedScheduleBrowserGroupIds();
        return schedulePayload.browserGroupIds.length;
      },
      schedule_form_same_time() { return schedulePayload.startTime === schedulePayload.endTime; },
      schedule_form_enabled() { schedulePayload.enabled = document.querySelector('#task-schedule-enabled').checked; },
      schedule_template_matches(index) {
        return String(availableTemplates[index].id) === schedulePayload.templateId;
      },
      schedule_template_problem(index) {
        if (typeof validateTemplateConfig !== 'function') return false;
        const template = availableTemplates[index];
        const problem = validateTemplateConfig(templateObject(template.payload));
        if (problem) scheduleError = `${template.name}：${problem}`;
        return Boolean(problem);
      },
      row_present(record,p,n,allowFalsy) {
        const value = (record ? rowRecord : rowDetails)[text(p,n)];
        return allowFalsy ? value != null : Boolean(value);
      },
      row_field(record,p,n) {
        active = String((record ? rowRecord : rowDetails)[text(p,n)]);
        return active.length;
      },
      row_cell() { rowCell = reportRow.insertCell(); },
      row_write(p,n,c,l,v,m) {
        const label = utf16Text(v,m);
        if (!n) {
          if (l) rowCell.className = text(c,l);
          rowCell.textContent = label;
        } else if (text(p,n) === 'badge') rowCell.append(ZUI.StatusBadge({text:label}));
        else rowCell.append(ZUI.el(text(p,n), {className:text(c,l),text:label}));
      },
      view_number_text(value,percent) {
        active = percent ? value.toFixed(2) : String(value);
        return active.length;
      },
      view_copy_text(p,n) {
        const output = new Uint16Array(exports.memory.buffer,p,n);
        for (let i = 0; i < n; i++) output[i] = active.charCodeAt(i);
      },
      row_detail_string(p,n) {
        const value = rowDetails[text(p,n)];
        active = typeof value === 'string' ? value : '';
        return active.length;
      },
      row_details_equal(a,n,b,m) { return rowDetails[text(a,n)] === rowDetails[text(b,m)]; },
      row_anchor_link(p,n,t,m) {
        rowCell.append(ZUI.el('a',{className:'anchor-link',href:rowDetails.anchor_home_url,
          title:utf16Text(t,m),attrs:{target:'_blank',rel:'noreferrer'},text:utf16Text(p,n)}));
      },
      row_time(record,p,n,numeric) {
        const value = (record ? rowRecord : rowDetails)[text(p,n)];
        active = formatDateTimeBeijing(numeric ? Number(value) : value);
        return active.length;
      },
      row_gift_begin() { giftWrapper = ZUI.el('div',{className:'gift-cell'}); },
      row_gift_image(p,n) { giftWrapper.append(historyGiftImage(rowDetails.gift_image_url,utf16Text(p,n))); },
      row_gift_placeholder(hasId,p,n) {
        const id = hasId ? String(rowDetails.gift_id) : '';
        giftWrapper.append(ZUI.el('span',{className:'gift-cell__fallback',
          dataset:id ? {missingGiftImage:id,giftName:utf16Text(p,n)} : {},text:'礼'}));
      },
      row_gift_caption(p,n) {
        giftWrapper.append(ZUI.el('span',{text:utf16Text(p,n)}));
        rowCell.append(giftWrapper);
      },
      summary_root() { summaryFields = summaryRoot; },
      summary_descend(p,n) { summaryFields = summaryFields?.[text(p,n)]; },
      summary_has(p,n) { return summaryFields?.[text(p,n)] != null; },
      summary_input(p,n) { return Number(summaryFields?.[text(p,n)]); },
      summary_field(p,n) {
        const value = summaryFields?.[text(p,n)];
        if (value == null) return -1;
        active = String(value);
        return active.length;
      },
      summary_commit(s,n,k,m,p,l) {
        const node = element(s,n);
        if (node) node[text(k,m)] = utf16Text(p,l);
      },
      report_input(p,n) { return Number(rowDetails[text(p,n)]); },
      notification_checked(p, n) { return notificationFields[text(p,n)] === true; },
      notification_form_value(s,n,k,m,render) {
        const field = element(s,n), key = text(k,m);
        if (render) field.value = notificationFields[key] ?? '';
        else notificationFields[key] = field.value;
      },
      notification_range(s,n,k,m) {
        const select = element(s,n), value = notificationFields[text(k,m)];
        if (!Array.from(select.options).some(option => option.value === value)) return false;
        select.value = value;
        return true;
      },
      notification_error(p,n) { throw Error(text(p,n)); },
      notification_webhook(p,n,start,end) {
        const value = active.slice(start,end);
        notificationFields[text(p,n)] = value;
        if (!value) return 1;
        try { return new URL(value).protocol === 'https:' ? 1 : 2; }
        catch { return 0; }
      },
      notification_collect(s, n, p, l) { notificationFields[text(p,l)] = element(s,n).checked; },
      dom_remove(s, n, k, m) { element(s, n)?.removeAttribute(text(k, m)); },
      dom_focus(s, n) { element(s, n)?.focus(); },
      dom_property(s, n, k, m, v, l) {
        const node = element(s, n);
        if (node) node[text(k, m)] = text(v, l);
      },
      dom_property_utf16(s,n,k,m,p,l) {
        const node = element(s,n);
        if (node) node[text(k,m)] = utf16Text(p,l);
      },
      dom_input_value(s,n) {
        active = element(s,n)?.value || '';
        return active.length;
      },
      dom_population_flags(index) {
        const value = domPopulation.entries[index][1];
        return Number(value === undefined) | (Number(value === null) << 1)
          | (Number(!!value) << 2) | (Number(typeof value === 'object') << 3);
      },
      dom_population_key(index) {
        active = domPopulation.entries[index][0];
        return active.length;
      },
      dom_population_assign(index,kind) {
        const {node,entries} = domPopulation, [key,value] = entries[index];
        switch (kind) {
          case 1: node[key] = value; break;
          case 2: node[key] = Boolean(value); break;
          case 3: node.textContent = String(value); break;
          case 7: Object.assign(node.style,value); break;
        }
      },
      dom_population_members(index) {
        domPopulation.members = Object.entries(domPopulation.entries[index][1]);
        return domPopulation.members.length;
      },
      dom_population_member_allowed(index,listener) {
        const value = domPopulation.members[index][1];
        return listener ? typeof value === 'function' : value != null;
      },
      dom_population_set_member(index,kind) {
        const {node,members} = domPopulation, [key,value] = members[index];
        if (kind === 4) node.setAttribute(key,String(value));
        else if (kind === 5) node.dataset[key] = String(value);
        else node.addEventListener(key,value);
      },
      dom_population_children() {
        domPopulation.children = domPopulation.children.flat();
        return domPopulation.children.length;
      },
      dom_population_keep_child(index) {
        const value = domPopulation.children[index];
        return value != null && value !== false;
      },
      dom_population_append(index) { domPopulation.node.append(domPopulation.children[index]); },
      dom_population_collect(index) { domPopulation.result.push(domPopulation.children[index]); },
      dom_checkbox_begin(p,n) {
        const frame = domCheckbox;
        frame.row = document.getElementById(text(p,n)).content.firstElementChild.cloneNode(true);
        workbenchRules.populate(frame.row.firstElementChild,frame.input);
      },
      dom_checkbox_label(p,n,isText) {
        domCheckbox.child = isText ?
          workbenchRules.populate(document.createElement(text(p,n)),{text:domCheckbox.label}) : domCheckbox.label;
      },
      dom_checkbox_class_input() {
        active = `${domCheckbox.className}`;
        return active.length;
      },
      dom_checkbox_finish(p,n) {
        const {row,child} = domCheckbox;
        workbenchRules.populate(row,{className:utf16Text(p,n)},child);
      },
      dom_bool(s, n, k, m, value) {
        const node = element(s, n);
        if (node) node[text(k, m)] = Boolean(value);
      },
      dom_attribute(s, n, k, m, v, l) { element(s, n)?.setAttribute(text(k, m), text(v, l)); },
      dom_class(s, n, k, m, enabled) { element(s, n)?.classList.toggle(text(k, m), Boolean(enabled)); },
      code_unit: index => active.charCodeAt(index),
      history_group_identity(index,selected) {
        const {catalog,previous,ids} = historyGroups;
        const raw = selected ? previous[index].value : catalog[index].name;
        historyGroups.name = raw;
        if (!raw) return 0;
        const known = ids.get(raw);
        if (known !== undefined) return known;
        const id = ids.size + 1;
        ids.set(raw,id);
        return id;
      },
      history_group_option(selected) {
        const name = historyGroups.name;
        historyGroups.options.push(new Option(name,name,false,!!selected));
      },
      history_image_id(index) {
        active = historyImages.nodes[index].dataset.missingGiftImage || '';
        return active.length;
      },
      history_image_include(index) { historyImages.ids.push(historyImages.nodes[index].dataset.missingGiftImage); },
      history_image_fetch(p,n) {
        const state = historyImages;
        state.pending = (async () => {
          try {
            state.reply = await window.mygo.call(text(p,n),state.ids);
            withHistoryImages(state,() => exports.history_image_response(state.nodes.length,state.current()));
          } catch { /* Keep the existing placeholders on lookup failure. */ }
        })();
      },
      history_image_read_map() {
        historyImages.map = unwrap(historyImages.reply);
        return historyImages.map !== null && typeof historyImages.map === 'object';
      },
      history_image_url(index) {
        historyImages.url = historyImages.map[historyImages.nodes[index].dataset.missingGiftImage];
        active = historyImages.url ? String(historyImages.url) : '';
        return active.length;
      },
      history_image_connected(index) { return historyImages.nodes[index].isConnected; },
      history_image_replace(index,p,n) {
        const node = historyImages.nodes[index];
        node.replaceWith(historyGiftImage(historyImages.url,node.dataset.giftName || text(p,n)));
      },
      history_header(p,n,sortable,index) {
        if (!historyHeaderRow) return;
        const cell = document.createElement('th');
        cell.textContent = text(p,n);
        if (sortable) {
          cell.className = 'is-sortable';
          cell.addEventListener('click',() => exports.history_header_click(index));
        }
        historyHeaderRow.append(cell);
      },
      history_load_sorted_page(page) { void run(null,null,() => loadHistory(currentHistoryFilter(page))); },
      history_empty_row(columns,p,n) {
        const cell = historyTable.rows.insertRow().insertCell();
        cell.colSpan = columns;
        cell.className = 'empty';
        cell.textContent = text(p,n);
      },
      history_next_row() {
        const next = historyTable.entries.next();
        if (next.done) return false;
        const [index,record] = next.value;
        historyView.renderRow(historyTable.rows.insertRow(),record,index);
        return true;
      },
      history_listen(s,n,e,m,index) {
        const eventName = text(e,m);
        for (const control of document.querySelectorAll(text(s,n))) {
          control.addEventListener(eventName,event => {
            const previous = historyEvent;
            historyEvent = event;
            const value = index === 0 ? String(control.dataset.historyMode ?? '')
              : index === 1 ? String(control.dataset.historyGranularity ?? '')
              : index === 8 ? String(event.key ?? '') : '';
            try {
              withString(value,() => exports.history_control_event(index,value.length,
                Number(control.value),busy,authenticated));
            } finally { historyEvent = previous; }
          });
        }
      },
      history_prevent_default() { historyEvent.preventDefault(); },
      history_edit_dates(reset) { if (reset) resetHistory(); else historyView.today(); },
      history_initial_size(size) { get('history-page-size').value = String(size); },
      history_refresh_groups() { renderHistoryGroupOptions(); },
      history_capture_query() {
        const source = historyLoad.source;
        queryResult = historyLoad.query = {...source,kind:source.kind};
        return queryResult.kind ? historyModes.indexOf(queryResult.kind) : -2;
      },
      history_fetch_query(id,p,n) {
        const load = historyLoad;
        load.current = () => !!exports.history_current(id);
        load.pending = invoke(text(p,n),load.query,load.current).then(result => {
          load.result = result;
          withHistoryLoad(load,() => exports.history_received(id));
        });
      },
      history_publish_query() {
        historyQuery = historyLoad.query;
        renderHistory(historyLoad.result,historyLoad.current);
      },
      history_register_page() {
        ZApp.onView('history',{onEnter:() => void refreshStatisticsTab()});
        ZApp.registerReset(resetHistory);
      },
      history_clear_query() { historyQuery = undefined; },
      history_edit_dates_to_default() { historyView.today(true); },
      history_render_empty() { renderHistory(); },
      history_load_first() { historyRefreshPending = loadHistory(currentHistoryFilter(1)); },
      history_has_start_date() { return Boolean(get('history-from').value); },
      history_submit_first(fromForm) {
        const control = historyEvent.currentTarget;
        const button = fromForm ? historyEvent.submitter ?? control.querySelector('[type=submit]') : control;
        void run(button,null,() => loadHistory(currentHistoryFilter(1)));
      },
      history_jump_value() { return historyEvent.currentTarget.valueAsNumber; },
      history_load_page(value,advanceRaw,pageSize) {
        const query = {...historyQuery,page:advanceRaw ? rawHistoryPage + 1 : value,pageSize};
        void run(historyEvent.currentTarget,null,() => loadHistory(query));
      },
      history_query_paging(size) {
        queryResult.page = queryInputs.page;
        queryResult.pageSize = size;
      },
      history_query_date(k,n,p,m) { queryResult[text(k,n)] = get(text(p,m))?.value || ''; },
      history_element_present(p,n) { return !!element(p,n); },
      history_observe_result() { historyView.observePage(reportFrame.result); },
      history_paint_headers() { return renderHistoryHeaders(); },
      history_paint_overview() { historyView.overview(reportFrame.result?.dailyOverview); },
      history_paint_body(columns) {
        historyView.body(get('history-rows'),reportFrame.result?.records ?? [],columns,reportFrame.current);
      },
      history_paint_footer() { historyView.footer(reportFrame.result); },
      history_filter_group_present(index) { return Boolean(queryInputs.groups[index].value); },
      history_filter_append_group(index) { (queryResult.groupNames ??= []).push(queryInputs.groups[index].value); },
      history_filter_value(p,n) {
        active = get(text(p,n))?.value || '';
        return active.length;
      },
      history_filter_slice(p,n,start,end) { queryResult[text(p,n)] = active.slice(start,end); },
      history_query_text(p,n,v,m) { queryResult[text(p,n)] = text(v,m); },
      history_clear_groups() {
        for (const option of get('history-groups')?.options ?? []) option.selected = false;
      },
      inventory_expiry_text(p,n) { expiryLabel = text(p,n); },
      inventory_store_group_selection(p,n) {
        try {
          const ids = Array.from(get('backpack-query-groups').selectedOptions,option => option.value);
          localStorage.setItem(text(p,n),JSON.stringify(ids));
        } catch { /* The current selection remains available in the WebView. */ }
      },
      inventory_sync_clean_controls() { syncBackpackCleanControls(); },
      backpack_view_present() { return !!get('backpack-room-probe-form'); },
      backpack_view_listen(p,n,e,m,action) {
        get(text(p,n)).addEventListener(text(e,m),event => {
          const previous = backpackEvent, previousText = active, previousRoom = backpackRoom;
          backpackEvent = {event};
          try { exports.backpack_view_event(action,!!event.currentTarget.checked); }
          finally { backpackEvent = previous; active = previousText; backpackRoom = previousRoom; }
        });
      },
      backpack_view_bind_filters() { backpackRun.bindFilters(); },
      backpack_view_render_groups() { renderBackpackGroups(); },
      backpack_view_render_accounts() { renderBackpackAccounts(); },
      backpack_view_register() {
        ZApp.onView('backpack',{onEnter() {
          if (typeof refreshTaskAccounts === 'function') void refreshTaskAccounts();
        }});
        ZApp.registerReset(exports.backpack_view_reset);
      },
      backpack_view_prevent_default() { backpackEvent.event.preventDefault(); },
      backpack_view_checked_count() {
        backpackEvent.accounts = backpackCheckedAccounts();
        return backpackEvent.accounts.length;
      },
      backpack_view_busy() { return busy; },
      backpack_view_concurrency() { return get('backpack-room-probe-concurrency').valueAsNumber; },
      backpack_view_clear(index,one,concurrency) {
        const button = backpackEvent.event.currentTarget;
        if (one) {
          const account = backpackAccountInput(backpackQueriedAccounts[index]);
          void runBackpackAction(button,() => startBackpackClear([account],...backpackClearArgs(concurrency)));
        } else {
          const args = backpackClearArgs(concurrency), accounts = backpackEvent.accounts;
          void runBackpackAction(get('start-backpack-room-probe'),() => startBackpackClear(accounts,...args));
        }
      },
      backpack_view_selected_groups() { return get('backpack-query-groups').selectedOptions.length; },
      backpack_view_group_windows() {
        backpackEvent.accounts = backpackRun.groupWindows(get('backpack-query-groups'),taskAccountCatalog);
        return backpackEvent.accounts.length;
      },
      backpack_view_query(index,one) {
        const accounts = one ? [backpackQueriedAccounts[index]] : backpackEvent.accounts;
        void runBackpackAction(backpackEvent.event.currentTarget,() => readBackpack(accounts,!!one));
      },
      backpack_view_account_count() { return backpackQueriedAccounts.length; },
      backpack_view_account_id(index) {
        active = String(backpackQueriedAccounts[index].id);
        return active.length;
      },
      backpack_view_set_checked(gifts,checked) {
        backpackRun.selectWindows(backpackQueriedAccounts,backpackInventories,!!gifts,!!checked);
      },
      backpack_view_log_collapsed() { return !!get('backpack-clean-panel')?.classList.contains('is-collapsed'); },
      backpack_view_room_length() {
        active = String(get('backpack-room-probe-url').value || '');
        return active.length;
      },
      backpack_view_room_error() { showToast(backpackRoom.error,true); },
      backpack_view_open(index,room,p,n,u,m) {
        const account = backpackQueriedAccounts[index], button = backpackEvent.event.currentTarget;
        const url = room ? backpackRoom.url : text(u,m);
        const command = text(p,n);
        void runBackpackAction(button,async view => {
          const reply = await window.mygo.call(command,Number(account.id),url);
          const previous = backpackOpenReply;
          backpackOpenReply = {reply,account};
          try { exports.backpack_view_open_result(view,room,authenticated); }
          finally { backpackOpenReply = previous; }
        });
      },
      backpack_view_decode_open() {
        backpackOpenReply.info = unwrap(backpackOpenReply.reply);
        return backpackOpenReply.info?.success === true;
      },
      backpack_view_open_failed(p,n) {
        const {info} = backpackOpenReply;
        throw new Error(info?.msg || info?.message || text(p,n));
      },
      backpack_view_opened(p,n) {
        showToast(text(p,n).replace('{name}',() => String(backpackOpenReply.account.name)));
      },
      backpack_view_action_button(disabled) {
        if (disabled) {
          activeBackpackButton = backpackAction.button;
          if (activeBackpackButton) activeBackpackButton.disabled = true;
        } else {
          if (activeBackpackButton) activeBackpackButton.disabled = false;
          activeBackpackButton = undefined;
        }
      },
      backpack_view_action_error(p,n) { showToast(backpackAction.error.message || text(p,n),true); },
      backpack_view_wipe_accounts() {
        backpackInventories = new Map();
        backpackQueriedAccounts = [];
      },
      backpack_view_reset_form() { get('backpack-room-probe-form')?.reset(); },
      backpack_view_reset_log() { backpackRun.log('',false,true); },
      backpack_view_notice(p,n) { showToast(text(p,n),true); },
      inventory_group_selection(stored,p,n) {
        const group = inventoryGroups;
        if (stored) {
          try { group.ids = (JSON.parse(localStorage.getItem(text(p,n))) || []).map(String); }
          catch { group.ids = []; }
        } else group.ids = Array.from(group.select.selectedOptions,o => o.value);
        return group.ids.length;
      },
      inventory_group_id(index,selected) {
        active = selected ? inventoryGroups.ids[index] : String(inventoryGroups.catalog[index].id);
        return active.length;
      },
      inventory_group_option(index,selected) {
        const g = inventoryGroups.catalog[index];
        inventoryGroups.result.push(new Option(g.name,String(g.id),false,Boolean(selected)));
      },
      inventory_group_windows(index) { return inventoryGroups.catalog[index].windows?.length ?? 0; },
      inventory_group_sequence(group,index) { return Number(inventoryGroups.catalog[group].windows[index].seq); },
      inventory_add_window(index,windowIndex,seq) {
        const group = inventoryGroups.catalog[index], win = group.windows[windowIndex];
        inventoryGroups.result.push({id:win.id,seq,name:win.name,groupId:group.id,groupName:group.name});
      },
      inventory_filter_paint() {
        for (const item of document.querySelectorAll('[data-backpack-filter]')) {
          const selected = item === clickedInventoryFilter;
          item.classList.toggle('is-active',selected);
          item.setAttribute('aria-selected',String(selected));
        }
      },
      inventory_redraw_accounts() { renderBackpackAccounts(); },
      inventory_sidebar_start() {
        renderBackpackGroups();
        inventorySidebar.list = get('backpack-account-list');
        inventorySidebar.accounts = backpackQueriedAccounts;
        inventorySidebar.records = backpackInventories;
        return inventorySidebar.list ? inventorySidebar.accounts.length : -1;
      },
      inventory_prepare_window_rows() {
        inventorySidebar.template = get('backpack-window-view').content.firstElementChild;
        inventorySidebar.rows = [];
      },
      inventory_render_window_row(index) {
        const {rows,template,visible} = inventorySidebar;
        rows.push(backpackWindowRow(template,visible[index]));
      },
      inventory_publish_visible() { inventorySidebar.list.replaceChildren(...inventorySidebar.rows); },
      inventory_paint_right_pane() { renderBackpackRightPane(); },
      inventory_window_success(index) {
        const {accounts,records} = inventorySidebar;
        inventorySidebar.record = records.get(String(accounts[index].id));
        return inventorySidebar.record?.status === 'success';
      },
      inventory_window_key(index) {
        active = String(inventorySidebar.accounts[index].id);
        return active.length;
      },
      inventory_window_gifts() { return inventorySidebar.record.gifts?.length ?? 0; },
      inventory_window_quantity(index) { return Number(inventorySidebar.record.gifts[index]?.count); },
      inventory_window_visible(index) { inventorySidebar.visible.push(inventorySidebar.accounts[index]); },
      inventory_log_clear(p,n) {
        backpackLog.list.replaceChildren(get(text(p,n)).content.cloneNode(true));
      },
      inventory_log_append(c,n,l,m) {
        const {list,message} = backpackLog;
        list.querySelector('.backpack-log-empty')?.remove();
        const time = new Date().toLocaleTimeString(text(l,m),{hour12:false});
        list.append(ZUI.el('li',{className:text(c,n),text:`[${time}] ${message}`}));
        list.scrollTop = list.scrollHeight;
      },
      inventory_gift_quantity(index) { return Number(inventoryRow.gifts[index].count); },
      inventory_window_field(p,n,empty) {
        const value = inventoryRow.account[text(p,n)];
        active = String(empty ? value ?? '' : value);
        return active.length;
      },
      inventory_window_text(s,n,p,m) {
        inventoryRow.row.querySelector(text(s,n)).textContent = utf16Text(p,m);
      },
      inventory_window_badge(p,n,failed,checked,activeRow) {
        const {input,badge,row} = inventoryRow;
        row.classList.toggle('is-active',Boolean(activeRow));
        input.disabled = Boolean(failed);
        input.checked = Boolean(checked);
        badge.classList.toggle('is-error',Boolean(failed));
        badge.textContent = utf16Text(p,n);
      },
      inventory_detail_field(p,n) {
        active = String(inventoryDetail[text(p,n)]);
        return active.length;
      },
      inventory_card_field(p,n) {
        active = String(giftCard[text(p,n)]);
        return active.length;
      },
      inventory_card_label(k,n,p,m) {
        giftCard.labels[text(k,n)] = utf16Text(p,m);
      },
      inventory_empty(s,n,p,m,failed) {
        const label = text(p,m);
        const props = failed ? {className:'empty message',dataset:{error:'true'},text:inventoryError || label}
          : {className:'empty',text:label};
        element(s,n).replaceChildren(ZUI.el('p',props));
      },
      backpack_progress(p,n,percent) {
        const summary = get('backpack-clean-summary'), bar = get('backpack-clean-progress');
        if (summary) summary.textContent = utf16Text(p,n);
        if (bar) bar.value = percent;
      },
      backpack_notice(p,n) { showToast(utf16Text(p,n)); },
      inventory_next_account() {
        const next = inventorySource.accounts.next();
        if (next.done) return false;
        inventorySource.key = String(next.value.id);
        inventorySource.record = inventorySource.records.get(inventorySource.key);
        inventorySource.gifts = undefined;
        return true;
      },
      inventory_record_status() {
        const record = inventorySource.record;
        return !record ? -1 : Number(record.status === 'success');
      },
      inventory_identity(gift) {
        const item = inventorySource.gift;
        active = gift ? String(item.propDefId || item.giftId || item.name || item.key) : inventorySource.key;
        return active.length;
      },
      inventory_next_gift() {
        inventorySource.gifts ??= (inventorySource.record.gifts || [])[Symbol.iterator]();
        const next = inventorySource.gifts.next();
        inventorySource.gift = next.value;
        return !next.done;
      },
      inventory_quantity() { return Number(inventorySource.gift.count); },
      inventory_price() {
        const price = inventorySource.gift.diamondCount;
        return price == null || price === '' ? NaN : Number(price);
      },
      inventory_expiry_value() { return Number(inventorySource.gift.nextExpire) || 0; },
      inventory_new_group(p,n) {
        inventory.items.push({name:inventorySource.gift.name || text(p,n),batches:[],imageList:[]});
      },
      inventory_copy_images(index) {
        const images = inventorySource.gift.imageList;
        if (!Array.isArray(images)) return false;
        const urls = images.filter(url => typeof url === 'string' && url);
        inventory.items[index].imageList = urls;
        return urls.length !== 0;
      },
      inventory_compare_names(left,right) { return inventory.items[left].name.localeCompare(inventory.items[right].name,'zh-CN'); },
      inventory_sorted_item(index) { inventorySource.sorted.push(inventory.items[index]); },
      inventory_totals(totalGifts, totalValue, unknownPriceCount, nextExpiry, successCount, failedCount) {
        Object.assign(inventory, { totalGifts, totalValue, unknownPriceCount, nextExpiry, successCount, failedCount });
      },
      inventory_group(index, total, accountCount, price) {
        Object.assign(inventory.items[index], { total, accountCount, price: Number.isNaN(price) ? undefined : price });
      },
      inventory_batch(index, expiry, quantity) { inventory.items[index].batches.push([expiry, quantity]); },
      restore_remember(checked) { get('remember-password').checked = !!checked; },
      restore_username() { loginRestore.username.value = loginRestore.saved.userName; },
      restore_password(useSaved) { loginRestore.password.value = useSaved ? loginRestore.saved.password : ''; },
      restore_decrypt(attempt) {
        const frame = loginRestore;
        frame.pending = (async () => {
          try {
            const reply = await window.mygo.call('Workspace.RestoreRememberedPassword',frame.saved.userName,frame.saved.protectedPassword);
            const value = unwrap(reply);
            if (exports.auth_restore_accept(attempt,authenticated,!frame.password.value,
                frame.username.value.trim() === frame.saved.userName,get('remember-password').checked)) {
              frame.password.value = value;
            }
          } catch { /* The original profile key may be unavailable. */ }
        })();
      },
      schedule_poll_timer(ms) {
        clearTimeout(schedulePoll);
        schedulePoll = ms ? setTimeout(refreshTaskSchedules,ms) : undefined;
      },
      schedule_error_text(p,n) {
        const node = element(p,n);
        if (node) node.textContent = scheduleError;
      },
      schedule_plan_state(index) {
        const state = scheduleList.plans[index].state;
        active = typeof state === 'string' ? state : '';
        return active.length;
      },
      schedule_plan_flags(index) {
        const plan = scheduleList.plans[index];
        return Number(!!plan.enabled) | (Number(!!plan.message) << 1);
      },
      schedule_plan_message(index) {
        const msg = scheduleList.plans[index].message;
        active = typeof msg === 'string' ? msg : '';
        return active.length;
      },
      schedule_visible(index,p,n,running,disabled,problem) {
        scheduleList.render(scheduleList.plans[index],{label:text(p,n),running:!!running,disabled:!!disabled,problem:!!problem});
      },
      schedule_commit_cards() { get('task-schedules-list')?.replaceChildren(...scheduleList.rows); },
      schedule_save_acquire() { holdOperationButton(scheduleSave.submit); },
      schedule_save_error(p,n,original) {
        workbenchRules.scheduleEditor.message(false,original ? scheduleReply.error.message : text(p,n));
      },
      schedule_save_release(refresh) {
        if (refresh && typeof updateTaskAccountControls === 'function') updateTaskAccountControls();
      },
      schedule_save_render(p,n,warning) {
        showToast(text(p,n),Boolean(warning));
      },
    },
  });
  function httpUrl(value) {
    return typeof value === 'string' && withString(value, () => Boolean(exports.ui_http_url(value.length)));
  }
  function projectInventoryGroups(select,catalog,options) {
    const result = [], previous = active, previousGroups = inventoryGroups;
    inventoryGroups = {select,catalog,result};
    try { exports.inventory_groups(catalog.length,select.options.length > 0,options); }
    finally { inventoryGroups = previousGroups; active = previous; }
    return result;
  }
  function withSummary(fields, render) {
    const previous = summaryFields, previousRoot = summaryRoot, previousText = active;
    summaryRoot = summaryFields = fields;
    try { render(); } finally { summaryFields = previous; summaryRoot = previousRoot; active = previousText; }
  }
  function catalog() {
    if (!subtypeCatalog) {
      subtypeCatalog = {labels:{},types:{diamond:[],gift:[],all:[]}};
      exports.template_catalog();
    }
    return subtypeCatalog;
  }
  function projectDefaults(target,kind,project) {
    const previousTarget = defaultsTarget, previousKind = defaultsKind;
    defaultsTarget = target;
    defaultsKind = kind;
    try { project(); return target; }
    finally { defaultsTarget = previousTarget; defaultsKind = previousKind; }
  }
  function writeChoice(key,value,defaults) {
    choiceEvent.update(config => {
      config[key] = {...(defaults ? filterDefaults()[key] : null),...templateObject(config[key]),value};
    });
  }
  function filterDefaults() {
    return fieldDefaults ??= projectDefaults({},undefined,exports.template_filter_defaults);
  }
  function templateRoomAccountLimit(value) {
    return exports.room_account_limit(Number(displayOptionalTemplateNumber(templateChoiceValue(value))));
  }
  function holdOperationButton(button) {
    operationButton = button;
    if (button) button.disabled = true;
  }
  function withWorkspaceRequest(frame,operation) {
    const previous = currentRequest;
    currentRequest = frame;
    try { return operation(); }
    finally { currentRequest = previous; }
  }
  async function sendWorkspaceRequest(frame,method) {
    let failed = false;
    try { frame.reply = await window.mygo.call(method,frame.action,frame.payload ?? {}); }
    catch (error) { frame.error = error; failed = true; }
    withWorkspaceRequest(frame,() => exports.request_receive(failed));
    return frame.data;
  }
  function withLoginSession(frame,operation) {
    const previous = loginSession;
    loginSession = frame;
    try { return operation(); }
    finally { loginSession = previous; }
  }
  async function sendLoginRequest(frame,command,current) {
    const {attempt,userName,password,rememberPassword,savedLogin} = frame;
    try { frame.account = await invoke(command,{userName,password,rememberPassword},current); }
    catch (error) {
      if (!current()) return;
      withLoginSession(frame,() => exports.auth_rejected_login(attempt,
        typeof error?.code === 'number' ? error.code : NaN,
        savedLogin.userName === userName,savedLogin.password === password));
      throw error;
    }
    return withLoginSession(frame,() => {
      exports.auth_receive_login(attempt);
      return frame.next;
    });
  }
  async function syncLoginCollection(frame,attempt,method) {
    try { frame.collectionReply = await window.mygo.call(method,availableCollectionCookies()); }
    catch (error) {
      if (exports.auth_attempt_current(attempt)) throw error;
      return;
    }
    return withLoginSession(frame,() => {
      frame.next = undefined;
      exports.auth_receive_collection_sync(attempt);
      return frame.next;
    });
  }
  async function refreshLoginTemplates(frame,attempt) {
    let fallback = false, rejected = false;
    try { fallback = (await refreshTemplatesWithCache()) === false; }
    catch (error) { frame.templateError = error; rejected = true; }
    withLoginSession(frame,() => exports.auth_template_refresh_result(attempt,rejected,fallback,
      authenticated,!!frame.templateError?.message));
  }
  function withString(value, run) {
    const previous = active;
    active = value;
    try { return run(); } finally { active = previous; }
  }
  function mountUi() {
    const {populate} = workbenchRules;

    function el(tag, props = {}, ...children) {
      return populate(document.createElement(tag), props, ...children);
    }

    function template(id) {
      return document.getElementById(id).content.firstElementChild.cloneNode(true);
    }

    function MultiSelect({ id, selectId, placeholder = '请选择', emptyText = '暂无选项', onChange, onTrigger } = {}) {
      let options = [];

      const root = template('multiselect-view');
      const [nativeSelect,triggerEl,menuEl] = root.children;
      const tagsEl = triggerEl.firstElementChild;
      const state = workbenchRules.createMultiSelect({root,trigger:triggerEl,menu:menuEl,render,onChange,onTrigger});
      populate(root,{id});
      populate(nativeSelect,{id:selectId});
      if (id) {
        tagsEl.id = id + '-tags';
        triggerEl.id = id + '-trigger';
        menuEl.id = id + '-menu';
      }

      function render() {
        const native = [], tags = [], menu = [];
        state.render(options,{
          tag(index,ariaLabel) {
            const opt = options[index], tag = template('multiselect-tag-view');
            populate(tag.firstElementChild,{text:opt.label});
            populate(tag.lastElementChild,{attrs:{'aria-label':ariaLabel},
              on:{click:event => state.select(event,String(opt.value),true,false)}});
            tags.push(tag);
          },
          option(index,selected,value,mark) {
            const opt = options[index];
            const entry = new Option(opt.label,value,false,selected);
            entry.disabled = Boolean(opt.disabled);
            native.push(entry);
            const button = template('multiselect-option-view');
            button.disabled = Boolean(opt.disabled);
            button.classList.toggle('is-selected',selected);
            button.setAttribute('aria-selected',String(selected));
            button.addEventListener('click',event => state.select(event,value,false,opt.disabled));
            populate(button.firstElementChild,{text:opt.label});
            button.lastElementChild.textContent = mark;
            menu.push(button);
          },
          placeholder() { tags.push(el('span',{className:'mac-multiselect__placeholder',text:placeholder})); },
          empty() { menu.push(el('div',{className:'mac-multiselect__empty',text:emptyText})); },
        });
        nativeSelect.replaceChildren(...native);
        tagsEl.replaceChildren(...tags);
        menuEl.replaceChildren(...menu);
      }

      state.bind();
      render();

      return {
        root,
        trigger: triggerEl,
        setOptions(nextOptions) {
          options = Array.isArray(nextOptions) ? nextOptions : [];
          state.replace(options,true);
          render();
        },
        getSelected() {
          return state.selected();
        },
        setSelected(values) {
          state.replace([...values].map(String));
          render();
        },
        clear() {
          state.replace([]);
          render();
        },
        setDisabled: state.disable,
        isOpen: state.isOpen,
        setOpen: state.open,
      };
    }

    window.ZUI = Object.freeze({
      el,
      Checkbox: workbenchRules.checkbox,
      StatusBadge: workbenchRules.statusBadge,
      MultiSelect,
      confirm: workbenchRules.confirm,
    });  }
  function filterDomChildren(children) {
    const previous = domPopulation, result = [];
    domPopulation = {children,result};
    try { exports.dom_filter_children(); return result; }
    finally { domPopulation = previous; }
  }
  function removeWorkspaceWindows(ids) {
    for (const id of ids) {
      const value = String(id);
      withString(value,() => exports.workspace_mark_removed(value.length));
    }
  }
  function withBoardRead(frame,operation) {
    const previous = boardRead;
    boardRead = frame;
    try { return operation(); }
    finally { boardRead = previous; }
  }
  function withRuntimeConfigRequest(frame,operation) {
    const previous = runtimeConfigRequest;
    runtimeConfigRequest = frame;
    try { return operation(); }
    finally { runtimeConfigRequest = previous; }
  }
  async function readRuntimeConfig(frame) {
    const {command,key,revision,session} = frame;
    const current = () => !!exports.runtime_config_current(revision,session,authenticated);
    try { frame.saved = await invoke(command,{key},current); }
    catch { frame.saved = undefined; }
    withRuntimeConfigRequest(frame,() => exports.runtime_config_read(revision,session,authenticated));
  }
  async function saveRuntimeConfig(frame) {
    const {command,key,session} = frame;
    const revision = exports.runtime_begin_config_write(frame.revision,session,authenticated);
    if (!revision) return;
    const current = () => !!exports.settings_session_current(session,authenticated);
    await invoke(command,{key,value:workbenchRules.shell.configFields({},true)},current);
    const probe = withRuntimeConfigRequest(frame,() => {
      exports.runtime_config_written(session,authenticated);
      return frame.probe;
    });
    if (probe) {
      const available = await probe;
      exports.runtime_config_saved(revision,session,authenticated,!!available);
    }
  }
  function finishRuntimeProbe(frame,id,failed) {
    const previous = runtimeReply;
    runtimeReply = frame;
    try { return !!exports.runtime_check_result(id,failed); }
    finally { runtimeReply = previous; }
  }
  async function startBoardRead(operation) {
    const frame = {};
    withBoardRead(frame,operation);
    return frame.pending;
  }
  async function sendBoardRead(frame,stage,request,method) {
    let failed = false;
    try {
      if (stage === 1) {
        frame.value = await invoke(method,undefined,() => !!exports.board_catalog_current(request,authenticated));
      } else frame.reply = await window.mygo.call(method);
    } catch (error) { frame.error = error; failed = true; }
    return withBoardRead(frame,() => {
      frame.pending = undefined;
      try { exports.board_receive_read(stage,request,failed); }
      catch (error) {
        frame.error = error;
        exports.board_report_read_failure(stage,request);
      }
      return frame.pending;
    });
  }
  function withLiveMembers(frame, run) {
    const previous = liveProjection, previousText = active;
    liveProjection = frame;
    try { return run(); }
    finally { liveProjection = previous; active = previousText; }
  }
  function withGridBinding(frame, operation) {
    const previous = gridBinding;
    gridBinding = frame;
    try { return operation(); }
    finally { gridBinding = previous; }
  }
  function withGridContext(frame, operation) {
    const previous = gridContextAction;
    gridContextAction = frame;
    try { return operation(); }
    finally { gridContextAction = previous; }
  }
  function withGridAction(frame, operation) {
    const previous = gridAction, previousText = active;
    gridAction = frame;
    try { return operation(); }
    finally { gridAction = previous; active = previousText; }
  }
  function selectedBoardAccounts() {
    const container = get('account-grid-rows');
    return container ? Array.from(container.querySelectorAll('input[name="task-account-window"]:checked')) : [];
  }
  function selectedBoardGroups() {
    const container = get('task-account-groups');
    return container ? Array.from(container.querySelectorAll('input[name="task-account-group"]:checked')) : [];
  }
  function withAssignment(frame,operation) {
    const previous = assignment, previousText = active;
    assignment = frame;
    try { return operation(); }
    finally { assignment = previous; active = previousText; }
  }
  function resolveBoardTemplateCache() {
    const rows = availableTemplates;
    withAssignment({rows},() => exports.resolve_board_template_cache(Array.isArray(rows) ? rows.length : 0));
  }
  function replaceBoardTemplateCache(deletedId,replacementId) {
    withAssignment({removed:deletedId,replacement:replacementId},() =>
      exports.replace_board_template_cache(!!replacementId));
  }
  function boardGroupIds(checked) {
    const previous = boardGroupSearch, previousText = active;
    const ids = [];
    boardGroupSearch = {checked,ids};
    try { exports.workspace_groups_for_windows(taskAccountCatalog.length,checked.length); }
    finally { boardGroupSearch = previous; active = previousText; }
    return ids;
  }
  async function importBoardGroupCookies(checked) {
    const importCookies = window.importCollectionCookiesFromGroups;
    const hasImporter = typeof importCookies === 'function';
    const groupIds = hasImporter ? boardGroupIds(checked) : [];
    const previous = gridImportError;
    gridImportError = '';
    try {
      if (!exports.grid_import_cookies_check(hasImporter,groupIds.length)) throw new Error(gridImportError);
    } finally { gridImportError = previous; }
    const imported = await importCookies(groupIds);
    const previousResult = gridImportError;
    gridImportError = '';
    try {
      if (!exports.grid_import_cookies_result(!!imported?.usable,imported?.message != null)) {
        throw new Error(imported?.message ?? gridImportError);
      }
    } finally { gridImportError = previousResult; }
    showToast(imported.message);
    return imported;
  }
  function loadSelectedBoardGroups({append=false,groupIds=selectedTaskAccountGroups().map(input=>input.value)}={}) {
    return workbenchRules.loadWorkspaceGroups(groupIds,append,true);
  }
  function boardTaskMembers(task) { return task?.tasks ?? (task ? [task] : []); }
  function publishBoardTask(task) {
    const previous = boardTaskSnapshot;
    boardTaskSnapshot = task;
    try { exports.board_apply_task_snapshot(); }
    finally { boardTaskSnapshot = previous; }
  }
  function updateBoardControls() {
    workbenchRules.accountGrid.controls(busy);
    syncBackpackCleanControls();
    syncAccountWorkspaceView();
  }
  function syncBoardTemplateChoices() {
    const select = get('test-bag-start-template');
    if (!select) return;
    workbenchRules.boardTemplates(select,availableTemplates);
    updateBoardTemplateControls();
  }
  function updateBoardTemplateControls() {
    const select = get('test-bag-start-template');
    if (!select) return;
    workbenchRules.boardTemplateControls(select.value);
    updateTaskAccountControls();
  }
  async function showBoardContextMenu(event,context) {
    event.preventDefault();
    event.stopPropagation();
    const items = workbenchRules.accountGrid.menu(context.contextType === 'group');
    try {
      const reply = unwrap(await window.mygo.call('Workspace.ShowContextMenu',items));
      if (reply?.action) void workbenchRules.accountGrid.menuAction(context,reply.action);
    } catch { /* Dismissed native menus leave the selection as it was. */ }
  }
  function renderBoardCatalog(catalog) {
    const previous = accountGroups, previousText = active;
    accountGroups = {incoming:catalog,loaded:[],rows:[]};
    try { exports.project_account_catalog(busy); }
    finally { accountGroups = previous; active = previousText; }
  }
  function startBoardTasks(checked) {
    const accounts = workbenchRules.accountGrid.prepareStart(checked);
    if (!accounts) return;
    const session = exports.settings_session();
    const current = () => !!exports.settings_session_current(session,authenticated);
    return run(get('start-live-lottery'),null,async () => {
      const frame = {checked,accounts,current};
      try {
        const receipt = await window.mygo.call('Workspace.LotteryCollectionStatus');
        if (!current()) return;
        const collection = unwrap(receipt);
        const status = typeof collection?.status === 'string' ? collection.status : '';
        const collecting = withGridAction(frame,() =>
          withString(status,() => exports.grid_plan_task_start(status.length)));
        const accepted = frame.confirmation ? await frame.confirmation : true;
        if (!current()) return;
        withGridAction(frame,() => exports.grid_dispatch_task_start(collecting,accepted));
        await frame.pending;
      } catch (error) {
        if (current()) throw error;
      }
    });
  }
  async function dispatchBoardTaskStart(frame,collecting) {
    const {accounts,current} = frame;
    if (collecting) {
      const result = await invoke('liveCollectionScope',{accounts,taskType:'bound'},current);
      if (!current()) return;
      const reply = await window.mygo.call('Workspace.SetLotteryCollectionScope',result.scope);
      if (!current()) return;
      unwrap(reply);
    }
    frame.reply = collecting
      ? await window.mygo.call('Workspace.StartBoundLiveTasks',accounts)
      : await window.mygo.call('Workspace.StartLiveTasksUsingGroupCollection',accounts,'bound',availableCollectionCookies());
    if (current()) withGridAction(frame,exports.grid_task_start_finished);
  }
  function withBoardPreference(value,operation) {
    const previous = boardPreferenceValue;
    boardPreferenceValue = value;
    try { return operation(); }
    finally { boardPreferenceValue = previous; }
  }
  function applyBoardConcurrency(request,value) {
    withBoardPreference(value,() => exports.board_concurrency_received(
      request,authenticated,typeof value === 'number' ? value : NaN,value !== undefined));
  }
  async function readBoardConcurrency(request) {
    try {
      const reply = await window.mygo.call('Workspace.LiveTaskConcurrency');
      if (exports.board_concurrency_current(request,authenticated)) applyBoardConcurrency(request,unwrap(reply));
    } catch (error) {
      withBoardPreference(error?.message,() =>
        exports.board_concurrency_read_error(request,authenticated,!!error?.message));
    } finally {
      exports.board_concurrency_finished(request);
    }
  }
  async function saveBoardConcurrency(value) {
    try {
      await run(get('save-board-task-concurrency'),null,async () => {
        const request = exports.board_concurrency_save_begin();
        try {
          const reply = await window.mygo.call('Workspace.SetLiveTaskConcurrency',value);
          if (exports.board_concurrency_current(request,authenticated)) applyBoardConcurrency(request,unwrap(reply));
        } catch (error) {
          if (exports.board_concurrency_current(request,authenticated)) throw error;
        } finally {
          exports.board_concurrency_finished(request);
        }
      });
    } finally {
      exports.board_concurrency_update_controls();
    }
  }
  async function setBoardPin(saving,requested) {
    try {
      const reply = saving ? await window.mygo.call('Workspace.SetWindowAlwaysOnTop',requested)
        : await window.mygo.call('Workspace.WindowAlwaysOnTop');
      exports.board_pin_received(unwrap(reply) === true,false,requested,saving,false);
    } catch (error) {
      withBoardPreference(error?.message,() =>
        exports.board_pin_received(false,true,requested,saving,!!error?.message));
    }
  }
  function withCollectionReply(frame,operation) {
    const previous = collectionReply;
    collectionReply = frame;
    try { return operation(); }
    finally { collectionReply = previous; }
  }
  function managerKey(key) {
    // Preserve the storage key's original JavaScript equality, including missing and numeric keys.
    const known = managerKeys.get(key);
    if (known !== undefined) return known;
    const id = managerKeys.size;
    managerKeys.set(key,id);
    return id;
  }
  function withManagerPanel(panel,operation) {
    const previous = managerPanel;
    managerPanel = panel;
    try { return operation(); }
    finally { managerPanel = previous; }
  }
  function importIdentity(value) {
    if (typeof value !== 'string' || !value) return 0;
    const {identities} = managerImport;
    if (!identities.has(value)) identities.set(value,identities.size + 1);
    return identities.get(value);
  }
  function withManagerImport(frame,operation) {
    const previous = managerImport, previousText = active;
    managerImport = frame;
    try { return operation(); }
    finally { managerImport = previous; active = previousText; }
  }
  function planManagerImport(kind,existing,incoming,makeKey) {
    const plan = {records:[],received:incoming.length};
    withManagerImport({existing,incoming,makeKey,plan,identities:new Map()},() =>
      exports.manager_plan_import(kind,existing.length,incoming.length));
    return plan;
  }
  function countManagerUsable(rows) {
    const previous = managerRows;
    managerRows = rows;
    try { return exports.manager_usable_count(rows.length); }
    finally { managerRows = previous; }
  }
  function describeManagerImport(reply,plan,commit,rows) {
    const frame = {reply};
    withManagerImport(frame,() => exports.manager_describe_import(plan.received,commit.records.length,
      countManagerUsable(rows),countManagerUsable(commit.records),plan.duplicates + commit.duplicates));
    return frame.result;
  }
  function withManagerImportFlow(frame,operation) {
    const previous = managerImportFlow;
    managerImportFlow = frame;
    try { return operation(); }
    finally { managerImportFlow = previous; }
  }
  async function sendManagerImport(frame,stage,method) {
    let failed = false;
    try {
      const args = stage === 0 ? [frame.groups] : stage === 1 ? [frame.plan.records.map(row => row.ck)] : [];
      frame.reply = await window.mygo.call(method,...args);
    } catch (error) { frame.error = error; failed = true; }
    return withManagerImportFlow(frame,() => {
      frame.next = undefined;
      exports.manager_receive_import(stage,frame.session,failed,frame.scheduled);
      return frame.next;
    });
  }
  async function importManagerGroups(hooks,groups,picker=false) {
    const count = Array.isArray(groups) ? groups.length : 0;
    const frame = {hooks,groups:picker ? [] : groups,picks:groups,session:exports.settings_session()};
    try {
      try {
        await withManagerImportFlow(frame,() => {
          exports.manager_start_group_import(frame.session,count,picker);
          return frame.next;
        });
      } finally {
        withManagerImportFlow(frame,() => exports.manager_finish_group_import(frame.session,!!frame.started));
      }
      if (picker && frame.result) withManagerImportFlow(frame,() =>
        exports.manager_report_picker_import(frame.session,false,false,frame.result.usable !== 0));
      return frame.result;
    } catch (error) {
      if (!picker) throw error;
      frame.result = undefined;
      frame.error = error;
      withManagerImportFlow(frame,() => exports.manager_report_picker_import(frame.session,true,!!error?.message,false));
    }
  }
  async function restoreManagerImports(hooks,scheduled) {
    const frame = {hooks,scheduled,session:exports.settings_session(),result:0};
    try {
      await withManagerImportFlow(frame,() => {
        exports.manager_start_restore_import(frame.session);
        return frame.next;
      });
      return frame.result;
    } catch { return 0; }
  }
  function withManagerReview(frame,operation) {
    const previous = managerReview;
    managerReview = frame;
    try { return operation(); }
    finally { managerReview = previous; }
  }
  function applyManagerReview(entries,statuses) {
    const valid = Array.isArray(statuses);
    const frame = {entries,statuses};
    const accepted = withManagerReview(frame,() =>
      exports.manager_review_apply(entries.length,valid ? statuses.length : 0,valid));
    if (!accepted) throw frame.error;
  }
  function invalidateManagerReview(entries) {
    withManagerReview({entries},() => exports.manager_review_mark_invalid(entries.length));
  }
  async function runManagerReview(frame,manual,request,method) {
    const withReview = operation => withManagerPanel(frame.panel,() => withManagerReview(frame,operation));
    try {
      withReview(() => exports.manager_prepare_review(manual));
      let failed = false;
      try { frame.reply = await window.mygo.call(method,frame.entries.map(entry => entry.ck)); }
      catch (error) { frame.error = error; failed = true; }
      withReview(() => exports.manager_receive_review(manual,request,failed));
    } catch (error) {
      frame.error = error;
      withReview(() => exports.manager_abort_review(manual,request));
    } finally {
      withReview(() => exports.manager_cleanup_review(manual,request,
        manual && !!get('ck-manual-value')?.value.trim()));
    }
  }
  function withManagerNotice(value,operation) {
    const previous = managerNotice;
    managerNotice = value;
    try { return operation(); }
    finally { managerNotice = previous; }
  }
  async function loadManagerGroups(publish) {
    const request = exports.manager_catalog_begin();
    const current = () => !!exports.manager_catalog_current(request,authenticated);
    try {
      let groups;
      try {
        const reply = await window.mygo.call('Workspace.SyncBrowserCatalog');
        if (!current()) return;
        groups = unwrap(reply)?.groups;
      } catch { /* Read the local catalog when the browser is unavailable. */ }
      if (!current()) return;
      if (!Array.isArray(groups)) groups = await invoke('listBrowserGroups',undefined,current);
      if (current()) publish(Array.isArray(groups) ? groups : []);
    } catch (error) {
      withManagerNotice(error?.message,() =>
        exports.manager_catalog_failed(request,authenticated,!!error?.message));
    }
  }
  function filterManagerRecords(rows,key,selected,commit=false) {
    const previousRows = managerRows, previousRemoval = managerRemoval;
    const frame = {key,rows:[]};
    managerRows = rows;
    managerRemoval = frame;
    try {
      const target = selected ? 0 : managerKey(key);
      if (commit) exports.manager_delete_records(rows.length,selected,target);
      else return exports.manager_remove_records(rows.length,selected,target) ? frame.rows : undefined;
    } finally {
      managerRows = previousRows;
      managerRemoval = previousRemoval;
    }
  }
  function createManagerPage() {
    let records = [], groups = [], picker;
    const view = workbenchRules.collectionManager;
    const makeKey = () => globalThis.crypto?.randomUUID?.() ?? `ck-${Date.now()}-${Math.random().toString(16).slice(2)}`;
    const sync = () => exports.manager_sync_cookie_list(authenticated);
    const refresh = () => {
      if (typeof window.loadBoardCollectionSnapshot === 'function') void window.loadBoardCollectionSnapshot();
    };
    function write(rows) {
      localStorage.setItem('cookieList',JSON.stringify(rows));
      records = rows;
      sync();
    }
    const syncImportButton = () => {
      if (picker) exports.manager_import_button(picker.getSelected().size !== 0);
    };
    function syncLoading(loading) {
      picker?.setDisabled(loading);
      syncImportButton();
    }
    async function copyRecord(row) {
      try { await navigator.clipboard.writeText(row.ck); exports.manager_copy_result(true); }
      catch { exports.manager_copy_result(false); }
    }
    function renderRecords() {
      view.drawRecords(records,copyRecord,row => withManagerPanel(page,() =>
        filterManagerRecords(records,row.key,false,true)),() => view.summary(records));
    }
    function renderGroups() {
      if (!picker) return;
      const previous = managerGroupProjection;
      const frame = {groups,options:[]};
      managerGroupProjection = frame;
      try { exports.manager_project_groups(groups.length); }
      finally { managerGroupProjection = previous; }
      picker.setOptions(frame.options);
      syncImportButton();
    }
    const page = {
      records: () => records,
      write,
      reloadRecords() { records = collectionCookieList(); },
      isPickerOpen() { return picker?.isOpen(); },
      setPickerOpen(open) { picker?.setOpen(open); },
      renderRecords,
      render() { renderRecords(); renderGroups(); },
      loadGroups() { return loadManagerGroups(next => { groups = next; renderGroups(); }); },
      publish() { sync(); refresh(); },
      refresh,
      clearAccount() {
        records = [];
        groups = [];
        picker?.setDisabled(false);
        renderGroups();
        if (get('ck-list')) renderRecords();
      },
      submitReview(manual) {
        const plan = manual ? view.prepareManual(records,get('ck-manual-value').value,makeKey)
          : {records,distinct:records.length};
        return view.submitReview(page,reviewHooks,manual,plan.distinct,plan.records);
      },
      importSelection() { return importManagerGroups(importHooks,[...picker.getSelected()],true); },
      mountPicker() {
        picker = ZUI.MultiSelect({
          id:'ck-group-select',selectId:'ck-browser-groups',placeholder:'选择一个或多个分组',emptyText:'暂无分组',
          onChange:syncImportButton,onTrigger:open => withManagerPanel(page,() => exports.manager_toggle_picker(open)),
        });
        get('import-ck').before(picker.root);
      },
      register() {
        window.openCkManagerModal = () => withManagerPanel(page,exports.manager_open_panel);
        window.importCollectionCookiesFromGroups = groupIDs => importManagerGroups(importHooks,groupIDs);
        window.syncAutoImportedCollectionCookies = () => restoreManagerImports(importHooks,true);
        ZApp.registerReset(() => withManagerPanel(page,exports.manager_reset_account));
      },
    };
    const reviewHooks = {
      records:page.records,write,render:renderRecords,
      loading(loading) { syncLoading(loading); view.summary(records); },
    };
    const importHooks = {
      records:page.records,reload:page.reloadRecords,write,render:renderRecords,
      loading:syncLoading,makeKey,sync,refresh,closePicker:() => picker.setOpen(false),
    };
    return page;
  }
  async function refreshCollection(operation=0,...values) {
    const request = exports.collection_begin_request(operation);
    try {
      const value = unwrap(await window.mygo.call(collectionMethods[operation],...values));
      withCollectionReply({value},() => exports.collection_request_resolved(request,authenticated,operation));
    } catch (error) {
      withCollectionReply({error},() => exports.collection_request_failed(request,authenticated));
    }
  }
  async function loadBoardCollectionSnapshot() {
    try {
      const value = unwrap(await window.mygo.call(collectionMethods[0]));
      withCollectionReply({value},() => exports.collection_apply_snapshot(authenticated));
    } catch { /* Keep the last confirmed toolbar state while the local service recovers. */ }
  }
  async function stopTasksAndCollectionAfterCancelledStart() {
    const session = exports.settings_session();
    const current = () => !!exports.settings_session_current(session,authenticated);
    try {
      const reply = await window.mygo.call('Workspace.StopAllLiveLotteryTasks');
      if (current()) unwrap(reply);
    }
    catch { /* best-effort cleanup */ }
    if (!current()) return;
    try {
      const reply = await window.mygo.call(collectionMethods[2]);
      if (current()) unwrap(reply);
    }
    catch { /* best-effort cleanup */ }
    if (current()) await loadBoardCollectionSnapshot();
  }
  function withCollectionConfirmation(frame,operation) {
    const previous = collectionConfirm;
    collectionConfirm = frame;
    try { return operation(); }
    finally { collectionConfirm = previous; }
  }
  async function chooseCollectionConfirmation(frame,accepted) {
    const {id,mounted,resolve,reject,onConfirm} = frame;
    const decision = withCollectionConfirmation(frame,() => exports.collection_confirm_choice(id,accepted,mounted));
    if (decision < 0) return;
    if (decision === 0) { resolve(false); return; }
    try {
      await onConfirm();
      withCollectionConfirmation(frame,() => exports.collection_confirm_finished(id,mounted));
      resolve(true);
    } catch (error) {
      withCollectionConfirmation(frame,() => exports.collection_confirm_finished(id,mounted));
      reject(error);
    }
  }
  function confirmStartWithAccountCookies(message,onConfirm) {
    return new Promise((resolve,reject) => {
      const modal = get('ck-start-confirm-modal');
      const messageEl = get('ck-start-confirm-message');
      const ok = get('ck-start-confirm-ok'), cancel = get('ck-start-confirm-cancel');
      const mounted = !!(modal && messageEl && ok && cancel);
      const frame = {resolve,reject,onConfirm,message,modal,messageEl,ok,cancel,mounted};
      frame.id = withCollectionConfirmation(frame,() => exports.collection_confirm_open(mounted));
      if (mounted) {
        frame.onOk = () => void chooseCollectionConfirmation(frame,true);
        frame.onCancel = () => void chooseCollectionConfirmation(frame,false);
        ok.addEventListener('click',frame.onOk);
        cancel.addEventListener('click',frame.onCancel);
      } else {
        void frame.prompt.then(result => chooseCollectionConfirmation(frame,!!result),error => {
          exports.collection_confirm_finished(frame.id,false);
          reject(error);
        });
      }
    });
  }
  function removeGridWindows(button,windows) {
    if (!exports.grid_remove_allowed(busy,windows.length)) return;
    return run(button,null,async () => {
      const {cleanupFailed} = unwrap(await window.mygo.call('Workspace.RemoveTaskWindows',windows));
      const received = withGridAction({windows},() =>
        exports.grid_remove_received(authenticated,windows.length,!!cleanupFailed));
      if (received) await refreshLiveLotteryTask();
    });
  }
  function stopGridWindows(checked) {
    const frame = {checked};
    withGridAction(frame,() => exports.grid_stop_selection(checked.length));
    return frame.pending;
  }
  async function refreshBindingScope(frame) {
    try {
      const reply = unwrap(await window.mygo.call('Workspace.LotteryCollectionStatus'));
      const state = typeof reply?.status === 'string' ? reply.status : '';
      frame.scopeAccounts = [];
      const hasScope = withGridBinding(frame,() => withString(state,() =>
        exports.grid_binding_collect_scope(state.length,frame.windowIds.length,frame.templateId)));
      if (hasScope) {
        const {scope} = await invoke('liveCollectionScope',{accounts:frame.scopeAccounts,taskType:'bound'});
        if (scope) unwrap(await window.mygo.call('Workspace.SetLotteryCollectionScope',scope));
      }
    } catch { /* Updating the collection is best effort after a successful assignment. */ }
  }
  function assignGridTemplate(button,rawTemplate,win) {
    const templateId = Number(rawTemplate);
    const frame = {button,win,templateId};
    const windowRow = !!win;
    const ready = withGridBinding(frame,() =>
      exports.grid_binding_begin(windowRow,templateId,availableTemplates.length));
    if (!ready) return;
    const {windowIds} = frame, count = windowIds.length;
    return run(button,null,async () => {
      await invoke('bindWindowTaskTemplate',{windowIds,templateId});
      withGridBinding(frame,() =>
        exports.grid_binding_applied(windowRow,templateId,count,availableTemplates.length));
      const sync = frame.sync ? await frame.sync : {};
      const updated = sync?.result?.updated?.length ?? 0;
      const queued = sync?.result?.queued?.length ?? 0;
      if (exports.grid_binding_needs_scope(windowRow,updated,queued)) await refreshBindingScope(frame);
      withGridBinding(frame,() => exports.grid_binding_refresh_view(windowRow));
      if (frame.refresh) await frame.refresh;
      withGridBinding(frame,() => exports.grid_binding_finished(windowRow,count,updated));
    });
  }
  function withInventoryQuery(frame, run) {
    const previous = inventoryQuery;
    inventoryQuery = frame;
    try { return run(); }
    finally { inventoryQuery = previous; }
  }
  function withClearResult(frame,operation) {
    const previous = clearResult, previousText = active;
    clearResult = frame;
    try { return operation(); }
    finally { clearResult = previous; active = previousText; }
  }
  function withBackpackAction(frame, operation) {
    const previous = backpackAction;
    backpackAction = frame;
    try { return operation(); }
    finally { backpackAction = previous; }
  }
  async function runBackpackAction(button, operation) {
    const frame = {button};
    const view = withBackpackAction(frame,exports.backpack_view_begin_action);
    if (!view) return;
    try {
      await operation(view);
    } catch (error) {
      frame.error = error;
      withBackpackAction(frame,() => exports.backpack_view_action_failed(view,authenticated));
    } finally {
      exports.backpack_view_finish_action(view);
    }
  }
  function backpackClearArgs(concurrency) {
    return [
      get('backpack-room-probe-url').value,
      backpackGiftFilterNames(),
      get('backpack-room-probe-close').checked,
      concurrency,
    ];
  }
  async function startBackpackClear(accounts,roomUrl,giftNames,closeAfterRun,concurrency) {
    const previous = clearBatch, previousRoom = backpackRoom, raw = String(roomUrl || '');
    const frame = {accounts,names:giftNames,closeAfterRun,runnable:[]};
    clearBatch = frame;
    try {
      withString(raw,() => exports.backpack_clear_start(raw.length,accounts.length,!!giftNames.length,concurrency));
    } finally { clearBatch = previous; backpackRoom = previousRoom; }
    await frame.pending;
  }
  async function runClearWorkers(job,batch,workers) {
    async function worker() {
      const frame = {job};
      while (withClearResult(frame,() => exports.backpack_clear_dispatch(batch))) {
        let failed = false;
        try { frame.reply = await frame.pending; }
        catch (error) { frame.message = error?.message; failed = true; }
        const delay = withClearResult(frame,() => exports.backpack_clear_receive(batch,failed));
        if (delay) await new Promise(resolve => setTimeout(resolve,delay));
      }
    }
    try {
      await Promise.all(Array.from({length:workers},worker));
      withString('',() => exports.backpack_clear_complete(batch));
    } finally { exports.backpack_clear_release(batch); }
  }
  function backpackGiftCard(name,imageUrl,labels,title=name) {
    const card = get('backpack-gift-view').content.firstElementChild.cloneNode(true);
    card.firstElementChild.prepend(backpackRun.giftIcon(imageUrl,name));
    card.querySelector('.backpack-gift-card__title strong').textContent = title;
    card.querySelector('small').textContent = labels.price;
    card.querySelector('.backpack-gift-card__qty').textContent = labels.quantity;
    return card;
  }
  function backpackWindowRow(template,account) {
    const row = template.cloneNode(true), id = String(account.id);
    backpackRun.fillWindowRow(row,account,backpackInventories.get(id),backpackRun.checked(id),backpackRun.matchesWindow(id));
    const input = row.querySelector('input');
    input.addEventListener('click',event => event.stopPropagation());
    input.addEventListener('change',() => withString(id,() => exports.backpack_view_row_event(id.length,false,input.checked,false)));
    row.querySelector('button').addEventListener('click',() => {
      const currentId = String(account.id);
      withString(currentId,() => exports.backpack_view_row_event(currentId.length,true,false,account.id === null));
    });
    return row;
  }
  async function readBackpack(accounts,preserve=false) {
    const frame = {accounts};
    const id = withInventoryQuery(frame,() => exports.backpack_query_start(accounts.length,preserve));
    try {
      while (frame.pending) {
        const {index,reply} = frame.pending;
        frame.pending = undefined;
        let failed = false;
        try { frame.reply = await reply; }
        catch (error) { frame.error = error?.message; failed = true; }
        withInventoryQuery(frame,() => exports.backpack_query_receive(id,index,failed));
      }
    } finally { exports.backpack_query_release(id); }
  }
  function refreshLive() { return startBoardRead(exports.board_refresh_live); }
  function renderDiagnostics(settings) {
    diagnosticsState = templateObject(settings) ? {...settings} : {};
    exports.diagnostics_render(diagnosticsState.enabled === true);
  }
  async function readPreference(kind) {
    const frame = {}, previous = preferenceRead;
    preferenceRead = frame;
    try { exports.settings_read_preference(kind,authenticated); }
    finally { preferenceRead = previous; }
    await frame.pending;
  }
  function loadUnbindRules() { return readPreference(2); }
  async function submitUnbind(command,submit) {
    const password = get('account-unbind-password').value;
    const session = exports.settings_session();
    const current = () => !!exports.settings_session_current(session,authenticated);
    const previous = unbindDialog;
    let dialog;
    try {
      unbindDialog = undefined;
      exports.settings_prepare_unbind(password.length);
      dialog = unbindDialog;
    } finally { unbindDialog = previous; }
    if (!dialog) return;
    const confirmed = await dialog;
    if (!exports.settings_accept_unbind(session,authenticated,!!confirmed)) return;
    void run(submit,null,async () => {
      try {
        await invoke(command,{password,ruleVersion:workbenchRules.settings.unbindVersion()},current);
      } catch (error) {
        if (!exports.settings_unbind_is_conflict(typeof error?.code === 'number' ? error.code : NaN)) throw error;
        await loadUnbindRules();
        exports.settings_unbind_rules_reloaded(session,authenticated);
        return;
      }
      exports.settings_account_saved(2,current(),false);
    });
  }
  async function submitSettingsRequest(index,command) {
    const previous = settingsPayload, previousError = accountError;
    let payload;
    try {
      settingsPayload = {};
      accountError = '';
      exports.settings_prepare_payload(index);
      if (accountError) throw new Error(accountError);
      payload = settingsPayload;
    } finally {
      settingsPayload = previous;
      accountError = previousError;
    }
    const current = workbenchRules.settings.guard();
    const saved = await invoke(command,payload,current);
    const previousSaved = settingsFormResult, previousExpiry = savedAccountExpiry;
    settingsFormResult = saved;
    savedAccountExpiry = saved?.expireTime;
    try { exports.settings_submission_received(index,current(),!!savedAccountExpiry); }
    finally { settingsFormResult = previousSaved; savedAccountExpiry = previousExpiry; }
  }
  function withHistoryImages(frame,callback) {
    const previous = historyImages, previousText = active;
    historyImages = frame;
    try { return callback(); }
    finally { historyImages = previous; active = previousText; }
  }
  function withHistoryLoad(frame,callback) {
    const previous = historyLoad, previousQuery = queryResult;
    historyLoad = frame;
    try { return callback(); }
    finally { historyLoad = previous; queryResult = previousQuery; }
  }
  function withAuthForm(frame,callback) {
    const previous = submittedAuth, previousText = active;
    submittedAuth = frame;
    try { return callback(); }
    finally { submittedAuth = previous; active = previousText; }
  }
  function prepareAuth(reset) {
    const frame = {};
    withAuthForm(frame,() => exports.auth_prepare_submission(reset));
    return frame.confirmation;
  }
  function withTemplateWrite(frame,callback,...args) {
    const previous = templateWrite;
    templateWrite = frame;
    try { return callback(...args); }
    finally { templateWrite = previous; }
  }
  function withTemplateSync(frame,operation) {
    const previous = templateSync;
    templateSync = frame;
    try { return operation(); }
    finally { templateSync = previous; }
  }
  async function syncRunningTemplate(saved,current) {
    const frame = {saved,current};
    withTemplateSync(frame,() => exports.template_sync_begin(!current || current()));
    return frame.pending ?? {};
  }
  async function sendTemplateSync(frame,method) {
    const {saved,current} = frame;
    try {
      frame.result = await invoke(method,{templateId:saved.id,boundTemplateRevision:saved.revision},current);
      return withTemplateSync(frame,() => exports.template_sync_received(!current || current())) ? {result:frame.result} : {};
    } catch (error) { return {error:error?.message}; }
  }
  function sendTemplateFeedback(frame,action,report) {
    const {syncResult} = frame;
    const updated = syncResult?.result?.updated?.length ?? 0;
    const previous = mutationDetail;
    mutationDetail = syncResult?.error || updated;
    try { withTemplateWrite(frame,report,action,frame.current(),!!syncResult?.error,Number(updated)); }
    finally { mutationDetail = previous; }
  }
  async function syncWrittenTemplate(frame,action) {
    frame.syncResult = await syncTemplateWithRunning(frame.confirmed,frame.current);
    sendTemplateFeedback(frame,action,exports.template_write_synced);
    await frame.reload;
  }
  async function reloadWrittenTemplate(frame,action) {
    await refreshTemplatesWithCache();
    sendTemplateFeedback(frame,action,exports.template_write_report);
  }
  function withTemplateRead(frame,operation) {
    const previous = templateRead;
    templateRead = frame;
    try { return operation(); }
    finally { templateRead = previous; }
  }
  async function loadTemplateList() {
    const frame = {key:templateCacheKey};
    withTemplateRead(frame,exports.template_start_read);
    return frame.pending;
  }
  async function sendTemplateRead(frame,id,method) {
    const sameKey = () => templateCacheKey === frame.key;
    const current = () => !!exports.template_read_current(id,authenticated,sameKey());
    try {
      frame.rows = await invoke(method,{},current);
      if (withTemplateRead(frame,() => exports.template_read_received(id,authenticated,sameKey()))) return true;
    } catch (error) {
      const outcome = exports.template_read_failure(id,authenticated,sameKey(),error?.code === 401,availableTemplates.length);
      if (outcome === 2) throw error;
      if (outcome === 1) return false;
    }
  }
  function withTemplateMutation(frame,callback) {
    const previous = templateMutation;
    templateMutation = frame;
    try { return callback(); }
    finally { templateMutation = previous; }
  }
  function withScheduleAction(action,callback) {
    const previous = scheduleAction;
    scheduleAction = action;
    try { return callback(); }
    finally { scheduleAction = previous; }
  }
  function withScheduleReply(reply,apply) {
    const previous = scheduleReply, previousText = active;
    scheduleReply = reply;
    try { return apply(); }
    finally { scheduleReply = previous; active = previousText; }
  }
  function schedulePollActive() {
    const board = get('task-board');
    return authenticated && !!board && !board.hidden;
  }
  async function sendScheduleSave({draft,plan},id,method) {
    const current = () => !!exports.schedule_save_current(id,authenticated);
    try {
      const rows = await invoke(method,draft,current);
      withScheduleReply({rows,plan,draft},() =>
        exports.schedule_saved_rows(id,authenticated,!!plan,Array.isArray(rows) ? rows.length : 0));
    } catch (error) {
      withScheduleReply({error},() => exports.schedule_save_failed(id,authenticated,!!error?.message));
    } finally { exports.schedule_save_finish(id); }
  }
  exports.unbind_rules(true,false);
  const viewKeys = new Map(), viewValues = [], viewHandlers = [];
  const negativeZeroView = Symbol();
  function viewToken(view,exact=false) {
    const key = exact && Object.is(view,-0) ? negativeZeroView : view;
    if (!viewKeys.has(key)) {
      viewKeys.set(key,viewValues.length);
      viewValues.push(key === 0 ? 0 : view);
    }
    return viewKeys.get(key);
  }
  function navigate(view, fromTab = false) {
    const previous = navigation;
    const isString = typeof view === 'string';
    navigation = {view,nodes:null};
    try { withString(isString ? view : '', () => exports.shell_navigate(isString ? view.length : 0,isString,fromTab,busy)); }
    finally { navigation = previous; }
  }
  function withArrangement(frame,operation,...args) {
    const previous = arrangementRequest, previousText = active;
    arrangementRequest = frame;
    try { return operation(...args); }
    finally { arrangementRequest = previous; active = previousText; }
  }
  const arrangement = {
    mount: exports.arrangement_mount,
    async sync() {
      const frame = {};
      withArrangement(frame,exports.arrangement_sync);
      await frame.pending;
    },
  };
  return {
    mountUi,
    populate(node,props,...children) {
      const entries = props && typeof props === 'object' ? Object.entries(props) : [];
      const previous = domPopulation, previousText = active;
      domPopulation = {node,entries,children};
      try {
        exports.dom_populate(entries.length);
        return node;
      } finally { domPopulation = previous; active = previousText; }
    },
    checkbox({id,label,checked=false,disabled=false,name,value,className='',dataset={},onChange}={}) {
      const previous = domCheckbox, previousText = active;
      const frame = {label,className,input:{id,name,value,checked,disabled,dataset,
        on:onChange ? {change:onChange} : undefined}};
      domCheckbox = frame;
      try {
        exports.dom_checkbox(typeof label === 'string');
        return frame.row;
      } finally { domCheckbox = previous; active = previousText; }
    },
    workspaceWindows() {
      const previous = boardGroupProjection, previousText = active;
      boardGroupProjection = {rows:[]};
      try {
        exports.workspace_loaded_windows(taskAccountCatalog.length,loadedTaskAccountGroupIds.length);
        return boardGroupProjection.rows;
      } finally { boardGroupProjection = previous; active = previousText; }
    },
    loadWorkspaceGroups(groupIds,append,apply=false) {
      const selected = groupIds.map(String);
      const previous = boardGroupProjection, previousText = active;
      boardGroupProjection = {selected,rows:[],identities:append ? new Map() : undefined};
      try {
        const project = apply ? exports.workspace_apply_groups : exports.workspace_load_groups;
        return !!project(taskAccountCatalog.length,selected.length,loadedTaskAccountGroupIds.length,append);
      }
      finally { boardGroupProjection = previous; active = previousText; }
    },
    invokeRequest(action,payload,isCurrent) {
      const frame = {action,payload,isCurrent};
      withWorkspaceRequest(frame,exports.request_start);
      return frame.pending;
    },
    unwrapReply(result) {
      const code = result.code;
      const previous = currentReply, frame = {result};
      currentReply = frame;
      try { exports.response_decode(typeof code === 'number' ? code : NaN,authenticated); }
      finally { currentReply = previous; }
      if (frame.error) throw frame.error;
      return result.data;
    },
    async runOperation(button,status,operation,owns) {
      const context = {button,status};
      function apply(callback,...args) {
        const previous = currentOperation;
        currentOperation = context;
        try { return callback(...args); }
        finally { currentOperation = previous; }
      }
      const id = exports.operation_begin(busy);
      if (!id) return;
      try {
        apply(exports.operation_start_feedback,!!status);
        await operation();
      }
      catch (error) {
        context.error = error;
        const current = !owns || owns();
        apply(exports.operation_failure,id,current,current && !!error?.message);
      } finally {
        exports.operation_finish(id,!owns || owns());
      }
    },
    createMultiSelect(view) {
      const id = exports.multiselect_create();
      const control = {...view,selected};
      function inPicker(event,operation) {
        const previous = pickerControl, previousClick = pickerClick;
        pickerControl = control;
        pickerClick = event;
        try { return operation(); }
        finally { pickerControl = previous; pickerClick = previousClick; }
      }
      function selected() {
        const previous = pickerSnapshot;
        pickerSnapshot = new Set();
        try { exports.multiselect_values(id); return pickerSnapshot; }
        finally { pickerSnapshot = previous; }
      }
      return {
        bind() {
          const previous = pickerBinding;
          pickerBinding = {control,inPicker};
          try { exports.multiselect_bind(id,typeof control.onTrigger === 'function'); }
          finally { pickerBinding = previous; }
        },
        render(options,view) {
          const previous = pickerDrawing, previousOptions = pickerOptions, previousText = active;
          pickerOptions = options;
          pickerDrawing = view;
          try { exports.multiselect_render(id,options.length); }
          finally { pickerDrawing = previous; pickerOptions = previousOptions; active = previousText; }
        },
        open: value => inPicker(null,() => exports.multiselect_open(id,!!value)),
        isOpen: () => Boolean(exports.multiselect_is_open(id)),
        disable: value => inPicker(null,() => exports.multiselect_disable(id,!!value)),
        replace(values,retain=false) {
          const previous = pickerValues, previousOptions = pickerOptions, previousText = active;
          pickerOptions = retain ? values : undefined;
          pickerValues = values;
          try { exports.multiselect_replace(id,values.length,retain); }
          finally { pickerValues = previous; pickerOptions = previousOptions; active = previousText; }
        },
        select(event,value,remove,disabled) {
          inPicker(event,() => withString(value,() =>
            exports.multiselect_selection_click(id,value.length,remove,!!disabled)));
        },
        selected,
      };
    },
    statusBadge({id,text:label,tone,className = ''} = {}) {
      const node = document.getElementById('status-badge-view').content.firstElementChild.cloneNode(true);
      const value = typeof tone === 'string' ? tone : '';
      if (id != null) node.id = id;
      const previous = badge;
      badge = {node,className};
      try { withString(value,() => exports.ui_status_badge(value.length)); }
      finally { badge = previous; }
      if (label != null) node.textContent = String(label);
      return node;
    },
    confirm({title, content, okText, cancelText, danger} = {}) {
      return new Promise(resolve => {
        const sheet = document.getElementById('confirmation-view').content.firstElementChild.cloneNode(true);
        const [header,body,footer] = sheet.firstElementChild.children;
        const heading = header.firstElementChild, [cancel,ok] = footer.children;
        heading.id = `zui-confirm-title-${Date.now()}-${Math.random().toString(36).slice(2,6)}`;
        sheet.setAttribute('aria-labelledby',heading.id);
        const controller = new AbortController();
        const previous = confirmation;
        let id;
        function bind(source,selector,keyboard) {
          const target = keyboard ? document : selector ? sheet.querySelector(selector) : sheet;
          target.addEventListener(keyboard ? 'keydown' : 'click', event => {
            const matches = keyboard ? event.key === 'Escape' : event.target === sheet;
            const result = exports.confirm_result(id,source,matches);
            if (result < 0) return;
            if (keyboard) { event.preventDefault(); event.stopPropagation(); }
            controller.abort();
            sheet.remove();
            resolve(Boolean(result));
          }, {capture:keyboard,signal:controller.signal});
        }
        confirmation = {heading,title,body,content,cancel,cancelText,ok,okText,bind};
        try { id = exports.confirm_open(title !== undefined,!!content,typeof content === 'string',
          cancelText !== undefined,okText !== undefined,!!danger); }
        catch (error) { controller.abort(); throw error; }
        finally { confirmation = previous; }
        document.body.append(sheet);
        ok.focus();
      });
    },
    mountSplitters() { withString('',exports.mount_splitters); },
    arrangement,
    boardTemplateControls(value) { exports.board_template_controls(value.length); },
    boardTemplates(select, rows, win) {
      const value = win ? String(win.templateId || '') : select.value;
      const options = document.createDocumentFragment();
      const previous = picker;
      picker = {select,rows,win,value,options};
      try {
        exports.board_template_options(rows.length, !!win, !!(win?.templateId && win.templateName));
      } finally {
        picker = previous;
      }
    },
    accountGrid: {
      assignWindowTemplate(select,win) { return assignGridTemplate(select,select.value,win); },
      assignSelectedTemplate(button) { return assignGridTemplate(button,get('test-bag-start-template').value); },
      editSelectedTemplate() {
        const id = Number(get('test-bag-start-template').value);
        exports.grid_binding_edit(busy,id,availableTemplates.length);
      },
      removeSelected(button) { return removeGridWindows(button,selectedTaskAccounts().map(input=>Number(input.value))); },
      stopSelected() { return stopGridWindows(selectedTaskAccounts()); },
      prepareStart(checked) {
        const frame = {checked,accounts:[]};
        if (withGridAction(frame,() => exports.grid_prepare_task_start(checked.length))) return frame.accounts;
      },
      startSelected(checked) { return startBoardTasks(checked); },
      redraw() {
        resolveTaskWindowTemplates();
        const container = get('account-grid-rows');
        const checked = selectedTaskAccounts();
        const members = liveLotteryMembers(liveLotteryTask);
        const windows = loadedTaskAccountWindows();
        const prototype = get('account-grid-row-view').content.firstElementChild;
        const previous = gridView, previousText = active;
        gridView = {container,prototype,checked,members,windows,rows:[]};
        try { exports.grid_redraw(windows.length,members.length,checked.length,busy); }
        finally { gridView = previous; active = previousText; }
      },
      selectionChanged(event,group) {
        const previous = gridChangeTarget;
        gridChangeTarget = event.target;
        const name = typeof event.target.name === 'string' ? event.target.name : '';
        try { withString(name,() => exports.grid_selection_changed(name.length,!!event.target.checked,!!group)); }
        finally { gridChangeTarget = previous; }
      },
      menu(group) {
        const previous = gridMenu;
        gridMenu = [];
        try { exports.grid_menu(group); return gridMenu; }
        finally { gridMenu = previous; }
      },
      menuAction(context,action) {
        const group = context.contextType === 'group';
        const frame = {context,group,windows:[]};
        const value = typeof action === 'string' ? action : '';
        withGridContext(frame,() => withString(value,() =>
          exports.grid_menu_action(group,authenticated,busy,value.length)));
        return frame.pending;
      },
      copyCell(event) {
        const cell = event.target.closest('td');
        const blocked = !cell || cell.classList.contains('col-select') || !!event.target.closest('select,input,button');
        const value = blocked ? '' : cell.textContent;
        withString(value,() => exports.grid_copy_cell(blocked,value.length));
      },
      clickRow(event,row) {
        const interactive = !!event.target.closest('input,select,button,a,label');
        const input = row.querySelector('input[name="task-account-window"]');
        const previous = selectionInputs;
        selectionInputs = [input];
        try { exports.grid_click_row(interactive,!!input && !input.disabled,!!input?.checked); }
        finally { selectionInputs = previous; }
      },
      selectAll(inputs,checked) {
        const previous = selectionInputs;
        selectionInputs = inputs;
        try { exports.grid_select_all(inputs.length,checked); }
        finally { selectionInputs = previous; }
      },
      hasActiveMembers(members) {
        return withLiveMembers({members},() => !!exports.board_has_active_members(members.length));
      },
      activeMembers(members,accounts) {
        const result = [];
        withLiveMembers({members,accounts,result},() =>
          exports.board_collect_active_members(members.length,accounts?.length ?? 0,!!accounts));
        return result;
      },
      sounds(rows, play) {
        const previousRows = audioRows, previousAudio = taskAudio, previousText = active;
        audioRows = rows;
        taskAudio = play;
        try { exports.task_play_sound_events(rows.length); }
        finally { audioRows = previousRows; taskAudio = previousAudio; active = previousText; }
      },
      status(member, stopped, now, win) {
        const status = member?.status ?? '';
        const previousMessage = taskMessage, previousDisplay = taskDisplay, previousWindow = taskWindow;
        taskMessage = member?.message || status;
        taskDisplay = {countdown:undefined};
        taskWindow = win;
        try {
          taskDisplay.active = withString(status, () => Boolean(exports.task_display(status.length,
            !!member, !!member?.message, !!member?.queued, !!stopped, !!member?.progress?.fill,
            Number(member?.endTime), now, !!win)));
          return taskDisplay;
        } finally {
          taskMessage = previousMessage;
          taskDisplay = previousDisplay;
          taskWindow = previousWindow;
        }
      },
      controls: exports.grid_controls,
      begin(ids) {
        exports.grid_begin();
        for(const id of ids) withString(id,()=>exports.grid_mark(id.length));
      },
      identity(row,win,group,index) {
        const previous = gridIdentity, previousText = active;
        gridIdentity = {row,win,group};
        try { exports.grid_identity(index,!!win.seq,Number(win.walletDiamonds || 0),!!win.walletDiamonds); }
        finally { gridIdentity = previous; active = previousText; }
      },
      row(row,id,win,member) {
        gridRow=row; gridWindow=win; gridMember=member;
        try { return withString(id,()=>Boolean(exports.grid_row(id.length,Number(win.walletDiamonds)))); }
        finally { gridRow=gridWindow=gridMember=undefined; }
      },
      publish(container,rows) {
        const focus = document.activeElement;
        const editing = !!(focus && container?.contains(focus) && focus.classList?.contains('cell-template-select'));
        switch (exports.grid_publish_rows(!!container,rows.length,editing)) {
          case 1: container.replaceChildren(get('account-grid-empty-view').content.cloneNode(true)); break;
          case 2: container.replaceChildren(...rows); break;
        }
      },
      finish(busy,groups) { withString('',() => exports.grid_finish(busy,groups)); },
    },
    templateStore: {
      resetEditor:exports.template_reset_editor,
      displayList:exports.template_display_list,
      updateList(rows,fromRead) {
        const previous = incomingTemplates;
        incomingTemplates = rows;
        try { exports.template_update_list(!!fromRead); }
        finally { incomingTemplates = previous; }
      },
      async mutate(remove) {
        const frame = {remove};
        withTemplateMutation(frame,() => exports.template_mutation_begin(remove,busy,!!editingTemplate,availableTemplates.length));
        if (frame.confirmation) {
          const confirmed = await frame.confirmation;
          withTemplateMutation(frame,() => exports.template_delete_confirmed(!!confirmed,confirmed && frame.current()));
        }
      },
      syncRunning: syncRunningTemplate,
      async refreshEditor() {
        const frame = {current:templateSessionGuard()};
        withTemplateWrite(frame,exports.template_prepare_refresh,frame.current());
        if (frame.question) {
          const confirmed = await frame.question;
          withTemplateWrite(frame,exports.template_refresh_accepted,!!confirmed,frame.current());
        }
      },
      finishRefresh(current,result) {
        exports.template_finish_refresh(current && result !== undefined,!!result,!!editingTemplate,availableTemplates.length);
      },
      commit(kind,record) {
        const previous = confirmedChange;
        confirmedChange = {record,rows:availableTemplates.slice()};
        try { exports.template_commit(['append','rename','save'].indexOf(kind),availableTemplates.length); }
        finally { confirmedChange = previous; }
      },
      remove(rows,source,apply=false) {
        const aliases = [String(source.id),source.reference,...(source.aliases ?? [])];
        const previous = removal, previousText = active;
        removal = {rows,id:source.id,aliases,output:[]};
        try {
          const remove = apply ? exports.template_apply_removal : exports.template_remove;
          remove(rows.length,aliases.length);
          return removal.output;
        } finally { removal = previous; active = previousText; }
      },
      renderCards(records) {
        cardList = {records,rows:[],prototype:get('template-card-view').content.firstElementChild};
        try { exports.template_render_cards(records.length); }
        finally { cardList = subtypeInput = undefined; }
      },
      markCards() {
        activeCards = get('template-list')?.children;
        try { exports.template_mark_cards(activeCards?.length ?? 0,availableTemplates.length); }
        finally { activeCards = undefined; }
      },
      open(record,select) {
        const previous = editorRecord;
        editorRecord = record;
        try {
          exports.template_open_editor(select,busy,record?.savedPayload != null,
            !!templateObject(record?.savedPayload),!!templateObject(record?.payload));
        } finally { editorRecord = previous; }
      },
      remember(config) {
        const previous = editorDraft;
        editorDraft = config;
        try {
          exports.template_remember_editor(availableTemplates.length,!!config,!!editingTemplate,
            editingTemplate?.savedPayload != null,!!templateObject(editingTemplate?.payload));
        } finally { editorDraft = previous; }
      },
      get dirty() { return Boolean(exports.template_dirty()); },
      set dirty(value) { exports.template_set_dirty(value); },
      readCache() {
        const previous = cacheRead;
        cacheRead = {result:[]};
        try { exports.template_read_cache(); return cacheRead.result; }
        catch { return []; }
        finally { cacheRead = previous; }
      },
      normalize(rows,previous,selectedId) {
        if (!Array.isArray(rows)) throw new TypeError('templates.map is not a function');
        const outer = templateMerge;
        templateMerge={rows,selectedId,previous,output:[]};
        try { exports.template_merge(rows.length,previous.length); return templateMerge.output; }
        finally { templateMerge=outer; }
      },
      guard() {
        const id = exports.template_session();
        const key = templateCacheKey;
        return () => Boolean(exports.template_session_current(id,authenticated,templateCacheKey === key));
      },
      refresh: loadTemplateList,
      async runAction(button,current,operation) {
        const id = exports.template_action_begin(busy,current());
        if (!id) return;
        const owns = () => exports.template_action_owns(id) && current();
        try { await run(button,null,operation,owns); }
        finally { exports.template_action_finish(id); }
      },
      reset: exports.template_session_reset,
    },
    templateDialog: {
      editPayload(update,config) {
        const previous = payloadEdit;
        payloadEdit = {update,config};
        try { exports.template_edit_payload(!!config); }
        finally { payloadEdit = previous; }
      },
      saveEditor(submitter) {
        withTemplateWrite({submitter},exports.template_save_editor,!!editingTemplate);
      },
      async writeName(name,token,existing) {
        const mode = exports.template_dialog_mode(), key = templateCacheKey;
        const owns = () => !!exports.template_dialog_current(token);
        const current = () => owns() && authenticated && templateCacheKey === key;
        const frame = {name,existing,current};
        let completed = false;
        try {
          await run(get('template-dialog-confirm'),null,async () => {
            withTemplateWrite(frame,exports.template_dialog_write,mode,!!existing);
            if (frame.request) {
              frame.saved = await frame.request;
              if (!withTemplateWrite(frame,exports.template_dialog_write_received,mode,current(),!!frame.dirty,!!frame.draft)) return;
              await frame.sync;
              if (!current()) return;
            }
            completed = true;
          },owns);
        } finally { templateDialog.finish(token,completed); }
      },
      mount() {
        const previousChoice = choiceUpdate, previousAverage = bindAverage, previousNumeric = bindNumeric;
        choiceUpdate = updateStructuredTemplate;
        bindAverage = (input,index) => {
          input.addEventListener('change',() => updateStructuredTemplate(config => this.writeAverage(config,index,input.value)));
        };
        bindNumeric = (id,index) => {
          const input = get(id);
          input?.addEventListener('change',() => updateStructuredTemplate(config =>
            this.writeNumber(config,index,input.valueAsNumber,input.checked)));
        };
        try { exports.template_mount_page(); }
        finally { choiceUpdate = previousChoice; bindAverage = previousAverage; bindNumeric = previousNumeric; }
      },
      drawEditor(config,mounted) {
        const previous = editorProjection;
        editorProjection = config;
        try { exports.template_draw_editor(['','lottery','redBag'].indexOf(config?.taskType?.value),mounted,!!config); }
        finally { editorProjection = previous; }
      },
      bindEvents:exports.template_bind_dialog,
      bindChoices(update) {
        const previous = choiceUpdate;
        choiceUpdate = update;
        try { exports.template_bind_choices(); }
        finally { choiceUpdate = previous; }
      },
      filterDefaults,
      showSubtypes(config) {
        const previous = subtypeInput;
        const types = templateChoiceValue(config.redBagSubTypes);
        subtypeInput = Array.isArray(types) ? types : [];
        try { exports.template_show_subtypes(subtypeInput.length); }
        finally { subtypeInput = previous; }
      },
      changeSubtype(config,type,checked) {
        const previousInput = subtypeInput, previousSelection = subtypeSelection;
        const types = templateChoiceValue(config.redBagSubTypes);
        subtypeInput = Array.isArray(types) ? types : [];
        subtypeSelection = [];
        const next = subtypeSelection;
        try {
          if (!exports.template_change_subtype(subtypeInput.length,catalog().types.all.indexOf(type),checked)) return false;
        }
        finally { subtypeInput = previousInput; subtypeSelection = previousSelection; }
        config.redBagSubTypes = {...templateObject(config.redBagSubTypes),value:next};
        config.redBagRange = {...templateObject(config.redBagRange),value:this.redRange(config,next)};
        return true;
      },
      redRange(config,types) {
        const previous = subtypeInput;
        const ranges = [null,'diamond','gift','all'];
        const saved = Math.max(0,ranges.indexOf(templateChoiceValue(config.redBagRange)));
        subtypeInput = types;
        try { return ranges[exports.template_subtype_range(saved,types.length)]; }
        finally { subtypeInput = previous; }
      },
      newDefaults(kind = 'lottery') { return projectDefaults({},kind,() => exports.template_new_defaults(false)); },
      fillLotteryDefaults(config) { projectDefaults(config,undefined,exports.template_fill_lottery_defaults); },
      catalog,
      eachNumber(bind) {
        const previous = bindNumeric;
        bindNumeric = bind;
        try { exports.template_numeric_bind(); } finally { bindNumeric = previous; }
      },
      numbers(config) {
        const previousField = numericField, previousConfig = numericConfig;
        const kind=config.taskType?.value;
        numericConfig=config;
        try { exports.template_numeric_render(['','lottery','redBag'].indexOf(kind),
          kind==='lottery' && templateChoiceValue(config.lotteryBagScope)==='fansClubOnly',!!config.afterDrawWaitDuration); }
        finally { numericField = previousField; numericConfig = previousConfig; }
      },
      writeNumber(config,index,number,checked) {
        const previous = numericConfig;
        numericConfig=config;
        try { exports.template_numeric_write(index,number,checked,
          config.taskType?.value==='lottery' && templateChoiceValue(config.lotteryBagScope)==='fansClubOnly'); }
        finally { numericConfig = previous; }
      },
      rest(config,items) {
        const previous = restChoices;
        restChoices = {items,options:[],selected:String(config.cycleRestTaskTemplateId?.value ?? '')};
        try { exports.template_rest(Number(config.cycleRestType?.value),config.taskType?.value === 'redBag',
          items.length,!!restChoices.selected); }
        finally { restChoices = previous; }
      },
      previewPattern(value,visible=true) {
        const raw = String(value ?? '');
        withString(raw, () => exports.template_pattern(raw.length,true,visible));
      },
      writePattern(config,value) {
        const previous = patternConfig;
        const raw = String(value ?? '');
        patternConfig = config;
        try { withString(raw, () => exports.template_pattern(raw.length,false,false)); }
        finally { patternConfig = previous; }
      },
      matchFields(config,active,lottery) {
        exports.template_match_fields(active,lottery,config.joinCountMode?.value === 'smart',
          config.selectLiveRoom?.value === 2,config.allowAdjustment?.enabled === true,
          config.priorityOneThousand?.enabled === true,templateRoomAccountLimit(config.maxAccountsPerRoom));
      },
      rangeScope(config) {
        const previous = averageConfig;
        exports.template_range_scope(['all','small','large','custom'].indexOf(templateChoiceValue(config.lotteryRange)),
          lotteryScopes.indexOf(templateChoiceValue(config.lotteryBagScope)));
        averageConfig = config;
        try { exports.template_average_controls(false); }
        finally { averageConfig = previous; }
      },
      writeAverage(config,index,raw) {
        const previous = averageConfig;
        const value = raw.trim();
        averageConfig = config;
        try { exports.template_write_average(index,Number(value),value === ''); }
        finally { averageConfig = previous; }
      },
      scopeChoice(free,paid) {
        return lotteryScopes[exports.template_scope_choice(free,paid)] ?? null;
      },
      mix(config) {
        const previous = mixConfig, previousText = active;
        mixConfig = config;
        try {
          exports.template_mix(config.taskType?.value === 'lottery',
            lotteryScopes.indexOf(templateChoiceValue(config.lotteryBagScope)),
            ['freeFirst','paidFirst','ratio','pattern'].indexOf(templateChoiceValue(config.bagMixStrategy)),
            templateObject(config.cycleSingleAccountDuration)?.enabled === false,
            templateObject(config.cycleParticipationCount)?.enabled === false);
        } finally { mixConfig = previous; active = previousText; }
      },
      validate(config,templates,currentId) {
        const previous = validation, previousError = validationError, previousText = active;
        validation = {config,templates,currentId};
        try {
          exports.template_validate(Boolean(config),config?.taskType?.value === 'redBag',
            templateChoiceValue(config?.lotteryRange) === 'custom',Boolean(config?.redBagTotalDiamonds?.enabled),
            Boolean(config?.redBagSingleAverageFilter?.enabled));
          return validationError;
        } finally { validation = previous; validationError = previousError; active = previousText; }
      },
      sections: kind => Boolean(exports.template_sections(['','lottery','redBag'].indexOf(kind))),
      actions: exports.template_actions,
      count(value) { withString(value, () => exports.template_name_count(value.length)); },
      submitName(value,rows,existing,busy) {
        const previous = templateSubmission;
        const submission = {rows,existing};
        templateSubmission = submission;
        try {
          const token = withString(value, () => exports.template_dialog_submit(value.length,rows.length,busy));
          return token ? {name:submission.name,token} : null;
        } finally { templateSubmission = previous; }
      },
      isRedBag(kind) {
        if (typeof kind !== 'string') return false;
        return withString(kind, () => Boolean(exports.template_is_red_bag(kind.length)));
      },
      open(mode,busy,plan,red) {
        const kind = ['','create','rename'].indexOf(mode);
        if (!exports.template_dialog_open(kind,busy,!!plan,red)) return;
        const field = document.querySelector('#template-dialog-name');
        field.value = kind === 1 ? '' : plan.name;
        this.count(field.value);
        exports.template_dialog_focus();
        if (kind === 2) field.select();
      },
      get mode() { return [undefined,'create','rename'][exports.template_dialog_mode()]; },
      get busy() { return Boolean(exports.template_dialog_busy()); },
      finish(token,completed=false) {
        const value = document.querySelector('#template-dialog-name')?.value ?? '';
        return withString(value, () => exports.template_dialog_finish(token,completed,value.length));
      },
      reset: () => exports.template_dialog_close(true),
    },
    settings: {
      resetPage:exports.settings_reset_page,
      guard() {
        const id = exports.settings_session();
        return () => !!exports.settings_session_current(id,authenticated);
      },
      async loadDiagnostics() {
        const frame = {}, previous = diagnosticsRead;
        diagnosticsRead = frame;
        try { exports.diagnostics_start_read(); }
        finally { diagnosticsRead = previous; }
        return frame.pending;
      },
      openDrawer(current) {
        const previous = settingsOpenGuard;
        settingsOpenGuard = current;
        try { exports.settings_open_drawer(authenticated); }
        finally { settingsOpenGuard = previous; }
      },
      inviteError(password,code) {
        exports.account_validate(true,password.length,code.length);
        return accountError;
      },
      unbindError(password) {
        exports.account_validate(false,password.length,0);
        return accountError;
      },
      bindAccountCards(loadRules) {
        const previous = cardRuleLoader;
        cardRuleLoader = loadRules;
        try { exports.account_bind_cards(); }
        finally { cardRuleLoader = previous; }
      },
      updateUnbind(patch) {
        if (!patch || typeof patch !== 'object') return;
        const previous = unbindPatch;
        unbindPatch = patch;
        try { exports.unbind_rules(false,true); } finally { unbindPatch = previous; }
      },
      unbindVersion: () => unbindValues.ruleVersion,
      unbindPrompt() { exports.unbind_prompt(); return unbindConfirmation; },
      soundPrefs(fields) { exports.sound_preferences(!!fields?.playWinSound, !!fields?.playErrorSound); },
      notificationForm(fields) {
        const previous = notificationFields;
        const time = String(fields.dailyReportTime ?? '');
        notificationFields = fields;
        try { withString(time, () => exports.settings_notification_form(time.length, !!fields.playWinSound, !!fields.playErrorSound)); }
        finally { notificationFields = previous; }
      },
      notificationDraft() {
        const draft = {}, previous = notificationFields;
        notificationFields = draft;
        try {
          withString('',exports.settings_notification_draft);
          return draft;
        } finally { notificationFields = previous; }
      },
      soundSources(sources) {
        const previous = audioSourceUpdate, previousText = active;
        audioSourceUpdate = sources;
        try { exports.sound_update_sources(); }
        finally { audioSourceUpdate = previous; active = previousText; }
      },
      playSound(key,authenticated) {
        const name = typeof key === 'string' ? key : '';
        try { withString(name,() => exports.sound_request(name.length,authenticated)); }
        catch { /* Media may be unavailable in the WebView. */ }
      },
      tab: name => exports.settings_tab(['global','notifications','account'].indexOf(name)),
      drawer: exports.settings_drawer,
      daily: exports.settings_daily,
      notificationReady: exports.settings_notification_ready,
      password: (old, next, confirm) => exports.settings_password(old.length, next.length, next === confirm),
      reset: exports.settings_reset,
    },
    shell: {
      dateTime(value) {
        const timestamp = value ? new Date(value).getTime() : NaN;
        exports.shell_beijing_date(!!value,timestamp);
        return formattedDate;
      },
      registerReset(fn) {
        if (typeof fn === 'function') pageResetCallbacks[exports.shell_register_reset()] = fn;
      },
      runResets:exports.shell_run_resets,
      startWorkspace: exports.shell_start_workspace,
      startPage(page) {
        const name = typeof page === 'string' ? page : '';
        withString(name,() => exports.shell_start_page(name.length));
      },
      registerView(view,handler) {
        viewHandlers[exports.shell_register_view(viewToken(view))] = handler;
      },
      getViewHandler(view) {
        const token = viewKeys.get(view);
        if (token === undefined) return undefined;
        const slot = exports.shell_find_view(token);
        return slot < 0 ? undefined : viewHandlers[slot];
      },
      getCurrentView() {
        return viewValues[exports.shell_current_view()];
      },
      setCurrentView(view) { exports.shell_set_current_view(viewToken(view,true)); },
      configFields(saved,draft = false) {
        const previous = runtimeConfig, previousText = active;
        runtimeConfig = {...saved};
        try { exports.runtime_config_fields(draft); return runtimeConfig; }
        finally { runtimeConfig = previous; active = previousText; }
      },
      async probe(toast,draft,force,silent) {
        const id = exports.runtime_check_begin(authenticated,force,silent,toast,draft);
        if (!id) return false;
        const previousConfig = runtimeConfig, previousProbe = runtimeProbe, previousText = active;
        const probe = {preview:''};
        runtimeConfig = {};
        runtimeProbe = probe;
        try {
          try { exports.runtime_prepare_probe(id); }
          finally { runtimeConfig = previousConfig; runtimeProbe = previousProbe; active = previousText; }
          probe.reply = await window.mygo.call(...probe.args);
          return finishRuntimeProbe(probe,id,false);
        } catch (error) {
          probe.error = error;
          probe.result = undefined;
          return finishRuntimeProbe(probe,id,true);
        } finally { exports.runtime_check_finish(id); }
      },
      showRuntimeStatus(available,detail,baseUrl) {
        const previous = runtimeStatus;
        runtimeStatus = {detail,baseUrl};
        try { exports.runtime_show_status(!!available,!!detail,!!baseUrl,authenticated); }
        finally { runtimeStatus = previous; }
      },
      feedback(content,failed) {
        const previous = toastMessage;
        toastMessage = {content};
        try { exports.shell_feedback(!!content,!!failed); }
        finally { toastMessage = previous; }
      },
      message(node,content,failed,success,fallback) {
        const previous = bannerMessage;
        bannerMessage = {node,content,failed};
        try { exports.shell_message(!!node,!!content,success,fallback); }
        finally { bannerMessage = previous; }
      },
      accountMeta(info) {
        const name = info?.userName || '';
        const raw = String(name);
        withString(raw,() => exports.shell_account_meta(!!name,raw.length,Number(info?.expireTime)));
      },
      openView: navigate,
      bindNavigation: exports.shell_bind_navigation,
      async refreshClock() {
        const host = get('statusbar-beijing-time');
        const request = exports.shell_begin_clock(authenticated,!!host);
        if (!request) return;
        let reply;
        try { reply = await window.mygo.call('Workspace.CheckBeijingTime'); }
        catch { /* Render the unavailable state when this request still owns the clock. */ }
        let serverTime = NaN;
        const replyCode = typeof reply?.code === 'number' ? reply.code : NaN;
        if (reply?.data != null) {
          try { serverTime = Number(reply.data.serverTime); } catch { /* Unsupported value. */ }
        }
        const warn = withString('', () => exports.shell_clock_response(request,authenticated,
          replyCode,serverTime,Date.now()));
        if (warn) showToast(host.textContent,true);
      },
      clearNotices() {
        noticeRows = [];
        exports.notice_replace(0);
      },
      async refreshNotices() {
        if (!authenticated) return;
        const request = exports.shell_request(false);
        let reply;
        try { reply = await window.mygo.call('Workspace.GetAd'); }
        catch { /* Rust applies the fallback only to the current request. */ }
        const previousPayload = noticePayload, previousText = active;
        noticePayload = reply?.data;
        try { exports.notice_response(request, authenticated, reply?.code === 200); }
        finally { noticePayload = previousPayload; active = previousText; }
      },
      clock(now, serverTime) {
        const deviation = now - serverTime;
        const digits = String(Math.abs(deviation));
        return withString(digits, () => Boolean(exports.shell_clock(serverTime, deviation, digits.length)));
      },
    },
    history: {
      load(source) {
        const frame = {source};
        withHistoryLoad(frame,exports.history_load);
        return frame.pending;
      },
      resetPage:exports.history_reset_page,
      render(result,current) {
        const previous = reportFrame;
        reportFrame = {result,current};
        try { exports.history_render_result(); }
        finally { reportFrame = previous; }
      },
      mount:exports.history_mount,
      prepareRefresh:exports.history_prepare_refresh,
      async refreshTab() {
        const previous = historyRefreshPending;
        historyRefreshPending = undefined;
        let pending;
        try { exports.history_refresh_tab(); pending = historyRefreshPending; }
        finally { historyRefreshPending = previous; }
        await pending;
      },
      beginQuery(query) {
        const previous = queryResult;
        queryResult = query;
        try { return exports.history_begin_query(!!query.kind,historyModes.indexOf(query.kind)); }
        finally { queryResult = previous; }
      },
      async loadImages(rows,current) {
        const nodes = Array.from(rows.querySelectorAll('[data-missing-gift-image]'));
        const state = {nodes,ids:[],current};
        withHistoryImages(state,() => exports.history_image_request(nodes.length));
        await state.pending;
      },
      groups(select,catalog) {
        if (!select) return;
        const state = {previous:select.selectedOptions,catalog,ids:new Map(),options:[]};
        const outer = historyGroups;
        historyGroups = state;
        try {
          exports.history_groups(state.previous.length,catalog.length);
          select.replaceChildren(...state.options);
        } finally { historyGroups = outer; }
      },
      observePage(result) {
        rawHistoryPage = result?.page;
        exports.history_observe_page(!!result,Number(rawHistoryPage),typeof rawHistoryPage === 'number',
          Number(result?.total ?? 0),Number(result?.pageSize),result?.pageSize != null);
      },
      overview(data) { withSummary(data || {}, exports.history_overview); },
      footer(result) {
        withSummary(result, () => exports.history_footer(Boolean(result)));
      },
      renderRow(row, record, index) {
        const previousText = active, previousRow = reportRow, previousRecord = rowRecord,
          previousDetails = rowDetails, previousCell = rowCell, previousWrapper = giftWrapper;
        reportRow = row;
        rowRecord = record;
        rowDetails = record.legacyDetails ?? {};
        rowCell = giftWrapper = undefined;
        try {
          exports.report_row(index + 1);
        } finally {
          reportRow = previousRow; rowRecord = previousRecord; rowDetails = previousDetails;
          rowCell = previousCell; giftWrapper = previousWrapper; active = previousText;
        }
      },
      get mode() { return historyModes[exports.history_mode()]; },
      set mode(value) { exports.history_set_mode(historyModes.indexOf(value)); },
      get granularity() { return exports.history_by_account() ? 'account' : 'daily'; },
      set granularity(value) { exports.history_set_account(value === 'account'); },
      get pageSize() { return exports.history_page_size(); },
      set pageSize(value) { exports.history_set_size(value); },
      headers(spansDays,head) {
        const previous = historyHeaderRow;
        historyHeaderRow = head && document.createElement('tr');
        try {
          const count = exports.history_headers(spansDays);
          if (head) head.replaceChildren(historyHeaderRow);
          return count;
        } finally { historyHeaderRow = previous; }
      },
      renderHeaders(head) {
        const previous = historyHeaderRow;
        historyHeaderRow = head && document.createElement('tr');
        try {
          const count = withString('',exports.history_render_headers);
          if (head) head.replaceChildren(historyHeaderRow);
          return count;
        } finally { historyHeaderRow = previous; }
      },
      body(rows,records,columns,current) {
        rows.replaceChildren();
        const previous = historyTable;
        const hasRecords = !!records.length;
        historyTable = {rows,entries:hasRecords ? records.entries()[Symbol.iterator]() : undefined};
        try {
          if (exports.history_body(hasRecords,columns)) void this.loadImages(rows,current);
        } finally { historyTable = previous; }
      },
      filter(page) {
        const previousText = active, previousInputs = queryInputs, previousResult = queryResult;
        const groups = get('history-groups')?.selectedOptions ?? [];
        queryInputs = {page,groups};
        queryResult = {};
        try {
          exports.history_filter(groups.length);
          return queryResult;
        } finally { queryInputs = previousInputs; queryResult = previousResult; active = previousText; }
      },
      sort: exports.history_sort,
      today(reset = false) {
        if (reset) rawHistoryPage = undefined;
        const date = new Intl.DateTimeFormat('sv-SE', {timeZone:'Asia/Shanghai'}).format(new Date());
        withString(date, () => exports.history_set_dates(date.length,reset));
      },
      current: exports.history_current,
    },
    backpack: {
      selectWindow(id) {
        const value = String(id);
        withString(value,() => exports.inventory_select_window(id === null,value.length));
      },
      matchesWindow(id) {
        const value = String(id);
        return withString(value,() => !!exports.inventory_matches_window(value.length));
      },
      get isSummary() { return !!exports.inventory_is_summary(); },
      log(message,error,reset=false) {
        const previous = backpackLog;
        backpackLog = {list:get('backpack-room-probe-results'),message};
        try { exports.inventory_log_update(!!backpackLog.list,reset,error); }
        finally { backpackLog = previous; }
      },
      get giftsOnly() { return !!exports.inventory_gifts_only(); },
      bindFilters() {
        for (const button of document.querySelectorAll('[data-backpack-filter]')) {
          button.addEventListener('click',event => {
            const previous = clickedInventoryFilter;
            clickedInventoryFilter = button;
            try { exports.inventory_filter_click(event.target.matches('input[type="checkbox"]'),button.dataset.backpackFilter === 'gifts'); }
            finally { clickedInventoryFilter = previous; }
          });
        }
      },
      validateRoom(raw) {
        const previous = backpackRoom;
        const value = String(raw || '');
        try {
          withString(value,() => exports.backpack_room_url(value.length));
          return backpackRoom;
        } finally { backpackRoom = previous; }
      },
      query: readBackpack,
      clear: startBackpackClear,
      resetView: exports.backpack_view_reset,
      filterNames(raw) {
        const previous = backpackFilters;
        backpackFilters = [];
        try {
          withString(raw, () => exports.backpack_filter_names(raw.length));
          return backpackFilters;
        } finally { backpackFilters = previous; }
      },
      controls:exports.backpack_controls,
      drawPane(aggregate,mounted) {
        const previous = inventoryPane, previousError = inventoryError, previousText = active;
        inventoryPane = {aggregate,cards:[]};
        try {
          exports.inventory_draw_pane(exports.inventory_is_summary(),aggregate.items.length,backpackQueriedAccounts.length,mounted);
        } finally { inventoryPane = previous; inventoryError = previousError; active = previousText; }
      },
      groupChanged:exports.inventory_group_changed,
      groupOptions(select,catalog) { select.replaceChildren(...projectInventoryGroups(select,catalog,true)); },
      groupWindows(select,catalog) { return projectInventoryGroups(select,catalog,false); },
      fillWindowRow(row,account,record,checked,activeRow) {
        const success = record?.status === 'success';
        const gifts = success ? record.gifts || [] : [];
        const input = row.querySelector('input');
        input.value = String(account.id);
        const previous = inventoryRow;
        inventoryRow = {row,account,input,gifts,badge:row.querySelector('.backpack-account-badge')};
        try { withString('',() => exports.inventory_window_row(success,checked,gifts.length,activeRow)); }
        finally { inventoryRow = previous; }
      },
      setChecked(id,selected) {
        const key = String(id);
        withString(key,() => exports.inventory_set_checked(key.length,selected));
      },
      checked(id) {
        const key = String(id);
        return withString(key,() => !!exports.inventory_checked(key.length));
      },
      clearChecked:exports.inventory_clear_checked,
      selectWindows(accounts,records,giftsOnly,selected) {
        const previous = inventorySidebar, previousText = active;
        inventorySidebar = {accounts,records};
        try { exports.inventory_select_windows(accounts.length,giftsOnly,selected); }
        finally { inventorySidebar = previous; active = previousText; }
      },
      collectChecked(accounts,records) {
        const previous = inventorySidebar, previousText = active, visible = [];
        inventorySidebar = {accounts,records,visible};
        try { exports.inventory_collect_checked(accounts.length); }
        finally { inventorySidebar = previous; active = previousText; }
        return visible;
      },
      sidebar(accounts,records,giftsOnly,aggregate) {
        const visible = [];
        const previous = inventorySidebar, previousText = active;
        inventorySidebar = {accounts,records,visible};
        try { exports.inventory_sidebar(accounts.length,giftsOnly,aggregate); }
        finally { inventorySidebar = previous; active = previousText; }
        return visible;
      },
      renderAccounts() {
        const previous = inventorySidebar, previousText = active;
        inventorySidebar = {visible:[]};
        try { exports.inventory_render_accounts(); }
        finally { inventorySidebar = previous; active = previousText; }
      },
      detailHeader(account,record) {
        const success = record?.status === 'success';
        const previous = inventoryDetail;
        inventoryDetail = {name:account.name,seq:account.seq,groupName:account.groupName,diamonds:record?.diamonds ?? 0};
        try { withString('',() => exports.inventory_detail_header(success)); }
        finally { inventoryDetail = previous; }
        return success;
      },
      cardLabels(detail,price,quantity,accounts,expiry) {
        const labels = {}, previous = giftCard;
        giftCard = {price,quantity,accounts,expiry,labels};
        try { withString('',() => exports.inventory_card_labels(detail,price == null,Number(price),Number(quantity))); }
        finally { giftCard = previous; }
        return labels;
      },
      giftIcon(src,name) {
        const className = 'backpack-gift-card__icon';
        if (!httpUrl(src)) return ZUI.el('span',{className,text:'礼'});
        const wrap = ZUI.el('span',{className});
        wrap.append(ZUI.el('img',{className:'backpack-gift-card__img',src,alt:name || '礼物',
          attrs:{loading:'lazy',referrerpolicy:'no-referrer'},on:{error:()=>wrap.replaceChildren('礼')}}));
        return wrap;
      },
      pane: exports.inventory_pane,
      emptySummary: exports.inventory_empty_summary,
      emptyDetail(success,message) {
        const previous = inventoryError;
        inventoryError = message;
        try { exports.inventory_empty_detail(success); }
        finally { inventoryError = previous; }
      },
      expiry(raw,empty = false) {
        const seconds = Number(raw), date = new Date(seconds * 1000);
        exports.inventory_expiry(seconds,date.getMonth()+1,date.getDate(),date.getHours(),date.getMinutes(),empty);
        return expiryLabel;
      },
      showSummary(windows,agg) {
        withString('',() => exports.inventory_summary_fields(windows,agg.successCount,agg.failedCount,agg.items.length,
          agg.totalGifts,agg.totalValue,agg.unknownPriceCount > 0,Boolean(document.querySelector('#backpack-summary-failed-wrap'))));
        document.querySelector('#backpack-summary-expiry').textContent = this.expiry(agg.nextExpiry,agg.totalGifts === 0);
      },
      inventory(accounts,records) {
        const previous = inventory, previousSource = inventorySource, previousText = active;
        inventory = {items:[]};
        try {
          inventorySource = {accounts:accounts[Symbol.iterator](),records,sorted:[]};
          exports.inventory_collect();
          inventory.items = inventorySource.sorted;
          return inventory;
        } finally {
          inventory = previous;
          inventorySource = previousSource;
          active = previousText;
        }
      },
      count(gifts, filters) {
        exports.backpack_count_begin();
        const folded = name => String(name || '').normalize('NFKC');
        let filtered = false;
        for (const filter of filters) {
          const name = folded(filter);
          filtered = withString(name, () => exports.backpack_count_filter(name.length));
        }
        for (const gift of gifts) {
          const quantity = Number(gift.count);
          const name = filtered && quantity > 0 ? folded(gift.name) : '';
          withString(name, () => exports.backpack_count_gift(quantity, name.length));
        }
        return exports.backpack_count_end();
      },
      requestStop: exports.backpack_request_stop,
    },
    boardRefresh: {
      live: refreshLive,
      version: exports.board_live_version,
      catalog: () => startBoardRead(exports.board_refresh_catalog),
    },
    workspaceStorage: {
      removeWindows: removeWorkspaceWindows,
      restoreGroups() { withString('',exports.workspace_restore_groups); },
      saveGroups() { withString('',exports.workspace_save_groups); },
      templateKey() {
        withString('',exports.workspace_template_key);
        return workspaceStorageKey;
      },
      readTemplates() {
        const previous = workspaceTemplateCache;
        workspaceTemplateCache = {};
        try {
          withString('',() => exports.workspace_window_templates(false));
          return workspaceTemplateCache;
        }
        finally { workspaceTemplateCache = previous; }
      },
      writeTemplates(cache) {
        const previous = workspaceTemplateCache;
        workspaceTemplateCache = cache;
        try { withString('',() => exports.workspace_window_templates(true)); }
        finally { workspaceTemplateCache = previous; }
      },
    },
    boardPreferences: {
      mount: exports.board_preferences_mount,
      read: exports.board_read_concurrency,
      reset: exports.board_preferences_reset,
    },
    collectionManager: {
      cookieList() {
        const previous = cookieStorage, previousText = active;
        const frame = {source:[],result:[]};
        cookieStorage = frame;
        try { exports.manager_read_cookies(false); return frame.result; }
        finally { cookieStorage = previous; active = previousText; }
      },
      availableCookies() {
        const previous = cookieStorage, previousText = active;
        const frame = {source:[],result:[]};
        cookieStorage = frame;
        try { exports.manager_read_cookies(true); return frame.result; }
        finally { cookieStorage = previous; active = previousText; }
      },
      prepareManual(rows,input,makeKey) { return planManagerImport(0,rows,input.split('\n'),makeKey); },
      importGroups: importManagerGroups,
      restoreImports: restoreManagerImports,
      loading: exports.manager_loading,
      importButton: exports.manager_import_button,
      summary(rows) {
        const previous = managerRows;
        managerRows = rows;
        try { exports.manager_summary(rows.length); }
        finally { managerRows = previous; }
      },
      drawRecords(rows,copyRecord,removeRecord,selectionChanged) {
        const previousRows = managerRows, previousList = managerList;
        managerRows = rows;
        managerList = {copyRecord,removeRecord,selectionChanged,rows:[]};
        try { exports.manager_draw_records(rows.length); }
        finally { managerRows = previousRows; managerList = previousList; }
      },
      removeRecord(rows,key) { return filterManagerRecords(rows,key,false); },
      removeSelectedRecords(rows) { return filterManagerRecords(rows,undefined,true); },
      mountControls(panel) { withManagerPanel(panel,exports.manager_mount_controls); },
      selected(key) { return !!exports.manager_key_selected(managerKey(key)); },
      changeSelection(key,selected) { exports.manager_change_selection(managerKey(key),selected); },
      selectionCount: exports.manager_selection_count,
      clearSelection: exports.manager_clear_selection,
      selectAll(rows,checked) {
        const previous = managerRows;
        managerRows = rows;
        try { exports.manager_select_rows(rows.length,checked); }
        finally { managerRows = previous; }
      },
      openPanel(panel) { withManagerPanel(panel,exports.manager_open_panel); },
      closePanel(panel) { withManagerPanel(panel,exports.manager_close_panel); },
      resetAccount(panel) { withManagerPanel(panel,exports.manager_reset_account); },
      loadGroups: loadManagerGroups,
      submitReview(panel,hooks,manual,count,rows) {
        const frame = {panel,hooks,entries:rows.map(row => ({...row})),identityCount:0};
        withManagerReview(frame,() => exports.manager_submit_review(manual,count,rows.length,authenticated));
        return frame.pending;
      },
      applyReview: applyManagerReview,
      openManual: exports.manager_open_manual,
    },
    readRememberedLogin() {
      const previous = rememberedRecord;
      const empty = {userName:'',password:'',rememberPassword:false};
      rememberedRecord = {result:empty};
      try { exports.remembered_read(); return rememberedRecord.result; }
      catch { return empty; }
      finally { rememberedRecord = previous; }
    },
    writeRememberedLogin(value) {
      const previous = rememberedRecord;
      rememberedRecord = {value};
      try { exports.remembered_write(!!value?.rememberPassword,!!value?.protectedPassword); return true; }
      catch { return false; }
      finally { rememberedRecord = previous; }
    },
    clearRememberedPassword(userName) {
      const previous = rememberedRecord;
      const empty = {userName:'',password:'',rememberPassword:false};
      rememberedRecord = {result:empty,overrideUser:userName};
      try { exports.remembered_clear_password(userName != null); return true; }
      catch { return false; }
      finally { rememberedRecord = previous; }
    },
    setAuthStatus(message = '',tone = 'info') {
      const previous = authStatusText;
      const label = typeof tone === 'string' ? tone : '';
      authStatusText = message;
      try { withString(label,() => exports.auth_set_status(label.length)); }
      finally { authStatusText = previous; }
    },
    switchAuthMode: exports.auth_switch_mode,
    focusAuthReady: () => withString('',exports.auth_focus_ready),
    restoreLogin(saved,preserve) {
      const frame = {saved,username:get('username'),password:get('password')};
      const typed = frame.username.value.trim(), previous = loginRestore;
      loginRestore = frame;
      try {
        exports.auth_restore_begin(preserve,!!typed,!!saved.userName,typed === saved.userName,
          saved.userName.trim() === saved.userName,saved.rememberPassword,!!saved.protectedPassword);
        return frame.pending;
      } finally { loginRestore = previous; }
    },
    setAuthMode: exports.auth_set_mode,
    bindAuthControls: exports.auth_bind_controls,
    showLogin(message,failed) {
      const previous = authEntryMessage;
      authEntryMessage = message;
      try { exports.auth_show_login(!!message,!!failed); }
      finally { authEntryMessage = previous; }
    },
    scheduleEditor: {
      renderList(plans) {
        taskSchedulePlans = Array.isArray(plans) ? plans : [];
        const template = get('schedule-card-view').content.firstElementChild;
        const session = exports.schedule_session();
        const rows = [];
        const render = (plan,state) => {
          const row = template.cloneNode(true);
          this.renderCard(row,plan,state);
          this.bindCard(row,plan,state,session);
          rows.push(row);
        };
        const previous = scheduleList, previousText = active;
        scheduleList = {plans:taskSchedulePlans,rows,render};
        try { exports.schedule_render_list(taskSchedulePlans.length); }
        finally { scheduleList = previous; active = previousText; }
      },
      async refreshGroups() {
        const read = {};
        withScheduleReply(read,exports.schedule_group_read);
        await read.pending;
      },
      editPage(plan) {
        const previous = scheduleFields;
        scheduleFields = editingTaskSchedule = plan;
        try { exports.schedule_edit_page(!!plan,!!(plan?.enabled ?? true)); }
        finally { scheduleFields = previous; }
      },
      openEditor(plan) {
        const previous = scheduleFields;
        scheduleFields = editingTaskSchedule = plan;
        try { exports.schedule_open_editor(!!plan,!!(plan?.enabled ?? true)); }
        finally { scheduleFields = previous; }
      },
      openPage:exports.schedule_open_page,
      resetPage:exports.schedule_reset_page,
      mount(sidebar,modal) {
        const previous = scheduleMount;
        scheduleMount = {sidebar,modal};
        try { exports.schedule_bind_page(); }
        finally { scheduleMount = previous; }
      },
      bindCard(row,plan,view,session) {
        const previous = scheduleCardBinding;
        scheduleCardBinding = {controls:[row.querySelector('input'),...row.querySelectorAll('button')],
          plan,view,session};
        try { exports.schedule_bind_card(); }
        finally { scheduleCardBinding = previous; }
      },
      groupChoices(groups,catalog,selected) {
        const options = [];
        const previous = scheduleGroupPicker, previousText = active;
        scheduleGroupPicker = {sources:[groups,catalog,selected],options};
        try { exports.schedule_group_choices(groups.length,catalog.length,selected.length); }
        finally { scheduleGroupPicker = previous; active = previousText; }
        document.querySelector('#task-schedule-browser-groups')?.replaceChildren(...options);
      },
      templateChoices(templates,selected) {
        const field = document.querySelector('#task-schedule-template');
        if (!field) return;
        const previous = scheduleTemplatePicker;
        const options = [];
        scheduleTemplatePicker = {templates,selected,options};
        try { exports.schedule_template_choices(templates.length,Boolean(selected)); }
        finally { scheduleTemplatePicker = previous; }
        field.replaceChildren(...options);
        field.value = selected;
      },
      renderCard(row,plan,state) {
        const previous = scheduleCard, groups = plan.browserGroupNames ?? plan.groupIds;
        scheduleCard = {row,plan,groups};
        const label = String(state.label);
        try {
          withString(label,() => exports.schedule_render_card(label.length,Array.isArray(groups) ? groups.length : 0,
            Boolean(plan.templateName),Number(plan.liveWindowCount),state.problem,state.running,state.disabled,Boolean(plan.enabled)));
        } finally { scheduleCard = previous; }
      },
      async save(draft,plan,submit) {
        const previous = scheduleSave, previousText = active;
        const frame = {draft,plan,submit,plans:taskSchedulePlans};
        scheduleSave = frame;
        try { exports.schedule_submit_save(busy,authenticated,!!plan,frame.plans.length); }
        finally { scheduleSave = previous; active = previousText; }
        await frame.pending;
      },
      pollVersion: exports.schedule_poll_version,
      async refreshPlans() {
        const read = {active:schedulePollActive};
        const previous = scheduleRead;
        scheduleRead = read;
        try { exports.schedule_poll_begin(read.active(),busy); }
        finally { scheduleRead = previous; }
        await read.pending;
      },
      bindFilters(host,refresh) {
        for (const button of host.querySelectorAll('[data-schedule-filter]')) {
          button.addEventListener('click', () => {
            const value = button.dataset.scheduleFilter ?? '';
            if (withString(value, () => exports.schedule_filter_event(value.length))) refresh();
          });
        }
      },
      message(load,value) {
        const previous = scheduleError;
        scheduleError = value || '';
        try { exports.schedule_message(load,!!value); }
        finally { scheduleError = previous; }
      },
      eachVisible(plans,render) {
        const previous = scheduleList, previousString = active;
        scheduleList = {plans,render};
        try { exports.schedule_list(plans.length); }
        finally { scheduleList = previous; active = previousString; }
      },
      modal: exports.schedule_modal,
      bindModal(host) {
        const dismiss = matches => exports.schedule_modal_dismiss(matches,busy);
        if (host) {
          exports.schedule_modal_defaults();
          for (const selector of ['#cancel-task-schedule','#close-task-schedule-modal']) {
            document.querySelector(selector).addEventListener('click',() => dismiss(true));
          }
          host.addEventListener('click',event => dismiss(event.target === host));
        }
        document.addEventListener('keydown',event => {
          const key = String(event.key ?? '');
          withString(key,() => exports.schedule_modal_key(key.length,!document.querySelector('#task-schedule-modal')?.hidden,busy));
        });
      },
      load(plan) {
        const previous = scheduleFields;
        scheduleFields = plan;
        try { exports.schedule_load(Boolean(plan),Boolean(plan?.enabled ?? true)); }
        finally { scheduleFields = previous; }
      },
      readForm(plan) {
        const previousText = active, previousPayload = schedulePayload, previousError = scheduleError;
        schedulePayload = plan ? {id:plan.id,revision:plan.revision} : {};
        try {
          const valid = exports.schedule_read_form(Boolean(plan),availableTemplates.length);
          return valid ? schedulePayload : null;
        } finally { schedulePayload = previousPayload; scheduleError = previousError; active = previousText; }
      },
    },
    optionalNumberValid: (value,empty) => Boolean(exports.template_optional_number_valid(value,empty)),
    focusAuthEntry: exports.auth_focus_entry,
    authInput(field, password, confirmation) {
      withString(password, () => exports.auth_input(field, password.length, !!confirmation, password === confirmation));
    },
  };
})();

const backpackRun = workbenchRules.backpack;

function backpackGiftFilterNames() {
  return backpackRun.filterNames(String(get('backpack-gift-filter')?.value || ''));
}

function backpackCleanableGiftCount(inventory,giftNames) {
  return backpackRun.count(inventory?.gifts || [],giftNames || []);
}

function backpackAccountInput(account) {
  return {value:String(account.id),dataset:{windowName:account.name,groupName:account.groupName}};
}

function backpackCheckedAccounts() {
  return backpackRun.collectChecked(backpackQueriedAccounts,backpackInventories).map(backpackAccountInput);
}

function appendBackpackLog(message,error=false) { backpackRun.log(message,error); }

function syncBackpackCleanControls() {
  const groups = get('backpack-query-groups');
  backpackRun.controls(busy,!!groups,groups?.selectedOptions.length ?? 0,backpackCheckedAccounts().length);
}

function renderBackpackGroups() {
  const select = get('backpack-query-groups');
  if (!select) return;
  backpackRun.groupOptions(select,taskAccountCatalog);
  syncBackpackCleanControls();
}

function renderBackpackAccounts() { backpackRun.renderAccounts(); }

function renderBackpackRightPane() {
  const aggregate = backpackRun.inventory(backpackQueriedAccounts,backpackInventories);
  backpackRun.drawPane(aggregate,!!(get('backpack-aggregate-pane') && get('backpack-detail-pane')));
}

const checkBeijingTimeDeviation = workbenchRules.shell.refreshClock;
function updateCurrentUserMeta(patch) {
  currentUserInfo = {...(currentUserInfo || {}),...patch};
  workbenchRules.shell.accountMeta(currentUserInfo);
}
function showBrowserRuntimeStatus(available,detail,baseUrl = '') {
  workbenchRules.shell.showRuntimeStatus(available,detail,baseUrl);
}
function checkBrowserRuntime(toast = false,draft = false,force = false,silent = false) {
  return workbenchRules.shell.probe(toast,draft,force,silent);
}
function openView(view) { workbenchRules.shell.openView(view); }

function mountAuthPage() {
  const rules = workbenchRules;
  const {readRememberedLogin,writeRememberedLogin} = rules;
  Object.assign(globalThis,{
    readRememberedLogin,writeRememberedLogin,
    setAuthStatus: rules.setAuthStatus,
    setAuthMode: rules.switchAuthMode,
    clearRememberedPasswordOnly: rules.clearRememberedPassword,
    async restoreRememberedLogin(preserve = false) { await rules.restoreLogin(readRememberedLogin(),preserve); },
    focusAuthEntry: rules.focusAuthReady,
    showAuth(message = '',failed = false) { rules.showLogin(message,failed); },
  });
  if (get('auth-form')) rules.bindAuthControls();
}

function mountTemplatePage() {
  const dialog = workbenchRules.templateDialog, store = workbenchRules.templateStore;
  Object.assign(globalThis,{
    templateDialog:dialog, templateStore:store, templateRedBagTypes:dialog.catalog().types,
    defaultTemplateConfig:dialog.newDefaults, syncActiveTemplateCard:store.markCards,
    readTemplateCache:store.readCache, templateSessionGuard:store.guard,
    runTemplateAction:store.runAction, refreshTemplatesWithCache:store.refresh,
    syncTemplateWithRunning:store.syncRunning,
    validateTemplateConfig(config,id) { return dialog.validate(config,availableTemplates,id); },
    readStructuredTemplate() {
      try { return templateObject(JSON.parse(get('template-payload').value)); }
      catch { return null; }
    },
    updateTemplateActionState() { dialog.actions(busy,!!editingTemplate,availableTemplates.length); },
    resetTemplate:store.resetEditor,
    editTemplate(record) { store.open(record,false); },
    selectTemplate(record) { store.open(record,true); },
    rememberEditorInTemplate() { store.remember(readStructuredTemplate()); },
    templateValueChanged() { dialog.drawEditor(readStructuredTemplate(),!!get('template-lottery-fields')); },
    setTemplateField(config,key,value) { config[key] = {...templateObject(config[key]),value}; },
    updateStructuredTemplate(update) { dialog.editPayload(update,readStructuredTemplate()); },
    normalizeLoadedTemplates(rows) { return store.normalize(rows,availableTemplates,selectedTemplateId); },
    updateTemplateList(rows,fromRead=false) { store.updateList(rows,fromRead); },
    renderTemplates(rows) { availableTemplates = rows; store.displayList(rows.length); },
    openTemplateDialog(mode) { dialog.open(mode,busy,editingTemplate,dialog.isRedBag(readStructuredTemplate()?.taskType?.value)); },
    async confirmTemplateDialog(event) {
      event.preventDefault();
      const existing = editingTemplate;
      const submission = dialog.submitName(get('template-dialog-name').value,availableTemplates,existing,busy);
      if (submission) await dialog.writeName(submission.name,submission.token,existing);
    },
    duplicateCurrentTemplate() { void store.mutate(false); },
    deleteCurrentTemplate() { return store.mutate(true); },
    submitTemplateEditor(event) { event.preventDefault(); dialog.saveEditor(event.submitter); },
  });
  dialog.mount();
}

// Report entry points shared by the WebView and the Rust page lifecycle.
let historyQuery;
const historyView = workbenchRules.history;

function renderHistoryGroupOptions() {
  historyView.groups(get('history-groups'),taskAccountCatalog);
}

function resetHistory() { historyView.resetPage(); }

function currentHistoryFilter(page = 1) {
  return historyView.filter(page);
}

function renderHistoryHeaders() {
  return historyView.renderHeaders(get('history-thead'));
}

function historyGiftImage(url, giftName) {
  const img = ZUI.el('img', {
    className: 'gift-cell__icon',
    src: url,
    alt: giftName,
    attrs: { loading: 'lazy', referrerpolicy: 'no-referrer' },
    on: { error: () => img.replaceWith(ZUI.el('span', { className: 'gift-cell__fallback', text: '礼' })) },
  });
  return img;
}

function renderHistory(result, current = () => true) {
  historyView.render(result,current);
}

async function loadHistory(query = currentHistoryFilter(1)) {
  await historyView.load(query);
}

async function refreshStatisticsTab() {
  await historyView.refreshTab();
}

// Keep raw plan objects for IPC and DOM events. Rust owns selection, requests and page transitions.
let editingTaskSchedule;
let scheduleBrowserGroups = [];
let taskSchedulePlans = [];

function selectedScheduleBrowserGroupIds() {
  const host = document.querySelector('#task-schedule-browser-groups');
  return host ? Array.from(host.querySelectorAll('input:checked'),input => input.value) : [];
}

function renderScheduleBrowserGroupChoices(selected = selectedScheduleBrowserGroupIds()) {
  workbenchRules.scheduleEditor.groupChoices(scheduleBrowserGroups,taskAccountCatalog,selected);
}

function renderTaskSchedules(plans) { workbenchRules.scheduleEditor.renderList(plans); }
function editTaskSchedule(plan) { workbenchRules.scheduleEditor.editPage(plan); }
function openTaskScheduleEditorModal(plan) {
  workbenchRules.scheduleEditor.openEditor(plan);
}
function closeTaskScheduleEditorModal() { workbenchRules.scheduleEditor.modal(false); }
function refreshScheduleBrowserGroups() { return workbenchRules.scheduleEditor.refreshGroups(); }
function refreshTaskSchedules() { return workbenchRules.scheduleEditor.refreshPlans(); }
function resetTaskSchedulesView() { workbenchRules.scheduleEditor.resetPage(); }
