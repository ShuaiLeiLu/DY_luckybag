use crate::web::{ViewText, units};
use std::{cell::RefCell, collections::HashMap};

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn task_message_units() -> usize;
    fn task_badge(label: *const u16, len: usize, tone: *const u8, tlen: usize, raw: bool);
    fn task_clock(label: *const u16, len: usize);
    fn task_mark_running();
    fn task_audio_key(index: usize) -> usize;
    fn task_audio_status(index: usize) -> usize;
    fn task_audio_message(index: usize) -> usize;
    fn task_win_count(index: usize, red_bag: bool) -> f64;
    fn task_play_sound(key: *const u8, len: usize);
}

fn read_units(len: usize) -> String {
    String::from_utf16_lossy(&units(len).collect::<Vec<_>>())
}

fn active(status: &str) -> bool {
    matches!(status, "waiting" | "prepared" | "joined")
}

fn error(status: &str, label: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "滑块",
        "掉线",
        "禁言",
        "看不到福袋",
        "未找到福袋",
        "余额不足",
        "浏览器被主动关闭",
        "浏览器断开连接",
        "意外退出",
        "任务异常",
        "失败",
    ];
    let contains = |word: &str| {
        label
            .as_bytes()
            .windows(word.len())
            .any(|s| s == word.as_bytes())
    };
    !contains("任务完成")
        && (matches!(status, "failed" | "unconfirmed")
            || KEYWORDS.iter().any(|word| contains(word)))
}

pub(crate) fn task_is_active(status_len: usize) -> bool {
    active(&read_units(status_len))
}

struct AudioState {
    wins: f64,
    won: bool,
    error: bool,
    message: Vec<u16>,
    seen: bool,
}

thread_local! {
    static SOUNDS: RefCell<HashMap<Vec<u16>, AudioState>> = RefCell::default();
}

fn task_sound_events(count: usize) -> u32 {
    SOUNDS.with_borrow_mut(|previous| {
        let mut events = 0;
        for index in 0..count {
            let key_len = unsafe { task_audio_key(index) };
            if key_len == 0 {
                continue;
            }
            let key = units(key_len).collect();
            let status = read_units(unsafe { task_audio_status(index) });
            let message: Vec<_> = units(unsafe { task_audio_message(index) }).collect();
            let value = |red| {
                let n = unsafe { task_win_count(index, red) };
                if n.is_nan() { 0.0 } else { n }
            };
            let wins = value(false) + value(true);
            let won = status == "won";
            let error = error(&status, &String::from_utf16_lossy(&message));
            if let Some(old) = previous.get(&key) {
                if wins > old.wins || (won && !old.won) {
                    events |= 1;
                }
                if error && (!old.error || (!message.is_empty() && message != old.message)) {
                    events |= 2;
                }
            }
            previous.insert(
                key,
                AudioState {
                    wins,
                    won,
                    error,
                    message,
                    seen: true,
                },
            );
        }
        previous.retain(|_, row| std::mem::take(&mut row.seen));
        events
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn task_play_sound_events(count: usize) {
    let events = task_sound_events(count);
    for (bit, key) in [(1, "playWinSound"), (2, "playErrorSound")] {
        if events & bit != 0 {
            unsafe { task_play_sound(key.as_ptr(), key.len()) };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn task_display(
    status_len: usize,
    present: bool,
    custom: bool,
    queued: bool,
    stopped: bool,
    fill: bool,
    deadline: f64,
    now_ms: f64,
    window_row: bool,
) -> bool {
    let status = read_units(status_len);
    let fallback = if !present {
        if stopped {
            "已停止任务"
        } else {
            "等待启动任务"
        }
    } else if custom {
        ""
    } else {
        match status.as_str() {
            "waiting" if queued => "排队中",
            "waiting" => "等待直播间",
            "prepared" => "等待参与",
            "joined" => "等待开奖",
            "won" => "已中奖",
            "lost" => "未中奖",
            "unconfirmed" => "开奖未确认",
            "failed" => "任务失败",
            "stopped" => "已停止任务",
            "completed" => "任务完成",
            _ => "",
        }
    };
    let mut label = ViewText::default();
    let raw = fallback.is_empty();
    if raw {
        label.append_view(unsafe { task_message_units() });
    } else {
        label.literal(fallback);
    }
    let label_text = String::from_utf16_lossy(&label.0);
    let running = active(&status);
    let rest = "休息中：";
    let prefix = running && fill && !label_text.starts_with(rest);
    let tone = if error(&status, &label_text) {
        "error"
    } else if running || status == "won" {
        "running"
    } else {
        "neutral"
    };
    if prefix {
        drop(label.0.splice(..0, rest.encode_utf16()));
    }
    unsafe {
        task_badge(
            label.0.as_ptr(),
            label.0.len(),
            tone.as_ptr(),
            tone.len(),
            raw && !prefix,
        )
    };
    label.0.clear();
    let remaining = ((deadline * 1000.0 - now_ms) / 1000.0).ceil();
    if running && deadline.is_finite() && deadline > 0.0 && remaining.is_finite() && remaining > 0.0
    {
        label.number((remaining / 60.0).floor(), false);
        if label.0.len() == 1 {
            label.0.insert(0, u16::from(b'0'));
        }
        let seconds = (remaining % 60.0) as u32;
        label.literal(&format!(":{seconds:02}"));
    } else {
        label.literal("-");
    }
    unsafe { task_clock(label.0.as_ptr(), label.0.len()) };
    if running && window_row {
        unsafe { task_mark_running() };
    }
    running
}
