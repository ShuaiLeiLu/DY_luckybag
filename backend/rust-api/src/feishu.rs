use std::sync::LazyLock;
use std::time::Duration;

use reqwest::{Client, redirect::Policy};
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::json;

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
        .expect("validated Feishu HTTP client configuration")
});

pub(crate) fn literal(text: &str) -> String {
    text.replace('<', "＜").replace('>', "＞")
}

pub(crate) async fn post(address: &str, text: &str) -> bool {
    post_with(&CLIENT, address, text).await
}

async fn post_with(client: &Client, address: &str, text: &str) -> bool {
    let Ok(mut reply) = client
        .post(address)
        .json(&json!({"msg_type":"text","content":{"text":text}}))
        .send()
        .await
    else {
        return false;
    };
    if !reply.status().is_success() {
        return false;
    }
    let mut body = Vec::new();
    const LIMIT: usize = 8 * 1024;
    while body.len() < LIMIT {
        match reply.chunk().await {
            Ok(Some(bytes)) => {
                body.extend_from_slice(&bytes[..bytes.len().min(LIMIT - body.len())])
            }
            Ok(None) => break,
            Err(_) => return false,
        }
    }
    let mut decoder = serde_json::Deserializer::from_slice(&body);
    matches!(decoder.deserialize_map(ReceiptCode), Ok(Some(0))) && decoder.end().is_ok()
}

struct ReceiptCode;

impl<'de> Visitor<'de> for ReceiptCode {
    type Value = Option<i64>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a Feishu receipt object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        // Go's encoding/json matches struct field names case-insensitively and
        // lets later fields replace earlier values.
        let mut code = None;
        while let Some(key) = entries.next_key::<String>()? {
            if key.eq_ignore_ascii_case("code") {
                code = entries.next_value()?;
            } else {
                entries.next_value::<IgnoredAny>()?;
            }
        }
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, http::Response, routing::post};
    use serde_json::Value;
    #[tokio::test]
    async fn checks_the_first_eight_kibibytes_of_webhook_receipts_like_go() {
        let cases = [
            ("/ok", r#"{"code":0}"#.to_owned(), true),
            ("/case", r#"{"CODE":0}"#.to_owned(), true),
            ("/duplicate", r#"{"code":7,"code":0}"#.to_owned(), true),
            ("/mixed-case", r#"{"code":7,"CoDe":0}"#.to_owned(), true),
            ("/null", r#"{"code":0,"Code":null}"#.to_owned(), false),
            ("/wrong-type", r#"{"code":"0","code":0}"#.to_owned(), false),
            ("/missing", r#"{"other":0}"#.to_owned(), false),
            ("/integer", r#"{"code":0.0}"#.to_owned(), false),
            (
                "/past-limit",
                format!("{{\"code\":0}}{}extra", " ".repeat(8192 - 10)),
                true,
            ),
            (
                "/before-limit",
                format!("{{\"code\":0}}{}extra", " ".repeat(8191 - 10)),
                false,
            ),
            (
                "/truncated",
                format!("{}{{\"code\":0}}", " ".repeat(8192 - 9)),
                false,
            ),
            ("/second", r#"{"code":0} {}"#.to_owned(), false),
            ("/bad", r#"{"code":0} extra"#.to_owned(), false),
            ("/reject", r#"{"code":999}"#.to_owned(), false),
        ];
        let mut app = Router::new().route(
            "/redirect",
            post(|| async {
                Response::builder()
                    .status(302)
                    .header("location", "/ok")
                    .body(Body::empty())
                    .unwrap()
            }),
        );
        for (path, body, _) in &cases {
            let body = body.clone();
            app = app.route(
                path,
                post(move |axum::Json(request): axum::Json<Value>| async move {
                    assert_eq!(request["msg_type"], "text");
                    assert_eq!(request["content"]["text"], "测试");
                    body
                }),
            );
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let service = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        for (route, _, succeeds) in cases {
            assert_eq!(
                post_with(&client, &format!("http://{address}{route}"), "测试").await,
                succeeds,
                "{route}",
            );
        }
        assert!(!post_with(&client, &format!("http://{address}/redirect"), "测试").await);
        service.abort();
    }
}
