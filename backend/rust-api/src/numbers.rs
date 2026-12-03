use serde_json::Value;

pub(crate) fn js_number(value: &Value) -> Option<f64> {
    js_number_with_infinity(value).filter(|number| number.is_finite())
}

pub(crate) fn js_number_with_infinity(mut value: &Value) -> Option<f64> {
    while let Some(array) = value.as_array() {
        match array.as_slice() {
            [] => return Some(0.0),
            [item] if !item.is_boolean() => value = item,
            _ => return None,
        }
    }
    match value {
        Value::Null => Some(0.0),
        Value::Bool(boolean) => Some(if *boolean { 1.0 } else { 0.0 }),
        Value::Number(number) => number.as_f64().or_else(|| number.as_str().parse().ok()),
        Value::String(string) => {
            let text = string.trim_matches(|character: char| {
                (character.is_whitespace() && character != '\u{85}') || character == '\u{feff}'
            });
            let radix = match text.as_bytes() {
                [b'0', b'x' | b'X', ..] => Some(16),
                [b'0', b'o' | b'O', ..] => Some(8),
                [b'0', b'b' | b'B', ..] => Some(2),
                _ => None,
            };
            if let Some(radix) = radix {
                let digits = &text[2..];
                if digits.is_empty() || digits.starts_with('+') {
                    return None;
                }
                if let Ok(small) = u128::from_str_radix(digits, radix) {
                    return Some(small as f64);
                }
                return digits.chars().try_fold(0.0, |number, digit| {
                    Some(number * f64::from(radix) + f64::from(digit.to_digit(radix)?))
                });
            }
            match text {
                "" => Some(0.0),
                "Infinity" | "+Infinity" => Some(f64::INFINITY),
                "-Infinity" => Some(f64::NEG_INFINITY),
                _ if text.bytes().all(|byte| {
                    byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-')
                }) =>
                {
                    text.parse().ok()
                }
                _ => None,
            }
        }
        Value::Array(_) | Value::Object(_) => None,
    }
}

pub(crate) fn choice(value: &Value) -> &Value {
    if value.is_object() {
        &value["value"]
    } else {
        value
    }
}

pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(boolean) => *boolean,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(string) => !string.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}
