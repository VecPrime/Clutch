//! Global hotkeys. All of them read the same replay buffer.

use std::sync::{Arc, Mutex};

use clipcore::settings::Settings;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::daemon::{Daemon, Msg};

static PROBLEMS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn problems() -> Vec<String> {
    PROBLEMS.lock().unwrap().clone()
}

/// Lets go of every key, so a box in Settings can hear the one being chosen.
pub fn suspend(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
}

/// Replaces all bindings, and reports those another program already owns.
pub fn register(app: &AppHandle, settings: &Settings) -> Vec<String> {
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let keys = &settings.hotkeys;
    let mut failed = Vec::new();
    for (combo, which) in [(&keys.short, 0), (&keys.long, 1), (&keys.record, 2), (&keys.marker, 3)] {
        if combo.is_empty() {
            continue;
        }
        let done = shortcuts.on_shortcut(combo.as_str(), move |app, _, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            let daemon = app.state::<Arc<Daemon>>();
            let s = daemon.settings.lock().unwrap().clone();
            daemon.send(match which {
                0 => Msg::Save { seconds: s.short_secs },
                1 => Msg::Save { seconds: s.long_secs },
                2 => Msg::ToggleRecord,
                _ => Msg::Marker,
            });
        });
        if done.is_err() {
            failed.push(combo.clone());
        }
    }
    *PROBLEMS.lock().unwrap() = failed.clone();
    failed
}
