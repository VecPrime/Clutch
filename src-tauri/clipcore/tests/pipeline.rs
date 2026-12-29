//! The real path with a real FFmpeg: encode, buffer, save, remux and export.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use clipcore::audio::{Cursor, Timeline};
use clipcore::clock::now_us;
use clipcore::export::{self, Area, Job, Layout};
use clipcore::ffargs::{self, Source};
use clipcore::library::Meta;
use clipcore::ring::Ring;
use clipcore::session::{Session, Shared};
use clipcore::settings::{Codec, Encoder, Video};

fn ffmpeg() -> PathBuf {
    std::env::var_os("FFMPEG").map_or("ffmpeg".into(), PathBuf::from)
}
fn ffprobe() -> PathBuf {
    std::env::var_os("FFPROBE").map_or("ffprobe".into(), PathBuf::from)
}

/// Records a test picture with two tones for a few seconds.
fn record(shared: &std::sync::Arc<Shared>, id: u32, codec: Codec, seconds: f64) {
    let video = Video { height: 0, fps: 30, mbps: 4, codec, ..Video::default() };
    let args = ffargs::capture(&Source::Test { width: 640, height: 360 }, Encoder::X264, &video, true);
    let (tx, rx) = mpsc::channel();
    let session = Session::start(&ffmpeg(), &args, id, shared.clone(), move |e| {
        let _ = tx.send(e);
    }).unwrap();
    let mut cursors = [Cursor::default(), Cursor::default()];
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < seconds {
        for (track, cursor) in cursors.iter_mut().enumerate() {
            let samples: Vec<i16> = (0..480 * 2).map(|i| if (i / 2 / (24 + track * 24)) % 2 == 0 { 6000 } else { -6000 }).collect();
            let at = cursor.place(now_us(), 480);
            shared.audio.lock().unwrap().mix(track, at, &samples);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    session.stop();
    let errors = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(errors.is_empty(), "FFmpeg failed: {errors}");
}

fn decodes(path: &Path) {
    let out = std::process::Command::new(ffmpeg()).args(["-v", "error", "-i"]).arg(path).args(["-map", "0", "-fps_mode", "passthrough", "-enc_time_base", "-1", "-f", "null", "-"]).output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn run(codec: Codec, disk: bool) {
    let dir = std::env::temp_dir().join(format!("clipcore-e2e-{}-{codec:?}-{disk}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ring = if disk { Ring::disk(&dir.join("buffer"), 60_000_000).unwrap() } else { Ring::ram(32 << 20, 60_000_000) };
    let shared = Shared::new(ring, Timeline::new(60));
    shared.start_recording(&dir.join("manual")).unwrap();
    record(&shared, 1, codec, 6.0);

    let segments = shared.ring.lock().unwrap().slice(3_000_000).unwrap();
    assert_eq!(segments.len(), 1);
    let job = Job { output: dir.join("clip.mp4"), tracks: vec![0, 1], denoise: false, meta: Meta::default() };
    let started = Instant::now();
    export::dump(&dir.join("pending"), &segments, &shared.audio, &job).unwrap();
    println!("{codec:?} disk={disk}: dumped in {:?}", started.elapsed());
    let clip = export::finish(&ffmpeg(), &dir.join("pending")).unwrap();
    decodes(&clip);
    let info = export::probe(&ffprobe(), &clip).unwrap();
    println!("saved {info:?}");
    assert!(info.duration > 2.5 && info.duration < 4.6, "{}", info.duration);
    assert_eq!(info.tracks, ["Game", "Voice chat"]);

    // A restart of the encoder must not lose what was already buffered.
    record(&shared, 2, codec, 3.0);
    let both = shared.ring.lock().unwrap().slice(30_000_000).unwrap();
    assert_eq!(both.len(), 2);
    let job = Job { output: dir.join("both.mp4"), ..job };
    export::dump(&dir.join("pending2"), &both, &shared.audio, &job).unwrap();
    let joined = export::finish(&ffmpeg(), &dir.join("pending2")).unwrap();
    decodes(&joined);
    let joined_info = export::probe(&ffprobe(), &joined).unwrap();
    assert!(joined_info.duration > 6.5, "{}", joined_info.duration);

    let recording = shared.stop_recording().unwrap();
    assert_eq!(recording.parts.len(), 2);
    let manual = export::finish_recording(&ffmpeg(), &recording, &Job { output: dir.join("manual.mp4"), ..job.clone() }).unwrap();
    decodes(&manual);
    assert!(export::probe(&ffprobe(), &manual).unwrap().duration > 6.5);

    if codec == Codec::H264 && !disk {
        let strip = dir.join("strip.jpg");
    export::filmstrip(&ffmpeg(), &joined, export::probe(&ffprobe(), &joined).unwrap().duration, &strip).unwrap();
    assert!(strip.metadata().unwrap().len() > 1000);
    let trimmed = dir.join("trim.mp4");
        clipcore::proc::run(&ffmpeg(), &export::trim_args(&joined, &trimmed, 1.0, 4.0, &[1.0, 0.5], 2)).unwrap();
        decodes(&trimmed);
        let small = dir.join("discord.mp4");
        export::discord(&ffmpeg(), &joined, &small, 0.0, 5.0, 1.0, &joined_info, &[]).unwrap();
        decodes(&small);
        assert!(std::fs::metadata(&small).unwrap().len() < 1 << 20);
        let area = Area { x: 0.7, y: 0.0, w: 0.3, h: 0.3 };
        for layout in [Layout::Blur, Layout::Crop, Layout::Split] {
            let out = dir.join(format!("{layout:?}.mp4"));
            export::vertical(&ffmpeg(), &joined, &out, 0.0, 1.5, layout, area, &joined_info, &[]).unwrap();
            let v = export::probe(&ffprobe(), &out).unwrap();
            assert_eq!((v.width, v.height, v.tracks.len()), (1080, 1920, 1));
        }
        for (name, layout, size) in [("wide", None, (1920, 1080)), ("tall", Some(Layout::Blur), (1080, 1920)), ("cut", Some(Layout::Crop), (1080, 1920))] {
            let out = dir.join(format!("{name}.mp4"));
            let part = |input: &std::path::Path, start, end, tracks| export::Part { input: input.to_path_buf(), start, end, tracks };
            let parts = [part(&joined, 0.0, 1.5, 2), part(&trimmed, 0.5, 2.0, 2), part(&joined, 2.0, 3.0, 0)];
            export::montage(&ffmpeg(), &parts, layout, &dir.join("montage"), &out).unwrap();
            decodes(&out);
            let v = export::probe(&ffprobe(), &out).unwrap();
            assert_eq!((v.width, v.height, v.tracks.len()), (size.0, size.1, 1));
            assert!((v.duration - 4.0).abs() < 0.2, "{}", v.duration);
        }
        assert_eq!(export::loudness(&ffmpeg(), &joined, 2).len(), 2);
        let thumb = export::thumbnail(&ffmpeg(), &joined, 2.0, &dir.join("t.png")).unwrap();
        assert!(std::fs::metadata(&thumb).unwrap().len() < 2 << 20);
        export::preview(&ffmpeg(), &joined, &dir.join("p.jpg"), 1.0).unwrap();
        assert_eq!(export::split_tracks(&ffmpeg(), &joined, &dir.join("cache"), "j", 2).unwrap().len(), 2);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn h264_in_ram() {
    run(Codec::H264, false);
}

#[test]
fn hevc_on_disk() {
    run(Codec::Hevc, true);
}
