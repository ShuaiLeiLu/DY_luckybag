type Field = (&'static str, &'static str, &'static str);

const AVERAGE_BOUNDS: [(&str, &str); 2] = [
    ("#template-lottery-average-min", "minAverageDiamond"),
    ("#template-lottery-average-max", "maxAverageDiamond"),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn average_control(
        index: usize,
        selector: *const u8,
        n: usize,
        key: *const u8,
        m: usize,
        bind: bool,
    );
    fn average_store(key: *const u8, n: usize, value: f64, empty: bool);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_average_controls(bind: bool) {
    for (index, &(selector, key)) in AVERAGE_BOUNDS.iter().enumerate() {
        unsafe {
            average_control(
                index,
                selector.as_ptr(),
                selector.len(),
                key.as_ptr(),
                key.len(),
                bind,
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_write_average(index: usize, value: f64, empty: bool) {
    if let Some(&(_, key)) = AVERAGE_BOUNDS.get(index) {
        unsafe { average_store(key.as_ptr(), key.len(), template_average(value), empty) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_optional_number_valid(value: f64, empty: bool) -> bool {
    !empty && value.is_finite()
}

fn template_average(value: f64) -> f64 {
    if value <= 0.0 {
        0.0
    } else {
        value.round().clamp(0.0, 1_000_000.0)
    }
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn numeric_bind(index: usize, id: *const u8, len: usize);
    fn numeric_prepare(
        id: *const u8,
        n: usize,
        key: *const u8,
        m: usize,
        member: *const u8,
        l: usize,
    ) -> bool;
    fn numeric_enabled(key: *const u8, len: usize, strict: bool) -> bool;
    fn numeric_read(source: u32, operation: u32) -> f64;
    fn numeric_display(enabled: bool, toggle: bool, value: f64);
    fn numeric_store(
        key: *const u8,
        n: usize,
        member: *const u8,
        m: usize,
        value: f64,
        toggle: bool,
    );
    fn numeric_default(key: *const u8, len: usize);
}

fn catalog() -> impl Iterator<Item = &'static Field> {
    COMMON.iter().chain(LOTTERY).chain(RED)
}

#[unsafe(no_mangle)]
pub extern "C" fn template_numeric_bind() {
    for (index, &(id, _, _)) in catalog().enumerate() {
        unsafe { numeric_bind(index, id.as_ptr(), id.len()) }
    }
}

fn round_budget(key: &str) -> bool {
    matches!(
        key,
        "cycleSingleAccountDuration" | "cycleParticipationCount"
    )
}
fn rest_minutes(key: &str) -> bool {
    matches!(
        key,
        "cycleSingleAccountDurationRest" | "cycleParticipationCountRest"
    )
}
fn probability(key: &str) -> bool {
    matches!(key, "hitRate" | "secondInspect")
}

fn member_for(key: &str, member: &'static str, paid_only: bool) -> &'static str {
    if member == "free" && round_budget(key) && paid_only {
        "paid"
    } else {
        member
    }
}

fn enabled(key: &str, red: bool) -> bool {
    if rest_minutes(key) {
        return true;
    }
    let switch = match key {
        "beforeJoinWaitMinSeconds" | "beforeJoinWaitMaxSeconds" => "beforeJoinWait",
        "preciseMinSecondJoin" | "preciseMaxSecondJoin" => "preciseSecondJoin",
        "afterDrawWaitMinDuration" | "afterDrawWaitMaxDuration" => "afterDrawWaitDuration",
        "smallRemainMinTimeSeconds" | "smallRemainMaxTimeSeconds" => "smallRemainTimeSeconds",
        "redBagRemainMinTimeSeconds" | "redBagRemainMaxTimeSeconds" => "redBagRemainTimeSeconds",
        _ => key,
    };
    unsafe { numeric_enabled(switch.as_ptr(), switch.len(), round_budget(key) && !red) }
}

#[derive(Clone, Copy)]
#[repr(u32)]
enum Source {
    Stored,
    SavedMember,
    LegacyValue,
}
#[derive(Clone, Copy)]
#[repr(u32)]
enum Read {
    Presence,
    Number,
    Display,
}

fn read(source: Source, mode: Read) -> f64 {
    unsafe { numeric_read(source as u32, mode as u32) }
}

fn displayed(key: &str, after_draw: bool) -> f64 {
    use Source::*;
    let mut source = Stored;
    if key == "smallMiniMumPackageSize" && read(Stored, Read::Presence) == 0.0 {
        if read(LegacyValue, Read::Presence) < 2.0 {
            return 2.0;
        }
        source = LegacyValue;
    }
    if after_draw
        && matches!(key, "afterDrawWaitMinDuration" | "afterDrawWaitMaxDuration")
        && !(read(SavedMember, Read::Number) > 0.0)
    {
        return if key == "afterDrawWaitMinDuration" {
            5.0
        } else {
            10.0
        };
    }
    if key == "secondInspect"
        && !(read(source, Read::Number) > 0.0)
        && read(LegacyValue, Read::Presence) == 2.0
    {
        source = LegacyValue;
    }
    let value = read(source, Read::Display);
    if !probability(key) {
        return value;
    }
    // WebView Math.round resolves halfway toward positive infinity.
    let scaled = value * 100.0;
    let below = scaled.floor();
    below + f64::from(scaled - below >= 0.5)
}

#[unsafe(no_mangle)]
pub extern "C" fn template_numeric_render(kind: u32, paid_only: bool, after_draw: bool) {
    let extra = match kind {
        1 => LOTTERY,
        2 => RED,
        _ => &[][..],
    };
    for &(id, key, member) in COMMON.iter().chain(extra) {
        let member = member_for(key, member, paid_only);
        if !unsafe {
            numeric_prepare(
                id.as_ptr(),
                id.len(),
                key.as_ptr(),
                key.len(),
                member.as_ptr(),
                member.len(),
            )
        } {
            continue;
        }
        let toggle = member == "enabled";
        let value = if toggle {
            0.0
        } else {
            displayed(key, after_draw)
        };
        unsafe { numeric_display(enabled(key, kind == 2), toggle, value) }
    }
}

fn store(key: &str, member: &str, value: f64, toggle: bool) {
    unsafe {
        numeric_store(
            key.as_ptr(),
            key.len(),
            member.as_ptr(),
            member.len(),
            value,
            toggle,
        )
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_numeric_write(index: usize, input: f64, checked: bool, paid_only: bool) {
    let Some(&(_, key, member)) = catalog().nth(index) else {
        return;
    };
    let member = member_for(key, member, paid_only);
    let toggle = member == "enabled";
    let value = if toggle {
        f64::from(checked)
    } else if probability(key) {
        if input.is_finite() {
            input.clamp(1.0, 99.0) / 100.0
        } else {
            0.0
        }
    } else if input.is_finite() {
        input
    } else {
        f64::NAN
    };
    store(key, member, value, toggle);
    if rest_minutes(key) {
        store(key, "enabled", 1.0, true);
    }
    if value == 0.0 || value.is_nan() {
        return;
    }
    let defaults: &[&str] = match key {
        "redBagRemainTimeSeconds" => &["redBagRemainMinTimeSeconds", "redBagRemainMaxTimeSeconds"],
        "smallRemainTimeSeconds" => &["smallRemainMinTimeSeconds", "smallRemainMaxTimeSeconds"],
        "beforeJoinWait" => &[
            "beforeJoinWait",
            "beforeJoinWaitMinSeconds",
            "beforeJoinWaitMaxSeconds",
        ],
        "preciseSecondJoin" => &[
            "preciseSecondJoin",
            "preciseMinSecondJoin",
            "preciseMaxSecondJoin",
        ],
        _ => &[],
    };
    for field in defaults {
        unsafe { numeric_default(field.as_ptr(), field.len()) }
    }
}

const COMMON: &[Field] = &[
    (
        "template-lottery-duration-enabled",
        "cycleSingleAccountDuration",
        "enabled",
    ),
    (
        "template-lottery-duration-free",
        "cycleSingleAccountDuration",
        "free",
    ),
    (
        "template-lottery-duration-paid",
        "cycleSingleAccountDuration",
        "paid",
    ),
    (
        "template-lottery-count-enabled",
        "cycleParticipationCount",
        "enabled",
    ),
    (
        "template-lottery-count-free",
        "cycleParticipationCount",
        "free",
    ),
    (
        "template-lottery-count-paid",
        "cycleParticipationCount",
        "paid",
    ),
    (
        "template-duration-rest",
        "cycleSingleAccountDurationRest",
        "value",
    ),
    (
        "template-participation-rest",
        "cycleParticipationCountRest",
        "value",
    ),
    ("template-before-join-enabled", "beforeJoinWait", "enabled"),
    (
        "template-before-join-min",
        "beforeJoinWaitMinSeconds",
        "value",
    ),
    (
        "template-before-join-max",
        "beforeJoinWaitMaxSeconds",
        "value",
    ),
    (
        "template-precise-join-enabled",
        "preciseSecondJoin",
        "enabled",
    ),
    ("template-precise-join-min", "preciseMinSecondJoin", "value"),
    ("template-precise-join-max", "preciseMaxSecondJoin", "value"),
    (
        "template-after-draw-enabled",
        "afterDrawWaitDuration",
        "enabled",
    ),
    (
        "template-after-draw-min",
        "afterDrawWaitMinDuration",
        "value",
    ),
    (
        "template-after-draw-max",
        "afterDrawWaitMaxDuration",
        "value",
    ),
    (
        "template-account-time-enabled",
        "singleAccountDuration",
        "enabled",
    ),
    ("template-account-time", "singleAccountDuration", "value"),
    (
        "template-account-count-enabled",
        "participationCount",
        "enabled",
    ),
    ("template-account-count", "participationCount", "value"),
    ("template-account-wins-enabled", "winStop", "enabled"),
    ("template-account-wins", "winStop", "value"),
    ("template-win-limit-enabled", "cycleWinStop", "enabled"),
    ("template-win-limit", "cycleWinStop", "value"),
    (
        "template-no-win-limit-enabled",
        "cycleNoWinCount",
        "enabled",
    ),
    ("template-no-win-limit", "cycleNoWinCount", "value"),
    ("template-win-rest", "cycleWinStopRest", "value"),
    ("template-no-win-rest", "cycleNoWinCountRest", "value"),
    ("template-cycle-count-enabled", "cycleCount", "enabled"),
    ("template-cycle-count", "cycleCount", "value"),
];

const LOTTERY: &[Field] = &[
    (
        "template-lottery-remain-enabled",
        "smallRemainTimeSeconds",
        "enabled",
    ),
    (
        "template-lottery-remain-min",
        "smallRemainMinTimeSeconds",
        "value",
    ),
    (
        "template-lottery-remain-max",
        "smallRemainMaxTimeSeconds",
        "value",
    ),
    (
        "template-lottery-online-enabled",
        "smallLimitOnlineTotal",
        "enabled",
    ),
    (
        "template-lottery-online-max",
        "smallLimitOnlineTotal",
        "value",
    ),
    (
        "template-lottery-lucky-enabled",
        "smallMiniMumPackageSize",
        "enabled",
    ),
    (
        "template-lottery-lucky-free",
        "smallMiniMumPackageSize",
        "free",
    ),
    (
        "template-lottery-lucky-paid",
        "smallMiniMumPackageSize",
        "paid",
    ),
    ("template-lottery-hit-enabled", "hitRate", "enabled"),
    ("template-lottery-hit-min", "hitRate", "value"),
    (
        "template-lottery-second-inspect-enabled",
        "secondInspect",
        "enabled",
    ),
    (
        "template-lottery-second-inspect-free",
        "secondInspect",
        "free",
    ),
    (
        "template-lottery-second-inspect-paid",
        "secondInspect",
        "paid",
    ),
    (
        "template-lottery-spend-total-enabled",
        "spendDiamondLimit",
        "enabled",
    ),
    ("template-lottery-spend-total", "spendDiamondLimit", "value"),
    (
        "template-lottery-spend-cycle-enabled",
        "cycleLargeSpendDiamondLimit",
        "enabled",
    ),
    (
        "template-lottery-spend-cycle",
        "cycleLargeSpendDiamondLimit",
        "value",
    ),
];

const RED: &[Field] = &[
    (
        "template-red-average-enabled",
        "redBagSingleAverageFilter",
        "enabled",
    ),
    (
        "template-red-average-min",
        "redBagSingleAverageFilter",
        "value",
    ),
    (
        "template-red-average-max",
        "redBagSingleAverageFilter",
        "max",
    ),
    (
        "template-red-total-enabled",
        "redBagTotalDiamonds",
        "enabled",
    ),
    ("template-red-total-min", "redBagTotalDiamonds", "value"),
    ("template-red-total-max", "redBagTotalDiamonds", "max"),
    (
        "template-red-copies-enabled",
        "redBagCopiesCount",
        "enabled",
    ),
    ("template-red-copies-min", "redBagCopiesCount", "value"),
    (
        "template-red-online-enabled",
        "redBagLimitOnlineTotal",
        "enabled",
    ),
    ("template-red-online-max", "redBagLimitOnlineTotal", "value"),
    (
        "template-red-time-enabled",
        "redBagRemainTimeSeconds",
        "enabled",
    ),
    (
        "template-red-time-min",
        "redBagRemainMinTimeSeconds",
        "value",
    ),
    (
        "template-red-time-max",
        "redBagRemainMaxTimeSeconds",
        "value",
    ),
    (
        "template-red-panel-time-enabled",
        "redBagGrabFirst",
        "enabled",
    ),
    ("template-red-panel-time-max", "redBagGrabFirst", "value"),
    (
        "template-red-spend-total-enabled",
        "redBagSpendDiamondLimit",
        "enabled",
    ),
    (
        "template-red-spend-total",
        "redBagSpendDiamondLimit",
        "value",
    ),
    (
        "template-red-spend-cycle-enabled",
        "cycleRedBagSpendDiamondLimit",
        "enabled",
    ),
    (
        "template-red-spend-cycle",
        "cycleRedBagSpendDiamondLimit",
        "value",
    ),
    (
        "template-red-before-join-enabled",
        "beforeJoinWait",
        "enabled",
    ),
    (
        "template-red-before-join-min",
        "beforeJoinWaitMinSeconds",
        "value",
    ),
    (
        "template-red-before-join-max",
        "beforeJoinWaitMaxSeconds",
        "value",
    ),
    (
        "template-red-after-draw-enabled",
        "afterDrawWaitDuration",
        "enabled",
    ),
    (
        "template-red-after-draw-min",
        "afterDrawWaitMinDuration",
        "value",
    ),
    (
        "template-red-after-draw-max",
        "afterDrawWaitMaxDuration",
        "value",
    ),
];
