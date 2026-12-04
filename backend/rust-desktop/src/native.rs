#[cfg(test)]
mod tests;
mod window;

use std::env;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use include_dir::{Dir, include_dir};
use serde::Deserialize;
use serde_json::{Value, json};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::WindowExtWindows,
    window::Window,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TOPMOST,
};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
    http::{Method, Request, Response, StatusCode, header},
};

use zhisuan_desktop::{
    Call, DocumentCall, DocumentLifetime, Reply, Workspace, invoke, trusted_page,
};

use crate::instance::{Instance, desktop_profile_paths, socket_path, window_pin_path};

static WEB: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../../frontend/web");
const APP_DOCUMENT: &str = "mygo://localhost/index.html";

enum DesktopEvent {
    Complete(DocumentCall, String, u64, Reply),
    SetTopmost(DocumentCall, String, u64, Option<bool>),
    ShowContextMenu(DocumentCall, String, u64, Vec<(String, String)>),
    Activate,
    Quit,
}

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    #[derive(Deserialize)]
    struct Package {
        name: String,
        identifier: String,
    }
    let package: Package = serde_json::from_str(include_str!("../../../mygo.json"))?;
    let temp = env::temp_dir();
    let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    let socket = socket_path(
        &package.name,
        &package.identifier,
        &[runtime_dir, temp.clone()],
    );
    let mut instance = match Instance::acquire(socket, || unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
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
    let local_data = env::var_os("LOCALAPPDATA");
    let (webview_data, profile) =
        desktop_profile_paths(local_data.as_deref().map(Path::new), &temp);
    let workspace = Arc::new(Workspace::local(profile)?);
    let app_data = env::var_os("APPDATA");
    let pin = window_pin_path(app_data.as_deref().map(Path::new));
    let event_loop = EventLoopBuilder::<DesktopEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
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
    let mut context = WebContext::new(Some(webview_data));
    let documents = DocumentLifetime::default();
    let view = workbench_page(&mut context, &documents)
        .with_ipc_handler({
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
                    ("Workspace.SetWindowAlwaysOnTop", [Value::Bool(enabled)]) => {
                        Some(Some(*enabled))
                    }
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
                    let reply = document.clone().run(native_call(&workspace, &call)).await;
                    if document.is_current() {
                        let _ = proxy.send_event(DesktopEvent::Complete(
                            document, call.page, call.id, reply,
                        ));
                    }
                });
            }
        })
        .build(&window)?;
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
            Event::UserEvent(DesktopEvent::Quit) => {
                *control = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}

fn workbench_webview(context: &mut WebContext) -> WebViewBuilder<'_> {
    WebViewBuilder::new_with_web_context(context)
        // MyGo passed no browser arguments for this window and kept the same profile.
        .with_additional_browser_args("")
        .with_browser_accelerator_keys(false)
        .with_devtools(false)
}

fn workbench_page<'a>(
    context: &'a mut WebContext,
    documents: &DocumentLifetime,
) -> WebViewBuilder<'a> {
    let documents = documents.clone();
    workbench_webview(context)
        .with_custom_protocol("mygo".into(), |_, request| asset(request))
        .with_initialization_script_for_main_only(include_str!("native/bridge.js"), true)
        .with_navigation_handler(|url| {
            trusted_page(&url) || url == APP_DOCUMENT || url == "mygo://localhost/"
        })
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
        let kind = match name.rsplit_once('.')?.1 {
            "html" => "text/html; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "mp3" => "audio/mpeg",
            _ => return None,
        };
        WEB.get_file(name).map(|file| (kind, file.contents()))
    })();
    let mut response = Response::builder().header("x-content-type-options", "nosniff");
    if let Some((kind, content)) = result {
        response
            .header(header::CONTENT_TYPE, kind)
            .body(content.into())
            .unwrap()
    } else {
        response = response.status(StatusCode::NOT_FOUND);
        response.body(Vec::new().into()).unwrap()
    }
}

async fn native_call(workspace: &Arc<Workspace>, call: &Call) -> Reply {
    invoke(workspace, call).await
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
    let read = || unsafe {
        GetWindowLongPtrW(window.hwnd() as _, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
    };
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
