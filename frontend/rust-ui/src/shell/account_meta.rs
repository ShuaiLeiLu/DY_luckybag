use crate::{
    dom::{boolean, property, property_utf16},
    web::{ViewText, trimmed_bounds},
};

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn meta_expiry(timestamp: f64) -> usize;
    fn meta_present(selector: *const u8, len: usize) -> bool;
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_account_meta(has_name: bool, raw_len: usize, timestamp: f64) {
    let mut name = ViewText::default();
    let mut masked_name = Vec::new();
    if has_name {
        let (start, end) = trimmed_bounds(raw_len);
        name.append_view(raw_len);
        let trimmed = &name.0[start..end];
        let len = trimmed.len();
        let (head, stars, tail) = if len == 11 && trimmed.iter().all(|u| (48..=57).contains(u)) {
            (3, 4, 4)
        } else if len <= 4 {
            (0, if len == 0 { 4 } else { len }, 0)
        } else {
            let visible = len - 4;
            (visible.div_ceil(2), 4, visible / 2)
        };
        masked_name.extend_from_slice(&trimmed[..head]);
        masked_name.resize(head + stars, u16::from(b'*'));
        masked_name.extend_from_slice(&trimmed[len - tail..]);
    }
    for (selector, masked) in [
        ("#statusbar-account-masked", true),
        ("#summary-username", false),
        ("#account-settings-name", false),
    ] {
        if has_name {
            property_utf16(
                selector,
                "textContent",
                if masked { &masked_name } else { &name.0 },
            );
        } else {
            property(selector, "textContent", "-");
        }
    }
    // Date's TimeClip accepts up to 100 million days from the epoch.
    let valid = timestamp > 0.0 && timestamp <= 8_640_000_000_000_000.0;
    let mut expiry = ViewText::default();
    if valid {
        expiry.append_view(unsafe { meta_expiry(timestamp) });
    }
    let write = |selector: &str, empty| {
        if valid {
            property_utf16(selector, "textContent", &expiry.0);
        } else {
            property(selector, "textContent", empty);
        }
    };
    let status = "#statusbar-expire-time";
    if unsafe { meta_present(status.as_ptr(), status.len()) } {
        write(status, "");
        if valid {
            let mut title = ViewText::default();
            title.literal("到期时间：");
            title.0.extend_from_slice(&expiry.0);
            property_utf16("#statusbar-expire-item", "title", &title.0);
        } else {
            property("#statusbar-expire-item", "title", "");
        }
        boolean("#statusbar-expire-item", "hidden", !valid);
    }
    write("#summary-expire-time", "-");
    write("#account-settings-expiry", "-");
}
