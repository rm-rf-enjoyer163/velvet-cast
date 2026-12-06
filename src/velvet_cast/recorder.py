from __future__ import annotations

import ctypes
import json
import platform
import shutil
import subprocess
import time
from dataclasses import asdict, dataclass
from pathlib import Path

from .spring import ClickEvent


@dataclass(frozen=True)
class CursorSample:
    time: float
    x: float
    y: float
    pressed: bool


class _POINT(ctypes.Structure):
    _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]


def _get_windows_screen_size() -> tuple[int, int]:
    user32 = ctypes.windll.user32
    try:
        user32.SetProcessDPIAware()
    except Exception:
        pass
    return int(user32.GetSystemMetrics(0)), int(user32.GetSystemMetrics(1))


def _poll_windows_cursor(screen_w: int, screen_h: int) -> tuple[float, float, bool]:
    user32 = ctypes.windll.user32
    pt = _POINT()
    user32.GetCursorPos(ctypes.byref(pt))
    # VK_LBUTTON = 0x01; high bit set means currently pressed
    pressed = bool(user32.GetAsyncKeyState(0x01) & 0x8000)
    nx = max(0.0, min(1.0, pt.x / max(1, screen_w)))
    ny = max(0.0, min(1.0, pt.y / max(1, screen_h)))
    return nx, ny, pressed


def record_screen_and_clicks(
    out_video: Path,
    out_events: Path,
    *,
    fps: int = 60,
    duration: float | None = None,
) -> dict[str, object]:
    """Record desktop screen via FFmpeg + live cursor/click events (Windows native ctypes).

    Press Ctrl+C to stop recording if duration is omitted.
    """
    if not shutil.which("ffmpeg"):
        raise RuntimeError("ffmpeg was not found on PATH. Install FFmpeg to use screen recording.")

    system = platform.system()
    if system != "Windows":
        raise RuntimeError(
            f"Native OS cursor recording is currently implemented for Windows (detected: {system}). "
            "On macOS/Linux, use the browser Web Studio (https://rm-rf-enjoyer163.github.io/velvet-cast/) "
            "or pass any existing MP4 + JSON keyframes to `velvet-cast render`."
        )

    screen_w, screen_h = _get_windows_screen_size()
    out_video.parent.mkdir(parents=True, exist_ok=True)
    out_events.parent.mkdir(parents=True, exist_ok=True)

    ff_cmd = [
        "ffmpeg",
        "-y",
        "-f", "gdigrab",
        "-framerate", str(fps),
        "-draw_mouse", "1",
        "-i", "desktop",
        "-c:v", "libx264",
        "-preset", "ultrafast",
        "-crf", "16",
        "-pix_fmt", "yuv420p",
        str(out_video),
    ]

    proc = subprocess.Popen(
        ff_cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )

    clicks: list[ClickEvent] = []
    cursor_samples: list[CursorSample] = []
    started = time.perf_counter()
    prev_pressed = False
    sample_interval = 1.0 / 60.0

    try:
        while proc.poll() is None:
            now = time.perf_counter() - started
            if duration is not None and now >= duration:
                break
            nx, ny, pressed = _poll_windows_cursor(screen_w, screen_h)
            cursor_samples.append(CursorSample(time=round(now, 4), x=round(nx, 4), y=round(ny, 4), pressed=pressed))
            if pressed and not prev_pressed:
                clicks.append(ClickEvent(time=round(now, 4), x=round(nx, 4), y=round(ny, 4)))
            prev_pressed = pressed
            time.sleep(sample_interval)
    except KeyboardInterrupt:
        pass
    finally:
        if proc.poll() is None:
            try:
                if proc.stdin:
                    proc.stdin.write(b"q\n")
                    proc.stdin.flush()
                proc.wait(timeout=8)
            except Exception:
                proc.terminate()
                proc.wait(timeout=5)

    total_sec = round(time.perf_counter() - started, 3)
    payload = {
        "screen_size": [screen_w, screen_h],
        "fps": fps,
        "duration": total_sec,
        "clicks": [asdict(c) for c in clicks],
        "cursor": [asdict(s) for s in cursor_samples[::2]],
    }
    out_events.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return payload
