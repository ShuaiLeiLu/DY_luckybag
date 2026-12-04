use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures_util::future::join_all;
use reqwest::{Client, StatusCode, Url};
use tokio::sync::watch;

use crate::{Workspace, browser};

use super::{
    abogus,
    cookies::account_headers,
    details::{
        Activities, ActivityReply, RoomEntry, decode_lottery_data, decode_red_bags_data,
        valid_room_id,
    },
    feed::{Kinds, RoomWork, Rooms, decode_feed_with_count},
    upload::UploadQueue,
};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const FEED_PATH: &str = concat!(
    "/webcast/feed/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&browser_language=zh-CN",
    "&enter_from=page_refresh&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_platform=Win32&browser_name=Chrome&browser_version=114.0.0.0",
    "&channel=channel_pc_web&request_tag_from=web&need_map=1&liveid=1&is_draw=1&inner_from_drawer=0",
    "&custom_count=8&action=load_more&action_type=loadmore&enter_source=web_homepage_hot_web_live_card&source_key=web_homepage_hot_web_live_card",
);
const LOTTERY_DETAIL_PATH: &str = "/webcast/lottery/melon/lottery_info/";
const RED_BAG_DETAIL_PATH: &str = "/webcast/luckybox/box/list/";
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_BODY_BYTES: usize = 2 << 20;
const VISIT_DELAY_MIN_MS: u64 = 200;
const VISIT_DELAY_MAX_MS: u64 = 700;
const FEED_DELAY_MIN_MS: u64 = 1500;
const FEED_DELAY_MAX_MS: u64 = 3500;
const CHECK_RETRY_DELAY: Duration = Duration::from_secs(20);

pub(super) const ERR_COOKIE_MISSING: &str = "未添加采集 CK";
pub(super) const ERR_RATE_LIMITED: &str = "平台拒绝了当前窗口的访问，已停止采集。";

struct PoolState {
    cookies: Vec<String>,
    cursor: usize,
}

pub(super) struct CookiePool {
    state: Mutex<PoolState>,
}

impl CookiePool {
    pub(super) fn new(cookies: Vec<String>) -> Self {
        Self {
            state: Mutex::new(PoolState { cookies, cursor: 0 }),
        }
    }

    pub(super) fn next(&self) -> Option<(String, usize)> {
        let mut state = self.state.lock().unwrap();
        let len = state.cookies.len();
        if len == 0 {
            return None;
        }
        let ck = state.cookies[state.cursor % len].clone();
        state.cursor = state.cursor.wrapping_add(1);
        Some((ck, len))
    }

    pub(super) fn invalidate(&self, cookie: &str) -> usize {
        let mut state = self.state.lock().unwrap();
        state.cookies.retain(|item| item != cookie);
        state.cookies.len()
    }

    pub(super) fn len(&self) -> usize {
        self.state.lock().unwrap().cookies.len()
    }
}

fn minimum_end() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
        + 60
}

fn jitter_ms(min_ms: u64, max_ms: u64) -> Duration {
    if max_ms <= min_ms {
        return Duration::from_millis(min_ms);
    }
    let span = max_ms - min_ms;
    let delta = getrandom::u64().unwrap_or_default() % span;
    Duration::from_millis(min_ms + delta)
}

async fn read_http_body(
    client: &Client,
    endpoint: &str,
    cookie_header: &str,
    referer: &str,
    sign_abogus: bool,
    sec_ch_ua: &str,
) -> Result<(Vec<u8>, u16), ()> {
    let target = if sign_abogus {
        abogus::sign_url(endpoint, USER_AGENT)
    } else {
        endpoint.to_owned()
    };
    let mut request = client.get(&target).timeout(HTTP_TIMEOUT);
    for (name, value) in account_headers(browser::LIVE_HOME, cookie_header) {
        if matches!(
            name,
            "Accept-Language" | "Referer" | "Sec-CH-UA" | "Sec-CH-UA-Platform"
        ) {
            continue;
        }
        request = request.header(name, value);
    }
    request = request
        .header(
            "Accept-Language",
            "zh-CN,zh;q=0.9,en-GB;q=0.8,en-US;q=0.7,en;q=0.6",
        )
        .header("Cache-Control", "no-cache")
        .header("Pragma", "no-cache")
        .header("Sec-CH-UA-Platform", "\"Windows\"");
    if !sec_ch_ua.is_empty() {
        request = request.header("Sec-CH-UA", sec_ch_ua);
    }
    if !referer.is_empty() {
        request = request.header("Referer", referer);
    }
    let mut response = request.send().await.map_err(|_| ())?;
    let status = response.status();
    if matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
    ) || status.is_redirection()
    {
        return Ok((Vec::new(), status.as_u16()));
    }
    if status != StatusCode::OK {
        return Ok((Vec::new(), status.as_u16()));
    }
    if response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("text/html"))
    {
        return Ok((Vec::new(), StatusCode::FORBIDDEN.as_u16()));
    }
    let mut body = Vec::new();
    while body.len() <= MAX_BODY_BYTES {
        match response.chunk().await {
            Ok(Some(bytes)) => {
                if body.len() + bytes.len() > MAX_BODY_BYTES {
                    return Err(());
                }
                body.extend_from_slice(&bytes);
            }
            Ok(None) => break,
            Err(_) => return Err(()),
        }
    }
    Ok((body, StatusCode::OK.as_u16()))
}

pub(super) enum FeedOutcome {
    Rooms { rooms: Rooms, scanned: usize },
    RateLimited,
    Unauthorized,
    Retryable,
}

pub(super) async fn read_feed(client: &Client, home: &Url, cookie_header: &str) -> FeedOutcome {
    let Ok(endpoint) = home.join(FEED_PATH) else {
        return FeedOutcome::Retryable;
    };
    let Ok((body, status)) = read_http_body(
        client,
        endpoint.as_str(),
        cookie_header,
        browser::LIVE_HOME,
        false,
        "\"Chromium\";v=\"130\", \"Not:A - Brand\";v=\"24\"",
    )
    .await
    else {
        return FeedOutcome::Retryable;
    };
    if status == StatusCode::TOO_MANY_REQUESTS.as_u16() {
        return FeedOutcome::RateLimited;
    }
    if matches!(status, 401 | 403 | 301 | 302 | 303 | 307 | 308) {
        return FeedOutcome::Unauthorized;
    }
    if status != StatusCode::OK.as_u16() {
        return FeedOutcome::Retryable;
    }
    let (mut rooms, scanned, ok) = decode_feed_with_count(&body);
    if !ok {
        return FeedOutcome::Retryable;
    }
    rooms.retain_verified_entries();
    FeedOutcome::Rooms { rooms, scanned }
}

pub(super) async fn read_room_details(
    client: &Client,
    home: &Url,
    cookie_header: &str,
    web_rid: &str,
    entry: &RoomEntry,
    wanted: Kinds,
) -> (Activities, u16) {
    let mut activities = Activities::default();
    if !valid_room_id(web_rid)
        || !valid_room_id(&entry.room_id)
        || entry.room_id.bytes().all(|b| b == b'0')
    {
        return (activities, 0);
    }
    let referer = format!("{}{web_rid}", browser::LIVE_HOME);
    let specs = [
        (
            Kinds::LOTTERY,
            LOTTERY_DETAIL_PATH,
            format!(
                "?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_language=zh-CN&browser_platform=Win32&browser_name=Chrome&browser_version=143.0.0.0&room_id={}&query_from=1",
                entry.room_id
            ),
            true,
            "\"Google Chrome\";v=\"143\", \"Chromium\";v=\"143\", \"Not A(Brand\";v=\"24\"",
        ),
        (
            Kinds::RED_BAG,
            RED_BAG_DETAIL_PATH,
            format!(
                "?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&cookie_enabled=true&screen_width=1680&screen_height=1050&browser_language=zh-CN&browser_platform=MacIntel&browser_name=Chrome&browser_version=142.0.0.0&room_id={}",
                entry.room_id
            ),
            false,
            "\"Google Chrome\";v=\"142\", \"Chromium\";v=\"142\", \"Not A(Brand\";v=\"24\"",
        ),
    ];

    for (kind, path, query, sign_abogus, sec_ch_ua) in specs {
        if !wanted.contains(kind) {
            continue;
        }
        let Ok(base) = home.join(path) else {
            continue;
        };
        let endpoint = format!("{base}{query}");
        let Ok((body, status)) = read_http_body(
            client,
            &endpoint,
            cookie_header,
            &referer,
            sign_abogus,
            sec_ch_ua,
        )
        .await
        else {
            continue;
        };
        if matches!(status, 429 | 401 | 403) {
            return (activities, status);
        }
        if status != StatusCode::OK.as_u16() {
            continue;
        }
        let Ok(reply) = serde_json::from_slice::<ActivityReply<'_>>(&body) else {
            continue;
        };
        if reply.status_code != 0 {
            continue;
        }
        let Some(data) = reply.data else {
            continue;
        };
        let min_end = minimum_end();
        if kind == Kinds::LOTTERY {
            if let Some(lottery) = decode_lottery_data(data, web_rid, entry, None, min_end) {
                activities.lotteries.push(lottery);
            }
        } else {
            activities
                .red_bags
                .extend(decode_red_bags_data(data, web_rid, entry, None, min_end));
        }
    }
    (activities, 0)
}

pub(super) struct ScanHooks<S, C, T, P> {
    pub(super) scope_for_round: S,
    pub(super) on_cookie_count: C,
    pub(super) on_active_threads: T,
    pub(super) on_scanned: P,
}

pub(super) async fn scan_cookies<S, C, T, P>(
    workspace: &Workspace,
    generation: u64,
    threads: usize,
    cookies: Vec<String>,
    hooks: ScanHooks<S, C, T, P>,
    queue: &UploadQueue,
    stop: &mut watch::Receiver<bool>,
) -> Result<(), String>
where
    S: Fn() -> Kinds + Sync,
    C: Fn(usize) + Sync,
    T: Fn(usize) + Sync,
    P: Fn(usize) + Sync,
{
    let ScanHooks {
        scope_for_round,
        on_cookie_count,
        on_active_threads,
        on_scanned,
    } = hooks;
    if cookies.is_empty() {
        return Err(ERR_COOKIE_MISSING.into());
    }
    let home = Url::parse(workspace.tasks.home()).map_err(|_| "直播活动首页暂时不可用")?;
    let pool = Arc::new(CookiePool::new(cookies));
    let worker_threads = threads.clamp(1, 5);
    let active_workers = Arc::new(AtomicUsize::new(worker_threads));
    let (worker_cancel, _) = watch::channel(false);
    let fatal_error: Mutex<Option<String>> = Mutex::new(None);
    on_cookie_count(pool.len());
    on_active_threads(worker_threads);

    let scope_ref = &scope_for_round;
    let cookie_count_ref = &on_cookie_count;
    let active_threads_ref = &on_active_threads;
    let scanned_ref = &on_scanned;
    let fatal_ref = &fatal_error;
    let home_ref = &home;

    // 1:1 with original 2.0.10 CollectManager.js + worker.jsc:
    // spawn N independent worker loops (1..=5), each pulling /webcast/feed/, checking rooms,
    // fetching room details with visit jitter, and pushing into the shared upload queue.
    let workers = (0..worker_threads).map(|_| {
        let pool = Arc::clone(&pool);
        let active_workers = Arc::clone(&active_workers);
        let worker_cancel = worker_cancel.clone();
        let mut local_stop = worker_cancel.subscribe();
        let mut outer_stop = stop.clone();
        async move {
            let outcome: Result<(), String> = loop {
                if *outer_stop.borrow()
                    || *local_stop.borrow()
                    || workspace.session_generation().ok() != Some(generation)
                {
                    break Ok(());
                }
                let Some((ck, remaining)) = pool.next() else {
                    break Err(ERR_COOKIE_MISSING.into());
                };
                cookie_count_ref(remaining);

                let feed = tokio::select! {
                    biased;
                    _ = outer_stop.wait_for(|v| *v) => break Ok(()),
                    _ = local_stop.wait_for(|v| *v) => break Ok(()),
                    outcome = read_feed(&workspace.client, home_ref, &ck) => outcome,
                };
                let (mut rooms, scanned) = match feed {
                    FeedOutcome::Rooms { rooms, scanned } => (rooms, scanned),
                    FeedOutcome::RateLimited => break Err(ERR_RATE_LIMITED.into()),
                    FeedOutcome::Unauthorized => {
                        let left = pool.invalidate(&ck);
                        cookie_count_ref(left);
                        if left == 0 {
                            break Err(ERR_COOKIE_MISSING.into());
                        }
                        continue;
                    }
                    FeedOutcome::Retryable => {
                        let delay = Duration::from_secs(2) + jitter_ms(0, 3000);
                        if !wait_either(&mut outer_stop, &mut local_stop, delay).await {
                            break Ok(());
                        }
                        continue;
                    }
                };

                if scanned > 0 {
                    scanned_ref(scanned);
                }

                rooms.retain_kinds(scope_ref());

                let mut delay = jitter_ms(FEED_DELAY_MIN_MS, FEED_DELAY_MAX_MS);
                if !rooms.is_empty() {
                    let uncollected = tokio::select! {
                        biased;
                        _ = outer_stop.wait_for(|v| *v) => break Ok(()),
                        _ = local_stop.wait_for(|v| *v) => break Ok(()),
                        result = rooms.uncollected(workspace, generation) => result,
                    };
                    match uncollected {
                        Ok(pending) => {
                            let items: Vec<RoomWork> = pending.into_work_items();
                            for item in items {
                                if *outer_stop.borrow() || *local_stop.borrow() {
                                    break;
                                }
                                let Some(entry) = item.feed_entry.as_ref() else {
                                    continue;
                                };
                                let Some((detail_ck, _)) = pool.next() else {
                                    break;
                                };
                                if !wait_either(
                                    &mut outer_stop,
                                    &mut local_stop,
                                    jitter_ms(VISIT_DELAY_MIN_MS, VISIT_DELAY_MAX_MS),
                                )
                                .await
                                {
                                    break;
                                }
                                let (activities, denial) = tokio::select! {
                                    biased;
                                    _ = outer_stop.wait_for(|v| *v) => break,
                                    _ = local_stop.wait_for(|v| *v) => break,
                                    result = read_room_details(
                                        &workspace.client,
                                        home_ref,
                                        &detail_ck,
                                        &item.web_rid,
                                        entry,
                                        item.kinds,
                                    ) => result,
                                };
                                if denial == StatusCode::TOO_MANY_REQUESTS.as_u16() {
                                    let _ = worker_cancel.send_replace(true);
                                    let mut slot = fatal_ref.lock().unwrap();
                                    if slot.is_none() {
                                        *slot = Some(ERR_RATE_LIMITED.into());
                                    }
                                    break;
                                }
                                if matches!(denial, 401 | 403) {
                                    let left = pool.invalidate(&detail_ck);
                                    cookie_count_ref(left);
                                    if left == 0 {
                                        let _ = worker_cancel.send_replace(true);
                                        let mut slot = fatal_ref.lock().unwrap();
                                        if slot.is_none() {
                                            *slot = Some(ERR_COOKIE_MISSING.into());
                                        }
                                        break;
                                    }
                                    continue;
                                }
                                if !activities.is_empty() {
                                    queue.add(activities);
                                }
                            }
                        }
                        Err(reply) if reply.retryable => {
                            delay = CHECK_RETRY_DELAY;
                        }
                        Err(reply) => break Err(reply.message),
                    }
                }

                if !wait_either(&mut outer_stop, &mut local_stop, delay).await {
                    break Ok(());
                }
            };

            if let Err(err) = outcome {
                let mut slot = fatal_ref.lock().unwrap();
                if slot.is_none() {
                    *slot = Some(err);
                }
                let _ = worker_cancel.send_replace(true);
            }
            let remaining = active_workers
                .fetch_sub(1, Ordering::AcqRel)
                .saturating_sub(1);
            active_threads_ref(remaining);
        }
    });

    join_all(workers).await;
    on_active_threads(0);
    match fatal_error.into_inner().unwrap() {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

async fn wait_either(
    outer: &mut watch::Receiver<bool>,
    inner: &mut watch::Receiver<bool>,
    delay: Duration,
) -> bool {
    tokio::select! {
        biased;
        _ = outer.wait_for(|v| *v) => false,
        _ = inner.wait_for(|v| *v) => false,
        () = tokio::time::sleep(delay) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::atomic::{AtomicBool, Ordering},
    };

    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode, Uri},
        routing::get,
    };
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;

    fn query_map(uri: &Uri) -> HashMap<String, String> {
        let mut map = HashMap::new();
        if let Some(query) = uri.query() {
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    map.insert(k.to_owned(), v.to_owned());
                }
            }
        }
        map
    }

    #[tokio::test]
    async fn pure_http_collection_reads_feed_and_details_with_abogus() {
        let future_end = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
            + 180;
        let saw_feed = Arc::new(AtomicBool::new(false));
        let saw_lottery = Arc::new(AtomicBool::new(false));
        let saw_red_bag = Arc::new(AtomicBool::new(false));

        let app = Router::new()
            .route(
                "/webcast/feed/",
                get({
                    let saw_feed = Arc::clone(&saw_feed);
                    move |headers: HeaderMap, uri: Uri| {
                        let saw_feed = Arc::clone(&saw_feed);
                        async move {
                            let params = query_map(&uri);
                            if headers.get("cookie").and_then(|v| v.to_str().ok())
                                != Some("sessionid=ok; msToken=cktoken99")
                            {
                                return (StatusCode::UNAUTHORIZED, Json(json!({})));
                            }
                            if params.contains_key("a_bogus")
                                || params.contains_key("msToken")
                                || headers.get("referer").and_then(|v| v.to_str().ok())
                                    != Some(browser::LIVE_HOME)
                            {
                                return (StatusCode::BAD_REQUEST, Json(json!({})));
                            }
                            saw_feed.store(true, Ordering::Relaxed);
                            (
                                StatusCode::OK,
                                Json(json!({
                                    "status_code": 0,
                                    "data": [{
                                        "data": {
                                            "id_str": "999001",
                                            "user_count": 120,
                                            "owner": { "web_rid": "777001" },
                                            "others": {
                                                "web_enter_benefit_point_data": {
                                                    "has_ongoing_lottery": true,
                                                    "has_ongoing_lucky_money": true
                                                }
                                            }
                                        }
                                    }]
                                })),
                            )
                        }
                    }
                }),
            )
            .route(
                "/webcast/lottery/melon/lottery_info/",
                get({
                    let saw_lottery = Arc::clone(&saw_lottery);
                    move |headers: HeaderMap, uri: Uri| {
                        let saw_lottery = Arc::clone(&saw_lottery);
                        async move {
                            let params = query_map(&uri);
                            let ms_token = params.get("msToken").map(String::as_str).unwrap_or("");
                            if ms_token.len() != 120
                                || !ms_token.bytes().all(|b| b.is_ascii_alphanumeric())
                                || params.get("a_bogus").map_or(0, String::len) < 100
                                || params.get("room_id").map(String::as_str) != Some("999001")
                                || params.get("query_from").map(String::as_str) != Some("1")
                                || headers.get("referer").and_then(|v| v.to_str().ok())
                                    != Some("https://live.douyin.com/777001")
                            {
                                return (StatusCode::BAD_REQUEST, Json(json!({})));
                            }
                            saw_lottery.store(true, Ordering::Relaxed);
                            (
                                StatusCode::OK,
                                Json(json!({
                                    "status_code": 0,
                                    "data": {
                                        "lottery_info": {
                                            "lottery_id_str": "100000000000555001",
                                            "draw_time": future_end,
                                            "start_time": future_end - 300,
                                            "prize_info": { "name": "抖币福袋", "type": 1 },
                                            "prize_count": 100,
                                            "lucky_count": 10,
                                            "candidate_num": 50,
                                            "conditions": [{"type": 3}]
                                        }
                                    }
                                })),
                            )
                        }
                    }
                }),
            )
            .route(
                "/webcast/luckybox/box/list/",
                get({
                    let saw_red_bag = Arc::clone(&saw_red_bag);
                    move |headers: HeaderMap, uri: Uri| {
                        let saw_red_bag = Arc::clone(&saw_red_bag);
                        async move {
                            let params = query_map(&uri);
                            if params.contains_key("a_bogus")
                                || params.get("room_id").map(String::as_str) != Some("999001")
                                || headers.get("referer").and_then(|v| v.to_str().ok())
                                    != Some("https://live.douyin.com/777001")
                            {
                                return (StatusCode::BAD_REQUEST, Json(json!({})));
                            }
                            saw_red_bag.store(true, Ordering::Relaxed);
                            (
                                StatusCode::OK,
                                Json(json!({
                                    "status_code": 0,
                                    "data": [{
                                        "box_id_str": "100000000000666001",
                                        "send_time": (future_end - 180) * 1000,
                                        "delay_time": 180,
                                        "title": "钻石红包",
                                        "diamond_count": 200,
                                        "business_type": 2,
                                        "biz_extra": "{\"tags\":[\"first\",\"second\",\"20份\"]}"
                                    }]
                                })),
                            )
                        }
                    }
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = Client::new();
        let home = Url::parse(&format!("http://{addr}/")).unwrap();
        let cookie = "sessionid=ok; msToken=cktoken99";

        let FeedOutcome::Rooms { rooms, scanned } = read_feed(&client, &home, cookie).await else {
            panic!("expected rooms from feed");
        };
        assert!(saw_feed.load(Ordering::Relaxed));
        assert_eq!(scanned, 1);
        let work = rooms.into_work_items();
        assert_eq!(work.len(), 1);
        assert_eq!(work[0].web_rid, "777001");
        assert_eq!(work[0].kinds, Kinds::BOTH);
        let entry = work[0].feed_entry.as_ref().unwrap();

        let (activities, denial) =
            read_room_details(&client, &home, cookie, "777001", entry, Kinds::BOTH).await;
        assert_eq!(denial, 0);
        assert!(saw_lottery.load(Ordering::Relaxed));
        assert!(saw_red_bag.load(Ordering::Relaxed));
        assert_eq!(activities.lotteries.len(), 1);
        assert_eq!(activities.lotteries[0].id, "100000000000555001");
        assert_eq!(activities.red_bags.len(), 1);
        assert_eq!(activities.red_bags[0].id, "100000000000666001");
    }
}
