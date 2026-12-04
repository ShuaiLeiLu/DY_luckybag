use super::*;

const FEED: &str = "/webcast/feed/";
const ENTRY: &str = "/webcast/room/web/enter/";
const ACCOUNT: &str = "/webcast/user/me/";
const PROFILE: &str = "/aweme/v1/web/user/profile/self/";
const WALLET: &str = "/webcast/wallet/info/";
const BACKPACK: &str = "/webcast/props/mine/";
const BACKPACK_CONSUME: &str = "/webcast/props/consume/";
const MAX_COLLECTION_BODY: usize = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CollectionReply {
    Feed,
    Account,
    Profile,
    Entry,
    Lottery,
    RedBag,
    Wallet,
    Backpack,
    BackpackConsume,
}

impl CollectionReply {
    fn body_limit(self) -> usize {
        match self {
            Self::Wallet => 64 << 10,
            Self::Backpack => 1 << 20,
            Self::BackpackConsume => MAX_BODY,
            _ => MAX_COLLECTION_BODY,
        }
    }
}

pub(crate) fn account_status(kind: CollectionReply, body: &[u8]) -> Option<bool> {
    let value: Value = serde_json::from_slice(body).ok()?;
    account_status_from_value(kind, &value)
}

pub(crate) fn account_status_from_value(kind: CollectionReply, value: &Value) -> Option<bool> {
    let success = value["status_code"].as_f64() == Some(0.0);
    match kind {
        CollectionReply::Account => Some(
            success
                && value["data"]["is_anonymous"] == false
                && value["data"]["id_str"]
                    .as_str()
                    .and_then(|id| id.parse::<u64>().ok())
                    .is_some_and(|id| id > 0),
        ),
        CollectionReply::Profile
            if value.get("status_code").is_some() || value.get("user").is_some() =>
        {
            let user = &value["user"];
            Some(
                success
                    && !user.is_null()
                    && user != false
                    && user != ""
                    && user.as_f64() != Some(0.0),
            )
        }
        _ => None,
    }
}

pub(crate) struct CollectionResponse {
    pub(crate) kind: CollectionReply,
    #[allow(dead_code)]
    pub(crate) room: Option<String>,
    pub(crate) status: Option<u64>,
    pub(crate) started_micros: i64,
    document: u64,
    object: Option<String>,
}

impl CollectionResponse {
    pub(crate) fn started_ms(&self) -> i64 {
        self.started_micros / 1000
    }
}

struct Pending {
    frame: String,
    event: CollectionResponse,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::browser) enum CollectionMode {
    Activities,
    Backpack,
    Account,
}

pub(in crate::browser) struct CollectionWatch {
    page: String,
    destination: Url,
    pub(super) mode: CollectionMode,
    tx: mpsc::Sender<CollectionResponse>,
    started: i64,
    active: bool,
    document: u64,
}

impl CollectionWatch {
    pub(in crate::browser) fn new(
        page: &str,
        destination: Url,
        mode: CollectionMode,
        tx: mpsc::Sender<CollectionResponse>,
    ) -> Self {
        Self {
            page: page.into(),
            destination,
            mode,
            tx,
            started: now_millis(),
            active: false,
            document: 0,
        }
    }

    fn same_room(&self, target: &Url) -> bool {
        target.origin() == self.destination.origin()
            && target.username().is_empty()
            && target.password().is_none()
            && target.path().trim_end_matches('/') == self.destination.path().trim_end_matches('/')
    }

    fn classify(&self, init: &Value) -> Option<CollectionResponse> {
        let method = init["method"].as_str()?;
        if !init["redirectedFrom"].is_null()
            || !init["serviceWorker"].is_null()
            || !matches!(init["resourceType"].as_str(), Some("xhr" | "fetch"))
        {
            return None;
        }
        let paths: &[&str] = match (self.mode, method) {
            (CollectionMode::Activities, "GET") => &[FEED, ENTRY, DETAIL, RED_BAG_DETAIL],
            (CollectionMode::Backpack, "GET") if self.active => &[WALLET, BACKPACK],
            (CollectionMode::Backpack, "POST") if self.active => &[BACKPACK_CONSUME],
            (CollectionMode::Account, "GET") if self.active => &[ACCOUNT, PROFILE],
            _ => return None,
        };
        let raw = init["url"].as_str()?;
        let end = raw.find(['?', '#']).unwrap_or(raw.len());
        if !paths.iter().any(|path| raw[..end].ends_with(path)) {
            return None;
        }
        let url = Url::parse(raw).ok()?;
        if url.origin() != self.destination.origin()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        if self.mode != CollectionMode::Account
            && !init["headers"].as_array()?.iter().any(|header| {
                header["name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("referer"))
                    && header["value"]
                        .as_str()
                        .and_then(|value| Url::parse(value).ok())
                        .is_some_and(|referrer| self.same_room(&referrer))
            })
        {
            return None;
        }
        if !paths.contains(&url.path()) {
            return None;
        }
        let web_rid = self.destination.path().trim_matches('/');
        let (kind, room) = match url.path() {
            WALLET => (CollectionReply::Wallet, None),
            BACKPACK => (CollectionReply::Backpack, None),
            BACKPACK_CONSUME => (CollectionReply::BackpackConsume, None),
            FEED if web_rid.is_empty() => (CollectionReply::Feed, None),
            ACCOUNT => (CollectionReply::Account, None),
            PROFILE => (CollectionReply::Profile, None),
            ENTRY if !web_rid.is_empty() && field_matches(&url, "web_rid", web_rid) => {
                (CollectionReply::Entry, None)
            }
            path @ (DETAIL | RED_BAG_DETAIL) if !web_rid.is_empty() => {
                let mut ids = url.query_pairs().filter(|(key, _)| key == "room_id");
                let (_, room) = ids.next()?;
                if !(1..=20).contains(&room.len())
                    || !room.bytes().all(|byte| byte.is_ascii_digit())
                    || ids.next().is_some()
                {
                    return None;
                }
                let kind = if path == DETAIL {
                    CollectionReply::Lottery
                } else {
                    CollectionReply::RedBag
                };
                (kind, Some(room.into_owned()))
            }
            _ => return None,
        };
        Some(CollectionResponse {
            kind,
            room,
            status: None,
            started_micros: 0,
            document: self.document,
            object: None,
        })
    }
}

#[derive(Default)]
pub(super) struct CollectionNetwork {
    watches: HashMap<String, CollectionWatch>,
    pending: HashMap<String, Pending>,
}

impl CollectionNetwork {
    pub(super) fn watch(&mut self, frame: &str, watch: CollectionWatch) -> Option<()> {
        if self.watches.contains_key(frame) {
            return None;
        }
        self.watches.insert(frame.into(), watch);
        Some(())
    }

    pub(super) fn watching(&self, frame: &str) -> bool {
        self.watches.contains_key(frame)
    }

    fn observer(
        &self,
        frame: &str,
        handle: &mpsc::WeakSender<CollectionResponse>,
    ) -> Option<&CollectionWatch> {
        self.watches.get(frame).filter(|watch| {
            handle
                .upgrade()
                .is_some_and(|sender| sender.same_channel(&watch.tx))
        })
    }

    pub(super) fn active(
        &self,
        frame: &str,
        handle: &mpsc::WeakSender<CollectionResponse>,
    ) -> bool {
        self.observer(frame, handle)
            .is_some_and(|watch| watch.active)
    }

    pub(super) fn active_document(
        &self,
        frame: &str,
        handle: &mpsc::WeakSender<CollectionResponse>,
        document: u64,
    ) -> bool {
        self.observer(frame, handle)
            .is_some_and(|watch| watch.active && watch.document == document)
    }

    #[cfg(test)]
    pub(super) fn awaiting(
        &self,
        frame: &str,
        handle: &mpsc::WeakSender<CollectionResponse>,
    ) -> bool {
        self.observer(frame, handle).is_some()
            && self.pending.values().any(|pending| pending.frame == frame)
    }

    pub(super) fn unwatch(&mut self, frame: &str, handle: &mpsc::WeakSender<CollectionResponse>) {
        if self.observer(frame, handle).is_some() {
            self.forget(frame);
        }
    }

    pub(super) fn navigated(
        &mut self,
        frame: &str,
        url: &Value,
        successful: bool,
        new_document: bool,
    ) {
        if successful && let Some(watch) = self.watches.get_mut(frame) {
            if watch.mode == CollectionMode::Account {
                let same_site = url
                    .as_str()
                    .and_then(|url| Url::parse(url).ok())
                    .is_some_and(|url| {
                        url.origin() == watch.destination.origin()
                            && url.username().is_empty()
                            && url.password().is_none()
                    });
                if new_document || !same_site || !watch.active {
                    watch.document += 1;
                    watch.active = same_site;
                    self.pending.retain(|_, pending| pending.frame != frame);
                }
            } else if watch.active {
                let same_room = url
                    .as_str()
                    .and_then(|url| Url::parse(url).ok())
                    .is_some_and(|url| watch.same_room(&url));
                if new_document || !same_room {
                    self.forget(frame);
                }
            } else {
                watch.active = url
                    .as_str()
                    .and_then(|url| Url::parse(url).ok())
                    .is_some_and(|url| watch.same_room(&url));
            }
        }
    }

    pub(super) fn forget(&mut self, object: &str) {
        self.pending.remove(object);
        if self.watches.remove(object).is_some() {
            self.pending.retain(|_, pending| pending.frame != object);
        }
    }

    pub(super) fn created(&mut self, object: &str, kind: Option<&str>, init: &Value) {
        if self.watches.is_empty() {
            return;
        }
        if kind == Some("Request") {
            let Ok(frame) = guid(init, "frame") else {
                return;
            };
            let Some(event) = self
                .watches
                .get(frame)
                .and_then(|watch| watch.classify(init))
            else {
                return;
            };
            self.pending.insert(
                object.into(),
                Pending {
                    frame: frame.into(),
                    event,
                },
            );
        } else if kind == Some("Response") && init["fromServiceWorker"] == false {
            let Ok(request) = guid(init, "request") else {
                return;
            };
            let Some(pending) = self.pending.get_mut(request) else {
                return;
            };
            let Some(watch) = self.watches.get(&pending.frame) else {
                return;
            };
            let status = init["status"].as_u64();
            if watch.mode == CollectionMode::Backpack
                && status.is_none_or(|status| (300..400).contains(&status))
            {
                return;
            }
            if let Some(started) = init["timing"]["startTime"].as_f64()
                && started >= watch.started as f64
            {
                pending.event.status = status;
                pending.event.started_micros = (started * 1000.0) as i64;
                pending.event.object = Some(object.into());
            }
        }
    }

    pub(super) fn finished(&mut self, params: &Value, failed: bool) {
        if self.pending.is_empty() {
            return;
        }
        let Ok(request) = guid(params, "request") else {
            return;
        };
        let Some(pending) = self.pending.remove(request) else {
            return;
        };
        let Some(watch) = self.watches.get(&pending.frame) else {
            return;
        };
        let mut event = pending.event;
        let matched = if failed {
            watch.mode == CollectionMode::Activities || event.object.is_some()
        } else {
            event
                .object
                .as_deref()
                .is_some_and(|response| guid(params, "response").ok() == Some(response))
        };
        if !matched || !watch.active || guid(params, "page").ok() != Some(watch.page.as_str()) {
            return;
        }
        if failed {
            event.object = None;
            if watch.mode == CollectionMode::Activities {
                event.status = None;
            }
        }
        let _ = watch.tx.try_send(event);
    }
}

pub(crate) struct CollectionObservation {
    driver: Arc<Driver>,
    page: String,
    frame: String,
    mode: CollectionMode,
    handle: Option<mpsc::WeakSender<CollectionResponse>>,
    receiver: mpsc::Receiver<CollectionResponse>,
}

impl CollectionObservation {
    pub(in crate::browser) fn new(
        driver: Arc<Driver>,
        page: String,
        frame: String,
        mode: CollectionMode,
        handle: mpsc::WeakSender<CollectionResponse>,
        receiver: mpsc::Receiver<CollectionResponse>,
    ) -> Self {
        Self {
            driver,
            page,
            frame,
            mode,
            handle: Some(handle),
            receiver,
        }
    }

    pub(crate) async fn next(&mut self) -> Option<CollectionResponse> {
        self.receiver.recv().await
    }

    pub(crate) fn active(&self) -> bool {
        self.handle.as_ref().is_some_and(|handle| {
            self.driver
                .collection_active(&self.frame, self.mode, handle)
        })
    }

    pub(crate) fn is_current(&self, event: &CollectionResponse) -> bool {
        self.handle.as_ref().is_some_and(|handle| {
            self.driver
                .collection_document(&self.frame, self.mode, handle, event.document)
        })
    }

    pub(crate) async fn body(&self, event: &CollectionResponse) -> Option<Vec<u8>> {
        if !self.is_current(event) || event.status != Some(200) {
            return None;
        }
        let body = browser_response_body(
            &self.driver,
            event.object.as_deref()?,
            event.kind.body_limit(),
        )
        .await?;
        self.is_current(event).then_some(body)
    }

    pub(crate) async fn stop(mut self) {
        self.detach();
        self.driver
            .disable_finished_if_idle(&self.page, &self.frame)
            .await;
    }

    fn detach(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.driver
                .remove_collection_watch(&self.frame, self.mode, &handle);
        }
    }
}

impl Drop for CollectionObservation {
    fn drop(&mut self) {
        self.detach();
    }
}

#[cfg(test)]
#[test]
fn backpack_body_limits_are_specific_to_each_response() {
    assert_eq!(CollectionReply::Wallet.body_limit(), 64 * 1024);
    assert_eq!(CollectionReply::Backpack.body_limit(), 1024 * 1024);
    assert_eq!(CollectionReply::BackpackConsume.body_limit(), 128 * 1024);
}
