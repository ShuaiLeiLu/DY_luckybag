'use strict';

const testRedBagLabels = {
  common_diamond: '普通钻石红包', heart_diamond: '送小心心钻石红包', like_diamond: '点赞钻石红包',
  common_gift: '普通礼物红包', popular_gift: '送人气票礼物红包', fansclub_gift: '送灯牌团粉礼物红包',
};

const templateRedBagTypes = {
  diamond: ['common_diamond', 'heart_diamond', 'like_diamond'],
  gift: ['common_gift', 'popular_gift', 'fansclub_gift'],
  all: Object.keys(testRedBagLabels),
};
const templateRedChoices = new Map();
const redBagTemplateDefaults = {
  redBagRange: { value: 'diamond', label: '红包范围' },
  redBagSubTypes: { value: [...templateRedBagTypes.diamond], label: '红包细分类型' },
};
const redTimeSwitch = 'redBagRemainTimeSeconds';
const redTimeBounds = ['redBagRemainMinTimeSeconds', 'redBagRemainMaxTimeSeconds'];
const lotteryTimeSwitch = 'smallRemainTimeSeconds';
const lotteryTimeBounds = ['smallRemainMinTimeSeconds', 'smallRemainMaxTimeSeconds'];
const redFilterDefaults = {
  redBagSingleAverageFilter: { enabled: true, value: 5, max: null, label: '红包单份均值范围' },
  redBagTotalDiamonds: { enabled: true, value: 80, max: null, label: '红包总钻石/价值范围' },
  redBagCopiesCount: { enabled: false, value: 1, label: '红包包数不少于' },
  redBagGrabFirst: { enabled: true, value: 90, label: '只抢首包' },
  redBagLimitOnlineTotal: { enabled: false, value: 9999, label: '红包限制在线人数' },
  redBagSpendDiamondLimit: { enabled: false, value: 30, label: '红包限制单号总消耗上限' },
  cycleRedBagSpendDiamondLimit: { enabled: false, value: 5, label: '红包限制每轮消耗上限' },
  [redTimeSwitch]: { enabled: true, value: 90, label: '红包剩余时间范围是否开启' },
  [redTimeBounds[0]]: { enabled: true, value: 40, label: '红包选择直播间最短时间' },
  [redTimeBounds[1]]: { enabled: true, value: 180, label: '红包选择直播间最长时间' },
};
const redFilterInputs = [
  ['template-red-average-enabled', 'redBagSingleAverageFilter', 'enabled'],
  ['template-red-average-min', 'redBagSingleAverageFilter', 'value'],
  ['template-red-average-max', 'redBagSingleAverageFilter', 'max'],
  ['template-red-total-enabled', 'redBagTotalDiamonds', 'enabled'],
  ['template-red-total-min', 'redBagTotalDiamonds', 'value'],
  ['template-red-total-max', 'redBagTotalDiamonds', 'max'],
  ['template-red-copies-enabled', 'redBagCopiesCount', 'enabled'],
  ['template-red-copies-min', 'redBagCopiesCount', 'value'],
  ['template-red-online-enabled', 'redBagLimitOnlineTotal', 'enabled'],
  ['template-red-online-max', 'redBagLimitOnlineTotal', 'value'],
  ['template-red-time-enabled', redTimeSwitch, 'enabled'],
  ['template-red-time-min', redTimeBounds[0], 'value'],
  ['template-red-time-max', redTimeBounds[1], 'value'],
  ['template-red-panel-time-enabled', 'redBagGrabFirst', 'enabled'],
  ['template-red-panel-time-max', 'redBagGrabFirst', 'value'],
  ['template-red-spend-total-enabled', 'redBagSpendDiamondLimit', 'enabled'],
  ['template-red-spend-total', 'redBagSpendDiamondLimit', 'value'],
  ['template-red-spend-cycle-enabled', 'cycleRedBagSpendDiamondLimit', 'enabled'],
  ['template-red-spend-cycle', 'cycleRedBagSpendDiamondLimit', 'value'],
];
const roundBudgetDefaults = {
  cycleSingleAccountDuration: { enabled: true, free: 30, paid: 30, label: '本轮运行时长' },
  cycleParticipationCount: { enabled: true, free: 25, paid: 25, label: '本轮参与次数' },
  cycleSingleAccountDurationRest: { enabled: true, value: 1, label: '本轮运行后休息' },
  cycleParticipationCountRest: { enabled: true, value: 1, label: '本轮参与后休息' },
};
const lotteryBudgetDefaults = {
  [lotteryTimeSwitch]: { enabled: true, value: 90, label: '福袋剩余时间范围是否开启' },
  [lotteryTimeBounds[0]]: { enabled: true, value: 70, label: '福袋选择直播间最短时间' },
  [lotteryTimeBounds[1]]: { enabled: true, value: 120, label: '福袋选择直播间最长时间' },
  smallLimitOnlineTotal: { enabled: false, value: 9999, label: '福袋限制在线人数' },
  smallMiniMumPackageSize: { enabled: false, value: 2, label: '过滤包数' },
  hitRate: { enabled: true, value: 0.1, label: '初筛概率' },
  secondInspect: { enabled: true, free: 0.05, paid: 0.05, label: '二次检查' },
  spendDiamondLimit: { enabled: true, value: 30, label: '福袋限制单号总消耗上限' },
  cycleLargeSpendDiamondLimit: { enabled: true, value: 5, label: '福袋限制每轮消耗上限' },
};
const beforeJoinDefaults = {
  beforeJoinWait: { enabled: false, label: '参与前等待' },
  beforeJoinWaitMinSeconds: { value: 5, label: '参与前最短等待' },
  beforeJoinWaitMaxSeconds: { value: 10, label: '参与前最长等待' },
};
const preciseJoinDefaults = {
  preciseSecondJoin: { enabled: true, value: 12, label: '福袋随机卡秒抢' },
  preciseMinSecondJoin: { enabled: true, value: 8, label: '福袋卡秒抢最短时间' },
  preciseMaxSecondJoin: { enabled: true, value: 12, label: '福袋卡秒抢最长时间' },
};
const afterDrawDefaults = {
  afterDrawWaitDuration: { enabled: true, value: 10, label: '开奖后等待' },
  afterDrawWaitMinDuration: { enabled: true, value: 10, label: '开奖后等待最短时长' },
  afterDrawWaitMaxDuration: { enabled: true, value: 20, label: '开奖后等待最长时长' },
};
const afterDrawLegacyBounds = { afterDrawWaitMinDuration: 5, afterDrawWaitMaxDuration: 10 };
const matchDefaults = {
  joinCountMode: { value: 'fixed', label: '同直播间进房人数' },
  maxAccountsPerRoom: { value: 1, label: '同直播间最多账号数' },
  allowAdjustment: { enabled: false, label: '无完全匹配时允许调剂' },
  priorityOneThousand: { enabled: true, label: '优先1000钻包' },
  selectLiveRoom: { enabled: true, value: 1, label: '直播间筛选' },
};
const activityTimingInputs = [
  ['template-before-join-enabled', 'beforeJoinWait', 'enabled'],
  ['template-before-join-min', 'beforeJoinWaitMinSeconds', 'value'],
  ['template-before-join-max', 'beforeJoinWaitMaxSeconds', 'value'],
  ['template-precise-join-enabled', 'preciseSecondJoin', 'enabled'],
  ['template-precise-join-min', 'preciseMinSecondJoin', 'value'],
  ['template-precise-join-max', 'preciseMaxSecondJoin', 'value'],
  ['template-after-draw-enabled', 'afterDrawWaitDuration', 'enabled'],
  ['template-after-draw-min', 'afterDrawWaitMinDuration', 'value'],
  ['template-after-draw-max', 'afterDrawWaitMaxDuration', 'value'],
];
const redActivityTimingInputs = [
  ['template-red-before-join-enabled', 'beforeJoinWait', 'enabled'],
  ['template-red-before-join-min', 'beforeJoinWaitMinSeconds', 'value'],
  ['template-red-before-join-max', 'beforeJoinWaitMaxSeconds', 'value'],
  ['template-red-after-draw-enabled', 'afterDrawWaitDuration', 'enabled'],
  ['template-red-after-draw-min', 'afterDrawWaitMinDuration', 'value'],
  ['template-red-after-draw-max', 'afterDrawWaitMaxDuration', 'value'],
];
const timingFieldSwitches = {
  beforeJoinWaitMinSeconds: 'beforeJoinWait',
  beforeJoinWaitMaxSeconds: 'beforeJoinWait',
  preciseMinSecondJoin: 'preciseSecondJoin',
  preciseMaxSecondJoin: 'preciseSecondJoin',
  afterDrawWaitMinDuration: 'afterDrawWaitDuration',
  afterDrawWaitMaxDuration: 'afterDrawWaitDuration',
};
const lotteryTemplateDefaults = {
  lotteryRange: { value: 'all', label: '福袋范围' },
  minAverageDiamond: { value: 0, label: '自定义-最小平均钻石' },
  maxAverageDiamond: { value: 1000, label: '自定义-最大平均钻石' },
  lotteryBagScope: { value: 'all', label: '福袋类型' },
  bagMixStrategy: { value: 'freeFirst', label: '交替方式' },
  bagMixPattern: { value: 'FFFP', label: '自定义节奏' },
  ...matchDefaults,
  ...roundBudgetDefaults,
  ...lotteryBudgetDefaults,
  ...beforeJoinDefaults,
  ...preciseJoinDefaults,
  ...afterDrawDefaults,
};
const lotteryProbabilityFields = new Set(['hitRate', 'secondInspect']);
const lotteryFilterInputs = [
  ['template-lottery-remain-enabled', lotteryTimeSwitch, 'enabled'],
  ['template-lottery-remain-min', lotteryTimeBounds[0], 'value'],
  ['template-lottery-remain-max', lotteryTimeBounds[1], 'value'],
  ['template-lottery-online-enabled', 'smallLimitOnlineTotal', 'enabled'],
  ['template-lottery-online-max', 'smallLimitOnlineTotal', 'value'],
  ['template-lottery-lucky-enabled', 'smallMiniMumPackageSize', 'enabled'],
  ['template-lottery-lucky-min', 'smallMiniMumPackageSize', 'value'],
  ['template-lottery-hit-enabled', 'hitRate', 'enabled'],
  ['template-lottery-hit-min', 'hitRate', 'value'],
  ['template-lottery-second-inspect-enabled', 'secondInspect', 'enabled'],
  ['template-lottery-second-inspect-free', 'secondInspect', 'free'],
  ['template-lottery-second-inspect-paid', 'secondInspect', 'paid'],
  ['template-lottery-spend-total-enabled', 'spendDiamondLimit', 'enabled'],
  ['template-lottery-spend-total', 'spendDiamondLimit', 'value'],
  ['template-lottery-spend-cycle-enabled', 'cycleLargeSpendDiamondLimit', 'enabled'],
  ['template-lottery-spend-cycle', 'cycleLargeSpendDiamondLimit', 'value'],
];
const roundFilterInputs = [
  ['template-lottery-duration-enabled', 'cycleSingleAccountDuration', 'enabled'],
  ['template-lottery-duration-free', 'cycleSingleAccountDuration', 'free'],
  ['template-lottery-duration-paid', 'cycleSingleAccountDuration', 'paid'],
  ['template-lottery-count-enabled', 'cycleParticipationCount', 'enabled'],
  ['template-lottery-count-free', 'cycleParticipationCount', 'free'],
  ['template-lottery-count-paid', 'cycleParticipationCount', 'paid'],
  ['template-duration-rest-enabled', 'cycleSingleAccountDurationRest', 'enabled'],
  ['template-duration-rest', 'cycleSingleAccountDurationRest', 'value'],
  ['template-participation-rest-enabled', 'cycleParticipationCountRest', 'enabled'],
  ['template-participation-rest', 'cycleParticipationCountRest', 'value'],
];
const outcomeFilterDefaults = {
  singleAccountDuration: { enabled: true, value: 999, label: '账号总运行时长' },
  participationCount: { enabled: true, value: 999, label: '账号总参与次数' },
  winStop: { enabled: false, value: 999, label: '账号总中奖' },
  cycleWinStop: { enabled: false, value: 1, label: '本轮中奖次数' },
  cycleNoWinCount: { enabled: false, value: 1, label: '本轮连续参与不中奖' },
  cycleWinStopRest: { enabled: true, value: 1, label: '本轮中奖后休息' },
  cycleNoWinCountRest: { enabled: true, value: 1, label: '本轮连续不中奖后休息' },
  cycleCount: { enabled: true, value: 999, label: '循环执行' },
  cycleRestType: { enabled: true, value: 2, label: '本轮休息类型' },
  cycleRestTaskTemplateId: { enabled: true, value: '', label: '休息期间执行模板' },
  ...matchDefaults,
};
const outcomeFilterInputs = [
  ['template-account-time-enabled', 'singleAccountDuration', 'enabled'],
  ['template-account-time', 'singleAccountDuration', 'value'],
  ['template-account-count-enabled', 'participationCount', 'enabled'],
  ['template-account-count', 'participationCount', 'value'],
  ['template-account-wins-enabled', 'winStop', 'enabled'],
  ['template-account-wins', 'winStop', 'value'],
  ['template-win-limit-enabled', 'cycleWinStop', 'enabled'],
  ['template-win-limit', 'cycleWinStop', 'value'],
  ['template-no-win-limit-enabled', 'cycleNoWinCount', 'enabled'],
  ['template-no-win-limit', 'cycleNoWinCount', 'value'],
  ['template-win-rest', 'cycleWinStopRest', 'value'],
  ['template-no-win-rest', 'cycleNoWinCountRest', 'value'],
  ['template-cycle-count-enabled', 'cycleCount', 'enabled'],
  ['template-cycle-count', 'cycleCount', 'value'],
];
const templateFilterDefaults = {
  ...redFilterDefaults, ...lotteryBudgetDefaults, ...roundBudgetDefaults, ...outcomeFilterDefaults,
  ...beforeJoinDefaults, ...preciseJoinDefaults, ...afterDrawDefaults,
  ...redBagTemplateDefaults, ...lotteryTemplateDefaults,
};

function addMissingTemplateFields(config, defaults) {
  for (const [key, field] of Object.entries(defaults)) if (config[key] === undefined) config[key] = { ...field };
}

function templateObject(value) {
  return value && typeof value === 'object' && !Array.isArray(value) ? value : null;
}

function selectedRedBagSubtypes(config) {
  const types = templateChoiceValue(config.redBagSubTypes);
  return Array.isArray(types)
    ? [...new Set(types.filter(type => typeof type === 'string' && Object.hasOwn(testRedBagLabels, type)))]
    : [];
}

function templateRedRange(config, types = selectedRedBagSubtypes(config)) {
  const value = templateChoiceValue(config.redBagRange);
  if (typeof value === 'string' && Object.hasOwn(templateRedBagTypes, value) &&
      types.every(type => templateRedBagTypes[value].includes(type))) return value;
  if (!types.some(type => templateRedBagTypes.gift.includes(type))) return 'diamond';
  return types.some(type => templateRedBagTypes.diamond.includes(type)) ? 'all' : 'gift';
}

function displayOptionalTemplateNumber(raw) {
  if (raw == null || raw === '') return '';
  try {
    const value = Number(raw);
    return Number.isFinite(value) ? String(value) : '';
  } catch { return ''; }
}

function templateChoiceValue(value) {
  const box = templateObject(value);
  return box ? box.value : value;
}

function templateRoomAccountLimit(value) {
  const number = Number(displayOptionalTemplateNumber(templateChoiceValue(value)));
  return Math.max(1, Math.min(20, Math.round(number)));
}
