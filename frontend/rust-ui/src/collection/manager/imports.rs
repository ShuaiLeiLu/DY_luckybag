use std::collections::BTreeSet;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn manager_import_existing(index: usize) -> u32;
    fn manager_import_candidate(index: usize, manual: bool, trim: bool) -> u32;
    fn manager_import_status(index: usize) -> f64;
    fn manager_import_add(
        index: usize,
        manual: bool,
        prepared: bool,
        group: *const u8,
        group_len: usize,
        status: u32,
    );
    fn manager_import_counts(distinct: usize, duplicates: usize);
    fn manager_import_metric(key: *const u8, len: usize) -> usize;
    fn manager_import_result(added: usize, usable: usize, message: *const u8, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_plan_import(kind: u32, existing_count: usize, candidate_count: usize) {
    let (manual, trim, prepared, group, restored) = match kind {
        0 => (true, true, false, "手动添加", false),
        1 => (false, false, false, "", false),
        2 => (false, true, false, "自动导入", true),
        3 => (false, false, true, "", false),
        _ => return,
    };
    if candidate_count == 0 {
        unsafe { manager_import_counts(0, 0) };
        return;
    }
    let existing: BTreeSet<_> = (0..existing_count)
        .map(|i| unsafe { manager_import_existing(i) })
        .collect();
    let mut candidates = BTreeSet::new();
    let mut duplicates = 0;
    for index in 0..candidate_count {
        let key = unsafe { manager_import_candidate(index, manual, trim) };
        if key == 0 {
            continue;
        }
        if !candidates.insert(key) || existing.contains(&key) {
            duplicates += 1;
            continue;
        }
        let status = if restored {
            match unsafe { manager_import_status(index) } {
                0.0 => 0,
                2.0 => 2,
                _ => 1,
            }
        } else {
            0
        };
        unsafe { manager_import_add(index, manual, prepared, group.as_ptr(), group.len(), status) };
    }
    unsafe { manager_import_counts(candidates.len(), duplicates) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_usable_count(count: usize) -> usize {
    (0..count)
        .filter(|&i| unsafe { super::manager_row_status(i) } == 1.0)
        .count()
}

fn metric(key: &str) -> String {
    let len = unsafe { manager_import_metric(key.as_ptr(), key.len()) };
    String::from_utf16_lossy(&crate::web::units(len).collect::<Vec<_>>())
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_describe_import(
    received: usize,
    added: usize,
    usable: usize,
    new_usable: usize,
    duplicates: usize,
) {
    let empty = metric("empty");
    let malformed = metric("malformed");
    let failed = metric("detailFailed");
    let (usable, message) = if received == 0 {
        (
            0,
            format!(
                "没有获取到可导入的 CK（空值 {empty} 个，格式错误 {malformed} 个，读取失败 {failed} 个）"
            ),
        )
    } else {
        let prefix = if usable > 0 {
            "导入完成"
        } else {
            "导入完成，但没有可用 CK"
        };
        let invalid = added - new_usable;
        (
            usable,
            format!(
                "{prefix}：新增 {added} 个，可用 {new_usable} 个，失效 {invalid} 个，空值 {empty} 个，格式错误 {malformed} 个，读取失败 {failed} 个，重复 {duplicates} 个"
            ),
        )
    };
    unsafe { manager_import_result(added, usable, message.as_ptr(), message.len()) };
}
