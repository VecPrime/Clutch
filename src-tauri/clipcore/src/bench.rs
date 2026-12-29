//! Reads a PresentMon log and compares frame times with recording off and on.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Frames {
    pub fps: f64,
    /// Frame rate of the slowest 1% of frames.
    pub low: f64,
    pub count: usize,
}

pub fn summarise(mut ms: Vec<f64>) -> Frames {
    if ms.is_empty() {
        return Frames::default();
    }
    let total: f64 = ms.iter().sum();
    let count = ms.len();
    ms.sort_by(|a, b| b.total_cmp(a));
    let worst = (count / 100).max(1);
    let slow: f64 = ms[..worst].iter().sum::<f64>() / worst as f64;
    Frames { fps: count as f64 * 1000.0 / total, low: 1000.0 / slow, count }
}

/// Frame times of one program between two moments, in seconds from the first row of the log.
pub fn window(csv: &str, exe: &str, from: f64, to: f64) -> Vec<f64> {
    let mut lines = csv.lines();
    let Some(header) = lines.next() else { return Vec::new() };
    let column = |name: &str| header.split(',').position(|h| h.trim_start_matches('\u{feff}').eq_ignore_ascii_case(name));
    let (Some(app), Some(time), Some(ms)) = (column("Application"), column("TimeInSeconds"), column("msBetweenPresents")) else { return Vec::new() };
    let mut start = None;
    lines.filter_map(|line| {
        let cells: Vec<&str> = line.split(',').collect();
        let at: f64 = cells.get(time)?.parse().ok()?;
        let at = at - *start.get_or_insert(at);
        let value: f64 = cells.get(ms)?.parse().ok()?;
        (cells.get(app)?.eq_ignore_ascii_case(exe) && at >= from && at < to && value > 0.0).then_some(value)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_by_time_and_program() {
        let csv = "Application,ProcessID,TimeInSeconds,msBetweenPresents\ngame.exe,1,5.0,10\nother.exe,2,5.1,50\ngame.exe,1,6.0,10\ngame.exe,1,45.0,20\n";
        let off = summarise(window(csv, "Game.exe", 0.0, 30.0));
        assert_eq!((off.count, off.fps.round()), (2, 100.0));
        assert_eq!(summarise(window(csv, "game.exe", 36.0, 66.0)).fps.round(), 50.0);
        assert_eq!(summarise(Vec::new()), Frames::default());
    }
}
