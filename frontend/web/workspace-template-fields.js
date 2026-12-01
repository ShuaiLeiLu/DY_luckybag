'use strict';

function syncTemplateMatchFields(config, showsOutcomeFilters, showsLottery) {
  const joinMode = config?.joinCountMode?.value === 'smart' ? 'smart' : 'fixed';
  get('template-join-count-mode-field').hidden = !showsOutcomeFilters;
  for (const input of document.querySelectorAll('input[name="template-join-count-mode"], input[name="template-red-join-count-mode"]')) {
    input.disabled = !showsOutcomeFilters;
    input.checked = input.value === joinMode;
  }
  for (const input of [get('template-room-account-limit'), get('template-red-room-account-limit')]) {
    input.value = String(templateRoomAccountLimit(config?.maxAccountsPerRoom));
    input.disabled = !showsOutcomeFilters || joinMode === 'smart';
  }
  const allowAdjustment = get('template-allow-adjustment');
  get('template-allow-adjustment-field').hidden = !showsOutcomeFilters;
  allowAdjustment.disabled = !showsOutcomeFilters;
  allowAdjustment.checked = config?.allowAdjustment?.enabled === true;
  const redAllowAdjustment = get('template-red-allow-adjustment');
  redAllowAdjustment.disabled = !showsOutcomeFilters;
  redAllowAdjustment.checked = config?.allowAdjustment?.enabled === true;
  const roomSelection = config?.selectLiveRoom?.value === 2 ? '2' : '1';
  get('template-room-selection-field').hidden = !showsOutcomeFilters;
  for (const input of document.querySelectorAll('input[name="template-room-selection"], input[name="template-red-room-selection"]')) {
    input.disabled = !showsOutcomeFilters;
    input.checked = input.value === roomSelection;
  }
  const priorityThousand = get('template-priority-thousand');
  get('template-priority-thousand-field').hidden = !showsLottery;
  priorityThousand.disabled = !showsLottery;
  priorityThousand.checked = config?.priorityOneThousand?.enabled === true;
}

function bindTemplateMatchFieldEvents() {
  for (const input of document.querySelectorAll('input[name="template-join-count-mode"], input[name="template-red-join-count-mode"]')) {
    input.addEventListener('change', event => {
      if (!event.currentTarget.checked) return;
      updateStructuredTemplate(config => setTemplateField(config, 'joinCountMode', event.currentTarget.value));
    });
  }
  for (const input of document.querySelectorAll('input[name="template-room-selection"], input[name="template-red-room-selection"]')) {
    input.addEventListener('change', event => {
      if (!event.currentTarget.checked) return;
      updateStructuredTemplate(config => setTemplateField(config, 'selectLiveRoom', Number(event.currentTarget.value)));
    });
  }
  get('template-allow-adjustment').addEventListener('change', event => {
    setTemplateFilter('allowAdjustment', 'enabled', event.currentTarget.checked);
  });
  get('template-priority-thousand').addEventListener('change', event => {
    setTemplateFilter('priorityOneThousand', 'enabled', event.currentTarget.checked);
  });
  get('template-red-allow-adjustment').addEventListener('change', event => {
    setTemplateFilter('allowAdjustment', 'enabled', event.currentTarget.checked);
  });
  for (const input of [get('template-room-account-limit'), get('template-red-room-account-limit')]) {
    input.addEventListener('change', event => {
      const limit = templateRoomAccountLimit(event.currentTarget.valueAsNumber);
      updateStructuredTemplate(config => setTemplateField(config, 'maxAccountsPerRoom', limit));
    });
  }
}
