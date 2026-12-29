use std::sync::Arc;

use clipcore::ffargs::Source;
use clipcore::policy::Window;
use clipcore::session::Shared;

use super::AudioPlan;

pub struct AudioCapture;

pub fn start_audio(_plan: AudioPlan, _shared: Arc<Shared>) -> AudioCapture {
    AudioCapture
}
pub fn watch_foreground(_changed: impl Fn() + Send + 'static) {}
pub fn foreground_window() -> Option<Window> {
    None
}
pub fn desktop_source() -> Source {
    Source::Test { width: 1280, height: 720 }
}
pub fn window_source(w: &Window) -> Source {
    Source::Test { width: w.width, height: w.height }
}
pub fn on_battery() -> bool {
    false
}
pub fn cpu_time_ms(_pid: u32) -> Option<u64> {
    None
}
pub fn yield_to_game(_pid: u32) {}
pub fn microphones() -> Vec<String> {
    Vec::new()
}
pub fn roots(_exe: &str) -> Vec<u32> {
    Vec::new()
}
pub fn running_apps() -> Vec<String> {
    Vec::new()
}
pub fn play_sound(_wav: &'static [u8]) {}
pub fn popup(_text: &str) {}
pub fn copy_file(_path: &std::path::Path) -> Result<(), String> {
    Err("Copying files needs Windows".into())
}
pub fn memory_mb(_pid: u32) -> u64 {
    0
}
pub fn start_elevated(_program: &std::path::Path, _arguments: &str) -> Result<Box<dyn FnOnce() + Send>, String> {
    Err("The benchmark needs Windows".into())
}
pub fn mic_meter(_device: String, _stop: Arc<std::sync::atomic::AtomicBool>, level: impl Fn(Result<f32, String>) + Send + 'static) {
    level(Ok(0.3));
}
pub fn free_space_gb(_folder: &std::path::Path) -> Option<u64> {
    None
}
pub fn watch_pad(_combo: impl Fn() -> clipcore::settings::Pad + Send + 'static, _pressed: impl Fn() + Send + 'static) {}
pub fn graphics_signature() -> String {
    String::new()
}
pub fn running(_exe: &str) -> bool {
    false
}
pub fn steam_folder() -> Option<std::path::PathBuf> {
    std::env::var_os("CLUTCH_STEAM").map(Into::into)
}
