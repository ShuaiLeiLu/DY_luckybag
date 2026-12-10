use super::{Method, Request, StatusCode, asset, header};

#[cfg(target_os = "linux")]
#[test]
fn notification_script_sends_both_original_mp3_files_on_dom_ready() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let script = super::linux_audio_script();
    let payload = script.strip_prefix("window.addEventListener('DOMContentLoaded', () => window.__zhisuanEmit('zhisuan-alert-audio',")
        .and_then(|s| s.strip_suffix("), {once:true});")).unwrap();
    let sources: std::collections::BTreeMap<String, String> =
        serde_json::from_str(payload).unwrap();
    assert_eq!(sources.len(), 2);
    for (key, file) in [("playErrorSound", "error.mp3"), ("playWinSound", "win.mp3")] {
        let encoded = sources[key]
            .strip_prefix("data:audio/mpeg;base64,")
            .unwrap();
        assert!(STANDARD.decode(encoded).unwrap().as_slice() == super::web_asset(file).unwrap());
    }
}

#[test]
fn ui_script_serves_the_exact_embedded_module() {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let request = Request::builder()
        .method(Method::GET)
        .uri("http://mygo.localhost/ui-module.js")
        .body(Vec::new())
        .unwrap();
    let response = asset(request);
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/javascript; charset=utf-8"
    );
    let body = std::str::from_utf8(response.body().as_ref()).unwrap();
    let (prefix, suffix) = include_str!("ui-module.js")
        .split_once("__WORKBENCH_WASM_BASE64__")
        .unwrap();
    let encoded = body
        .strip_prefix(prefix)
        .unwrap()
        .strip_suffix(suffix)
        .unwrap();
    let decoded = STANDARD.decode(encoded).unwrap();
    assert!(
        decoded.as_slice() == include_bytes!(concat!(env!("OUT_DIR"), "/workbench.wasm")),
        "UI response contains different WASM bytes"
    );
}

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
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web");
    assert_eq!(
        index.body().as_ref(),
        std::fs::read(web.join("index.html")).unwrap()
    );
    for name in include_str!("../../../../frontend/web-assets.txt").lines() {
        let path = web.join(name);
        let content_type = match path.extension().unwrap().to_str().unwrap() {
            "html" => "text/html; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "mp3" => "audio/mpeg",
            other => panic!("missing content type for {other}"),
        };
        let response = asset(request(Method::GET, &format!("/{name}")));
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], content_type);
        assert_eq!(
            response.body().as_ref(),
            std::fs::read(&path).unwrap(),
            "{name}"
        );
    }
    // Check the page independently of the manifest so a missing script or style fails here.
    let html = std::str::from_utf8(index.body().as_ref()).unwrap();
    for attr in ["src=\"./", "href=\"./"] {
        for suffix in html.split(attr).skip(1) {
            let (name, _) = suffix.split_once('"').unwrap();
            assert_eq!(
                asset(request(Method::GET, &format!("/{name}"))).status(),
                StatusCode::OK,
                "{name}"
            );
        }
    }
    for sound in ["/win.mp3", "/error.mp3"] {
        assert_eq!(asset(request(Method::GET, sound)).status(), StatusCode::OK);
    }
    for (method, path) in [
        (Method::POST, "/index.html"),
        (Method::GET, "/index.html?unexpected"),
        (Method::GET, "/missing.js"),
        (Method::GET, "/index.html.bak"),
        (Method::GET, "/workspace-template-config.js"),
    ] {
        assert_eq!(asset(request(method, path)).status(), StatusCode::NOT_FOUND);
    }
}
