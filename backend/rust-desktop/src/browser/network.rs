use std::{collections::HashMap, sync::Arc};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::Url;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::driver::{CLOSE_TIMEOUT, Driver, guid, now_millis};

mod collection;
mod panel;
pub(super) use collection::{CollectionMode, CollectionWatch};
pub(crate) use collection::{
    CollectionObservation, CollectionReply, CollectionResponse, account_status,
    account_status_from_value,
};
pub(crate) use panel::{LotteryControl, LotteryDraw, LotteryPanel};

const DETAIL: &str = "/webcast/lottery/melon/lottery_info/";
const RED_BAG_DETAIL: &str = "/webcast/luckybox/box/list/";
const JOIN: &str = "/webcast/lottery/melon/update_user_condition/";
const DRAW: &str = "/webcast/lottery/melon/check_user_right/";
const MAX_BODY: usize = 128 * 1024;
const MAX_FORM: usize = 8192;
const VIDEO_PLAYBACK: &str = include_str!("media.js");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LotteryReply {
    Detail,
    Joined,
    Draw,
}

pub(crate) enum LotteryEvent {
    Response(LotteryResponse),
    LeftRoom,
}

pub(crate) struct LotteryResponse {
    pub(crate) kind: LotteryReply,
    pub(crate) started_ms: i64,
    pub(crate) revision: u64,
    response: Option<String>,
}

struct Request {
    frame: String,
    kind: LotteryReply,
    response: Option<ResponseRef>,
}

struct ResponseRef {
    id: String,
    started_ms: f64,
    readable: bool,
}

enum Activity {
    Lottery(String),
    RedBag { observed_at: i64, latest_start: f64 },
}

pub(super) struct Watch {
    page: String,
    destination: Url,
    room: String,
    activity: Activity,
    tx: mpsc::Sender<LotteryEvent>,
    in_room: bool,
    detail_revision: u64,
}

impl Watch {
    pub(super) fn new(
        page: &str,
        destination: Url,
        room: &str,
        lottery: Option<&str>,
        tx: mpsc::Sender<LotteryEvent>,
    ) -> Self {
        Self {
            page: page.into(),
            destination,
            room: room.into(),
            activity: lottery.map_or_else(
                || Activity::RedBag {
                    observed_at: now_millis(),
                    latest_start: 0.0,
                },
                |id| Activity::Lottery(id.into()),
            ),
            tx,
            in_room: false,
            detail_revision: 0,
        }
    }

    fn same_site(&self, url: &Url) -> bool {
        url.origin() == self.destination.origin()
            && url.username().is_empty()
            && url.password().is_none()
    }

    fn classify(&self, init: &Value) -> Option<LotteryReply> {
        if !init["redirectedFrom"].is_null()
            || !init["serviceWorker"].is_null()
            || !matches!(init["resourceType"].as_str(), Some("xhr" | "fetch"))
        {
            return None;
        }
        let raw_url = init["url"].as_str()?;
        let path_end = raw_url.find(['?', '#']).unwrap_or(raw_url.len());
        let path = &raw_url[..path_end];
        let Activity::Lottery(activity) = &self.activity else {
            if init["method"] != "GET" || !path.ends_with(RED_BAG_DETAIL) {
                return None;
            }
            let url = Url::parse(raw_url).ok()?;
            return (self.same_site(&url)
                && url.path() == RED_BAG_DETAIL
                && field_matches(&url, "room_id", &self.room))
            .then_some(LotteryReply::Detail);
        };
        if ![DETAIL, JOIN, DRAW]
            .iter()
            .any(|suffix| path.ends_with(suffix))
        {
            return None;
        }
        let url = Url::parse(raw_url).ok()?;
        if !self.same_site(&url) {
            return None;
        }
        match (url.path(), init["method"].as_str()?) {
            (DETAIL, "GET") if field_matches(&url, "room_id", &self.room) => {
                Some(LotteryReply::Detail)
            }
            (DRAW, "GET")
                if field_matches(&url, "room_id", &self.room)
                    && field_matches(&url, "lottery_id", activity) =>
            {
                Some(LotteryReply::Draw)
            }
            (JOIN, "POST") => {
                let encoded = init["postData"]
                    .as_str()
                    .filter(|form| form.len() <= MAX_FORM)?;
                let form = STANDARD.decode(encoded).ok()?;
                let mut fields = Url::parse("https://localhost/").ok()?;
                fields.set_query(Some(std::str::from_utf8(&form).ok()?));
                (field_matches(&fields, "lottery_id", activity)
                    && field_matches(&fields, "condition_type", "6"))
                .then_some(LotteryReply::Joined)
            }
            _ => None,
        }
    }
}

fn field_matches(url: &Url, field: &str, value: &str) -> bool {
    let mut matches = url.query_pairs().filter(|(key, _)| key == field);
    matches.next().is_some_and(|(_, found)| found == value) && matches.next().is_none()
}

#[derive(Default)]
pub(super) struct Network {
    watchers: HashMap<String, Watch>,
    requests: HashMap<String, Request>,
    collection: collection::CollectionNetwork,
    accounts: collection::CollectionNetwork,
}

impl Network {
    pub(super) fn watch(&mut self, frame: &str, watch: Watch) -> Option<()> {
        if self.watchers.contains_key(frame) || self.collection.watching(frame) {
            return None;
        }
        self.watchers.insert(frame.into(), watch);
        Some(())
    }

    pub(super) fn watch_collection(&mut self, frame: &str, watch: CollectionWatch) -> Option<()> {
        if self.watchers.contains_key(frame) && watch.mode != CollectionMode::Account {
            return None;
        }
        self.collection_mut(watch.mode).watch(frame, watch)
    }

    pub(super) fn watching(&self, frame: &str) -> bool {
        self.watchers.contains_key(frame)
            || self.collection.watching(frame)
            || self.accounts.watching(frame)
    }

    fn collection(&self, mode: CollectionMode) -> &collection::CollectionNetwork {
        match mode {
            CollectionMode::Account => &self.accounts,
            _ => &self.collection,
        }
    }

    fn collection_mut(&mut self, mode: CollectionMode) -> &mut collection::CollectionNetwork {
        match mode {
            CollectionMode::Account => &mut self.accounts,
            _ => &mut self.collection,
        }
    }

    pub(super) fn collection_active(
        &self,
        frame: &str,
        mode: CollectionMode,
        watch: &mpsc::WeakSender<CollectionResponse>,
    ) -> bool {
        self.collection(mode).active(frame, watch)
    }

    pub(super) fn collection_document(
        &self,
        frame: &str,
        mode: CollectionMode,
        watch: &mpsc::WeakSender<CollectionResponse>,
        document: u64,
    ) -> bool {
        self.collection(mode)
            .active_document(frame, watch, document)
    }

    #[cfg(test)]
    pub(super) fn collection_awaiting(
        &self,
        frame: &str,
        mode: CollectionMode,
        watch: &mpsc::WeakSender<CollectionResponse>,
    ) -> bool {
        self.collection(mode).awaiting(frame, watch)
    }

    pub(super) fn remove_collection(
        &mut self,
        frame: &str,
        mode: CollectionMode,
        watch: &mpsc::WeakSender<CollectionResponse>,
    ) {
        self.collection_mut(mode).unwatch(frame, watch);
    }

    pub(super) fn forget_collections(&mut self, object: &str) {
        self.collection.forget(object);
        self.accounts.forget(object);
    }

    pub(super) fn forget(&mut self, object: &str) {
        self.forget_collections(object);
        self.requests.remove(object);
        self.remove_activity(object);
    }

    pub(super) fn remove_activity(&mut self, frame: &str) {
        if self.watchers.remove(frame).is_some() {
            self.requests.retain(|_, request| request.frame != frame);
        }
    }

    pub(super) fn navigated(
        &mut self,
        frame: &str,
        url: &Value,
        successful: bool,
        new_document: bool,
    ) {
        self.collection
            .navigated(frame, url, successful, new_document);
        self.accounts
            .navigated(frame, url, successful, new_document);
        if let Some(watch) = self.watchers.get_mut(frame) {
            let red_bag = matches!(watch.activity, Activity::RedBag { .. });
            if red_bag && !successful {
                return;
            }
            let in_room = url
                .as_str()
                .and_then(|url| Url::parse(url).ok())
                .is_some_and(|url| {
                    watch.same_site(&url)
                        && url.path().strip_suffix('/').unwrap_or(url.path())
                            == watch.destination.path()
                });
            if watch.in_room && ((red_bag && new_document) || !in_room) {
                let _ = watch.tx.try_send(LotteryEvent::LeftRoom);
                self.remove_activity(frame);
                return;
            }
            watch.in_room = in_room;
        }
    }

    pub(super) fn in_room(&self, frame: &str) -> bool {
        self.watchers.get(frame).is_some_and(|watch| watch.in_room)
    }

    pub(super) fn current_detail(&self, frame: &str, revision: u64) -> bool {
        self.watchers.get(frame).is_some_and(|watch| {
            watch.in_room
                && watch.detail_revision == revision
                && (revision != 0 || matches!(watch.activity, Activity::Lottery(_)))
        })
    }

    pub(super) fn created(&mut self, id: &str, kind: Option<&str>, init: &Value) {
        self.collection.created(id, kind, init);
        self.accounts.created(id, kind, init);
        if self.watchers.is_empty() {
            return;
        }
        match kind {
            Some("Request") => {
                let Ok(frame) = guid(init, "frame") else {
                    return;
                };
                let Some(kind) = self
                    .watchers
                    .get(frame)
                    .and_then(|watch| watch.classify(init))
                else {
                    return;
                };
                self.requests.insert(
                    id.into(),
                    Request {
                        frame: frame.into(),
                        kind,
                        response: None,
                    },
                );
            }
            Some("Response") => {
                let Ok(request) = guid(init, "request") else {
                    return;
                };
                if let Some(request) = self.requests.get_mut(request)
                    && let Some(start) = init["timing"]["startTime"]
                        .as_f64()
                        .filter(|start| *start > 0.0 && start.is_finite())
                {
                    request.response = Some(ResponseRef {
                        id: id.into(),
                        started_ms: start,
                        readable: init["status"] == 200 && init["fromServiceWorker"] == false,
                    });
                }
            }
            _ => {}
        }
    }

    pub(super) fn finished(&mut self, params: &Value) {
        self.collection.finished(params, false);
        self.accounts.finished(params, false);
        let Ok(id) = guid(params, "request") else {
            return;
        };
        let Some(request) = self.requests.remove(id) else {
            return;
        };
        let Some(watch) = self.watchers.get_mut(&request.frame) else {
            return;
        };
        if !watch.in_room || guid(params, "page").ok() != Some(watch.page.as_str()) {
            return;
        }
        if let Activity::RedBag {
            observed_at,
            latest_start,
        } = &mut watch.activity
        {
            let Some(response) = request.response.filter(|response| {
                response.started_ms >= *observed_at as f64
                    && guid(params, "response").ok() == Some(response.id.as_str())
            }) else {
                return;
            };
            // Older completions remain evidence for the draw but cannot authorize a claim.
            let revision = if response.started_ms >= *latest_start {
                *latest_start = response.started_ms;
                watch.detail_revision += 1;
                watch.detail_revision
            } else {
                0
            };
            if watch
                .tx
                .try_send(LotteryEvent::Response(LotteryResponse {
                    kind: LotteryReply::Detail,
                    response: response.readable.then_some(response.id),
                    started_ms: response.started_ms as i64,
                    revision,
                }))
                .is_err()
            {
                self.forget(&request.frame);
            }
            return;
        }
        if request.kind == LotteryReply::Detail {
            watch.detail_revision += 1;
        }
        if let Some(response) = request.response
            && response.readable
            && guid(params, "response").ok() == Some(response.id.as_str())
        {
            let _ = watch.tx.try_send(LotteryEvent::Response(LotteryResponse {
                kind: request.kind,
                response: Some(response.id),
                started_ms: response.started_ms as i64,
                revision: watch.detail_revision,
            }));
        }
    }

    pub(super) fn failed(&mut self, params: &Value) {
        self.collection.finished(params, true);
        self.accounts.finished(params, true);
        if let Ok(request) = guid(params, "request") {
            self.requests.remove(request);
        }
    }
}

pub(crate) struct LotteryObservation {
    driver: Arc<Driver>,
    page: String,
    frame: String,
    receiver: mpsc::Receiver<LotteryEvent>,
    joined_panel: Option<String>,
}

impl LotteryObservation {
    pub(super) fn new(
        driver: Arc<Driver>,
        page: String,
        frame: String,
        receiver: mpsc::Receiver<LotteryEvent>,
    ) -> Self {
        Self {
            driver,
            page,
            frame,
            receiver,
            joined_panel: None,
        }
    }

    pub(crate) async fn next(&mut self) -> Option<LotteryEvent> {
        self.receiver.recv().await
    }

    pub(crate) fn try_next(&mut self) -> Option<LotteryEvent> {
        self.receiver.try_recv().ok()
    }

    pub(crate) fn in_room(&self) -> bool {
        self.driver.lottery_in_room(&self.frame)
    }

    pub(crate) async fn pause_video(&self, pause: bool) {
        if self.in_room() {
            let _ = self.driver.call(
                &self.frame,
                "evaluateExpression",
                json!({"expression":VIDEO_PLAYBACK,"isFunction":true,"arg":{"value":{"b":pause},"handles":[]}}),
                CLOSE_TIMEOUT,
            ).await;
        }
    }

    pub(crate) async fn body(&self, response: &LotteryResponse) -> Option<Vec<u8>> {
        if !self.in_room() {
            return None;
        }
        let body =
            browser_response_body(&self.driver, response.response.as_deref()?, MAX_BODY).await?;
        self.in_room().then_some(body)
    }

    pub(crate) async fn stop(mut self) {
        if let Some(panel) = self.joined_panel.take() {
            let _ = self
                .driver
                .call(&panel, "dispose", json!({}), CLOSE_TIMEOUT)
                .await;
        }
        self.driver.remove_lottery_watch(&self.frame);
        self.driver
            .disable_finished_if_idle(&self.page, &self.frame)
            .await;
    }
}

async fn browser_response_body(driver: &Driver, response: &str, limit: usize) -> Option<Vec<u8>> {
    let sizes = driver
        .call(response, "sizes", json!({}), CLOSE_TIMEOUT)
        .await
        .ok()?;
    let bytes = sizes["sizes"]["responseBodySize"].as_u64()?;
    if bytes > limit as u64 {
        return None;
    }
    let result = driver
        .call(response, "body", json!({}), CLOSE_TIMEOUT)
        .await
        .ok()?;
    let encoded = result["binary"]
        .as_str()
        .filter(|data| data.len() <= 4 * limit.div_ceil(3))?;
    let body = STANDARD.decode(encoded).ok()?;
    (!body.is_empty() && body.len() <= limit).then_some(body)
}

impl Drop for LotteryObservation {
    fn drop(&mut self) {
        self.driver.remove_lottery_watch(&self.frame);
    }
}

#[cfg(test)]
mod tests;
