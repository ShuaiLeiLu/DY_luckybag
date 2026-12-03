use super::*;

fn create(state: &mut State, parent: &str, id: &str, kind: &str, initializer: Value) {
    state.receive(&json!({
        "guid":parent,"method":"__create__","params":{"guid":id,"type":kind,"initializer":initializer}
    }));
}

#[test]
fn only_the_task_pages_main_frame_can_end_its_blank_state() {
    let mut state = State::default();
    create(
        &mut state,
        "",
        "frame",
        "Frame",
        json!({"url":"about:blank"}),
    );
    create(
        &mut state,
        "frame",
        "child",
        "Frame",
        json!({"url":"about:blank"}),
    );
    create(
        &mut state,
        "",
        "page",
        "Page",
        json!({"mainFrame":{"guid":"frame"}}),
    );
    assert!(state.page_is_blank("page"));
    state.receive(
        &json!({"guid":"child","method":"navigated","params":{"url":"http://fixture.test/"}}),
    );
    state.receive(&json!({"guid":"frame","method":"navigated","params":{"url":"http://fixture.test/", "error":"aborted"}}));
    assert!(state.page_is_blank("page"));
    state.receive(
        &json!({"guid":"frame","method":"navigated","params":{"url":"http://fixture.test/"}}),
    );
    assert!(!state.page_is_blank("page"));
    state.receive(&json!({"guid":"page","method":"__dispose__","params":{}}));
    assert!(!state.page_is_blank("page"));
}

#[test]
fn tracks_ordered_pages_and_removes_adopted_children_when_a_context_closes() {
    let mut state = State::default();
    create(
        &mut state,
        "",
        "chromium",
        "BrowserType",
        json!({"executablePath":"/fixture/chrome"}),
    );
    create(&mut state, "chromium", "browser", "Browser", json!({}));
    create(
        &mut state,
        "browser",
        "context",
        "BrowserContext",
        json!({}),
    );
    create(&mut state, "context", "frame", "Frame", json!({}));
    create(
        &mut state,
        "context",
        "page2",
        "Page",
        json!({"mainFrame":{"guid":"frame"}}),
    );
    create(&mut state, "context", "page1", "Page", json!({}));
    create(
        &mut state,
        "frame",
        "response",
        "Response",
        json!({"status":404}),
    );
    state.receive(&json!({"guid":"page2","method":"__adopt__","params":{"guid":"frame"}}));
    assert_eq!(state.objects["context"].children, ["page2", "page1"]);
    assert_eq!(state.objects["page2"].children, ["frame"]);
    assert_eq!(state.objects["page2"].property, "frame");
    assert_eq!(state.objects["response"].property, 404);

    state.receive(&json!({"guid":"page2","method":"__dispose__","params":{}}));
    assert_eq!(state.objects["context"].children, ["page1"]);
    for id in ["page2", "response", "frame"] {
        assert!(!state.objects.contains_key(id));
    }
    state.receive(&json!({"guid":"browser","method":"__dispose__","params":{}}));
    assert_eq!(state.objects.len(), 1);
    assert!(state.objects["chromium"].children.is_empty());
}

#[test]
fn closing_or_crashing_a_page_only_wakes_its_own_collectors() {
    let mut state = State::default();
    create(&mut state, "", "context", "BrowserContext", json!({}));
    create(&mut state, "context", "other", "Page", json!({}));
    let other = state.watch_page("other").unwrap();
    assert!(state.watch_page("context").is_none());

    for (page, event) in [
        ("closed", "close"),
        ("crashed", "crash"),
        ("disposed", "__dispose__"),
    ] {
        create(&mut state, "context", page, "Page", json!({}));
        let first = state.watch_page(page).unwrap();
        let second = state.watch_page(page).unwrap();
        assert!(state.page_is_available(page));
        state.receive(&json!({"guid":page,"method":event,"params":{}}));
        assert!(first.has_changed().is_err());
        assert!(second.has_changed().is_err());
        assert!(!state.page_is_available(page));
        assert!(state.watch_page(page).is_none());
        assert!(state.page_is_available("other"));
        assert!(!other.has_changed().unwrap());
    }

    state.receive(&json!({"guid":"context","method":"__dispose__","params":{}}));
    assert!(other.has_changed().is_err());
    assert!(!state.page_is_available("other"));

    create(&mut state, "", "page", "Page", json!({}));
    let interrupted = state.watch_page("page").unwrap();
    state.close();
    assert!(interrupted.has_changed().is_err());
    assert!(state.watch_page("page").is_none());
}

#[test]
fn routes_responses_by_request_and_releases_failed_or_cancelled_calls() {
    let shared = Shared::default();
    let (first, mut first_rx) = oneshot::channel();
    let (second, mut second_rx) = oneshot::channel();
    let (third, mut third_rx) = oneshot::channel();
    let (fourth, mut fourth_rx) = oneshot::channel();
    {
        let mut state = shared.lock().unwrap();
        state
            .pending
            .extend([(1, first), (2, second), (3, third), (4, fourth)]);
        state.receive(&json!({"id":2,"result":{"value":2}}));
        state.receive(&json!({"id":1,"error":{"error":{"message":"private remote data"}}}));
        assert_eq!(second_rx.try_recv().unwrap(), Ok(json!({"value":2})));
        assert_eq!(first_rx.try_recv().unwrap(), Err(Error::Command));
    }
    drop(Request(&shared, 3));
    let mut state = shared.lock().unwrap();
    assert!(third_rx.try_recv().is_err());
    state.receive(&json!({"id":3,"result":{}}));
    state.close();
    assert!(state.closed);
    assert_eq!(fourth_rx.try_recv().unwrap(), Err(Error::Closed));
    assert!(state.pending.is_empty());
}

#[test]
fn recognizes_original_transient_startup_diagnostics_on_the_playwright_wire() {
    let mut state = State::default();
    for (message, wanted) in [
        ("launch Timeout 15000ms exceeded", Error::Transient),
        ("timed out", Error::Transient),
        ("connect ECONNREFUSED", Error::Transient),
        ("read ECONNRESET", Error::Transient),
        ("socket hang up", Error::Transient),
        ("WebSocket closed", Error::Transient),
        ("net::ERR_TIMED_OUT", Error::Transient),
        (
            "browser profile directory must be a regular directory",
            Error::Command,
        ),
    ] {
        let (sender, mut receiver) = oneshot::channel();
        state.pending.insert(1, sender);
        state.receive(&json!({"id":1,"error":{"error":{"message":message}}}));
        assert_eq!(receiver.try_recv().unwrap(), Err(wanted), "{message}");
    }
    assert!(Error::Timeout.retryable_start());
    assert!(!Error::Closed.retryable_start());
}
