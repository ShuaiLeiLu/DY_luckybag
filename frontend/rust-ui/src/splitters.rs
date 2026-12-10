use crate::web::ViewText;
use std::cell::RefCell;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn splitter_attach(
        handle: *const u8,
        hlen: usize,
        target: *const u8,
        tlen: usize,
        panel: *const u8,
        panel_len: usize,
        property: *const u8,
        plen: usize,
        vertical: bool,
    ) -> bool;
    fn splitter_listen(vertical: bool, action: u32, event: *const u8, len: usize);
    fn splitter_saved(storage: *const u8, len: usize) -> usize;
    fn splitter_write(vertical: bool, value: *const u16, len: usize);
    fn splitter_store(storage: *const u8, n: usize, value: *const u16, len: usize);
    fn splitter_clear_property(vertical: bool);
    fn splitter_clear_storage(storage: *const u8, len: usize);
}

struct Splitter {
    handle: &'static str,
    target: &'static str,
    property: &'static str,
    unit: &'static str,
    storage: Option<&'static str>,
}

const PANEL: &str = "#group-panel";
const SPLITTERS: [Splitter; 2] = [
    Splitter {
        handle: "#account-splitter",
        target: "#account-layout",
        property: "--group-panel-width",
        unit: "px",
        storage: None,
    },
    Splitter {
        handle: "#group-height-splitter",
        target: PANEL,
        property: "--group-list-share",
        unit: "%",
        storage: Some("home_group_panel_height"),
    },
];

#[unsafe(no_mangle)]
pub extern "C" fn mount_splitters() {
    for (index, splitter) in SPLITTERS.iter().enumerate() {
        let vertical = index == 1;
        if !unsafe {
            splitter_attach(
                splitter.handle.as_ptr(),
                splitter.handle.len(),
                splitter.target.as_ptr(),
                splitter.target.len(),
                PANEL.as_ptr(),
                PANEL.len(),
                splitter.property.as_ptr(),
                splitter.property.len(),
                vertical,
            )
        } {
            continue;
        }
        if let Some(key) = splitter.storage {
            let len = unsafe { splitter_saved(key.as_ptr(), key.len()) };
            if len != 0 {
                let mut value = ViewText::default();
                value.append_view(len);
                unsafe { splitter_write(vertical, value.0.as_ptr(), value.0.len()) };
            }
        }
        for (action, event) in [
            (0, "dblclick"),
            (1, "pointerdown"),
            (2, "pointermove"),
            (3, "pointerup"),
        ] {
            unsafe { splitter_listen(vertical, action, event.as_ptr(), event.len()) };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn splitter_reset(vertical: bool) {
    unsafe { splitter_clear_property(vertical) };
    if let Some(key) = SPLITTERS[vertical as usize].storage {
        unsafe { splitter_clear_storage(key.as_ptr(), key.len()) };
    }
}

enum Drag {
    Column { width: f64, start_x: f64 },
    Row { top: f64, height: f64 },
}

thread_local! {
    static DRAGS: RefCell<[Vec<Drag>; 2]> = const { RefCell::new([Vec::new(), Vec::new()]) };
}

#[unsafe(no_mangle)]
pub extern "C" fn splitter_down(vertical: bool, start_x: f64, width: f64, top: f64, height: f64) {
    let drag = if vertical {
        Drag::Row { top, height }
    } else {
        Drag::Column { width, start_x }
    };
    DRAGS.with_borrow_mut(|active| active[vertical as usize].push(drag));
}

#[unsafe(no_mangle)]
pub extern "C" fn splitter_move(vertical: bool, x: f64, y: f64) {
    let splitter = &SPLITTERS[vertical as usize];
    let mut value = ViewText::default();
    DRAGS.with_borrow(|active| {
        for drag in &active[vertical as usize] {
            let size = match *drag {
                Drag::Column { width, start_x } => {
                    (width + (x - start_x)).round().clamp(170.0, 360.0)
                }
                Drag::Row { top, height } => {
                    let available = (height - 44.0).max(1.0);
                    (((y - top - 38.0) / available) * 100.0)
                        .round()
                        .clamp(24.0, 78.0)
                }
            };
            value.number(size, false);
            value.literal(splitter.unit);
            unsafe { splitter_write(vertical, value.0.as_ptr(), value.0.len()) };
            if let Some(key) = splitter.storage {
                unsafe { splitter_store(key.as_ptr(), key.len(), value.0.as_ptr(), value.0.len()) };
            }
            value.0.clear();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn splitter_up(vertical: bool) {
    DRAGS.with_borrow_mut(|active| active[vertical as usize].clear());
}
