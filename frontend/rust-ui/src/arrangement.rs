#[cfg(target_arch = "wasm32")]
mod view;

use std::cell::Cell;

#[cfg(target_arch = "wasm32")]
const KEYS: [&str; 9] = [
    "startX", "startY", "width", "height", "col", "spaceX", "spaceY", "offsetX", "offsetY",
];
const DEFAULTS: [f64; 9] = [0.0, 0.0, 431.0, 378.0, 5.0, 5.0, 5.0, 20.0, 20.0];
const WIDTH: usize = 2;
const HEIGHT: usize = 3;
const COLUMNS: usize = 4;
const OFFSET_X: usize = 7;
const OFFSET_Y: usize = 8;

#[derive(Clone, Copy)]
struct Layout {
    numbers: [f64; 9],
    auto: bool,
    descending: bool,
}

impl Layout {
    const INITIAL: Self = Self {
        numbers: DEFAULTS,
        auto: false,
        descending: false,
    };

    fn value(self, field: usize, diagonal: bool) -> f64 {
        match (diagonal, field) {
            (true, WIDTH) => 800.0,
            (true, HEIGHT) => 600.0,
            _ => self.numbers[field],
        }
    }
}

thread_local! {
    static CURRENT: Cell<Layout> = const { Cell::new(Layout::INITIAL) };
}

// Stored layouts precede the current editor bounds. Keep all finite legacy
// values when loading, and apply editor constraints only to deliberate edits.
fn restored_number(field: usize, value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        DEFAULTS[field]
    }
}

fn arrangement_restore(field: usize, value: f64) {
    CURRENT.update(|mut layout| {
        layout.numbers[field] = restored_number(field, value);
        layout
    });
}

fn arrangement_edit(field: usize, value: f64) -> bool {
    let min = match field {
        COLUMNS => 1.0,
        OFFSET_X | OFFSET_Y => 0.0,
        _ => return false,
    };
    if value.fract() != 0.0 || !(min..=200.0).contains(&value) {
        return false;
    }
    arrangement_restore(field, value);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_layout_and_editor_have_different_bounds() {
        arrangement_restore(COLUMNS, 285.5);
        assert!(!arrangement_edit(COLUMNS, 0.0));
        assert_eq!(CURRENT.get().value(COLUMNS, false), 285.5);
        for value in [f64::NAN, f64::INFINITY, -1.0, 200.1, 0.25] {
            assert!(!arrangement_edit(OFFSET_X, value));
        }
        assert!(arrangement_edit(OFFSET_X, 0.0));
        assert!(arrangement_edit(COLUMNS, 200.0));
        arrangement_restore(COLUMNS, f64::NAN);
        assert_eq!(CURRENT.get().value(COLUMNS, false), 5.0);
    }
    #[test]
    fn diagonal_only_overrides_the_dispatched_size() {
        arrangement_restore(WIDTH, 720.0);
        arrangement_restore(HEIGHT, 480.0);
        CURRENT.update(|layout| Layout {
            auto: true,
            descending: true,
            ..layout
        });
        let layout = CURRENT.get();
        assert!(layout.auto && layout.descending);
        assert_eq!(layout.value(WIDTH, true), 800.0);
        assert_eq!(layout.value(HEIGHT, true), 600.0);
        assert_eq!(layout.value(WIDTH, false), 720.0);
        assert_eq!(layout.value(HEIGHT, false), 480.0);
    }
}
