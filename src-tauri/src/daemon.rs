//! The background recorder. It runs whether or not a window exists.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use clipcore::audio::{Timeline, TRACKS};
use clipcore::clock::now_us;
use clipcore::events::Moment;
use clipcore::export::{self, Job};
use clipcore::ffargs::{self, Source};
use clipcore::library::{self, Meta};
use clipcore::policy::{self, Conditions, Decision, Window};
use clipcore::ring::{self, Ring, Segment};
use clipcore::session::{Recording, Session, Shared};
use clipcore::settings::{BufferMode, Codec, Encoder, Settings, Video};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::platform::{self, AudioCapture, AudioPlan};

const CHIME: &[u8] = include_bytes!("../chime.wav");
const ERROR_SOUND: &[u8] = include_bytes!("../error.wav");
/// A kill is saved once nothing else has happened for this long, so a streak becomes one clip.
const QUIET: Duration = Duration::from_secs(8);
/// A streak is saved by now even if it is still going.
const LONGEST_STREAK: Duration = Duration::from_secs(45);
/// How long a game may be out of focus before the encoder is shut down.
const GRACE: Duration = Duration::from_secs(4);
/// How long a paused buffer is kept before its memory is returned.
const KEEP_IDLE: Duration = Duration::from_secs(600);
const EDITORS: [&str; 6] = ["Adobe Premiere Pro.exe", "AfterFX.exe", "Adobe Media Encoder.exe", "Resolve.exe", "blender.exe", "CapCut.exe"];

pub enum Msg {
    Refresh,
    Save { seconds: u32 },
    ToggleRecord,
    Marker,
    /// A game reported a kill or a win.
    Moment { exe: &'static str, moment: Moment },
    TogglePause,
    Ended { id: u32, errors: String },
    Quit(Sender<()>),
}

#[derive(Serialize, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub recording: bool,
    pub manual: bool,
    pub paused_by_user: bool,
    pub detail: String,
    pub game: String,
    pub encoder: String,
    pub buffered_secs: u32,
}

#[derive(Serialize, Clone)]
pub struct Recap {
    pub game: String,
    pub paths: Vec<String>,
}

pub struct Daemon {
    pub settings: Mutex<Settings>,
    pub status: Mutex<Status>,
    /// Which codecs each hardware encoder managed to run; filled in shortly after start.
    pub caps: OnceLock<HashMap<Encoder, Vec<Codec>>>,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub data: PathBuf,
    /// While set and in the future, the desktop is recorded for the test clip.
    pub test_until: Mutex<Option<Instant>>,
    /// Set while the benchmark measures the game without recording.
    pub bench_hold: std::sync::atomic::AtomicBool,
    /// The encoder's process, for the benchmark.
    pub encoder_pid: AtomicU32,
    /// The program being recorded now.
    pub recorded_exe: Mutex<String>,
    /// Counts finished saves and keeps how the last one went, so the test clip can check it.
    pub last_save: Mutex<(u64, Result<PathBuf, String>)>,
    /// Saves still being written.
    saving: AtomicU32,
    /// The clips of a session that just ended, waiting for the window to show them.
    pub recap: Mutex<Option<Recap>>,
    tx: Sender<Msg>,
}

impl Daemon {
    pub fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
    }

    pub fn folder(&self) -> PathBuf {
        PathBuf::from(&self.settings.lock().unwrap().folder)
    }

    fn settings_path(&self) -> PathBuf {
        self.data.join("settings.json")
    }

    pub fn save_settings(&self, mut next: Settings) -> Result<(), String> {
        next.clamp();
        if next.folder.trim().is_empty() {
            return Err("Choose a folder for your clips".into());
        }
        fs::create_dir_all(&next.folder).map_err(|e| format!("That folder cannot be used: {e}"))?;
        let text = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        // Written beside, then swapped in, so a crash cannot leave half a file.
        let temp = self.settings_path().with_extension("tmp");
        fs::write(&temp, text).and_then(|()| fs::rename(&temp, self.settings_path())).map_err(|e| e.to_string())?;
        *self.settings.lock().unwrap() = next;
        self.send(Msg::Refresh);
        Ok(())
    }
}

fn sidecar(name: &str) -> PathBuf {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(&file)));
    match beside {
        Some(p) if p.exists() => p,
        _ => PathBuf::from(file),
    }
}

pub fn start(app: &AppHandle) -> Result<Arc<Daemon>, Box<dyn std::error::Error>> {
    let data = app.path().app_local_data_dir()?;
    fs::create_dir_all(&data)?;
    let mut settings: Settings = fs::read(data.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if settings.folder.is_empty() {
        let videos = app.path().video_dir().unwrap_or_else(|_| data.clone());
        settings.folder = videos.join("Clutch").to_string_lossy().into_owned();
    }
    settings.clamp();
    let _ = fs::create_dir_all(&settings.folder);

    let (tx, rx) = mpsc::channel();
    let daemon = Arc::new(Daemon {
        settings: Mutex::new(settings),
        status: Mutex::new(Status { detail: "Starting".into(), ..Default::default() }),
        caps: OnceLock::new(),
        ffmpeg: sidecar("ffmpeg"),
        ffprobe: sidecar("ffprobe"),
        data,
        test_until: Mutex::new(None),
        bench_hold: Default::default(),
        encoder_pid: Default::default(),
        recorded_exe: Default::default(),
        last_save: Mutex::new((0, Err("Nothing has been saved yet".into()))),
        saving: Default::default(),
        recap: Default::default(),
        tx: tx.clone(),
    });

    let changed = tx.clone();
    platform::watch_foreground(move || {
        let _ = changed.send(Msg::Refresh);
    });

    let pressed = daemon.clone();
    platform::watch_pad(
        {
            let daemon = daemon.clone();
            move || daemon.settings.lock().unwrap().pad
        },
        move || {
            let seconds = pressed.settings.lock().unwrap().short_secs;
            pressed.send(Msg::Save { seconds });
        },
    );
    crate::games::start(daemon.clone());

    let (app, shared) = (app.clone(), daemon.clone());
    std::thread::spawn(move || {
        recover(&app, &shared);
        detect_encoders(&app, &shared);
        Controller::new(app, shared).run(rx);
    });
    Ok(daemon)
}

/// What the last encoder check found, and what it was found on.
#[derive(Serialize, Deserialize)]
struct Probed {
    on: String,
    caps: HashMap<Encoder, Vec<Codec>>,
}

fn probed_path(daemon: &Daemon) -> PathBuf {
    daemon.data.join("encoders.json")
}

/// Changes with an update of Clutch or FFmpeg, a new graphics card or a new graphics driver.
fn hardware_key(app: &AppHandle, daemon: &Daemon) -> String {
    let ffmpeg = fs::metadata(&daemon.ffmpeg).map(|m| (m.len(), m.modified().ok())).ok();
    format!("{} {ffmpeg:?} {}", app.package_info().version, platform::graphics_signature())
}

/// Testing the encoders runs FFmpeg up to nine times, so the answer is kept until something changes.
fn detect_encoders(app: &AppHandle, daemon: &Daemon) {
    let on = hardware_key(app, daemon);
    let kept = fs::read(probed_path(daemon)).ok().and_then(|b| serde_json::from_slice::<Probed>(&b).ok()).filter(|p| p.on == on);
    let found = kept.map(|p| p.caps).unwrap_or_else(|| {
        let mut found = HashMap::new();
        for encoder in ffargs::HARDWARE {
            let codecs: Vec<Codec> = [Codec::H264, Codec::Hevc, Codec::Av1]
                .into_iter()
                .filter(|c| clipcore::proc::run(&daemon.ffmpeg, &ffargs::probe(encoder, *c)).is_ok())
                .collect();
            if !codecs.is_empty() {
                found.insert(encoder, codecs);
            }
        }
        // Finding nothing may be a passing driver problem, so that is not remembered.
        if !found.is_empty() {
            let kept = Probed { on, caps: found.clone() };
            let _ = fs::write(probed_path(daemon), serde_json::to_vec(&kept).unwrap_or_default());
        }
        found
    });
    let _ = daemon.caps.set(found);
    let _ = app.emit("caps", daemon.caps.get());
}

/// Finishes saves that were interrupted, and rescues what a crash left in the disk buffer.
fn recover(app: &AppHandle, daemon: &Daemon) {
    prune_cache(&daemon.data.join("cache"));
    let pending = daemon.data.join("pending");
    let mut recovered = 0;
    for dir in fs::read_dir(&pending).into_iter().flatten().flatten().map(|e| e.path()) {
        if dir.join("job.json").exists() {
            recovered += usize::from(export::finish(&daemon.ffmpeg, &dir).is_ok());
        } else if dir.join("part0.mkv").exists() {
            // A manual recording that never reached the stop button.
            let Ok(output) = library::new_clip_path(&daemon.folder(), "Recovered") else { continue };
            let job = Job { output, tracks: (0..TRACKS).collect(), denoise: false, meta: Meta::default() };
            if fs::write(dir.join("job.json"), serde_json::to_vec(&job).unwrap_or_default()).is_ok() {
                recovered += usize::from(export::finish(&daemon.ffmpeg, &dir).is_ok());
            }
        }
    }
    let buffer = daemon.data.join("buffer");
    let out = daemon.folder().join("Recovered");
    recovered += ring::recover(&buffer, &out).map_or(0, |f| f.len());
    let _ = fs::remove_dir_all(&buffer);
    if recovered > 0 {
        let _ = app.emit("toast", format!("Recovered {recovered} clip(s) from last time"));
        let _ = app.emit("clips-changed", ());
    }
}

/// What the buffer holds; when this changes, old footage cannot be joined to new.
#[derive(Clone, PartialEq)]
struct Key {
    exe: String,
    video: Video,
    size: (u32, u32),
    mode: BufferMode,
    seconds: u32,
}

struct Buffer {
    key: Key,
    /// What the game is called in the library.
    name: String,
    shared: Arc<Shared>,
    /// When each marker was added, and whether the game added it.
    markers: Vec<(i64, bool)>,
}

/// A game that is open, for the recap once it closes.
struct Playing {
    exe: String,
    name: String,
    since: u64,
}

struct Running {
    id: u32,
    encoder: Encoder,
    session: Session,
    started: Instant,
    plan: AudioPlan,
    convert: bool,
    audio: Option<AudioCapture>,
}

struct Controller {
    app: AppHandle,
    daemon: Arc<Daemon>,
    buffer: Option<Buffer>,
    running: Option<Running>,
    next_id: u32,
    paused_by_user: bool,
    battery: bool,
    editors: HashMap<u32, u64>,
    editor_busy: bool,
    last_sample: Instant,
    lost_focus: Option<Instant>,
    idle_since: Option<Instant>,
    failed: HashSet<Encoder>,
    /// Encoders that only work when handed the captured texture unconverted.
    direct: HashSet<Encoder>,
    voice_pids: Vec<u32>,
    failures: u32,
    retry_at: Option<Instant>,
    problem: Option<String>,
    /// The player has been told that capture stopped.
    outage: bool,
    /// First and latest moment not yet saved.
    streak: Option<(Instant, Instant)>,
    playing: Option<Playing>,
    recap_due: Option<Playing>,
}

impl Controller {
    fn new(app: AppHandle, daemon: Arc<Daemon>) -> Self {
        Controller {
            app, daemon, buffer: None, running: None, next_id: 1, paused_by_user: false, battery: false,
            editors: HashMap::new(), editor_busy: false, last_sample: Instant::now() - Duration::from_secs(60),
            lost_focus: None, idle_since: None, failed: HashSet::new(), direct: HashSet::new(), voice_pids: Vec::new(), failures: 0, retry_at: None, problem: None,
            outage: false, streak: None, playing: None, recap_due: None,
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        loop {
            match rx.recv_timeout(Duration::from_millis(1000)) {
                Ok(Msg::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Ok(Msg::Save { seconds }) => self.save(seconds),
                Ok(Msg::ToggleRecord) => self.toggle_record(),
                Ok(Msg::Marker) => self.marker(),
                Ok(Msg::Moment { exe, moment }) => self.moment(exe, moment),
                Ok(Msg::TogglePause) => self.paused_by_user = !self.paused_by_user,
                Ok(Msg::Ended { id, errors }) => self.ended(id, errors),
                Ok(Msg::Quit(done)) => {
                    self.save_streak(true);
                    self.finish_manual();
                    self.running = None;
                    // Saves under way still read the buffer, so they get a few seconds.
                    let asked = Instant::now();
                    while self.daemon.saving.load(Ordering::SeqCst) > 0 && asked.elapsed() < Duration::from_secs(6) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    self.buffer = None;
                    // Give a save in progress its job file; the remux resumes next start if cut off.
                    let _ = fs::remove_dir_all(self.daemon.data.join("buffer"));
                    let _ = done.send(());
                    return;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            self.sample_system();
            self.save_streak(false);
            self.apply();
            self.check_recovered();
            self.check_recap();
            self.publish();
        }
    }

    fn sample_system(&mut self) {
        if self.last_sample.elapsed() < Duration::from_secs(5) {
            return;
        }
        let elapsed = self.last_sample.elapsed().as_millis() as u64;
        self.last_sample = Instant::now();
        self.battery = platform::on_battery();
        // Only editors that have been in front are watched; using over 80% of a core counts as rendering.
        let mut busy = false;
        self.editors.retain(|pid, last| match platform::cpu_time_ms(*pid) {
            Some(now) => {
                busy |= now.saturating_sub(*last) * 5 > elapsed * 4;
                *last = now;
                true
            }
            None => false,
        });
        self.editor_busy = busy;
        if self.running.is_some() {
            self.find_voice();
        }
        if self.playing.as_ref().is_some_and(|p| !platform::running(&p.exe)) {
            self.save_streak(true);
            self.finish_manual();
            self.recap_due = self.playing.take();
        }
    }

    /// Once a closed game's last clips are written, offers to go through them.
    fn check_recap(&mut self) {
        if self.daemon.saving.load(Ordering::SeqCst) > 0 {
            return;
        }
        let Some(done) = self.recap_due.take() else { return };
        if !self.daemon.settings.lock().unwrap().recap {
            return;
        }
        let paths: Vec<String> = library::scan(&self.daemon.folder()).into_iter()
            .filter(|c| c.ours && c.game == done.name && c.modified >= done.since)
            .map(|c| c.path)
            .collect();
        if paths.is_empty() {
            return;
        }
        *self.daemon.recap.lock().unwrap() = Some(Recap { game: done.name, paths });
        crate::show(&self.app);
        let _ = self.app.emit("recap", ());
    }

    fn moment(&mut self, exe: &str, moment: Moment) {
        let auto_save = self.daemon.settings.lock().unwrap().auto_save;
        let Some(buffer) = self.buffer.as_mut().filter(|b| b.key.exe.eq_ignore_ascii_case(exe)) else { return };
        if self.running.is_none() {
            return;
        }
        buffer.markers.push((now_us(), true));
        if auto_save {
            let now = Instant::now();
            let first = self.streak.map_or(now, |s| s.0);
            self.streak = Some((first, now));
        }
        self.toast(if moment == Moment::Win { "Win marked" } else { "Kill marked" });
    }

    fn save_streak(&mut self, now: bool) {
        let Some((first, latest)) = self.streak else { return };
        if !now && latest.elapsed() < QUIET && first.elapsed() < LONGEST_STREAK {
            return;
        }
        self.streak = None;
        let settings = self.daemon.settings.lock().unwrap().clone();
        // Long enough to show what led up to the first one.
        let seconds = settings.short_secs.max(first.elapsed().as_secs() as u32 + 12).min(settings.buffer_secs);
        self.start_save(seconds, true);
    }

    /// Says when capture is back after the player was told it stopped.
    fn check_recovered(&mut self) {
        // A hung capture is old enough too, so pictures must actually be arriving.
        let flowing = self.buffer.as_ref().is_some_and(|b| now_us() - b.shared.last_video_us.load(Ordering::Relaxed) < 3_000_000);
        if !flowing || !self.running.as_ref().is_some_and(|r| r.started.elapsed() > Duration::from_secs(8)) {
            return;
        }
        self.failures = 0;
        if self.outage {
            self.outage = false;
            self.notify("Recording again");
        }
    }

    /// Tells the player capture stopped, once until it comes back.
    fn lost_capture(&mut self) {
        if !self.outage {
            self.outage = true;
            self.warn("Clutch stopped recording", "Capture stopped. Clutch is trying to restart it.");
        }
    }

    fn find_voice(&mut self) {
        let apps = self.daemon.settings.lock().unwrap().voice_apps.clone();
        self.voice_pids = apps.iter().flat_map(|a| platform::roots(a)).collect();
    }

    fn pick_encoder(&self, wanted: Encoder, codec: Codec) -> Encoder {
        let caps = self.daemon.caps.get();
        let works = |e: &Encoder| !self.failed.contains(e) && caps.and_then(|c| c.get(e)).is_some_and(|c| c.contains(&codec));
        match wanted {
            Encoder::X264 => Encoder::X264,
            Encoder::Auto => ffargs::HARDWARE.into_iter().find(works).unwrap_or(Encoder::X264),
            chosen if works(&chosen) => chosen,
            _ => ffargs::HARDWARE.into_iter().find(works).unwrap_or(Encoder::X264),
        }
    }

    /// Makes what is running match what should be running.
    fn apply(&mut self) {
        let settings = self.daemon.settings.lock().unwrap().clone();
        let window = platform::foreground_window();
        if let Some(w) = window.as_ref().filter(|w| EDITORS.iter().any(|e| w.exe.eq_ignore_ascii_case(e))) {
            self.editors.entry(w.pid).or_insert_with(|| platform::cpu_time_ms(w.pid).unwrap_or(0));
        }
        let mut decision = policy::decide(&settings, &Conditions { window, on_battery: self.battery, editor_busy: self.editor_busy, paused_by_user: self.paused_by_user });
        if self.daemon.test_until.lock().unwrap().is_some_and(|t| Instant::now() < t) && !matches!(decision, Decision::Game(_)) {
            decision = Decision::Desktop;
        }
        if self.daemon.bench_hold.load(Ordering::Relaxed) {
            // Stop only the encoder, so the game stays buffered around the benchmark.
            self.running = None;
            self.problem = Some("Benchmark: recording off".into());
            return;
        }

        let target: Option<(Option<Window>, Source)> = match &decision {
            Decision::Game(w) => Some((Some(w.clone()), platform::window_source(w))),
            Decision::Desktop => Some((None, platform::desktop_source())),
            Decision::Paused(_) => None,
        };

        let Some((window, source)) = target else {
            // A quick alt-tab should not restart the encoder.
            if self.running.is_some() && decision == Decision::Paused("Waiting for a game") {
                if self.lost_focus.get_or_insert_with(Instant::now).elapsed() < GRACE {
                    return;
                }
            }
            self.running = None;
            self.lost_focus = None;
            if let Decision::Paused(reason) = decision {
                self.problem = Some(reason.to_string());
            }
            let idle = self.idle_since.get_or_insert_with(Instant::now).elapsed();
            let manual = self.buffer.as_ref().is_some_and(|b| b.shared.recording.lock().unwrap().is_some());
            if idle > KEEP_IDLE && !manual {
                self.buffer = None;
            }
            return;
        };
        self.lost_focus = None;
        self.idle_since = None;

        let exe = window.as_ref().map(|w| w.exe.clone()).unwrap_or_default();
        let video = settings.video_for(&exe).clone();
        let (width, height) = match source {
            Source::Window { width, height, .. } | Source::Monitor { width, height, .. } | Source::Test { width, height } => (width, height),
        };
        let key = Key { exe: exe.clone(), video: video.clone(), size: ffargs::output_size(width, height, video.height), mode: settings.buffer_mode, seconds: settings.buffer_secs };

        if self.buffer.as_ref().is_none_or(|b| b.key != key) {
            self.save_streak(true);
            self.finish_manual();
            self.running = None;
            self.buffer = None;
            let keep = settings.buffer_secs as i64 * 1_000_000;
            let ring = match settings.buffer_mode {
                BufferMode::Ram => Ring::ram(settings.ring_bytes(&video), keep),
                BufferMode::Disk => {
                    let dir = self.daemon.data.join("buffer");
                    let _ = fs::remove_dir_all(&dir);
                    match Ring::disk(&dir, keep) {
                        Ok(ring) => ring,
                        Err(e) => {
                            self.problem = Some(format!("The disk buffer could not be created: {e}"));
                            self.lost_capture();
                            return;
                        }
                    }
                }
            };
            let name = match &window {
                Some(w) => {
                    // A name typed into the profile wins; the one filled in from the file does not.
                    let own = settings.profiles.iter().find(|p| p.exe.eq_ignore_ascii_case(&w.exe)).map(|p| p.name.clone())
                        .filter(|n| !n.is_empty() && !w.exe.to_lowercase().starts_with(&n.to_lowercase()));
                    library::safe_name(&own.unwrap_or_else(|| clipcore::names::friendly(&w.exe, &w.title)))
                }
                None => "Desktop".into(),
            };
            self.buffer = Some(Buffer { name, key: key.clone(), shared: Shared::new(ring, Timeline::new(settings.buffer_secs)), markers: Vec::new() });
            self.failures = 0;
            self.outage = false;
        }
        let buffer = self.buffer.as_ref().unwrap();
        // Also true when a game is reopened while its buffer is still held.
        if let Some(w) = &window {
            if self.playing.as_ref().is_none_or(|p| !p.exe.eq_ignore_ascii_case(&w.exe)) {
                let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                self.playing = Some(Playing { exe: w.exe.clone(), name: buffer.name.clone(), since });
            }
        }
        let shared = buffer.shared.clone();

        let encoder = self.pick_encoder(settings.encoder, video.codec);
        let convert = !self.direct.contains(&encoder);
        if self.running.is_none() {
            self.find_voice();
        }
        let mut plan = AudioPlan {
            game_pid: window.as_ref().map(|w| w.pid),
            leave_out: None,
            game: settings.record_game_audio,
            voice_apps: if settings.record_voice {
                settings.voice_apps.iter().filter(|a| !settings.excluded_apps.iter().any(|x| x.eq_ignore_ascii_case(a))).cloned().collect()
            } else {
                Vec::new()
            },
            voice_pids: if settings.record_voice { self.voice_pids.clone() } else { Vec::new() },
            mic: settings.record_mic,
            mic_device: settings.mic_device.clone(),
            push_to_talk: settings.push_to_talk.clone(),
        };

        // Listing every window is only worth doing when audio is about to start, not every second.
        let left_out = || window.is_none().then(|| platform::running_apps().into_iter().find(|a| settings.excluded_apps.iter().any(|x| x.eq_ignore_ascii_case(a) && !x.eq_ignore_ascii_case("explorer.exe")))).flatten();

        if let Some(r) = &mut self.running {
            // Games render constantly, so silence this long means capture has hung.
            let stalled = window.is_some() && now_us() - shared.last_video_us.load(Ordering::Relaxed) > 15_000_000;
            if r.encoder == encoder && r.convert == convert && !stalled {
                // Audio can change without touching the video. The desktop's left-out app is
                // chosen once, so rechecking it must not restart anything.
                if (AudioPlan { leave_out: None, ..r.plan.clone() }) != (AudioPlan { leave_out: None, ..plan.clone() }) {
                    r.audio = None;
                    plan.leave_out = left_out();
                    r.audio = Some(platform::start_audio(plan.clone(), shared));
                    r.plan = plan;
                }
                return;
            }
            self.running = None;
            if stalled {
                self.failures += 1;
                if self.failures >= 2 {
                    self.lost_capture();
                }
            }
        }
        if self.retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }

        let id = self.next_id;
        self.next_id += 1;
        let tx = self.daemon.tx.clone();
        let args = ffargs::capture(&source, encoder, &video, convert);
        match Session::start(&self.daemon.ffmpeg, &args, id, shared.clone(), move |errors| {
            let _ = tx.send(Msg::Ended { id, errors });
        }) {
            Ok(session) => {
                platform::yield_to_game(session.pid);
                plan.leave_out = left_out();
                let audio = platform::start_audio(plan.clone(), shared);
                self.problem = None;
                self.running = Some(Running { id, encoder, session, started: Instant::now(), plan, convert, audio: Some(audio) });
            }
            Err(e) => {
                self.problem = Some(format!("The recorder could not start: {e}"));
                self.retry_at = Some(Instant::now() + Duration::from_secs(10));
                self.lost_capture();
            }
        }
    }

    /// The encoder stopped by itself: a driver reset, a mode change, or a fault. Buffered footage
    /// stays where it is and a new session is started after a short wait.
    fn ended(&mut self, id: u32, errors: String) {
        if self.running.as_ref().is_none_or(|r| r.id != id) {
            return;
        }
        let Some(run) = self.running.take() else { return };
        let quick = run.started.elapsed() < Duration::from_secs(8);
        self.failures = if quick { self.failures + 1 } else { 1 };
        // Three quick deaths mean this way does not work here: first try without the colour
        // conversion, then the next encoder.
        if self.failures >= 3 && run.encoder != Encoder::X264 {
            if run.convert {
                self.direct.insert(run.encoder);
            } else {
                self.failed.insert(run.encoder);
                // What the last check found no longer holds.
                let _ = fs::remove_file(probed_path(&self.daemon));
            }
            self.failures = 0;
        }
        self.retry_at = Some(Instant::now() + Duration::from_secs(1 << self.failures.min(4)));
        let line = errors.lines().last().unwrap_or("The window may have closed").to_string();
        self.problem = Some(format!("Restarting capture: {line}"));
        let _ = fs::write(self.daemon.data.join("last-capture-error.txt"), errors);
        run.session.stop();
        if self.failures >= 2 || self.failed.contains(&run.encoder) {
            self.lost_capture();
        }
    }

    fn toast(&self, text: impl Into<String>) {
        let _ = self.app.emit("toast", text.into());
    }

    /// A confirmation, in the window and over the game.
    fn notify(&self, text: &str) {
        self.toast(text);
        if self.daemon.settings.lock().unwrap().popup {
            platform::popup(text);
        }
    }

    /// Something did not happen. Seen over the game and heard, so nobody plays on thinking it did.
    fn warn(&self, short: &str, long: &str) {
        self.toast(long);
        let settings = self.daemon.settings.lock().unwrap();
        if settings.popup {
            platform::popup(short);
        }
        if settings.chime {
            platform::play_sound(ERROR_SOUND);
        }
    }

    fn marker(&mut self) {
        match self.buffer.as_mut() {
            Some(b) if self.running.is_some() => {
                b.markers.push((now_us(), false));
                self.notify("Marker added");
            }
            _ => self.warn("No marker: not recording", "Nothing is being recorded"),
        }
    }

    fn save(&mut self, seconds: u32) {
        if self.buffer.is_none() {
            return self.warn("Nothing to save yet", "The replay buffer is empty");
        }
        self.start_save(seconds, false);
    }

    fn start_save(&mut self, seconds: u32, auto: bool) {
        let Some(buffer) = &self.buffer else { return };
        let settings = self.daemon.settings.lock().unwrap().clone();
        let (app, daemon, shared) = (self.app.clone(), self.daemon.clone(), buffer.shared.clone());
        let (markers, game) = (buffer.markers.clone(), buffer.name.clone());
        let live = self.running.is_some();
        daemon.saving.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            // The last moments are still on their way out of the encoder.
            if live {
                std::thread::sleep(Duration::from_millis(350));
            }
            let result = save_replay(&daemon, &shared, &settings, seconds, &game, &markers);
            report(&app, &daemon, &settings, result, auto);
        });
    }

    fn toggle_record(&mut self) {
        let Some(buffer) = &self.buffer else { return self.warn("Not recording: no game", "Start a game first, or turn on Record desktop") };
        if buffer.shared.recording.lock().unwrap().is_some() {
            return self.finish_manual();
        }
        if self.running.is_none() {
            return self.warn("Not recording: no capture", "Nothing is being captured right now");
        }
        let dir = self.daemon.data.join("pending").join(format!("manual-{}", now_us()));
        match buffer.shared.start_recording(&dir) {
            Ok(()) => self.notify("Recording started"),
            Err(e) => self.warn("Recording did not start", &format!("Recording could not start: {e}")),
        }
    }

    fn finish_manual(&mut self) {
        let Some(buffer) = &self.buffer else { return };
        let Some(recording) = buffer.shared.stop_recording() else { return };
        let settings = self.daemon.settings.lock().unwrap().clone();
        let (app, daemon) = (self.app.clone(), self.daemon.clone());
        let (markers, game) = (buffer.markers.clone(), buffer.name.clone());
        daemon.saving.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let result = save_recording(&daemon, &recording, &settings, &game, &markers);
            report(&app, &daemon, &settings, result, false);
        });
    }

    fn publish(&mut self) {
        self.daemon.encoder_pid.store(self.running.as_ref().map_or(0, |r| r.session.pid), Ordering::Relaxed);
        if let Some(b) = &self.buffer {
            *self.daemon.recorded_exe.lock().unwrap() = b.key.exe.clone();
        }
        let buffer = self.buffer.as_ref();
        let next = Status {
            recording: self.running.is_some(),
            manual: buffer.is_some_and(|b| b.shared.recording.lock().unwrap().is_some()),
            paused_by_user: self.paused_by_user,
            detail: self.problem.clone().unwrap_or_else(|| "Buffering".into()),
            game: buffer.map(|b| b.name.clone()).unwrap_or_default(),
            encoder: self.running.as_ref().map(|r| ffargs::codec_name(r.encoder, buffer.map_or(Codec::H264, |b| b.key.video.codec)).to_string()).unwrap_or_default(),
            buffered_secs: buffer.map_or(0, |b| (b.shared.ring.lock().unwrap().buffered_us() / 1_000_000).min(b.key.seconds as i64) as u32),
        };
        let mut status = self.daemon.status.lock().unwrap();
        if *status != next {
            *status = next.clone();
            let _ = self.app.emit("status", next);
        }
    }
}

fn tracks(settings: &Settings) -> Vec<usize> {
    [settings.record_game_audio, settings.record_voice, settings.record_mic].iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i).collect()
}

/// Where markers fall inside a clip made of these stretches.
fn markers_in(spans: &[(i64, i64)], markers: &[(i64, bool)]) -> Meta {
    let (mut found, mut before, mut auto) = (Vec::new(), 0, true);
    for &(start, end) in spans {
        for &(at, by_game) in markers.iter().filter(|m| (start..=end).contains(&m.0)) {
            found.push((before + at - start) as f64 / 1e6);
            auto &= by_game;
        }
        before += end - start;
    }
    let auto = auto && !found.is_empty();
    Meta { starred: false, markers: found, duration: before as f64 / 1e6, auto }
}

fn save_replay(daemon: &Daemon, shared: &Shared, settings: &Settings, seconds: u32, game: &str, markers: &[(i64, bool)]) -> Result<PathBuf, String> {
    let segments: Vec<Segment> = shared.ring.lock().unwrap().slice(seconds as i64 * 1_000_000).map_err(|e| e.to_string())?;
    if segments.is_empty() {
        return Err("The replay buffer is empty".into());
    }
    let spans: Vec<(i64, i64)> = segments.iter().map(|s| (s.start_us, s.end_us)).collect();
    let meta = markers_in(&spans, markers);
    let output = library::new_clip_path(Path::new(&settings.folder), game).map_err(|e| format!("The clip folder is not writable: {e}"))?;
    let job = Job { output, tracks: tracks(settings), denoise: settings.noise_suppression, meta };
    let dir = daemon.data.join("pending").join(format!("clip-{}", now_us()));
    export::dump(&dir, &segments, &shared.audio, &job)?;
    export::finish(&daemon.ffmpeg, &dir)
}

fn save_recording(daemon: &Daemon, recording: &Recording, settings: &Settings, game: &str, markers: &[(i64, bool)]) -> Result<PathBuf, String> {
    if recording.parts.is_empty() {
        let _ = fs::remove_dir_all(&recording.dir);
        return Err("The recording was too short to keep".into());
    }
    let output = library::new_clip_path(Path::new(&settings.folder), game).map_err(|e| format!("The clip folder is not writable: {e}"))?;
    let meta = Meta { duration: 0.0, ..markers_in(&[(recording.started_us, now_us())], markers) };
    let job = Job { output: output.clone(), tracks: tracks(settings), denoise: settings.noise_suppression, meta };
    let clip = export::finish_recording(&daemon.ffmpeg, recording, &job)?;
    if let Ok(info) = export::probe(&daemon.ffprobe, &clip) {
        let mut meta = job.meta;
        meta.duration = info.duration;
        let _ = library::write_meta(&output, &meta);
    }
    Ok(clip)
}

/// Moves the oldest unprotected clips to the Recycle Bin until the folder fits.
fn recycle_old(folder: &Path, cap_gb: u32) -> usize {
    let doomed = library::over_cap(&library::scan(folder), u64::from(cap_gb) << 30);
    doomed.iter().filter(|p| {
        let path = Path::new(p);
        let done = trash::delete(path).is_ok();
        if done {
            let _ = fs::remove_file(library::meta_path(path));
        }
        done
    }).count()
}

/// Previews and split audio are rebuilt when needed, so old ones are dropped.
fn prune_cache(cache: &Path) {
    let month = Duration::from_secs(30 * 24 * 60 * 60);
    for file in fs::read_dir(cache).into_iter().flatten().flatten() {
        if file.path().is_dir() {
            let _ = fs::remove_dir_all(file.path());
        } else if file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > month)) {
            let _ = fs::remove_file(file.path());
        }
    }
}

fn report(app: &AppHandle, daemon: &Daemon, settings: &Settings, result: Result<PathBuf, String>, auto: bool) {
    {
        let mut last = daemon.last_save.lock().unwrap();
        *last = (last.0 + 1, result.clone());
    }
    match result {
        Ok(_) => {
            // Clips the game asked for stay quiet, or every kill would chime.
            if settings.chime && !auto {
                platform::play_sound(CHIME);
            }
            let recycled = if settings.auto_delete { recycle_old(&daemon.folder(), settings.cap_gb) } else { 0 };
            let mut note = String::from("Clip saved");
            if recycled > 0 {
                note = format!("Clip saved. {recycled} old clip(s) recycled");
            } else if platform::free_space_gb(&daemon.folder()).is_some_and(|gb| gb < 5) {
                note = "Clip saved. Your drive is nearly full".into();
            }
            if settings.popup {
                platform::popup(&note);
            }
            let _ = app.emit("toast", note);
            let _ = app.emit("clips-changed", ());
        }
        Err(e) => {
            if settings.popup {
                platform::popup("Clip not saved");
            }
            if settings.chime {
                platform::play_sound(ERROR_SOUND);
            }
            let _ = app.emit("toast", format!("Could not save: {e}"));
        }
    }
    daemon.saving.fetch_sub(1, Ordering::SeqCst);
}
