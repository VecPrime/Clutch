//! Audio tracks laid out on the master clock. A packet is placed where its QPC stamp says it
//! belongs, so tracks cannot drift apart however long the session runs.

pub const RATE: i64 = 48_000;
pub const CHANNELS: usize = 2;
pub const TRACKS: usize = 3;
pub const TRACK_NAMES: [&str; TRACKS] = ["Game", "Voice chat", "Microphone"];

fn frame_at(us: i64) -> i64 {
    (us as i128 * RATE as i128 / 1_000_000) as i64
}

/// One pre-allocated circular track. Silence is zero.
struct Track {
    data: Vec<i16>,
    /// One past the newest frame that has been prepared.
    head: i64,
}

impl Track {
    fn frames(&self) -> i64 {
        (self.data.len() / CHANNELS) as i64
    }

    /// Clears the frames between the old head and the new one before anything mixes into them.
    fn advance(&mut self, to: i64) {
        if to <= self.head {
            return;
        }
        for frame in self.head.max(to - self.frames())..to {
            let at = (frame.rem_euclid(self.frames())) as usize * CHANNELS;
            self.data[at..at + CHANNELS].fill(0);
        }
        self.head = to;
    }
}

pub struct Timeline {
    tracks: Vec<Track>,
}

impl Timeline {
    pub fn new(seconds: u32) -> Self {
        let len = (seconds as usize + 5) * RATE as usize * CHANNELS;
        Timeline { tracks: (0..TRACKS).map(|_| Track { data: vec![0; len], head: 0 }).collect() }
    }

    /// Adds samples into a track starting at `frame`. Several apps can share one track.
    pub fn mix(&mut self, track: usize, frame: i64, samples: &[i16]) {
        let t = &mut self.tracks[track];
        let count = (samples.len() / CHANNELS) as i64;
        t.advance(frame + count);
        for i in 0..count {
            if frame + i < t.head - t.frames() {
                continue;
            }
            let at = ((frame + i).rem_euclid(t.frames())) as usize * CHANNELS;
            for c in 0..CHANNELS {
                t.data[at + c] = t.data[at + c].saturating_add(samples[i as usize * CHANNELS + c]);
            }
        }
    }

    /// The samples of one track between two moments; anything not recorded is silence.
    pub fn read(&self, track: usize, from_us: i64, to_us: i64) -> Vec<i16> {
        let t = &self.tracks[track];
        let (from, to) = (frame_at(from_us), frame_at(to_us));
        let mut out = vec![0; (to - from).max(0) as usize * CHANNELS];
        for frame in from.max(t.head - t.frames())..to.min(t.head) {
            let at = (frame.rem_euclid(t.frames())) as usize * CHANNELS;
            let o = (frame - from) as usize * CHANNELS;
            out[o..o + CHANNELS].copy_from_slice(&t.data[at..at + CHANNELS]);
        }
        out
    }
}

/// Turns one source's timestamped packets into positions on the timeline.
#[derive(Default)]
pub struct Cursor {
    next: Option<i64>,
}

impl Cursor {
    /// Packets that follow on keep flowing back to back, which hides stamp jitter. A gap or a
    /// drift of more than 20 ms snaps to the stamp.
    pub fn place(&mut self, stamp_us: i64, frames: usize) -> i64 {
        let stamped = frame_at(stamp_us);
        let at = match self.next {
            Some(next) if (stamped - next).abs() <= RATE / 50 => next,
            _ => stamped,
        };
        self.next = Some(at + frames as i64);
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_silent_and_apps_mix() {
        let mut t = Timeline::new(1);
        t.mix(1, 48_000, &[100; 960]);
        t.mix(1, 48_000, &[50; 960]);
        t.mix(1, 49_000, &[7; 4]);
        let got = t.read(1, 990_000, 1_040_000);
        assert_eq!(got[0], 0);
        assert_eq!(got[480 * 2], 150);
        assert_eq!(got[1000 * 2 - 480 * 0 - 40], 0);
        assert_eq!(got[(49_000 - 47_520) * 2], 7);
        assert!(t.read(0, 0, 1_000_000).iter().all(|s| *s == 0));
    }

    #[test]
    fn old_audio_is_not_replayed_after_wrapping() {
        let mut t = Timeline::new(0);
        t.mix(0, 0, &[9; 960]);
        t.mix(0, 48_000 * 20, &[5; 2]);
        assert_eq!(t.read(0, 18_000_000, 20_000_000).iter().filter(|s| **s != 0).count(), 0);
    }

    #[test]
    fn an_hour_of_jitter_and_a_drifting_device_stay_on_the_clock() {
        let mut cursor = Cursor::default();
        // A sound card running 0.05% fast delivers 480 frames every 9.995 ms.
        let mut last = 0;
        let mut stamp = 0.0f64;
        for i in 0..360_000 {
            stamp = i as f64 * 9_995.0;
            last = cursor.place(stamp as i64 + if i % 2 == 0 { 300 } else { -300 }, 480);
        }
        assert!((last - frame_at(stamp as i64)).abs() <= RATE / 40);
    }
}
