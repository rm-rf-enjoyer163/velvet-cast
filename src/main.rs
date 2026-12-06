mod compositor;
mod ffmpeg;
mod recorder;
mod spring;

use std::{fs, path::PathBuf, process::ExitCode, time::Instant};

use clap::{Parser, Subcommand};

use crate::{
    compositor::{BackdropStyle, Compositor},
    ffmpeg::{render_video, RenderOptions},
    recorder::record_desktop,
    spring::{CameraState, EventsFile},
};

#[derive(Parser)]
#[command(
    name = "velvet-cast",
    version,
    about = "Free, open-source Screen Studio alternative in Rust — spring-physics click zoom and 60fps H.264 studio framing."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Record desktop screen + 60Hz OS click telemetry (Windows native).
    Record {
        #[arg(long, default_value = "raw_capture.mp4")]
        out: PathBuf,
        #[arg(long, default_value = "events.json")]
        events: PathBuf,
        #[arg(long, default_value_t = 60)]
        fps: u32,
        #[arg(long)]
        duration: Option<f64>,
    },
    /// Render polished 60fps studio MP4 with spring-physics zoom from any recording.
    Render {
        input: PathBuf,
        #[arg(long)]
        events: Option<PathBuf>,
        #[arg(long, default_value = "polished.mp4")]
        out: PathBuf,
        #[arg(long, value_enum, default_value_t = BackdropStyle::Obsidian)]
        background: BackdropStyle,
        #[arg(long, default_value_t = 2.0)]
        zoom: f64,
        #[arg(long, default_value_t = 2.2)]
        hold: f64,
        #[arg(long, default_value_t = 105.0)]
        stiffness: f64,
        #[arg(long, default_value_t = 92)]
        padding: usize,
        #[arg(long, default_value_t = 24)]
        radius: usize,
        #[arg(long, default_value_t = 1920)]
        width: usize,
        #[arg(long, default_value_t = 1080)]
        height: usize,
        #[arg(long)]
        no_ripples: bool,
    },
    /// Benchmark multi-core 1080p Rust spring-zoom compositing throughput.
    Benchmark {
        #[arg(long, default_value_t = 120)]
        frames: usize,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let res = match cli.command {
        Commands::Record {
            out,
            events,
            fps,
            duration,
        } => match record_desktop(&out, &events, fps, duration) {
            Ok((clicks, secs)) => {
                println!(
                    "Saved {} ({:.2}s, {} clicks -> {})",
                    out.display(),
                    secs,
                    clicks,
                    events.display()
                );
                Ok(())
            }
            Err(e) => Err(e),
        },
        Commands::Render {
            input,
            events,
            out,
            background,
            zoom,
            hold,
            stiffness,
            padding,
            radius,
            width,
            height,
            no_ripples,
        } => {
            let loaded = match events {
                Some(path) => {
                    let raw = fs::read_to_string(&path)
                        .map_err(|e| format!("Failed reading {}: {e}", path.display()));
                    match raw {
                        Ok(txt) => serde_json::from_str::<EventsFile>(&txt)
                            .map_err(|e| format!("Invalid events JSON: {e}")),
                        Err(e) => Err(e),
                    }
                }
                None => Ok(EventsFile::default()),
            };

            loaded.and_then(|ev| {
                let opts = RenderOptions {
                    out_w: width,
                    out_h: height,
                    padding,
                    corner_radius: radius,
                    background,
                    zoom,
                    hold_sec: hold,
                    stiffness,
                    show_ripples: !no_ripples,
                };
                let stats = render_video(
                    &input,
                    &out,
                    &ev.clicks,
                    ev.keyframes.as_deref(),
                    &opts,
                )?;
                let render_fps = (stats.frames as f64) / stats.elapsed_sec.max(0.001);
                println!(
                    "Rendered {} ({} frames @ {}fps, {} zoom segments) in {:.2}s ({:.1} fps)",
                    out.display(),
                    stats.frames,
                    stats.fps,
                    stats.zoom_segments,
                    stats.elapsed_sec,
                    render_fps
                );
                Ok(())
            })
        }
        Commands::Benchmark { frames } => {
            let (w, h) = (1920usize, 1080usize);
            let comp = Compositor::new(w, h, w, h, 92, 24, BackdropStyle::Obsidian);
            let src = vec![128u8; w * h * 3];
            let mut out = vec![0u8; w * h * 3];
            let started = Instant::now();
            for i in 0..frames {
                let z = 1.0 + 0.8 * ((i as f64 / frames.max(1) as f64) * std::f64::consts::PI).sin();
                comp.render_frame(
                    &src,
                    w,
                    h,
                    CameraState { x: 0.5, y: 0.5, zoom: z },
                    None,
                    &mut out,
                );
            }
            let elapsed = started.elapsed().as_secs_f64();
            let fps = (frames as f64) / elapsed.max(0.0001);
            println!(
                "velvet-cast benchmark: {} frames @ 1920x1080 composited in {:.2}s ({:.1} frames/sec across {} threads)",
                frames,
                elapsed,
                fps,
                rayon::current_num_threads()
            );
            Ok(())
        }
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("Error: {msg}");
            ExitCode::FAILURE
        }
    }
}
