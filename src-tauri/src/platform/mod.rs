//! Everything that talks to Windows. The other version exists so the app can be built and
//! exercised on a development machine; it is never shipped.
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
#[cfg(windows)]
mod popup;
#[cfg(windows)]
pub use popup::popup;
#[cfg(windows)]
mod pad;
#[cfg(windows)]
pub use pad::watch_pad;
#[cfg(windows)]
mod extra;
#[cfg(windows)]
pub use extra::*;
#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use self::other::*;

/// Which apps feed which audio track.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioPlan {
    /// The game's process, or `None` for the whole desktop.
    pub game_pid: Option<u32>,
    /// On the desktop, one app that must be left out.
    pub leave_out: Option<String>,
    pub game: bool,
    pub voice_apps: Vec<String>,
    /// The voice apps' processes, so one opened or restarted mid-game is picked up.
    pub voice_pids: Vec<u32>,
    pub mic: bool,
    pub mic_device: String,
    pub push_to_talk: String,
}
