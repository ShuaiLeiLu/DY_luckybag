#[cfg(test)]
mod asset_tests;
#[cfg(all(test, target_os = "linux"))]
mod linux_tests;
#[cfg(all(test, windows))]
mod tests;
#[cfg(windows)]
mod window;
#[cfg(unix)]
#[path = "native/unix_window.rs"]
mod window;

use std::env;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::Window,
};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, WebContext, WebView, WebViewBuilder,
    http::{Method, Request, Response, StatusCode, header},
};

#[cfg(windows)]
use wry::{WebViewBuilderExtWindows, WebViewExtWindows};
#[cfg(target_os = "linux")]
use {tao::platform::unix::WindowExtUnix, wry::WebViewBuilderExtUnix};

use zhisuan_desktop::{
    Call, DocumentCall, DocumentLifetime, Reply, Workspace, invoke, trusted_page,
};

use crate::instance::{Instance, desktop_profile_paths, socket_path, window_pin_path};

use zhisuan_web_assets::web_asset;
const APP_DOCUMENT: &str = "mygo://localhost/";

enum DesktopEvent {
    Complete(DocumentCall, String, u64, Reply),
    SetTopmost(DocumentCall, String, u64, Option<bool>),
    ShowContextMenu(DocumentCall, String, u64, Vec<(String, String)>),
    Preparing(&'static str),
    Activate,
    Quit,
}

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    #[derive(Deserialize)]
    struct Package {
        name: String,
        identifier: String,
    }
    let package: Package = serde_json::from_str(include_str!("../../../desktop.json"))?;
    let temp = env::temp_dir();
    let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    let socket = socket_path(
        &package.name,
        &package.identifier,
        &[runtime_dir, temp.clone()],
    );
    let mut instance = match Instance::acquire(socket, || {
        #[cfg(windows)]
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
        }
    }) {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => return Ok(()),
        Err(error) => {
            eprintln!("无法取得工作台实例锁（{error}）");
            None
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let local_data = cache_path();
    let (webview_data, profile) = desktop_profile_paths(local_data.as_deref(), &temp);
    let workspace = Arc::new(Workspace::packaged(profile)?);
    let app_data = config_path();
    let pin = window_pin_path(app_data.as_deref());
    let event_loop = EventLoopBuilder::<DesktopEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let mut preparations = zhisuan_desktop::runtime_preparations();
    let notifications = proxy.clone();
    runtime.spawn(async move {
        loop {
            match preparations.recv().await {
                Ok(part) => {
                    if notifications
                        .send_event(DesktopEvent::Preparing(part))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    if let Some(instance) = &mut instance {
        let proxy = proxy.clone();
        if let Err(error) = instance.listen(move || {
            let _ = proxy.send_event(DesktopEvent::Activate);
        }) {
            eprintln!("无法接收再次启动信号（{error}）");
        }
    }
    let topmost = pin
        .as_ref()
        .is_some_and(|path| fs::symlink_metadata(path).is_ok_and(|info| info.is_file()));
    let window = window::create(&event_loop, topmost)?;
    window.set_visible(true);
    #[cfg(windows)]
    let mut context = WebContext::new(Some(webview_data));
    #[cfg(unix)]
    let mut context = {
        let _ = webview_data;
        WebContext::new(None)
    };
    let documents = DocumentLifetime::default();
    let builder = workbench_page(&mut context, &documents).with_ipc_handler({
        let executor = runtime.handle().clone();
        let workspace = workspace.clone();
        let proxy = proxy.clone();
        let documents = documents.clone();
        move |request| {
            let Some(call) = Call::parse(&request.uri().to_string(), request.body()) else {
                return;
            };
            let Some(document) = documents.capture() else {
                return;
            };
            let topmost = match (call.method.as_str(), call.args.as_slice()) {
                ("Workspace.WindowAlwaysOnTop", []) => Some(None),
                ("Workspace.SetWindowAlwaysOnTop", [Value::Bool(enabled)]) => Some(Some(*enabled)),
                _ => None,
            };
            if let Some(enabled) = topmost {
                let _ = proxy.send_event(DesktopEvent::SetTopmost(
                    document, call.page, call.id, enabled,
                ));
                return;
            }
            if call.method == "Workspace.ShowContextMenu" {
                let items = match call.args.as_slice() {
                    [Value::Array(list)] => list
                        .iter()
                        .filter_map(|item| {
                            let action = item.get("action")?.as_str()?.trim();
                            let label = item.get("label")?.as_str()?.trim();
                            (!action.is_empty() && !label.is_empty())
                                .then(|| (action.to_owned(), label.to_owned()))
                        })
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                let _ = proxy.send_event(DesktopEvent::ShowContextMenu(
                    document, call.page, call.id, items,
                ));
                return;
            }
            let (workspace, proxy) = (workspace.clone(), proxy.clone());
            executor.spawn(async move {
                if !document.is_current() {
                    return;
                }
                let reply = document.clone().run(invoke(&workspace, &call)).await;
                if document.is_current() {
                    let _ = proxy
                        .send_event(DesktopEvent::Complete(document, call.page, call.id, reply));
                }
            });
        }
    });
    #[cfg(target_os = "linux")]
    let view = builder.build_gtk(
        window
            .default_vbox()
            .ok_or_else(|| io::Error::other("missing GTK container"))?,
    )?;
    #[cfg(not(target_os = "linux"))]
    let view = builder.build(&window)?;
    #[cfg(windows)]
    enable_zoom_control(&view)?;

    let mut closing = false;
    event_loop.run(move |event, _, control| {
        *control = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } if !closing => {
                closing = true;
                documents.close();
                if let Some(instance) = &mut instance {
                    instance.stop_listening();
                }
                window.set_visible(false);
                let (workspace, proxy) = (workspace.clone(), proxy.clone());
                runtime.spawn(async move {
                    workspace.close_desktop().await;
                    let _ = proxy.send_event(DesktopEvent::Quit);
                });
            }
            Event::UserEvent(DesktopEvent::Complete(document, page, id, reply))
                if document.is_current() =>
            {
                complete(&view, &page, id, reply)
            }
            Event::UserEvent(DesktopEvent::SetTopmost(document, page, id, enabled))
                if document.is_current() =>
            {
                complete(
                    &view,
                    &page,
                    id,
                    change_pin(&window, pin.as_deref(), enabled),
                )
            }
            Event::UserEvent(DesktopEvent::ShowContextMenu(document, page, id, items))
                if document.is_current() =>
            {
                let selected = window::show_context_menu(&window, &items);
                complete(&view, &page, id, Reply::data(json!({ "action": selected })));
            }
            Event::UserEvent(DesktopEvent::Activate) if !closing => {
                window::activate(&window);
                let _ = view.focus();
            }
            Event::UserEvent(DesktopEvent::Preparing(part)) if !closing => {
                let part = serde_json::to_string(part).expect("serialize runtime component");
                let _ = view.evaluate_script(&format!(
                    "window.__zhisuanEmit?.('zhisuan-runtime-preparing',{part})"
                ));
            }
            Event::UserEvent(DesktopEvent::Quit) => {
                *control = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}

fn workbench_webview(context: &mut WebContext) -> WebViewBuilder<'_> {
    let builder = WebViewBuilder::new_with_web_context(context);
    #[cfg(windows)]
    let builder = builder
        // MyGo passed no browser arguments for this window and kept the same profile.
        .with_additional_browser_args("")
        .with_browser_accelerator_keys(false);
    #[cfg(all(windows, feature = "webview-test"))]
    if let Some(port) = env::var("ZHISUAN_TEST_WEBVIEW_PORT")
        .ok()
        .and_then(|value| value.parse::<std::num::NonZeroU16>().ok())
    {
        return builder
            .with_additional_browser_args(format!(
                "--remote-debugging-address=127.0.0.1 --remote-debugging-port={port}"
            ))
            .with_devtools(true);
    }
    builder.with_devtools(false)
}

#[cfg(target_os = "linux")]
fn linux_audio_script() -> String {
    use base64::{Engine, encoded_len, engine::general_purpose::STANDARD};
    const START: &str = "window.addEventListener('DOMContentLoaded', () => window.__zhisuanEmit('zhisuan-alert-audio',{\"playErrorSound\":\"data:audio/mpeg;base64,";
    const BETWEEN: &str = "\",\"playWinSound\":\"data:audio/mpeg;base64,";
    const END: &str = "\"}), {once:true});";
    let error = web_asset("error.mp3").expect("embedded error notification sound");
    let win = web_asset("win.mp3").expect("embedded win notification sound");
    let mut script = String::with_capacity(
        START.len()
            + BETWEEN.len()
            + END.len()
            + encoded_len(error.len(), true).unwrap()
            + encoded_len(win.len(), true).unwrap(),
    );
    script.push_str(START);
    STANDARD.encode_string(error, &mut script);
    script.push_str(BETWEEN);
    STANDARD.encode_string(win, &mut script);
    script.push_str(END);
    script
}

fn workbench_page<'a>(
    context: &'a mut WebContext,
    documents: &DocumentLifetime,
) -> WebViewBuilder<'a> {
    let documents = documents.clone();
    let builder = workbench_webview(context);
    #[cfg(target_os = "linux")]
    let builder = builder.with_initialization_script_for_main_only(linux_audio_script(), true);
    builder
        .with_custom_protocol("mygo".into(), |_, request| asset(request))
        .with_initialization_script_for_main_only(include_str!("native/bridge.js"), true)
        .with_navigation_handler(|url| trusted_page(&url))
        .with_on_page_load_handler(move |event, _url| {
            // On Windows Wry emits Started from WebView2's ContentLoading event.
            if matches!(event, PageLoadEvent::Started) {
                documents.committed();
            }
        })
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_url(APP_DOCUMENT)
}

#[cfg(windows)]
fn enable_zoom_control(view: &WebView) -> Result<(), Box<dyn Error>> {
    // The original workbench enabled zoom control and kept pinch zoom off.
    // Wry's builder would change both WebView2 settings together.
    unsafe {
        view.controller()
            .CoreWebView2()?
            .Settings()?
            .SetIsZoomControlEnabled(true)?;
    }
    Ok(())
}

fn asset(request: Request<Vec<u8>>) -> Response<std::borrow::Cow<'static, [u8]>> {
    use std::borrow::Cow;
    let result = (|| {
        if request.method() != Method::GET || request.uri().query().is_some() {
            return None;
        }
        let name = match request.uri().path() {
            "/" => "index.html",
            path => path.strip_prefix('/')?,
        };
        if name.contains('/') {
            return None;
        }
        if name == "ui-module.js" {
            use base64::{Engine, encoded_len, engine::general_purpose::STANDARD};
            // WebView startup remains synchronous. Release the raw module once the
            // response has been encoded rather than retaining a second copy.
            const SIZE: usize = include!(concat!(env!("OUT_DIR"), "/workbench-size.rs"));
            let module = zhisuan_web_assets::unpack(
                include_bytes!(concat!(env!("OUT_DIR"), "/workbench.deflate")),
                SIZE,
            );
            let (prefix, suffix) = include_str!("native/ui-module.js")
                .split_once("__WORKBENCH_WASM_BASE64__")
                .expect("embedded UI loader requires a module placeholder");
            let size = encoded_len(module.len(), true).expect("embedded module fits in memory");
            let mut script = String::with_capacity(prefix.len() + size + suffix.len());
            script.push_str(prefix);
            STANDARD.encode_string(module, &mut script);
            script.push_str(suffix);
            return Some((
                "text/javascript; charset=utf-8",
                Cow::Owned(script.into_bytes()),
            ));
        }
        let kind = match name.rsplit_once('.')?.1 {
            "html" => "text/html; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "mp3" => "audio/mpeg",
            _ => return None,
        };
        web_asset(name).map(|bytes| (kind, Cow::Borrowed(bytes)))
    })();
    let mut response = Response::builder().header("x-content-type-options", "nosniff");
    if let Some((kind, content)) = result {
        response
            .header(header::CONTENT_TYPE, kind)
            .body(content)
            .unwrap()
    } else {
        response = response.status(StatusCode::NOT_FOUND);
        response.body(Vec::new().into()).unwrap()
    }
}

fn complete(view: &WebView, page: &str, id: u64, reply: Reply) {
    let body = serde_json::to_string(&reply).expect("serialize the desktop response");
    let mut start = 0;
    while start < body.len() {
        let mut end = (start + 64 * 1024).min(body.len());
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        let chunk = serde_json::to_string(&body[start..end]).expect("serialize the IPC chunk");
        if view
            .evaluate_script(&format!(
                "window.__zhisuanReceive('{page}',{id},{chunk},{})",
                end == body.len()
            ))
            .is_err()
        {
            break;
        }
        start = end;
    }
}

fn change_pin(window: &Window, file: Option<&Path>, enabled: Option<bool>) -> Reply {
    let read = || window.is_always_on_top();
    if let Some(enabled) = enabled {
        let before = read();
        window.set_always_on_top(enabled);
        if read() != enabled {
            return Reply::error(500, "设置置顶失败");
        }
        if !file.is_some_and(|path| store_pin(path, enabled).is_ok()) {
            window.set_always_on_top(before);
            return Reply::error(500, "保存置顶设置失败");
        }
    }
    Reply::data(json!(read()))
}

fn store_pin(path: &Path, enabled: bool) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(info) if !info.is_file() => Err(io::ErrorKind::InvalidData.into()),
        Ok(_) if enabled => Ok(()),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        Err(_) if !enabled => Ok(()),
        Err(_) => {
            fs::create_dir_all(path.parent().expect("the pin file has a parent"))?;
            OpenOptions::new().write(true).create_new(true).open(path)?;
            Ok(())
        }
    }
}
fn cache_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "linux")]
    {
        user_directory("XDG_CACHE_HOME", ".cache")
    }
    #[cfg(target_os = "macos")]
    {
        user_directory("", "Library/Caches")
    }
}
fn config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("APPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "linux")]
    {
        user_directory("XDG_CONFIG_HOME", ".config")
    }
    #[cfg(target_os = "macos")]
    {
        user_directory("", "Library/Application Support")
    }
}
#[cfg(unix)]
fn user_directory(variable: &str, fallback: &str) -> Option<PathBuf> {
    if !variable.is_empty()
        && let Some(path) = env::var_os(variable)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    {
        return Some(path);
    }
    env::var_os("HOME").map(|p| PathBuf::from(p).join(fallback))
}
