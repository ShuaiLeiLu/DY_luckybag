use std::sync::Arc;

use super::{AccountTarget, Pool, TaskPage, Workspace};

impl Pool {
    pub(crate) async fn close_round_window(
        &self,
        workspace: &Workspace,
        generation: u64,
        account: &AccountTarget,
        page: Option<&TaskPage>,
    ) -> bool {
        let slot = self.existing_slot(&account.profile, generation);
        let Some(slot) = slot else {
            return self.active(workspace, generation);
        };
        let mut opened = slot.lock().await;
        if !self.active(workspace, generation) {
            return false;
        }
        let Some(browser) = opened.as_ref().filter(|browser| {
            browser.generation == generation
                && page.is_none_or(|page| {
                    Arc::ptr_eq(&browser.driver, &page.driver) && browser.context == page.context
                })
        }) else {
            return true;
        };
        if let Some(collector) = browser
            .collection_page
            .as_ref()
            .filter(|id| browser.driver.contains(id))
        {
            let Some(page) = page.filter(|page| &page.id != collector) else {
                return true;
            };
            return !page.is_open()
                || page
                    .driver
                    .call(
                        &page.id,
                        "close",
                        serde_json::json!({}),
                        super::CLOSE_TIMEOUT,
                    )
                    .await
                    .is_ok();
        }
        opened.take().unwrap().close().await
    }
}

#[cfg(test)]
mod tests;
