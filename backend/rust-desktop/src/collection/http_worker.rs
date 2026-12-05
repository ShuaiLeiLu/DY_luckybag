use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use futures_util::future::join_all;
use reqwest::{Client, StatusCode, Url};
use tokio::sync::watch;

use crate::{Workspace, browser, tasks::diag_record};

use super::{
    abogus,
    details::{
        Activities, ActivityReply, RoomEntry, decode_lottery_data, decode_red_bags_data,
        diagnose_lottery_drop, valid_room_id,
    },
    feed::{Kinds, RoomWork, Rooms, decode_feed_with_count},
    upload::UploadQueue,
};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const FEED_PATH: &str = concat!(
    "/webcast/feed/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN",
    "&enter_from=page_refresh&cookie_enabled=true&screen_width=2560&screen_height=1440",
    "&browser_language=zh-CN&browser_platform=Win32&browser_name=Chrome&browser_version=114.0.0.0",
    "&channel=channel_pc_web&request_tag_from=web&need_map=1&liveid=1&is_draw=1&inner_from_drawer=0",
    "&custom_count=8&action=load_more&action_type=loadmore&enter_source=web_homepage_hot_web_live_card&source_key=web_homepage_hot_web_live_card",
);
const LOTTERY_DETAIL_PATH: &str = "/webcast/lottery/melon/lottery_info/";
const RED_BAG_DETAIL_PATH: &str = "/webcast/luckybox/box/list/";
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_BODY_BYTES: usize = 2 << 20;
// 1:1 with original 2.0.10 worker.jsc: VISIT_DELAY_MIN_SECONDS = 2, VISIT_DELAY_MAX_SECONDS = 5.
#[cfg(not(test))]
const VISIT_DELAY_MIN_MS: u64 = 2000;
#[cfg(not(test))]
const VISIT_DELAY_MAX_MS: u64 = 5000;
#[cfg(test)]
const VISIT_DELAY_MIN_MS: u64 = 10;
#[cfg(test)]
const VISIT_DELAY_MAX_MS: u64 = 30;
const ROOM_COOLDOWN: Duration = Duration::from_secs(30);
const FEED_DELAY_MIN_MS: u64 = 1500;
const FEED_DELAY_MAX_MS: u64 = 3500;
const CHECK_RETRY_DELAY: Duration = Duration::from_secs(20);

/// Cross-thread room cooldown deduplicator so N worker threads do not hammer the same room
/// simultaneously (mirroring original CollectManager.js central queue deduplication).
struct RecentRooms {
    ttl: Duration,
    seen: Mutex<HashMap<(String, u8), Instant>>,
}

impl RecentRooms {
    fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            seen: Mutex::new(HashMap::new()),
        }
    }

    fn claim(&self, web_rid: &str, wanted: Kinds) -> Kinds {
        let now = Instant::now();
        let mut seen = self.seen.lock().unwrap();
        if seen.len() > 2048 {
            seen.retain(|_, until| *until > now);
        }
        let mut granted = Kinds::NONE;
        for (kind, bit) in [(Kinds::LOTTERY, 1u8), (Kinds::RED_BAG, 2u8)] {
            if !wanted.contains(kind) {
                continue;
            }
            let key = (web_rid.to_owned(), bit);
            if seen.get(&key).is_some_and(|until| *until > now) {
                continue;
            }
            seen.insert(key, now + self.ttl);
            granted = granted | kind;
        }
        granted
    }
}

fn body_preview(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let compact: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(240)
        .collect();
    compact
}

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

#[derive(Clone, Copy)]
enum RequestProfile<'a> {
    /// 1:1 with original worker.jsc getLiveRoom.
    Feed { cookie: &'a str },
    /// 1:1 with original worker.jsc getLotteryInfo (a_bogus signed, with Cookie, no X-Secsdk-Csrf-Token).
    Lottery { cookie: &'a str, referer: &'a str },
    /// 1:1 with original worker.jsc getRedBagInfo (minimal headers, no Cookie, no a_bogus).
    RedBag { referer: &'a str },
}

fn scope_label(scope: Kinds) -> &'static str {
    match scope {
        Kinds::LOTTERY => "lottery",
        Kinds::RED_BAG => "redBag",
        Kinds::BOTH => "all",
        _ => "none",
    }
}

async fn read_http_body(
    client: &Client,
    endpoint: &str,
    profile: RequestProfile<'_>,
) -> Result<(Vec<u8>, u16), ()> {
    let target = match profile {
        RequestProfile::Lottery { .. } => abogus::sign_url(endpoint, USER_AGENT),
        RequestProfile::Feed { .. } | RequestProfile::RedBag { .. } => endpoint.to_owned(),
    };
    let mut request = client.get(&target).timeout(HTTP_TIMEOUT);
    match profile {
        RequestProfile::Feed { cookie } => {
            request = request
                .header("Accept", "application/json, text/plain, */*")
                .header(
                    "Accept-Language",
                    "zh-CN,zh;q=0.9,en-GB;q=0.8,en-US;q=0.7,en;q=0.6",
                )
                .header("Cache-Control", "no-cache")
                .header("Pragma", "no-cache")
                .header("Priority", "u=1, i")
                .header("Referer", browser::LIVE_HOME)
                .header(
                    "Sec-CH-UA",
                    "\"Chromium\";v=\"130\", \"Not:A - Brand\";v=\"24\"",
                )
                .header("Sec-CH-UA-Mobile", "?0")
                .header("Sec-CH-UA-Platform", "\"Windows\"")
                .header("Sec-Fetch-Dest", "empty")
                .header("Sec-Fetch-Mode", "cors")
                .header("Sec-Fetch-Site", "same-origin")
                .header("User-Agent", USER_AGENT);
            if !cookie.is_empty() {
                request = request.header("Cookie", cookie);
            }
        }
        RequestProfile::Lottery { cookie, referer } => {
            request = request
                .header("Accept", "application/json, text/plain, */*")
                .header(
                    "Accept-Language",
                    "zh-CN,zh;q=0.9,en-GB;q=0.8,en-US;q=0.7,en;q=0.6",
                )
                .header("Cache-Control", "no-cache")
                .header("Pragma", "no-cache")
                .header("Priority", "u=1, i")
                .header("Referer", referer)
                .header(
                    "Sec-CH-UA",
                    "\"Google Chrome\";v=\"143\", \"Chromium\";v=\"143\", \"Not A(Brand\";v=\"24\"",
                )
                .header("Sec-CH-UA-Mobile", "?0")
                .header("Sec-CH-UA-Platform", "\"Windows\"")
                .header("Sec-Fetch-Dest", "empty")
                .header("Sec-Fetch-Mode", "cors")
                .header("Sec-Fetch-Site", "same-origin")
                .header("User-Agent", USER_AGENT);
            if !cookie.is_empty() {
                request = request.header("Cookie", cookie);
            }
        }
        RequestProfile::RedBag { referer } => {
            request = request
                .header("Referer", referer)
                .header("User-Agent", USER_AGENT)
                .header("Content-Type", "application/json");
        }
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
        RequestProfile::Feed {
            cookie: cookie_header,
        },
    )
    .await
    else {
        diag_record("[collection] feed_request_error");
        return FeedOutcome::Retryable;
    };
    if status == StatusCode::TOO_MANY_REQUESTS.as_u16() {
        diag_record("[collection] feed_rate_limited status=429");
        return FeedOutcome::RateLimited;
    }
    if matches!(status, 401 | 403 | 301 | 302 | 303 | 307 | 308) {
        diag_record(format!("[collection] feed_unauthorized status={status}"));
        return FeedOutcome::Unauthorized;
    }
    if status != StatusCode::OK.as_u16() {
        diag_record(format!("[collection] feed_http_error status={status}"));
        return FeedOutcome::Retryable;
    }
    let (mut rooms, scanned, ok) = decode_feed_with_count(&body);
    if !ok {
        diag_record(format!(
            "[collection] feed_decode_failed bytes={}",
            body.len()
        ));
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
            "lottery",
            LOTTERY_DETAIL_PATH,
            format!(
                "?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_language=zh-CN&browser_platform=Win32&browser_name=Chrome&browser_version=143.0.0.0&room_id={}&query_from=1",
                entry.room_id
            ),
            RequestProfile::Lottery {
                cookie: cookie_header,
                referer: &referer,
            },
        ),
        (
            Kinds::RED_BAG,
            "redBag",
            RED_BAG_DETAIL_PATH,
            format!(
                "?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&cookie_enabled=true&screen_width=1680&screen_height=1050&browser_language=zh-CN&browser_platform=MacIntel&browser_name=Chrome&browser_version=142.0.0.0&room_id={}",
                entry.room_id
            ),
            RequestProfile::RedBag { referer: &referer },
        ),
    ];

    for (kind, kind_name, path, query, profile) in specs {
        if !wanted.contains(kind) {
            continue;
        }
        let Ok(base) = home.join(path) else {
            continue;
        };
        let endpoint = format!("{base}{query}");
        let Ok((body, status)) = read_http_body(client, &endpoint, profile).await else {
            diag_record(format!(
                "[collection] {kind_name}_request_error web_rid={web_rid} room_id={}",
                entry.room_id
            ));
            continue;
        };
        if status == StatusCode::TOO_MANY_REQUESTS.as_u16() {
            diag_record(format!(
                "[collection] {kind_name}_rate_limited web_rid={web_rid} room_id={} status=429",
                entry.room_id
            ));
            return (activities, status);
        }
        if matches!(status, 401 | 403) {
            diag_record(format!(
                "[collection] {kind_name}_denied web_rid={web_rid} room_id={} status={status}",
                entry.room_id
            ));
            // RedBag requests do not carry Cookie (matching original worker.jsc), so 401/403
            // must not invalidate a CK from the CookiePool.
            if kind == Kinds::LOTTERY {
                return (activities, status);
            }
            continue;
        }
        if status != StatusCode::OK.as_u16() {
            diag_record(format!(
                "[collection] {kind_name}_http_error web_rid={web_rid} room_id={} status={status}",
                entry.room_id
            ));
            continue;
        }
        let Ok(reply) = serde_json::from_slice::<ActivityReply<'_>>(&body) else {
            diag_record(format!(
                "[collection] {kind_name}_json_invalid web_rid={web_rid} room_id={} bytes={}",
                entry.room_id,
                body.len()
            ));
            continue;
        };
        if reply.status_code != 0 {
            diag_record(format!(
                "[collection] {kind_name}_status_code web_rid={web_rid} room_id={} status_code={} body={}",
                entry.room_id,
                reply.status_code,
                body_preview(&body)
            ));
            continue;
        }
        let Some(data) = reply.data else {
            diag_record(format!(
                "[collection] {kind_name}_missing_data web_rid={web_rid} room_id={}",
                entry.room_id
            ));
            continue;
        };
        let min_end = minimum_end();
        if kind == Kinds::LOTTERY {
            if let Some(lottery) = decode_lottery_data(data, web_rid, entry, None, min_end) {
                diag_record(format!(
                    "[collection] lottery_ok web_rid={web_rid} room_id={} lottery_id={} type={} end_time={}",
                    entry.room_id, lottery.id, lottery.kind, lottery.end_time
                ));
                activities.lotteries.push(lottery);
            } else {
                let reason = diagnose_lottery_drop(data, min_end);
                diag_record(format!(
                    "[collection] lottery_drop web_rid={web_rid} room_id={} reason={reason}",
                    entry.room_id
                ));
            }
        } else {
            let bags = decode_red_bags_data(data, web_rid, entry, None, min_end);
            if !bags.is_empty() {
                diag_record(format!(
                    "[collection] red_bag_ok web_rid={web_rid} room_id={} count={} first_copies={:?}",
                    entry.room_id,
                    bags.len(),
                    bags[0].copies_count
                ));
            }
            activities.red_bags.extend(bags);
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
    let recent = Arc::new(RecentRooms::new(ROOM_COOLDOWN));
    let worker_threads = threads.clamp(1, 5);
    let active_workers = Arc::new(AtomicUsize::new(worker_threads));
    let (worker_cancel, _) = watch::channel(false);
    let fatal_error: Mutex<Option<String>> = Mutex::new(None);
    on_cookie_count(pool.len());
    on_active_threads(worker_threads);
    diag_record(format!(
        "[collection] scan_start threads={worker_threads} cookies={} scope={}",
        pool.len(),
        scope_label(scope_for_round())
    ));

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
        let recent = Arc::clone(&recent);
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
                                let claimed = recent.claim(&item.web_rid, item.kinds);
                                if claimed.is_empty() {
                                    continue;
                                }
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
                                        claimed,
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
                        Err(reply) => {
                            diag_record(format!(
                                "[collection] check_rooms_fatal code={} msg={}",
                                reply.code, reply.message
                            ));
                            break Err(reply.message);
                        }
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
        Some(err) => {
            diag_record(format!("[collection] scan_exit err={err}"));
            Err(err)
        }
        None => {
            diag_record("[collection] scan_exit ok");
            Ok(())
        }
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
                            let raw_query = uri.query().unwrap_or("");
                            let params = query_map(&uri);
                            if headers.get("cookie").and_then(|v| v.to_str().ok())
                                != Some("sessionid=ok; csrf_session_id=csrf123; msToken=cktoken99")
                            {
                                return (StatusCode::UNAUTHORIZED, Json(json!({})));
                            }
                            if params.contains_key("a_bogus")
                                || params.contains_key("msToken")
                                || raw_query.matches("browser_language=").count() != 1
                                || headers.contains_key("x-secsdk-csrf-token")
                                || headers.get("sec-ch-ua").and_then(|v| v.to_str().ok())
                                    != Some("\"Chromium\";v=\"130\", \"Not:A - Brand\";v=\"24\"")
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
                                || headers.contains_key("x-secsdk-csrf-token")
                                || headers.get("cookie").and_then(|v| v.to_str().ok())
                                    != Some("sessionid=ok; csrf_session_id=csrf123; msToken=cktoken99")
                                || headers.get("sec-ch-ua").and_then(|v| v.to_str().ok())
                                    != Some("\"Google Chrome\";v=\"143\", \"Chromium\";v=\"143\", \"Not A(Brand\";v=\"24\"")
                                || !headers
                                    .get("user-agent")
                                    .and_then(|v| v.to_str().ok())
                                    .is_some_and(|ua| ua.contains("Chrome/143.0.0.0"))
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
                                || params.contains_key("msToken")
                                || params.get("room_id").map(String::as_str) != Some("999001")
                                || headers.contains_key("cookie")
                                || headers.contains_key("x-secsdk-csrf-token")
                                || headers.contains_key("sec-ch-ua")
                                || headers.get("content-type").and_then(|v| v.to_str().ok())
                                    != Some("application/json")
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
                                        "diamond_count": 1999,
                                        "business_type": 775,
                                        "biz_extra": "{\"tags\":{\"775\":\"616\"}}"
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
        let cookie = "sessionid=ok; csrf_session_id=csrf123; msToken=cktoken99";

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
        assert_eq!(activities.red_bags[0].start_time, Some(future_end - 180));
        assert_eq!(activities.red_bags[0].end_time, future_end);
        assert_eq!(activities.red_bags[0].copies_count, Some(616));
        assert_eq!(activities.red_bags[0].average_diamond, Some(3.0));
    }

    #[tokio::test]
    async fn red_bag_403_does_not_invalidate_cookie_while_lottery_403_does() {
        let app = Router::new()
            .route(
                "/webcast/luckybox/box/list/",
                get(|| async { (StatusCode::FORBIDDEN, Json(json!({}))) }),
            )
            .route(
                "/webcast/lottery/melon/lottery_info/",
                get(|| async { (StatusCode::FORBIDDEN, Json(json!({}))) }),
            );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = Client::new();
        let home = Url::parse(&format!("http://{addr}/")).unwrap();
        let entry = RoomEntry {
            room_id: "999001".into(),
            online_total: json!(50),
        };
        let (_, red_bag_denial) = read_room_details(
            &client,
            &home,
            "sessionid=ok",
            "777001",
            &entry,
            Kinds::RED_BAG,
        )
        .await;
        assert_eq!(red_bag_denial, 0);

        let (_, lottery_denial) = read_room_details(
            &client,
            &home,
            "sessionid=ok",
            "777001",
            &entry,
            Kinds::LOTTERY,
        )
        .await;
        assert_eq!(lottery_denial, 403);
    }

    #[test]
    fn recent_rooms_deduplicates_per_kind_within_cooldown() {
        let recent = RecentRooms::new(Duration::from_secs(30));
        assert_eq!(recent.claim("777001", Kinds::LOTTERY), Kinds::LOTTERY);
        assert_eq!(recent.claim("777001", Kinds::LOTTERY), Kinds::NONE);
        assert_eq!(recent.claim("777001", Kinds::BOTH), Kinds::RED_BAG);
        assert_eq!(recent.claim("777001", Kinds::BOTH), Kinds::NONE);
        assert_eq!(recent.claim("777002", Kinds::BOTH), Kinds::BOTH);
    }
}
