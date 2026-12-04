use std::net::SocketAddrV4;

use crate::browser::tests::{FIRST, SECOND};

use super::*;

fn workspace() -> Workspace {
    let address: SocketAddrV4 = "127.0.0.1:1".parse().unwrap();
    Workspace::connect(address, String::new()).unwrap()
}

fn source_ids(sources: ScheduledSources) -> Vec<String> {
    sources
        .into_targets()
        .into_iter()
        .map(|source| source.profile.0)
        .collect()
}

#[test]
fn scheduled_targets_require_bitbrowser_external_ids() {
    let workspace = workspace();
    let external = scheduled_account(&workspace, 17, "../../invalid", " provider ", 4).unwrap();
    assert_eq!(external.window.id, 17);
    assert_eq!(external.window.seq, 4);
    assert_eq!(external.profile.0, "provider");
    assert!(scheduled_account(&workspace, 17, FIRST, " \t", 4).is_none());
    assert!(scheduled_account(&workspace, 17, FIRST, "", 9).is_none());
    assert!(scheduled_account(&workspace, 0, FIRST, "provider", 4).is_none());
    assert_eq!(
        scheduled_account(&workspace, 18, FIRST, "provider", i64::MAX)
            .unwrap()
            .window
            .seq,
        0
    );
}

#[test]
fn collection_pairs_external_sources_by_position_and_consumes_the_list_once() {
    let workspace = workspace();
    let profiles =
        [FIRST, SECOND, "invalid", FIRST, SECOND, FIRST, "../profile"].map(str::to_owned);
    let externals = [" provider-a ", "", "provider-b", "provider-a"].map(str::to_owned);
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, Some(profiles.into()), Some(externals.into()));

    let default = scheduled_account(&workspace, 1, FIRST, "unlisted", 1).unwrap();
    sources.select(1, &default);
    sources.select(1, &default);
    let additional = scheduled_account(&workspace, 3, SECOND, "fallback", 3).unwrap();
    sources.select(2, &additional);
    assert_eq!(
        source_ids(sources),
        vec![
            "provider-a".to_owned(),
            "provider-b".to_owned(),
            "fallback".to_owned(),
        ],
    );
}

#[test]
fn absent_profile_list_falls_back_but_an_explicit_empty_list_does_not() {
    let workspace = workspace();
    let externals = ["unused".into()];
    let fallback = scheduled_account(&workspace, 1, FIRST, "fallback", 1).unwrap();
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, Some(vec![]), Some(externals.clone().into()));
    sources.observe(1, None, None);
    sources.select(1, &fallback);
    assert!(source_ids(sources).is_empty());

    let second = scheduled_account(&workspace, 2, SECOND, "second", 2).unwrap();
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, None, Some(externals.into()));
    sources.select(1, &fallback);
    sources.select(2, &second);
    assert_eq!(
        source_ids(sources),
        vec!["fallback".to_owned(), "second".to_owned()],
    );
}

#[test]
fn collection_uses_valid_external_sources_only() {
    let workspace = workspace();
    let profiles = [FIRST.into(), SECOND.into()];
    let externals = ["".into(), "last".into(), "without-paired-profile".into()];
    let replaced = ["replace".into()];
    let fallback = scheduled_account(&workspace, 1, FIRST, "fallback", 1).unwrap();
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, None, Some(replaced.into()));
    sources.observe(1, Some(profiles.into()), None);
    sources.observe(1, None, Some(externals.into()));
    sources.select(1, &fallback);
    assert_eq!(source_ids(sources), vec!["last".to_owned()]);
}
