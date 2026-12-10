use std::cell::Cell;

thread_local! { static REGISTERING: Cell<bool> = const { Cell::new(false) }; }

pub(crate) fn auth_registering() -> bool {
    REGISTERING.get()
}

fn submit_text(loading: bool, resetting: bool) -> &'static str {
    match (loading, resetting, auth_registering()) {
        (true, true, _) => "重置中…",
        (true, _, true) => "注册中…",
        (true, _, false) => "登录中…",
        (false, _, true) => "完成注册",
        (false, _, false) => "立即登录",
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod web {
    use super::*;

    use crate::dom::{attribute, boolean, focus, property, remove, toggle_class};

    fn tab(selector: &str, selected: bool) {
        toggle_class(selector, "is-active", selected);
        attribute(
            selector,
            "aria-selected",
            if selected { "true" } else { "false" },
        );
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn auth_focus_entry(has_user: bool, has_password: bool) {
        focus(if !has_user {
            "#username"
        } else if !has_password {
            "#password"
        } else {
            "#auth-submit"
        });
    }

    const FIELDS: [(&str, &str); 4] = [
        ("#username", "#username-error"),
        ("#password", "#password-error"),
        ("#confirm-password", "#confirm-password-error"),
        ("#invite-code", "#invite-code-error"),
    ];

    fn field_error(field: usize, message: &str) {
        let (input, error) = FIELDS[field];
        toggle_class(input, "is-invalid", !message.is_empty());
        if message.is_empty() {
            remove(input, "aria-invalid");
        } else {
            attribute(input, "aria-invalid", "true");
        }
        property(error, "textContent", message);
    }

    pub(crate) fn auth_clear_errors() {
        for i in 0..FIELDS.len() {
            field_error(i, "");
        }
    }

    pub(crate) fn auth_show_error(code: u32) -> bool {
        let (field, message) = match code {
            1 => (0, "请输入用户名"),
            2 => (0, "用户名长度须为 6–20 个字符"),
            3 => (0, "用户名只能包含英文字母和数字"),
            4 => (1, "请输入密码"),
            5 => (1, "密码长度须为 6–20 个字符"),
            6 => (2, "请再次输入密码以确认"),
            7 => (2, "两次输入的密码不一致"),
            8 => (3, "邀请码格式不正确"),
            _ => return false,
        };
        field_error(field, message);
        focus(FIELDS[field].0);
        true
    }

    fn show_strength(level: u32) {
        let (name, label) = match level {
            1 => ("weak", "强度：弱"),
            2 => ("medium", "强度：中"),
            3 => ("strong", "强度：强"),
            _ => ("", ""),
        };
        boolean("#password-strength", "hidden", name.is_empty());
        if name.is_empty() {
            remove("#password-strength", "data-level");
        } else {
            attribute("#password-strength", "data-level", name);
        }
        property("#password-strength-label", "textContent", label);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn auth_input(
        field: usize,
        password_len: usize,
        confirmed: bool,
        matches: bool,
    ) {
        if field >= FIELDS.len() {
            return;
        }
        field_error(field, "");
        if field == 1 {
            let level = if auth_registering() {
                crate::password_level(password_len, crate::web::units(password_len))
            } else {
                0
            };
            show_strength(level);
        }
        if confirmed && !matches && (field == 2 || (field == 1 && auth_registering())) {
            field_error(2, "两次输入的密码不一致");
        } else if field == 1 && auth_registering() && confirmed {
            field_error(2, "");
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn auth_password_visible(confirm: bool, visible: bool) {
        let (field, button, icon) = if confirm {
            (
                "#confirm-password",
                "#toggle-confirm-password-visibility",
                "#toggle-confirm-password-visibility use",
            )
        } else {
            (
                "#password",
                "#toggle-password-visibility",
                "#toggle-password-visibility use",
            )
        };
        let label = if visible {
            "隐藏密码"
        } else {
            "显示密码"
        };
        property(field, "type", if visible { "text" } else { "password" });
        attribute(
            button,
            "aria-pressed",
            if visible { "true" } else { "false" },
        );
        attribute(button, "aria-label", label);
        property(button, "title", label);
        attribute(
            icon,
            "href",
            if visible {
                "#icon-eye-off"
            } else {
                "#icon-eye"
            },
        );
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn auth_set_mode(registering: bool) {
        REGISTERING.set(registering);
        auth_clear_errors();
        show_strength(0);
        property("#auth-submit", "textContent", submit_text(false, false));
        property(
            "#auth-subtitle",
            "textContent",
            if registering {
                "创建本地工作台账号"
            } else {
                "登录本地工作台账号"
            },
        );
        tab("#auth-tab-login", !registering);
        tab("#auth-tab-register", registering);
        for field in ["#password", "#confirm-password", "#invite-code"] {
            property(field, "value", "");
        }
        property(
            "#password",
            "autocomplete",
            if registering {
                "new-password"
            } else {
                "current-password"
            },
        );
        property(
            "#password",
            "placeholder",
            if registering {
                "请输入 6–20 位密码"
            } else {
                "请输入密码"
            },
        );
        auth_password_visible(false, false);
        auth_password_visible(true, false);
        for field in [
            "#confirm-password-field",
            "#invite-code-field",
            "#username-hint",
        ] {
            boolean(field, "hidden", !registering);
        }
        boolean("#password-capslock", "hidden", true);
        boolean("#auth-options", "hidden", registering);
        if registering {
            boolean("#remember-password", "checked", false);
        }
    }

    pub(crate) fn auth_busy(loading: bool, resetting: bool) {
        for field in [
            "#username",
            "#password",
            "#confirm-password",
            "#invite-code",
            "#remember-password",
            "#auth-reset-account",
            "#auth-tab-login",
            "#auth-tab-register",
            "#toggle-password-visibility",
            "#toggle-confirm-password-visibility",
        ] {
            boolean(field, "disabled", loading);
        }
        property(
            "#auth-submit",
            "textContent",
            submit_text(loading, resetting),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_and_pending_action_select_original_button_labels() {
        for (mode, idle, pending) in [
            (false, "立即登录", "登录中…"),
            (true, "完成注册", "注册中…"),
        ] {
            REGISTERING.set(mode);
            assert_eq!(submit_text(false, false), idle);
            assert_eq!(submit_text(true, false), pending);
            assert_eq!(submit_text(true, true), "重置中…");
        }
    }
}
