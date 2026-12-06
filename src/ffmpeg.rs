use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};

use serde::Deserialize;

use crate::{
    compositor::{BackdropStyle, Compositor, Ripple},
    spring::{evaluate_camera_track, plan_zoom_keyframes, ClickEvent, ZoomKeyframe},
};

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub out_w: usize,
    pub out_h: usize,
    pub padding: usize,
    pub corner_radius: usize,
    pub background: BackdropStyle,
    pub zoom: f64,
    pub hold_sec: f64,
    pub stiffness: f64,
    pub show_ripples: bool,
}

#[derive(Deserialize)]
struct ProbeOutput {
    streams: Vec<ProbeStream>,
}

#[derive(Deserialize)]
struct ProbeStream {
    width: usize,
    height: usize,
    r_frame_rate: Option<String>,
    nb_frames: Option<String>,
    duration: Option<String>,
}

pub fn probe_video(path: &Path) -> Result<(usize, usize, u32, usize), String> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,r_frame_rate,nb_frames,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| format!("Failed running ffprobe (is FFmpeg on PATH?): {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffprobe failed: {err}"));
    }

    let parsed: ProbeOutput = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Failed parsing ffprobe output: {e}"))?;
    let stream = parsed
        .streams
        .into_iter()
        .next()
        .ok_or_else(|| "No video stream found in input file.".to_string())?;

    let fps_f = stream
        .r_frame_rate
        .as_deref()
        .and_then(|r| {
            let (n, d) = r.split_once('/')?;
            let nf: f64 = n.parse().ok()?;
            let df: f64 = d.parse().ok()?;
            if df > 0.0 { Some(nf / df) } else { None }
        })
        .unwrap_or(60.0);

    let fps = fps_f.round().clamp(1.0, 240.0) as u32;
    let total_frames = stream
        .nb_frames
        .as_deref()
        .and_then(|s| s.parse::<usize>().ok())
        .or_else(|| {
            stream
                .duration
                .as_deref()
                .and_then(|d| d.parse::<f64>().ok())
                .map(|sec| (sec * fps_f).round().max(1.0) as usize)
        })
        .unwrap_or(fps as usize);

    Ok((stream.width, stream.height, fps, total_frames))
}

pub struct RenderStats {
    pub frames: usize,
    pub fps: u32,
    pub elapsed_sec: f64,
    pub zoom_segments: usize,
}

pub fn render_video(
    input: &Path,
    output: &Path,
    clicks: &[ClickEvent],
    explicit_keyframes: Option<&[ZoomKeyframe]>,
    opts: &RenderOptions,
) -> Result<RenderStats, String> {
    let (src_w, src_h, fps, total_frames) = probe_video(input)?;

    let keyframes = match explicit_keyframes {
        Some(kfs) => kfs.to_vec(),
        None => plan_zoom_keyframes(clicks, opts.zoom, opts.hold_sec, 0.18, 1.6),
    };
    let track = evaluate_camera_track(&keyframes, fps, total_frames.max(1), opts.stiffness);

    let compositor = Compositor::new(
        opts.out_w,
        opts.out_h,
        src_w,
        src_h,
        opts.padding,
        opts.corner_radius,
        opts.background,
    );

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating output dir: {e}"))?;
        }
    }

    let mut decoder = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(input)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed spawning ffmpeg decoder: {e}"))?;

    let mut encoder = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{}x{}", opts.out_w, opts.out_h),
            "-r",
            &fps.to_string(),
            "-i",
            "-",
            "-c:v",
            "libx264",
            "-profile:v",
            "high",
            "-level",
            "4.2",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "16",
            "-preset",
            "fast",
            "-color_range",
            "tv",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-movflags",
            "+faststart",
        ])
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed spawning ffmpeg encoder: {e}"))?;

    let mut dec_out = decoder.stdout.take().ok_or("Missing decoder stdout")?;
    let mut enc_in = encoder.stdin.take().ok_or("Missing encoder stdin")?;

    let src_frame_bytes = src_w * src_h * 3;
    let mut src_buf = vec![0u8; src_frame_bytes];
    let mut out_buf = vec![0u8; opts.out_w * opts.out_h * 3];

    let started = Instant::now();
    let mut rendered = 0usize;

    loop {
        let mut read_total = 0usize;
        while read_total < src_frame_bytes {
            match dec_out.read(&mut src_buf[read_total..]) {
                Ok(0) => break,
                Ok(n) => read_total += n,
                Err(e) => return Err(format!("Error reading decoded frame: {e}")),
            }
        }
        if read_total < src_frame_bytes {
            break;
        }

        let cam = track[rendered.min(track.len() - 1)];
        let t = (rendered as f64) / (fps as f64);

        let mut active_ripple = None;
        if opts.show_ripples {
            for ck in clicks {
                let dt = t - ck.time;
                if (0.0..=0.48).contains(&dt) {
                    active_ripple = Some(Ripple {
                        x: ck.x,
                        y: ck.y,
                        progress: dt / 0.48,
                    });
                    break;
                }
            }
        }

        compositor.render_frame(&src_buf, src_w, src_h, cam, active_ripple, &mut out_buf);
        enc_in
            .write_all(&out_buf)
            .map_err(|e| format!("Error writing encoded frame: {e}"))?;
        rendered += 1;
    }

    drop(enc_in);
    drop(dec_out);

    let dec_status = decoder.wait_with_output().map_err(|e| format!("Decoder wait failed: {e}"))?;
    let enc_status = encoder.wait_with_output().map_err(|e| format!("Encoder wait failed: {e}"))?;

    if !enc_status.status.success() {
        return Err(format!(
            "ffmpeg encoder failed: {}",
            String::from_utf8_lossy(&enc_status.stderr)
        ));
    }
    if !dec_status.status.success() {
        return Err(format!(
            "ffmpeg decoder failed: {}",
            String::from_utf8_lossy(&dec_status.stderr)
        ));
    }

    Ok(RenderStats {
        frames: rendered,
        fps,
        elapsed_sec: started.elapsed().as_secs_f64(),
        zoom_segments: keyframes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end_ffmpeg_render_produces_valid_mp4() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let tmp_dir = std::env::temp_dir().join(format!("velvet-rs-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp_dir);
        let raw_mp4 = tmp_dir.join("raw.mp4");
        let out_mp4 = tmp_dir.join("polished.mp4");

        let status = Command::new("ffmpeg")
            .args([
                "-y", "-v", "error",
                "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=1",
                "-c:v", "libx264", "-pix_fmt", "yuv420p",
            ])
            .arg(&raw_mp4)
            .status()
            .expect("ffmpeg testsrc failed");
        assert!(status.success());

        let clicks = vec![ClickEvent { time: 0.25, x: 0.35, y: 0.45 }];
        let opts = RenderOptions {
            out_w: 640,
            out_h: 360,
            padding: 32,
            corner_radius: 14,
            background: BackdropStyle::Grid,
            zoom: 2.0,
            hold_sec: 1.5,
            stiffness: 105.0,
            show_ripples: true,
        };

        let stats = render_video(&raw_mp4, &out_mp4, &clicks, None, &opts).expect("render failed");
        assert!(stats.frames >= 28);
        assert_eq!(stats.zoom_segments, 1);
        let (w, h, _, frames) = probe_video(&out_mp4).expect("probe output failed");
        assert_eq!((w, h), (640, 360));
        assert!(frames >= 28);

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
