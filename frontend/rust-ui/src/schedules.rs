#[cfg(target_arch = "wasm32")]
mod actions;
#[cfg(target_arch = "wasm32")]
mod editor;
#[cfg(target_arch = "wasm32")]
mod page;
#[cfg(target_arch = "wasm32")]
mod poll;
#[cfg(target_arch = "wasm32")]
mod save;
#[cfg(target_arch = "wasm32")]
mod sidebar;

pub(super) struct Card {
    pub label: &'static str,
    pub running: bool,
    pub disabled: bool,
    pub problem: bool,
}

pub(super) fn describe(state: &str, enabled: bool, message: bool, failure: bool) -> Card {
    let running = matches!(state, "starting" | "running" | "stopping");
    let disabled = !enabled && !running;
    let label = if disabled {
        "未启用"
    } else {
        match state {
            "starting" => "启动中",
            "running" => "运行中",
            "stopping" => "停止中",
            "completed" => "今日完成",
            "skipped" => "本时段已跳过",
            "interrupted" => "已中断",
            "error" | "failed" => "异常",
            "disabled" => "未启用",
            _ => "等待开始",
        }
    };
    let problem = message && (failure || matches!(state, "error" | "skipped" | "interrupted"));
    Card {
        label,
        running,
        disabled,
        problem,
    }
}

#[cfg(target_arch = "wasm32")]
fn describe_input(len: usize, enabled: bool, message: bool, failure: bool) -> Card {
    // The longest known state is "interrupted". Unknown states use the waiting label.
    let mut bytes = [0; 11];
    let state = bytes
        .get_mut(..len)
        .and_then(|buffer| {
            for (byte, unit) in buffer.iter_mut().zip(crate::web::units(len)) {
                *byte = u8::try_from(unit).ok()?;
            }
            std::str::from_utf8(buffer).ok()
        })
        .unwrap_or("");
    describe(state, enabled, message, failure)
}

#[cfg(target_arch = "wasm32")]
fn schedule_is_running(len: usize) -> bool {
    describe_input(len, false, false, false).running
}

pub(super) fn saved(
    previous: bool,
    current: bool,
    same_target: bool,
    skipped: bool,
) -> (&'static str, bool) {
    match (previous, current) {
        (true, true) if same_target => ("已保存，当前执行已改用新的结束时间", false),
        (true, true) => ("已保存，已按新配置重启当前执行", false),
        (false, true) => ("已保存，已按新时段立即开始执行", false),
        (true, false) => ("已保存，当前执行已结束", false),
        (false, false) if skipped => ("已保存，今日时段已结束，明天生效", true),
        (false, false) => ("定时任务已保存", false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_switch_preserves_inflight_status() {
        for (state, label) in [
            ("starting", "启动中"),
            ("running", "运行中"),
            ("stopping", "停止中"),
        ] {
            let card = describe(state, false, false, false);
            assert!(card.running && !card.disabled);
            assert_eq!(card.label, label);
        }
        let waiting = describe("future-state", true, false, false);
        assert_eq!(waiting.label, "等待开始");
        assert!(describe("completed", false, false, false).disabled);
    }

    #[test]
    fn problem_detail_depends_on_the_original_state_and_message() {
        assert!(!describe("failed", true, true, false).problem);
        assert!(describe("error", true, true, false).problem);
        assert!(describe("waiting", true, true, true).problem);
        assert!(!describe("skipped", true, false, false).problem);
    }

    #[test]
    fn stopping_the_previous_run_takes_precedence_over_skipped() {
        assert_eq!(
            saved(true, false, false, true),
            ("已保存，当前执行已结束", false)
        );
        assert!(saved(false, false, true, true).1);
        assert_ne!(
            saved(true, true, true, false),
            saved(true, true, false, false)
        );
    }
}
