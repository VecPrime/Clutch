use std::path::Path;
use std::process::{Command, Stdio};

/// A child process that never opens a console window.
pub fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window, and below-normal priority so exports and saves give way to a game.
        c.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    c
}

/// Runs FFmpeg to completion, returning the tail of its error output if it fails.
pub fn run(ffmpeg: &Path, args: &[String]) -> Result<(), String> {
    let out = command(ffmpeg).args(args).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| format!("FFmpeg did not start: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    let tail: Vec<&str> = text.lines().rev().take(4).collect();
    Err(tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
}
