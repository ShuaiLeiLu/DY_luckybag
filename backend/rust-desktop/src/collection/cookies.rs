use std::{collections::HashSet, time::Duration};

use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Reply, Workspace, bitbrowser, bridge,
    browser::{self, AccountCookies, AccountTarget, CollectionReply},
};

const ACCOUNT_PATH: &str = "/webcast/user/me/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=page_refresh&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_language=zh-CN&browser_platform=Win32&browser_name=Chrome&browser_version=139.0.0.0&room_id=0&msToken=&a_bogus=";

pub(super) fn account_endpoint(home: &Url) -> Option<Url> {
    home.join(ACCOUNT_PATH).ok()
}

fn cookie_fields(header: &str) -> impl Iterator<Item = (&str, &str)> {
    header.split(';').filter_map(|field| {
        let (name, value) = field.trim().split_once('=')?;
        let name = name.trim();
        (!name.is_empty() && !name.contains([' ', '\t', '\r', '\n']))
            .then_some((name, value.trim()))
    })
}

pub(super) fn cookie_value<'a>(header: &'a str, target: &str) -> Option<&'a str> {
    cookie_fields(header)
        .find(|&(name, _)| name == target)
        .map(|(_, value)| value)
}

pub(crate) fn normalize_cookie_headers(headers: &[Value]) -> Option<Vec<String>> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for header in headers {
        if header.is_null() {
            continue;
        }
        let raw = header.as_str()?.trim();
        if cookie_fields(raw).next().is_some() && seen.insert(raw) {
            result.push(raw.to_owned());
        }
    }
    Some(result)
}

pub(super) async fn group_cookies(
    workspace: &Workspace,
    generation: u64,
    targets: &[AccountTarget],
) -> Vec<super::job::AutoImportedCookie> {
    let Ok(endpoint) = bitbrowser::browser_endpoint(workspace, generation).await else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for id in targets.iter().filter_map(AccountTarget::bitbrowser_id) {
        if let Ok(detail) =
            browser::bitbrowser_account_cookie_detail(workspace, generation, &endpoint, id).await
            && let AccountCookies::Header(header) = detail.cookies
            && cookie_fields(&header).next().is_some()
            && seen.insert(header.clone())
        {
            result.push(super::job::AutoImportedCookie {
                seq: detail
                    .seq
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into()),
                group_name: detail.group_name.unwrap_or_else(|| "-".into()),
                ck: header,
            });
        }
    }
    result
}

pub(crate) async fn check(workspace: &Workspace, input: &[Value]) -> Reply {
    let home = Url::parse(browser::LIVE_HOME).expect("fixed live home URL");
    check_with(
        &workspace.client,
        &account_endpoint(&home).expect("fixed account URL"),
        input,
    )
    .await
}

async fn check_with(client: &Client, endpoint: &Url, input: &[Value]) -> Reply {
    let mut seen = HashSet::new();
    let mut headers = Vec::new();
    for value in input {
        let Some(raw) = value.as_str() else {
            if value.is_null() {
                continue;
            }
            return Reply::error(400, "桌面命令参数无效");
        };
        let raw = raw.trim();
        if cookie_fields(raw).next().is_some() && seen.insert(raw) {
            headers.push(raw);
        }
    }
    if headers.is_empty() {
        return Reply::error(400, "请先导入 CK");
    }
    let mut statuses = Vec::with_capacity(headers.len());
    for (index, raw) in headers.into_iter().enumerate() {
        let check = async {
            if index != 0 {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            online(client, endpoint, raw).await
        };
        let online = tokio::select! {
            biased;
            () = bridge::document_left() => return Reply::error(409, "本地会话已变更，请重试。"),
            online = check => online,
        };
        statuses.push(if online { 1 } else { 2 });
    }
    Reply::data(json!(statuses))
}

pub(super) fn account_headers<'a>(home: &'a str, raw: &'a str) -> Vec<(&'static str, &'a str)> {
    let mut headers = vec![
        ("Accept", "application/json, text/plain, */*"),
        ("Accept-Language", "zh-CN,zh;q=0.9"),
        ("Referer", home),
        ("Cookie", raw),
        (
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36",
        ),
        ("Priority", "u=1, i"),
        (
            "Sec-CH-UA",
            r#""Not;A=Brand";v="99", "Google Chrome";v="139", "Chromium";v="139""#,
        ),
        ("Sec-CH-UA-Mobile", "?0"),
        ("Sec-CH-UA-Platform", "\"macOS\""),
        ("Sec-Fetch-Dest", "empty"),
        ("Sec-Fetch-Mode", "cors"),
        ("Sec-Fetch-Site", "same-origin"),
    ];
    if let Some((_, token)) = cookie_fields(raw).find(|&(name, _)| name == "csrf_session_id")
        && !token.is_empty()
    {
        headers.push(("X-Secsdk-Csrf-Token", token));
    }
    headers
}

async fn online(client: &Client, endpoint: &Url, raw: &str) -> bool {
    let mut request = client
        .get(endpoint.clone())
        .timeout(Duration::from_secs(15));
    for (name, value) in account_headers(browser::LIVE_HOME, raw) {
        request = request.header(name, value);
    }
    let Ok(mut response) = request.send().await else {
        return false;
    };
    if response.status() != reqwest::StatusCode::OK {
        return false;
    }
    const LIMIT: usize = 64 << 10;
    let mut body = Vec::new();
    while body.len() < LIMIT {
        match response.chunk().await {
            Ok(Some(bytes)) => {
                body.extend_from_slice(&bytes[..bytes.len().min(LIMIT - body.len())])
            }
            Ok(None) => break,
            Err(_) => return false,
        }
    }
    browser::account_status(CollectionReply::Account, &body) == Some(true)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Group {
    id: Option<i64>,
    name: Option<String>,
    windows: Option<Vec<Option<Window>>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Window {
    id: Option<i64>,
    seq: Option<i64>,
}

pub(crate) async fn import(workspace: &Workspace, input: &[Value]) -> Reply {
    let Ok(generation) = workspace.session_generation() else {
        return Reply::error(401, "请先登录本地工作台。");
    };
    if input
        .iter()
        .any(|value| !value.is_null() && !value.is_i64())
    {
        return Reply::error(400, "桌面命令参数无效");
    }
    let groups = workspace
        .send(
            "/api/manager/getGroupList",
            &json!({}),
            Duration::from_secs(5),
            Some(generation),
        )
        .await;
    if groups.code != 200 {
        return groups;
    }
    let Ok(groups) = serde_json::from_value::<Option<Vec<Option<Group>>>>(groups.data) else {
        return Reply::error(502, "本地服务返回了无效的浏览器分组。");
    };
    if input.is_empty() {
        return Reply::error(400, "请选择分组");
    }
    let groups: std::collections::HashMap<_, _> = groups
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|group| Some((group.id.filter(|id| *id > 0)?, group)))
        .collect();
    let mut seen = HashSet::new();
    let mut selected = Vec::new();
    for id in input.iter().filter_map(Value::as_i64).filter(|id| *id > 0) {
        if !seen.insert(id) {
            continue;
        }
        let Some(group) = groups.get(&id) else {
            return Reply::error(400, "选择的分组窗口列表获取失败");
        };
        for window in group.windows.iter().flatten().flatten() {
            let Some(id) = window.id.filter(|id| *id > 0) else {
                continue;
            };
            let seq = window
                .seq
                .filter(|seq| *seq > 0)
                .unwrap_or(selected.len() as i64 + 1);
            selected.push((id, seq, group.name.as_deref().unwrap_or_default()));
        }
    }
    if selected.is_empty() {
        return Reply::error(400, "选择的分组下没有窗口");
    }

    let (mut entries, mut empty, mut malformed, mut detail_failed) = (Vec::new(), 0, 0, 0);
    let mut endpoint = None;
    for (id, seq, group_name) in selected {
        if !bridge::document_is_current() || workspace.session_generation().ok() != Some(generation)
        {
            return Reply::error(409, "本地会话已变更，请重试。");
        }
        match browser::account_cookies(workspace, generation, id, &mut endpoint).await {
            Ok(AccountCookies::Empty) => empty += 1,
            Ok(AccountCookies::Header(ck)) if cookie_fields(&ck).next().is_some() => {
                entries.push(json!({"seq":seq,"groupName":group_name,"ck":ck}));
            }
            Ok(_) => malformed += 1,
            Err(reply) if matches!(reply.code, 401 | 403 | 409) => return reply,
            Err(_) => detail_failed += 1,
        }
    }
    if !bridge::document_is_current() {
        return Reply::error(409, "本地会话已变更，请重试。");
    }
    Reply::data(
        json!({"entries":entries,"empty":empty,"malformed":malformed,"detailFailed":detail_failed}),
    )
}

#[cfg(test)]
mod tests;
