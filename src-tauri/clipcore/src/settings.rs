use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Encoder { Auto, Nvenc, Amf, Qsv, X264 }

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Codec { H264, Hevc, Av1 }

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum RateMode { Cqp, Vbr, Cbr }

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum BufferMode { Ram, Disk }

/// How much work the encoder puts into each frame.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Preset { Performance, #[default] Balanced, Quality }

/// How one game (or everything, by default) is recorded.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Video {
    /// Output height in pixels; 0 means the size of the window.
    pub height: u32,
    pub fps: u32,
    pub rate_mode: RateMode,
    pub mbps: u32,
    pub cq: u32,
    pub keyframe_secs: u32,
    pub codec: Codec,
    pub preset: Preset,
}

impl Default for Video {
    fn default() -> Self {
        Video { height: 1080, fps: 60, rate_mode: RateMode::Vbr, mbps: 20, cq: 23, keyframe_secs: 1, codec: Codec::H264, preset: Preset::Balanced }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    /// Executable name, such as "cs2.exe".
    pub exe: String,
    pub name: String,
    pub video: Video,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Hotkeys {
    pub short: String,
    pub long: String,
    pub record: String,
    pub marker: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys { short: "Alt+F9".into(), long: "Alt+F10".into(), record: "Alt+F7".into(), marker: "Alt+F8".into() }
    }
}

/// Controller buttons that save the short replay.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Pad { Off, #[default] ViewY, ViewRb, Sticks }

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub video: Video,
    pub profiles: Vec<Profile>,
    pub encoder: Encoder,
    pub buffer_mode: BufferMode,
    pub buffer_secs: u32,
    pub short_secs: u32,
    pub long_secs: u32,
    pub hotkeys: Hotkeys,
    pub record_game_audio: bool,
    pub record_voice: bool,
    pub voice_apps: Vec<String>,
    pub record_mic: bool,
    /// Device name; empty for the Windows default.
    pub mic_device: String,
    pub noise_suppression: bool,
    /// Key that must be held for the microphone to be recorded; empty for always on.
    pub push_to_talk: String,
    /// Apps that are never treated as a game or recorded as voice chat.
    pub excluded_apps: Vec<String>,
    /// Apps to record even when they are not fullscreen.
    pub games: Vec<String>,
    pub record_desktop: bool,
    pub pause_on_battery: bool,
    pub pause_while_editing: bool,
    pub pause_protected: bool,
    pub folder: String,
    /// Off unless the user turns it on: old clips move to the Recycle Bin above `cap_gb`.
    pub auto_delete: bool,
    pub cap_gb: u32,
    pub chime: bool,
    /// Shows a small "Clip saved" notice over the game.
    pub popup: bool,
    /// Puts a finished Discord export on the clipboard.
    pub copy_discord: bool,
    /// Mark kills and wins reported by these games.
    pub auto_cs2: bool,
    pub auto_dota: bool,
    pub auto_league: bool,
    /// Also save a clip when that happens, not only mark it.
    pub auto_save: bool,
    pub pad: Pad,
    /// Show the session's clips after a game is closed.
    pub recap: bool,
    /// The first-run check has been seen.
    pub setup_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let list = |items: &[&str]| items.iter().map(|s| s.to_string()).collect();
        Settings {
            video: Video::default(),
            profiles: Vec::new(),
            encoder: Encoder::Auto,
            buffer_mode: BufferMode::Ram,
            buffer_secs: 60,
            short_secs: 30,
            long_secs: 60,
            hotkeys: Hotkeys::default(),
            record_game_audio: true,
            record_voice: true,
            voice_apps: list(&["Discord.exe"]),
            record_mic: true,
            mic_device: String::new(),
            noise_suppression: false,
            push_to_talk: String::new(),
            excluded_apps: list(&["Spotify.exe", "chrome.exe", "msedge.exe", "firefox.exe", "explorer.exe", "rustify.exe"]),
            games: Vec::new(),
            record_desktop: false,
            pause_on_battery: true,
            pause_while_editing: true,
            pause_protected: true,
            folder: String::new(),
            auto_delete: false,
            cap_gb: 50,
            chime: true,
            popup: true,
            copy_discord: true,
            auto_cs2: false,
            auto_dota: false,
            auto_league: true,
            auto_save: true,
            pad: Pad::ViewY,
            recap: true,
            setup_done: false,
        }
    }
}

impl Settings {
    pub fn video_for(&self, exe: &str) -> &Video {
        self.profiles.iter().find(|p| p.exe.eq_ignore_ascii_case(exe)).map_or(&self.video, |p| &p.video)
    }

    /// Keeps values in the ranges the engine can honour.
    pub fn clamp(&mut self) {
        let video = |v: &mut Video| {
            v.fps = v.fps.clamp(24, 120);
            v.mbps = v.mbps.clamp(2, 150);
            v.cq = v.cq.clamp(14, 40);
            v.keyframe_secs = v.keyframe_secs.clamp(1, 2);
            if v.height != 0 {
                v.height = v.height.clamp(480, 2160);
            }
        };
        video(&mut self.video);
        self.profiles.iter_mut().for_each(|p| video(&mut p.video));
        self.cap_gb = self.cap_gb.clamp(5, 20_000);
        self.buffer_secs = self.buffer_secs.clamp(15, 300);
        self.short_secs = self.short_secs.clamp(5, self.buffer_secs);
        self.long_secs = self.long_secs.clamp(5, self.buffer_secs);
    }

    /// Room for the whole buffer at this bitrate, with headroom for spikes.
    pub fn ring_bytes(&self, video: &Video) -> usize {
        // Constant quality has no bitrate to go by, so assume a generous one.
        let mbps = if video.rate_mode == RateMode::Cqp { video.mbps.max(50) } else { video.mbps };
        (self.buffer_secs + video.keyframe_secs + 1) as usize * mbps as usize * 1_000_000 / 8 * 13 / 10
    }
}
