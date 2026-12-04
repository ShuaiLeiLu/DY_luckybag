use std::collections::{HashMap, HashSet};

use super::{AccountTarget, Profile, Window, Workspace};

pub(crate) fn scheduled_account(
    _workspace: &Workspace,
    window_id: i64,
    _profile_id: &str,
    external_id: &str,
    seq: i64,
) -> Option<AccountTarget> {
    if window_id <= 0 {
        return None;
    }
    let profile = profile(external_id)?;
    Some(AccountTarget {
        profile,
        window: Window {
            id: window_id,
            seq: i32::try_from(seq).unwrap_or_default(),
        },
    })
}

fn profile(external_id: &str) -> Option<Profile> {
    let external_id = external_id.trim();
    (!external_id.is_empty()).then(|| Profile(external_id.into()))
}

#[derive(Default)]
struct RunSources {
    profiles: Option<Vec<String>>,
    externals: Vec<String>,
}

pub(crate) struct ScheduledSources {
    runs: HashMap<i64, RunSources>,
    seen: HashSet<Profile>,
    targets: Vec<AccountTarget>,
}

impl ScheduledSources {
    pub(crate) fn new(_workspace: &Workspace) -> Self {
        Self {
            runs: HashMap::new(),
            seen: HashSet::new(),
            targets: Vec::new(),
        }
    }

    pub(crate) fn observe(
        &mut self,
        run_id: i64,
        profile_ids: Option<Vec<String>>,
        external_ids: Option<Vec<String>>,
    ) {
        if profile_ids.is_none() && external_ids.is_none() {
            return;
        }
        let run = self.runs.entry(run_id).or_default();
        if let Some(ids) = profile_ids {
            run.profiles = Some(ids);
        }
        if let Some(ids) = external_ids {
            run.externals = ids;
        }
    }

    pub(crate) fn select(&mut self, run_id: i64, fallback: &AccountTarget) {
        if let Some(run) = self.runs.get_mut(&run_id)
            && let Some(profiles) = run.profiles.as_mut()
        {
            // The API sends the full list once per run. An empty list still suppresses fallback.
            let profiles = std::mem::take(profiles);
            let externals = std::mem::take(&mut run.externals);
            for (index, _) in profiles.iter().enumerate() {
                let external_id = externals.get(index).map_or("", String::as_str);
                if let Some(source) = profile(external_id) {
                    self.push(source, Window { id: 0, seq: 0 });
                }
            }
            return;
        }
        self.push(fallback.profile.clone(), fallback.window);
    }

    fn push(&mut self, profile: Profile, window: Window) {
        if self.seen.insert(profile.clone()) {
            self.targets.push(AccountTarget { profile, window });
        }
    }

    pub(crate) fn into_targets(self) -> Vec<AccountTarget> {
        self.targets
    }
}

#[cfg(test)]
mod tests;
