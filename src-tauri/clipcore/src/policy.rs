//! Decides whether the encoder should be running, and on what.

use crate::settings::Settings;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub handle: u64,
    pub pid: u32,
    pub exe: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub minimized: bool,
    pub protected: bool,
}

#[derive(Default, Clone, Debug)]
pub struct Conditions {
    pub window: Option<Window>,
    pub on_battery: bool,
    pub editor_busy: bool,
    pub paused_by_user: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    Game(Window),
    Desktop,
    Paused(&'static str),
}

/// Parts of Windows, and this app, that can fill the screen but are never a game.
const NEVER_GAMES: [&str; 6] = ["clutch.exe", "explorer.exe", "LockApp.exe", "SearchHost.exe", "ShellExperienceHost.exe", "StartMenuExperienceHost.exe"];

pub fn decide(settings: &Settings, c: &Conditions) -> Decision {
    if c.paused_by_user {
        return Decision::Paused("Paused by you");
    }
    if c.on_battery && settings.pause_on_battery {
        return Decision::Paused("Running on battery");
    }
    if c.editor_busy && settings.pause_while_editing {
        return Decision::Paused("An editor is rendering");
    }
    let has = |list: &[String], exe: &str| list.iter().any(|x| x.eq_ignore_ascii_case(exe));
    if let Some(w) = &c.window {
        let listed = has(&settings.games, &w.exe) || settings.profiles.iter().any(|p| p.exe.eq_ignore_ascii_case(&w.exe));
        let system = NEVER_GAMES.iter().any(|x| x.eq_ignore_ascii_case(&w.exe));
        if !system && (listed || (w.fullscreen && !has(&settings.excluded_apps, &w.exe))) {
            if w.minimized {
                return Decision::Paused("The game is minimised");
            }
            if w.protected && settings.pause_protected {
                return Decision::Paused("This window blocks capture");
            }
            return Decision::Game(w.clone());
        }
    }
    if settings.record_desktop {
        Decision::Desktop
    } else {
        Decision::Paused("Waiting for a game")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(exe: &str, fullscreen: bool) -> Conditions {
        Conditions { window: Some(Window { exe: exe.into(), fullscreen, ..Default::default() }), ..Default::default() }
    }

    #[test]
    fn fullscreen_games_and_listed_apps_record() {
        let mut s = Settings::default();
        assert!(matches!(decide(&s, &window("cs2.exe", true)), Decision::Game(_)));
        assert!(matches!(decide(&s, &window("CHROME.exe", true)), Decision::Paused(_)));
        assert!(matches!(decide(&s, &window("game.exe", false)), Decision::Paused(_)));
        s.games.push("game.exe".into());
        assert!(matches!(decide(&s, &window("game.exe", false)), Decision::Game(_)));
        s.record_desktop = true;
        assert_eq!(decide(&s, &window("notepad.exe", false)), Decision::Desktop);
    }

    #[test]
    fn battery_beats_everything() {
        let c = Conditions { on_battery: true, ..window("cs2.exe", true) };
        assert_eq!(decide(&Settings::default(), &c), Decision::Paused("Running on battery"));
    }
}
