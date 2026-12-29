//! Measures the game's frame rate with recording off and then on.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fs, thread};

use clipcore::bench::{self, Frames};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::daemon::{Daemon, Msg};
use crate::platform;

/// Seconds to get back into the game, to measure each half, and to let the encoder start.
const LEAD: u64 = 12;
const HALF: u64 = 30;
const SETTLE: u64 = 6;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub game: String,
    pub off: Frames,
    pub on: Frames,
    /// Clutch and its encoder while recording.
    pub cpu_percent: f64,
    pub ram_mb: u64,
    pub error: String,
}

pub fn last(daemon: &Daemon) -> Option<Report> {
    serde_json::from_slice(&fs::read(daemon.data.join("benchmark.json")).ok()?).ok()
}

/// Asks for permission now, then works in the background.
pub fn start(app: AppHandle, daemon: Arc<Daemon>) -> Result<(), String> {
    if daemon.bench_hold.swap(true, Ordering::SeqCst) {
        return Err("A benchmark is already running".into());
    }
    daemon.send(Msg::Refresh);
    let log = daemon.data.join("frames.csv");
    let _ = fs::remove_file(&log);
    let tool = daemon.ffmpeg.with_file_name(if cfg!(windows) { "presentmon.exe" } else { "presentmon" });
    let arguments = format!(
        "--output_file \"{}\" --delay {LEAD} --timed {} --terminate_after_timed --v1_metrics --no_console_stats --stop_existing_session --session_name ClutchBench",
        log.display(), HALF * 2 + SETTLE,
    );
    let wait = match platform::start_elevated(&tool, &arguments) {
        Ok(wait) => wait,
        Err(e) => {
            daemon.bench_hold.store(false, Ordering::SeqCst);
            daemon.send(Msg::Refresh);
            return Err(e);
        }
    };
    thread::spawn(move || {
        platform::popup("Benchmark: go back to your game");
        thread::sleep(Duration::from_secs(LEAD));
        platform::popup("Measuring with recording off");
        thread::sleep(Duration::from_secs(HALF));
        daemon.bench_hold.store(false, Ordering::SeqCst);
        daemon.send(Msg::Refresh);
        platform::popup("Now with recording on");
        thread::sleep(Duration::from_secs(SETTLE));

        let started = Instant::now();
        let encoder = daemon.encoder_pid.load(Ordering::Relaxed);
        let own = std::process::id();
        let cpu = || platform::cpu_time_ms(own).unwrap_or(0) + platform::cpu_time_ms(encoder).unwrap_or(0);
        let before = cpu();
        thread::sleep(Duration::from_secs(HALF - 2));
        let cores = thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let mut result = Report {
            game: daemon.recorded_exe.lock().unwrap().clone(),
            cpu_percent: cpu().saturating_sub(before) as f64 / started.elapsed().as_millis() as f64 / cores * 100.0,
            ram_mb: platform::memory_mb(own) + platform::memory_mb(encoder),
            ..Default::default()
        };
        wait();
        let csv = fs::read_to_string(&log).unwrap_or_default();
        result.off = bench::summarise(bench::window(&csv, &result.game, 0.0, HALF as f64));
        result.on = bench::summarise(bench::window(&csv, &result.game, (HALF + SETTLE) as f64, (HALF * 2 + SETTLE) as f64));
        result.error = if encoder == 0 {
            "Nothing was being recorded. Keep a fullscreen game in front for the whole test.".into()
        } else if result.off.count == 0 || result.on.count == 0 {
            "No frames were seen from the game. Keep it in front for the whole test.".into()
        } else {
            String::new()
        };
        let _ = fs::write(daemon.data.join("benchmark.json"), serde_json::to_vec(&result).unwrap_or_default());
        let _ = fs::remove_file(&log);
        platform::popup("Benchmark finished");
        let _ = app.emit("benchmark", result);
    });
    Ok(())
}
