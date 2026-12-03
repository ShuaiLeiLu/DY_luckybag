use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::json;

use super::*;

const INSPECT: &str = include_str!("panel.js");
const INSPECT_DRAW: &str = include_str!("draw.js");
const PANEL: &str = "#lottery_close_cotainer";
const ENROLL: &str = r"#lottery_close_cotainer >> internal:role=button[name=/^加入粉丝团\s*(?:1\s*钻(?:石)?|[（(]\s*1\s*钻(?:石)?\s*[）)])$/]";

#[derive(Clone, Copy)]
pub(crate) enum LotteryControl {
    Icon,
    Join,
}

impl LotteryControl {
    fn selector(self) -> &'static str {
        match self {
            Self::Icon => ".dVxrjT_h",
            Self::Join => "#lottery_close_cotainer >> text=\"一键发评论参与福袋\"",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LotteryPanel {
    pub(crate) verification: bool,
    pub(crate) icon: bool,
    pub(crate) visible: bool,
    pub(crate) joined: bool,
    pub(crate) join: bool,
    pub(crate) insufficient_balance: bool,
    pub(crate) draw: bool,
    pub(crate) text: String,
}

#[derive(Deserialize)]
pub(crate) struct LotteryDraw {
    pub(crate) current: bool,
    pub(crate) joined: bool,
    pub(crate) won: bool,
    pub(crate) lost: bool,
    pub(crate) item: Option<String>,
    pub(crate) diamonds: Option<i64>,
}

impl LotteryObservation {
    pub(crate) fn current_detail(&self, revision: u64) -> bool {
        self.driver.lottery_current_detail(&self.frame, revision)
    }

    pub(crate) async fn panel(&self) -> Option<LotteryPanel> {
        if !self.driver.lottery_in_room(&self.frame) {
            return None;
        }
        let result = self.driver.call(&self.frame, "evaluateExpression", json!({
            "expression":INSPECT,"isFunction":true,"arg":{"value":{"v":"undefined"},"handles":[]}
        }), Duration::from_secs(1)).await.ok()?;
        serde_json::from_str(result["value"]["s"].as_str()?).ok()
    }

    pub(crate) async fn enrollment_visible(&self) -> bool {
        self.driver
            .call(
                &self.frame,
                "isVisible",
                json!({"selector":ENROLL,"strict":true}),
                Duration::from_secs(1),
            )
            .await
            .is_ok_and(|result| result["value"] == true)
    }

    pub(crate) async fn enroll(&self, revision: u64, deadline_ms: impl FnOnce() -> i64) -> bool {
        let available = self.panel().await.is_some_and(|panel| {
            panel.visible && !panel.verification && !panel.join && !panel.joined && !panel.draw
        });
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        let remaining = deadline_ms().saturating_sub(now).min(2500);
        available
            && self.current_detail(revision)
            && remaining > 0
            && self
                .driver
                .call(
                    &self.frame,
                    "click",
                    json!({"selector":ENROLL,"strict":true,"timeout":remaining}),
                    Duration::from_millis(remaining as u64 + 500),
                )
                .await
                .is_ok()
    }

    pub(crate) async fn capture_joined_panel(&mut self, allow_without_marker: bool) -> bool {
        let result = self
            .driver
            .call(
                &self.frame,
                "querySelector",
                json!({
                    "selector":PANEL,"strict":true
                }),
                CLOSE_TIMEOUT,
            )
            .await;
        let Some(panel) = result
            .ok()
            .and_then(|result| guid(&result, "element").ok().map(str::to_owned))
        else {
            return false;
        };
        if let Some(previous) = self.joined_panel.replace(panel) {
            let _ = self
                .driver
                .call(&previous, "dispose", json!({}), CLOSE_TIMEOUT)
                .await;
        }
        self.draw()
            .await
            .is_some_and(|draw| draw.current && (draw.joined || allow_without_marker))
    }

    pub(crate) async fn draw(&self) -> Option<LotteryDraw> {
        let panel = self.joined_panel.as_ref()?;
        if !self.driver.lottery_in_room(&self.frame) {
            return None;
        }
        let result = self.driver.call(panel, "evaluateExpression", json!({
            "expression":INSPECT_DRAW,"isFunction":true,"arg":{"value":{"v":"undefined"},"handles":[]}
        }), Duration::from_secs(1)).await.ok()?;
        serde_json::from_str(result["value"]["s"].as_str()?).ok()
    }

    pub(crate) async fn click(
        &self,
        control: LotteryControl,
        revision: Option<u64>,
        deadline_ms: impl FnOnce() -> i64,
    ) -> bool {
        let Ok(result) = self
            .driver
            .call(
                &self.frame,
                "querySelector",
                json!({
                    "selector":control.selector(),"strict":true
                }),
                Duration::from_secs(1),
            )
            .await
        else {
            return false;
        };
        let Ok(element) = guid(&result, "element") else {
            return false;
        };
        let is_available = self.panel().await.is_some_and(|panel| {
            !panel.verification
                && match control {
                    LotteryControl::Icon => panel.icon,
                    LotteryControl::Join => {
                        panel.visible && panel.join && !panel.joined && !panel.draw
                    }
                }
        });
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        let remaining = deadline_ms().saturating_sub(now);
        let clicked = is_available
            && revision.map_or_else(
                || self.driver.lottery_in_room(&self.frame),
                |revision| self.current_detail(revision),
            )
            && remaining > 0
            && self
                .driver
                .call(
                    element,
                    "click",
                    json!({
                        "timeout":remaining.min(2500), "delay":200
                    }),
                    Duration::from_millis(remaining.min(2500) as u64 + 500),
                )
                .await
                .is_ok();
        let _ = self
            .driver
            .call(element, "dispose", json!({}), CLOSE_TIMEOUT)
            .await;
        clicked
    }
}
