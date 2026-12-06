from __future__ import annotations

import json
import math
import shutil
import subprocess
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

from .spring import CameraState, ClickEvent, ZoomKeyframe, evaluate_camera_track, plan_zoom_keyframes


@dataclass(frozen=True)
class RenderConfig:
    out_width: int = 1920
    out_height: int = 1080
    fps: int = 60
    padding: int = 92
    corner_radius: int = 24
    shadow_blur: int = 34
    shadow_alpha: int = 155
    background: str = "obsidian"  # obsidian | slate | grid | studio-white
    zoom: float = 2.0
    hold_sec: float = 2.2
    show_ripples: bool = True


BACKGROUNDS: dict[str, tuple[tuple[int, int, int], tuple[int, int, int], bool]] = {
    "obsidian": ((16, 16, 20), (3, 3, 4), False),
    "slate": ((34, 34, 40), (10, 10, 13), False),
    "grid": ((18, 18, 22), (4, 4, 6), True),
    "studio-white": ((248, 248, 250), (218, 218, 224), False),
}


def build_studio_backdrop(width: int, height: int, style: str = "obsidian") -> Image.Image:
    """Create a crisp studio gradient backdrop with optional architectural dot grid."""
    top_rgb, bot_rgb, has_grid = BACKGROUNDS.get(style, BACKGROUNDS["obsidian"])
    y = np.linspace(0.0, 1.0, height, dtype=np.float32)[:, None]
    x = np.linspace(-1.0, 1.0, width, dtype=np.float32)[None, :]
    radial = np.clip(1.0 - np.sqrt((x * 0.8) ** 2 + ((y - 0.15) * 1.1) ** 2), 0.0, 1.0)

    c0 = np.array(bot_rgb, dtype=np.float32)
    c1 = np.array(top_rgb, dtype=np.float32)
    mix = (0.35 * (1.0 - y) + 0.65 * radial)[:, :, None]
    arr = np.clip(c0 + (c1 - c0) * mix, 0, 255).astype(np.uint8)
    img = Image.fromarray(arr, mode="RGB")

    if has_grid:
        draw = ImageDraw.Draw(img)
        dot_color = (56, 56, 66)
        for gy in range(24, height, 36):
            for gx in range(24, width, 36):
                draw.point((gx, gy), fill=dot_color)
    return img


def _make_rounded_mask(w: int, h: int, radius: int) -> Image.Image:
    mask = Image.new("L", (w, h), 0)
    draw = ImageDraw.Draw(mask)
    draw.rounded_rectangle([0, 0, w - 1, h - 1], radius=radius, fill=255)
    return mask


def composite_frame(
    source_frame: Image.Image,
    backdrop: Image.Image,
    camera: CameraState,
    *,
    box: tuple[int, int, int, int],
    mask: Image.Image,
    shadow_layer: Image.Image,
    shadow_offset: tuple[int, int],
    ripple: tuple[float, float, float] | None = None,
) -> Image.Image:
    """Apply spring-physics camera crop, rounded frame, studio shadow, and optional click ripple."""
    src_w, src_h = source_frame.size
    crop_w = max(2, int(round(src_w / camera.zoom)))
    crop_h = max(2, int(round(src_h / camera.zoom)))

    cx = camera.x * src_w
    cy = camera.y * src_h
    left = max(0, min(src_w - crop_w, int(round(cx - crop_w / 2.0))))
    top = max(0, min(src_h - crop_h, int(round(cy - crop_h / 2.0))))

    bx, by, bw, bh = box
    cropped = source_frame.crop((left, top, left + crop_w, top + crop_h))
    scaled = cropped.resize((bw, bh), resample=Image.Resampling.BICUBIC)

    if ripple is not None:
        rx_norm, ry_norm, progress = ripple
        rx_src = rx_norm * src_w
        ry_src = ry_norm * src_h
        if left <= rx_src <= left + crop_w and top <= ry_src <= top + crop_h:
            px = int(round((rx_src - left) / crop_w * bw))
            py = int(round((ry_src - top) / crop_h * bh))
            overlay = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            odraw = ImageDraw.Draw(overlay)
            r = int(round(12 + progress * 34))
            alpha = int(round((1.0 - progress) * 210))
            odraw.ellipse([px - r, py - r, px + r, py + r], outline=(255, 255, 255, alpha), width=3)
            scaled = Image.alpha_composite(scaled.convert("RGBA"), overlay).convert("RGB")

    canvas = backdrop.copy().convert("RGBA")
    canvas.alpha_composite(shadow_layer, dest=shadow_offset)
    canvas.paste(scaled, (bx, by), mask)

    # Hairline specular bezel
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle(
        [bx, by, bx + bw - 1, by + bh - 1],
        radius=max(1, int(round(min(bw, bh) * 0.025))),
        outline=(255, 255, 255, 42),
        width=1,
    )
    return canvas.convert("RGB")


def probe_video(video_path: Path) -> tuple[int, int, float, int]:
    """Return (width, height, fps, total_frames) via ffprobe."""
    if not shutil.which("ffprobe"):
        raise RuntimeError("ffprobe not found on PATH.")
    out = subprocess.check_output(
        [
            "ffprobe",
            "-v", "error",
            "-select_streams", "v:0",
            "-show_entries", "stream=width,height,r_frame_rate,nb_frames,duration",
            "-of", "json",
            str(video_path),
        ],
        text=True,
    )
    info = json.loads(out)["streams"][0]
    w = int(info["width"])
    h = int(info["height"])
    num, den = info.get("r_frame_rate", "60/1").split("/")
    fps = float(num) / max(1.0, float(den))
    if info.get("nb_frames") and str(info["nb_frames"]).isdigit():
        frames = int(info["nb_frames"])
    else:
        frames = max(1, int(round(float(info.get("duration", 1.0)) * fps)))
    return w, h, fps, frames


def render_polished_video(
    input_video: Path,
    output_video: Path,
    *,
    clicks: list[ClickEvent] | None = None,
    keyframes: list[ZoomKeyframe] | None = None,
    config: RenderConfig | None = None,
) -> dict[str, object]:
    """Decode raw screen recording, apply spring-physics zoom & studio framing, encode crisp H.264 MP4."""
    if not shutil.which("ffmpeg"):
        raise RuntimeError("ffmpeg was not found on PATH.")

    cfg = config or RenderConfig()
    src_w, src_h, src_fps, src_frames = probe_video(input_video)
    fps = int(round(src_fps)) if src_fps > 0 else cfg.fps

    active_keyframes = keyframes if keyframes is not None else plan_zoom_keyframes(
        clicks or [],
        zoom=cfg.zoom,
        hold_sec=cfg.hold_sec,
    )
    camera_track = evaluate_camera_track(active_keyframes, fps=fps, total_frames=src_frames)

    backdrop = build_studio_backdrop(cfg.out_width, cfg.out_height, style=cfg.background)

    # Fit source aspect cleanly inside padded studio frame
    avail_w = cfg.out_width - cfg.padding * 2
    avail_h = cfg.out_height - cfg.padding * 2
    scale = min(avail_w / max(1, src_w), avail_h / max(1, src_h))
    bw = max(2, int(round(src_w * scale)) // 2 * 2)
    bh = max(2, int(round(src_h * scale)) // 2 * 2)
    bx = (cfg.out_width - bw) // 2
    by = (cfg.out_height - bh) // 2

    mask = _make_rounded_mask(bw, bh, cfg.corner_radius)

    # Pre-render soft studio drop shadow once
    pad_s = cfg.shadow_blur * 2
    shadow_img = Image.new("RGBA", (bw + pad_s * 2, bh + pad_s * 2), (0, 0, 0, 0))
    sdraw = ImageDraw.Draw(shadow_img)
    sdraw.rounded_rectangle(
        [pad_s, pad_s, pad_s + bw - 1, pad_s + bh - 1],
        radius=cfg.corner_radius,
        fill=(0, 0, 0, cfg.shadow_alpha),
    )
    shadow_img = shadow_img.filter(ImageFilter.GaussianBlur(radius=cfg.shadow_blur))
    shadow_offset = (bx - pad_s, by - pad_s + 14)

    output_video.parent.mkdir(parents=True, exist_ok=True)

    decoder = subprocess.Popen(
        [
            "ffmpeg",
            "-v", "error",
            "-i", str(input_video),
            "-f", "rawvideo",
            "-pix_fmt", "rgb24",
            "-",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )

    encoder = subprocess.Popen(
        [
            "ffmpeg",
            "-y",
            "-v", "error",
            "-f", "rawvideo",
            "-pix_fmt", "rgb24",
            "-s", f"{cfg.out_width}x{cfg.out_height}",
            "-r", str(fps),
            "-i", "-",
            "-c:v", "libx264",
            "-profile:v", "high",
            "-level", "4.2",
            "-pix_fmt", "yuv420p",
            "-crf", "16",
            "-preset", "fast",
            "-color_range", "tv",
            "-colorspace", "bt709",
            "-color_primaries", "bt709",
            "-color_trc", "bt709",
            "-movflags", "+faststart",
            str(output_video),
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )

    frame_bytes = src_w * src_h * 3
    rendered = 0
    click_list = clicks or []

    assert decoder.stdout is not None and encoder.stdin is not None
    try:
        while True:
            raw = decoder.stdout.read(frame_bytes)
            if len(raw) < frame_bytes:
                break
            idx = min(rendered, len(camera_track) - 1)
            cam = camera_track[idx]
            t = rendered / max(1, fps)

            active_ripple = None
            if cfg.show_ripples:
                for ck in click_list:
                    dt_c = t - ck.time
                    if 0.0 <= dt_c <= 0.48:
                        active_ripple = (ck.x, ck.y, dt_c / 0.48)
                        break

            src_img = Image.frombytes("RGB", (src_w, src_h), raw)
            out_img = composite_frame(
                src_img,
                backdrop,
                cam,
                box=(bx, by, bw, bh),
                mask=mask,
                shadow_layer=shadow_img,
                shadow_offset=shadow_offset,
                ripple=active_ripple,
            )
            encoder.stdin.write(out_img.tobytes())
            rendered += 1
    finally:
        encoder.stdin.close()
        decoder.stdout.close()
        dec_code = decoder.wait()
        enc_code = encoder.wait()
        enc_err = encoder.stderr.read().decode("utf-8", errors="replace") if encoder.stderr else ""
        dec_err = decoder.stderr.read().decode("utf-8", errors="replace") if decoder.stderr else ""
        if encoder.stderr:
            encoder.stderr.close()
        if decoder.stderr:
            decoder.stderr.close()
        if enc_code != 0:
            raise RuntimeError(f"ffmpeg encoder failed ({enc_code}): {enc_err}")
        if dec_code != 0:
            raise RuntimeError(f"ffmpeg decoder failed ({dec_code}): {dec_err}")

    return {
        "output": str(output_video.resolve()),
        "frames": rendered,
        "fps": fps,
        "resolution": f"{cfg.out_width}x{cfg.out_height}",
        "zoom_segments": len(active_keyframes),
    }
