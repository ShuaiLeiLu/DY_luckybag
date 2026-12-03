use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

const VISIBLE_LINKS: &str = r#"() => {
    const rooms = new Set();
    for (const link of document.querySelectorAll('a[href]')) {
        if (!link.getClientRects().length) continue;
        try {
            const url = new URL(link.getAttribute('href'), document.baseURI);
            if (url.origin === location.origin && /^\/[0-9]{1,20}\/?$/.test(url.pathname)) {
                rooms.add(url.pathname.split('/')[1]);
            }
        } catch {}
    }
    return JSON.stringify([...rooms]);
}"#;
const VERIFY: &str = r#"() => !!document.querySelector('iframe[src^="https://rmc.bytedance.com/verifycenter/captcha/v2"]')"#;

pub(crate) struct CollectionHttpResponse {
    pub(crate) status: u64,
    pub(crate) body: Option<Vec<u8>>,
    pub(crate) html: bool,
}

impl Pool {
    pub(crate) async fn running_collection_targets(
        &self,
        workspace: &Workspace,
        generation: u64,
    ) -> Vec<AccountTarget> {
        let mut slots: Vec<_> = {
            let profiles = self.profiles.lock().unwrap();
            let Some(owner) = profiles.arrangement.owner_for(generation) else {
                return Vec::new();
            };
            profiles
                .slots
                .iter()
                .filter(|((user, _), _)| *user == owner)
                .map(|((_, profile), slot)| (profile.clone(), Arc::clone(slot)))
                .collect()
        };
        slots.sort_by_cached_key(|(profile, _)| match profile {
            Profile::Local(id) => id.clone(),
            Profile::BitBrowser(id) => format!("bitbrowser:{id}"),
        });
        let targets =
            futures_util::future::join_all(slots.into_iter().map(|(profile, slot)| async move {
                let opened = slot.lock().await;
                opened
                    .as_ref()
                    .filter(|browser| {
                        browser.generation == generation
                            && browser.driver.contains(&browser.context)
                    })
                    .map(|browser| AccountTarget {
                        profile,
                        window: browser.window,
                    })
            }))
            .await;
        if self.active(workspace, generation) {
            targets.into_iter().flatten().collect()
        } else {
            Vec::new()
        }
    }
}

impl TaskPage {
    pub(crate) fn collection_is_home(&self, home: &Url) -> bool {
        self.is_available()
            && self
                .driver
                .string(&self.id)
                .and_then(|frame| self.driver.string(&frame))
                .and_then(|url| Url::parse(&url).ok())
                .as_ref()
                == Some(home)
    }

    pub(crate) async fn collection_request(
        &self,
        endpoint: &Url,
        headers: &[(&str, &str)],
        body_limit: usize,
    ) -> Option<CollectionHttpResponse> {
        context_request(&self.driver, &self.context, endpoint, headers, body_limit).await
    }
}

pub(super) async fn context_request(
    driver: &Arc<Driver>,
    context: &str,
    endpoint: &Url,
    headers: &[(&str, &str)],
    body_limit: usize,
) -> Option<CollectionHttpResponse> {
    let request = driver.string(context)?;
    let headers: Vec<_> = headers
        .iter()
        .map(|(name, value)| json!({"name":name,"value":value}))
        .collect();
    let params = json!({
        "url":endpoint.as_str(), "method":"GET", "headers":headers,
        "maxRedirects":0, "timeout":6000,
    });
    let driver = driver.clone();
    // A stopped collector can drop its wait while the driver releases the response.
    tokio::spawn(async move {
        let result = driver
            .call(&request, "fetch", params, Duration::from_secs(7))
            .await
            .ok()?;
        let response = &result["response"];
        let fetch_uid = response["fetchUid"].as_str()?;
        let key = json!({"fetchUid":fetch_uid});
        let status = response["status"].as_u64();
        let html = response["headers"].as_array().is_some_and(|headers| {
            headers.iter().any(|header| {
                header["name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("content-type"))
                    && header["value"]
                        .as_str()
                        .and_then(|value| value.get(..9))
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("text/html"))
            })
        });
        let body = if status == Some(200) {
            driver
                .call(
                    &request,
                    "fetchResponseBody",
                    key.clone(),
                    Duration::from_secs(2),
                )
                .await
                .ok()
        } else {
            None
        };
        let _ = driver
            .call(&request, "disposeAPIResponse", key, CLOSE_TIMEOUT)
            .await;
        let payload = body
            .as_ref()
            .and_then(|value| value["binary"].as_str())
            .filter(|text| text.len() <= body_limit.div_ceil(3) * 4)
            .and_then(|text| STANDARD.decode(text).ok())
            .filter(|bytes| bytes.len() <= body_limit);
        Some(CollectionHttpResponse {
            status: status?,
            body: payload,
            html,
        })
    })
    .await
    .ok()?
}

impl TaskPage {
    pub(crate) async fn observe_collection(
        &self,
        destination: Url,
    ) -> Option<CollectionObservation> {
        self.driver.observe_collection(&self.id, destination).await
    }

    pub(crate) async fn load_background(
        &self,
        destination: &Url,
        limit: Duration,
    ) -> Result<Option<u64>, Reply> {
        navigation_status(
            &self.driver,
            &self.id,
            destination.as_str(),
            limit,
            "commit",
        )
        .await
    }

    async fn inspect_collection(&self, expression: &str) -> Option<Value> {
        let frame = self.driver.string(&self.id)?;
        let result = self.driver.call(
            &frame, "evaluateExpression",
            json!({"expression":expression,"isFunction":true,"arg":{"value":{"v":"undefined"},"handles":[]}}),
            Duration::from_secs(1),
        ).await.ok()?;
        Some(result["value"].clone())
    }

    pub(crate) async fn visible_collection_links(&self) -> Vec<String> {
        self.inspect_collection(VISIBLE_LINKS)
            .await
            .and_then(|value| {
                value["s"]
                    .as_str()
                    .and_then(|text| serde_json::from_str(text).ok())
            })
            .unwrap_or_default()
    }

    pub(crate) async fn collection_requires_verification(&self) -> bool {
        self.inspect_collection(VERIFY)
            .await
            .is_some_and(|value| value["b"] == true)
    }

    pub(crate) async fn reveal_collection_info(
        &self,
        watch: &CollectionObservation,
        kind: CollectionReply,
        left: Duration,
    ) -> bool {
        let (icon, shell) = match kind {
            CollectionReply::Lottery => (".dVxrjT_h", "#lottery_close_cotainer"),
            CollectionReply::RedBag => (
                ".redpacket-short-touch",
                "#short_touch_land_redpacket_land iframe",
            ),
            _ => return false,
        };
        let Some(frame) = self.driver.string(&self.id) else {
            return false;
        };
        let check = |selector| {
            self.driver.call(
                &frame,
                "isVisible",
                json!({"selector":selector,"strict":true}),
                Duration::from_secs(1),
            )
        };
        let until = tokio::time::Instant::now() + left;
        if check(shell)
            .await
            .is_ok_and(|result| result["value"] == true)
        {
            return watch.active();
        }
        if !check(icon)
            .await
            .is_ok_and(|result| result["value"] == true)
            || self.collection_requires_verification().await
            || !watch.active()
        {
            return false;
        }
        let left = until
            .saturating_duration_since(tokio::time::Instant::now())
            .min(Duration::from_millis(800));
        !left.is_zero()
            && self
                .driver
                .call(
                    &frame,
                    "click",
                    json!({"selector":icon,"strict":true,"timeout":left.as_millis().max(1)}),
                    left + Duration::from_millis(500),
                )
                .await
                .is_ok()
    }
}

#[cfg(test)]
mod tests;
