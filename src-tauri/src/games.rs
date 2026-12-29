//! Live data from games. CS2 and Dota 2 post to a small listener on this PC; League is asked.
//! Both are the games' own supported features.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use clipcore::events::{self, League, Valve};
use clipcore::settings::Settings;
use serde_json::Value;

use crate::daemon::{Daemon, Msg};
use crate::platform;

const PORT: u16 = 47632;
const CONFIG: &str = "gamestate_integration_clutch.cfg";
static LISTENING: AtomicBool = AtomicBool::new(false);

/// Keeps other programs on this PC from faking a kill.
fn token(daemon: &Daemon) -> String {
    let path = daemon.data.join("game-token");
    if let Ok(kept) = fs::read_to_string(&path) {
        if kept.len() == 32 {
            return kept;
        }
    }
    // Each RandomState is seeded from the system's random source.
    let fresh: String = (0..2).map(|_| format!("{:016x}", RandomState::new().build_hasher().finish())).collect();
    let _ = fs::write(&path, &fresh);
    fresh
}

/// The folder a game reads its integration file from, wherever Steam put the game.
fn config_folder(game: &str) -> Result<PathBuf, String> {
    let (title, folder, inside, sub) = match game {
        "cs2" => ("CS2", "Counter-Strike Global Offensive", "game/csgo/cfg", ""),
        "dota" => ("Dota 2", "dota 2 beta", "game/dota/cfg", "gamestate_integration"),
        _ => return Err("Unknown game".into()),
    };
    let steam = platform::steam_folder().ok_or("Steam was not found on this PC")?;
    let mut libraries = vec![steam.clone()];
    if let Ok(list) = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
        libraries.extend(events::steam_libraries(&list));
    }
    libraries.iter()
        .map(|l| l.join("steamapps/common").join(folder).join(inside))
        .find(|cfg| cfg.is_dir())
        .map(|cfg| if sub.is_empty() { cfg } else { cfg.join(sub) })
        .ok_or_else(|| format!("{title} was not found in your Steam libraries"))
}

/// Adds or removes the one file Clutch puts in a game's folder.
pub fn connect(daemon: &Daemon, game: &str, on: bool) -> Result<(), String> {
    if !on {
        if let Ok(folder) = config_folder(game) {
            let _ = fs::remove_file(folder.join(CONFIG));
        }
        return Ok(());
    }
    let folder = config_folder(game)?;
    listen(daemon)?;
    write(&folder, &events::integration_config(PORT, &token(daemon))).map_err(|e| format!("The game folder could not be written: {e}"))
}

fn write(folder: &Path, text: &str) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join(CONFIG), text)
}

/// The listener needs the daemon for longer than one call, so it is kept here once started.
static DAEMON: std::sync::OnceLock<Arc<Daemon>> = std::sync::OnceLock::new();

fn listen(daemon: &Daemon) -> Result<(), String> {
    if LISTENING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let server = TcpListener::bind(("127.0.0.1", PORT)).map_err(|e| {
        LISTENING.store(false, Ordering::SeqCst);
        format!("Another program is using the port Clutch listens on: {e}")
    })?;
    let token = token(daemon);
    std::thread::spawn(move || {
        let mut state = Valve::default();
        for stream in server.incoming().flatten() {
            let Some(post) = read_post(stream) else { continue };
            if post["auth"]["token"] != token.as_str() {
                continue;
            }
            let Some((exe, moments)) = state.read(&post) else { continue };
            let Some(daemon) = DAEMON.get() else { continue };
            for moment in moments {
                daemon.send(Msg::Moment { exe, moment });
            }
        }
    });
    Ok(())
}

/// Reads one small JSON post and answers it. Anything large or slow is dropped.
fn read_post(mut stream: TcpStream) -> Option<Value> {
    stream.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(500))).ok()?;
    let started = Instant::now();
    let (mut data, mut chunk) = (Vec::new(), [0u8; 4096]);
    loop {
        let got = stream.read(&mut chunk).ok()?;
        if got == 0 || data.len() + got > 256 * 1024 || started.elapsed() > Duration::from_secs(2) {
            return None;
        }
        data.extend_from_slice(&chunk[..got]);
        let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&data[..end]).to_lowercase();
        if !head.starts_with("post ") {
            return None;
        }
        let length: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok())?;
        if length > 256 * 1024 {
            return None;
        }
        if data.len() >= end + 4 + length {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return serde_json::from_slice(&data[end + 4..end + 4 + length]).ok();
        }
    }
}

/// League answers on this PC only, with a certificate it signed itself.
fn ask_league(client: &reqwest::blocking::Client, what: &str) -> Option<Value> {
    let answer = client.get(format!("https://127.0.0.1:2999/liveclientdata/{what}")).send().ok()?.error_for_status().ok()?;
    serde_json::from_slice(&answer.bytes().ok()?).ok()
}

fn watch_league(daemon: Arc<Daemon>) {
    std::thread::spawn(move || {
        let mut client = None;
        let (mut match_state, mut me) = (League::default(), String::new());
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let playing = daemon.settings.lock().unwrap().auto_league
                && daemon.status.lock().unwrap().recording
                && daemon.recorded_exe.lock().unwrap().eq_ignore_ascii_case(events::LEAGUE_EXE);
            if !playing {
                continue;
            }
            if client.is_none() {
                client = reqwest::blocking::Client::builder()
                    .tls_danger_accept_invalid_certs(true)
                    .no_proxy()
                    .timeout(Duration::from_millis(800))
                    .build()
                    .ok();
            }
            let Some(http) = &client else { continue };
            let Some(events) = ask_league(http, "eventdata") else {
                // Between matches nothing answers.
                match_state.reset();
                me.clear();
                continue;
            };
            if me.is_empty() {
                me = ask_league(http, "activeplayername").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
            }
            if me.is_empty() {
                continue;
            }
            for moment in match_state.read(&events, &me) {
                daemon.send(Msg::Moment { exe: events::LEAGUE_EXE, moment });
            }
        }
    });
}

pub fn start(daemon: Arc<Daemon>) {
    let _ = DAEMON.set(daemon.clone());
    let settings: Settings = daemon.settings.lock().unwrap().clone();
    // Written again each start, in case the game was moved or reinstalled.
    for (game, on) in [("cs2", settings.auto_cs2), ("dota", settings.auto_dota)] {
        if on {
            let _ = connect(&daemon, game, true);
        }
    }
    watch_league(daemon);
}
