//! Builds the capture command. Frames stay on the graphics card from capture to encoder.

use crate::settings::{Codec, Encoder, Preset, RateMode, Video};

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A game window, through Windows Graphics Capture.
    Window { handle: u64, width: u32, height: u32 },
    Monitor { handle: u64, width: u32, height: u32 },
    /// A generated picture, used by the tests and when developing away from Windows.
    Test { width: u32, height: u32 },
}

pub const HARDWARE: [Encoder; 3] = [Encoder::Nvenc, Encoder::Amf, Encoder::Qsv];

pub fn codec_name(encoder: Encoder, codec: Codec) -> &'static str {
    match (encoder, codec) {
        (Encoder::Nvenc, Codec::H264) => "h264_nvenc",
        (Encoder::Nvenc, Codec::Hevc) => "hevc_nvenc",
        (Encoder::Nvenc, Codec::Av1) => "av1_nvenc",
        (Encoder::Amf, Codec::H264) => "h264_amf",
        (Encoder::Amf, Codec::Hevc) => "hevc_amf",
        (Encoder::Amf, Codec::Av1) => "av1_amf",
        (Encoder::Qsv, Codec::H264) => "h264_qsv",
        (Encoder::Qsv, Codec::Hevc) => "hevc_qsv",
        (Encoder::Qsv, Codec::Av1) => "av1_qsv",
        (_, Codec::H264) => "libx264",
        (_, Codec::Hevc) => "libx265",
        (_, Codec::Av1) => "libsvtav1",
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Encodes a handful of frames to find out whether a hardware encoder really works here.
pub fn probe(encoder: Encoder, codec: Codec) -> Vec<String> {
    strings(&["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=640x360:r=30:d=0.2",
        "-pix_fmt", "nv12", "-c:v", codec_name(encoder, codec), "-f", "null", "-"])
}

/// Output size: the chosen height at the window's shape, both sides even.
pub fn output_size(width: u32, height: u32, wanted: u32) -> (u32, u32) {
    let (width, height) = (width.max(2), height.max(2));
    // Never scale up: it costs bits and adds nothing.
    let h = if wanted == 0 || wanted > height { height } else { wanted };
    let w = (width as u64 * h as u64 / height as u64) as u32;
    (w & !1, h & !1)
}

fn graph(source: &Source, encoder: Encoder, video: &Video, convert: bool) -> String {
    let fps = video.fps;
    let (capture, hardware) = match *source {
        Source::Window { handle, width, height } | Source::Monitor { handle, width, height } => {
            let (w, h) = output_size(width, height, video.height);
            let key = if matches!(source, Source::Window { .. }) { "hwnd" } else { "hmonitor" };
            // max_framerate caps capture at the chosen rate, whatever the monitor runs at.
            let grab = format!("gfxcapture={key}={handle}:max_framerate={fps}:width={w}:height={h}:resize_mode=scale_aspect");
            (if convert { format!("{grab},scale_d3d11=format=nv12") } else { grab }, true)
        }
        Source::Test { width, height } => {
            let (w, h) = output_size(width, height, video.height);
            (format!("testsrc2=s={w}x{h}:r={fps},realtime,format=nv12"), false)
        }
    };
    let tail = match (hardware, encoder) {
        (true, Encoder::Qsv) => ",hwmap=derive_device=qsv,format=qsv",
        // The processor encoder is the only path that copies frames out of video memory.
        (true, Encoder::X264 | Encoder::Auto) => ",hwdownload,format=nv12",
        _ => "",
    };
    format!("{capture}{tail}[v]")
}

fn rate(encoder: Encoder, video: &Video) -> Vec<String> {
    let target = format!("{}M", video.mbps);
    let peak = format!("{}M", video.mbps * 3 / 2);
    let buffer = format!("{}M", video.mbps * 2);
    let cq = video.cq.to_string();
    let (b, p, s) = (target.as_str(), peak.as_str(), buffer.as_str());
    match (encoder, video.rate_mode) {
        (Encoder::Nvenc, RateMode::Cqp) => strings(&["-rc", "constqp", "-qp", &cq]),
        (Encoder::Nvenc, RateMode::Vbr) => strings(&["-rc", "vbr", "-b:v", b, "-maxrate", p, "-bufsize", s]),
        (Encoder::Nvenc, RateMode::Cbr) => strings(&["-rc", "cbr", "-b:v", b, "-maxrate", b, "-bufsize", s]),
        (Encoder::Amf, RateMode::Cqp) => strings(&["-rc", "cqp", "-qp_i", &cq, "-qp_p", &cq]),
        (Encoder::Amf, RateMode::Vbr) => strings(&["-rc", "vbr_peak", "-b:v", b, "-maxrate", p, "-bufsize", s]),
        (Encoder::Amf, RateMode::Cbr) => strings(&["-rc", "cbr", "-b:v", b, "-maxrate", b, "-bufsize", s]),
        (Encoder::Qsv, RateMode::Cqp) => strings(&["-global_quality", &cq]),
        (_, RateMode::Cqp) => strings(&["-crf", &cq]),
        (_, RateMode::Vbr) => strings(&["-b:v", b, "-maxrate", p, "-bufsize", s]),
        (_, RateMode::Cbr) => strings(&["-b:v", b, "-minrate", b, "-maxrate", b, "-bufsize", b]),
    }
}

/// Captures, encodes and streams Matroska to standard output.
/// `convert` turns frames into NV12 on the graphics card first. Without it the encoder takes the
/// captured BGRA texture and converts inside its own hardware; used if the first way fails.
pub fn capture(source: &Source, encoder: Encoder, video: &Video, convert: bool) -> Vec<String> {
    let mut args = strings(&["-hide_banner", "-loglevel", "warning", "-nostats", "-filter_complex"]);
    args.push(graph(source, encoder, video, convert));
    args.extend(strings(&["-map", "[v]", "-fps_mode", "passthrough", "-c:v", codec_name(encoder, video.codec)]));
    let level = video.preset;
    let pick = |fast: &'static str, middle: &'static str, best: &'static str| match level {
        Preset::Performance => fast,
        Preset::Balanced => middle,
        Preset::Quality => best,
    };
    match encoder {
        Encoder::Nvenc => args.extend(strings(&["-preset", pick("p1", "p4", "p6"), "-tune", pick("ll", "hq", "hq"), "-delay", "0", "-rc-lookahead", "0", "-forced-idr", "1"])),
        Encoder::Amf => args.extend(strings(&["-usage", "transcoding", "-quality", pick("speed", "balanced", "quality")])),
        Encoder::Qsv => args.extend(strings(&["-preset", pick("veryfast", "faster", "medium"), "-async_depth", "1", "-forced_idr", "1"])),
        _ if video.codec == Codec::H264 => args.extend(strings(&["-preset", pick("ultrafast", "veryfast", "faster"), "-tune", "zerolatency"])),
        _ if video.codec == Codec::Av1 => args.extend(strings(&["-preset", pick("12", "10", "9")])),
        _ => args.extend(strings(&["-preset", pick("ultrafast", "superfast", "veryfast")])),
    }
    args.extend(rate(encoder, video));
    let key = video.keyframe_secs;
    args.extend(strings(&["-bf", "0", "-g", &(video.fps * key).to_string()]));
    // Frames can arrive irregularly, so keyframes are forced by time as well as by count.
    args.extend(strings(&["-force_key_frames", &format!("expr:gte(t,n_forced*{key})")]));
    args.extend(strings(&["-f", "matroska", "-cluster_time_limit", "200", "-cluster_size_limit", "100000000", "-flush_packets", "1", "pipe:1"]));
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stay_even_and_never_scale_up() {
        assert_eq!(output_size(2560, 1440, 1080), (1920, 1080));
        assert_eq!(output_size(3440, 1440, 1080), (2580, 1080));
        assert_eq!(output_size(1280, 720, 1080), (1280, 720));
        assert_eq!(output_size(1365, 767, 0), (1364, 766));
    }

    #[test]
    fn hardware_capture_never_downloads_frames() {
        let window = Source::Window { handle: 7, width: 2560, height: 1440 };
        for encoder in HARDWARE {
            let all = capture(&window, encoder, &Video::default(), true).join(" ");
            assert!(all.contains("gfxcapture=hwnd=7:max_framerate=60:width=1920:height=1080"));
            assert!(all.contains("scale_d3d11=format=nv12") && !all.contains("hwdownload"));
        }
        assert!(capture(&window, Encoder::X264, &Video::default(), true).join(" ").contains("hwdownload"));
    }
}
