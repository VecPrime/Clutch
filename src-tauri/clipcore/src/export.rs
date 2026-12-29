//! Turning buffered footage into clips, and clips into trims, thumbnails and social formats.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::audio::{Timeline, TRACKS, TRACK_NAMES};
use crate::library::{self, Meta};
use crate::proc;
use crate::ring::Segment;
use crate::session::Recording;
use crate::wav::Wav;

fn s(x: impl AsRef<std::ffi::OsStr>) -> String {
    x.as_ref().to_string_lossy().into_owned()
}

fn base() -> Vec<String> {
    ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"].map(String::from).to_vec()
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Job {
    pub output: PathBuf,
    pub tracks: Vec<usize>,
    pub denoise: bool,
    pub meta: Meta,
}

/// Writes the raw footage to disk as fast as possible. Muxing to .mp4 happens afterwards, and
/// if the app dies in between, the files are still there to be finished on the next start.
pub fn dump(dir: &Path, segments: &[Segment], audio: &Mutex<Timeline>, job: &Job) -> Result<(), String> {
    let io = |e: std::io::Error| format!("Could not write the clip: {e}");
    fs::create_dir_all(dir).map_err(io)?;
    for (i, segment) in segments.iter().enumerate() {
        segment.write(&dir.join(format!("part{i}.mkv"))).map_err(io)?;
    }
    for &track in &job.tracks {
        let mut wav = Wav::create(&dir.join(format!("track{track}.wav"))).map_err(io)?;
        for segment in segments {
            // The last frame stays on screen for about one frame more.
            let samples = audio.lock().unwrap().read(track, segment.start_us, segment.end_us + 16_000);
            wav.write(&samples).map_err(io)?;
        }
        wav.finish().map_err(io)?;
    }
    fs::write(dir.join("job.json"), serde_json::to_vec(job).map_err(|e| e.to_string())?).map_err(io)
}

/// Remuxes a dumped folder into the finished .mp4 (video copied, audio to AAC) and removes it.
pub fn finish(ffmpeg: &Path, dir: &Path) -> Result<PathBuf, String> {
    let job: Job = serde_json::from_slice(&fs::read(dir.join("job.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut parts: Vec<(usize, PathBuf)> = fs::read_dir(dir).map_err(|e| e.to_string())?.flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            Some((name.strip_prefix("part")?.strip_suffix(".mkv")?.parse().ok()?, e.path()))
        })
        .collect();
    parts.sort();
    if parts.is_empty() {
        return Err("There was no video to save".into());
    }
    let mut args = base();
    if parts.len() == 1 {
        args.extend(["-i".into(), s(&parts[0].1)]);
    } else {
        let list = dir.join("parts.txt");
        let text: String = parts.iter().map(|(i, _)| format!("file 'part{i}.mkv'\n")).collect();
        fs::write(&list, text).map_err(|e| e.to_string())?;
        args.extend(["-f", "concat", "-safe", "0", "-i"].map(String::from));
        args.push(s(&list));
    }
    let tracks: Vec<usize> = job.tracks.iter().copied().filter(|t| dir.join(format!("track{t}.wav")).exists()).collect();
    for t in &tracks {
        args.extend(["-i".into(), s(dir.join(format!("track{t}.wav")))]);
    }
    args.extend(["-map", "0:v:0"].map(String::from));
    for (i, t) in tracks.iter().enumerate() {
        args.extend(["-map".into(), format!("{}:a:0", i + 1)]);
        // Editors show the handler name; players show the title.
        args.extend([format!("-metadata:s:a:{i}"), format!("title={}", TRACK_NAMES[*t]), format!("-metadata:s:a:{i}"), format!("handler_name={}", TRACK_NAMES[*t])]);
        if *t == TRACKS - 1 && job.denoise {
            args.extend([format!("-filter:a:{i}"), "highpass=f=80,afftdn=nf=-25".into()]);
        }
    }
    args.extend(["-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-shortest", "-movflags", "+faststart"].map(String::from));
    args.push(s(&job.output));
    proc::run(ffmpeg, &args)?;
    library::write_meta(&job.output, &job.meta).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(dir);
    Ok(job.output)
}

/// Turns a finished manual recording folder into the same kind of job.
pub fn finish_recording(ffmpeg: &Path, recording: &Recording, job: &Job) -> Result<PathBuf, String> {
    fs::write(recording.dir.join("job.json"), serde_json::to_vec(job).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    finish(ffmpeg, &recording.dir)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Info {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub video: String,
    pub tracks: Vec<String>,
}

pub fn probe(ffprobe: &Path, clip: &Path) -> Result<Info, String> {
    let out = proc::command(ffprobe)
        .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,codec_name,width,height:stream_tags=title,handler_name", "-of", "json"])
        .arg(clip).output().map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| "That file could not be read".to_string())?;
    let mut info = Info { duration: json["format"]["duration"].as_str().and_then(|d| d.parse().ok()).ok_or("That file could not be read")?, ..Default::default() };
    for stream in json["streams"].as_array().into_iter().flatten() {
        match stream["codec_type"].as_str() {
            Some("video") if info.width == 0 => {
                info.width = stream["width"].as_u64().unwrap_or(0) as u32;
                info.height = stream["height"].as_u64().unwrap_or(0) as u32;
                info.video = stream["codec_name"].as_str().unwrap_or("").into();
            }
            Some("audio") => {
                let tags = &stream["tags"];
                let name = tags["title"].as_str().or(tags["handler_name"].as_str()).filter(|n| *n != "SoundHandler");
                info.tracks.push(name.map_or(format!("Track {}", info.tracks.len() + 1), String::from));
            }
            _ => {}
        }
    }
    Ok(info)
}

/// Volume per audio track, 0 to mute. An empty list leaves every track alone.
fn audible(volumes: &[f32], tracks: usize) -> Vec<(usize, f32)> {
    (0..tracks).map(|i| (i, volumes.get(i).copied().unwrap_or(1.0))).filter(|(_, v)| *v > 0.001).collect()
}

/// A lossless cut. Video is always copied; audio is only re-encoded where the volume changed.
pub fn trim_args(input: &Path, output: &Path, start: f64, end: f64, volumes: &[f32], tracks: usize) -> Vec<String> {
    let mut args = base();
    args.extend(["-ss".into(), format!("{start:.3}"), "-i".into(), s(input), "-t".into(), format!("{:.3}", end - start)]);
    args.extend(["-map", "0:v:0", "-c:v", "copy", "-avoid_negative_ts", "make_zero"].map(String::from));
    for (out, (i, volume)) in audible(volumes, tracks).into_iter().enumerate() {
        args.extend(["-map".into(), format!("0:a:{i}")]);
        if (volume - 1.0).abs() < 0.001 {
            args.extend([format!("-c:a:{out}"), "copy".into()]);
        } else {
            args.extend([format!("-c:a:{out}"), "aac".into(), format!("-b:a:{out}"), "192k".into(), format!("-filter:a:{out}"), format!("volume={volume:.3}")]);
        }
    }
    args.extend(["-movflags".into(), "+faststart".into(), s(output)]);
    args
}

/// Mixes every audible track into one, because sites and chat apps only play the first.
fn mix(volumes: &[f32], tracks: usize) -> Option<String> {
    let on = audible(volumes, tracks);
    if on.is_empty() {
        return None;
    }
    let mut graph = String::new();
    for (n, (i, v)) in on.iter().enumerate() {
        graph += &format!("[0:a:{i}]volume={v:.3}[a{n}];");
    }
    for n in 0..on.len() {
        graph += &format!("[a{n}]");
    }
    graph += &format!("amix=inputs={}:normalize=0,alimiter=limit=0.95[aout]", on.len());
    Some(graph)
}

fn still(input: &Path, at: f64) -> Vec<String> {
    let mut args = base();
    args.extend(["-ss".into(), format!("{:.3}", at.max(0.0)), "-i".into(), s(input), "-frames:v".into(), "1".into()]);
    args
}

/// A small picture for the library grid.
pub fn preview(ffmpeg: &Path, input: &Path, output: &Path, at: f64) -> Result<(), String> {
    let mut args = still(input, at);
    args.extend(["-vf".into(), "scale=480:-2".into(), "-q:v".into(), "4".into(), s(output)]);
    proc::run(ffmpeg, &args)
}

/// The exact frame at `at`, 1280x720, always under 2 MB. Falls back from PNG to JPEG.
pub fn thumbnail(ffmpeg: &Path, input: &Path, at: f64, png: &Path) -> Result<PathBuf, String> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let fit = "scale=1280:720:force_original_aspect_ratio=decrease:flags=lanczos,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1";
    let shoot = |output: &Path, extra: &[&str]| -> Result<u64, String> {
        let mut args = still(input, at);
        args.extend(["-vf".into(), fit.into()]);
        args.extend(extra.iter().map(|x| x.to_string()));
        args.push(s(output));
        proc::run(ffmpeg, &args)?;
        fs::metadata(output).map(|m| m.len()).map_err(|_| "There is no frame at that point".into())
    };
    if shoot(png, &[])? < LIMIT {
        return Ok(png.into());
    }
    let _ = fs::remove_file(png);
    let jpg = png.with_extension("jpg");
    for quality in ["2", "4", "7", "12"] {
        if shoot(&jpg, &["-q:v", quality])? < LIMIT {
            return Ok(jpg);
        }
    }
    Err("That frame would not fit under 2 MB".into())
}

/// Twelve frames side by side, to lie behind the trim timeline. Only keyframes are decoded.
pub fn filmstrip(ffmpeg: &Path, input: &Path, duration: f64, output: &Path) -> Result<(), String> {
    let rate = 12.0 / duration.max(0.5);
    let mut args = base();
    args.extend(["-skip_frame".into(), "nokey".into(), "-i".into(), s(input), "-an".into()]);
    args.extend(["-vf".into(), format!("fps={rate:.5}:round=up,scale=160:90:force_original_aspect_ratio=increase,crop=160:90,tpad=stop_mode=clone:stop=12,tile=12x1"), "-frames:v".into(), "1".into(), "-q:v".into(), "5".into(), s(output)]);
    proc::run(ffmpeg, &args)
}

/// Video bitrate, in kbit/s, that fits `seconds` under `limit_mb`, and the height to use for it.
pub fn budget(seconds: f64, limit_mb: f64, source_height: u32) -> Result<(u32, u32), String> {
    let total = limit_mb * 1024.0 * 1024.0 * 8.0 / 1000.0 / seconds.max(0.5);
    // Leave 5% for the container and the encoder's overshoot, then take off the audio.
    let video = total * 0.95 - 96.0;
    if video < 80.0 {
        return Err(format!("{seconds:.0} seconds is too long for {limit_mb:.0} MB. Trim it shorter or pick a bigger limit."));
    }
    let height = match video as u32 {
        0..600 => 360,
        600..1500 => 480,
        1500..3500 => 720,
        _ => 1080,
    };
    Ok((video as u32, height.min(source_height)))
}

/// Two-pass H.264 aimed at a size limit, checked and lowered again if it still comes out over.
#[allow(clippy::too_many_arguments)]
pub fn discord(ffmpeg: &Path, input: &Path, output: &Path, start: f64, end: f64, limit_mb: f64, info: &Info, volumes: &[f32]) -> Result<(), String> {
    let (mut kbps, height) = budget(end - start, limit_mb, info.height)?;
    let log = output.with_extension("passlog");
    let limit = (limit_mb * 1024.0 * 1024.0) as u64;
    let result = (|| {
        for _ in 0..3 {
            for pass in [1, 2] {
                let mut args = base();
                args.extend(["-ss".into(), format!("{start:.3}"), "-t".into(), format!("{:.3}", end - start), "-i".into(), s(input)]);
                let video = format!("[0:v:0]scale=-2:{height}:flags=lanczos,fps=fps='min(60,source_fps)'[vout]");
                let audio = (pass == 2).then(|| mix(volumes, info.tracks.len())).flatten();
                args.extend(["-filter_complex".into(), audio.as_ref().map_or(video.clone(), |a| format!("{video};{a}")), "-map".into(), "[vout]".into()]);
                args.extend(["-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p"].map(String::from));
                args.extend(["-b:v".into(), format!("{kbps}k"), "-maxrate".into(), format!("{}k", kbps * 3 / 2), "-bufsize".into(), format!("{}k", kbps * 2)]);
                args.extend(["-pass".into(), pass.to_string(), "-passlogfile".into(), s(&log)]);
                if pass == 1 {
                    args.extend(["-an", "-f", "null", "-"].map(String::from));
                } else {
                    if audio.is_some() {
                        args.extend(["-map", "[aout]", "-c:a", "aac", "-b:a", "96k"].map(String::from));
                    }
                    args.extend(["-movflags".into(), "+faststart".into(), s(output)]);
                }
                proc::run(ffmpeg, &args)?;
            }
            if fs::metadata(output).map_err(|e| e.to_string())?.len() < limit {
                return Ok(());
            }
            kbps = kbps * 85 / 100;
        }
        let _ = fs::remove_file(output);
        Err("It would not fit under the limit. Trim it shorter.".into())
    })();
    for ext in ["passlog-0.log", "passlog-0.log.mbtree"] {
        let _ = fs::remove_file(output.with_extension(ext));
    }
    result
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Layout { Blur, Crop, Split }

/// A rectangle as fractions of the source picture.
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Area { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

impl Area {
    fn crop(&self) -> String {
        let f = |v: f64, lo: f64, hi: f64| v.max(lo).min(hi);
        let (w, h) = (f(self.w, 0.05, 1.0), f(self.h, 0.05, 1.0));
        format!("crop=trunc(iw*{w:.4}/2)*2:trunc(ih*{h:.4}/2)*2:iw*{:.4}:ih*{:.4}", f(self.x, 0.0, 1.0 - w), f(self.y, 0.0, 1.0 - h))
    }
}

pub fn vertical_filter(layout: Layout, facecam: Area) -> String {
    let fill = |w: u32, h: u32| format!("scale={w}:{h}:force_original_aspect_ratio=increase:flags=lanczos,crop={w}:{h}");
    match layout {
        Layout::Crop => format!("[0:v:0]{},setsar=1[vout]", fill(1080, 1920)),
        Layout::Blur => format!(
            "[0:v:0]split[b][f];[b]{},gblur=sigma=28,eq=brightness=-0.08[bg];[f]scale=1080:-2:flags=lanczos[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1[vout]",
            fill(1080, 1920)),
        Layout::Split => format!(
            "[0:v:0]split[c][g];[c]{},{}[top];[g]{}[bottom];[top][bottom]vstack,setsar=1[vout]",
            facecam.crop(), fill(1080, 640), fill(1080, 1280)),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn vertical(ffmpeg: &Path, input: &Path, output: &Path, start: f64, end: f64, layout: Layout, facecam: Area, info: &Info, volumes: &[f32]) -> Result<(), String> {
    let mut args = base();
    args.extend(["-ss".into(), format!("{start:.3}"), "-t".into(), format!("{:.3}", end - start), "-i".into(), s(input)]);
    let video = vertical_filter(layout, facecam);
    let audio = mix(volumes, info.tracks.len());
    args.extend(["-filter_complex".into(), audio.as_ref().map_or(video.clone(), |a| format!("{video};{a}")), "-map".into(), "[vout]".into()]);
    args.extend(["-c:v", "libx264", "-preset", "medium", "-crf", "19", "-pix_fmt", "yuv420p"].map(String::from));
    if audio.is_some() {
        args.extend(["-map", "[aout]", "-c:a", "aac", "-b:a", "192k"].map(String::from));
    }
    args.extend(["-movflags".into(), "+faststart".into(), s(output)]);
    proc::run(ffmpeg, &args)
}

/// The loudest moment of each audio track in decibels; silence is about -91.
pub fn loudness(ffmpeg: &Path, input: &Path, tracks: usize) -> Vec<f64> {
    (0..tracks).map(|i| {
        let map = format!("0:a:{i}");
        let out = proc::command(ffmpeg).args(["-hide_banner", "-nostdin", "-i"]).arg(input)
            .args(["-map", map.as_str(), "-af", "volumedetect", "-f", "null", "-"]).output();
        let text = out.map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_default();
        text.split("max_volume:").nth(1).and_then(|t| t.split_whitespace().next()?.parse().ok()).unwrap_or(-91.0)
    }).collect()
}

/// One stretch of one clip, on its way into a montage.
pub struct Part {
    pub input: PathBuf,
    pub start: f64,
    pub end: f64,
    pub tracks: usize,
}

/// One part brought to the montage's size, frame rate and stereo sound, so clips from
/// different games can be joined. `vertical` is 9:16.
fn part_args(p: &Part, vertical: Option<Layout>, output: &Path) -> Vec<String> {
    let mut args = base();
    let len = p.end - p.start;
    args.extend(["-ss".into(), format!("{:.3}", p.start), "-t".into(), format!("{len:.3}"), "-i".into(), s(&p.input)]);
    let fill = "scale=1080:1920:force_original_aspect_ratio=increase:flags=lanczos,crop=1080:1920";
    let end = "fps=60,setsar=1,format=yuv420p[v];";
    let mut graph = match vertical {
        None => format!("[0:v:0]scale=1920:1080:force_original_aspect_ratio=decrease:flags=lanczos,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,{end}"),
        Some(Layout::Blur) => format!("[0:v:0]split[b][f];[b]{fill},gblur=sigma=28,eq=brightness=-0.08[bg];[f]scale=1080:-2:flags=lanczos[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,{end}"),
        Some(_) => format!("[0:v:0]{fill},{end}"),
    };
    // Sound is padded or cut to the picture's length, or later parts would drift.
    let fit = format!("aresample=48000,aformat=channel_layouts=stereo,apad,atrim=0:{len:.3}[a]");
    graph += &match p.tracks {
        0 => format!("anullsrc=r=48000:cl=stereo,atrim=0:{len:.3}[a]"),
        1 => format!("[0:a:0]{fit}"),
        n => {
            let all: String = (0..n).map(|t| format!("[0:a:{t}]")).collect();
            format!("{all}amix=inputs={n}:normalize=0,alimiter=limit=0.95,{fit}")
        }
    };
    args.extend(["-filter_complex".into(), graph]);
    // Sound stays uncompressed here, so the joins have no gaps or clicks.
    args.extend(["-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "medium", "-crf", "19", "-c:a", "pcm_s16le"].map(String::from));
    args.push(s(output));
    args
}

/// Joins stretches of clips into one video. Parts are rendered one at a time, which keeps memory
/// low however many there are, then joined without encoding the picture again.
pub fn montage(ffmpeg: &Path, parts: &[Part], vertical: Option<Layout>, work: &Path, output: &Path) -> Result<(), String> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let done = (|| {
        let mut list = String::new();
        for (i, part) in parts.iter().enumerate() {
            let name = format!("part{i}.mkv");
            proc::run(ffmpeg, &part_args(part, vertical, &work.join(&name)))?;
            // Read beside the list itself, so no folder name ever needs quoting.
            list += &format!("file '{name}'\n");
        }
        let listed = work.join("list.txt");
        std::fs::write(&listed, list).map_err(|e| e.to_string())?;
        let mut args = base();
        args.extend(["-f", "concat", "-i"].map(String::from));
        args.push(s(&listed));
        args.extend(["-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(String::from));
        args.push(s(output));
        proc::run(ffmpeg, &args)
    })();
    let _ = std::fs::remove_dir_all(work);
    done
}

/// Splits each audio track into its own small file, so the trimmer can play and mix them live.
pub fn split_tracks(ffmpeg: &Path, input: &Path, dir: &Path, stem: &str, tracks: usize) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let out: Vec<PathBuf> = (0..tracks).map(|i| dir.join(format!("{stem}-{i}.m4a"))).collect();
    if out.iter().all(|p| p.exists()) {
        return Ok(out);
    }
    let mut args = base();
    args.extend(["-i".into(), s(input)]);
    for (i, path) in out.iter().enumerate() {
        args.extend(["-map".into(), format!("0:a:{i}"), "-c".into(), "copy".into(), s(path)]);
    }
    proc::run(ffmpeg, &args)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muted_tracks_are_dropped_and_untouched_ones_copied() {
        let a = trim_args(Path::new("a.mp4"), Path::new("b.mp4"), 1.0, 5.0, &[1.0, 0.0, 0.5], 3).join(" ");
        assert!(a.contains("-map 0:a:0 -c:a:0 copy"));
        assert!(!a.contains("0:a:1"));
        assert!(a.contains("-map 0:a:2 -c:a:1 aac"));
        assert!(a.contains("-t 4.000"));
    }

    #[test]
    fn budgets_leave_headroom() {
        let (kbps, height) = budget(30.0, 10.0, 1080).unwrap();
        assert!((kbps as f64 + 96.0) * 30.0 / 8.0 < 10.0 * 1048.576);
        assert_eq!(height, 720);
        assert!(budget(600.0, 10.0, 1080).is_err());
    }
}
