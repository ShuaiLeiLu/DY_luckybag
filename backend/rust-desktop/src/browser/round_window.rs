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
        if opened
            .as_ref()
            .filter(|browser| {
                browser.generation == generation
                    && page.is_none_or(|page| {
                        Arc::ptr_eq(&browser.driver, &page.driver)
                            && browser.context == page.context
                    })
            })
            .is_none()
        {
            return true;
        }
        opened.take().unwrap().close().await
    }
}

#[cfg(test)]
mod tests;
