#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_bound(key: *const u8, len: usize, upper: bool, presence: bool) -> f64;
    fn template_validation_reference() -> usize;
    fn template_validation_trimmed_reference(start: usize, end: usize);
    fn template_validation_target_count() -> usize;
    fn template_validation_target_match(index: usize, source: u32) -> bool;
    fn template_validation_target_is_current(index: usize) -> bool;
    fn template_validation_target_kind(index: usize) -> u32;
    fn template_validation_text(ptr: *const u8, len: usize);
}

fn present(key: &str, upper: bool) -> bool {
    unsafe { template_bound(key.as_ptr(), key.len(), upper, true) != 0.0 }
}

fn number(key: &str, upper: bool) -> f64 {
    unsafe { template_bound(key.as_ptr(), key.len(), upper, false) }
}

fn reversed(key: &str) -> bool {
    present(key, false) && present(key, true) && number(key, false) > number(key, true)
}

fn rest_error(red: bool) -> &'static str {
    let len = unsafe { template_validation_reference() };
    let (start, end) = crate::web::trimmed_bounds(len);
    if start == end {
        return "请选择“休息期间执行”的目标模板";
    }
    unsafe { template_validation_trimmed_reference(start, end) };
    let count = unsafe { template_validation_target_count() };
    let target = (0..count).find(|&index| unsafe {
        (0..3).any(|source| template_validation_target_match(index, source))
            && !template_validation_target_is_current(index)
    });
    let Some(index) = target else {
        return "休息期间执行的目标模板不存在";
    };
    match unsafe { template_validation_target_kind(index) } {
        1 if red => "",
        2 if !red => "",
        _ => "休息期间执行的目标模板必须是相反任务类型",
    }
}

fn error(configured: bool, red: bool, custom: bool, total: bool, average: bool) -> &'static str {
    if !configured {
        return "模板配置无效";
    }
    if !red && custom {
        if !present("minAverageDiamond", false) || !present("maxAverageDiamond", false) {
            return "自定义福袋范围需要填写最小值和最大值";
        }
        let min = number("minAverageDiamond", false);
        let max = number("maxAverageDiamond", false);
        if !min.is_finite()
            || !max.is_finite()
            || min.trunc() != min
            || max.trunc() != max
            || min < 0.0
            || max > 1_000_000.0
        {
            return "自定义福袋范围必须在 0 至 1000000 钻之间";
        }
        if min > max {
            return "自定义福袋范围的最小值不能大于最大值";
        }
    }
    if red && total && reversed("redBagTotalDiamonds") {
        return "红包总价值范围的最小值不能大于最大值";
    }
    if red && average && reversed("redBagSingleAverageFilter") {
        return "红包单份均值范围的最小值不能大于最大值";
    }
    if number("cycleRestType", false) == 3.0 {
        return rest_error(red);
    }
    ""
}

#[unsafe(no_mangle)]
pub extern "C" fn template_validate(
    present: bool,
    red: bool,
    custom: bool,
    total: bool,
    average: bool,
) {
    let message = error(present, red, custom, total, average);
    unsafe { template_validation_text(message.as_ptr(), message.len()) }
}
