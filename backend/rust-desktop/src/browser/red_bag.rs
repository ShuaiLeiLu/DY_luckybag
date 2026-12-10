use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{CLOSE_TIMEOUT, Driver, TaskPage, guid};

const ICON: &str = ".redpacket-short-touch";
const SHELL: &str = "#short_touch_land_redpacket_land iframe";
const PANEL: &str = ".scale_container";
const PANEL_VISIBLE: &str = ".scale_container:visible";
const CLAIM: &str =
    r#"x-view.snatch_button_container[accessibility-label="抢"][user-interaction-enabled="true"]"#;
const CLAIM_VISIBLE: &str = r#"x-view.snatch_button_container[accessibility-label="抢"][user-interaction-enabled="true"]:visible"#;
const FAN_SHELL: &str = "#RightPanelLayout iframe:visible";
const FAN_GATE: &str = ".fansclub-before .bottom-btn-text:visible";
const FAN_ROW: &str =
    r#".user-after-content .task-list > div:visible >> internal:has-text="送灯牌"i"#;
const FAN_GIFT: &str = r#".item-right-btn-text:visible >> internal:has-not-text="已完成"i"#;
const DIALOG: &str = "lynx-wrapper:has(.root-button-area-right-container:visible)";
const CONFIRM: &str = ".root-button-area-right-container:visible";
const PANEL_NODES: &str = concat!(
    "raw-text:visible, ",
    r#"x-view.snatch_button_container[accessibility-label="抢"][user-interaction-enabled="true"], "#,
    "x-view.count_down_canvas_container_exp, ",
    "lynx-wrapper .root-button-area-right-container:visible"
);
const POLL_TIMEOUT: Duration = Duration::from_secs(1);
const CLAIM_TIMEOUT: Duration = Duration::from_millis(2500);
const ROOM_STATE: &str = include_str!("red_bag/room.js");
const PANEL_STATE: &str = include_str!("red_bag/panel.js");

struct Element {
    driver: Arc<Driver>,
    id: String,
}

impl Element {
    async fn select_mode(
        driver: &Arc<Driver>,
        parent: &str,
        selector: &str,
        strict: bool,
    ) -> Option<Self> {
        let result = driver
            .call(
                parent,
                "querySelector",
                json!({"selector":selector,"strict":strict}),
                POLL_TIMEOUT,
            )
            .await
            .ok()?;
        Some(Self {
            driver: Arc::clone(driver),
            id: guid(&result, "element").ok()?.into(),
        })
    }

    async fn select(driver: &Arc<Driver>, parent: &str, selector: &str) -> Option<Self> {
        Self::select_mode(driver, parent, selector, true).await
    }

    async fn select_first(driver: &Arc<Driver>, parent: &str, selector: &str) -> Option<Self> {
        Self::select_mode(driver, parent, selector, false).await
    }

    async fn find(&self, selector: &str) -> Option<Self> {
        Self::select(&self.driver, &self.id, selector).await
    }

    async fn find_first(&self, selector: &str) -> Option<Self> {
        Self::select_first(&self.driver, &self.id, selector).await
    }

    async fn read<T: DeserializeOwned>(&self, expression: &str, value: Value) -> Option<T> {
        let result = self
            .driver
            .call(
                &self.id,
                "evaluateExpression",
                json!({"expression":expression,"isFunction":true,"arg":value}),
                POLL_TIMEOUT,
            )
            .await
            .ok()?;
        serde_json::from_str(result["value"]["s"].as_str()?).ok()
    }

    async fn content_frame(&self) -> Option<Frame> {
        let result = self
            .driver
            .call(&self.id, "contentFrame", json!({}), POLL_TIMEOUT)
            .await
            .ok()?;
        let id = guid(&result, "frame").ok()?;
        Some(Frame::new(&self.driver, id))
    }

    async fn visible_in_dom(&self) -> bool {
        self.read::<bool>(
            r#"node => {
                if (!node.isConnected) return 'false';
                const rect = node.getBoundingClientRect();
                if (rect.width <= 0 || rect.height <= 0) return 'false';
                const style = getComputedStyle(node);
                if (style.visibility !== 'visible' || parseFloat(style.opacity) <= 0) {
                    return 'false';
                }
                return 'true';
            }"#,
            json!({"value":{"v":"undefined"},"handles":[]}),
        )
        .await
            == Some(true)
    }

    async fn click(
        &self,
        deadline: Instant,
        cap: Duration,
        trial: bool,
        force: bool,
        delay_ms: Option<u64>,
    ) -> bool {
        let remaining = cap.min(deadline.saturating_duration_since(Instant::now()));
        let mut params = json!({"timeout":remaining.as_millis().max(1),"trial":trial});
        if force {
            params["force"] = json!(true);
        }
        if let Some(delay) = delay_ms {
            params["delay"] = json!(delay);
        }
        !remaining.is_zero()
            && self
                .driver
                .call(
                    &self.id,
                    "click",
                    params,
                    remaining + Duration::from_millis(500),
                )
                .await
                .is_ok()
    }
}

impl Drop for Element {
    fn drop(&mut self) {
        if self.driver.contains(&self.id)
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let driver = Arc::clone(&self.driver);
            let id = std::mem::take(&mut self.id);
            runtime.spawn(async move {
                let _ = driver.call(&id, "dispose", json!({}), CLOSE_TIMEOUT).await;
            });
        }
    }
}

struct Frame {
    driver: Arc<Driver>,
    id: String,
    navigation_ms: Option<i64>,
}

impl Frame {
    fn new(driver: &Arc<Driver>, id: &str) -> Self {
        Self {
            driver: Arc::clone(driver),
            navigation_ms: driver.frame_navigated_at(id),
            id: id.into(),
        }
    }

    fn current(&self) -> bool {
        self.driver.contains(&self.id)
            && self.driver.frame_navigated_at(&self.id) == self.navigation_ms
    }

    async fn find(&self, selector: &str) -> Option<Element> {
        Element::select(&self.driver, &self.id, selector).await
    }

    async fn find_first(&self, selector: &str) -> Option<Element> {
        Element::select_first(&self.driver, &self.id, selector).await
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RedBagRoomState {
    pub(crate) icon: bool,
    pub(crate) shell_visible: bool,
    pub(crate) verification: bool,
    pub(crate) insufficient_balance: bool,
    pub(crate) fans_club_frames: usize,
}

pub(crate) struct RedBagRoom {
    frame: Frame,
    document: Element,
    destination: String,
}

impl TaskPage {
    pub(crate) async fn red_bag_room(&self, destination: &Url) -> Option<RedBagRoom> {
        let frame = Frame::new(&self.driver, &self.driver.string(&self.id)?);
        let document = frame.find("html").await?;
        let room = RedBagRoom {
            frame,
            document,
            destination: destination.to_string(),
        };
        room.snapshot().await?;
        Some(room)
    }
}

impl RedBagRoom {
    pub(crate) async fn snapshot(&self) -> Option<RedBagRoomState> {
        if !self.frame.current() {
            return None;
        }
        self.document
            .read(
                ROOM_STATE,
                json!({"value":{"s":self.destination},"handles":[]}),
            )
            .await
    }

    pub(crate) async fn click_icon(&self, deadline: Instant) -> bool {
        let Some(icon) = self.document.find(ICON).await else {
            return false;
        };
        self.snapshot()
            .await
            .is_some_and(|room| room.icon && !room.verification)
            && self.frame.current()
            && icon
                .click(deadline, Duration::MAX, false, false, Some(100))
                .await
    }

    pub(crate) async fn capture_panel(&self) -> Option<RedBagPanel<'_>> {
        if !self.frame.current() {
            return None;
        }
        let shell = self.document.find(SHELL).await?;
        let frame = shell.content_frame().await?;
        let panel = match frame.find_first(PANEL_VISIBLE).await {
            Some(panel) => panel,
            None => frame.find_first(PANEL).await?,
        };
        let captured = RedBagPanel {
            room: self,
            shell,
            frame,
            panel,
        };
        if !captured.current() {
            return None;
        }
        Some(captured)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RedBagPanelState {
    pub(crate) visible: bool,
    pub(crate) claim_count: usize,
    pub(crate) claim_visible: bool,
    pub(crate) parts: Vec<String>,
    pub(crate) countdown_present: bool,
    pub(crate) countdown: Option<String>,
    pub(crate) confirmation_count: usize,
    pub(crate) confirmation_text: Option<String>,
}

pub(crate) struct RedBagPanel<'a> {
    room: &'a RedBagRoom,
    shell: Element,
    frame: Frame,
    panel: Element,
}

impl RedBagPanel<'_> {
    #[cfg(test)]
    pub(crate) fn same_frame(&self, other: &Self) -> bool {
        self.frame.id == other.frame.id
    }

    #[cfg(test)]
    pub(crate) fn navigation_ms(&self) -> Option<i64> {
        self.frame.navigation_ms
    }

    fn current(&self) -> bool {
        self.room.frame.current() && self.frame.current()
    }

    pub(crate) async fn read(&self) -> Option<RedBagPanelState> {
        if !self.current() {
            return None;
        }
        let (result, shell_current) = tokio::join!(
            self.panel.driver.call(
                &self.panel.id,
                "evalOnSelectorAll",
                json!({
                    "selector":PANEL_NODES,"expression":PANEL_STATE,"isFunction":true,
                    "arg":{"value":{"h":0},"handles":[{"guid":self.panel.id}]}
                }),
                POLL_TIMEOUT,
            ),
            shell_current(&self.shell, SHELL),
        );
        if !shell_current || !self.current() {
            return None;
        }
        serde_json::from_str(result.ok()?["value"]["s"].as_str()?).ok()
    }

    pub(crate) async fn trial_claim(&self, deadline: Instant) -> bool {
        self.claim(Duration::from_millis(250), true, || Some(deadline))
            .await
    }

    pub(crate) async fn click_claim(&self, current_deadline: impl Fn() -> Option<Instant>) -> bool {
        self.click_claim_with_timeout(CLAIM_TIMEOUT, current_deadline)
            .await
    }

    pub(crate) async fn click_claim_with_timeout(
        &self,
        timeout: Duration,
        current_deadline: impl Fn() -> Option<Instant>,
    ) -> bool {
        self.claim(timeout, false, current_deadline).await
    }

    async fn claim(
        &self,
        timeout: Duration,
        trial: bool,
        current_deadline: impl Fn() -> Option<Instant>,
    ) -> bool {
        let control = match self.panel.find_first(CLAIM_VISIBLE).await {
            Some(control) => control,
            None => match self.panel.find_first(CLAIM).await {
                Some(control) => control,
                None => return false,
            },
        };
        let (room, panel) = tokio::join!(self.room.snapshot(), self.read());
        if room.is_some_and(|room| !room.verification)
            && panel.is_some_and(|panel| {
                panel.visible && panel.claim_visible && panel.countdown.is_none()
            })
            && self.current()
            && let Some(deadline) = current_deadline()
        {
            // 1:1 with original 2.0.10 Lottery.jsc: Douyin's Lynx red-bag button is verified as
            // attached & visible and clicked with { force: true, timeout: 2000, delay: 200 }.
            // Non-force hit-testing / elementFromPoint fails on Lynx overlay layers.
            if !self.current() || !control.visible_in_dom().await {
                return false;
            }
            if trial {
                return !deadline.saturating_duration_since(Instant::now()).is_zero();
            }
            control
                .click(deadline, timeout, false, true, Some(200))
                .await
        } else {
            false
        }
    }

    pub(crate) async fn confirmation(&self) -> Option<RedBagGift<'_>> {
        if !self.current() {
            return None;
        }
        let dialog = self.panel.find_first(DIALOG).await?;
        let control = dialog.find_first(CONFIRM).await?;
        RedBagGift::capture(self, dialog, control, None, Duration::from_secs(2)).await
    }

    pub(crate) async fn fans_club_gift(&self) -> Option<RedBagGift<'_>> {
        if !self.current()
            || !self
                .room
                .snapshot()
                .await
                .is_some_and(|room| room.fans_club_frames == 1 && !room.verification)
        {
            return None;
        }
        let shell = self.room.document.find(FAN_SHELL).await?;
        let frame = shell.content_frame().await?;
        let gate = frame
            .driver
            .call(
                &frame.id,
                "queryCount",
                json!({"selector":FAN_GATE}),
                POLL_TIMEOUT,
            )
            .await
            .ok()?;
        if gate["value"].as_u64()? != 0 {
            return None;
        }
        let row = frame.find(FAN_ROW).await?;
        let control = row.find(FAN_GIFT).await?;
        RedBagGift::capture(
            self,
            row,
            control,
            Some((shell, frame)),
            Duration::from_secs(5),
        )
        .await
    }
}

pub(crate) struct RedBagGift<'a> {
    panel: &'a RedBagPanel<'a>,
    fans_club: Option<(Element, Frame)>,
    control: Element,
    dialog: Element,
    timeout: Duration,
    pub(crate) text: String,
}

impl<'a> RedBagGift<'a> {
    async fn capture(
        panel: &'a RedBagPanel<'a>,
        dialog: Element,
        control: Element,
        fans_club: Option<(Element, Frame)>,
        timeout: Duration,
    ) -> Option<Self> {
        let text = offer_text(&dialog, &control).await?;
        Some(Self {
            panel,
            fans_club,
            control,
            dialog,
            timeout,
            text,
        })
    }

    // Re-read the same offer immediately before using its pinned control.
    pub(crate) async fn click(self, current_deadline: impl FnOnce() -> Option<Instant>) -> bool {
        let fan_current = async {
            match &self.fans_club {
                Some((shell, frame)) => frame.current() && shell_current(shell, FAN_SHELL).await,
                None => true,
            }
        };
        let (room, text, panel, fan_current) = tokio::join!(
            self.panel.room.snapshot(),
            offer_text(&self.dialog, &self.control),
            self.panel.read(),
            fan_current,
        );
        if fan_current
            && room.is_some_and(|room| !room.verification)
            && text.as_deref() == Some(self.text.as_str())
            && panel.is_some_and(|state| {
                state.countdown.is_none()
                    && (self.fans_club.is_some() || state.confirmation_count == 1)
            })
            && self.panel.current()
            && self
                .fans_club
                .as_ref()
                .is_none_or(|(_, frame)| frame.current())
            && let Some(deadline) = current_deadline()
        {
            if self
                .control
                .click(
                    deadline,
                    self.timeout.min(Duration::from_millis(900)),
                    false,
                    false,
                    None,
                )
                .await
            {
                return true;
            }
            self.panel.current()
                && self.control.visible_in_dom().await
                && self
                    .control
                    .click(deadline, self.timeout, false, true, Some(200))
                    .await
        } else {
            false
        }
    }
}

async fn shell_current(shell: &Element, selector: &str) -> bool {
    shell
        .read::<bool>(
            r#"(node, selector) => {
                const onlyVisible = selector.endsWith(':visible');
                const query = onlyVisible ? selector.slice(0, -8) : selector;
                const matches = [...node.ownerDocument.querySelectorAll(query)].filter(item => {
                    if (!onlyVisible) return true;
                    const bounds = item.getBoundingClientRect();
                    return bounds.width > 0 && bounds.height > 0 &&
                        getComputedStyle(item).visibility === 'visible';
                });
                return JSON.stringify(node.isConnected && matches.length === 1 && matches[0] === node);
            }"#,
            json!({"value":{"s":selector},"handles":[]}),
        )
        .await == Some(true)
}

async fn offer_text(dialog: &Element, control: &Element) -> Option<String> {
    dialog
        .read(
            r#"(dialog, control) => {
                if (!dialog.isConnected || !control.isConnected) {
                    return 'null';
                }
                for (let node = control; node; node = node.parentElement ?? node.getRootNode().host) {
                    if (node === dialog) {
                        return JSON.stringify(dialog.innerText);
                    }
                }
                return 'null';
            }"#,
            json!({"value":{"h":0},"handles":[{"guid":control.id}]}),
        )
        .await
}

#[cfg(test)]
mod tests;
