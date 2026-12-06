---
name: velvet-cast
description: Create polished 60fps Screen Studio-style product demo videos with critically-damped spring-physics auto-zoom, rounded corners, soft drop shadows, and click ripples using the 1 MB headless Rust velvet-cast CLI. Use whenever the user asks to record or polish a product demo, screencast, walkthrough video, or add smooth auto-zoom to a raw MP4/WebM recording.
license: MIT
compatibility: Requires ffmpeg on PATH and Node.js 18+ (for auto-downloading the ~1 MB native Rust binary) or a preinstalled velvet-cast binary.
metadata:
  version: "2.0.0"
  author: "rm-rf-enjoyer163"
  repository: "https://github.com/rm-rf-enjoyer163/velvet-cast"
---

# velvet-cast — Headless Rust Demo Video Engine

Turn raw screen recordings or automated Playwright browser runs into polished **60fps H.264 BT.709 MP4** product demos using a single **~1 MB native Rust binary** (no Electron, no Python, no GUI required, 90–155 fps 1080p compositing via `rayon`).

## Step 1 — Ensure the Native Binary is Available

Check whether `velvet-cast` is already installed on `PATH`, or fetch the latest platform binary automatically (Windows `x86_64`, macOS `aarch64`, Linux `x86_64`) using the bundled zero-dependency script:

```bash
node skills/velvet-cast/scripts/ensure-binary.mjs
```

This prints the resolved executable path (e.g. `velvet-cast` or `.velvet-cast/bin/velvet-cast[.exe]`). Verify `ffmpeg -version` is also available on `PATH`.

## Step 2 — Choose Workflow Mode

### Mode A: Polish an Existing Recording (`raw.mp4` / `raw.webm`)

1. Inspect the video's duration and resolution (`ffprobe -v error -select_streams v:0 -show_entries stream=width,height,r_frame_rate -show_entries format=duration -of json raw.mp4`).
2. Create an `events.json` file targeting key UI moments. Two schemas are supported:

   **Schema 1 — Click list (auto-clusters nearby clicks + automatic spring zoom & ripples):**
   ```json
   {
     "width": 1920,
     "height": 1080,
     "clicks": [
       { "t": 1.4, "x": 0.28, "y": 0.42 },
       { "t": 4.8, "x": 0.72, "y": 0.35 }
     ]
   }
   ```
   *(Coordinates `x` and `y` are normalized `0.0..1.0` across the source video frame.)*

   **Schema 2 — Explicit zoom keyframes (full editorial control):**
   ```json
   {
     "keyframes": [
       { "t": 1.2, "duration": 2.4, "zoom": 2.1, "x": 0.30, "y": 0.45 },
       { "t": 5.0, "duration": 2.6, "zoom": 1.9, "x": 0.75, "y": 0.60 }
     ]
   }
   ```

3. Render the polished 60fps MP4:
   ```bash
   velvet-cast render raw.mp4 \
     --events events.json \
     --background obsidian \
     --zoom 2.0 \
     --hold 2.2 \
     --padding 92 \
     --radius 24 \
     --out demo-polished.mp4
   ```

### Mode B: Autonomous Web App Demo (Playwright → `velvet-cast`)

When the user asks to generate a demo video of a live URL or local dev server (`http://localhost:3000`) in one shot:

1. Start a Playwright script at `1920x1080` with `recordVideo: { dir: './tmp-vid', size: { width: 1920, height: 1080 } }`.
2. Track `const t0 = Date.now(); const clicks = [];` and wrap every scripted click:
   ```js
   async function demoClick(page, selector) {
     const box = await page.locator(selector).first().boundingBox();
     if (!box) return;
     const cx = box.x + box.width / 2;
     const cy = box.y + box.height / 2;
     await page.mouse.move(cx, cy, { steps: 18 });
     await page.mouse.click(cx, cy);
     clicks.push({ t: (Date.now() - t0) / 1000, x: cx / 1920, y: cy / 1080 });
   }
   ```
3. After closing the Playwright context, save `{ width: 1920, height: 1080, clicks }` to `events.json`.
4. Feed the recorded `.webm` + `events.json` straight into `velvet-cast render` to output `demo.mp4`.

### Mode C: Native Desktop Recording (Windows)

```bash
velvet-cast record --out raw.mp4 --events clicks.json --fps 60
# User performs actions, presses Ctrl+C to stop
velvet-cast render raw.mp4 --events clicks.json --background obsidian --out demo.mp4
```

## Backdrop Presets & Tuning

| Flag | Values / Default | Best For |
| --- | --- | --- |
| `--background` | `obsidian` *(default)*, `grid`, `slate`, `studio-white` | Match dark UI (`obsidian`/`grid`) or bright docs (`studio-white`) |
| `--zoom` | `2.0` (`1.4`–`2.6`) | `1.8` for wide dashboards, `2.2` for small buttons/code |
| `--stiffness` | `105.0` | `85` for cinematic slow glide, `140` for snappy SaaS demos |
| `--no-ripples` | flag | Disable animated white click rings when desired |

## Verification

Before returning the video to the user, verify the output exists and check its stream properties (`ffprobe` or extracting 2–3 frames with `ffmpeg`) so framing, zoom targets, and aspect ratio look crisp.
