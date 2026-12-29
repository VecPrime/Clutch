//! The replay buffer: encoded video clusters held in one pre-allocated RAM block, or as small
//! files on disk. Both are indexed by master-clock time and sliced the same way.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Entry {
    session: u32,
    start_us: i64,
    end_us: i64,
    keyframe: bool,
    offset: usize,
    len: usize,
    file: u64,
}

enum Backend {
    Ram { data: Vec<u8>, head: usize },
    Disk { dir: PathBuf, next: u64 },
}

/// One unbroken stretch from a single encoder session, ready to be written as an .mkv.
pub struct Segment {
    pub header: Arc<Vec<u8>>,
    pub clusters: Vec<u8>,
    pub start_us: i64,
    pub end_us: i64,
}

impl Segment {
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let mut file = fs::File::create(path)?;
        file.write_all(&self.header)?;
        file.write_all(&self.clusters)?;
        file.sync_data()
    }
}

pub struct Ring {
    backend: Backend,
    entries: VecDeque<Entry>,
    headers: HashMap<u32, Arc<Vec<u8>>>,
    keep_us: i64,
}

impl Ring {
    /// Allocates the whole block now, so recording never allocates or frees buffer memory.
    pub fn ram(capacity: usize, keep_us: i64) -> Self {
        // Writing a non-zero byte makes Windows commit every page up front.
        let mut data = vec![1u8; capacity.max(1 << 20)];
        data.fill(0);
        Self::with(Backend::Ram { data, head: 0 }, keep_us)
    }

    pub fn disk(dir: &Path, keep_us: i64) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        Ok(Self::with(Backend::Disk { dir: dir.to_path_buf(), next: 0 }, keep_us))
    }

    fn with(backend: Backend, keep_us: i64) -> Self {
        Ring { backend, entries: VecDeque::new(), headers: HashMap::new(), keep_us }
    }

    pub fn set_header(&mut self, session: u32, header: Vec<u8>) {
        if let Backend::Disk { dir, .. } = &self.backend {
            let _ = fs::write(dir.join(format!("{session}.header")), &header);
        }
        self.headers.insert(session, Arc::new(header));
    }

    pub fn push(&mut self, session: u32, bytes: &[u8], start_us: i64, end_us: i64, keyframe: bool) -> io::Result<()> {
        let (offset, file) = match &mut self.backend {
            Backend::Ram { data, head } => {
                if bytes.len() > data.len() {
                    return Err(io::Error::other("one video cluster is larger than the whole buffer"));
                }
                if *head + bytes.len() > data.len() {
                    // Clusters are never split, so anything left past the head is retired.
                    while self.entries.front().is_some_and(|e| e.offset >= *head) {
                        self.entries.pop_front();
                    }
                    *head = 0;
                }
                let (from, to) = (*head, *head + bytes.len());
                while self.entries.front().is_some_and(|e| e.offset < to && e.offset + e.len > from) {
                    self.entries.pop_front();
                }
                data[from..to].copy_from_slice(bytes);
                *head = to;
                (from, 0)
            }
            Backend::Disk { dir, next } => {
                let file = *next;
                *next += 1;
                fs::write(dir.join(cluster_name(file, session, keyframe)), bytes)?;
                (0, file)
            }
        };
        self.entries.push_back(Entry { session, start_us, end_us, keyframe, offset, len: bytes.len(), file });
        self.trim(end_us);
        Ok(())
    }

    /// Drops what is too old, keeping the keyframe that the oldest wanted moment depends on.
    fn trim(&mut self, now_us: i64) {
        let oldest = now_us - self.keep_us;
        loop {
            let Some(next_key) = self.entries.iter().skip(1).position(|e| e.keyframe).map(|i| i + 1) else { break };
            if self.entries[next_key].start_us > oldest {
                break;
            }
            for e in self.entries.drain(..next_key) {
                if let Backend::Disk { dir, .. } = &self.backend {
                    let _ = fs::remove_file(dir.join(cluster_name(e.file, e.session, e.keyframe)));
                }
            }
        }
    }

    /// Seconds of footage currently held.
    pub fn buffered_us(&self) -> i64 {
        let mut total = 0;
        let mut iter = self.entries.iter().peekable();
        while let Some(e) = iter.next() {
            // The gap between two clusters of one session is footage; a gap between sessions is not.
            total += match iter.peek() {
                Some(n) if n.session == e.session => n.start_us - e.start_us,
                _ => e.end_us - e.start_us,
            };
        }
        total.max(0)
    }

    pub fn clear(&mut self) {
        if let Backend::Disk { dir, .. } = &self.backend {
            let _ = fs::remove_dir_all(dir);
            let _ = fs::create_dir_all(dir);
        }
        self.entries.clear();
        self.headers.clear();
    }

    /// The newest `length_us` of footage, split where the encoder was restarted.
    /// Each segment starts on a keyframe, so a clip can be up to one keyframe interval longer.
    pub fn slice(&self, length_us: i64) -> io::Result<Vec<Segment>> {
        let mut wanted = length_us;
        let mut segments: Vec<Segment> = Vec::new();
        let mut end = self.entries.len();
        while end > 0 && wanted > 0 {
            let session = self.entries[end - 1].session;
            let first = (0..end).rev().take_while(|&i| self.entries[i].session == session).last().unwrap_or(end - 1);
            let last_us = self.entries[end - 1].end_us;
            let target = last_us - wanted;
            // The last keyframe at or before the target, or the first one there is.
            let keys = || (first..end).filter(|&i| self.entries[i].keyframe);
            let start = keys().take_while(|&i| self.entries[i].start_us <= target).last().or_else(|| keys().next());
            if let (Some(start), Some(header)) = (start, self.headers.get(&session)) {
                let mut clusters = Vec::new();
                for e in self.entries.range(start..end) {
                    match &self.backend {
                        Backend::Ram { data, .. } => clusters.extend_from_slice(&data[e.offset..e.offset + e.len]),
                        Backend::Disk { dir, .. } => clusters.extend(fs::read(dir.join(cluster_name(e.file, e.session, e.keyframe)))?),
                    }
                }
                let start_us = self.entries[start].start_us;
                wanted -= last_us - start_us;
                segments.push(Segment { header: header.clone(), clusters, start_us, end_us: last_us });
            }
            end = first;
        }
        segments.reverse();
        Ok(segments)
    }
}

fn cluster_name(file: u64, session: u32, keyframe: bool) -> String {
    format!("{file:010}-{session}-{}.cluster", u8::from(keyframe))
}

/// After a crash, stitches whatever the disk buffer left behind into .mkv files.
pub fn recover(dir: &Path, out: &Path) -> io::Result<Vec<PathBuf>> {
    let mut names: Vec<String> = match fs::read_dir(dir) {
        Ok(read) => read.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".cluster")).collect(),
        Err(_) => return Ok(Vec::new()),
    };
    names.sort();
    let mut sessions: Vec<(u32, Vec<String>)> = Vec::new();
    for name in names {
        let mut parts = name.trim_end_matches(".cluster").split('-');
        let (_, Some(session), Some(key)) = (parts.next(), parts.next().and_then(|s| s.parse::<u32>().ok()), parts.next()) else { continue };
        if sessions.last().is_none_or(|(s, _)| *s != session) {
            sessions.push((session, Vec::new()));
        }
        let files = &mut sessions.last_mut().unwrap().1;
        if !files.is_empty() || key == "1" {
            files.push(name);
        }
    }
    let mut written = Vec::new();
    for (session, files) in sessions {
        let Ok(header) = fs::read(dir.join(format!("{session}.header"))) else { continue };
        if files.is_empty() {
            continue;
        }
        fs::create_dir_all(out)?;
        let path = out.join(format!("recovered-{}-{session}.mkv", chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")));
        let mut file = fs::File::create(&path)?;
        file.write_all(&header)?;
        for name in files {
            file.write_all(&fs::read(dir.join(name))?)?;
        }
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000_000;

    fn fill(ring: &mut Ring, session: u32, from: i64, to: i64, size: usize) {
        ring.set_header(session, vec![b'H'; 4]);
        for i in from..to {
            // Two half-second clusters make one group of pictures.
            ring.push(session, &vec![i as u8; size], i * S / 2, i * S / 2 + S / 2, i % 2 == 0).unwrap();
        }
    }

    #[test]
    fn slices_from_a_keyframe() {
        let mut ring = Ring::ram(1 << 20, 100 * S);
        fill(&mut ring, 1, 0, 20, 10);
        let parts = ring.slice(3 * S + S / 4).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!((parts[0].start_us, parts[0].end_us), (6 * S, 10 * S));
        assert_eq!(parts[0].clusters.len(), 80);
    }

    #[test]
    fn wraps_without_splitting_or_growing() {
        let mut ring = Ring::ram(1 << 20, 1000 * S);
        fill(&mut ring, 1, 0, 100, 100_000);
        let parts = ring.slice(1000 * S).unwrap();
        assert!(parts[0].clusters.len() <= 1 << 20);
        assert!(parts[0].clusters.len() >= 800_000);
        for chunk in parts[0].clusters.chunks(100_000) {
            assert!(chunk.iter().all(|b| *b == chunk[0]), "a cluster was overwritten");
        }
        assert_eq!(*parts[0].clusters.last().unwrap(), 99);
    }

    #[test]
    fn forgets_old_footage() {
        let mut ring = Ring::ram(1 << 20, 5 * S);
        fill(&mut ring, 1, 0, 60, 10);
        assert!(ring.buffered_us() >= 5 * S && ring.buffered_us() <= 7 * S);
    }

    #[test]
    fn keeps_footage_across_an_encoder_restart() {
        let mut ring = Ring::ram(1 << 20, 100 * S);
        fill(&mut ring, 1, 0, 8, 10);
        fill(&mut ring, 2, 100, 104, 10);
        let parts = ring.slice(4 * S).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].end_us - parts[1].start_us, 2 * S);
    }

    #[test]
    fn disk_buffer_matches_and_recovers() {
        let base = std::env::temp_dir().join(format!("clipcore-ring-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mut ring = Ring::disk(&base.join("buf"), 3 * S).unwrap();
        fill(&mut ring, 1, 0, 30, 10);
        assert_eq!(ring.slice(2 * S).unwrap()[0].clusters.len(), 40);
        assert!(fs::read_dir(base.join("buf")).unwrap().count() < 12, "old files were not removed");
        let found = recover(&base.join("buf"), &base.join("out")).unwrap();
        assert_eq!(found.len(), 1);
        assert!(fs::read(&found[0]).unwrap().starts_with(b"HHHH"));
        fs::remove_dir_all(base).unwrap();
    }
}
