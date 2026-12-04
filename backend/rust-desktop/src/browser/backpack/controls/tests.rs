use axum::{Router, response::Html, routing::get};

use crate::browser::{
    task_account,
    tests::{Server, Temp, login, setup},
};

use super::*;

const ROOM: &str = r#"<!doctype html><title>小青正在直播</title>
<style>article{width:140px;height:48px} img{width:16px;height:16px}</style>
<button style="visibility:hidden" onclick="document.body.dataset.bad = 'yes'">更多</button>
<button onclick="panel.hidden = false">更多</button>
<section id="panel" hidden>
  <button id="bagTab" role="tab" aria-controls="items" aria-selected="false" onclick="showBag(true)">背包</button>
  <button id="shopTab" role="tab" aria-controls="shop" aria-selected="true" onclick="showBag(false)">礼物</button>
  <button aria-label="关闭" onclick="panel.hidden = true;document.body.dataset.closed = 'yes'">关</button>
  <div id="shop" role="tabpanel">
    <article onclick="document.body.dataset.paid = 'yes'"><img alt="小 青 蛙"><span>限时即将过期</span></article>
  </div>
  <div id="items" role="tabpanel" hidden>
    <article style="visibility:hidden" onclick="document.body.dataset.bad = 'yes'"><img alt="小 青 蛙"><span>即将过期</span></article>
    <article onclick="document.body.dataset.paid = 'yes'"><img alt="小 青 蛙"><span>付费礼物</span></article>
    <article onclick="document.body.dataset.sent = 'frog'"><img alt="小 青 蛙（限时）"><span>即将过期</span></article>
    <article onclick="document.body.dataset.bad = 'yes'"><img alt="西瓜糖Ａ"><span>即将过期</span></article>
    <article id="duplicate" onclick="document.body.dataset.bad = 'yes'"><img alt="西瓜糖Ｂ"><span>即将过期</span></article>
  </div>
</section>
<script>
function showBag(open) {
    items.hidden = !open;
    shop.hidden = open;
    bagTab.setAttribute('aria-selected', String(open));
    shopTab.setAttribute('aria-selected', String(!open));
}
window.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') document.body.dataset.escaped = 'yes';
});
</script>"#;

async fn evaluate(page: &TaskPage, expression: &str) -> Value {
    page.evaluate_backpack(expression, json!({"v":"undefined"}))
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn backpack_uses_visible_controls_and_selects_only_the_matching_inventory_card() {
    let temp = Temp::new();
    let bit = crate::browser::tests::FakeBitBrowser::start(&temp).await;
    let (workspace, _api) = setup(Some(temp.runtime()), Some(bit.address())).await;
    login(&workspace).await;
    let server = Server::run(Router::new().route("/177", get(|| async { Html(ROOM) }))).await;
    let generation = workspace.session_generation().unwrap();
    let account = task_account(&workspace, generation, 1).await.unwrap();
    let page = workspace
        .browsers
        .task_page(&workspace, generation, &account)
        .await
        .unwrap();
    let room = Url::parse(&server.url("/177")).unwrap();
    let unrelated_room = Url::parse(&server.url("/178")).unwrap();
    page.navigate(room.as_str(), Duration::from_secs(4), false)
        .await
        .unwrap();
    assert_eq!(page.backpack_title().await, "小青正在直播");
    assert!(!page.backpack_tab().await);
    assert!(page.backpack_more().await);
    assert!(page.backpack_panel_ready().await);
    assert_eq!(
        page.backpack_gift_card(&room, "小青蛙", &["小青蛙", "西瓜糖"])
            .await,
        Ok(false)
    );
    assert!(page.backpack_tab().await);
    assert_eq!(
        page.backpack_gift_card(&unrelated_room, "小青蛙", &["小青蛙", "西瓜糖"])
            .await,
        Ok(false)
    );
    assert_eq!(
        page.backpack_gift_card(&room, "小青蛙", &["小青蛙", "西瓜糖"])
            .await,
        Ok(true)
    );
    assert_eq!(
        evaluate(&page, "() => document.body.dataset.sent").await["s"],
        "frog"
    );
    assert_eq!(
        evaluate(&page, "() => !!document.body.dataset.paid").await["b"],
        false
    );
    assert_eq!(
        page.backpack_gift_card(&room, "西瓜糖", &["小青蛙", "西瓜糖"])
            .await,
        Ok(false)
    );
    assert_eq!(
        evaluate(&page, "() => !!document.body.dataset.bad").await["b"],
        false
    );
    evaluate(&page, "() => { duplicate.hidden = true; }").await;
    assert_eq!(
        page.backpack_gift_card(&room, "西瓜糖", &["小青蛙", "西瓜糖"])
            .await,
        Ok(true)
    );
    page.backpack_close().await;
    assert_eq!(
        evaluate(
            &page,
            "() => panel.hidden && document.body.dataset.escaped === 'yes'"
        )
        .await["b"],
        true
    );
    workspace.close_browsers().await;
}
