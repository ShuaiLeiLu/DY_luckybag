//! Local form rules. WebView strings use UTF-16 code units, including unpaired surrogates.
#[cfg(target_arch = "wasm32")]
mod account_grid;
#[cfg(any(target_arch = "wasm32", test))]
mod arrangement;
#[cfg(target_arch = "wasm32")]
mod auth_events;
mod auth_view;
mod backpack;
#[cfg(target_arch = "wasm32")]
mod collection;
#[cfg(target_arch = "wasm32")]
mod confirm;
#[cfg(target_arch = "wasm32")]
mod dom;
mod history_view;
mod inventory;
#[cfg(target_arch = "wasm32")]
mod multiselect;
#[cfg(target_arch = "wasm32")]
mod operations;
mod remembered_login;
mod reports;
mod schedules;
#[cfg(target_arch = "wasm32")]
mod settings;
#[cfg(target_arch = "wasm32")]
mod shell;
#[cfg(target_arch = "wasm32")]
mod splitters;
#[cfg(target_arch = "wasm32")]
mod task_status;
mod templates;

fn js_whitespace(unit: u16) -> bool {
    matches!(unit, 9..=13 | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 |
        0x202f | 0x205f | 0x3000 | 0xfeff)
}

fn password_level(len: usize, units: impl Iterator<Item = u16>) -> u32 {
    if len == 0 {
        return 0;
    }
    let mut classes = 0_u8;
    for unit in units {
        classes |= match unit {
            97..=122 => 1,
            65..=90 => 2,
            48..=57 => 4,
            _ => 8,
        };
        if classes == 15 {
            break;
        }
    }
    let count = classes.count_ones();
    let score =
        u32::from(len >= 8) + u32::from(len >= 12) + u32::from(count >= 2) + u32::from(count >= 3);
    if len < 6 || score <= 1 {
        1
    } else if score == 2 {
        2
    } else {
        3
    }
}

fn credentials(user_len: usize, user: impl Iterator<Item = u16>, password_len: usize) -> u32 {
    if user_len == 0 {
        return 1;
    }
    if !(6..=20).contains(&user_len) {
        return 2;
    }
    if !user
        .into_iter()
        .all(|unit| u8::try_from(unit).is_ok_and(|c| c.is_ascii_alphanumeric()))
    {
        return 3;
    }
    if password_len == 0 {
        return 4;
    }
    if !(6..=20).contains(&password_len) {
        return 5;
    }
    0
}

fn registration(
    confirm_len: usize,
    matches: bool,
    invite_len: usize,
    mut invite: impl Iterator<Item = u16>,
) -> u32 {
    if confirm_len == 0 {
        return 6;
    }
    if !matches {
        return 7;
    }
    if invite_len > 64 || invite.any(|c| c < 32 || c == 127) {
        return 8;
    }
    0
}

#[cfg(target_arch = "wasm32")]
mod web {
    #[unsafe(no_mangle)]
    pub extern "C" fn ui_http_url(length: usize) -> bool {
        http_url(units(length))
    }

    pub(super) fn http_url(source: impl Iterator<Item = u16>) -> bool {
        let mut prefix = [0; 8];
        for (byte, unit) in prefix.iter_mut().zip(source) {
            *byte = u8::try_from(unit).unwrap_or(0).to_ascii_lowercase();
        }
        prefix.starts_with(b"http://") || &prefix == b"https://"
    }

    #[link(wasm_import_module = "view")]
    unsafe extern "C" {
        fn code_unit(index: usize) -> u32;
        fn view_copy_text(output: *mut u16, len: usize);
        fn view_number_text(value: f64, percent: bool) -> usize;
    }
    pub(super) fn units(len: usize) -> impl DoubleEndedIterator<Item = u16> + ExactSizeIterator {
        (0..len).map(|i| unsafe { code_unit(i) as u16 })
    }
    pub(super) fn trimmed_bounds(len: usize) -> (usize, usize) {
        let mut text = units(len);
        let Some(start) = text.position(|unit| !super::js_whitespace(unit)) else {
            return (0, 0);
        };
        let end = len
            - text
                .rev()
                .take_while(|&unit| super::js_whitespace(unit))
                .count();
        (start, end)
    }

    #[derive(Default)]
    pub(crate) struct ViewText(pub(crate) Vec<u16>);

    impl ViewText {
        pub(crate) fn literal(&mut self, value: &str) {
            self.0.extend(value.encode_utf16());
        }

        pub(crate) fn append_view(&mut self, len: usize) {
            let start = self.0.len();
            self.0.resize(start + len, 0);
            unsafe { view_copy_text(self.0[start..].as_mut_ptr(), len) };
        }

        pub(crate) fn number(&mut self, value: f64, percent: bool) {
            self.append_view(unsafe { view_number_text(value, percent) });
            if percent {
                self.literal("%");
            }
        }

        pub(crate) fn join(
            &mut self,
            count: usize,
            separator: &str,
            mut get: impl FnMut(usize) -> usize,
        ) {
            for index in 0..count {
                if index != 0 {
                    self.literal(separator);
                }
                self.append_view(get(index));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_validates_in_field_order_and_counts_utf16() {
        for (user, password, expected) in [
            ("", "", 1),
            ("用户", "", 2),
            ("abc💡d", "", 3),
            ("user01", "", 4),
            ("user01", "abcde", 5),
            ("user01", "💡💡💡", 0),
            ("User42", "123456789012345678901", 5),
        ] {
            assert_eq!(
                credentials(
                    user.encode_utf16().count(),
                    user.encode_utf16(),
                    password.encode_utf16().count()
                ),
                expected
            );
        }
    }
    #[test]
    fn password_indicator_preserves_all_four_states() {
        for (text, expected) in [
            ("", 0),
            ("Ab1!", 1),
            ("abcdef", 1),
            ("Ab1def", 2),
            ("Abcdef12", 3),
            ("abcdefghijkl", 2),
            ("💡💡💡a1", 3),
        ] {
            assert_eq!(
                password_level(text.encode_utf16().count(), text.encode_utf16()),
                expected
            );
        }
    }
    #[test]
    fn confirmation_precedes_optional_invite_validation() {
        for (length, matches, invite, expected) in [
            (0, false, "\x01", 6),
            (6, false, "\x01", 7),
            (6, true, "\x7f", 8),
            (6, true, "", 0),
        ] {
            assert_eq!(
                registration(length, matches, invite.len(), invite.encode_utf16()),
                expected
            );
        }
        for len in [64, 65] {
            assert_eq!(
                registration(6, true, len, std::iter::repeat_n(65, len)),
                if len == 64 { 0 } else { 8 }
            );
        }
    }
}
