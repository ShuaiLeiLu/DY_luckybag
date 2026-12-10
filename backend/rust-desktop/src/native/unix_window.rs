use std::error::Error;
use tao::{
    dpi::LogicalSize,
    event_loop::EventLoopWindowTarget,
    window::{Window, WindowBuilder},
};

pub(super) fn create<T>(
    target: &EventLoopWindowTarget<T>,
    topmost: bool,
) -> Result<Window, Box<dyn Error>> {
    Ok(WindowBuilder::new()
        .with_title("启航")
        .with_inner_size(LogicalSize::new(1280, 800))
        .with_min_inner_size(LogicalSize::new(960, 620))
        .with_always_on_top(topmost)
        .with_visible(false)
        .build(target)?)
}
pub(super) fn activate(window: &Window) {
    window.set_visible(true);
    window.set_minimized(false);
    window.set_focus();
}
#[cfg(target_os = "linux")]
pub(super) fn show_context_menu(_: &Window, items: &[(String, String)]) -> Option<String> {
    use gtk::prelude::*;
    use std::{cell::RefCell, rc::Rc};
    if items.is_empty() {
        return None;
    }
    let menu = gtk::Menu::new();
    let selected = Rc::new(RefCell::new(None));
    let main_loop = gtk::glib::MainLoop::new(None, false);
    for (action, label) in items {
        let item = gtk::MenuItem::with_label(label);
        let (selected, action) = (selected.clone(), action.clone());
        item.connect_activate(move |_| {
            *selected.borrow_mut() = Some(action.clone());
        });
        menu.append(&item);
    }
    let stop = main_loop.clone();
    menu.connect_selection_done(move |_| stop.quit());
    menu.show_all();
    menu.popup_easy(0, gtk::current_event_time());
    main_loop.run();
    selected.take()
}
#[cfg(target_os = "macos")]
pub(super) fn show_context_menu(window: &Window, items: &[(String, String)]) -> Option<String> {
    use muda::{ContextMenu, Menu, MenuEvent, MenuItem};
    use tao::platform::macos::WindowExtMacOS;
    if items.is_empty() {
        return None;
    }
    let menu = Menu::new();
    let mut entries = Vec::new();
    for (action, label) in items {
        let entry = MenuItem::new(label, true, None);
        menu.append(&entry).ok()?;
        entries.push((entry, action));
    }
    while MenuEvent::receiver().try_recv().is_ok() {}
    unsafe {
        menu.show_context_menu_for_nsview(window.ns_view().cast(), None);
    }
    let id = MenuEvent::receiver().try_recv().ok()?.id;
    entries
        .iter()
        .find(|(entry, _)| entry.id() == &id)
        .map(|(_, action)| (*action).clone())
}
