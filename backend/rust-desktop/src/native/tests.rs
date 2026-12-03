use std::time::{Duration, Instant};

use super::{
    APP_DOCUMENT, Call, DocumentCall, DocumentLifetime, Method, Reply, Request, StatusCode, WEB,
    WebContext, asset, change_pin, complete, enable_zoom_control, header, trusted_page, window,
    workbench_page, workbench_webview,
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{EventLoopBuilderExtWindows, WindowExtWindows},
    },
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings3, ICoreWebView2Settings5, ICoreWebView2Settings6,
};
use windows_core::{BOOL, Interface};
use windows_sys::Win32::{
    Foundation::RECT,
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, MINMAXINFO,
        SPI_GETWORKAREA, SW_MINIMIZE, SendMessageW, ShowWindow, SystemParametersInfoW,
        WM_GETMINMAXINFO, WS_EX_TOPMOST,
    },
};
use wry::WebViewExtWindows;

#[test]
fn workbench_serves_the_embedded_frontend_with_its_original_content_types() {
    let request = |method, path: &str| {
        Request::builder()
            .method(method)
            .uri(format!("http://mygo.localhost{path}"))
            .body(Vec::new())
            .unwrap()
    };
    let index = asset(request(Method::GET, "/"));
    assert_eq!(index.status(), StatusCode::OK);
    assert_eq!(
        index.body().as_ref(),
        WEB.get_file("index.html").unwrap().contents()
    );
    let mut files = 0;
    for file in WEB.files() {
        let name = file.path().to_str().unwrap();
        let content_type = match file.path().extension().unwrap().to_str().unwrap() {
            "html" => "text/html; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            other => panic!("missing content type for {other}"),
        };
        let response = asset(request(Method::GET, &format!("/{name}")));
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], content_type);
        assert_eq!(response.body().as_ref(), file.contents(), "{name}");
        files += 1;
    }
    assert!(files > 1);
    for (method, path) in [
        (Method::POST, "/index.html"),
        (Method::GET, "/index.html?unexpected"),
        (Method::GET, "/missing.js"),
    ] {
        assert_eq!(asset(request(method, path)).status(), StatusCode::NOT_FOUND);
    }
}

#[test]
#[ignore = "requires a Windows desktop session with the WebView2 Runtime"]
fn workbench_loads_the_packaged_page_and_completes_a_native_call() {
    enum SmokeEvent {
        ReadPin(Call),
        Finished(bool),
    }

    let temporary = std::env::temp_dir().join(format!(
        "zhisuan-workbench-smoke-{}",
        getrandom::u64().unwrap()
    ));
    std::fs::create_dir(&temporary).unwrap();
    let mut passed = false;
    {
        let mut event_loop = EventLoopBuilder::<SmokeEvent>::with_user_event()
            .with_any_thread(true)
            .build();
        let proxy = event_loop.create_proxy();
        let window = window::create(&event_loop, true).unwrap();
        window.set_visible(true);
        let mut context = WebContext::new(Some(temporary.clone()));
        let view = workbench_page(&mut context, &DocumentLifetime::default())
            .with_initialization_script_for_main_only(
                r#"window.addEventListener('load', async () => {
                    try {
                        const reply = await window.mygo.call('Workspace.WindowAlwaysOnTop');
                        const submit = document.querySelector('#auth-form #auth-submit');
                        const correct = document.title === '智算' && submit &&
                            document.styleSheets.length > 0 && reply.code === 200 && reply.data === true;
                        window.ipc.postMessage(correct ? 'smoke-ok' : 'smoke-failed');
                    } catch {
                        window.ipc.postMessage('smoke-failed');
                    }
                });"#,
                true,
            )
            .with_ipc_handler(move |request| {
                let source = request.uri().to_string();
                if !trusted_page(&source) {
                    return;
                }
                let event = match request.body().as_str() {
                    "smoke-ok" => SmokeEvent::Finished(true),
                    "smoke-failed" => SmokeEvent::Finished(false),
                    message => match Call::parse(&source, message) {
                        Some(call) if call.method == "Workspace.WindowAlwaysOnTop"
                            && call.args.is_empty() => SmokeEvent::ReadPin(call),
                        _ => SmokeEvent::Finished(false),
                    },
                };
                let _ = proxy.send_event(event);
            })
            .build(&window)
            .unwrap();
        enable_zoom_control(&view).unwrap();
        let deadline = Instant::now() + Duration::from_secs(12);
        event_loop.run_return(|event, _, control| {
            if Instant::now() >= deadline {
                *control = ControlFlow::Exit;
                return;
            }
            *control = ControlFlow::WaitUntil(deadline);
            match event {
                Event::UserEvent(SmokeEvent::ReadPin(call)) => {
                    complete(&view, &call.page, call.id, change_pin(&window, None, None))
                }
                Event::UserEvent(SmokeEvent::Finished(success)) => {
                    passed = success;
                    *control = ControlFlow::Exit;
                }
                _ => (),
            }
        });
    }
    let _ = std::fs::remove_dir_all(temporary);
    assert!(
        passed,
        "the real workbench page did not complete its native call"
    );
}

#[test]
#[ignore = "requires a Windows desktop session with the WebView2 Runtime"]
fn workbench_replacement_document_retires_the_previous_ipc_call() {
    enum ReloadEvent {
        Call(DocumentCall, Call),
        Finished,
    }

    let temporary = std::env::temp_dir().join(format!(
        "zhisuan-webview-reload-{}",
        getrandom::u64().unwrap()
    ));
    std::fs::create_dir(&temporary).unwrap();
    let mut passed = false;
    {
        let mut event_loop = EventLoopBuilder::<ReloadEvent>::with_user_event()
            .with_any_thread(true)
            .build();
        let proxy = event_loop.create_proxy();
        let window = window::create(&event_loop, false).unwrap();
        let documents = DocumentLifetime::default();
        let mut context = WebContext::new(Some(temporary.clone()));
        let view = workbench_page(&mut context, &documents)
            .with_initialization_script_for_main_only(
                r#"window.addEventListener('load', async () => {
                    const reply = await window.mygo.call('Workspace.WindowAlwaysOnTop');
                    if (reply.data === 'new document') window.ipc.postMessage('reload-ok');
                });"#,
                true,
            )
            .with_ipc_handler(move |request| {
                let source = request.uri().to_string();
                if !trusted_page(&source) {
                    return;
                }
                if request.body() == "reload-ok" {
                    let _ = proxy.send_event(ReloadEvent::Finished);
                } else if let Some((document, call)) = documents
                    .capture()
                    .zip(Call::parse(&source, request.body()))
                {
                    let _ = proxy.send_event(ReloadEvent::Call(document, call));
                }
            })
            .build(&window)
            .unwrap();
        let mut previous: Option<(DocumentCall, Call)> = None;
        let deadline = Instant::now() + Duration::from_secs(12);
        event_loop.run_return(|event, _, control| {
            if Instant::now() >= deadline {
                *control = ControlFlow::Exit;
                return;
            }
            *control = ControlFlow::WaitUntil(deadline);
            match event {
                Event::UserEvent(ReloadEvent::Call(document, call)) => {
                    assert!(document.is_current());
                    if let Some((prior, old_call)) = &previous {
                        assert!(!prior.is_current());
                        assert_ne!(old_call.page, call.page);
                        complete(
                            &view,
                            &call.page,
                            call.id,
                            Reply::data(serde_json::json!("new document")),
                        );
                    } else {
                        previous = Some((document, call));
                        view.load_url(APP_DOCUMENT.trim_end_matches("index.html"))
                            .unwrap();
                    }
                }
                Event::UserEvent(ReloadEvent::Finished) => {
                    passed = true;
                    *control = ControlFlow::Exit;
                }
                _ => (),
            }
        });
    }
    let _ = std::fs::remove_dir_all(temporary);
    assert!(
        passed,
        "the replacement page did not retire the previous IPC call"
    );
}

#[test]
#[ignore = "requires a Windows desktop session"]
fn workbench_window_matches_the_original_outer_size_and_minimum() {
    let event_loop = EventLoopBuilder::new().with_any_thread(true).build();
    let window = window::create(&event_loop, true).unwrap();
    let hwnd = window.hwnd() as _;
    let scale = window.scale_factor();
    println!("Windows desktop scale: {scale}");
    let pixels = |dips: f64| (dips * scale).round() as i32;
    let width = pixels(1280.0);
    let height = pixels(800.0);
    let mut work = RECT::default();
    let mut bounds = RECT::default();
    let mut limits = MINMAXINFO::default();
    unsafe {
        assert_ne!(
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0),
            0
        );
        assert_ne!(GetWindowRect(hwnd, &mut bounds), 0);
        SendMessageW(hwnd, WM_GETMINMAXINFO, 0, (&raw mut limits) as isize);
        assert_ne!(
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
            0
        );
    }
    assert_eq!(
        (bounds.right - bounds.left, bounds.bottom - bounds.top),
        (width, height)
    );
    assert_eq!(
        bounds.left,
        work.left + (work.right - work.left - width) / 2
    );
    assert_eq!(bounds.top, work.top + (work.bottom - work.top - height) / 2);
    assert_eq!(limits.ptMinTrackSize.x, pixels(960.0));
    assert_eq!(limits.ptMinTrackSize.y, pixels(620.0));
}

#[test]
#[ignore = "requires a Windows desktop session"]
fn workbench_activation_shows_a_hidden_window_and_restores_a_minimized_window() {
    let event_loop = EventLoopBuilder::new().with_any_thread(true).build();
    let window = window::create(&event_loop, false).unwrap();
    let hwnd = window.hwnd() as _;
    unsafe {
        assert_eq!(IsWindowVisible(hwnd), 0);
        window::activate(&window);
        assert_ne!(IsWindowVisible(hwnd), 0);
        ShowWindow(hwnd, SW_MINIMIZE);
        assert_ne!(IsIconic(hwnd), 0);
        window::activate(&window);
        assert_eq!(IsIconic(hwnd), 0);
        assert_ne!(IsWindowVisible(hwnd), 0);
    }
}

#[test]
#[ignore = "requires a Windows desktop session with the WebView2 Runtime"]
fn workbench_restores_the_original_browser_controls() {
    let temporary = std::env::temp_dir().join(format!(
        "zhisuan-webview-test-{}",
        getrandom::u64().unwrap()
    ));
    std::fs::create_dir(&temporary).unwrap();
    {
        let event_loop = EventLoopBuilder::new().with_any_thread(true).build();
        let window = window::create(&event_loop, false).unwrap();
        let mut context = WebContext::new(Some(temporary.clone()));
        let view = workbench_webview(&mut context)
            .with_html("<!doctype html><title>智算</title>")
            .build(&window)
            .unwrap();
        enable_zoom_control(&view).unwrap();
        unsafe {
            let settings = view
                .controller()
                .CoreWebView2()
                .unwrap()
                .Settings()
                .unwrap();
            let mut devtools = BOOL::from(true);
            settings.AreDevToolsEnabled(&mut devtools).unwrap();
            assert!(!devtools.as_bool());

            let mut zoom = BOOL::from(false);
            settings.IsZoomControlEnabled(&mut zoom).unwrap();
            assert!(zoom.as_bool());

            let mut menus = BOOL::from(false);
            settings.AreDefaultContextMenusEnabled(&mut menus).unwrap();
            assert!(menus.as_bool());

            let mut browser_keys = BOOL::from(true);
            settings
                .cast::<ICoreWebView2Settings3>()
                .unwrap()
                .AreBrowserAcceleratorKeysEnabled(&mut browser_keys)
                .unwrap();
            assert!(!browser_keys.as_bool());

            if let Ok(settings) = settings.cast::<ICoreWebView2Settings5>() {
                let mut pinch = BOOL::from(true);
                settings.IsPinchZoomEnabled(&mut pinch).unwrap();
                assert!(!pinch.as_bool());
            }
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings6>() {
                let mut swipe = BOOL::from(true);
                settings.IsSwipeNavigationEnabled(&mut swipe).unwrap();
                assert!(!swipe.as_bool());
            }
        }
    }
    let _ = std::fs::remove_dir_all(temporary);
}
