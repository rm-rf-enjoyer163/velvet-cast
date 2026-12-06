use std::path::Path;

#[cfg(windows)]
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
use serde::Serialize;

#[cfg(windows)]
use crate::spring::ClickEvent;

#[cfg(windows)]
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn SetProcessDPIAware() -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetCursorPos(lp_point: *mut Point) -> i32;
    fn GetAsyncKeyState(v_key: i32) -> i16;
}

#[cfg(windows)]
#[derive(Serialize)]
struct RecordedPayload {
    screen_size: [i32; 2],
    fps: u32,
    duration: f64,
    clicks: Vec<ClickEvent>,
}

#[cfg(windows)]
pub fn record_desktop(
    out_video: &Path,
    out_events: &Path,
    fps: u32,
    duration: Option<f64>,
) -> Result<(usize, f64), String> {
    if let Some(parent) = out_video.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating output dir: {e}"))?;
        }
    }
    if let Some(parent) = out_events.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating events dir: {e}"))?;
        }
    }

    let (screen_w, screen_h) = unsafe {
        let _ = SetProcessDPIAware();
        (GetSystemMetrics(0).max(1), GetSystemMetrics(1).max(1))
    };

    let running = Arc::new(AtomicBool::new(true));
    let r_flag = running.clone();
    let _ = ctrlc::set_handler(move || {
        r_flag.store(false, Ordering::SeqCst);
    });

    let mut child = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "gdigrab",
            "-framerate",
            &fps.to_string(),
            "-draw_mouse",
            "1",
            "-i",
            "desktop",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(out_video)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("Failed to spawn ffmpeg (is FFmpeg on PATH?): {e}"))?;

    let started = Instant::now();
    let mut clicks: Vec<ClickEvent> = Vec::new();
    let mut prev_pressed = false;
    let poll_interval = Duration::from_millis(16);

    eprintln!(
        "Recording {}x{} @ {}fps (press Ctrl+C to stop)...",
        screen_w, screen_h, fps
    );

    while running.load(Ordering::SeqCst) {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        let elapsed = started.elapsed().as_secs_f64();
        if let Some(limit) = duration {
            if elapsed >= limit {
                break;
            }
        }

        let (nx, ny, pressed) = unsafe {
            let mut pt = Point { x: 0, y: 0 };
            let _ = GetCursorPos(&mut pt);
            let down = (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0;
            (
                (pt.x as f64 / screen_w as f64).clamp(0.0, 1.0),
                (pt.y as f64 / screen_h as f64).clamp(0.0, 1.0),
                down,
            )
        };

        if pressed && !prev_pressed {
            clicks.push(ClickEvent {
                time: (elapsed * 10_000.0).round() / 10_000.0,
                x: (nx * 10_000.0).round() / 10_000.0,
                y: (ny * 10_000.0).round() / 10_000.0,
            });
        }
        prev_pressed = pressed;
        thread::sleep(poll_interval);
    }

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"q\n");
        let _ = stdin.flush();
    }
    let _ = child.wait();

    let total_sec = (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0;
    let count = clicks.len();
    let payload = RecordedPayload {
        screen_size: [screen_w, screen_h],
        fps,
        duration: total_sec,
        clicks,
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed serializing events: {e}"))?;
    fs::write(out_events, format!("{json}\n"))
        .map_err(|e| format!("Failed writing events file: {e}"))?;

    Ok((count, total_sec))
}

#[cfg(not(windows))]
pub fn record_desktop(
    _out_video: &Path,
    _out_events: &Path,
    _fps: u32,
    _duration: Option<f64>,
) -> Result<(usize, f64), String> {
    Err(
        "Native OS click recording is currently implemented for Windows. On macOS/Linux, capture with the Browser Studio (https://rm-rf-enjoyer163.github.io/velvet-cast/) or pass any MP4 + keyframes JSON to `velvet-cast render`."
            .to_string(),
    )
}
