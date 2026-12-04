use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AccountCookies {
    Empty,
    Malformed,
    Header(String),
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cookie {
    name: Option<String>,
    value: Option<String>,
}

fn header(rows: Value, external: bool) -> AccountCookies {
    let raw = match rows {
        Value::String(text) if external => {
            if text.trim().is_empty() {
                return AccountCookies::Empty;
            }
            match serde_json::from_str(&text) {
                Ok(value) => value,
                Err(_) => return AccountCookies::Malformed,
            }
        }
        Value::Null if external => return AccountCookies::Empty,
        value => value,
    };
    let Ok(Some(cookies)) = serde_json::from_value::<Option<Vec<Option<Cookie>>>>(raw) else {
        return AccountCookies::Malformed;
    };
    let header = cookies
        .into_iter()
        .flatten()
        .filter_map(|cookie| {
            let name = cookie.name?;
            let name = if external { name.trim() } else { &name };
            (!name.is_empty()).then(|| format!("{name}={}", cookie.value.unwrap_or_default()))
        })
        .collect::<Vec<_>>()
        .join("; ");
    if header.is_empty() {
        if external {
            AccountCookies::Malformed
        } else {
            AccountCookies::Empty
        }
    } else {
        AccountCookies::Header(header)
    }
}

pub(crate) async fn account_cookies(
    workspace: &Workspace,
    generation: u64,
    window_id: i64,
    endpoint: &mut Option<bitbrowser::Endpoint>,
) -> Result<AccountCookies, Reply> {
    let (profile, _) = owned_profile(workspace, generation, window_id).await?;
    let pool = &workspace.browsers;
    let read = async {
        if endpoint.is_none() {
            *endpoint = Some(bitbrowser::browser_endpoint(workspace, generation).await?);
        }
        bitbrowser_account_cookie(
            workspace,
            generation,
            endpoint.as_ref().expect("browser endpoint was loaded"),
            &profile.0,
        )
        .await
    };
    let result = tokio::select! {
        biased;
        () = bridge::document_left() => return Err(session_changed()),
        result = read => result?,
    };
    if !pool.active(workspace, generation) {
        return Err(session_changed());
    }
    Ok(result)
}

pub(crate) struct BitBrowserCookieDetail {
    pub(crate) cookies: AccountCookies,
    pub(crate) seq: Option<i64>,
    pub(crate) group_name: Option<String>,
}

pub(crate) async fn bitbrowser_account_cookie_detail(
    workspace: &Workspace,
    generation: u64,
    endpoint: &bitbrowser::Endpoint,
    id: &str,
) -> Result<BitBrowserCookieDetail, Reply> {
    if !workspace.browsers.active(workspace, generation) {
        return Err(session_changed());
    }
    let details = endpoint
        .post(
            &workspace.client,
            "/browser/detail",
            &json!({"id":id}),
            Duration::from_secs(15),
        )
        .await;
    if !workspace.browsers.active(workspace, generation) {
        return Err(session_changed());
    }
    let details = details.map_err(|_| details_unavailable())?;
    if !(details.is_object() || details.is_null()) {
        return Err(details_unavailable());
    }
    let seq = details.get("seq").and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    });
    let group_name = details
        .get("groupName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok(BitBrowserCookieDetail {
        cookies: header(details.get("cookie").cloned().unwrap_or_default(), true),
        seq,
        group_name,
    })
}

pub(crate) async fn bitbrowser_account_cookie(
    workspace: &Workspace,
    generation: u64,
    endpoint: &bitbrowser::Endpoint,
    id: &str,
) -> Result<AccountCookies, Reply> {
    Ok(
        bitbrowser_account_cookie_detail(workspace, generation, endpoint, id)
            .await?
            .cookies,
    )
}

fn details_unavailable() -> Reply {
    Reply::error(502, "无法读取账号窗口资料")
}
