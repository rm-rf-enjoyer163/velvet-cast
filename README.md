# velvet-cast

[![CI](https://github.com/rm-rf-enjoyer163/velvet-cast/actions/workflows/ci.yml/badge.svg)](https://github.com/rm-rf-enjoyer163/velvet-cast/actions/workflows/ci.yml)
[![Live Web Studio](https://img.shields.io/badge/Live_Studio-Try_in_Browser-111111.svg)](https://rm-rf-enjoyer163.github.io/velvet-cast/)
[![Release](https://img.shields.io/github/v/release/rm-rf-enjoyer163/velvet-cast?color=111111&label=release)](https://github.com/rm-rf-enjoyer163/velvet-cast/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-111111.svg)](LICENSE)

**Free, open-source Screen Studio alternative rewritten in Rust — single native binary, zero Python, zero Electron, zero watermarks, $0/mo.**

Record or drop any screen capture, apply critically-damped **spring-physics auto-zoom** on clicks, wrap it in a monochrome studio backdrop with SDF-antialiased rounded corners and soft shadows, and export **60fps H.264 MP4** across all CPU cores via `rayon`.

**[Open the Live Browser Studio (zero install, 100% local) →](https://rm-rf-enjoyer163.github.io/velvet-cast/)**

![velvet-cast live demo](docs/demo.gif)

## What's Inside

- **Single Native Rust Binary (`v2.0.0`)** — zero runtime dependencies (no Python, no Node, no Electron). Multi-core parallel RGB24 bilinear resampling & compositing via `rayon`, SDF-antialiased rounded frames, 3-pass separable Gaussian drop shadows, and constant-RAM FFmpeg streaming.
- **Native Windows 60Hz Click Recorder** — captures desktop video via FFmpeg `gdigrab` while polling OS-level Win32 `user32` cursor & click telemetry (`GetCursorPos` / `GetAsyncKeyState`), automatically merging rapid click clusters into smooth spring camera holds.
- **100% Local Browser Studio ([docs/index.html](docs/index.html))** — record via `getDisplayMedia` or drag-and-drop any `.mp4`/`.webm` right in Chrome/Edge/Arc, click anywhere on the canvas to drop spring zoom keyframes, and export 60fps video or keyframes JSON with zero cloud uploads.

## Quick Start

### Option A — Download Prebuilt Binary (No Rust/Python Needed)

Grab the standalone executable from **[GitHub Releases](https://github.com/rm-rf-enjoyer163/velvet-cast/releases)** (`velvet-cast-windows-x86_64.exe`, `velvet-cast-macos-aarch64.tar.gz`, `velvet-cast-linux-x86_64.tar.gz`) — only `ffmpeg` on `PATH` is required.

### Option B — Install via Cargo

```bash
cargo install --git https://github.com/rm-rf-enjoyer163/velvet-cast
```

### Option C — Instant Browser Studio

Open **[rm-rf-enjoyer163.github.io/velvet-cast](https://rm-rf-enjoyer163.github.io/velvet-cast/)** — preloads an interactive 60fps demo so you can test the spring camera immediately.

## CLI Usage

Record your screen + automatic 60Hz click tracking (Windows):

```bash
velvet-cast record --out raw.mp4 --events clicks.json --fps 60
# Press Ctrl+C when done
```

Render polished 60fps H.264 BT.709 MP4 (Windows / macOS / Linux):

```bash
velvet-cast render raw.mp4 \
  --events clicks.json \
  --background obsidian \
  --zoom 2.1 \
  --padding 92 \
  --out demo-polished.mp4
```

Benchmark multi-core 1080p compositing throughput on your CPU:

```bash
velvet-cast benchmark --frames 120
```

Measured 1920×1080 compositing throughput (`velvet-cast benchmark`, full RGB24 bilinear crop/scale + SDF rounded mask + specular bezel + click ripple) on standard GitHub Actions runners:

| Runner | Threads | 1080p Compositing Speed | vs. 60fps Real-Time |
| --- | --- | --- | --- |
| macOS (`aarch64` Apple Silicon) | 3 | **155.6 fps** | 2.6× real-time |
| Windows (`x86_64`) | 4 | **100.1 fps** | 1.7× real-time |
| Linux (`x86_64`) | 4 | **90.0 fps** | 1.5× real-time |

## Render Options

| Flag | Default | Description |
| --- | --- | --- |
| `--events` | *(none)* | JSON with `clicks` (`record` output) or explicit `keyframes` (Web Studio export). |
| `--background` | `obsidian` | Studio backdrop: `obsidian`, `grid`, `slate`, `studio-white`. |
| `--zoom` | `2.0` | Target click zoom scale (`1.3`–`3.0`). |
| `--hold` | `2.2` | Zoom hold seconds after each click before smoothly easing out. |
| `--stiffness` | `105.0` | Critically-damped spring stiffness (higher = snappier). |
| `--padding` | `92` | Outer studio margin in pixels. |
| `--radius` | `24` | Rounded window corner radius in pixels. |
| `--width` / `--height` | `1920` / `1080` | Output video dimensions. |
| `--no-ripples` | `false` | Disable animated white click ripple rings. |

## Development & Tests

```bash
cargo test
cargo build --release
```

## License

MIT
