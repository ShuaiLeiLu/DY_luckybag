use std::time::{SystemTime, UNIX_EPOCH};

const CUSTOM_ALPHABET: &[u8; 64] =
    b"Dkdpgh2ZmsQB80/MfvV36XI1R45-WUAlEixNLwoqYTOPuzKFjJnry79HbGcaStCe";
const UA_ALPHABET: &[u8; 64] = b"ckdp1h4ZKsUB80/Mfvw36XIgR25+WQAlEi7NLboqYTOPuzmFjJnryx9HVGDaStCe";
const MS_TOKEN_ALPHABET: &[u8; 62] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

pub(crate) fn build_ms_token(length: usize) -> String {
    let len = if length == 0 { 107 } else { length };
    let mut raw = vec![0u8; len];
    let _ = getrandom::fill(&mut raw);
    let mut out = String::with_capacity(len);
    for byte in raw {
        out.push(MS_TOKEN_ALPHABET[(byte as usize) % MS_TOKEN_ALPHABET.len()] as char);
    }
    out
}

fn sm3_digest(data: &[u8]) -> [u8; 32] {
    let mut reg: [u32; 8] = [
        1937774191, 1226093241, 388252375, 3666478592, 2842636476, 372324522, 3817729613,
        2969243214,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 132];
    for block in padded.as_chunks::<64>().0 {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..68 {
            let x = w[i - 16] ^ w[i - 9] ^ w[i - 3].rotate_left(15);
            let x = x ^ x.rotate_left(15) ^ x.rotate_left(23);
            w[i] = x ^ w[i - 13].rotate_left(7) ^ w[i - 6];
        }
        for i in 0..64 {
            w[i + 68] = w[i] ^ w[i + 4];
        }
        let mut v = reg;
        for j in 0..64 {
            let tj: u32 = if j < 16 { 2043430169 } else { 2055708042 };
            let ss1 = v[0]
                .rotate_left(12)
                .wrapping_add(v[4])
                .wrapping_add(tj.rotate_left((j % 32) as u32))
                .rotate_left(7);
            let ss2 = ss1 ^ v[0].rotate_left(12);
            let (ff, gg) = if j < 16 {
                (v[0] ^ v[1] ^ v[2], v[4] ^ v[5] ^ v[6])
            } else {
                (
                    (v[0] & v[1]) | (v[0] & v[2]) | (v[1] & v[2]),
                    (v[4] & v[5]) | (!v[4] & v[6]),
                )
            };
            let tt1 = ff
                .wrapping_add(v[3])
                .wrapping_add(ss2)
                .wrapping_add(w[j + 68]);
            let tt2 = gg.wrapping_add(v[7]).wrapping_add(ss1).wrapping_add(w[j]);
            v[3] = v[2];
            v[2] = v[1].rotate_left(9);
            v[1] = v[0];
            v[0] = tt1;
            v[7] = v[6];
            v[6] = v[5].rotate_left(19);
            v[5] = v[4];
            v[4] = tt2 ^ tt2.rotate_left(9) ^ tt2.rotate_left(17);
        }
        for i in 0..8 {
            reg[i] ^= v[i];
        }
    }

    let mut out = [0u8; 32];
    for (i, word) in reg.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn init_table(key: &[u8]) -> [u8; 256] {
    let mut nums = [0u8; 256];
    for (i, slot) in nums.iter_mut().enumerate() {
        *slot = (255 - i) as u8;
    }
    let mut prev: usize = 0;
    for i in 0..256 {
        let num1 = prev * (nums[i] as usize);
        prev = (num1 + prev + (key[i % key.len()] as usize)) % 256;
        nums.swap(i, prev);
    }
    nums
}

fn rc4_transform(mut table: [u8; 256], data: &[u8]) -> Vec<u8> {
    let mut n4: usize = 0;
    let mut out = Vec::with_capacity(data.len());
    for (i, &ch) in data.iter().enumerate() {
        let n2 = (i + 1) % 256;
        n4 = (n4 + (table[n2] as usize)) % 256;
        table.swap(n2, n4);
        let n7 = ((table[n2] as usize) + (table[n4] as usize)) % 256;
        out.push(ch ^ table[n7]);
    }
    out
}

fn custom_base64(data: &[u8], alphabet: &[u8; 64]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        match chunk {
            [a, b, c] => {
                let base = ((*a as usize) << 16) | ((*b as usize) << 8) | (*c as usize);
                out.push(alphabet[(base & 0xFC_0000) >> 18] as char);
                out.push(alphabet[(base & 0x03_F000) >> 12] as char);
                out.push(alphabet[(base & 0x00_0FC0) >> 6] as char);
                out.push(alphabet[base & 0x3F] as char);
            }
            [a, b] => {
                let base = ((*a as usize) << 16) | ((*b as usize) << 8);
                out.push(alphabet[(base & 0xFC_0000) >> 18] as char);
                out.push(alphabet[(base & 0x03_F000) >> 12] as char);
                out.push(alphabet[(base & 0x00_0FC0) >> 6] as char);
                out.push('=');
            }
            [a] => {
                let base = (*a as usize) << 16;
                out.push(alphabet[(base & 0xFC_0000) >> 18] as char);
                out.push(alphabet[(base & 0x03_F000) >> 12] as char);
                out.push_str("==");
            }
            _ => {}
        }
    }
    out
}

struct Entropy<F> {
    timestamp1: i64,
    timestamp2: i64,
    now_ms: i64,
    next_byte: F,
}

fn generate_with_entropy<F: FnMut(usize) -> usize>(
    raw_url: &str,
    data: &str,
    user_agent: &str,
    mut ent: Entropy<F>,
) -> String {
    let query = match raw_url.find('?') {
        Some(idx) => &raw_url[idx + 1..],
        None => raw_url,
    };
    let mut params = String::with_capacity(query.len() + 4);
    params.push_str(query);
    params.push_str("dhzx");

    let mut body = String::with_capacity(data.len() + 4);
    body.push_str(data);
    body.push_str("dhzx");

    let par_arr = sm3_digest(&sm3_digest(params.as_bytes()));
    let data_arr = sm3_digest(&sm3_digest(body.as_bytes()));

    const UA_SALT: u8 = 1;
    let ua_table = init_table(&[0, 1, UA_SALT]);
    let ua_enc = custom_base64(&rc4_transform(ua_table, user_agent.as_bytes()), UA_ALPHABET);
    let browser_arr = sm3_digest(ua_enc.as_bytes());

    let screen_str = if user_agent.contains("Win") {
        "2056|1080|2056|1201|2056|1201|2056|1329|Win32"
    } else {
        "2056|1080|2056|1201|2056|1201|2056|1329|MacIntel"
    };
    let num_bytes = screen_str.as_bytes();

    let date_time3 = (((ent.now_ms - 1_721_836_800_000) / 1000 / 60 / 60 / 24 / 14) as i32) as u8;

    let r1 = (ent.next_byte)(65535);
    let r1_lo = (r1 & 255) as u8;
    let r1_hi = ((r1 >> 8) & 255) as u8;
    let r2_lo = ((ent.next_byte)(240) & 255) as u8;
    let r2_hi = (((ent.next_byte)(255) as u8) & 77) | 2 | 16 | 32 | 128;
    let arr0: [u8; 8] = [
        (r1_lo & 170) | 1,
        r1_lo & 85,
        r1_hi & 170,
        r1_hi & 85,
        (r2_lo & 170) | 1,
        r2_lo & 85,
        r2_hi & 170,
        r2_hi & 85,
    ];

    let t1 = ent.timestamp1 as u64;
    let t2 = ent.timestamp2 as u64;
    let last_num_one_str = format!("{},", (ent.timestamp1 + 3) & 255);
    let last_num_one = last_num_one_str.as_bytes();

    let mut arr = [0u8; 55];
    arr[0] = 41;
    arr[1] = date_time3;
    arr[2] = 5;
    arr[3] = ((ent.timestamp1 - ent.timestamp2 + 3) & 255) as u8;
    arr[4] = (t1 & 255) as u8;
    arr[5] = ((t1 >> 8) & 255) as u8;
    arr[6] = ((t1 >> 16) & 255) as u8;
    arr[7] = ((t1 >> 24) & 255) as u8;
    arr[8] = ((t1 >> 32) & 255) as u8;
    arr[9] = ((t1 >> 40) & 255) as u8;
    arr[10] = 1;
    arr[11] = 0;
    arr[12] = 1;
    arr[13] = 0;
    arr[14] = 1;
    arr[15] = 0;
    arr[16] = 0;
    arr[17] = 0;
    arr[18] = UA_SALT;
    arr[19] = 0;
    arr[20] = 0;
    arr[21] = 0;
    arr[22] = par_arr[9];
    arr[23] = par_arr[18];
    arr[24] = 3;
    arr[25] = par_arr[3];
    arr[26] = data_arr[10];
    arr[27] = data_arr[19];
    arr[28] = 4;
    arr[29] = data_arr[4];
    arr[30] = browser_arr[11];
    arr[31] = browser_arr[21];
    arr[32] = 5;
    arr[33] = browser_arr[5];
    arr[34] = (t2 & 255) as u8;
    arr[35] = ((t2 >> 8) & 255) as u8;
    arr[36] = ((t2 >> 16) & 255) as u8;
    arr[37] = ((t2 >> 24) & 255) as u8;
    arr[38] = ((t2 >> 32) & 255) as u8;
    arr[39] = ((t2 >> 40) & 255) as u8;
    arr[40] = 3;
    const ARR32: usize = 6241;
    arr[41] = (ARR32 & 255) as u8;
    arr[42] = ((ARR32 >> 8) & 255) as u8;
    arr[43] = 0;
    arr[44] = 0;
    const ARR36: usize = 6383;
    arr[45] = (ARR36 & 255) as u8;
    arr[46] = ((ARR36 >> 8) & 255) as u8;
    arr[47] = 0;
    arr[48] = 0;
    arr[49] = num_bytes.len() as u8;
    arr[50] = (num_bytes.len() & 255) as u8;
    arr[51] = ((num_bytes.len() >> 8) & 255) as u8;
    arr[52] = last_num_one.len() as u8;
    arr[53] = (last_num_one.len() & 255) as u8;
    arr[54] = ((last_num_one.len() >> 8) & 255) as u8;

    let mut last_num = 0u8;
    for &b in &arr0 {
        last_num ^= b;
    }
    for (i, &b) in arr.iter().enumerate() {
        if matches!(i, 24 | 28 | 32 | 49 | 52) {
            continue;
        }
        last_num ^= b;
    }

    const PERM: [usize; 50] = [
        9, 18, 30, 35, 47, 4, 44, 19, 10, 23, 12, 40, 25, 42, 3, 22, 38, 21, 5, 45, 1, 29, 6, 43,
        33, 14, 36, 37, 2, 46, 15, 48, 31, 26, 16, 13, 8, 41, 27, 17, 39, 20, 11, 0, 34, 7, 50, 51,
        53, 54,
    ];
    let mut payload = Vec::with_capacity(50 + num_bytes.len() + last_num_one.len() + 1);
    for &p in &PERM {
        payload.push(arr[p]);
    }
    payload.extend_from_slice(num_bytes);
    payload.extend_from_slice(last_num_one);
    payload.push(last_num);

    let mut arr29 = Vec::with_capacity(arr0.len() + (payload.len() * 4) / 3 + 4);
    arr29.extend_from_slice(&arr0);
    let mut i = 0;
    while i < payload.len() {
        if i + 2 >= payload.len() {
            arr29.extend_from_slice(&payload[i..]);
            break;
        }
        let rnd = ((ent.next_byte)(1000) & 255) as u8;
        let (a0, a1, a2) = (payload[i], payload[i + 1], payload[i + 2]);
        arr29.push((rnd & 145) | (a0 & 110));
        arr29.push((rnd & 66) | (a1 & 189));
        arr29.push((rnd & 44) | (a2 & 211));
        arr29.push((a0 & 145) | (a1 & 66) | (a2 & 44));
        i += 3;
    }

    let top_r1 = ((ent.next_byte)(65535) & 255) as u8;
    let top_r2 = ((ent.next_byte)(40) & 255) as u8;
    let top_header: [u8; 4] = [
        (top_r1 & 170) | (3 & 85),
        (top_r1 & 85) | (3 & 170),
        (top_r2 & 170) | (82 & 85),
        (top_r2 & 85) | (82 & 170),
    ];
    let encrypted = rc4_transform(init_table(&[211]), &arr29);
    let mut garbled = Vec::with_capacity(4 + encrypted.len());
    garbled.extend_from_slice(&top_header);
    garbled.extend_from_slice(&encrypted);
    custom_base64(&garbled, CUSTOM_ALPHABET)
}

pub(crate) fn generate(raw_url: &str, data: &str, user_agent: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let offset = (getrandom::u64().unwrap_or_default() % 10) as i64;
    generate_with_entropy(
        raw_url,
        data,
        user_agent,
        Entropy {
            timestamp1: now,
            timestamp2: now - offset,
            now_ms: now,
            next_byte: |limit| {
                if limit <= 1 {
                    0
                } else {
                    (getrandom::u64().unwrap_or_default() % (limit as u64)) as usize
                }
            },
        },
    )
}

fn query_escape(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 16);
    for &byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0F) as usize] as char);
            }
        }
    }
    out
}

pub(crate) fn sign_url(base_url: &str, user_agent: &str) -> String {
    // 1:1 with original 2.0.10 worker.jsc getLotteryInfo:
    // always generate a fresh 120-char alphanumeric msToken via getMsToken(120) rather than
    // copying/re-escaping msToken from the Cookie header.
    let ms_token = build_ms_token(120);
    let sep = if base_url.contains('?') { '&' } else { '?' };
    let unsigned = format!("{base_url}{sep}msToken={ms_token}");
    let sig = generate(&unsigned, "", user_agent);
    format!("{unsigned}&a_bogus={}", query_escape(&sig))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abogus_matches_original_210_byte_for_byte() {
        let raw_url = "https://live.douyin.com/webcast/feed/?aid=6383&app_name=douyin_web&msToken=testtoken123";
        let make_entropy = || Entropy {
            timestamp1: 1_764_640_000_000,
            timestamp2: 1_764_640_000_000 - 5,
            now_ms: 1_764_640_000_000,
            next_byte: |limit: usize| (0.5 * (limit as f64)) as usize,
        };

        let ua_win = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
        let want_win = "O7UfhzU7dNmfCVMbuK2RSX3UGenMrPSyEBToSbqTS58vOZePlSNZMOaAJoq2sGxDsbM0kl3HtdUMbDVczTUkZC9pKmpDuOhRBGInngXL01wvYts0LqRiCwzN7JGb0RtEscKRJ1W6I08OIE5ULqNkUaAHH/NN4OkdBrHVpQRGO2FI2ls9BNFKuxtDE7zqSE==";
        assert_eq!(
            generate_with_entropy(raw_url, "", ua_win, make_entropy()),
            want_win
        );

        let ua_mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36";
        let want_mac = "O7UfhzU7dNmfCVMbuK2seX3UGenMrPSyEBToSbqTS58vOZePlSNZMOaAJoo8sGxvsbM0kl3HznzMbDVczTUkZC9pKmpDuOhRBbxnngXL01wvYts0LqRiCwzN7JGb0RtEscKRJ1W6I08OIE5ULqNkUaAHH/NN4OkdBrHVpQRGO2FI2ls9spMFPLXWjDCeUGahsJR=";
        assert_eq!(
            generate_with_entropy(raw_url, "", ua_mac, make_entropy()),
            want_mac
        );
    }
}
