use std::{
    collections::VecDeque,
    ops::Deref,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{StreamExt, future::join_all, stream::FuturesUnordered};
use reqwest::Url;
use tokio::{
    sync::{Notify, mpsc, watch},
    task::JoinHandle,
    time::{Instant, sleep_until, timeout_at},
};

use crate::{
    Workspace,
    browser::{
        CollectionObservation, CollectionReply, CollectionResponse, TaskPage, account_status,
    },
};

use super::{
    cookies::{account_endpoint, account_headers},
    details::{
        Activities, ActivityReply, RoomEntry, decode_lottery, decode_lottery_data, decode_red_bags,
        decode_red_bags_data, decode_room_entry, valid_room_id,
    },
    feed::{Kinds, RoomWork, Rooms, decode_feed},
};

const RATE_LIMITED: &str = "平台限制了采集请求，已停止采集。";
const ACCESS_DENIED: &str = "平台拒绝了当前窗口的访问，已停止采集。";
pub(super) const LOGIN_REQUIRED: &str = "请先在所选账号窗口登录抖音。";
const VERIFICATION: &str = "直播间出现滑块验证，请检查账号窗口。";
pub(super) const DISCOVERY_RETRY: &str = "直播活动首页暂时不可用";
const ROOM_WINDOW: Duration = Duration::from_secs(20);
const FEED_WINDOW: Duration = Duration::from_secs(5);
const DETAIL_QUERY: &str = "aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&browser_language=zh-CN&enter_from=web_live";
const LOTTERY_DETAIL: &str = "/webcast/lottery/melon/lottery_info/";
const RED_BAG_DETAIL: &str = "/webcast/luckybox/box/list/";
const FALLBACK_FEED: &str = concat!(
    "/webcast/feed/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&browser_language=zh-CN",
    "&enter_from=page_refresh&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_platform=Win32&browser_name=Chrome&browser_version=114.0.0.0",
    "&channel=channel_pc_web&request_tag_from=web&need_map=1&liveid=1&is_draw=1&inner_from_drawer=0",
    "&custom_count=8&action=load_more&action_type=loadmore&enter_source=web_homepage_hot_web_live_card&source_key=web_homepage_hot_web_live_card",
);

pub(super) struct Page(Option<TaskPage>);

impl Page {
    pub(super) fn new(page: TaskPage) -> Self {
        Self(Some(page))
    }

    pub(super) async fn close(mut self) {
        if let Some(page) = self.0.take() {
            page.close().await;
        }
    }
}

impl Deref for Page {
    type Target = TaskPage;

    fn deref(&self) -> &Self::Target {
        self.0.as_ref().unwrap()
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Some(page) = self.0.take() {
            tokio::spawn(page.close());
        }
    }
}

fn minimum_end() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
        + 60
}

fn failure(status: Option<u64>) -> Option<&'static str> {
    match status {
        Some(429) => Some(RATE_LIMITED),
        Some(401 | 403) => Some(ACCESS_DENIED),
        _ => None,
    }
}

pub(super) fn is_platform_denial(reason: &str) -> bool {
    matches!(reason, RATE_LIMITED | ACCESS_DENIED | VERIFICATION)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccountState {
    Unknown,
    Online,
    Offline,
    Denied(&'static str),
}

pub(super) struct CollectionAccount {
    pub(super) state: watch::Receiver<AccountState>,
    updates: Arc<Mutex<AccountUpdates>>,
    observer: JoinHandle<()>,
}

struct AccountUpdates {
    last_at: i64,
    state: watch::Sender<AccountState>,
    reconnected: Arc<Notify>,
}

impl AccountUpdates {
    fn record(&mut self, next: AccountState, at: i64) {
        let previous = *self.state.borrow();
        if at <= self.last_at || matches!(previous, AccountState::Denied(_)) {
            return;
        }
        self.last_at = at;
        if previous != next {
            self.state.send_replace(next);
            if matches!(next, AccountState::Denied(_))
                || (previous == AccountState::Offline && next == AccountState::Online)
            {
                self.reconnected.notify_one();
            }
        }
    }
}

impl CollectionAccount {
    pub(super) async fn observe(
        page: &TaskPage,
        home: &Url,
        reconnected: Arc<Notify>,
    ) -> Option<Self> {
        let mut observation = page.observe_account(home.clone()).await?;
        let (sender, state) = watch::channel(AccountState::Unknown);
        let updates = Arc::new(Mutex::new(AccountUpdates {
            last_at: 0,
            state: sender,
            reconnected,
        }));
        let seen = updates.clone();
        let observer = tokio::spawn(async move {
            while let Some(event) = observation.next().await {
                if !observation.is_current(&event) {
                    continue;
                }
                if let Some(reason) = failure(event.status) {
                    seen.lock()
                        .unwrap()
                        .record(AccountState::Denied(reason), event.started_micros);
                    continue;
                }
                let Some(signed_in) = observation
                    .body(&event)
                    .await
                    .and_then(|body| account_status(event.kind, &body))
                    .filter(|signed_in| *signed_in || event.kind == CollectionReply::Profile)
                else {
                    continue;
                };
                if !observation.is_current(&event) {
                    continue;
                }
                let next = if signed_in {
                    AccountState::Online
                } else {
                    AccountState::Offline
                };
                seen.lock().unwrap().record(next, event.started_micros);
            }
            observation.stop().await;
        });
        Some(Self {
            state,
            updates,
            observer,
        })
    }

    pub(super) async fn confirm(&self, page: &TaskPage, home: &Url) -> Result<(), &'static str> {
        let status = page
            .load_background(home, Duration::from_secs(8))
            .await
            .map_err(|_| DISCOVERY_RETRY)?;
        if let Some(reason) = failure(status) {
            return Err(reason);
        }
        if status.is_some_and(|status| status >= 400) || !page.collection_is_home(home) {
            return Err(LOGIN_REQUIRED);
        }
        let cookie = page
            .collection_cookie_header(home)
            .await
            .map_err(|_| "读取账号窗口 Cookie 失败。")?
            .ok_or(LOGIN_REQUIRED)?;
        let endpoint = account_endpoint(home).ok_or(LOGIN_REQUIRED)?;
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as i64;
        let response = page
            .collection_request(
                &endpoint,
                &account_headers(home.as_str(), &cookie),
                64 << 10,
            )
            .await
            .ok_or(LOGIN_REQUIRED)?;
        if response.status == 429 {
            return Err(RATE_LIMITED);
        }
        if !response
            .body
            .is_some_and(|body| account_status(CollectionReply::Account, &body) == Some(true))
        {
            return Err(LOGIN_REQUIRED);
        }
        if !page.collection_is_home(home) {
            return Err("采集窗口已离开直播首页。");
        }
        self.updates
            .lock()
            .unwrap()
            .record(AccountState::Online, at);
        match *self.state.borrow() {
            AccountState::Online => Ok(()),
            AccountState::Denied(reason) => Err(reason),
            _ => Err("所选账号窗口的登录状态已变更。"),
        }
    }
}

impl Drop for CollectionAccount {
    fn drop(&mut self) {
        self.observer.abort();
    }
}

async fn request_fallback_feed(page: &TaskPage, home: &Url) -> Result<Rooms, &'static str> {
    let Ok(endpoint) = home.join(FALLBACK_FEED) else {
        return Ok(Rooms::default());
    };
    let Some(response) = page.collection_request(&endpoint, &[], 2 << 20).await else {
        return Ok(Rooms::default());
    };
    if let Some(reason) = failure(Some(response.status)) {
        return Err(reason);
    }
    let mut rooms = response
        .body
        .as_deref()
        .map_or_else(Rooms::default, |body| decode_feed(body).0);
    rooms.retain_verified_entries();
    Ok(rooms)
}

pub(super) async fn discover(
    page: &TaskPage,
    home: &Url,
    account: &mut watch::Receiver<AccountState>,
) -> Result<Rooms, &'static str> {
    match *account.borrow() {
        AccountState::Offline => return Err(LOGIN_REQUIRED),
        AccountState::Denied(reason) => return Err(reason),
        _ => (),
    }
    let mut watch = page
        .observe_collection(home.clone())
        .await
        .ok_or(DISCOVERY_RETRY)?;
    let result = async {
        let status = page
            .load_background(home, Duration::from_secs(8))
            .await
            .map_err(|_| DISCOVERY_RETRY)?;
        if let Some(reason) = failure(status) {
            return Err(reason);
        }
        if status.is_some_and(|status| status >= 400) {
            return Err(DISCOVERY_RETRY);
        }
        let started = Instant::now();
        let end = started + Duration::from_secs(30);
        let fallback_at = started + FEED_WINDOW;
        let mut check_visible = fallback_at;
        let mut candidates = Rooms::default();
        let mut links = Vec::new();
        let mut feed_end = None;
        let mut feed_failed = false;
        let mut fallback_started = false;
        let mut fallback_pending = false;
        let request = request_fallback_feed(page, home);
        tokio::pin!(request);
        while watch.active() && Instant::now() < end {
            let signed_in = match *account.borrow_and_update() {
                AccountState::Unknown => false,
                AccountState::Online => true,
                AccountState::Offline => return Err(LOGIN_REQUIRED),
                AccountState::Denied(reason) => return Err(reason),
            };
            if page.collection_requires_verification().await {
                return Err(VERIFICATION);
            }
            let poll_until = if let Some(feed_end) = feed_end {
                if Instant::now() >= feed_end && signed_in {
                    return Ok(if page.collection_is_home(home) { candidates } else { Rooms::default() });
                }
                if Instant::now() >= feed_end {
                    end
                } else {
                    feed_end
                }
            } else {
                check_visible.min(end)
            };
            let outcome = tokio::select! {
                biased;
                change = account.changed() => {
                    if change.is_err() && !matches!(*account.borrow(), AccountState::Denied(_)) {
                        return Err(DISCOVERY_RETRY);
                    }
                    continue;
                }
                _ = sleep_until(fallback_at), if signed_in && !fallback_started && !feed_failed && feed_end.is_none() => {
                    fallback_started = true;
                    fallback_pending = page.collection_is_home(home);
                    continue;
                }
                result = &mut request, if fallback_pending => {
                    fallback_pending = false;
                    let rooms = result?;
                    if feed_end.is_none() && !feed_failed && page.collection_is_home(home) && !rooms.is_empty() {
                        candidates.merge(rooms);
                        feed_end = Some((Instant::now() + FEED_WINDOW).min(end));
                    }
                    continue;
                }
                result = timeout_at(poll_until, watch.next()) => result,
            };
            match outcome {
                Ok(Some(event)) => {
                    if !watch.is_current(&event) {
                        continue;
                    }
                    if let Some(reason) = failure(event.status) {
                        return Err(reason);
                    }
                    if event.kind == CollectionReply::Feed {
                        if let Some(body) = watch.body(&event).await {
                            let (rooms, marked) = decode_feed(&body);
                            candidates.merge(rooms);
                            if marked {
                                feed_end.get_or_insert(
                                    (Instant::now() + FEED_WINDOW).min(end),
                                );
                            }
                        } else if event.status.is_none_or(|status| status >= 500) {
                            feed_failed = true;
                        }
                    }
                }
                Ok(None) => break,
                Err(_) if feed_end.is_none() => {
                    if !page.collection_is_home(home) {
                        return Ok(Rooms::default());
                    }
                    if links.is_empty() {
                        links = page.visible_collection_links().await;
                    }
                    if feed_failed && signed_in {
                        return if links.is_empty() {
                            Err(DISCOVERY_RETRY)
                        } else {
                            Ok(Rooms::from_visible_links(links))
                        };
                    }
                    check_visible = Instant::now() + Duration::from_secs(1);
                }
                Err(_) => {}
            }
        }
        if !watch.active() {
            return Err(DISCOVERY_RETRY);
        }
        if !page.collection_is_home(home) {
            return Ok(Rooms::default());
        }
        match *account.borrow() {
            AccountState::Online => (),
            AccountState::Denied(reason) => return Err(reason),
            _ => return Err(LOGIN_REQUIRED),
        }
        if feed_end.is_some() {
            return Ok(candidates);
        }
        Ok(Rooms::from_visible_links(links))
    }
    .await;
    watch.stop().await;
    result
}

async fn collect_room(
    page: &TaskPage,
    home: &Url,
    mut work: RoomWork,
    send: &mpsc::Sender<(Activities, bool)>,
) -> (Activities, Option<&'static str>) {
    let mut activities = Activities::default();
    if let Some(entry) = work.feed_entry.as_ref().filter(|entry| {
        valid_room_id(&work.web_rid)
            && valid_room_id(&entry.room_id)
            && !entry.room_id.trim_matches('0').is_empty()
    }) {
        let mut endpoint = home.clone();
        endpoint.set_query(Some(DETAIL_QUERY));
        endpoint
            .query_pairs_mut()
            .append_pair("room_id", &entry.room_id);
        let mut remaining = Kinds::NONE;
        for (kind, path) in [
            (Kinds::LOTTERY, LOTTERY_DETAIL),
            (Kinds::RED_BAG, RED_BAG_DETAIL),
        ] {
            if !work.kinds.contains(kind) {
                continue;
            }
            endpoint.set_path(path);
            if let Some(reply) = page.collection_request(&endpoint, &[], 2 << 20).await {
                if let Some(reason) = failure(Some(reply.status)) {
                    return (activities, Some(reason));
                }
                if matches!(reply.status, 301 | 302 | 303 | 307 | 308)
                    || (reply.status == 200 && reply.html)
                {
                    return (activities, Some(ACCESS_DENIED));
                }
                if let Some(body) = reply.body.as_deref()
                    && let Ok(reply) = serde_json::from_slice::<ActivityReply>(body)
                {
                    if reply.status_code != 0 {
                        continue;
                    }
                    if let Some(data) = reply.data {
                        if kind == Kinds::LOTTERY {
                            activities.lotteries.extend(decode_lottery_data(
                                data,
                                &work.web_rid,
                                entry,
                                None,
                                minimum_end(),
                            ));
                        } else {
                            activities.red_bags = decode_red_bags_data(
                                data,
                                &work.web_rid,
                                entry,
                                None,
                                minimum_end(),
                            );
                        }
                        if missing(kind, &activities).is_empty() {
                            continue;
                        }
                    }
                }
            }
            remaining = remaining | kind;
        }
        work.kinds = remaining;
    }
    if work.kinds.is_empty() {
        return (activities, None);
    }
    if !activities.is_empty()
        && (!page.is_available() || send.send((activities, false)).await.is_err())
    {
        return (Activities::default(), None);
    }
    match room(page, home, work).await {
        Ok(observed) => (observed, None),
        Err(reason) => (Activities::default(), Some(reason)),
    }
}

pub(super) async fn room(
    page: &TaskPage,
    home: &Url,
    work: RoomWork,
) -> Result<Activities, &'static str> {
    let mut destination = home.clone();
    destination.set_path(&work.web_rid);
    let Some(mut watch) = page.observe_collection(destination.clone()).await else {
        return Ok(Activities::default());
    };
    let result = async {
        let status = page
            .load_background(&destination, Duration::from_secs(15))
            .await;
        match status {
            Ok(status) if failure(status).is_some() => return Err(failure(status).unwrap()),
            Ok(status) if status.is_none_or(|status| status < 400) => {}
            _ => return Ok(Activities::default()),
        }
        let end = Instant::now() + ROOM_WINDOW;
        let reveal_end = Instant::now() + Duration::from_secs(12);
        let feed_ready = Instant::now() + Duration::from_secs(2);
        let mut entry = None;
        let mut entry_seen = false;
        let mut next_reveal = Instant::now() + Duration::from_secs(1);
        let mut opened = Vec::with_capacity(2);
        let mut pending = VecDeque::new();
        let mut activities = Activities::default();
        while watch.active() && Instant::now() < end {
            let room = entry.as_ref().or_else(|| {
                (!entry_seen && Instant::now() >= feed_ready)
                    .then_some(work.feed_entry.as_ref())
                    .flatten()
            });
            if let Some(room) = room {
                while let Some(event) = pending.pop_front() {
                    if matches_room(&event, room) {
                        decode_room_event(&watch, &event, &work, room, &mut activities).await;
                    }
                }
            }
            let wanted = missing(work.kinds, &activities);
            if wanted.is_empty() {
                break;
            }
            let now = Instant::now();
            if now >= reveal_end && !watch.awaiting() {
                break;
            }
            if now >= next_reveal && now < reveal_end {
                if page.collection_requires_verification().await {
                    return Err(VERIFICATION);
                }
                for (kind, selector) in [
                    (Kinds::LOTTERY, CollectionReply::Lottery),
                    (Kinds::RED_BAG, CollectionReply::RedBag),
                ] {
                    if wanted.contains(kind)
                        && !opened.contains(&selector)
                        && !(entry.is_none()
                            && now < feed_ready
                            && work.feed_entry.as_ref().is_some_and(|entry| {
                                pending.iter().any(|event| {
                                    event.kind == selector && matches_room(event, entry)
                                })
                            }))
                        && page
                            .reveal_collection_info(
                                &watch,
                                selector,
                                reveal_end.saturating_duration_since(Instant::now()),
                            )
                            .await
                    {
                        opened.push(selector);
                    }
                }
                next_reveal = Instant::now() + Duration::from_secs(1);
            }
            let next = if Instant::now() < reveal_end {
                next_reveal.min(reveal_end)
            } else {
                end
            };
            let next = if !entry_seen && Instant::now() < feed_ready {
                next.min(feed_ready)
            } else {
                next
            };
            match timeout_at(next, watch.next()).await {
                Ok(Some(event)) => {
                    if let Some(reason) = failure(event.status) {
                        return Err(reason);
                    }
                    match event.kind {
                        CollectionReply::Entry
                            if !event.status.is_some_and(|status| status >= 500) =>
                        {
                            entry_seen = true;
                            entry = watch
                                .body(&event)
                                .await
                                .and_then(|body| decode_room_entry(&body));
                        }
                        CollectionReply::Lottery | CollectionReply::RedBag
                            if pending.len() < 16 =>
                        {
                            pending.push_back(event)
                        }
                        _ => {}
                    }
                }
                Ok(None) => break,
                Err(_) => {}
            }
        }
        if watch.active() {
            Ok(activities)
        } else {
            Ok(Activities::default())
        }
    }
    .await;
    watch.stop().await;
    result
}

fn matches_room(event: &CollectionResponse, room: &RoomEntry) -> bool {
    event.room.as_deref() == Some(room.room_id.as_str())
}

fn missing(requested: Kinds, activities: &Activities) -> Kinds {
    match (
        activities.lotteries.is_empty(),
        activities.red_bags.is_empty(),
    ) {
        (true, true) => requested,
        (true, false) => requested & Kinds::LOTTERY,
        (false, true) => requested & Kinds::RED_BAG,
        (false, false) => Kinds::NONE,
    }
}

async fn decode_room_event(
    watch: &CollectionObservation,
    event: &CollectionResponse,
    work: &RoomWork,
    room: &RoomEntry,
    activities: &mut Activities,
) {
    let feed_entry = work.feed_entry.as_ref();
    match event.kind {
        CollectionReply::Lottery
            if work.kinds.contains(Kinds::LOTTERY) && activities.lotteries.is_empty() =>
        {
            if let Some(body) = watch.body(event).await
                && let Some(item) =
                    decode_lottery(&body, &work.web_rid, room, feed_entry, minimum_end())
            {
                activities.lotteries.push(item);
            }
        }
        CollectionReply::RedBag
            if work.kinds.contains(Kinds::RED_BAG) && activities.red_bags.is_empty() =>
        {
            if let Some(body) = watch.body(event).await {
                activities.red_bags =
                    decode_red_bags(&body, &work.web_rid, room, feed_entry, minimum_end());
            }
        }
        _ => {}
    }
}

pub(super) async fn collect(
    workspace: &Workspace,
    generation: u64,
    sources: (&Url, &[&TaskPage]),
    work: Vec<RoomWork>,
    threads: usize,
    cancelled: &mut watch::Receiver<bool>,
    mut submit: impl FnMut(Activities, bool),
) -> Result<(), &'static str> {
    let (home, listings) = sources;
    let count = threads.min(work.len());
    let pending = Mutex::new(work.into_iter());
    let mut pages = Vec::with_capacity(count);
    for listing in listings.iter().cycle().take(count) {
        if *cancelled.borrow() || workspace.session_generation().ok() != Some(generation) {
            break;
        }
        if let Some(page) = listing.new_sibling().await {
            pages.push(Page::new(page));
        }
    }
    let error = {
        let mut workers = FuturesUnordered::new();
        let (send, mut receive) = mpsc::channel(threads.max(1));
        for page in &pages {
            let pending = &pending;
            let send = send.clone();
            workers.push(async move {
                let unavailable = page.unavailable();
                tokio::pin!(unavailable);
                while page.is_available() && workspace.session_generation().ok() == Some(generation)
                {
                    let work = pending.lock().unwrap().next();
                    let Some(work) = work else {
                        return Ok(());
                    };
                    let (activities, error) = tokio::select! {
                        biased;
                        result = collect_room(page, home, work, &send) => result,
                        () = &mut unavailable => return Ok(()),
                    };
                    if !page.is_available() {
                        return Ok(());
                    }
                    if (error.is_none() || !activities.is_empty())
                        && send.send((activities, true)).await.is_err()
                    {
                        return Ok(());
                    }
                    if let Some(reason) = error {
                        return Err(reason);
                    }
                }
                Ok(())
            });
        }
        drop(send);
        let mut error = None;
        while !workers.is_empty() {
            tokio::select! {
                biased;
                _ = cancelled.wait_for(|stop| *stop) => break,
                ready = receive.recv() => {
                    if let Some((activities, completed)) = ready {
                        submit(activities, completed);
                    } else {
                        break;
                    }
                }
                result = workers.next() => {
                    if let Some(Err(reason)) = result {
                        error = Some(reason);
                        break;
                    }
                }
            }
        }
        if !*cancelled.borrow() {
            while let Ok((activities, completed)) = receive.try_recv() {
                submit(activities, completed);
            }
        }
        error
    };
    join_all(pages.into_iter().map(Page::close)).await;
    error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod detail_tests;

#[cfg(test)]
mod feed_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_platform_denials_differ_from_a_locally_signed_out_profile() {
        for status in [401, 403, 429] {
            assert!(is_platform_denial(failure(Some(status)).unwrap()));
        }
        assert!(is_platform_denial(VERIFICATION));
        assert!(!is_platform_denial(LOGIN_REQUIRED));
        assert!(failure(Some(500)).is_none());
    }

    #[test]
    fn older_account_confirmation_cannot_replace_a_newer_logout_or_denial() {
        let (sender, receiver) = watch::channel(AccountState::Unknown);
        let mut updates = AccountUpdates {
            last_at: 0,
            state: sender,
            reconnected: Arc::new(Notify::new()),
        };
        updates.record(AccountState::Online, 1);
        updates.record(AccountState::Offline, 4);
        updates.record(AccountState::Online, 3);
        assert_eq!(*receiver.borrow(), AccountState::Offline);
        updates.record(AccountState::Online, 5);
        assert_eq!(*receiver.borrow(), AccountState::Online);
        updates.record(AccountState::Denied(RATE_LIMITED), 6);
        updates.record(AccountState::Online, 7);
        assert_eq!(*receiver.borrow(), AccountState::Denied(RATE_LIMITED));
    }
}
