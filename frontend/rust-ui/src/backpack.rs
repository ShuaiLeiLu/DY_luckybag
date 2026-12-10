#[cfg(target_arch = "wasm32")]
mod clear;
#[cfg(target_arch = "wasm32")]
mod filters;
#[cfg(target_arch = "wasm32")]
mod groups;
#[cfg(target_arch = "wasm32")]
mod pane;
#[cfg(target_arch = "wasm32")]
mod query;
#[cfg(target_arch = "wasm32")]
mod sidebar;
#[cfg(target_arch = "wasm32")]
mod summary;
#[cfg(target_arch = "wasm32")]
mod view;
#[cfg(target_arch = "wasm32")]
pub(crate) use view::backpack_mount;

use std::cell::Cell;
#[cfg(target_arch = "wasm32")]
use std::cell::RefCell;

// The WebView supplies NFKC text in its native UTF-16 representation.
fn normalized(units: impl Iterator<Item = u16>) -> Vec<u16> {
    let mut name: Vec<_> = units.filter(|&u| !super::js_whitespace(u)).collect();
    if let Some((&41, head)) = name.split_last() {
        let suffix = head.iter().rposition(|&u| u == 41).map_or(0, |i| i + 1);
        if let Some(open) = head[suffix..].iter().position(|&u| u == 40) {
            name.truncate(suffix + open);
        }
    }
    name
}

fn contains(haystack: &[u16], needle: &[u16]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|part| part == needle)
}

#[derive(Default)]
struct GiftCount {
    filters: Vec<Vec<u16>>,
    total: f64,
}

impl GiftCount {
    fn filter(&mut self, text: impl Iterator<Item = u16>) {
        let filter = normalized(text);
        if !filter.is_empty() {
            self.filters.push(filter);
        }
    }

    fn add(&mut self, quantity: f64, text: impl Iterator<Item = u16>) {
        if quantity.is_nan() || quantity <= 0.0 {
            return;
        }
        if !self.filters.is_empty() {
            let name = normalized(text);
            if !self
                .filters
                .iter()
                .any(|f| contains(&name, f) || contains(f, &name))
            {
                return;
            }
        }
        self.total += quantity;
    }
}

#[derive(Clone, Copy, Default)]
struct Batch {
    id: u64,
    stop: bool,
    total: u32,
    next: u32,
    runnable: u32,
    success: u32,
    failed: u32,
    skipped: u32,
    sent: f64,
    diamonds: f64,
}

thread_local! {
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static VIEW: Cell<u64> = const { Cell::new(1) };
    static ACTION_BUSY: Cell<bool> = const { Cell::new(false) };
    static BATCH: Cell<Batch> = Cell::new(Batch::default());
    #[cfg(target_arch = "wasm32")]
    static COUNT: RefCell<GiftCount> = RefCell::default();
}

#[cfg(target_arch = "wasm32")]
mod count {
    use super::*;
    #[unsafe(no_mangle)]
    pub extern "C" fn backpack_count_begin() {
        COUNT.with_borrow_mut(|c| *c = GiftCount::default());
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn backpack_count_filter(len: usize) -> bool {
        COUNT.with_borrow_mut(|c| {
            c.filter(crate::web::units(len));
            !c.filters.is_empty()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn backpack_count_gift(quantity: f64, len: usize) {
        COUNT.with_borrow_mut(|c| c.add(quantity, crate::web::units(len)));
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn backpack_count_end() -> f64 {
        COUNT.with_borrow_mut(|c| std::mem::take(c).total)
    }
}

#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn backpack_view() -> u64 {
    VIEW.get()
}

fn backpack_begin_action() -> u64 {
    if ACTION_BUSY.replace(true) {
        0
    } else {
        VIEW.get()
    }
}

fn backpack_end_action(view: u64) -> bool {
    view == VIEW.get() && ACTION_BUSY.replace(false)
}

fn backpack_leave() {
    #[cfg(target_arch = "wasm32")]
    {
        sidebar::reset_filter();
        query::cancel();
    }
    VIEW.update(|view| view.wrapping_add(1).max(1));
    ACTION_BUSY.set(false);
    backpack_reset();
}

fn backpack_begin(total: u32, skipped: u32) -> u64 {
    let id = GENERATION.get().wrapping_add(1).max(1);
    GENERATION.set(id);
    BATCH.set(Batch {
        id,
        total,
        skipped,
        runnable: total.saturating_sub(skipped),
        ..Batch::default()
    });
    id
}

fn backpack_current(id: u64) -> bool {
    id != 0 && id == BATCH.get().id
}

fn backpack_state() -> u32 {
    let batch = BATCH.get();
    if batch.id == 0 {
        0
    } else if batch.stop {
        2
    } else {
        1
    }
}

fn backpack_stop() {
    BATCH.update(|b| Batch { stop: true, ..b });
}

fn backpack_reset() {
    BATCH.set(Batch::default());
}

fn backpack_take(id: u64) -> f64 {
    let batch = BATCH.get();
    if !backpack_current(id) || batch.stop || batch.next >= batch.runnable {
        return -1.0;
    }
    BATCH.set(Batch {
        next: batch.next + 1,
        ..batch
    });
    f64::from(batch.next)
}

fn backpack_record(id: u64, outcome: u32, quantity: f64, diamonds: f64) {
    if !backpack_current(id) {
        return;
    }
    BATCH.update(|mut b| {
        match outcome {
            0 => {
                b.success += 1;
                b.sent += quantity;
                b.diamonds += diamonds;
            }
            1 => b.failed += 1,
            2 => b.skipped += 1,
            _ => (),
        }
        b
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching_preserves_old_substrings_and_only_removes_the_last_suffix() {
        let mut count = GiftCount::default();
        count.filter(" 小 星 (限时) ".encode_utf16());
        for (name, n) in [
            ("大 小 星", 2.0),
            ("星", 1.0),
            ("(限时)", 3.0),
            ("其他", 5.0),
            ("星", -8.0),
        ] {
            count.add(n, name.encode_utf16());
        }
        assert_eq!(count.total, 6.0);
        assert_eq!(
            normalized("a(b)(c(d)".encode_utf16()),
            "a(b)".encode_utf16().collect::<Vec<_>>()
        );
    }
    #[test]
    fn stopping_keeps_inflight_receipts_and_reset_invalidates_old_workers() {
        let old = backpack_begin(4, 1);
        assert_eq!(BATCH.get().total, 4);
        assert_eq!(backpack_state(), 1);
        assert_eq!(backpack_take(old), 0.0);
        backpack_stop();
        assert_eq!(backpack_take(old), -1.0);
        backpack_record(old, 0, 2.0, 4.0);
        assert_eq!(BATCH.get().diamonds, 4.0);
        backpack_reset();
        let new = backpack_begin(1, 0);
        backpack_record(old, 1, 0.0, 0.0);
        assert_eq!(BATCH.get().failed, 0);
        assert_eq!(backpack_take(new), 0.0);
        assert_eq!(backpack_take(new), -1.0);
    }

    #[test]
    fn leaving_releases_the_action_without_unlocking_the_next_view() {
        let first = backpack_begin_action();
        assert_ne!(first, 0);
        assert_eq!(backpack_begin_action(), 0);
        backpack_leave();
        let second = backpack_begin_action();
        assert_eq!(second, backpack_view());
        assert_ne!(first, second);
        assert!(!backpack_end_action(first));
        assert_eq!(backpack_begin_action(), 0);
        assert!(backpack_end_action(second));
    }
}
