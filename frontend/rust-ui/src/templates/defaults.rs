// JSON preserves the field and member order used by the editable template payload.
type Fields = &'static [(&'static str, &'static str)];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_default_missing(key: *const u8, n: usize) -> bool;
    fn template_default_write(
        key: *const u8,
        n: usize,
        field: *const u8,
        m: usize,
        copy: bool,
        diamond_types: bool,
    );
    fn template_default_header(version: u32, label: *const u8, n: usize);
}

fn apply(groups: &[Fields], fill_missing: bool) {
    for &fields in groups {
        for &(key, field) in fields {
            if fill_missing && !unsafe { template_default_missing(key.as_ptr(), key.len()) } {
                continue;
            }
            unsafe {
                template_default_write(
                    key.as_ptr(),
                    key.len(),
                    field.as_ptr(),
                    field.len(),
                    fill_missing,
                    key == "redBagSubTypes",
                );
            }
        }
    }
}

const LOTTERY: &[Fields] = &[
    LOTTERY_RANGE,
    MATCH,
    ROUND_BUDGET,
    LOTTERY_BUDGET,
    BEFORE_JOIN,
    PRECISE_JOIN,
    AFTER_DRAW,
];

#[unsafe(no_mangle)]
pub extern "C" fn template_fill_lottery_defaults() {
    apply(LOTTERY, true);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_filter_defaults() {
    apply(
        &[
            RED_FILTER,
            LOTTERY_BUDGET,
            ROUND_BUDGET,
            OUTCOME,
            MATCH,
            BEFORE_JOIN,
            PRECISE_JOIN,
            AFTER_DRAW,
            RED_RANGE,
            LOTTERY_RANGE,
        ],
        false,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn template_new_defaults(fresh_red_fields: bool) {
    let label = "任务类型（福袋、红包）";
    unsafe { template_default_header(5, label.as_ptr(), label.len()) };
    apply(&[RED_FILTER], true);
    apply(&[RED_RANGE], !fresh_red_fields);
    apply(LOTTERY, true);
    apply(&[OUTCOME], true);
}

const RED_FILTER: Fields = &[
    (
        "redBagSingleAverageFilter",
        r#"{"enabled":true,"value":5,"max":null,"label":"红包单份均值范围"}"#,
    ),
    (
        "redBagTotalDiamonds",
        r#"{"enabled":true,"value":80,"max":null,"label":"红包总钻石/价值范围"}"#,
    ),
    (
        "redBagCopiesCount",
        r#"{"enabled":false,"value":1,"label":"红包包数不少于"}"#,
    ),
    (
        "redBagGrabFirst",
        r#"{"enabled":true,"value":90,"label":"只抢首包"}"#,
    ),
    (
        "redBagLimitOnlineTotal",
        r#"{"enabled":false,"value":9999,"label":"红包限制在线人数"}"#,
    ),
    (
        "redBagSpendDiamondLimit",
        r#"{"enabled":false,"value":30,"label":"红包限制单号总消耗上限"}"#,
    ),
    (
        "cycleRedBagSpendDiamondLimit",
        r#"{"enabled":false,"value":5,"label":"红包限制每轮消耗上限"}"#,
    ),
    (
        "redBagRemainTimeSeconds",
        r#"{"enabled":true,"value":90,"label":"红包剩余时间范围是否开启"}"#,
    ),
    (
        "redBagRemainMinTimeSeconds",
        r#"{"enabled":true,"value":40,"label":"红包选择直播间最短时间"}"#,
    ),
    (
        "redBagRemainMaxTimeSeconds",
        r#"{"enabled":true,"value":180,"label":"红包选择直播间最长时间"}"#,
    ),
];

const RED_RANGE: Fields = &[
    ("redBagRange", r#"{"value":"diamond","label":"红包范围"}"#),
    ("redBagSubTypes", r#"{"value":[],"label":"红包细分类型"}"#),
];

const MATCH: Fields = &[
    (
        "joinCountMode",
        r#"{"value":"fixed","label":"同直播间进房人数"}"#,
    ),
    (
        "maxAccountsPerRoom",
        r#"{"value":1,"label":"同直播间最多账号数"}"#,
    ),
    (
        "allowAdjustment",
        r#"{"enabled":false,"label":"无完全匹配时允许调剂"}"#,
    ),
    (
        "priorityOneThousand",
        r#"{"enabled":true,"label":"优先1000钻包"}"#,
    ),
    (
        "selectLiveRoom",
        r#"{"enabled":true,"value":1,"label":"直播间筛选"}"#,
    ),
];

const ROUND_BUDGET: Fields = &[
    (
        "cycleSingleAccountDuration",
        r#"{"enabled":true,"free":30,"paid":30,"label":"本轮运行时长"}"#,
    ),
    (
        "cycleParticipationCount",
        r#"{"enabled":true,"free":25,"paid":25,"label":"本轮参与次数"}"#,
    ),
    (
        "cycleSingleAccountDurationRest",
        r#"{"enabled":true,"value":1,"label":"本轮运行后休息"}"#,
    ),
    (
        "cycleParticipationCountRest",
        r#"{"enabled":true,"value":1,"label":"本轮参与后休息"}"#,
    ),
];

const LOTTERY_BUDGET: Fields = &[
    (
        "smallRemainTimeSeconds",
        r#"{"enabled":true,"value":90,"label":"福袋剩余时间范围是否开启"}"#,
    ),
    (
        "smallRemainMinTimeSeconds",
        r#"{"enabled":true,"value":70,"label":"福袋选择直播间最短时间"}"#,
    ),
    (
        "smallRemainMaxTimeSeconds",
        r#"{"enabled":true,"value":120,"label":"福袋选择直播间最长时间"}"#,
    ),
    (
        "smallLimitOnlineTotal",
        r#"{"enabled":false,"value":9999,"label":"福袋限制在线人数"}"#,
    ),
    (
        "smallMiniMumPackageSize",
        r#"{"enabled":false,"free":2,"paid":2,"label":"过滤包数"}"#,
    ),
    (
        "hitRate",
        r#"{"enabled":true,"value":0.1,"label":"初筛概率"}"#,
    ),
    (
        "secondInspect",
        r#"{"enabled":true,"free":0.05,"paid":0.05,"label":"二次检查"}"#,
    ),
    (
        "spendDiamondLimit",
        r#"{"enabled":true,"value":30,"label":"福袋限制单号总消耗上限"}"#,
    ),
    (
        "cycleLargeSpendDiamondLimit",
        r#"{"enabled":true,"value":5,"label":"福袋限制每轮消耗上限"}"#,
    ),
];

const BEFORE_JOIN: Fields = &[
    (
        "beforeJoinWait",
        r#"{"enabled":false,"label":"参与前等待"}"#,
    ),
    (
        "beforeJoinWaitMinSeconds",
        r#"{"value":5,"label":"参与前最短等待"}"#,
    ),
    (
        "beforeJoinWaitMaxSeconds",
        r#"{"value":10,"label":"参与前最长等待"}"#,
    ),
];

const PRECISE_JOIN: Fields = &[
    (
        "preciseSecondJoin",
        r#"{"enabled":true,"value":12,"label":"福袋随机卡秒抢"}"#,
    ),
    (
        "preciseMinSecondJoin",
        r#"{"enabled":true,"value":8,"label":"福袋卡秒抢最短时间"}"#,
    ),
    (
        "preciseMaxSecondJoin",
        r#"{"enabled":true,"value":12,"label":"福袋卡秒抢最长时间"}"#,
    ),
];

const AFTER_DRAW: Fields = &[
    (
        "afterDrawWaitDuration",
        r#"{"enabled":true,"value":10,"label":"开奖后等待"}"#,
    ),
    (
        "afterDrawWaitMinDuration",
        r#"{"enabled":true,"value":10,"label":"开奖后等待最短时长"}"#,
    ),
    (
        "afterDrawWaitMaxDuration",
        r#"{"enabled":true,"value":20,"label":"开奖后等待最长时长"}"#,
    ),
];

const LOTTERY_RANGE: Fields = &[
    ("lotteryRange", r#"{"value":"all","label":"福袋范围"}"#),
    (
        "minAverageDiamond",
        r#"{"value":0,"label":"自定义-最小平均钻石"}"#,
    ),
    (
        "maxAverageDiamond",
        r#"{"value":1000,"label":"自定义-最大平均钻石"}"#,
    ),
    ("lotteryBagScope", r#"{"value":"all","label":"福袋类型"}"#),
    (
        "bagMixStrategy",
        r#"{"value":"freeFirst","label":"交替方式"}"#,
    ),
    ("bagMixPattern", r#"{"value":"FFFP","label":"自定义节奏"}"#),
];

const OUTCOME: Fields = &[
    (
        "singleAccountDuration",
        r#"{"enabled":true,"value":999,"label":"账号总运行时长"}"#,
    ),
    (
        "participationCount",
        r#"{"enabled":true,"value":999,"label":"账号总参与次数"}"#,
    ),
    (
        "winStop",
        r#"{"enabled":false,"value":999,"label":"账号总中奖"}"#,
    ),
    (
        "cycleWinStop",
        r#"{"enabled":false,"value":1,"label":"本轮中奖次数"}"#,
    ),
    (
        "cycleNoWinCount",
        r#"{"enabled":false,"value":1,"label":"本轮连续参与不中奖"}"#,
    ),
    (
        "cycleWinStopRest",
        r#"{"enabled":true,"value":1,"label":"本轮中奖后休息"}"#,
    ),
    (
        "cycleNoWinCountRest",
        r#"{"enabled":true,"value":1,"label":"本轮连续不中奖后休息"}"#,
    ),
    (
        "cycleCount",
        r#"{"enabled":true,"value":999,"label":"循环执行"}"#,
    ),
    (
        "cycleRestType",
        r#"{"enabled":true,"value":2,"label":"本轮休息类型"}"#,
    ),
    (
        "cycleRestTaskTemplateId",
        r#"{"enabled":true,"value":"","label":"休息期间执行模板"}"#,
    ),
];
