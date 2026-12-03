use std::io;
use std::ptr::{null, null_mut};

use base64::{
    Engine, alphabet,
    engine::general_purpose::{GeneralPurpose, NO_PAD},
};
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};
use zhisuan_desktop::Reply;

const REMEMBERED_ENCODING: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    NO_PAD.with_decode_allow_trailing_bits(true),
);

pub(super) fn valid_name(user: &str) -> bool {
    (6..=20).contains(&user.len()) && user.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub(super) fn remember_login_reply(reply: &mut Reply, payload: &Value) {
    if reply.code == 200
        && payload["rememberPassword"] == true
        && let Some(password) = payload["password"].as_str()
        && let Some(account) = reply.data.as_object_mut()
        && let Some(user) = account.get("userName").and_then(Value::as_str)
        && let Ok(protected) = protect(user, password)
    {
        if account.get("expireTime").and_then(Value::as_i64) == Some(0) {
            account.remove("expireTime");
        }
        account.insert("protectedPassword".into(), json!(protected));
    }
}

fn protect(user: &str, password: &str) -> io::Result<String> {
    if !valid_name(user) || !(1..=72).contains(&password.len()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let input = Zeroizing::new(password.as_bytes().to_vec());
    let protected = crypt(user, &input, false)?;
    Ok(REMEMBERED_ENCODING.encode(&protected))
}

pub(super) fn recover(user: &str, encoded: &str) -> io::Result<String> {
    if !valid_name(user) || encoded.is_empty() || encoded.len() > 4096 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let encrypted = decode_ciphertext(encoded).map_err(|_| io::ErrorKind::InvalidData)?;
    let plain = crypt(user, &encrypted, true)?;
    if !(1..=72).contains(&plain.len()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    std::str::from_utf8(&plain)
        .map(str::to_owned)
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

fn decode_ciphertext(encoded: &str) -> Result<Vec<u8>, base64::DecodeError> {
    // Go's RawStdEncoding accepts line breaks in stored ciphertext.
    if encoded.contains(['\r', '\n']) {
        REMEMBERED_ENCODING.decode(encoded.replace(['\r', '\n'], ""))
    } else {
        REMEMBERED_ENCODING.decode(encoded)
    }
}

fn crypt(user: &str, input: &[u8], decrypt: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    if input.is_empty() || input.len() > 4096 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let entropy = [
        b"ZhisuanLocal remembered login\0".as_slice(),
        user.as_bytes(),
    ]
    .concat();
    let input = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: entropy.len() as u32,
        pbData: entropy.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // DPAPI allocates the output with LocalAlloc and does not modify the input buffers.
    unsafe {
        let ok = if decrypt {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        let error = (ok == 0).then(io::Error::last_os_error);
        let result = if output.pbData.is_null() || !(1..=4096).contains(&output.cbData) {
            Err(error.unwrap_or_else(|| io::ErrorKind::InvalidData.into()))
        } else {
            let buffer = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
            let result = error.map_or_else(|| Ok(Zeroizing::new(buffer.to_vec())), Err);
            if decrypt {
                buffer.zeroize();
            }
            result
        };
        if !output.pbData.is_null() {
            LocalFree(output.pbData.cast());
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_original_go_base64_input_format() {
        assert_eq!(decode_ciphertext("Zg").unwrap(), b"f");
        assert_eq!(decode_ciphertext("Z\rg\n").unwrap(), b"f");
        assert_eq!(decode_ciphertext("Zh").unwrap(), b"f");
        for invalid in ["Zg==", "Zg ", "Z"] {
            assert!(decode_ciphertext(invalid).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn dpapi_uses_the_existing_user_scope_and_rejects_other_accounts() {
        let ciphertext = protect("local01", "synthetic password").unwrap();
        assert_eq!(
            recover("local01", &ciphertext).unwrap(),
            "synthetic password"
        );
        let (start, end) = ciphertext.split_at(4);
        assert_eq!(
            recover("local01", &format!("{start}\r\n{end}")).unwrap(),
            "synthetic password"
        );
        assert!(recover("local02", &ciphertext).is_err());
        assert!(recover("local01", "??").is_err());
    }

    #[test]
    fn successful_remembered_login_omits_only_zero_expiry_and_returns_old_ciphertext_format() {
        const PASSWORD: &str = "本地测试 пароль";
        for expiry in [0, 123, -7] {
            let mut reply = Reply::data(json!({"userName":"local01","expireTime":expiry}));
            remember_login_reply(
                &mut reply,
                &json!({"rememberPassword":true,"password":PASSWORD}),
            );
            let ciphertext = reply.data["protectedPassword"].as_str().unwrap().to_owned();
            assert!(!ciphertext.contains('='));
            assert_eq!(recover("local01", &ciphertext).unwrap(), PASSWORD);
            assert!(recover("LOCAL01", &ciphertext).is_err());
            assert_eq!(
                reply
                    .data
                    .as_object_mut()
                    .unwrap()
                    .remove("protectedPassword"),
                Some(json!(ciphertext))
            );
            let expected = if expiry == 0 {
                json!({"userName":"local01"})
            } else {
                json!({"userName":"local01","expireTime":expiry})
            };
            assert_eq!(reply.data, expected);
        }
    }

    #[test]
    fn failed_or_unchecked_remembered_login_keeps_the_original_reply() {
        let long_password = "密".repeat(25);
        for (code, user, remember, password) in [
            (400, "local01", true, "fixture"),
            (200, "local01", false, "fixture"),
            (200, "local01", true, ""),
            (200, "local01", true, long_password.as_str()),
            (200, "bad!name", true, "fixture"),
        ] {
            let data = json!({"userName":user,"expireTime":0});
            let mut reply = Reply {
                code,
                ..Reply::data(data.clone())
            };
            remember_login_reply(
                &mut reply,
                &json!({"rememberPassword":remember,"password":password}),
            );
            assert_eq!(reply.code, code);
            assert_eq!(reply.data, data);
        }
    }
}
