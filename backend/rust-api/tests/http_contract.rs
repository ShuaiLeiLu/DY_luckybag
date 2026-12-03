use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

#[tokio::test]
async fn preserves_the_original_api_root_redirect_and_outside_route_response() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://unused@127.0.0.1:1/unused")
        .unwrap();
    let app = zhisuan_api::app(pool);
    for (method, path, destination) in [
        (Method::GET, "/api", "/api/"),
        (Method::HEAD, "/api?", "/api/"),
        (
            Method::POST,
            "/api?name=two+words&slash=%2F",
            "/api/?name=two+words&slash=%2F",
        ),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(response.headers()[header::LOCATION], destination);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
        assert!(
            to_bytes(response.into_body(), 1024)
                .await
                .unwrap()
                .is_empty()
        );
    }
    let request = Request::builder()
        .uri("/outside-api")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/plain; charset=utf-8"
    );
    assert_eq!(
        to_bytes(response.into_body(), 1024).await.unwrap(),
        "404 page not found\n"
    );
}

#[tokio::test]
async fn local_api_checks_method_origin_authentication_and_body_limit() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://unused@127.0.0.1:1/unused")
        .unwrap();
    let app = zhisuan_api::app(pool);
    let oversized = format!("{{\"password\":\"{}\"}}", "x".repeat(1024 * 1024));
    let cases = [
        (
            Method::GET,
            "/api/user/getUserInfo",
            None,
            "",
            StatusCode::METHOD_NOT_ALLOWED,
            Some("POST"),
        ),
        (
            Method::HEAD,
            "/health",
            None,
            "",
            StatusCode::METHOD_NOT_ALLOWED,
            Some("GET"),
        ),
        (
            Method::POST,
            "/api/user/getUserInfo",
            Some(("origin", "https://other.example")),
            "{}",
            StatusCode::FORBIDDEN,
            None,
        ),
        (
            Method::POST,
            "/api/user/register",
            Some(("sec-fetch-site", "cross-site")),
            "{}",
            StatusCode::FORBIDDEN,
            None,
        ),
        (
            Method::POST,
            "/api/unknown",
            None,
            "{}",
            StatusCode::UNAUTHORIZED,
            None,
        ),
        (
            Method::POST,
            "/api/",
            Some(("authorization", "Bearer short")),
            "{}",
            StatusCode::UNAUTHORIZED,
            None,
        ),
        (
            Method::POST,
            "/api/user/register",
            None,
            &oversized,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            Method::POST,
            "/api/user/register",
            None,
            r#"{"userName":"a","password":"123456"}"#,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            Method::POST,
            "/api/user/register",
            None,
            r#"{"userName":"valid01","password":"123456"} {}"#,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            Method::POST,
            "/api/user/login",
            None,
            r#"{"userName":"valid01","password":5}"#,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            Method::POST,
            "/api/user/login",
            Some(("x-zhisuan-desktop-profile", "invalid")),
            r#"{"userName":"valid01","password":"123456"}"#,
            StatusCode::BAD_REQUEST,
            None,
        ),
    ];
    for (method, path, extra, body, expected, allow) in cases {
        let mut request = Request::builder().method(method.clone()).uri(path);
        if let Some((name, value)) = extra {
            request = request.header(name, value);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_owned())).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{method} {path}");
        assert_eq!(
            response
                .headers()
                .get(header::ALLOW)
                .map(|value| value.to_str().unwrap()),
            allow
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
        if method != Method::HEAD {
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 1024).await.unwrap())
                    .unwrap();
            assert_eq!(body["code"], expected.as_u16());
            assert_eq!(body["data"], Value::Null);
        }
    }
}

#[tokio::test]
async fn credentials_match_the_original_json_field_names_and_order() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://unused@127.0.0.1:1/unused")
        .unwrap();
    let app = zhisuan_api::app(pool);
    let valid = "无效的桌面资料标识";
    let invalid = "无效的账号或密码";
    let cases = [
        (r#"{"username":"valid01","password":"123456"}"#, valid),
        (
            r#"{"USERNAME":"valid01","username":"x","PASSWORD":"123456","password":null}"#,
            valid,
        ),
        (
            r#"{"userName":"wrong","uſername":"valid01","paſsword":"123456","unused":{"a":[false]}}"#,
            valid,
        ),
        (
            r#"{"USERNAME":"valid01","userName":"x","password":"123456"}"#,
            invalid,
        ),
        (
            r#"{"userName":" ","username":"valid01","password":"123456"}"#,
            invalid,
        ),
        (
            r#"{"userName":"valid01","PASSWORd":42,"password":"123456"}"#,
            invalid,
        ),
        (
            r#"{"userName":"valid01","password":"123456","inviteCODE":false}"#,
            invalid,
        ),
    ];
    for (body, message) in cases {
        // A malformed profile lets the test observe credential acceptance without PostgreSQL.
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/user/login")
                    .header("x-zhisuan-desktop-profile", "invalid")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
        let envelope: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1024).await.unwrap()).unwrap();
        assert_eq!(envelope["message"], message, "{body}");
    }
}

#[tokio::test]
async fn health_returns_unavailable_when_postgres_cannot_respond() {
    let peer = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = peer.local_addr().unwrap().port();
    let pool = PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_millis(80))
        .connect_lazy(&format!("postgres://unused@127.0.0.1:{port}/unused"))
        .unwrap();
    let response = zhisuan_api::app(pool)
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024).await.unwrap()).unwrap();
    assert_eq!(body["code"], 503);
    assert_eq!(body["message"], "本地数据库未就绪");
}
