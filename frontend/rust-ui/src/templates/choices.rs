#[derive(Clone, Copy)]
enum Input {
    Text,
    Number,
    Toggle,
    RoomLimit,
}

struct Choice {
    selector: &'static str,
    key: &'static str,
    input: Input,
    radio: bool,
    merge_defaults: bool,
}

const CHOICES: &[Choice] = &[
    Choice {
        selector: r#"input[name="template-rest-type"]"#,
        key: "cycleRestType",
        input: Input::Number,
        radio: true,
        merge_defaults: true,
    },
    Choice {
        selector: "#template-rest-template",
        key: "cycleRestTaskTemplateId",
        input: Input::Text,
        radio: false,
        merge_defaults: true,
    },
    Choice {
        selector: "#template-lottery-strategy",
        key: "bagMixStrategy",
        input: Input::Text,
        radio: false,
        merge_defaults: false,
    },
    Choice {
        selector: r#"input[name="template-join-count-mode"],input[name="template-red-join-count-mode"]"#,
        key: "joinCountMode",
        input: Input::Text,
        radio: true,
        merge_defaults: false,
    },
    Choice {
        selector: r#"input[name="template-room-selection"],input[name="template-red-room-selection"]"#,
        key: "selectLiveRoom",
        input: Input::Number,
        radio: true,
        merge_defaults: false,
    },
    Choice {
        selector: "#template-allow-adjustment,#template-red-allow-adjustment",
        key: "allowAdjustment",
        input: Input::Toggle,
        radio: false,
        merge_defaults: false,
    },
    Choice {
        selector: "#template-priority-thousand",
        key: "priorityOneThousand",
        input: Input::Toggle,
        radio: false,
        merge_defaults: false,
    },
    Choice {
        selector: "#template-room-account-limit,#template-red-room-account-limit",
        key: "maxAccountsPerRoom",
        input: Input::RoomLimit,
        radio: false,
        merge_defaults: false,
    },
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_bind_choice(selector: *const u8, len: usize, index: usize);
    fn template_choice_text(key: *const u8, len: usize, defaults: bool);
    fn template_choice_number(key: *const u8, len: usize, value: f64, defaults: bool);
    fn template_choice_toggle(key: *const u8, len: usize, checked: bool);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_bind_choices() {
    for (index, field) in CHOICES.iter().enumerate() {
        unsafe { template_bind_choice(field.selector.as_ptr(), field.selector.len(), index) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_choice_change(index: usize, checked: bool, number: f64) {
    let Some(field) = CHOICES.get(index) else {
        return;
    };
    if field.radio && !checked {
        return;
    }
    let key = field.key.as_ptr();
    let len = field.key.len();
    unsafe {
        match field.input {
            Input::Text => template_choice_text(key, len, field.merge_defaults),
            Input::Number => template_choice_number(key, len, number, field.merge_defaults),
            Input::Toggle => template_choice_toggle(key, len, checked),
            Input::RoomLimit => {
                template_choice_number(key, len, super::room_account_limit(number).into(), false)
            }
        }
    }
}
