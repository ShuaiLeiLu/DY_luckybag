use std::cell::Cell;
#[cfg(target_arch = "wasm32")]
mod storage;

thread_local! {
    // A newer restore invalidates every older response, even when it targets the same user.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

struct Restore {
    replace_user: bool,
    use_password: bool,
    decrypt: bool,
}

fn plan(
    preserve_typed_user: bool,
    has_typed_user: bool,
    has_saved_user: bool,
    typed_matches_saved: bool,
    saved_is_trimmed: bool,
    remember: bool,
    has_ciphertext: bool,
) -> Restore {
    let replace_user = has_saved_user && (!preserve_typed_user || !has_typed_user);
    // The original form trims the active field before comparing it with the
    // verbatim storage record, including after replacing that field.
    let matches = if replace_user {
        saved_is_trimmed
    } else {
        typed_matches_saved
    };
    let use_password = has_saved_user && matches && remember;
    Restore {
        replace_user,
        use_password,
        decrypt: use_password && has_ciphertext,
    }
}

fn next_attempt() -> u64 {
    let next = GENERATION.get().wrapping_add(1);
    GENERATION.set(next);
    next
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn restore_remember(checked: bool);
    fn restore_username();
    fn restore_password(use_saved: bool);
    fn restore_decrypt(attempt: u64);
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn auth_restore_begin(
    preserve: bool,
    typed: bool,
    saved: bool,
    matches: bool,
    trimmed: bool,
    remember: bool,
    ciphertext: bool,
) {
    let attempt = next_attempt();
    let result = plan(
        preserve, typed, saved, matches, trimmed, remember, ciphertext,
    );
    unsafe {
        restore_remember(remember);
        if result.replace_user {
            restore_username();
        }
        restore_password(result.use_password);
        if result.decrypt {
            restore_decrypt(attempt);
        }
    }
}

#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn auth_restore_accept(
    attempt: u64,
    authenticated: bool,
    field_empty: bool,
    same_user: bool,
    remember: bool,
) -> bool {
    attempt == GENERATION.get()
        && !authenticated
        && !super::auth_view::auth_registering()
        && field_empty
        && same_user
        && remember
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_user_and_untrimmed_legacy_records_keep_their_original_behavior() {
        let typed = plan(true, true, true, false, true, true, true);
        assert!(!typed.replace_user && !typed.use_password && !typed.decrypt);
        let spaced = plan(false, true, true, false, false, true, true);
        assert!(spaced.replace_user && !spaced.use_password && !spaced.decrypt);
        let blank = plan(true, false, true, false, true, true, true);
        assert!(blank.replace_user && blank.use_password && blank.decrypt);
        let unchecked = plan(false, false, true, false, true, false, true);
        assert!(unchecked.replace_user && !unchecked.use_password && !unchecked.decrypt);
    }

    #[test]
    fn only_the_current_attempt_can_fill_an_eligible_field() {
        let first = next_attempt();
        let latest = next_attempt();
        assert!(!auth_restore_accept(first, false, true, true, true));
        assert!(auth_restore_accept(latest, false, true, true, true));
        assert!(!auth_restore_accept(latest, true, true, true, true));
        assert!(!auth_restore_accept(latest, false, false, true, true));
        assert!(!auth_restore_accept(latest, false, true, false, true));
        assert!(!auth_restore_accept(latest, false, true, true, false));
    }
}
