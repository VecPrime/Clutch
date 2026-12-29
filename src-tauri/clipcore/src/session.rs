//! One running encoder: reads the stream, feeds the replay buffer and any manual recording.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::audio::{Timeline, TRACKS};
use crate::clock::{now_us, VideoClock};
use crate::mkv::{Item, Parser};
use crate::ring::Ring;
use crate::wav::Wav;

/// A manual recording: written straight to disk as it happens, so length is unlimited.
pub struct Recording {
    pub dir: PathBuf,
    pub started_us: i64,
    video: Option<(u32, File)>,
    pub parts: Vec<PathBuf>,
    audio: Vec<Wav>,
    audio_to: i64,
}

impl Recording {
    fn video(&mut self, session: u32, header: &[u8], cluster: &[u8], keyframe: bool, start_us: i64) -> io::Result<()> {
        if self.video.as_ref().map(|v| v.0) != Some(session) {
            // A part can only begin on a keyframe.
            if !keyframe {
                return Ok(());
            }
            let path = self.dir.join(format!("part{}.mkv", self.parts.len()));
            let mut file = File::create(&path)?;
            file.write_all(header)?;
            self.parts.push(path);
            self.video = Some((session, file));
            if self.audio.is_empty() {
                for track in 0..TRACKS {
                    self.audio.push(Wav::create(&self.dir.join(format!("track{track}.wav")))?);
                }
            }
            // Audio for the new part starts where its video does.
            self.audio_to = start_us;
        }
        self.video.as_mut().map_or(Ok(()), |v| v.1.write_all(cluster))
    }

    fn audio(&mut self, timeline: &Mutex<Timeline>, to_us: i64) -> io::Result<()> {
        if to_us <= self.audio_to || self.audio.is_empty() {
            return Ok(());
        }
        for (track, wav) in self.audio.iter_mut().enumerate() {
            let samples = timeline.lock().unwrap().read(track, self.audio_to, to_us);
            wav.write(&samples)?;
            wav.finish()?;
        }
        self.audio_to = to_us;
        Ok(())
    }
}

pub struct Shared {
    pub ring: Mutex<Ring>,
    pub audio: Mutex<Timeline>,
    pub recording: Mutex<Option<Recording>>,
    /// When the last piece of video arrived, to notice a stalled capture.
    pub last_video_us: AtomicI64,
}

impl Shared {
    pub fn new(ring: Ring, audio: Timeline) -> Arc<Self> {
        Arc::new(Shared { ring: Mutex::new(ring), audio: Mutex::new(audio), recording: Mutex::new(None), last_video_us: AtomicI64::new(0) })
    }

    pub fn start_recording(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        *self.recording.lock().unwrap() = Some(Recording { dir: dir.into(), started_us: now_us(), video: None, parts: Vec::new(), audio: Vec::new(), audio_to: 0 });
        Ok(())
    }

    /// Ends the manual recording and hands it over for muxing.
    pub fn stop_recording(&self) -> Option<Recording> {
        let mut recording = self.recording.lock().unwrap().take()?;
        let _ = recording.audio(&self.audio, now_us());
        recording.video = None;
        Some(recording)
    }
}

pub struct Session {
    child: Arc<Mutex<Child>>,
    reader: Option<JoinHandle<()>>,
    pub errors: Arc<Mutex<Vec<String>>>,
    pub pid: u32,
}

impl Session {
    /// `ended` is called once, with the encoder's last messages, if it stops by itself.
    pub fn start(ffmpeg: &Path, args: &[String], id: u32, shared: Arc<Shared>, ended: impl FnOnce(String) + Send + 'static) -> io::Result<Self> {
        let mut child = crate::proc::command(ffmpeg).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let pid = child.id();
        let mut stdout = child.stdout.take().ok_or_else(|| io::Error::other("no output pipe"))?;
        let stderr = child.stderr.take().ok_or_else(|| io::Error::other("no error pipe"))?;
        let child = Arc::new(Mutex::new(child));
        let errors = Arc::new(Mutex::new(Vec::new()));

        let log = errors.clone();
        let drain = std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut log = log.lock().unwrap();
                if log.len() >= 20 {
                    log.remove(0);
                }
                log.push(line);
            }
        });

        shared.last_video_us.store(now_us(), Ordering::Relaxed);
        let (watched, log) = (child.clone(), errors.clone());
        let reader = std::thread::spawn(move || {
            let mut parser = Parser::default();
            let mut clock = VideoClock::default();
            let mut header = Vec::new();
            let mut chunk = vec![0; 256 * 1024];
            let mut items = Vec::new();
            loop {
                let n = match stdout.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let arrival = now_us();
                parser.push(&chunk[..n], &mut items);
                for item in items.drain(..) {
                    match item {
                        Item::Header(h) => {
                            shared.ring.lock().unwrap().set_header(id, h.clone());
                            header = h;
                        }
                        Item::Cluster(c) => {
                            clock.observe(c.end_us, arrival);
                            let (start, end) = (clock.to_master(c.start_us), clock.to_master(c.end_us));
                            shared.last_video_us.store(arrival, Ordering::Relaxed);
                            if let Err(e) = shared.ring.lock().unwrap().push(id, &c.bytes, start, end, c.keyframe) {
                                log.lock().unwrap().push(format!("Replay buffer: {e}"));
                            }
                            if let Some(r) = shared.recording.lock().unwrap().as_mut() {
                                let done = r.video(id, &header, &c.bytes, c.keyframe, start)
                                    // Audio trails video slightly so late packets are included.
                                    .and_then(|()| r.audio(&shared.audio, end - 300_000));
                                if let Err(e) = done {
                                    log.lock().unwrap().push(format!("Recording: {e}"));
                                }
                            }
                        }
                    }
                }
            }
            let _ = drain.join();
            // A stop we asked for takes the lock first and kills the child, then joins us.
            let status = watched.lock().unwrap().wait();
            let text = log.lock().unwrap().join("\n");
            ended(match status {
                Ok(s) if s.success() => String::new(),
                _ => text,
            });
        });
        Ok(Session { child, reader: Some(reader), errors, pid })
    }

    /// Asks FFmpeg to finish, which releases the hardware encoder, and waits for it.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if let Some(mut stdin) = self.child.lock().unwrap().stdin.take() {
            let _ = stdin.write_all(b"q");
        }
        for _ in 0..40 {
            if !matches!(self.child.lock().unwrap().try_wait(), Ok(None)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = self.child.lock().unwrap().kill();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}
