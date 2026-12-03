use std::{net::SocketAddrV4, sync::Arc};

use crate::browser::{
    Pool, Runtime,
    tests::{FIRST, SECOND},
};

use super::*;

fn workspace(local: bool) -> Workspace {
    let address: SocketAddrV4 = "127.0.0.1:1".parse().unwrap();
    let mut workspace = Workspace::connect(address, String::new()).unwrap();
    workspace.browsers = Arc::new(Pool {
        runtime: local.then(|| Runtime::local(std::env::temp_dir())),
        ..Pool::default()
    });
    workspace
}

fn source_ids(sources: ScheduledSources) -> Vec<(&'static str, String)> {
    sources
        .into_targets()
        .into_iter()
        .map(|source| match source.profile {
            Profile::Local(id) => ("local", id),
            Profile::BitBrowser(id) => ("external", id),
        })
        .collect()
}

#[test]
fn scheduled_targets_validate_profile_and_keep_external_windows_without_local_storage() {
    let remote = workspace(false);
    let external = scheduled_account(&remote, 17, "../../invalid", " provider ", 4).unwrap();
    assert_eq!(external.window.id, 17);
    assert_eq!(external.window.seq, 4);
    assert!(matches!(external.profile, Profile::BitBrowser(id) if id == "provider"));
    assert!(scheduled_account(&remote, 17, FIRST, " \t", 4).is_none());
    assert!(scheduled_account(&remote, 0, FIRST, "provider", 4).is_none());

    let installed = workspace(true);
    for invalid in ["", "../profile", "AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA"] {
        assert!(scheduled_account(&installed, 17, invalid, "", 4).is_none());
    }
    let local = scheduled_account(&installed, 17, FIRST, "", 9).unwrap();
    assert_eq!(local.window.seq, 9);
    assert!(matches!(local.profile, Profile::Local(id) if id == FIRST));
    assert_eq!(
        scheduled_account(&installed, 18, FIRST, "", i64::MAX)
            .unwrap()
            .window
            .seq,
        0
    );
}

#[test]
fn collection_pairs_sources_by_position_and_consumes_the_list_once() {
    let workspace = workspace(true);
    let profiles =
        [FIRST, SECOND, "invalid", FIRST, SECOND, FIRST, "../profile"].map(str::to_owned);
    let externals = [" provider-a ", "", "provider-b", "provider-a"].map(str::to_owned);
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, Some(profiles.into()), Some(externals.into()));

    let default = scheduled_account(&workspace, 1, FIRST, "unlisted", 1).unwrap();
    sources.select(1, &default);
    sources.select(1, &default);
    let shared = scheduled_account(&workspace, 2, SECOND, "", 2).unwrap();
    sources.select(2, &shared);
    let additional = scheduled_account(&workspace, 3, SECOND, "fallback", 3).unwrap();
    sources.select(2, &additional);
    assert_eq!(
        source_ids(sources),
        [
            ("external", "provider-a".into()),
            ("local", SECOND.into()),
            ("external", "provider-b".into()),
            ("local", FIRST.into()),
            ("external", "fallback".into()),
        ],
    );
}

#[test]
fn absent_profile_list_falls_back_but_an_explicit_empty_list_does_not() {
    let workspace = workspace(true);
    let externals = ["unused".into()];
    let fallback = scheduled_account(&workspace, 1, FIRST, "fallback", 1).unwrap();
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, Some(vec![]), Some(externals.clone().into()));
    sources.observe(1, None, None);
    sources.select(1, &fallback);
    assert!(source_ids(sources).is_empty());

    let local = scheduled_account(&workspace, 2, SECOND, "", 2).unwrap();
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, None, Some(externals.into()));
    sources.select(1, &fallback);
    sources.select(2, &local);
    assert_eq!(
        source_ids(sources),
        [("external", "fallback".into()), ("local", SECOND.into())],
    );
}

#[test]
fn collection_uses_valid_external_sources_when_local_storage_is_unavailable() {
    let workspace = workspace(false);
    let profiles = [FIRST.into(), SECOND.into()];
    let externals = ["".into(), "last".into(), "without-paired-profile".into()];
    let replaced = ["replace".into()];
    let fallback = scheduled_account(&workspace, 1, FIRST, "fallback", 1).unwrap();
    let mut sources = ScheduledSources::new(&workspace);
    sources.observe(1, None, Some(replaced.into()));
    sources.observe(1, Some(profiles.into()), None);
    sources.observe(1, None, Some(externals.into()));
    sources.select(1, &fallback);
    assert_eq!(source_ids(sources), [("external", "last".into())]);
}
