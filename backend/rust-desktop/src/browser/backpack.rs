mod controls;
mod data;

use reqwest::header::{self, HeaderValue};
use tokio::{
    sync::OwnedMutexGuard,
    time::{Instant, sleep, timeout_at},
};

use super::*;
use crate::{
    browser::{collection::context_request, driver::now_millis},
    client::read_body_limited,
    collection::details::valid_room_id,
};
use data::{ClearResult, InventoryGift, clear_gifts, consume, inventory, wallet_balance};

const INVALID_ROOM: &str = "请填写有效的抖音直播间地址，例如 https://live.douyin.com/123456";
const SIGN_IN: &str = "抖音会话不可用，请检查该账号的独立浏览器登录状态";
const NO_BALANCE: &str = "钱包未返回可确认的钻石余额";
const NO_INVENTORY: &str = "礼物背包查询失败";
const INVENTORY_QUERY: &str = "aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&browser_language=zh-CN";

pub(crate) async fn read_backpack(workspace: &Workspace, window_id: i64) -> Reply {
    read_with_home(workspace, window_id, &Url::parse(LIVE_HOME).unwrap()).await
}

pub(crate) async fn clear_backpack(
    workspace: &Workspace,
    window_id: i64,
    input: &str,
    names: &[Value],
    close: bool,
) -> Reply {
    clear_with_home(
        workspace,
        window_id,
        input,
        names,
        close,
        &Url::parse(LIVE_HOME).unwrap(),
    )
    .await
}

fn room_destination(input: &str, home: &Url) -> Option<Url> {
    let input = input.trim();
    if input.len() > 2048 {
        return None;
    }
    let (scheme, rest) = input.split_once("://")?;
    let authority_end = rest.find('/')?;
    let origin = home.origin().ascii_serialization();
    let (_, authority) = origin.split_once("://")?;
    if scheme != home.scheme() || !rest[..authority_end].eq_ignore_ascii_case(authority) {
        return None;
    }
    let path = rest[authority_end..].split(['?', '#']).next()?;
    let id = path.strip_prefix('/')?;
    let id = id.strip_suffix('/').unwrap_or(id);
    valid_room_id(id).then(|| home.join(id).unwrap())
}

async fn account(workspace: &Workspace, window_id: i64) -> Result<(u64, AccountTarget), Reply> {
    let generation = workspace.session_generation()?;
    let account = task_account(workspace, generation, window_id).await?;
    Ok((generation, account))
}

impl Pool {
    async fn backpack_slot(
        self: &Arc<Self>,
        workspace: &Workspace,
        generation: u64,
        account: &AccountTarget,
    ) -> Result<OwnedMutexGuard<Option<Opened>>, Reply> {
        let mut slot = self.slot(&account.profile, generation)?.lock_owned().await;
        if !self.active(workspace, generation) {
            return Err(session_changed());
        }
        self.resume_opened(workspace, generation, &mut slot).await?;
        let starting = slot.is_none();
        if starting {
            *slot = Some(
                self.start(
                    workspace,
                    generation,
                    account.profile.clone(),
                    account.window,
                )
                .await?,
            );
        }
        if !self.active(workspace, generation) {
            if starting {
                slot.take().unwrap().close().await;
            }
            return Err(session_changed());
        }
        let opened = slot.as_mut().unwrap();
        if starting || opened.window != account.window {
            opened.window = account.window;
            self.windows_changed();
        }
        Ok(slot)
    }
}

impl Opened {
    fn backpack_page(&self, id: String) -> TaskPage {
        TaskPage {
            driver: Arc::clone(&self.driver),
            id,
            context: self.context.clone(),
            provider: self.provider.clone(),
        }
    }

    async fn backpack_window(&self) -> Result<TaskPage, Reply> {
        if let Some(id) = self.driver.first_page(&self.context) {
            return Ok(self.backpack_page(id));
        }
        let created = self
            .driver
            .call(&self.context, "newPage", json!({}), PAGE_TIMEOUT)
            .await
            .map_err(|_| navigation_failed())?;
        let id = guid(&created, "page").map_err(|_| navigation_failed())?;
        Ok(self.backpack_page(id.into()))
    }
}

fn event_error(status: Option<u64>) -> Option<Reply> {
    match status {
        Some(401 | 403) => Some(Reply::error(422, SIGN_IN)),
        Some(429) => Some(Reply::error(502, "平台限制了请求，请稍后重试")),
        _ => None,
    }
}

async fn next_event(
    watch: &mut CollectionObservation,
    deadline: Instant,
    acceptable: impl Fn(&CollectionResponse) -> bool,
) -> Result<Option<CollectionResponse>, Reply> {
    loop {
        match timeout_at(deadline, watch.next()).await {
            Ok(Some(event)) if acceptable(&event) => {
                if let Some(reply) = event_error(event.status) {
                    return Err(reply);
                }
                return Ok(Some(event));
            }
            Ok(Some(_)) => (),
            Ok(None) => return Err(navigation_failed()),
            Err(_) => return Ok(None),
        }
    }
}

async fn read_with_home(workspace: &Workspace, window_id: i64, home: &Url) -> Reply {
    let (generation, account) = match account(workspace, window_id).await {
        Ok(target) => target,
        Err(reply) => return reply,
    };
    let result = read_inventory(workspace, generation, &account, home).await;
    let (diamonds, gifts) = match result {
        Ok(inventory) => inventory,
        Err(reply) => return workspace.current_reply(generation, reply),
    };
    let _ = workspace
        .send(
            "/api/browser/updateWallet",
            &json!({"windowId":window_id,"diamonds":diamonds}),
            Duration::from_secs(3),
            Some(generation),
        )
        .await;
    workspace.current_reply(
        generation,
        Reply::data(json!({"diamonds":diamonds,"gifts":gifts})),
    )
}

async fn read_inventory(
    workspace: &Workspace,
    generation: u64,
    target: &AccountTarget,
    home: &Url,
) -> Result<(String, Vec<InventoryGift>), Reply> {
    match &target.profile {
        Profile::Local(_) => {
            let slot = workspace
                .browsers
                .backpack_slot(workspace, generation, target)
                .await?;
            read_inventory_requests(
                workspace,
                generation,
                home,
                InventorySource::Context(slot.as_ref().unwrap()),
            )
            .await
        }
        Profile::BitBrowser(id) => {
            let endpoint = bitbrowser::browser_endpoint(workspace, generation).await?;
            let cookies = bitbrowser_account_cookie(workspace, generation, &endpoint, id)
                .await
                .map_err(|reply| {
                    if reply.code == 502 {
                        Reply::error(500, "无法打开 Playwright Chromium 窗口")
                    } else {
                        reply
                    }
                })?;
            let AccountCookies::Header(cookies) = cookies else {
                return Err(Reply::error(422, SIGN_IN));
            };
            let mut header =
                HeaderValue::from_str(&cookies).map_err(|_| Reply::error(422, SIGN_IN))?;
            header.set_sensitive(true);
            read_inventory_requests(workspace, generation, home, InventorySource::Cookie(header))
                .await
        }
    }
}

enum InventorySource<'a> {
    Context(&'a Opened),
    Cookie(HeaderValue),
}

impl InventorySource<'_> {
    async fn get(
        &self,
        workspace: &Workspace,
        endpoint: &Url,
        limit: usize,
        message: &'static str,
    ) -> Result<Vec<u8>, Reply> {
        let failed = || Reply::error(502, message);
        let session = || Reply::error(422, SIGN_IN);
        match self {
            Self::Context(opened) => {
                let response =
                    context_request(&opened.driver, &opened.context, endpoint, &[], limit)
                        .await
                        .ok_or_else(failed)?;
                match response.status {
                    200 => response.body.ok_or_else(failed),
                    401 | 403 => Err(session()),
                    _ => Err(failed()),
                }
            }
            Self::Cookie(cookie) => {
                let response = workspace
                    .client
                    .get(endpoint.clone())
                    .header(header::COOKIE, cookie.clone())
                    .header(header::ACCEPT, "application/json")
                    .timeout(Duration::from_secs(10))
                    .send()
                    .await
                    .map_err(|_| failed())?;
                match response.status().as_u16() {
                    200 => read_body_limited(response, limit)
                        .await
                        .map_err(|_| failed()),
                    401 | 403 => Err(session()),
                    _ => Err(failed()),
                }
            }
        }
    }
}

async fn read_inventory_requests(
    workspace: &Workspace,
    generation: u64,
    home: &Url,
    source: InventorySource<'_>,
) -> Result<(String, Vec<InventoryGift>), Reply> {
    let get = async |path, limit, message| {
        if !workspace.browsers.active(workspace, generation) {
            return Err(session_changed());
        }
        let mut endpoint = home.join(path).expect("fixed inventory endpoint");
        endpoint.set_query(Some(INVENTORY_QUERY));
        let response = tokio::select! {
            biased;
            () = bridge::document_left() => return Err(session_changed()),
            response = source.get(workspace, &endpoint, limit, message) => response,
        };
        if !workspace.browsers.active(workspace, generation) {
            return Err(session_changed());
        }
        response
    };
    let wallet = get("/webcast/wallet/info/", 64 << 10, NO_BALANCE).await?;
    let balance = wallet_balance(&wallet).ok_or_else(|| Reply::error(502, NO_BALANCE))?;
    let backpack = get("/webcast/props/mine/", 1 << 20, NO_INVENTORY).await?;
    let gifts =
        inventory(&backpack, now_millis() / 1000).ok_or_else(|| Reply::error(502, NO_INVENTORY))?;
    Ok((balance, gifts))
}

async fn visit(
    page: &TaskPage,
    room: &Url,
    watch: &CollectionObservation,
    limit: Duration,
) -> Result<(), Reply> {
    let status = navigation_status(
        &page.driver,
        &page.id,
        room.as_str(),
        limit,
        "domcontentloaded",
    )
    .await?;
    if let Some(reply) = event_error(status) {
        return Err(reply);
    }
    if status.is_some_and(|status| status >= 400) || !watch.active() {
        return Err(navigation_failed());
    }
    if page.collection_requires_verification().await {
        return Err(Reply::error(422, "直播间需要完成验证，请检查账号窗口"));
    }
    Ok(())
}

async fn clear_with_home(
    workspace: &Workspace,
    window_id: i64,
    input: &str,
    names: &[Value],
    close: bool,
    home: &Url,
) -> Reply {
    let (generation, account) = match account(workspace, window_id).await {
        Ok(target) => target,
        Err(reply) => return reply,
    };
    let Some(destination) = room_destination(input, home) else {
        return Reply::error(400, INVALID_ROOM);
    };
    let Some(requested): Option<Vec<_>> = names
        .iter()
        .map(|name| name.as_str().map(str::trim))
        .collect()
    else {
        return Reply::error(400, "桌面命令参数无效");
    };
    let check = || {
        if !workspace.browsers.active(workspace, generation) {
            Err(session_changed())
        } else if workspace.tasks.window_busy(generation, window_id) {
            let mut skipped = Reply::data(json!({"skipped":true}));
            skipped.message = "窗口正在跑任务，已跳过".into();
            Err(skipped)
        } else {
            Ok(())
        }
    };
    if let Err(reply) = check() {
        return reply;
    }
    let mut slot = match workspace
        .browsers
        .backpack_slot(workspace, generation, &account)
        .await
    {
        Ok(slot) => slot,
        Err(reply) => return workspace.current_reply(generation, reply),
    };
    let mut reply = match async {
        check()?;
        let page = slot.as_ref().unwrap().backpack_window().await?;
        let mut watch = page
            .driver
            .observe_backpack(&page.id, destination.clone())
            .await
            .ok_or_else(navigation_failed)?;
        let clear = async {
            visit(&page, &destination, &watch, Duration::from_secs(60)).await?;
            clear_page(&page, &destination, &mut watch, &requested, check).await
        };
        let result = tokio::select! {
            biased;
            () = bridge::document_left() => Err(session_changed()),
            result = clear => result,
        };
        watch.stop().await;
        result
    }
    .await
    {
        Ok(result) => Reply::data(json!(result)),
        Err(reply) => reply,
    };
    if close
        && check().is_ok()
        && let Some(opened) = slot.take()
    {
        if !opened.close().await && reply.code == 200 {
            reply.message = "已清空背包，窗口关闭失败".into();
        }
        workspace.browsers.windows_changed();
    }
    workspace.current_reply(generation, reply)
}

async fn clear_page(
    page: &TaskPage,
    destination: &Url,
    watch: &mut CollectionObservation,
    requested: &[&str],
    check: impl Fn() -> Result<(), Reply>,
) -> Result<ClearResult, Reply> {
    let mut result = ClearResult::new(page.backpack_title().await);
    check()?;
    let opened = now_millis();
    if !watch.active() || !page.backpack_more().await {
        return Err(Reply::error(502, "没有可用的直播间页面"));
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    let Some(event) = next_event(watch, deadline, |event| {
        event.kind == CollectionReply::Backpack && event.started_ms() >= opened
    })
    .await?
    else {
        result.reason = "backpack_api_timeout";
        return Ok(result);
    };
    result.api_gifts = watch.body(&event).await.and_then(|body| clear_gifts(&body));
    let deadline = Instant::now() + Duration::from_secs(60);
    while !page.backpack_panel_ready().await {
        check()?;
        if Instant::now() >= deadline || !watch.active() {
            return Err(navigation_failed());
        }
        sleep(Duration::from_millis(300)).await;
    }
    check()?;
    if !watch.active() || !page.backpack_tab().await {
        result.reason = "backpack_tab_unclickable";
        return Ok(result);
    }
    sleep(Duration::from_millis(1500)).await;
    result.prepare_totals();
    let gifts = result.api_gifts.take();
    let names: Vec<_> = gifts
        .iter()
        .flatten()
        .map(|gift| gift.name.as_str())
        .collect();
    let wanted: std::collections::HashSet<_> = requested
        .iter()
        .copied()
        .filter(|name| !name.is_empty())
        .collect();
    'gifts: for gift in gifts.iter().flatten() {
        if !wanted.is_empty() && !wanted.contains(gift.name.as_str()) {
            continue;
        }
        for _ in 0..gift.qty {
            check()?;
            if page.driver.string(&page.id).is_none() {
                result.reason = "frame_missing";
                break 'gifts;
            }
            if !watch.active() {
                return Err(navigation_failed());
            }
            if page.collection_requires_verification().await {
                return Err(Reply::error(422, "直播间需要完成验证，请检查账号窗口"));
            }
            check()?;
            let started = now_millis();
            match page
                .backpack_gift_card(destination, &gift.name, &names)
                .await
            {
                Ok(false) => break,
                Err(()) => {
                    result.reason = "gift_card_error";
                    break 'gifts;
                }
                Ok(true) => (),
            }
            let deadline = Instant::now() + Duration::from_secs(8);
            let event = next_event(watch, deadline, |event| {
                event.kind == CollectionReply::BackpackConsume && event.started_ms() >= started
            })
            .await?;
            let receipt = if let Some(event) = event {
                Some(
                    watch
                        .body(&event)
                        .await
                        .map_or_else(Default::default, |body| consume(&body)),
                )
            } else {
                None
            };
            let remaining = result.record(gift, receipt, now_millis());
            sleep(Duration::from_millis(400)).await;
            if !remaining {
                break;
            }
        }
    }
    if watch.active() && check().is_ok() {
        page.backpack_close().await;
    }
    result.api_gifts = gifts;
    result.finish();
    Ok(result)
}

#[cfg(test)]
mod tests;
