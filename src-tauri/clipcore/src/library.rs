//! Clips on disk: naming, their details, listing and the storage cap.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Meta {
    pub starred: bool,
    /// Marker positions in seconds from the start of the clip.
    pub markers: Vec<f64>,
    /// Every marker was added by the game, not by hand, so it does not protect the clip.
    pub auto: bool,
    pub duration: f64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub path: String,
    pub name: String,
    pub game: String,
    pub bytes: u64,
    pub modified: u64,
    pub meta: Meta,
    /// Only clips Clutch made may be removed by the storage cap.
    pub ours: bool,
}

/// A folder name that Windows accepts.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c) && !c.is_control()).collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).chars().take(60).collect::<String>();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "LPT1", "LPT2"];
    if cleaned.is_empty() {
        "Desktop".into()
    } else if reserved.iter().any(|r| cleaned.eq_ignore_ascii_case(r)) {
        format!("{cleaned} game")
    } else {
        cleaned
    }
}

/// `Folder/Game/2026-12-29_18-04-55.mp4`, with a number added if that second is taken.
pub fn new_clip_path(folder: &Path, game: &str) -> std::io::Result<PathBuf> {
    let dir = folder.join(safe_name(game));
    fs::create_dir_all(&dir)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut path = dir.join(format!("{stamp}.mp4"));
    let mut n = 2;
    loop {
        // Creating the details file claims the name, so two saves in the same second cannot share it.
        if !path.exists() {
            match fs::OpenOptions::new().write(true).create_new(true).open(meta_path(&path)) {
                Ok(_) => return Ok(path),
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
                Err(_) => {}
            }
        }
        path = dir.join(format!("{stamp}_{n}.mp4"));
        n += 1;
    }
}

pub fn meta_path(clip: &Path) -> PathBuf {
    let name = clip.file_name().unwrap_or_default().to_string_lossy().into_owned();
    clip.with_file_name(format!(".{name}.json"))
}

pub fn read_meta(clip: &Path) -> Option<Meta> {
    serde_json::from_slice(&fs::read(meta_path(clip)).ok()?).ok()
}

pub fn write_meta(clip: &Path, meta: &Meta) -> std::io::Result<()> {
    let path = meta_path(clip);
    // Windows will not overwrite a hidden file in place, so replace it.
    let _ = fs::remove_file(&path);
    fs::write(&path, serde_json::to_vec(meta)?)
}

/// Renames a clip and its details, keeping the extension and never overwriting.
pub fn rename(clip: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('.') || safe_name(name) != name {
        return Err("Use a shorter name without < > : \" / \\ | ? *".into());
    }
    let ext = clip.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let to = clip.with_file_name(format!("{name}.{ext}"));
    if to == clip {
        return Ok(to);
    }
    // Windows ignores case, so a change of capitals alone finds the file itself.
    let same = to.to_string_lossy().to_lowercase() == clip.to_string_lossy().to_lowercase();
    if to.exists() && !same {
        return Err("A clip with that name already exists".into());
    }
    let meta = read_meta(clip);
    fs::rename(clip, &to).map_err(|e| format!("Could not rename it: {e}"))?;
    if let Some(meta) = meta {
        let _ = fs::remove_file(meta_path(clip));
        write_meta(&to, &meta).map_err(|e| e.to_string())?;
    }
    Ok(to)
}

fn is_video(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["mp4", "mkv"].iter().any(|v| e.eq_ignore_ascii_case(v)))
}

/// Every clip in the folder and its game subfolders, newest first.
pub fn scan(folder: &Path) -> Vec<Clip> {
    let mut clips = Vec::new();
    let Ok(games) = fs::read_dir(folder) else { return clips };
    for game in games.flatten().filter(|g| g.path().is_dir()) {
        let name = game.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        for file in fs::read_dir(game.path()).into_iter().flatten().flatten() {
            let path = file.path();
            let Ok(info) = file.metadata() else { continue };
            if !info.is_file() || !is_video(&path) || file.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let meta = read_meta(&path);
            clips.push(Clip {
                name: file.file_name().to_string_lossy().into_owned(),
                game: name.clone(),
                bytes: info.len(),
                modified: info.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()),
                ours: meta.is_some(),
                meta: meta.unwrap_or_default(),
                path: path.to_string_lossy().into_owned(),
            });
        }
    }
    clips.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.name.cmp(&a.name)));
    clips
}

/// The oldest unstarred, unmarked clips to delete so the total fits under the cap.
pub fn over_cap(clips: &[Clip], cap_bytes: u64) -> Vec<String> {
    let mut total: u64 = clips.iter().map(|c| c.bytes).sum();
    let mut doomed = Vec::new();
    if cap_bytes == 0 {
        return doomed;
    }
    // Never the newest clip, even if it is larger than the cap on its own.
    for clip in clips.iter().skip(1).rev() {
        if total <= cap_bytes {
            break;
        }
        if clip.ours && !clip.meta.starred && (clip.meta.markers.is_empty() || clip.meta.auto) {
            total -= clip.bytes;
            doomed.push(clip.path.clone());
        }
    }
    doomed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(name: &str, starred: bool, marked: bool, ours: bool) -> Clip {
        Clip { path: name.into(), name: name.into(), game: "g".into(), bytes: 10, modified: 0, ours,
            meta: Meta { starred, markers: if marked { vec![1.0] } else { vec![] }, duration: 1.0, auto: false } }
    }

    #[test]
    fn renaming_keeps_details_and_refuses_bad_names() {
        let dir = std::env::temp_dir().join(format!("clipcore-rename-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.mp4");
        fs::write(&a, b"x").unwrap();
        fs::write(dir.join("taken.mp4"), b"y").unwrap();
        write_meta(&a, &Meta { starred: true, ..Meta::default() }).unwrap();
        assert!(rename(&a, "taken").is_err() && rename(&a, "../up").is_err() && rename(&a, "").is_err());
        let b = rename(&a, "Ace clutch").unwrap();
        assert!(b.exists() && !a.exists() && read_meta(&b).unwrap().starred);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cap_spares_starred_marked_newest_and_foreign_files() {
        // Newest first, as scan returns them.
        let clips = [clip("new", false, false, true), clip("foreign", false, false, false), clip("marked", false, true, true),
            clip("plain", false, false, true), clip("star", true, false, true), clip("oldest", false, false, true)];
        assert_eq!(over_cap(&clips, 45), ["oldest", "plain"]);
        assert_eq!(over_cap(&clips, 0), Vec::<String>::new());
        assert_eq!(over_cap(&clips, 1), ["oldest", "plain"]);
    }

    #[test]
    fn folder_names_are_safe() {
        assert_eq!(safe_name("Counter-Strike 2: Source?"), "Counter-Strike 2 Source");
        assert_eq!(safe_name("..."), "Desktop");
        assert_eq!(safe_name("con"), "con game");
    }
}
