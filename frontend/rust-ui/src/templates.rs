#[cfg(target_arch = "wasm32")]
mod board_picker;
#[cfg(target_arch = "wasm32")]
mod choices;
#[cfg(target_arch = "wasm32")]
mod defaults;
#[cfg(target_arch = "wasm32")]
mod dialog;
#[cfg(target_arch = "wasm32")]
mod editor_events;
#[cfg(target_arch = "wasm32")]
mod fields;
#[cfg(target_arch = "wasm32")]
mod feedback;
#[cfg(target_arch = "wasm32")]
mod list;
#[cfg(target_arch = "wasm32")]
mod mutations;
#[cfg(target_arch = "wasm32")]
mod numeric;
#[cfg(target_arch = "wasm32")]
mod store;
#[cfg(target_arch = "wasm32")]
mod validation;
#[cfg(target_arch = "wasm32")]
mod view;

const DIAMOND: u32 = 1;
const GIFT: u32 = 2;
const ALL: u32 = DIAMOND | GIFT;

/// Each selected subtype contributes a category bit. Unrecognized subtypes set
/// a higher bit so an incompatible saved range is recomputed for older records.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn red_bag_range(saved: u32, selected: u32) -> u32 {
    if matches!(saved, DIAMOND | GIFT | ALL) && selected & !saved == 0 {
        return saved;
    }
    match selected & ALL {
        GIFT => GIFT,
        ALL => ALL,
        _ => DIAMOND,
    }
}

#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn room_account_limit(value: f64) -> u32 {
    if !value.is_finite() {
        return 1;
    }
    value.round().clamp(1.0, 20.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatible_saved_ranges_survive_edits_and_empty_selections() {
        for (saved, selected, expected) in [
            (ALL, DIAMOND, ALL),
            (GIFT, 0, GIFT),
            (0, 0, DIAMOND),
            (GIFT, DIAMOND, DIAMOND),
            (DIAMOND, GIFT, GIFT),
            (GIFT, ALL, ALL),
            (ALL, 4, DIAMOND),
            (ALL, GIFT | 4, GIFT),
        ] {
            assert_eq!(red_bag_range(saved, selected), expected);
        }
    }

    #[test]
    fn limits_round_and_clamp_legacy_values() {
        for (value, expected) in [
            (f64::NAN, 1),
            (f64::INFINITY, 1),
            (-5.0, 1),
            (0.0, 1),
            (2.49, 2),
            (2.5, 3),
            (19.5, 20),
            (25.0, 20),
        ] {
            assert_eq!(room_account_limit(value), expected);
        }
    }
}
