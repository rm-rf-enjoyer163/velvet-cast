from __future__ import annotations

import math
from dataclasses import dataclass


@dataclass(frozen=True)
class ClickEvent:
    time: float
    x: float  # normalized 0.0 .. 1.0
    y: float  # normalized 0.0 .. 1.0


@dataclass(frozen=True)
class ZoomKeyframe:
    start: float
    end: float
    x: float  # normalized focus 0.0 .. 1.0
    y: float
    zoom: float = 2.0


@dataclass(frozen=True)
class CameraState:
    x: float
    y: float
    zoom: float


def plan_zoom_keyframes(
    clicks: list[ClickEvent],
    *,
    zoom: float = 2.0,
    hold_sec: float = 2.2,
    lead_in_sec: float = 0.18,
    merge_gap_sec: float = 1.6,
) -> list[ZoomKeyframe]:
    """Turn raw click events into clean, non-jittery zoom segments.

    Nearby clicks in time smoothly extend the active zoom window instead of
    bouncing the camera in and out aggressively.
    """
    if not clicks:
        return []

    ordered = sorted(clicks, key=lambda c: c.time)
    segments: list[ZoomKeyframe] = []

    for click in ordered:
        seg_start = max(0.0, click.time - lead_in_sec)
        seg_end = click.time + hold_sec
        cx = max(0.0, min(1.0, click.x))
        cy = max(0.0, min(1.0, click.y))

        if segments and seg_start <= segments[-1].end + merge_gap_sec:
            prev = segments[-1]
            # Blend focus slightly toward latest click while extending hold cleanly
            blended_x = prev.x * 0.35 + cx * 0.65
            blended_y = prev.y * 0.35 + cy * 0.65
            segments[-1] = ZoomKeyframe(
                start=prev.start,
                end=max(prev.end, seg_end),
                x=blended_x,
                y=blended_y,
                zoom=max(prev.zoom, zoom),
            )
        else:
            segments.append(ZoomKeyframe(start=seg_start, end=seg_end, x=cx, y=cy, zoom=zoom))

    return segments


class Spring1D:
    """Critically/slightly-underdamped 2nd-order spring integrator for buttery camera motion."""

    def __init__(self, value: float, stiffness: float = 110.0, damping: float = 21.0) -> None:
        self.value = float(value)
        self.velocity = 0.0
        self.stiffness = float(stiffness)
        self.damping = float(damping)

    def step(self, target: float, dt: float) -> float:
        # Sub-step for numerical stability even at low frame rates
        sub_steps = max(1, int(math.ceil(dt / (1.0 / 120.0))))
        h = dt / sub_steps
        for _ in range(sub_steps):
            force = (target - self.value) * self.stiffness
            accel = force - self.velocity * self.damping
            self.velocity += accel * h
            self.value += self.velocity * h
        return self.value


def evaluate_camera_track(
    keyframes: list[ZoomKeyframe],
    *,
    fps: int,
    total_frames: int,
    stiffness: float = 95.0,
    damping: float = 19.5,
) -> list[CameraState]:
    """Simulate smooth spring-physics camera positions for every output frame."""
    sx = Spring1D(0.5, stiffness=stiffness, damping=damping)
    sy = Spring1D(0.5, stiffness=stiffness, damping=damping)
    sz = Spring1D(1.0, stiffness=stiffness, damping=damping)

    dt = 1.0 / max(1, fps)
    track: list[CameraState] = []

    for frame in range(total_frames):
        t = frame / max(1, fps)
        target_x, target_y, target_zoom = 0.5, 0.5, 1.0

        for kf in keyframes:
            if kf.start <= t <= kf.end:
                target_x, target_y, target_zoom = kf.x, kf.y, kf.zoom
                break

        cur_zoom = max(1.0, sz.step(target_zoom, dt))
        cur_x = sx.step(target_x, dt)
        cur_y = sy.step(target_y, dt)

        # Clamp focus center so zoomed crop never exposes out-of-bounds pixels
        half_view = 0.5 / cur_zoom
        cur_x = max(half_view, min(1.0 - half_view, cur_x))
        cur_y = max(half_view, min(1.0 - half_view, cur_y))

        track.append(CameraState(x=cur_x, y=cur_y, zoom=cur_zoom))

    return track
