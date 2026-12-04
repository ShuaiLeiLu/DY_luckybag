'use strict';

window.mountTemplatesDom = function mountTemplatesDom(host, handlers) {
  const { el, Button, IconButton, SegmentedControl, Checkbox, Radio, GroupBox, ModalSheet } = ZUI;

  const num = (id, ariaLabel, { min = '0', max, step = '1', placeholder, value, wide = false } = {}) =>
    el('input', {
      id,
      type: 'number',
      min,
      max,
      step,
      placeholder,
      value,
      className: `config-number${wide ? ' config-number--wide' : ''}`,
      attrs: { 'aria-label': ariaLabel },
    });
  const row = (children, extraClass = '', opts = {}) =>
    el('div', { className: `mac-form-row config-row ${extraClass}`.trim(), ...opts }, ...children);
  const checkRow = (checkId, text, children = [], opts = {}) =>
    row([Checkbox({ id: checkId, label: text, className: 'config-row__check' }), ...children], opts.extraClass || '', opts);
  const rangeRow = (checkId, text, minId, minLabel, maxId, maxLabel, unit, opts = {}) =>
    checkRow(checkId, text, [
      num(minId, minLabel, opts),
      el('span', { className: 'config-row__unit', text: '至' }),
      num(maxId, maxLabel, opts),
      el('span', { className: 'config-row__unit', text: unit }),
    ]);

  const filterSection = GroupBox({
    title: '福袋筛选',
    titleId: 'template-filter-title',
    description: '',
    descriptionId: 'template-filter-description',
    rows: [
      el('div', { id: 'template-lottery-fields' },
        row([
          el('span', { className: 'config-row__label', text: '福袋范围' }),
          SegmentedControl({
            ariaLabel: '福袋范围',
            datasetKey: 'lotteryRange',
            value: 'all',
            items: [
              { value: 'all', label: '全部' },
              { value: 'small', label: '小包' },
              { value: 'large', label: '大包' },
              { value: 'custom', label: '自定义' },
            ],
            onChange: handlers.onRangeChange,
          }),
          el('input', { id: 'template-lottery-range', type: 'hidden', value: 'all' }),
        ]),
        row([
          el('span', { className: 'config-row__label', text: '福袋类型' }),
          Checkbox({ id: 'template-lottery-scope-free', label: '免费' }),
          Checkbox({ id: 'template-lottery-scope-paid', label: '付费（粉丝团）' }),
        ]),
        row([
          el('span', { className: 'config-row__label', text: '平均钻石范围' }),
          num('template-lottery-average-min', '最小平均钻石', { max: '1000000' }),
          el('span', { className: 'config-row__unit', text: '至' }),
          num('template-lottery-average-max', '最大平均钻石', { max: '1000000' }),
          el('span', { className: 'config-row__unit', text: '钻' }),
        ], '', { id: 'template-lottery-average-fields', hidden: true }),
        el('fieldset', { id: 'template-lottery-match', className: 'config-fieldset' },
          el('legend', { className: 'sr-only', text: '福袋筛选' }),
          checkRow('template-lottery-hit-enabled', '初筛概率大于', [
            num('template-lottery-hit-min', '最低初筛概率（%）', { min: '1', max: '99' }),
            el('span', { className: 'config-row__unit', text: '%' }),
          ]),
          checkRow('template-lottery-online-enabled', '在线人数少于', [
            num('template-lottery-online-max', '最多在线人数', { wide: true }),
            el('span', { className: 'config-row__unit', text: '人' }),
          ]),
          rangeRow('template-lottery-remain-enabled', '剩余时间范围',
            'template-lottery-remain-min', '最短剩余时间（秒）',
            'template-lottery-remain-max', '最长剩余时间（秒）', '秒'),
          checkRow('template-lottery-lucky-enabled', '福袋包数不少于', [
            el('span', { className: 'inline-pair' },
              el('span', { className: 'config-row__inline-label', text: '免费' }),
              num('template-lottery-lucky-free', '免费最少包数')
            ),
            el('span', { className: 'inline-pair' },
              el('span', { className: 'config-row__inline-label', text: '付费' }),
              num('template-lottery-lucky-paid', '付费最少包数'),
              el('span', { className: 'config-row__unit', text: '包' })
            ),
          ])
        ),
        checkRow('template-allow-adjustment', '无完全匹配时允许调剂', [], { id: 'template-allow-adjustment-field' }),
        row([
          el('span', { className: 'config-row__label', text: '同直播间进房人数' }),
          Radio({ id: 'template-join-count-mode-smart', name: 'template-join-count-mode', value: 'smart', label: '智能选择' }),
          el('span', { className: 'inline-pair' },
            Radio({ id: 'template-join-count-mode-fixed', name: 'template-join-count-mode', value: 'fixed', label: '固定人数' }),
            num('template-room-account-limit', '同直播间最多账号数', { min: '1', max: '20', value: '1' })
          ),
        ], '', { id: 'template-join-count-mode-field' }),
        row([
          el('span', { className: 'config-row__label', text: '直播间筛选' }),
          Radio({ id: 'template-room-selection-value', name: 'template-room-selection', value: '1', label: '总价值优先' }),
          Radio({ id: 'template-room-selection-smart', name: 'template-room-selection', value: '2', label: '智能筛选' }),
        ], '', { id: 'template-room-selection-field' })
      ),
      el('div', { id: 'template-red-fields', hidden: true },
        row([
          el('span', { className: 'config-row__label', text: '红包范围' }),
          el('fieldset', { id: 'template-red-subtypes', className: 'red-bag-subtype-grid' },
            el('legend', { className: 'sr-only', text: '红包类型' }),
            el('div', { className: 'red-bag-range-group', attrs: { role: 'group', 'aria-label': '钻石红包' } },
              el('div', { className: 'red-bag-range-group__title', text: '钻石红包' }),
              ...[['common_diamond', '普通'], ['heart_diamond', '小心心'], ['like_diamond', '点赞']]
                .map(([v, t]) => el('label', { className: 'checkbox-row' }, el('input', { type: 'checkbox', dataset: { redSubtype: v } }), el('span', { text: t })))
            ),
            el('div', { className: 'red-bag-range-group', attrs: { role: 'group', 'aria-label': '礼物红包' } },
              el('div', { className: 'red-bag-range-group__title', text: '礼物红包' }),
              ...[['common_gift', '普通'], ['popular_gift', '人气'], ['fansclub_gift', '团粉']]
                .map(([v, t]) => el('label', { className: 'checkbox-row' }, el('input', { type: 'checkbox', dataset: { redSubtype: v } }), el('span', { text: t })))
            )
          ),
        ], 'config-row--red-bag-range'),
        rangeRow('template-red-total-enabled', '红包总钻石/价值范围',
          'template-red-total-min', '最小值', 'template-red-total-max', '最大值', '钻', { placeholder: '不限' }),
        checkRow('template-red-copies-enabled', '红包包数不少于', [
          num('template-red-copies-min', '红包包数不少于', { min: '1' }),
          el('span', { className: 'config-row__unit', text: '包' }),
        ]),
        rangeRow('template-red-average-enabled', '单份均值范围',
          'template-red-average-min', '最小值（钻石）', 'template-red-average-max', '最大值（钻石）', '钻', { placeholder: '不限' }),
        checkRow('template-red-online-enabled', '在线人数少于', [
          num('template-red-online-max', '红包最多在线人数', { wide: true }),
          el('span', { className: 'config-row__unit', text: '人' }),
        ]),
        rangeRow('template-red-time-enabled', '剩余时间范围',
          'template-red-time-min', '最短剩余时间（秒）', 'template-red-time-max', '最长剩余时间（秒）', '秒'),
        checkRow('template-red-allow-adjustment', '无完全匹配时允许调剂'),
        row([
          el('span', { className: 'config-row__label', text: '同直播间进房人数' }),
          Radio({ id: 'template-red-join-count-mode-smart', name: 'template-red-join-count-mode', value: 'smart', label: '智能选择' }),
          el('span', { className: 'inline-pair' },
            Radio({ id: 'template-red-join-count-mode-fixed', name: 'template-red-join-count-mode', value: 'fixed', label: '固定人数' }),
            num('template-red-room-account-limit', '红包同直播间最多账号数', { min: '1', max: '20', value: '1' })
          ),
        ]),
        row([
          el('span', { className: 'config-row__label', text: '直播间筛选' }),
          Radio({ id: 'template-red-room-selection-value', name: 'template-red-room-selection', value: '1', label: '总价值优先' }),
          Radio({ id: 'template-red-room-selection-smart', name: 'template-red-room-selection', value: '2', label: '智能筛选' }),
        ])
      ),
    ],
  });

  const participationSection = GroupBox({
    title: '参与规则',
    titleId: 'template-participation-title',
    description: '',
    descriptionId: 'template-participation-description',
    rows: [
      el('div', { id: 'template-lottery-participation' },
        checkRow('template-priority-thousand', '优先千钻福袋', [], { id: 'template-priority-thousand-field' }),
        checkRow('template-lottery-second-inspect-enabled', '参与前二筛大于', [
          el('span', { className: 'inline-pair' },
            el('span', { className: 'config-row__inline-label', text: '免费' }),
            num('template-lottery-second-inspect-free', '免费二筛概率（%）', { min: '1', max: '99' }),
            el('span', { className: 'config-row__unit', text: '%' })
          ),
          el('span', { className: 'inline-pair' },
            el('span', { className: 'config-row__inline-label', text: '付费' }),
            num('template-lottery-second-inspect-paid', '付费二筛概率（%）', { min: '1', max: '99' }),
            el('span', { className: 'config-row__unit', text: '%' })
          ),
        ]),
        el('fieldset', { id: 'template-lottery-spend', className: 'config-fieldset' },
          el('legend', { className: 'sr-only', text: '福袋钻石消耗上限' }),
          checkRow('template-lottery-spend-total-enabled', '限制单号总消耗上限', [
            num('template-lottery-spend-total', '总钻石上限', { wide: true }),
            el('span', { className: 'config-row__unit', text: '钻' }),
          ]),
          checkRow('template-lottery-spend-cycle-enabled', '限制每轮消耗上限', [
            num('template-lottery-spend-cycle', '每轮钻石上限', { wide: true }),
            el('span', { className: 'config-row__unit', text: '钻' }),
          ])
        ),
        rangeRow('template-precise-join-enabled', '参与随机卡秒',
          'template-precise-join-min', '最短剩余（秒）', 'template-precise-join-max', '最长剩余（秒）', '秒'),
        rangeRow('template-before-join-enabled', '参与前等待',
          'template-before-join-min', '最短等待（秒）', 'template-before-join-max', '最长等待（秒）', '秒', { max: '60' }),
        rangeRow('template-after-draw-enabled', '开奖后停留',
          'template-after-draw-min', '开奖后最短等待（秒）', 'template-after-draw-max', '开奖后最长等待（秒）', '秒')
      ),
      el('div', { id: 'template-red-participation', hidden: true },
        checkRow('template-red-spend-total-enabled', '限制单号总消耗上限', [
          num('template-red-spend-total', '红包总钻石上限', { wide: true }),
          el('span', { className: 'config-row__unit', text: '钻' }),
        ]),
        checkRow('template-red-spend-cycle-enabled', '限制每轮消耗上限', [
          num('template-red-spend-cycle', '红包每轮钻石上限', { wide: true }),
          el('span', { className: 'config-row__unit', text: '钻' }),
        ]),
        checkRow('template-red-panel-time-enabled', '只抢首包，剩余', [
          num('template-red-panel-time-max', '面板剩余时间上限（秒）'),
          el('span', { className: 'config-row__unit', text: '秒内' }),
        ]),
        rangeRow('template-red-before-join-enabled', '参与前等待',
          'template-red-before-join-min', '红包最短等待（秒）', 'template-red-before-join-max', '红包最长等待（秒）', '秒', { max: '60' }),
        rangeRow('template-red-after-draw-enabled', '开奖后停留',
          'template-red-after-draw-min', '红包开奖后最短等待（秒）', 'template-red-after-draw-max', '红包开奖后最长等待（秒）', '秒')
      ),
    ],
  });

  const totalSection = GroupBox({
    title: '单账号总任务',
    description: '任一条件先达到即停止，不需要同时满足全部条件',
    className: 'config-section--total',
    rows: [
      el('fieldset', { id: 'template-account-limits', className: 'config-fieldset' },
        el('legend', { className: 'sr-only', text: '账号总上限' }),
        checkRow('template-cycle-count-enabled', '账号总循环', [num('template-cycle-count', '循环执行轮数', { min: '1', wide: true }), el('span', { className: 'config-row__unit', text: '轮' })]),
        checkRow('template-account-time-enabled', '账号总运行', [num('template-account-time', '运行时长（分钟）', { min: '1', wide: true }), el('span', { className: 'config-row__unit', text: '分钟' })]),
        checkRow('template-account-count-enabled', '账号总参与', [num('template-account-count', '参与次数', { min: '1', wide: true }), el('span', { className: 'config-row__unit', text: '次' })]),
        checkRow('template-account-wins-enabled', '账号总中奖', [num('template-account-wins', '中奖次数', { min: '1', wide: true }), el('span', { className: 'config-row__unit', text: '次' })])
      ),
    ],
  });

  const roundSection = GroupBox({
    title: '单账号本轮',
    description: '任一条件先达到即结束本轮，并使用该条件对应的休息时间；休息时间为 0 时不休息',
    descriptionId: 'template-round-summary',
    className: 'config-section--round',
    rows: [
      el('div', { id: 'template-round-fields' },
        el('fieldset', { id: 'template-lottery-duration', className: 'config-fieldset' },
          el('legend', { className: 'sr-only', text: '本轮运行时长' }),
          checkRow('template-lottery-duration-enabled', '本轮运行', [
            el('span', { className: 'inline-pair' },
              el('span', { id: 'template-round-duration-label', className: 'cycle-split__key', text: '免费' }),
              num('template-lottery-duration-free', '免费运行时长')
            ),
            el('span', { id: 'template-round-duration-paid', className: 'inline-pair' },
              el('span', { className: 'cycle-split__join', text: '＋' }),
              el('span', { className: 'cycle-split__key', text: '付费' }),
              num('template-lottery-duration-paid', '付费运行时长')
            ),
            el('span', { className: 'config-row__unit', text: '分钟' }),
          ], { extraClass: 'config-row--cycle' }),
          row([
            el('span', { className: 'config-row__inline-label', text: '休息' }),
            num('template-duration-rest', '休息时间（分钟）'),
            el('span', { className: 'config-row__unit', text: '分钟' }),
          ], 'config-row--cycle-rest')
        ),
        el('fieldset', { id: 'template-lottery-count', className: 'config-fieldset' },
          el('legend', { className: 'sr-only', text: '本轮参与次数' }),
          checkRow('template-lottery-count-enabled', '本轮参与', [
            el('span', { className: 'inline-pair' },
              el('span', { id: 'template-round-count-label', className: 'cycle-split__key', text: '免费' }),
              num('template-lottery-count-free', '免费次数')
            ),
            el('span', { id: 'template-round-count-paid', className: 'inline-pair' },
              el('span', { className: 'cycle-split__join', text: '＋' }),
              el('span', { className: 'cycle-split__key', text: '付费' }),
              num('template-lottery-count-paid', '付费次数')
            ),
            el('span', { className: 'config-row__unit', text: '次' }),
          ], { extraClass: 'config-row--cycle' }),
          row([
            el('span', { className: 'config-row__inline-label', text: '休息' }),
            num('template-participation-rest', '休息时间（分钟）'),
            el('span', { className: 'config-row__unit', text: '分钟' }),
          ], 'config-row--cycle-rest')
        )
      ),
      el('div', { id: 'template-lottery-mix-fields' },
        row([
          el('span', { className: 'config-row__label', text: '交替方式' }),
          el('select', { id: 'template-lottery-strategy', className: 'bag-mix-select' },
            el('option', { value: 'freeFirst', text: '先免费后付费' }),
            el('option', { value: 'paidFirst', text: '先付费后免费' }),
            el('option', { value: 'ratio', text: '随机分配' }),
            el('option', { value: 'pattern', text: '自定义节奏' })
          ),
        ]),
        row([], 'config-row--mix-note', { id: 'template-lottery-ratio-note', hidden: true }),
        row([
          el('span', { className: 'config-row__inline-label', text: '节奏' }),
          el('input', { id: 'template-lottery-pattern', className: 'bag-mix-pattern-input', placeholder: '例如 FFPFFFP', attrs: { maxlength: '40', 'aria-label': '自定义节奏' } }),
          el('span', { className: 'config-row__hint', text: 'F=免费 P=付费' }),
        ], '', { id: 'template-lottery-pattern-fields' }),
        row([], 'config-row--mix-note', { id: 'template-lottery-pattern-preview', hidden: true })
      ),
      el('fieldset', { id: 'template-outcome-filters', className: 'config-fieldset' },
        el('legend', { className: 'sr-only', text: '轮次设置' }),
        checkRow('template-win-limit-enabled', '本轮中奖', [
          num('template-win-limit', '本轮中奖次数', { min: '1' }),
          el('span', { className: 'config-row__unit', text: '次' }),
          el('span', { className: 'config-row__inline-label', text: '休息' }),
          num('template-win-rest', '中奖后休息分钟'),
          el('span', { className: 'config-row__unit', text: '分钟' }),
        ]),
        checkRow('template-no-win-limit-enabled', '本轮连续参与不中奖', [
          num('template-no-win-limit', '本轮连续参与不中奖', { min: '1' }),
          el('span', { className: 'config-row__unit', text: '次' }),
          el('span', { className: 'config-row__inline-label', text: '休息' }),
          num('template-no-win-rest', '未中奖后休息分钟'),
          el('span', { className: 'config-row__unit', text: '分钟' }),
        ]),
        row([
          el('span', { className: 'config-row__label', text: '休息方式' }),
          Radio({ name: 'template-rest-type', value: '1', label: '主页停留' }),
          Radio({ name: 'template-rest-type', value: '2', label: '关闭窗口' }),
          el('label', { className: 'radio-row' },
            el('input', { id: 'template-rest-opposite', type: 'radio', name: 'template-rest-type', value: '3' }),
            el('span', { id: 'template-rest-opposite-label', text: '抢红包代替休息' })
          ),
        ], 'config-row--rest'),
        row([
          el('span', { className: 'config-row__label', text: '休息期间执行' }),
          el('select', { id: 'template-rest-template', className: 'rest-template-select', attrs: { 'aria-label': '休息期间执行模板' } }),
          IconButton({ id: 'jump-rest-template', label: '编辑休息模板', iconName: 'edit' }),
          el('span', { className: 'config-row__hint', text: '休息时间结束后自动恢复当前任务' }),
        ], 'config-row--rest', { id: 'template-rest-choice', hidden: true })
      ),
    ],
  });

  const sidebar = el('aside', { className: 'task-template-sidebar', attrs: { 'aria-label': '已保存的模板' } },
    el('div', { className: 'task-template-sidebar__header' },
      el('h2', { id: 'template-title', className: 'task-template-sidebar__title', text: '任务模板', attrs: { tabindex: '-1' } }),
      el('div', { className: 'task-template-sidebar__actions' },
        IconButton({ id: 'refresh-templates', label: '刷新模板列表', iconName: 'refresh' }),
        IconButton({ id: 'reset-template', label: '新建模板', iconName: 'plus', onClick: handlers.onCreate })
      )
    ),
    el('div', { className: 'task-template-list' },
      el('ul', { id: 'template-list', className: 'template-cards', attrs: { 'aria-label': '已保存的模板' } }),
      el('p', { id: 'template-empty', className: 'empty', hidden: true })
    )
  );

  const editor = el('div', { className: 'task-template-editor' },
    el('form', { id: 'template-form', className: 'template-form-shell' },
      el('div', { className: 'task-template-editor__header' },
        el('div', { className: 'template-editor-identity' },
          el('h3', { id: 'template-editor-title', className: 'task-template-editor__name', text: '任务模板' })
        ),
        el('div', { className: 'task-template-editor__actions' },
          Button({ id: 'duplicate-template', label: '复制', size: 'sm', onClick: handlers.onDuplicate }),
          Button({ id: 'rename-template', label: '重命名', size: 'sm', onClick: handlers.onRename }),
          Button({ id: 'delete-template', label: '删除', size: 'sm', variant: 'danger', onClick: handlers.onDelete }),
          el('span', { className: 'task-template-editor__action-divider', attrs: { 'aria-hidden': 'true' } }),
          Button({ id: 'save-template', type: 'submit', label: '保存模板', variant: 'primary', size: 'sm' })
        )
      ),
      el('div', { className: 'task-template-config-scroll' },
        el('div', { className: 'config-grid' }, filterSection, participationSection, totalSection, roundSection),
        el('textarea', { id: 'template-payload', name: 'payload', hidden: true, text: '{}', attrs: { 'aria-label': '模板内容（JSON）' } })
      )
    )
  );

  const dialogForm = el('form', { id: 'template-dialog-form', className: 'mac-sheet__body stack template-dialog__form' },
    el('div', { id: 'template-dialog-type-field', className: 'template-dialog__field' },
      el('span', { text: '任务类型' }),
      SegmentedControl({
        ariaLabel: '任务类型',
        datasetKey: 'dialogTaskType',
        value: 'lottery',
        items: [
          { value: 'lottery', label: '福袋' },
          { value: 'redBag', label: '红包' },
        ],
        onChange: handlers.onDialogTypeChange,
      }),
      el('input', { id: 'template-dialog-type', type: 'hidden', value: 'lottery' })
    ),
    el('label', { className: 'template-dialog__field' }, '模板名称',
      el('span', { className: 'template-dialog__name-row' },
        el('input', { id: 'template-dialog-name', placeholder: '例如：xx福袋', attrs: { maxlength: '30', autocomplete: 'off' } }),
        el('span', { id: 'template-dialog-name-count', className: 'template-dialog__count', text: '0 / 30' })
      )
    ),
    el('div', { className: 'mac-sheet__footer' },
      Button({ id: 'template-dialog-cancel', label: '取消', size: 'sm', onClick: handlers.onDialogClose }),
      Button({ id: 'template-dialog-confirm', type: 'submit', label: '确定', variant: 'primary', size: 'sm', disabled: true })
    )
  );

  const dialogModal = ModalSheet({
    id: 'template-dialog',
    titleId: 'template-dialog-title',
    title: '新建任务模板',
    size: 'sm',
    closable: false,
    body: dialogForm,
    onClose: handlers.onDialogClose,
  });

  host.replaceChildren(sidebar, editor, dialogModal);
};
