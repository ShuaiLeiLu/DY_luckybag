use std::time::Duration;

use serde_json::{Value, json};

use crate::{Reply, Workspace};

const SETTINGS_PATH: &str = "/api/notifications/sounds/get";

#[derive(Clone, Copy)]
pub(crate) enum Sound {
    Win,
    Error,
}

impl Sound {
    fn key(self) -> &'static str {
        match self {
            Self::Win => "playWinSound",
            Self::Error => "playErrorSound",
        }
    }
}

pub(crate) async fn notify(workspace: &Workspace, generation: u64, sound: Sound) {
    if enabled_for_session(workspace, generation, sound).await {
        play(sound);
    }
}

async fn enabled_for_session(workspace: &Workspace, generation: u64, sound: Sound) -> bool {
    let reply = workspace
        .send(
            SETTINGS_PATH,
            &json!({}),
            Duration::from_secs(2),
            Some(generation),
        )
        .await;
    enabled(&reply, sound)
        && workspace
            .session_generation()
            .is_ok_and(|current| current == generation)
}

fn enabled(reply: &Reply, sound: Sound) -> bool {
    reply.code == 200
        && reply.data.as_object().is_some_and(|settings| {
            settings.get(sound.key()).and_then(Value::as_bool) == Some(true)
                && settings
                    .values()
                    .all(|value| value.is_null() || value.is_boolean())
        })
}

#[cfg(target_os = "windows")]
fn play(sound: Sound) {
    use windows_sys::Win32::{
        System::Diagnostics::Debug::MessageBeep,
        UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_ICONWARNING},
    };

    let icon = match sound {
        Sound::Win => MB_ICONINFORMATION,
        Sound::Error => MB_ICONWARNING,
    };
    unsafe { MessageBeep(icon) };
}

#[cfg(not(target_os = "windows"))]
fn play(_: Sound) {}

#[cfg(test)]
mod tests;
