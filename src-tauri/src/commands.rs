//! What the window can ask of the background recorder.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clipcore::export::{self, Area, Info, Layout};
use clipcore::library::{self, Clip};
use clipcore::settings::{Codec, Encoder, Settings};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::daemon::{Daemon, Msg, Recap, Status};
use crate::platform;

type App<'a> = State<'a, Arc<Daemon>>;

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// The window may only touch files inside the clips folder.
fn inside(daemon: &Daemon, path: &str) -> Result<PathBuf, String> {
    let file = std::fs::canonicalize(path).map_err(|_| "That clip no longer exists".to_string())?;
    let root = std::fs::canonicalize(daemon.folder()).map_err(|e| e.to_string())?;
    if file.starts_with(root) {
        Ok(PathBuf::from(path))
    } else {
        Err("That file is outside the clips folder".into())
    }
}

fn cache(daemon: &Daemon) -> PathBuf {
    daemon.data.join("cache")
}

/// Changes when the file does, so a stale picture is never shown.
fn stem_for(path: &Path) -> String {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    if let Ok(m) = path.metadata() {
        m.len().hash(&mut h);
        m.modified().ok().hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    settings: Settings,
    status: Status,
    caps: Option<HashMap<Encoder, Vec<Codec>>>,
    version: String,
    autostart: bool,
    hotkey_problems: Vec<String>,
}

#[tauri::command]
pub fn boot(app: AppHandle, daemon: App) -> Boot {
    use tauri_plugin_autostart::ManagerExt;
    Boot {
        settings: daemon.settings.lock().unwrap().clone(),
        status: daemon.status.lock().unwrap().clone(),
        caps: daemon.caps.get().cloned(),
        version: app.package_info().version.to_string(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        hotkey_problems: crate::hotkeys::problems(),
    }
}

/// Called once the interface has drawn, so the window never flashes white.
#[tauri::command]
pub fn ready(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
pub fn save_settings(app: AppHandle, daemon: App, settings: Settings) -> Result<Vec<String>, String> {
    daemon.save_settings(settings)?;
    let saved = daemon.settings.lock().unwrap().clone();
    let _ = app.asset_protocol_scope().allow_directory(&saved.folder, true);
    Ok(crate::hotkeys::register(&app, &saved))
}

/// Off while a new hotkey is being typed, then back on with whatever is saved.
#[tauri::command]
pub fn listen_hotkeys(app: AppHandle, daemon: App, on: bool) {
    if on {
        let saved = daemon.settings.lock().unwrap().clone();
        crate::hotkeys::register(&app, &saved);
    } else {
        crate::hotkeys::suspend(&app);
    }
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    if on { launcher.enable() } else { launcher.disable() }.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn action(daemon: App, name: String) {
    let s = daemon.settings.lock().unwrap().clone();
    daemon.send(match name.as_str() {
        "short" => Msg::Save { seconds: s.short_secs },
        "long" => Msg::Save { seconds: s.long_secs },
        "record" => Msg::ToggleRecord,
        "marker" => Msg::Marker,
        "pause" => Msg::TogglePause,
        _ => Msg::Refresh,
    });
}

#[tauri::command]
pub async fn microphones() -> Result<Vec<String>, String> {
    blocking(|| Ok(platform::microphones())).await
}

#[tauri::command]
pub async fn running_apps() -> Result<Vec<String>, String> {
    blocking(|| Ok(platform::running_apps())).await
}

#[tauri::command]
pub async fn list_clips(daemon: App<'_>) -> Result<Vec<Clip>, String> {
    let folder = daemon.folder();
    blocking(move || Ok(library::scan(&folder))).await
}

/// Made only when a card scrolls into view, then kept.
#[tauri::command]
pub async fn card_picture(daemon: App<'_>, path: String) -> Result<PathBuf, String> {
    let daemon = daemon.inner().clone();
    blocking(move || {
        let clip = inside(&daemon, &path)?;
        let out = cache(&daemon).join(format!("{}.jpg", stem_for(&clip)));
        if !out.exists() {
            std::fs::create_dir_all(cache(&daemon)).map_err(|e| e.to_string())?;
            if export::preview(&daemon.ffmpeg, &clip, &out, 1.0).is_err() || !out.exists() {
                export::preview(&daemon.ffmpeg, &clip, &out, 0.0)?;
            }
        }
        Ok(out)
    })
    .await
}

#[derive(Serialize)]
pub struct Opened {
    info: Info,
    /// One audio file per track, for live muting and volume.
    audio: Vec<PathBuf>,
}

#[tauri::command]
pub async fn open_clip(daemon: App<'_>, path: String) -> Result<Opened, String> {
    let daemon = daemon.inner().clone();
    blocking(move || {
        let clip = inside(&daemon, &path)?;
        let info = export::probe(&daemon.ffprobe, &clip)?;
        let audio = export::split_tracks(&daemon.ffmpeg, &clip, &cache(&daemon), &stem_for(&clip), info.tracks.len())?;
        Ok(Opened { info, audio })
    })
    .await
}

#[tauri::command]
pub fn set_starred(daemon: App, path: String, starred: bool) -> Result<(), String> {
    let clip = inside(&daemon, &path)?;
    let mut meta = library::read_meta(&clip).unwrap_or_default();
    meta.starred = starred;
    library::write_meta(&clip, &meta).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_clip(daemon: App<'_>, path: String) -> Result<(), String> {
    let daemon = daemon.inner().clone();
    blocking(move || {
        let clip = inside(&daemon, &path)?;
        trash::delete(&clip).map_err(|e| format!("Could not move it to the Recycle Bin: {e}"))?;
        let _ = std::fs::remove_file(library::meta_path(&clip));
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn rename_clip(daemon: App, path: String, name: String) -> Result<PathBuf, String> {
    let clip = inside(&daemon, &path)?;
    library::rename(&clip, &name)
}

#[tauri::command]
pub fn copy_clip(daemon: App, path: String) -> Result<(), String> {
    platform::copy_file(&inside(&daemon, &path)?)
}

#[tauri::command]
pub async fn filmstrip(daemon: App<'_>, path: String) -> Result<PathBuf, String> {
    let daemon = daemon.inner().clone();
    blocking(move || {
        let clip = inside(&daemon, &path)?;
        let out = cache(&daemon).join(format!("{}-strip.jpg", stem_for(&clip)));
        if !out.exists() {
            std::fs::create_dir_all(cache(&daemon)).map_err(|e| e.to_string())?;
            let info = export::probe(&daemon.ffprobe, &clip)?;
            export::filmstrip(&daemon.ffmpeg, &clip, info.duration, &out)?;
        }
        Ok(out)
    })
    .await
}

/// The running meter, if any. Only one is ever open.
static METER: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Also called when the window goes away, so the microphone is never left open.
pub fn stop_meter() {
    if let Some(stop) = METER.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn mic_meter(app: AppHandle, device: Option<String>) {
    stop_meter();
    let Some(device) = device else { return };
    let stop = Arc::new(AtomicBool::new(false));
    *METER.lock().unwrap() = Some(stop.clone());
    platform::mic_meter(device, stop, move |level| {
        let _ = match level {
            Ok(level) => app.emit("mic", level),
            Err(e) => app.emit("mic-error", e),
        };
    });
}

/// Records whatever is on screen for a few seconds, saves it, and opens the saved file to check it.
/// Returns something worth telling the player even though it worked.
#[tauri::command]
pub async fn test_clip(daemon: App<'_>) -> Result<Option<String>, String> {
    let daemon = daemon.inner().clone();
    blocking(move || {
        *daemon.test_until.lock().unwrap() = Some(Instant::now() + Duration::from_secs(45));
        daemon.send(Msg::Refresh);
        std::thread::sleep(Duration::from_secs(7));
        let result = check_test_clip(&daemon);
        *daemon.test_until.lock().unwrap() = None;
        daemon.send(Msg::Refresh);
        result
    })
    .await
}

fn check_test_clip(daemon: &Daemon) -> Result<Option<String>, String> {
    if !daemon.status.lock().unwrap().recording {
        return Err(format!("Recording did not start: {}", daemon.status.lock().unwrap().detail));
    }
    let before = daemon.last_save.lock().unwrap().0;
    daemon.send(Msg::Save { seconds: 5 });
    let asked = Instant::now();
    let saved = loop {
        std::thread::sleep(Duration::from_millis(200));
        let last = daemon.last_save.lock().unwrap().clone();
        if last.0 > before {
            break last.1.map_err(|e| format!("The clip could not be saved: {e}"))?;
        }
        if asked.elapsed() > Duration::from_secs(30) {
            return Err("The clip was not saved".into());
        }
    };
    let info = export::probe(&daemon.ffprobe, &saved).map_err(|e| format!("The saved clip cannot be opened: {e}"))?;
    if info.width == 0 || info.duration < 1.0 {
        return Err("The saved clip has no video in it".into());
    }
    let settings = daemon.settings.lock().unwrap().clone();
    if !(settings.record_game_audio || settings.record_voice || settings.record_mic) {
        return Ok(None);
    }
    if info.tracks.is_empty() {
        return Err("The saved clip has video but no sound".into());
    }
    let silent = export::loudness(&daemon.ffmpeg, &saved, info.tracks.len()).iter().all(|db| *db < -80.0);
    Ok(silent.then(|| "The clip saved, but it is completely silent. If something was playing, check your sound settings.".into()))
}

/// Writes or removes the file that lets CS2 or Dota 2 report kills.
#[tauri::command]
pub async fn connect_game(daemon: App<'_>, game: String, on: bool) -> Result<(), String> {
    let daemon = daemon.inner().clone();
    blocking(move || crate::games::connect(&daemon, &game, on)).await
}

/// Hands over the finished session once.
#[tauri::command]
pub fn take_recap(daemon: App) -> Option<Recap> {
    daemon.recap.lock().unwrap().take()
}

#[derive(Deserialize)]
pub struct Cut {
    path: String,
    start: f64,
    end: f64,
}

/// Joins sections of several clips into one new video.
#[tauri::command]
pub async fn montage(app: AppHandle, daemon: App<'_>, cuts: Vec<Cut>, vertical: Option<Layout>) -> Result<PathBuf, String> {
    let daemon = daemon.inner().clone();
    blocking(move || {
        // Each part is an open input to FFmpeg, and Windows limits how long a command can be.
        if !(2..=30).contains(&cuts.len()) {
            return Err("Pick between 2 and 30 clips".into());
        }
        let mut parts = Vec::new();
        for cut in cuts {
            let input = inside(&daemon, &cut.path)?;
            let info = export::probe(&daemon.ffprobe, &input)?;
            let (start, end) = (cut.start.max(0.0), cut.end.min(info.duration));
            if end - start < 0.2 {
                return Err("One of the sections is too short".into());
            }
            parts.push(export::Part { input, start, end, tracks: info.tracks.len() });
        }
        let out = library::new_clip_path(&daemon.folder(), "Montage").map_err(|e| e.to_string())?;
        let work = cache(&daemon).join(format!("montage-{}", stem_for(&out)));
        let made = export::montage(&daemon.ffmpeg, &parts, vertical, &work, &out);
        if let Err(e) = made {
            let _ = std::fs::remove_file(&out);
            let _ = std::fs::remove_file(library::meta_path(&out));
            return Err(e);
        }
        let duration = parts.iter().map(|p| p.end - p.start).sum();
        // Starred, so the storage limit never throws away something made by hand.
        let _ = library::write_meta(&out, &library::Meta { starred: true, duration, ..Default::default() });
        let _ = app.emit("clips-changed", ());
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn start_benchmark(app: AppHandle, daemon: App<'_>) -> Result<(), String> {
    let daemon = daemon.inner().clone();
    blocking(move || crate::bench::start(app, daemon)).await
}

#[tauri::command]
pub fn last_benchmark(daemon: App) -> Option<crate::bench::Report> {
    crate::bench::last(&daemon)
}

#[tauri::command]
pub fn reveal(daemon: App, path: Option<String>) -> Result<(), String> {
    let (target, select) = match path {
        Some(p) => (inside(&daemon, &p)?, true),
        None => (daemon.folder(), false),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut explorer = std::process::Command::new("explorer.exe");
        if select {
            explorer.raw_arg(format!("/select,\"{}\"", target.display()));
        } else {
            explorer.arg(&target);
        }
        explorer.spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    let _ = (target, select);
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    path: String,
    kind: String,
    start: f64,
    end: f64,
    volumes: Vec<f32>,
    limit_mb: f64,
    layout: Layout,
    facecam: Area,
}

/// `clip.mp4` to `clip_trim.mp4`, never over an existing file.
fn beside(clip: &Path, suffix: &str, ext: &str) -> PathBuf {
    let stem = clip.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem}_{suffix}.{ext}") } else { format!("{stem}_{suffix}{n}.{ext}") };
        let path = clip.with_file_name(name);
        if !path.exists() {
            return path;
        }
        n += 1;
    }
}

#[tauri::command]
pub async fn export_clip(app: AppHandle, daemon: App<'_>, job: Export) -> Result<PathBuf, String> {
    let daemon = daemon.inner().clone();
    blocking(move || {
        let clip = inside(&daemon, &job.path)?;
        let info = export::probe(&daemon.ffprobe, &clip)?;
        let start = job.start.max(0.0);
        let end = job.end.min(info.duration);
        if end - start < 0.2 {
            return Err("Choose a longer section".into());
        }
        let out = match job.kind.as_str() {
            "trim" => {
                let out = beside(&clip, "trim", "mp4");
                clipcore::proc::run(&daemon.ffmpeg, &export::trim_args(&clip, &out, start, end, &job.volumes, info.tracks.len()))?;
                out
            }
            "discord" => {
                let out = beside(&clip, "discord", "mp4");
                export::discord(&daemon.ffmpeg, &clip, &out, start, end, job.limit_mb.clamp(1.0, 500.0), &info, &job.volumes)?;
                out
            }
            "vertical" => {
                let out = beside(&clip, "vertical", "mp4");
                export::vertical(&daemon.ffmpeg, &clip, &out, start, end, job.layout, job.facecam, &info, &job.volumes)?;
                out
            }
            "thumbnail" => export::thumbnail(&daemon.ffmpeg, &clip, start, &beside(&clip, "thumbnail", "png"))?,
            _ => return Err("Unknown export".into()),
        };
        let _ = app.emit("clips-changed", ());
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    Ok(update.map(|u| u.version))
}

#[tauri::command]
pub async fn install_update(app: AppHandle, daemon: App<'_>) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    if daemon.status.lock().unwrap().manual {
        return Err("Stop the recording first".into());
    }
    let Some(update) = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())? else { return Ok(()) };
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    // The recorder's FFmpeg must be closed before the installer can replace it.
    crate::shut_down(&daemon);
    // On Windows a successful install ends this process. If it fails, restart to record again.
    if let Err(e) = update.install(bytes) {
        eprintln!("update: {e}");
    }
    app.restart();
}
