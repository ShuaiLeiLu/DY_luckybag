use axum::{Router, response::Html, routing::get};

use super::*;
use crate::browser::tests::{FIRST, SECOND, Server, Temp, login, page_count, setup};

mod lifetime;

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn running_collection_uses_open_profiles_in_the_original_directory_order() {
    let temp = Temp::new();
    let (workspace, _api) = setup(Some(temp.runtime()), None).await;
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let first = scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let second = scheduled_account(&workspace, 2, SECOND, "", 0).unwrap();
    let _second_page = workspace
        .browsers
        .task_page(&workspace, generation, &second)
        .await
        .unwrap();
    let _first_page = workspace
        .browsers
        .task_page(&workspace, generation, &first)
        .await
        .unwrap();
    let targets = workspace
        .browsers
        .running_collection_targets(&workspace, generation)
        .await;
    assert_eq!(
        targets
            .iter()
            .map(|target| target.window.id)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(
        workspace
            .browsers
            .running_collection_targets(&workspace, generation + 1)
            .await
            .is_empty()
    );
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn collection_only_profiles_keep_their_identity_and_read_valid_visible_links() {
    let temp = Temp::new();
    let (workspace, _api) = setup(Some(temp.runtime()), None).await;
    let site = Server::run(Router::new().route(
        "/",
        get(|| async {
            Html(
                r#"<!doctype html><a href="http://[">无效链接</a>
                <a href="/177">有效直播间</a><a href="/177/">重复直播间</a>
                <a href="http://127.0.0.1:1/35">外部直播间</a>
                <a href="/176" hidden>隐藏直播间</a>"#,
            )
        }),
    ))
    .await;
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let task = scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, Some(vec![SECOND.into()]), None);
    sources.select(1, &task);
    let source = sources.into_targets().pop().unwrap();
    let listing = workspace
        .browsers
        .collection_page(&workspace, generation, &source)
        .await
        .unwrap();
    assert_eq!(page_count(&workspace, SECOND).await, 1);
    listing
        .navigate(&site.url("/"), Duration::from_secs(5), false)
        .await
        .unwrap();
    assert_eq!(listing.visible_collection_links().await, ["177"]);
    let slot = workspace
        .browsers
        .slot(&source.profile, generation)
        .unwrap();
    assert_eq!(slot.lock().await.as_ref().unwrap().window.id, 0);
    let same_profile_task = scheduled_account(&workspace, 2, SECOND, "", 4).unwrap();
    let room = workspace
        .browsers
        .task_page(&workspace, generation, &same_profile_task)
        .await
        .unwrap();
    {
        let opened = slot.lock().await;
        let window = opened.as_ref().unwrap().window;
        assert_eq!(window.id, 2);
        assert_eq!(window.seq, 4);
    }
    assert_ne!(room.id, listing.id);
    assert_eq!(room.context, listing.context);
    assert_eq!(page_count(&workspace, SECOND).await, 2);
    let worker = listing.new_sibling().await.unwrap();
    assert_eq!(worker.context, listing.context);
    assert_eq!(page_count(&workspace, SECOND).await, 3);
    worker.close().await;
    assert_eq!(page_count(&workspace, SECOND).await, 2);
    listing.clone().close().await;
    assert!(listing.new_sibling().await.is_none());
    assert!(room.is_open());
    assert_eq!(page_count(&workspace, SECOND).await, 1);
    workspace.close_browsers().await;
}
