use std::{ops::Range, sync::OnceLock};

enum Asset {
    Raw(&'static [u8]),
    Text(Range<usize>),
}

static INDEX: &[(&str, Asset)] = include!(concat!(env!("OUT_DIR"), "/index.rs"));
static TEXT: OnceLock<Vec<u8>> = OnceLock::new();

/// Decode a build-generated raw DEFLATE stream into its exact uncompressed size.
pub fn unpack(packed: &[u8], size: usize) -> Vec<u8> {
    let mut bytes = vec![0; size];
    let length = miniz_oxide::inflate::decompress_slice_iter_to_slice(
        &mut bytes,
        std::iter::once(packed),
        false,
        false,
    )
    .expect("invalid embedded UI stream");
    assert_eq!(length, size, "incomplete embedded UI stream");
    bytes
}

pub fn web_asset(name: &str) -> Option<&'static [u8]> {
    let index = INDEX.binary_search_by_key(&name, |(key, _)| *key).ok()?;
    match &INDEX[index].1 {
        Asset::Raw(bytes) => Some(bytes),
        Asset::Text(range) => {
            let text = TEXT.get_or_init(|| {
                const SIZE: usize = include!(concat!(env!("OUT_DIR"), "/text-size.rs"));
                let packed = include_bytes!(concat!(env!("OUT_DIR"), "/web-text.deflate"));
                unpack(packed, SIZE)
            });
            Some(&text[range.clone()])
        }
    }
}
