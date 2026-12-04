use axum::{Router, response::Html, routing::get};
use tokio::time::sleep;

use crate::browser::{
    task_account,
    tests::{Server, Temp, login, setup},
};

use super::*;

const ROOM: &str = r#"<!doctype html>
<meta http-equiv="Content-Security-Policy" content="frame-src 'self'">
<button class="redpacket-short-touch" onclick="document.querySelector('#packet').hidden = false">红包</button>
<div id="short_touch_land_redpacket_land"><iframe id="packet" src="/packet" hidden></iframe></div>
<div id="RightPanelLayout"><iframe id="club" src="/club" hidden></iframe></div>
<div id="recharge-web"></div>"#;

const PACKET: &str = r#"<!doctype html>
<section class="scale_container">
  <raw-text>红包10</raw-text><raw-text>共2份</raw-text>
  <raw-text hidden>隐形文案</raw-text>
  <x-view class="snatch_button_container" accessibility-label="抢" user-interaction-enabled="true"
    onclick="document.body.dataset.claim = 'yes';document.querySelector('x-view.count_down_canvas_container_exp').hidden = false">抢</x-view>
  <x-view class="snatch_button_container" accessibility-label="抢" user-interaction-enabled="false">不可领取</x-view>
  <x-view class="count_down_canvas_container_exp" hidden>00:09</x-view>
  <lynx-wrapper hidden><span id="quote">送小心心 花费1钻</span>
    <button class="root-button-area-right-container" onclick="document.body.dataset.gift = 'yes'">确定</button>
  </lynx-wrapper>
</section>"#;

const CLUB: &str = r#"<!doctype html>
<div class="fansclub-before"><button class="bottom-btn-text">加入</button></div>
<div class="user-after-content"><div class="task-list">
  <div>送灯牌 花费1钻 <button class="item-right-btn-text" onclick="document.body.dataset.gift = 'yes'">完成任务</button></div>
  <div>其他任务 <button class="item-right-btn-text">领取</button></div>
</div></div>"#;

async fn evaluate(page: &TaskPage, expression: &str) -> Value {
    page.driver
        .call(
            &page.driver.string(&page.id).unwrap(),
            "evaluateExpression",
            json!({"expression":expression,"isFunction":true,"arg":{"value":{"v":"undefined"},"handles":[]}}),
            POLL_TIMEOUT,
        )
        .await
        .unwrap()["value"]
        .clone()
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn red_bag_reads_visible_controls_and_uses_only_the_pinned_frame_and_offer() {
    let temp = Temp::new();
    let bit = crate::browser::tests::FakeBitBrowser::start(&temp).await;
    let (workspace, _api) = setup(Some(temp.runtime()), Some(bit.address())).await;
    login(&workspace).await;
    let server = Server::run(
        Router::new()
            .route("/177", get(|| async { Html(ROOM) }))
            .route("/packet", get(|| async { Html(PACKET) }))
            .route("/club", get(|| async { Html(CLUB) })),
    )
    .await;
    let generation = workspace.session_generation().unwrap();
    let account = task_account(&workspace, generation, 1).await.unwrap();
    let page = workspace
        .browsers
        .task_page(&workspace, generation, &account)
        .await
        .unwrap();
    let url = Url::parse(&server.url("/177")).unwrap();
    page.navigate(url.as_str(), Duration::from_secs(5), false)
        .await
        .unwrap();
    let room = page.red_bag_room(&url).await.unwrap();
    let state = room.snapshot().await.unwrap();
    assert!(state.icon);
    assert!(!state.shell_visible);
    assert_eq!(state.fans_club_frames, 0);
    let deadline = || Instant::now() + Duration::from_secs(3);
    assert!(room.click_icon(deadline()).await);
    assert!(room.snapshot().await.unwrap().shell_visible);
    let panel = room.capture_panel().await.unwrap();
    let state = panel.read().await.unwrap();
    assert!(state.visible && state.claim_visible);
    assert_eq!(state.claim_count, 1);
    assert_eq!(state.parts, ["红包10", "共2份"]);
    assert!(state.countdown_present);
    assert_eq!(state.countdown, None);
    assert_eq!(state.confirmation_count, 0);
    assert!(panel.trial_claim(deadline()).await);
    assert!(!panel.click_claim(|| None).await);
    assert!(!panel.click_claim(|| Some(Instant::now())).await);
    assert_eq!(
        evaluate(
            &page,
            "() => !!document.querySelector('#packet').contentDocument.body.dataset.claim"
        )
        .await["b"],
        false
    );
    assert!(panel.click_claim(|| Some(deadline())).await);
    assert_eq!(
        panel.read().await.unwrap().countdown.as_deref(),
        Some("00:09")
    );
    assert!(!panel.click_claim(|| Some(deadline())).await);

    evaluate(&page, "() => { const doc = document.querySelector('#packet').contentDocument; doc.querySelector('lynx-wrapper').hidden = false; doc.querySelector('.count_down_canvas_container_exp').hidden = true; }").await;
    let state = panel.read().await.unwrap();
    assert_eq!(state.confirmation_count, 1);
    assert!(state.confirmation_text.unwrap().contains("花费1钻"));
    let gift = panel.confirmation().await.unwrap();
    assert!(gift.text.contains("送小心心 花费1钻"));
    evaluate(&page, "() => { document.querySelector('#packet').contentDocument.querySelector('#quote').textContent = '送小心心 花费9钻'; }").await;
    assert!(!gift.click(|| Some(deadline())).await);
    evaluate(&page, "() => { document.querySelector('#packet').contentDocument.querySelector('#quote').textContent = '送小心心 花费1钻'; }").await;
    assert!(
        panel
            .confirmation()
            .await
            .unwrap()
            .click(|| Some(deadline()))
            .await
    );
    assert_eq!(
        evaluate(
            &page,
            "() => document.querySelector('#packet').contentDocument.body.dataset.gift"
        )
        .await["s"],
        "yes"
    );

    evaluate(
        &page,
        "() => { document.querySelector('#club').hidden = false; }",
    )
    .await;
    assert!(panel.fans_club_gift().await.is_none());
    evaluate(&page, "() => { document.querySelector('#club').contentDocument.querySelector('.fansclub-before').remove(); }").await;
    let club_gift = panel.fans_club_gift().await.unwrap();
    assert!(club_gift.text.contains("送灯牌 花费1钻"));
    evaluate(&page, "() => { document.querySelector('#packet').contentDocument.querySelector('.count_down_canvas_container_exp').hidden = false; }").await;
    assert!(!club_gift.click(|| Some(deadline())).await);
    evaluate(&page, "() => { document.querySelector('#packet').contentDocument.querySelector('.count_down_canvas_container_exp').hidden = true; }").await;
    let club_gift = panel.fans_club_gift().await.unwrap();
    assert!(club_gift.click(|| Some(deadline())).await);
    assert_eq!(
        evaluate(
            &page,
            "() => document.querySelector('#club').contentDocument.body.dataset.gift"
        )
        .await["s"],
        "yes"
    );

    let same_frame = room.capture_panel().await.unwrap();
    assert!(same_frame.same_frame(&panel));
    assert_eq!(same_frame.navigation_ms(), panel.navigation_ms());
    evaluate(
        &page,
        "() => document.querySelector('#packet').contentWindow.location.reload()",
    )
    .await;
    let reloaded = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(reloaded) = room.capture_panel().await
                && reloaded.navigation_ms() != panel.navigation_ms()
            {
                break reloaded;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(panel.read().await.is_none());
    assert!(!panel.click_claim(|| Some(deadline())).await);
    assert!(reloaded.read().await.is_some());
    evaluate(&page, "() => { const old = document.querySelector('#packet').contentDocument.querySelector('.scale_container'); old.replaceWith(old.cloneNode(true)); }").await;
    assert!(reloaded.read().await.is_none());

    evaluate(&page, "() => { document.querySelector('#recharge-web').textContent = '余额不足， 请先充值'; const frame = document.createElement('iframe'); frame.src = 'https://rmc.bytedance.com/verifycenter/captcha/v2'; document.body.append(frame); }").await;
    let state = room.snapshot().await.unwrap();
    assert!(state.insufficient_balance && state.verification);
    assert!(!room.click_icon(deadline()).await);
    page.close().await;
    workspace.close_browsers().await;
}
