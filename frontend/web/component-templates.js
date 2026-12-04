'use strict';

let templateDialogMode;
let templateDialogBusy = false;
const templateRedChoices = new Map();

function defaultTemplateConfig(kind = 'lottery') {
  const config = {
    taskModelVersion: 5,
    taskType: { value: kind, label: '任务类型（福袋、红包）' },
  };
  addMissingTemplateFields(config, redFilterDefaults);
  addMissingTemplateFields(config, redBagTemplateDefaults);
  addMissingTemplateFields(config, lotteryTemplateDefaults);
  addMissingTemplateFields(config, outcomeFilterDefaults);
  return config;
}

function validateTemplateConfig(config, currentId) {
  if (!config) return '模板配置无效';
  const kind = config.taskType?.value === 'redBag' ? 'redBag' : 'lottery';
  if (kind === 'lottery' && templateChoiceValue(config.lotteryRange) === 'custom') {
    const minVal = config.minAverageDiamond?.value;
    const maxVal = config.maxAverageDiamond?.value;
    if (minVal === '' || minVal == null || maxVal === '' || maxVal == null) {
      return '自定义福袋范围需要填写最小值和最大值';
    }
    const minN = Number(minVal);
    const maxN = Number(maxVal);
    if (!Number.isInteger(minN) || !Number.isInteger(maxN) || minN < 0 || maxN > 1000000) {
      return '自定义福袋范围必须在 0 至 1000000 钻之间';
    }
    if (minN > maxN) return '自定义福袋范围的最小值不能大于最大值';
  }
  if (kind === 'redBag') {
    if (config.redBagTotalDiamonds?.enabled) {
      const minT = config.redBagTotalDiamonds.value;
      const maxT = config.redBagTotalDiamonds.max;
      if (minT != null && minT !== '' && maxT != null && maxT !== '' && Number(minT) > Number(maxT)) {
        return '红包总价值范围的最小值不能大于最大值';
      }
    }
    if (config.redBagSingleAverageFilter?.enabled) {
      const minA = config.redBagSingleAverageFilter.value;
      const maxA = config.redBagSingleAverageFilter.max;
      if (minA != null && minA !== '' && maxA != null && maxA !== '' && Number(minA) > Number(maxA)) {
        return '红包单份均值范围的最小值不能大于最大值';
      }
    }
  }
  if (Number(config.cycleRestType?.value) === 3) {
    const restId = String(config.cycleRestTaskTemplateId?.value ?? '').trim();
    if (!restId) return '请选择“休息期间执行”的目标模板';
    const target = availableTemplates.find(t =>
      (String(t.id) === restId || t.reference === restId || t.aliases?.includes(restId)) && t.id !== currentId
    );
    if (!target) return '休息期间执行的目标模板不存在';
    const opposite = kind === 'redBag' ? 'lottery' : 'redBag';
    if (templateObject(target.payload)?.taskType?.value !== opposite) {
      return '休息期间执行的目标模板必须是相反任务类型';
    }
  }
  return '';
}

function readStructuredTemplate() {
  try { return templateObject(JSON.parse(get('template-payload').value)); }
  catch { return null; }
}

function activeTemplateSlot(config) {
  return config?.taskType?.value === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'fansClubOnly'
    ? 'paid' : 'free';
}

function updateTemplateActionState() {
  const hasTemplate = Boolean(editingTemplate);
  if (get('duplicate-template')) get('duplicate-template').disabled = busy || !hasTemplate;
  if (get('rename-template')) get('rename-template').disabled = busy || !hasTemplate;
  if (get('delete-template')) get('delete-template').disabled = busy || !hasTemplate || availableTemplates.length <= 1;
  if (get('save-template')) get('save-template').disabled = busy || !hasTemplate;
}

function syncActiveTemplateCard() {
  const list = get('template-list');
  if (!list) return;
  [...list.children].forEach((li, index) => {
    const tpl = availableTemplates[index];
    li.classList.toggle('is-active', Boolean(tpl && tpl.id === selectedTemplateId));
  });
}

function resetTemplate() {
  editingTemplate = undefined;
  selectedTemplateId = undefined;
  templateDirty = false;
  if (get('template-editor-title')) get('template-editor-title').textContent = '任务模板';
  if (get('template-payload')) get('template-payload').value = JSON.stringify(defaultTemplateConfig(), null, 2);
  templateValueChanged();
  updateTemplateActionState();
  syncActiveTemplateCard();
}

function editTemplate(template) {
  const savedCopy = JSON.parse(JSON.stringify(templateObject(template.savedPayload ?? template.payload) ?? defaultTemplateConfig()));
  const activeCopy = JSON.parse(JSON.stringify(templateObject(template.payload) ?? savedCopy));
  editingTemplate = { ...template, savedPayload: savedCopy, payload: activeCopy };
  selectedTemplateId = template.id;
  templateDirty = JSON.stringify(activeCopy) !== JSON.stringify(savedCopy);
  get('template-editor-title').textContent = template.name;
  get('template-payload').value = JSON.stringify(activeCopy, null, 2);
  templateValueChanged();
  updateTemplateActionState();
  syncActiveTemplateCard();
}

function rememberEditorInTemplate() {
  const config = readStructuredTemplate();
  if (!config || !editingTemplate) return;
  const savedPayload = editingTemplate.savedPayload ?? templateObject(editingTemplate.payload) ?? config;
  editingTemplate = { ...editingTemplate, savedPayload, payload: config };
  const index = availableTemplates.findIndex(template => template.id === editingTemplate.id);
  if (index >= 0) availableTemplates[index] = editingTemplate;
}

function selectTemplate(template) {
  if (busy) return;
  rememberEditorInTemplate();
  editTemplate(template);
}

function syncTemplateFilterInputs(config, inputs) {
  const master = templateObject(config[redTimeSwitch]);
  const timeEnabled = Boolean(master?.enabled);
  const isRed = config.taskType?.value === 'redBag';
  for (const [id, key, member] of inputs) {
    const input = get(id);
    if (!input) continue;
    const saved = templateObject(config[key]);
    const isRoundBudget = key === 'cycleSingleAccountDuration' || key === 'cycleParticipationCount';
    const isRestMinutes = key === 'cycleSingleAccountDurationRest' || key === 'cycleParticipationCountRest';
    const splitRound = isRoundBudget && config.taskType?.value === 'lottery' &&
      templateChoiceValue(config.lotteryBagScope) === 'all';
    const isLotteryTimeBound = lotteryTimeBounds.includes(key);
    const isRedTimeBound = redTimeBounds.includes(key);
    const timingSwitch = timingFieldSwitches[key];
    const enabled = isRestMinutes ? true
      : timingSwitch ? Boolean(config[timingSwitch]?.enabled)
      : isLotteryTimeBound ? Boolean(config[lotteryTimeSwitch]?.enabled)
      : key === redTimeSwitch || isRedTimeBound ? timeEnabled
      : isRoundBudget && !isRed ? saved?.enabled === true : Boolean(saved?.enabled);
    input.disabled = member !== 'enabled' && !enabled;
    if (member === 'enabled') input.checked = enabled;
    else {
      const readMember = member === 'free' && isRoundBudget && !splitRound ? activeTemplateSlot(config) : member;
      let stored = (saved ?? templateFilterDefaults[key])[readMember];
      if (key === 'smallMiniMumPackageSize' && stored === undefined) stored = saved?.value ?? 2;
      const legacyBound = afterDrawLegacyBounds[key];
      const raw = legacyBound !== undefined && config.afterDrawWaitDuration && !(Number(saved?.[readMember]) > 0)
        ? legacyBound : stored;
      const value = key === 'secondInspect' && !(Number(raw) > 0) ? saved?.value ?? raw : raw;
      const text = displayOptionalTemplateNumber(value);
      input.value = text === '' || !lotteryProbabilityFields.has(key) ? text : String(Math.round(Number(text) * 100));
    }
  }
}

function syncLotteryRange(config) {
  const saved = templateChoiceValue(config.lotteryRange);
  const range = ['small', 'large', 'custom'].includes(saved) ? saved : 'all';
  get('template-lottery-range').value = range;
  for (const btn of document.querySelectorAll('[data-lottery-range]')) {
    const active = btn.dataset.lotteryRange === range;
    btn.classList.toggle('is-active', active);
    btn.setAttribute('aria-pressed', String(active));
  }
  get('template-lottery-average-fields').hidden = range !== 'custom';
  for (const [id, key] of [['template-lottery-average-min', 'minAverageDiamond'], ['template-lottery-average-max', 'maxAverageDiamond']]) {
    const field = templateObject(config[key]) ?? lotteryTemplateDefaults[key];
    get(id).value = displayOptionalTemplateNumber(field.value);
  }
}

function syncLotteryScope(config) {
  const scope = templateChoiceValue(config.lotteryBagScope);
  get('template-lottery-scope-free').checked = scope !== 'fansClubOnly';
  get('template-lottery-scope-paid').checked = scope !== 'freeOnly';
}

function syncRedBagTypes(config) {
  const saved = selectedRedBagSubtypes(config);
  const selected = saved.length ? saved : templateRedBagTypes.diamond;
  for (const [type, { checkbox }] of templateRedChoices) checkbox.checked = selected.includes(type);
}

function normalizedPattern(value) {
  return String(value ?? '').replace(/免费/g, 'F').replace(/付费/g, 'P').replace(/免/g, 'F').replace(/付/g, 'P')
    .toUpperCase().replace(/[^FP]/g, '').slice(0, 32);
}

function renderTemplatePatternPreview() {
  const preview = get('template-lottery-pattern-preview');
  const pattern = normalizedPattern(get('template-lottery-pattern').value);
  const groups = [];
  for (let index = 0; index < pattern.length;) {
    const key = pattern[index];
    let size = 0;
    while (index + size < pattern.length && pattern[index + size] === key) size++;
    groups.push(`${size} ${key === 'F' ? '免' : '付'}`);
    index += size;
  }
  preview.hidden = !pattern;
  preview.textContent = pattern ? `执行顺序：${groups.slice(0, 8).join(' → ')}${groups.length > 8 ? ' → …' : ''} → 循环` : '';
}

function syncTemplateMix(config) {
  const kind = config.taskType?.value;
  const scope = templateChoiceValue(config.lotteryBagScope);
  const duration = templateObject(config.cycleSingleAccountDuration);
  const count = templateObject(config.cycleParticipationCount);
  const shown = kind === 'lottery' && scope === 'all' &&
    (duration?.enabled !== false || count?.enabled !== false);
  get('template-lottery-mix-fields').hidden = !shown;
  if (!shown) return;
  const strategy = templateChoiceValue(config.bagMixStrategy);
  const selected = ['paidFirst', 'ratio', 'pattern'].includes(strategy) ? strategy : 'freeFirst';
  get('template-lottery-strategy').value = selected;
  get('template-lottery-pattern-fields').hidden = selected !== 'pattern';
  const ratioNote = get('template-lottery-ratio-note');
  if (ratioNote) {
    ratioNote.hidden = selected !== 'ratio';
    ratioNote.textContent = count?.enabled === false
      ? '每次参与随机抽免费/付费，两类时长各自封顶'
      : '按上面免费和付费额度随机打乱';
  }
  const pattern = templateChoiceValue(config.bagMixPattern);
  get('template-lottery-pattern').value = typeof pattern === 'string' ? pattern : lotteryTemplateDefaults.bagMixPattern.value;
  renderTemplatePatternPreview();
  if (selected !== 'pattern') get('template-lottery-pattern-preview').hidden = true;
}

function syncRestTemplate(config) {
  const mode = Number(config.cycleRestType?.value) === 3 ? '3' : Number(config.cycleRestType?.value) === 1 ? '1' : '2';
  const radio = document.querySelector(`input[name="template-rest-type"][value="${mode}"]`);
  if (radio) radio.checked = true;
  const kind = config.taskType?.value;
  get('template-rest-opposite-label').textContent = kind === 'redBag' ? '抢福袋代替休息' : '抢红包代替休息';
  const shown = mode === '3';
  get('template-rest-choice').hidden = !shown;
  const select = get('template-rest-template');
  select.disabled = !shown;
  if (!shown) return;
  const selected = String(config.cycleRestTaskTemplateId?.value ?? '');
  const opposite = kind === 'redBag' ? 'lottery' : 'redBag';
  const choices = availableTemplates.filter(template => templateObject(template.payload)?.taskType?.value === opposite);
  const match = choices.find(template => String(template.id) === selected)
    ?? choices.find(template => template.reference === selected || template.aliases?.includes(selected));
  const options = choices.map(template => {
    const icon = opposite === 'redBag' ? '红包 · ' : '福袋 · ';
    return new Option(`${icon}${template.name}`, String(template.id));
  });
  if (selected && !match) options.push(new Option('模板不可用', selected));
  select.replaceChildren(new Option('请选择相反任务模板', ''), ...options);
  select.value = match ? String(match.id) : selected;
  if (get('jump-rest-template')) get('jump-rest-template').disabled = !match;
}

function templateValueChanged() {
  const config = readStructuredTemplate();
  if (!get('template-lottery-fields')) return;
  const kind = config?.taskType?.value === 'redBag' ? 'redBag' : config?.taskType?.value === 'lottery' ? 'lottery' : '';
  const showsFilters = kind === 'lottery' || kind === 'redBag';
  get('template-lottery-fields').hidden = kind !== 'lottery';
  get('template-red-fields').hidden = kind !== 'redBag';
  get('template-lottery-participation').hidden = kind !== 'lottery';
  get('template-red-participation').hidden = kind !== 'redBag';
  get('template-filter-title').textContent = kind === 'redBag' ? '红包筛选' : '福袋筛选';
  const filterDesc = get('template-filter-description');
  filterDesc.hidden = kind !== 'redBag';
  filterDesc.textContent = kind === 'redBag' ? '至少选一种，支持多种' : '';
  get('template-participation-title').textContent = '参与规则';
  const partDesc = get('template-participation-description');
  partDesc.hidden = kind !== 'redBag';
  partDesc.textContent = kind === 'redBag' ? '红包参与、消耗与开奖后行为' : '';
  get('template-round-fields').hidden = !showsFilters;
  get('template-outcome-filters').hidden = !showsFilters;
  get('template-outcome-filters').disabled = !showsFilters;
  get('template-account-limits').hidden = !showsFilters;
  get('template-account-limits').disabled = !showsFilters;
  get('template-allow-adjustment-field').hidden = !showsFilters;
  get('template-join-count-mode-field').hidden = !showsFilters;
  get('template-room-selection-field').hidden = !showsFilters;
  if (!config) return;
  syncTemplateMatchFields(config, showsFilters, kind === 'lottery');
  syncTemplateFilterInputs(config, roundFilterInputs);
  syncTemplateFilterInputs(config, activityTimingInputs);
  syncTemplateFilterInputs(config, outcomeFilterInputs);
  syncRestTemplate(config);
  syncTemplateMix(config);

  const splitRound = kind === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'all';
  if (splitRound) {
    const strategy = templateChoiceValue(config.bagMixStrategy);
    get('template-round-summary').textContent = strategy === 'paidFirst'
      ? '先付费后免费：付费额度用完转免费，两类都用完即结束本轮'
      : strategy === 'ratio' || strategy === 'pattern'
        ? '按所选节奏交替执行：某一类额度用尽后自动退出，两类都用完即结束本轮'
        : '先免费后付费：免费额度用完转付费，两类都用完即结束本轮';
  } else {
    get('template-round-summary').textContent = '任一条件先达到即结束本轮，并使用该条件对应的休息时间；休息时间为 0 时不休息';
  }
  get('template-round-duration-paid').hidden = !splitRound;
  get('template-round-count-paid').hidden = !splitRound;
  get('template-round-duration-label').textContent = activeTemplateSlot(config) === 'paid' ? '付费' : '免费';
  get('template-round-count-label').textContent = activeTemplateSlot(config) === 'paid' ? '付费' : '免费';
  if (kind === 'lottery') {
    syncLotteryRange(config);
    syncLotteryScope(config);
    syncTemplateFilterInputs(config, lotteryFilterInputs);
  } else if (kind === 'redBag') {
    syncRedBagTypes(config);
    syncTemplateFilterInputs(config, redFilterInputs);
    syncTemplateFilterInputs(config, redActivityTimingInputs);
  }
}

function setTemplateField(config, key, value) {
  config[key] = { ...templateObject(config[key]), value };
}

function updateStructuredTemplate(update) {
  const config = readStructuredTemplate();
  if (!config) return;
  update(config);
  get('template-payload').value = JSON.stringify(config, null, 2);
  templateDirty = true;
  templateValueChanged();
}

function setTemplateFilter(key, member, value) {
  updateStructuredTemplate(config => {
    const current = templateObject(config[key]) ?? templateFilterDefaults[key];
    config[key] = { ...current, [member]: value };
    if (key === 'cycleSingleAccountDurationRest' || key === 'cycleParticipationCountRest') config[key].enabled = true;
    if (key === redTimeSwitch && value) {
      for (const bound of redTimeBounds) if (config[bound] === undefined) config[bound] = { ...redFilterDefaults[bound] };
    }
    if (key === lotteryTimeSwitch && value) {
      for (const bound of lotteryTimeBounds) if (config[bound] === undefined) config[bound] = { ...lotteryBudgetDefaults[bound] };
    }
    if (key === 'beforeJoinWait' && value) addMissingTemplateFields(config, beforeJoinDefaults);
    if (key === 'preciseSecondJoin' && value) addMissingTemplateFields(config, preciseJoinDefaults);
  });
}

function readTemplateCache() {
  if (!templateCacheKey) return [];
  try {
    const templates = JSON.parse(localStorage.getItem(templateCacheKey));
    return Array.isArray(templates) ? templates.filter(template =>
      Number.isSafeInteger(template?.id) && template.id > 0 &&
      typeof template.name === 'string' && Number.isSafeInteger(template.revision) && template.revision > 0 &&
      Object.hasOwn(template, 'payload')) : [];
  } catch { return []; }
}

function normalizeLoadedTemplates(templates) {
  return templates.map(tpl => {
    const existing = availableTemplates.find(item => item.id === tpl.id);
    const savedPayload = JSON.parse(JSON.stringify(templateObject(tpl.payload) ?? defaultTemplateConfig()));
    if (existing && templateDirty && selectedTemplateId === tpl.id) {
      return { ...tpl, savedPayload, payload: existing.payload };
    }
    return { ...tpl, savedPayload, payload: JSON.parse(JSON.stringify(savedPayload)) };
  });
}

function updateTemplateList(templates) {
  renderTemplates(normalizeLoadedTemplates(templates));
  if (!templateCacheKey) return;
  try { localStorage.setItem(templateCacheKey, JSON.stringify(templates)); } catch { /* ignore */ }
}

async function loadTemplates() {
  const key = templateCacheKey;
  const templates = await invoke('listTemplates');
  if (authenticated && templateCacheKey === key) updateTemplateList(templates);
}

async function refreshTemplatesWithCache() {
  try { await loadTemplates(); return true; }
  catch (error) { if (!authenticated || !availableTemplates.length) throw error; return false; }
}

function templateListSubtitle(template) {
  const config = templateObject(template.payload) ?? {};
  const kind = config.taskType?.value;
  if (kind === 'lottery') return { all: '全部', small: '小包', large: '大包', custom: '自定义' }[config.lotteryRange?.value] || '全部';
  if (kind === 'redBag') {
    const types = selectedRedBagSubtypes(config);
    if (types.length === 0) return '钻石红包';
    if (types.length > 1) return `多选${types.length}种`;
    return testRedBagLabels[types[0]] || '红包';
  }
  return '未设置';
}

function renderTemplates(templates) {
  availableTemplates = templates;
  if (!templates.some(template => template.id === selectedTemplateId)) selectedTemplateId = templates[0]?.id;
  if (typeof syncTestBagStartChoices === 'function') syncTestBagStartChoices();
  const rows = templates.map(template => {
    const isRed = templateObject(template.payload)?.taskType?.value === 'redBag';
    return ZUI.el('li', {}, ZUI.el('button', {
      type: 'button',
      className: 'template-card',
      dataset: { templateId: String(template.id) },
      on: { click: () => selectTemplate(template) },
    },
      ZUI.el('span', { className: 'template-card__icon', text: isRed ? '红包' : '福袋' }),
      ZUI.el('span', { className: 'template-card__name', text: template.name }),
      ZUI.el('span', { className: 'template-card__subtitle', text: templateListSubtitle(template) })
    ));
  });
  get('template-list').replaceChildren(...rows);
  get('template-empty').hidden = rows.length !== 0;
  get('template-empty').textContent = rows.length === 0 ? '暂无任务模板' : '';
  const selected = templates.find(template => template.id === selectedTemplateId);
  if (selected) {
    if (!editingTemplate || editingTemplate.id !== selected.id) editTemplate(selected);
    else {
      editingTemplate = { ...selected, payload: readStructuredTemplate() ?? selected.payload };
      get('template-editor-title').textContent = selected.name;
    }
  } else resetTemplate();
  updateTemplateActionState();
  syncActiveTemplateCard();
  if (typeof syncAccountWorkspaceView === 'function') syncAccountWorkspaceView();
}

async function syncTemplateWithRunning(saved) {
  try {
    const result = await invoke('syncLiveTemplate', { templateId: saved.id, boundTemplateRevision: saved.revision });
    if ((result.updated?.length || result.queued?.length) && typeof refreshLiveLotteryTask === 'function') {
      void refreshLiveLotteryTask();
    }
    return { result };
  } catch (error) { return { error: error.message }; }
}

function setDialogTaskType(kind) {
  get('template-dialog-type').value = kind;
  for (const btn of document.querySelectorAll('[data-dialog-task-type]')) {
    const active = btn.dataset.dialogTaskType === kind;
    btn.classList.toggle('is-active', active);
    btn.setAttribute('aria-pressed', String(active));
  }
}

function updateTemplateDialogCount() {
  const val = get('template-dialog-name')?.value ?? '';
  if (get('template-dialog-name-count')) get('template-dialog-name-count').textContent = `${val.length} / 30`;
  if (get('template-dialog-confirm')) get('template-dialog-confirm').disabled = templateDialogBusy || !val.trim();
}

function openTemplateDialog(mode) {
  if (busy || !['create', 'rename'].includes(mode)) return;
  if (mode === 'rename' && !editingTemplate) return;
  templateDialogMode = mode;
  const creating = mode === 'create';
  get('template-dialog-title').textContent = creating ? '新建任务模板' : '重命名任务模板';
  get('template-dialog-type-field').hidden = !creating;
  setDialogTaskType(readStructuredTemplate()?.taskType?.value === 'redBag' ? 'redBag' : 'lottery');
  get('template-dialog-name').value = creating ? '' : editingTemplate.name;
  updateTemplateDialogCount();
  get('template-dialog').hidden = false;
  const name = get('template-dialog-name');
  name.focus();
  if (!creating) name.select();
}

function closeTemplateDialog() {
  if (templateDialogBusy) return;
  templateDialogMode = undefined;
  if (get('template-dialog')) get('template-dialog').hidden = true;
  if (get('template-dialog-name')) get('template-dialog-name').value = '';
  updateTemplateDialogCount();
}

function templateNameExists(name, exceptID) {
  return availableTemplates.some(template => template.name === name && template.id !== exceptID);
}

async function confirmTemplateDialog(event) {
  event.preventDefault();
  if (templateDialogBusy) return;
  const name = Array.from(get('template-dialog-name').value.trim()).slice(0, 30).join('');
  if (!name) { showToast('请输入模板名称', true); get('template-dialog-name').focus(); return; }
  const mode = templateDialogMode;
  const existing = editingTemplate;
  if (templateNameExists(name, mode === 'rename' ? existing?.id : undefined)) {
    showToast('任务模板名称不能重复', true);
    get('template-dialog-name').focus();
    return;
  }
  templateDialogBusy = true;
  try {
    await run(get('template-dialog-confirm'), null, async () => {
      const cacheKey = templateCacheKey;
      if (mode === 'create') {
        const kind = get('template-dialog-type').value === 'redBag' ? 'redBag' : 'lottery';
        const config = defaultTemplateConfig(kind);
        if (kind === 'redBag') {
          setTemplateField(config, 'redBagSubTypes', [...templateRedBagTypes.diamond]);
          setTemplateField(config, 'redBagRange', 'diamond');
        }
        const saved = await invoke('saveTemplate', { name, payload: config });
        if (!authenticated || templateCacheKey !== cacheKey) return;
        const confirmed = { ...saved, savedPayload: config };
        selectedTemplateId = confirmed.id;
        updateTemplateList([...availableTemplates, confirmed]);
        editTemplate(availableTemplates.find(template => template.id === confirmed.id) ?? confirmed);
        showToast('任务模板已创建');
      } else if (mode === 'rename' && existing) {
        const savedConfig = existing.savedPayload ?? templateObject(existing.payload);
        if (!savedConfig) throw new Error('当前模板内容无效。');
        const unsavedDraft = readStructuredTemplate();
        const wasDirty = templateDirty;
        const saved = await invoke('saveTemplate', { id: existing.id, revision: existing.revision, name, payload: savedConfig });
        if (!authenticated || templateCacheKey !== cacheKey) return;
        const confirmed = { ...existing, ...saved, savedPayload: savedConfig, payload: wasDirty && unsavedDraft ? unsavedDraft : savedConfig };
        selectedTemplateId = confirmed.id;
        updateTemplateList(availableTemplates.map(template => template.id === confirmed.id ? confirmed : template));
        editTemplate(confirmed);
        const sync = await syncTemplateWithRunning(confirmed);
        if (!authenticated || templateCacheKey !== cacheKey) return;
        if (sync.error) showToast(`任务模板已重命名，运行窗口同步失败：${sync.error}`, true);
        else showToast('任务模板已重命名');
      }
      templateDialogBusy = false;
      closeTemplateDialog();
    });
  } finally {
    templateDialogBusy = false;
    updateTemplateDialogCount();
  }
}

function duplicateCurrentTemplate() {
  if (busy || !editingTemplate) return;
  rememberEditorInTemplate();
  const source = editingTemplate;
  void run(get('duplicate-template'), null, async () => {
    const cacheKey = templateCacheKey;
    const copied = await invoke('duplicateTemplate', { id: source.id, name: `${source.name} 副本` });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    selectedTemplateId = copied.id;
    updateTemplateList([...availableTemplates, copied]);
    editTemplate(availableTemplates.find(template => template.id === copied.id) ?? copied);
    showToast('任务模板已复制');
  });
}

async function deleteCurrentTemplate() {
  if (busy || !editingTemplate) return;
  if (availableTemplates.length <= 1) { showToast('至少需要保留一个任务模板', true); return; }
  const source = editingTemplate;
  const confirmed = await ZUI.confirm({
    title: '删除任务模板',
    content: `确定删除“${source.name}”吗？已绑定窗口会自动改用第一个模板。`,
    okText: '删除',
    cancelText: '取消',
    danger: true,
  });
  if (!confirmed) return;
  void run(get('delete-template'), null, async () => {
    const cacheKey = templateCacheKey;
    await invoke('deleteTemplate', { id: source.id });
    if (!authenticated || templateCacheKey !== cacheKey) return;
    const deletedRefs = new Set([String(source.id), source.reference, ...(source.aliases ?? [])].filter(Boolean));
    const remaining = availableTemplates.filter(template => template.id !== source.id).map(tpl => {
      const next = { ...tpl };
      for (const field of ['payload', 'savedPayload']) {
        const obj = templateObject(next[field]);
        if (obj && deletedRefs.has(String(obj.cycleRestTaskTemplateId?.value ?? ''))) {
          next[field] = { ...obj, cycleRestTaskTemplateId: { ...obj.cycleRestTaskTemplateId, value: '' } };
        }
      }
      return next;
    });
    if (typeof replaceDeletedTaskWindowTemplate === 'function') replaceDeletedTaskWindowTemplate(source.id, remaining[0]?.id);
    selectedTemplateId = remaining[0]?.id;
    updateTemplateList(remaining);
    if (remaining[0]) editTemplate(remaining[0]);
    showToast('任务模板已删除');
  });
}

(function bindTemplatesView() {
  const host = get('templates');
  if (!host) return;
  window.mountTemplatesDom(host, {
    onCreate: () => openTemplateDialog('create'),
    onDuplicate: duplicateCurrentTemplate,
    onRename: () => openTemplateDialog('rename'),
    onDelete: deleteCurrentTemplate,
    onRangeChange: val => updateStructuredTemplate(config => {
      setTemplateField(config, 'lotteryRange', val);
      addMissingTemplateFields(config, lotteryTemplateDefaults);
    }),
    onDialogTypeChange: setDialogTaskType,
    onDialogClose: closeTemplateDialog,
  });

  for (const input of document.querySelectorAll('[data-red-subtype]')) {
    const type = input.dataset.redSubtype;
    templateRedChoices.set(type, { checkbox: input, label: input.closest('label') });
    input.addEventListener('change', () => updateStructuredTemplate(config => {
      const current = selectedRedBagSubtypes(config);
      const next = input.checked ? [...new Set([...current, type])] : current.filter(item => item !== type);
      if (next.length === 0) { input.checked = true; return; }
      setTemplateField(config, 'redBagSubTypes', next);
      setTemplateField(config, 'redBagRange', templateRedRange(config, next));
    }));
  }

  get('refresh-templates').addEventListener('click', async () => {
    if (templateDirty) {
      const confirmed = await ZUI.confirm({
        title: '刷新任务模板',
        content: '当前模板有未保存的修改，刷新会以服务端为准、丢弃这些修改，确定继续吗？',
        okText: '继续刷新',
        cancelText: '取消',
      });
      if (!confirmed) return;
    }
    templateDirty = false;
    void run(get('refresh-templates'), null, async () => {
      if (!await refreshTemplatesWithCache()) { showToast('模板同步失败，当前使用本地缓存', true); return; }
      if (editingTemplate) {
        const selected = availableTemplates.find(template => template.id === editingTemplate.id) ?? availableTemplates[0];
        if (selected) editTemplate(selected);
        else resetTemplate();
      }
      showToast('模板列表已更新');
    });
  });

  get('template-dialog-name').addEventListener('input', updateTemplateDialogCount);
  get('template-dialog-form').addEventListener('submit', event => void confirmTemplateDialog(event));
  document.addEventListener('keydown', event => { if (event.key === 'Escape' && !get('template-dialog').hidden) closeTemplateDialog(); });
  get('template-payload').addEventListener('input', () => { templateDirty = true; templateValueChanged(); });

  for (const input of document.querySelectorAll('#template-lottery-scope-free, #template-lottery-scope-paid')) {
    input.addEventListener('change', event => {
      const free = get('template-lottery-scope-free').checked;
      const paid = get('template-lottery-scope-paid').checked;
      if (!free && !paid) { event.currentTarget.checked = true; return; }
      updateStructuredTemplate(config => setTemplateField(config, 'lotteryBagScope', free && paid ? 'all' : paid ? 'fansClubOnly' : 'freeOnly'));
    });
  }
  for (const [id, key] of [['template-lottery-average-min', 'minAverageDiamond'], ['template-lottery-average-max', 'maxAverageDiamond']]) {
    get(id).addEventListener('change', event => updateStructuredTemplate(config => {
      const raw = event.currentTarget.value.trim();
      const value = raw === '' ? '' : Math.max(0, Math.min(1000000, Math.round(Number(raw))));
      config[key] = { ...lotteryTemplateDefaults[key], ...templateObject(config[key]), value };
    }));
  }
  get('template-lottery-strategy').addEventListener('change', event => updateStructuredTemplate(config => setTemplateField(config, 'bagMixStrategy', event.currentTarget.value)));
  get('template-lottery-pattern').addEventListener('input', renderTemplatePatternPreview);
  get('template-lottery-pattern').addEventListener('change', event => updateStructuredTemplate(config => setTemplateField(config, 'bagMixPattern', normalizedPattern(event.currentTarget.value) || 'FFFP')));
  for (const input of document.querySelectorAll('input[name="template-rest-type"]')) {
    input.addEventListener('change', event => {
      if (!event.currentTarget.checked) return;
      updateStructuredTemplate(config => {
        config.cycleRestType = { ...outcomeFilterDefaults.cycleRestType, ...templateObject(config.cycleRestType), value: Number(event.currentTarget.value) };
      });
    });
  }
  get('template-rest-template').addEventListener('change', event => updateStructuredTemplate(config => {
    config.cycleRestTaskTemplateId = { ...outcomeFilterDefaults.cycleRestTaskTemplateId, ...templateObject(config.cycleRestTaskTemplateId), value: event.currentTarget.value };
  }));
  get('jump-rest-template')?.addEventListener('click', () => {
    const id = Number(get('template-rest-template').value);
    const target = availableTemplates.find(item => item.id === id);
    if (target && !busy) selectTemplate(target);
  });

  for (const [id, key, member] of [
    ...redFilterInputs, ...redActivityTimingInputs, ...lotteryFilterInputs, ...roundFilterInputs,
    ...outcomeFilterInputs, ...activityTimingInputs,
  ]) {
    const inputEl = get(id);
    if (!inputEl) continue;
    inputEl.addEventListener('change', event => {
      const input = event.currentTarget;
      let value = member === 'enabled' ? input.checked : Number.isFinite(input.valueAsNumber) ? input.valueAsNumber : null;
      if (member !== 'enabled' && lotteryProbabilityFields.has(key)) value = value === null ? 0 : Math.min(99, Math.max(1, value)) / 100;
      const config = readStructuredTemplate();
      const splitRound = config?.taskType?.value === 'lottery' && templateChoiceValue(config.lotteryBagScope) === 'all';
      const target = member === 'free' && (key === 'cycleSingleAccountDuration' || key === 'cycleParticipationCount') && !splitRound
        ? activeTemplateSlot(config) : member;
      setTemplateFilter(key, target, value);
    });
  }
  bindTemplateMatchFieldEvents();

  get('template-form').addEventListener('submit', event => {
    event.preventDefault();
    if (!editingTemplate) { showToast('请先选择一个任务模板', true); return; }
    const config = readStructuredTemplate();
    const validationError = validateTemplateConfig(config, editingTemplate.id);
    if (validationError) { showToast(validationError, true); return; }
    const submit = event.submitter ?? get('save-template');
    void run(submit, null, async () => {
      const cacheKey = templateCacheKey;
      const existing = editingTemplate;
      const saved = await invoke('saveTemplate', { id: existing.id, revision: existing.revision, name: existing.name, payload: config });
      if (!authenticated || templateCacheKey !== cacheKey) return;
      const confirmed = { ...existing, ...saved, savedPayload: config, payload: config };
      templateDirty = false;
      selectedTemplateId = confirmed.id;
      updateTemplateList(availableTemplates.map(template => template.id === confirmed.id ? confirmed : template));
      editTemplate(availableTemplates.find(template => template.id === confirmed.id) ?? confirmed);
      void invoke('setValue', { key: 'douyin_lottery_config', value: config }).catch(() => {});
      const sync = await syncTemplateWithRunning(confirmed);
      if (!authenticated || templateCacheKey !== cacheKey) return;
      await refreshTemplatesWithCache();
      if (!authenticated || templateCacheKey !== cacheKey) return;
      if (sync.error) { showToast(`模板已保存，运行窗口同步失败：${sync.error}`, true); return; }
      const updated = sync.result?.updated?.length ?? 0;
      showToast(`任务模板保存成功${updated > 0 ? `，已同步 ${updated} 个任务窗口` : ''}`);
    });
  });

  ZApp.registerReset(() => {
    get('template-list')?.replaceChildren();
    availableTemplates = [];
    selectedTemplateId = undefined;
    if (typeof syncTestBagStartChoices === 'function') syncTestBagStartChoices();
    if (get('template-empty')) get('template-empty').hidden = true;
    closeTemplateDialog();
    resetTemplate();
  });
})();
