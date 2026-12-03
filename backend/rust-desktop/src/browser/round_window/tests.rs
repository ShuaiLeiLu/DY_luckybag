use crate::browser::{
    CLOSE_TIMEOUT, task_account,
    tests::{FIRST, SECOND, Temp, login, page_count, setup},
};
use serde_json::json;

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn closing_a_round_preserves_other_profiles_replacements_and_collectors() {
    let temp = Temp::new();
    let (workspace, _api) = setup(Some(temp.runtime()), None).await;
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let first = task_account(&workspace, generation, 1).await.unwrap();
    let second = task_account(&workspace, generation, 2).await.unwrap();
    let pool = &workspace.browsers;
    assert!(
        pool.close_round_window(&workspace, generation, &first, None)
            .await
    );
    assert!(
        !pool
            .close_round_window(&workspace, generation - 1, &first, None)
            .await
    );
    let old = pool
        .task_page(&workspace, generation, &first)
        .await
        .unwrap();
    let sibling = pool
        .task_page(&workspace, generation, &first)
        .await
        .unwrap();
    let other = pool
        .task_page(&workspace, generation, &second)
        .await
        .unwrap();

    assert!(
        pool.close_round_window(&workspace, generation, &first, Some(&other))
            .await
    );
    assert!(
        !pool
            .close_round_window(&workspace, generation - 1, &first, Some(&old))
            .await
    );
    assert!(old.is_open() && sibling.is_open() && other.is_open());
    assert_eq!(page_count(&workspace, FIRST).await, 2);
    assert_eq!(page_count(&workspace, SECOND).await, 1);
    old.driver
        .call(&old.id, "close", json!({}), CLOSE_TIMEOUT)
        .await
        .unwrap();
    assert!(!old.is_open() && sibling.is_open());
    assert!(
        pool.close_round_window(&workspace, generation, &first, Some(&old))
            .await
    );
    assert_eq!(page_count(&workspace, FIRST).await, 0);
    assert!(!old.is_open() && !sibling.is_open() && other.is_open());
    assert!(
        pool.close_round_window(&workspace, generation, &first, Some(&old))
            .await
    );

    let replacement = pool
        .task_page(&workspace, generation, &first)
        .await
        .unwrap();
    assert!(
        pool.close_round_window(&workspace, generation, &first, Some(&old))
            .await
    );
    assert!(
        pool.close_round_window(&workspace, generation, &second, Some(&replacement))
            .await
    );
    assert!(replacement.is_open() && other.is_open());
    assert_eq!(page_count(&workspace, SECOND).await, 1);
    let collector = pool
        .collection_page(&workspace, generation, &first)
        .await
        .unwrap();
    assert!(
        pool.close_round_window(&workspace, generation, &first, None)
            .await
    );
    assert!(replacement.is_open() && collector.is_open());
    assert!(
        pool.close_round_window(&workspace, generation, &first, Some(&collector))
            .await
    );
    assert!(replacement.is_open() && collector.is_open());
    assert!(
        pool.close_round_window(&workspace, generation, &first, Some(&replacement))
            .await
    );
    assert!(!replacement.is_open() && collector.is_open());
    workspace.close_browsers().await;
}
