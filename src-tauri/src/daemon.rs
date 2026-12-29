//! The background recorder. It runs whether or not a window exists.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use clipcore::audio::{Timeline, TRACKS};
use clipcore::clock::now_us;
use clipcore::export::{self, Job};
use clipcore::ffargs::{self, Source};
use clipcore::library::{self, Meta};
use clipcore::policy::{self, Conditions, Decision, Window};
use clipcore::ring::{self, Ring, Segment};
use clipcore::session::{Recording, Session, Shared};
use clipcore::settings::{BufferMode, Codec, Encoder, Settings, Video};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::platform::{self, AudioCapture, AudioPlan};

const CHIME: &[u8] = include_bytes!("../chime.wav");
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
    pub encoder_pid: std::sync::atomic::AtomicU32,
    /// The program being recorded now.
    pub recorded_exe: Mutex<String>,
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
        tx: tx.clone(),
    });

    let changed = tx.clone();
    platform::watch_foreground(move || {
        let _ = changed.send(Msg::Refresh);
    });

    let (app, shared) = (app.clone(), daemon.clone());
    std::thread::spawn(move || {
        recover(&app, &shared);
        detect_encoders(&app, &shared);
        Controller::new(app, shared).run(rx);
    });
    Ok(daemon)
}

fn detect_encoders(app: &AppHandle, daemon: &Daemon) {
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
    markers: Vec<i64>,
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
}

impl Controller {
    fn new(app: AppHandle, daemon: Arc<Daemon>) -> Self {
        Controller {
            app, daemon, buffer: None, running: None, next_id: 1, paused_by_user: false, battery: false,
            editors: HashMap::new(), editor_busy: false, last_sample: Instant::now() - Duration::from_secs(60),
            lost_focus: None, idle_since: None, failed: HashSet::new(), direct: HashSet::new(), voice_pids: Vec::new(), failures: 0, retry_at: None, problem: None,
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        loop {
            match rx.recv_timeout(Duration::from_millis(1000)) {
                Ok(Msg::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Ok(Msg::Save { seconds }) => self.save(seconds),
                Ok(Msg::ToggleRecord) => self.toggle_record(),
                Ok(Msg::Marker) => self.marker(),
                Ok(Msg::TogglePause) => self.paused_by_user = !self.paused_by_user,
                Ok(Msg::Ended { id, errors }) => self.ended(id, errors),
                Ok(Msg::Quit(done)) => {
                    self.finish_manual();
                    self.running = None;
                    self.buffer = None;
                    // Give a save in progress its job file; the remux resumes next start if cut off.
                    let _ = fs::remove_dir_all(self.daemon.data.join("buffer"));
                    let _ = done.send(());
                    return;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            self.sample_system();
            self.apply();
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
        }
        let shared = self.buffer.as_ref().unwrap().shared.clone();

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
            }
            self.failures = 0;
        }
        self.retry_at = Some(Instant::now() + Duration::from_secs(1 << self.failures.min(4)));
        let line = errors.lines().last().unwrap_or("The window may have closed").to_string();
        self.problem = Some(format!("Restarting capture: {line}"));
        let _ = fs::write(self.daemon.data.join("last-capture-error.txt"), errors);
        run.session.stop();
    }

    fn toast(&self, text: impl Into<String>) {
        let _ = self.app.emit("toast", text.into());
    }

    fn marker(&mut self) {
        match self.buffer.as_mut() {
            Some(b) if self.running.is_some() => {
                b.markers.push(now_us());
                self.toast("Marker added");
            }
            _ => self.toast("Nothing is being recorded"),
        }
    }

    fn save(&mut self, seconds: u32) {
        let Some(buffer) = &self.buffer else { return self.toast("The replay buffer is empty") };
        let settings = self.daemon.settings.lock().unwrap().clone();
        let (app, daemon, shared) = (self.app.clone(), self.daemon.clone(), buffer.shared.clone());
        let (markers, game) = (buffer.markers.clone(), buffer.name.clone());
        let live = self.running.is_some();
        std::thread::spawn(move || {
            // The last moments are still on their way out of the encoder.
            if live {
                std::thread::sleep(Duration::from_millis(350));
            }
            let result = save_replay(&daemon, &shared, &settings, seconds, &game, &markers);
            report(&app, &daemon, &settings, result);
        });
    }

    fn toggle_record(&mut self) {
        let Some(buffer) = &self.buffer else { return self.toast("Start a game first, or turn on Record desktop") };
        if buffer.shared.recording.lock().unwrap().is_some() {
            return self.finish_manual();
        }
        if self.running.is_none() {
            return self.toast("Nothing is being captured right now");
        }
        let dir = self.daemon.data.join("pending").join(format!("manual-{}", now_us()));
        match buffer.shared.start_recording(&dir) {
            Ok(()) => self.toast("Recording started"),
            Err(e) => self.toast(format!("Recording could not start: {e}")),
        }
    }

    fn finish_manual(&mut self) {
        let Some(buffer) = &self.buffer else { return };
        let Some(recording) = buffer.shared.stop_recording() else { return };
        let settings = self.daemon.settings.lock().unwrap().clone();
        let (app, daemon) = (self.app.clone(), self.daemon.clone());
        let (markers, game) = (buffer.markers.clone(), buffer.name.clone());
        std::thread::spawn(move || {
            let result = save_recording(&daemon, &recording, &settings, &game, &markers);
            report(&app, &daemon, &settings, result);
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
fn markers_in(spans: &[(i64, i64)], markers: &[i64]) -> (Vec<f64>, f64) {
    let (mut found, mut before) = (Vec::new(), 0);
    for &(start, end) in spans {
        found.extend(markers.iter().filter(|m| (start..=end).contains(*m)).map(|m| (before + m - start) as f64 / 1e6));
        before += end - start;
    }
    (found, before as f64 / 1e6)
}

fn save_replay(daemon: &Daemon, shared: &Shared, settings: &Settings, seconds: u32, game: &str, markers: &[i64]) -> Result<PathBuf, String> {
    let segments: Vec<Segment> = shared.ring.lock().unwrap().slice(seconds as i64 * 1_000_000).map_err(|e| e.to_string())?;
    if segments.is_empty() {
        return Err("The replay buffer is empty".into());
    }
    let spans: Vec<(i64, i64)> = segments.iter().map(|s| (s.start_us, s.end_us)).collect();
    let (markers, duration) = markers_in(&spans, markers);
    let output = library::new_clip_path(Path::new(&settings.folder), game).map_err(|e| format!("The clip folder is not writable: {e}"))?;
    let job = Job { output, tracks: tracks(settings), denoise: settings.noise_suppression, meta: Meta { starred: false, markers, duration } };
    let dir = daemon.data.join("pending").join(format!("clip-{}", now_us()));
    export::dump(&dir, &segments, &shared.audio, &job)?;
    export::finish(&daemon.ffmpeg, &dir)
}

fn save_recording(daemon: &Daemon, recording: &Recording, settings: &Settings, game: &str, markers: &[i64]) -> Result<PathBuf, String> {
    if recording.parts.is_empty() {
        let _ = fs::remove_dir_all(&recording.dir);
        return Err("The recording was too short to keep".into());
    }
    let output = library::new_clip_path(Path::new(&settings.folder), game).map_err(|e| format!("The clip folder is not writable: {e}"))?;
    let (markers, _) = markers_in(&[(recording.started_us, now_us())], markers);
    let job = Job { output: output.clone(), tracks: tracks(settings), denoise: settings.noise_suppression, meta: Meta { starred: false, markers, duration: 0.0 } };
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
        if file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > month)) {
            let _ = fs::remove_file(file.path());
        }
    }
}

fn report(app: &AppHandle, daemon: &Daemon, settings: &Settings, result: Result<PathBuf, String>) {
    match result {
        Ok(_) => {
            if settings.chime {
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
            let _ = app.emit("toast", format!("Could not save: {e}"));
        }
    }
}
