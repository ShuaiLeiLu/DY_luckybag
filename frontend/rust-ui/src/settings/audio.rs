use super::{Cell, units};

const SOUNDS: [(&str, &str); 2] = [
    ("playWinSound", "./win.mp3"),
    ("playErrorSound", "./error.mp3"),
];
thread_local! {
    static ENABLED: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn audio_source(key: *const u8, len: usize) -> usize;
    fn audio_replace_source(index: usize);
    fn audio_stop(index: usize);
    fn audio_paused(index: usize, url: *const u8, len: usize) -> bool;
    fn audio_play(index: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn sound_preferences(win: bool, error: bool) {
    let enabled = [win, error];
    ENABLED.set(enabled);
    for (index, play) in enabled.into_iter().enumerate() {
        if !play {
            unsafe { audio_stop(index) };
        }
    }
}

fn sound_source_valid(len: usize) -> bool {
    const PREFIX: &[u8] = b"data:audio/mpeg;base64,";
    len >= PREFIX.len() && units(PREFIX.len()).eq(PREFIX.iter().copied().map(u16::from))
}

#[unsafe(no_mangle)]
pub extern "C" fn sound_update_sources() {
    for (index, (key, _)) in SOUNDS.iter().enumerate() {
        let len = unsafe { audio_source(key.as_ptr(), key.len()) };
        if sound_source_valid(len) {
            unsafe { audio_replace_source(index) };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn sound_request(len: usize, authenticated: bool) {
    if !authenticated {
        return;
    }
    for (index, (key, url)) in SOUNDS.iter().enumerate() {
        if ENABLED.get()[index] && len == key.len() && units(len).eq(key.encode_utf16()) {
            if unsafe { audio_paused(index, url.as_ptr(), url.len()) } {
                unsafe { audio_play(index) };
            }
            return;
        }
    }
}
