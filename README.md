# velvet-cast

[![CI](https://github.com/rm-rf-enjoyer163/velvet-cast/actions/workflows/ci.yml/badge.svg)](https://github.com/rm-rf-enjoyer163/velvet-cast/actions/workflows/ci.yml)
[![Live Web Studio](https://img.shields.io/badge/Live_Studio-Try_in_Browser-111111.svg)](https://rm-rf-enjoyer163.github.io/velvet-cast/)
[![Release](https://img.shields.io/github/v/release/rm-rf-enjoyer163/velvet-cast?color=111111&label=release)](https://github.com/rm-rf-enjoyer163/velvet-cast/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-111111.svg)](LICENSE)

**Free, open-source Screen Studio alternative for Windows, macOS, and Linux.**

Record or drop any screen capture, add critically-damped **spring-physics auto-zoom** on clicks, wrap it in a crisp studio backdrop with rounded corners and soft shadows, and export **60fps video with zero watermarks and \$0/month**.

**[Open the Live Browser Studio (zero install, 100% local) →](https://rm-rf-enjoyer163.github.io/velvet-cast/)**

![velvet-cast live demo](docs/demo.gif)

## Features

- **100% local Browser Studio (`docs/index.html`)** — record via `getDisplayMedia` or drag-and-drop any `.mp4`/`.webm`, click anywhere on the canvas to place zoom keyframes, inspect live 60fps spring physics, and export video directly in your browser without uploading a single byte.
- **Critically-damped spring camera** — smooth second-order spring integration (`stiffness`, `damping`, automatic viewport edge clamping) with click-cluster merging so rapid clicks never feel jittery.
- **Native Windows desktop recorder + FFmpeg CLI (`velvet-cast`)** — logs OS-level mouse click coordinates at 60Hz via `ctypes` alongside `gdigrab` screen capture, then renders lossless-grade **H.264 High / `yuv420p` BT.709 60fps MP4** ready for X, YouTube, and Product Hunt.
- **Zero subscriptions, zero watermarks, MIT licensed.**

## Quick Start

### Option A — Browser Studio (Instant, Cross-Platform)

Visit **[rm-rf-enjoyer163.github.io/velvet-cast](https://rm-rf-enjoyer163.github.io/velvet-cast/)**:
1. Click **Record Screen** or **Upload MP4/WebM** (or play with the built-in 60fps demo).
2. Click anywhere on the preview canvas to drop a spring-zoom keyframe on the timeline.
3. Tune zoom, spring snappiness, padding, corner radius, shadow, and backdrop.
4. Click **Export 60fps Video** (or **Export Keyframes JSON** for FFmpeg CLI rendering).

### Option B — Python CLI (Windows Recorder + H.264 60fps FFmpeg Renderer)

Prerequisites: Python `>= 3.10` and `ffmpeg` on `PATH`.

```bash
git clone https://github.com/rm-rf-enjoyer163/velvet-cast.git
cd velvet-cast
pip install -e .
```

Record your screen + automatic click telemetry (Windows):

```bash
velvet-cast record --out raw.mp4 --events clicks.json --fps 60
# Press Ctrl+C when done
```

Render the polished 60fps studio MP4 (Windows / macOS / Linux):

```bash
velvet-cast render raw.mp4 \
  --events clicks.json \
  --background obsidian \
  --zoom 2.1 \
  --padding 92 \
  --out demo-polished.mp4
```

## CLI Options (`velvet-cast render`)

| Flag | Default | Description |
| --- | --- | --- |
| `--events` | *(none)* | JSON with `clicks` (`record` output) or explicit `keyframes` (Web Studio export). |
| `--background` | `obsidian` | Studio backdrop preset: `obsidian`, `grid`, `slate`, `studio-white`. |
| `--zoom` | `2.0` | Target click zoom scale (`1.3`–`3.0`). |
| `--hold` | `2.2` | Hold duration in seconds before smoothly easing back to `1.0x`. |
| `--padding` | `92` | Outer studio margin in pixels. |
| `--radius` | `24` | Rounded window corner radius in pixels. |
| `--width` / `--height` | `1920` / `1080` | Output video dimensions. |

## Development & Tests

```bash
python -m unittest discover -s tests -v
```

## License

MIT
