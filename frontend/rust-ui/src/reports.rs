/// The old view used Math.round, whose halfway rule rounds toward positive infinity.
pub fn hundredths(value: f64) -> f64 {
    let scaled = value * 100.0;
    let below = scaled.floor();
    (below + f64::from(scaled - below >= 0.5)) / 100.0
}

pub fn overview(lottery: [f64; 4], packet: [f64; 4]) -> [f64; 6] {
    let [joins, wins, earned, spent] = std::array::from_fn(|i| lottery[i] + packet[i]);
    [
        joins,
        wins,
        win_rate(wins, joins),
        hundredths(earned),
        hundredths(spent),
        hundredths(earned - spent),
    ]
}

pub fn win_rate(wins: f64, joins: f64) -> f64 {
    if joins <= 0.0 {
        0.0
    } else {
        wins / joins * 100.0
    }
}

#[cfg(target_arch = "wasm32")]
fn duration(value: f64, mut emit: impl FnMut(f64, &'static str)) -> bool {
    let seconds = value.floor();
    if seconds.is_nan() || seconds <= 0.0 {
        return false;
    }
    if seconds >= 3600.0 {
        emit((seconds / 3600.0).floor(), "时");
    }
    if seconds >= 60.0 {
        emit(((seconds % 3600.0) / 60.0).floor(), "分");
    }
    emit(seconds % 60.0, "秒");
    true
}

#[cfg(target_arch = "wasm32")]
mod row;

pub fn page_count(total: f64, size: f64) -> f64 {
    (total / size).ceil().max(1.0)
}

pub fn jump_to_page(input: f64, pages: f64) -> f64 {
    input.floor().max(1.0).min(pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn balances_combine_before_rounding() {
        assert_eq!(overview([0.0; 4], [0.0; 4]), [0.0; 6]);
        assert_eq!(
            overview([3.0, 1.0, 0.125, 0.25], [1.0, 0.0, 0.0, 0.0]),
            [4.0, 1.0, 25.0, 0.13, 0.25, -0.12]
        );
        assert_eq!(hundredths(0.004 + 0.004), 0.01);
    }
    #[test]
    fn paging_covers_empty_partial_and_typed_targets() {
        assert_eq!(page_count(0.0, 20.0), 1.0);
        assert_eq!(page_count(21.0, 20.0), 2.0);
        for (typed, page) in [(f64::NAN, 1.0), (-5.0, 1.0), (2.8, 2.0), (100.0, 3.0)] {
            assert_eq!(jump_to_page(typed, 3.0), page);
        }
    }
}
