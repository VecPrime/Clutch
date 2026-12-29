//! The master clock. On Windows this is QueryPerformanceCounter, the same clock WASAPI stamps
//! audio packets with, so video and every audio track share one timeline.

/// Microseconds on the master clock.
#[cfg(windows)]
pub fn now_us() -> i64 {
    use std::sync::OnceLock;
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut f = 1;
        unsafe { let _ = QueryPerformanceFrequency(&mut f); }
        f.max(1)
    });
    let mut ticks = 0;
    unsafe { let _ = QueryPerformanceCounter(&mut ticks); }
    (ticks as i128 * 1_000_000 / frequency as i128) as i64
}

#[cfg(not(windows))]
pub fn now_us() -> i64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as i64 + 1_000_000
}

/// Places FFmpeg's video timestamps (which start at zero) on the master clock.
///
/// A cluster can only arrive after the moment it shows, so `arrival - pts` is the true offset plus
/// some delay that is never negative. The smallest value seen is the closest estimate.
#[derive(Default)]
pub struct VideoClock {
    offset_us: Option<i64>,
}

impl VideoClock {
    pub fn observe(&mut self, end_pts_us: i64, arrival_us: i64) {
        let sample = arrival_us - end_pts_us;
        self.offset_us = Some(self.offset_us.map_or(sample, |o| o.min(sample)));
    }

    pub fn to_master(&self, pts_us: i64) -> i64 {
        pts_us + self.offset_us.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_least_delayed_sample() {
        let mut clock = VideoClock::default();
        clock.observe(1_000_000, 5_300_000);
        clock.observe(2_000_000, 6_050_000);
        clock.observe(3_000_000, 7_400_000);
        assert_eq!(clock.to_master(0), 4_050_000);
    }
}
