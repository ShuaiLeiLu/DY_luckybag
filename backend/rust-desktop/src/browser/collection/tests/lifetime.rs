use tokio::time::timeout;

use super::*;

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_notifies_collection_when_a_tab_crashes_and_keeps_other_tabs_live() {
    let temp = Temp::new();
    let (workspace, _api) = setup(Some(temp.runtime()), None).await;
    let site = Server::run(
        Router::new().route("/", get(|| async { Html(r#"<a href="/177">直播间</a>"#) })),
    )
    .await;
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let first = scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let second = scheduled_account(&workspace, 2, SECOND, "", 0).unwrap();
    let first = workspace
        .browsers
        .collection_page(&workspace, generation, &first)
        .await
        .unwrap();
    let second = workspace
        .browsers
        .collection_page(&workspace, generation, &second)
        .await
        .unwrap();
    let limit = Duration::from_secs(5);
    first.navigate(&site.url("/"), limit, false).await.unwrap();

    let session = first
        .driver
        .call(
            &first.context,
            "newCDPSession",
            json!({"page":{"guid":first.id}}),
            limit,
        )
        .await
        .unwrap();
    let session = guid(&session, "session").unwrap();
    let first_unavailable = first.unavailable();
    let second_unavailable = second.unavailable();
    tokio::pin!(first_unavailable, second_unavailable);
    assert!(futures_util::poll!(&mut first_unavailable).is_pending());
    assert!(futures_util::poll!(&mut second_unavailable).is_pending());
    let crash = first.driver.call(
        session,
        "send",
        json!({"method":"Page.crash","params":{}}),
        limit,
    );
    let observed = timeout(limit, first_unavailable);
    tokio::pin!(observed);
    tokio::select! {
        event = &mut observed => event.expect("Chromium did not emit a crash event"),
        command = crash => assert!(observed.await.is_ok(), "Chromium did not emit a crash event: {command:?}"),
    }
    assert!(!first.is_available());
    assert!(first.is_open());
    assert!(second.is_available());
    assert!(futures_util::poll!(&mut second_unavailable).is_pending());
    second.navigate(&site.url("/"), limit, false).await.unwrap();
    assert_eq!(second.visible_collection_links().await, ["177"]);

    first.clone().close().await;
    assert!(!first.is_open());
    assert!(second.is_available());
    workspace.close_browsers().await;
}
