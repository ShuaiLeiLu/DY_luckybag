use std::time::Duration;

use reqwest::Url;
use serde_json::{Value, json};

use super::super::TaskPage;

const TIMEOUT: Duration = Duration::from_secs(1);
const CONTROLS: &str = include_str!("controls.js");
const GIFT_CARD: &str = include_str!("gift_card.js");

impl TaskPage {
    async fn evaluate_backpack(&self, expression: &str, argument: Value) -> Option<Value> {
        let frame = self.driver.string(&self.id)?;
        let result = self
            .driver
            .call(
                &frame,
                "evaluateExpression",
                json!({"expression":expression,"isFunction":true,"arg":{"value":argument,"handles":[]}}),
                TIMEOUT,
            )
            .await
            .ok()?;
        Some(result["value"].clone())
    }

    async fn click_backpack_control(&self, name: &str) -> bool {
        let Some(frame) = self.driver.string(&self.id) else {
            return false;
        };
        let navigation = self.driver.frame_navigated_at(&frame);
        let Some(position) = self.evaluate_backpack(CONTROLS, json!({"s":name})).await else {
            return false;
        };
        let Some(point) = position["a"].as_array().and_then(|values| {
            let [x, y] = values.as_slice() else {
                return None;
            };
            Some((x["n"].as_f64()?, y["n"].as_f64()?))
        }) else {
            return false;
        };
        self.driver.contains(&frame)
            && self.driver.frame_navigated_at(&frame) == navigation
            && self
                .driver
                .call(&self.id, "mouseUp", json!({}), TIMEOUT)
                .await
                .is_ok()
            && self.driver.frame_navigated_at(&frame) == navigation
            && self
                .driver
                .call(
                    &self.id,
                    "mouseClick",
                    json!({"x":point.0,"y":point.1}),
                    TIMEOUT,
                )
                .await
                .is_ok()
    }

    pub(super) async fn backpack_more(&self) -> bool {
        self.click_backpack_control("more").await
    }

    pub(super) async fn backpack_panel_ready(&self) -> bool {
        self.evaluate_backpack(CONTROLS, json!({"s":"ready"}))
            .await
            .is_some_and(|value| value["b"] == true)
    }

    pub(super) async fn backpack_tab(&self) -> bool {
        self.click_backpack_control("tab").await
    }

    pub(super) async fn backpack_gift_card(
        &self,
        destination: &Url,
        target: &str,
        names: &[&str],
    ) -> Result<bool, ()> {
        let names: Vec<_> = names.iter().map(|name| json!({"s":name})).collect();
        self.evaluate_backpack(
            GIFT_CARD,
            json!({"a":[{"s":destination.as_str()},{"s":target},{"a":names}]}),
        )
        .await
        .and_then(|value| value["b"].as_bool())
        .ok_or(())
    }

    pub(super) async fn backpack_close(&self) {
        let _ = self.click_backpack_control("close").await;
        let _ = self
            .driver
            .call(&self.id, "keyboardPress", json!({"key":"Escape"}), TIMEOUT)
            .await;
    }

    pub(super) async fn backpack_title(&self) -> String {
        self.evaluate_backpack("() => document.title", json!({"v":"undefined"}))
            .await
            .and_then(|value| value["s"].as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
