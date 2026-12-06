from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from velvet_cast.cli import main
from velvet_cast.renderer import RenderConfig, build_studio_backdrop, composite_frame, probe_video
from velvet_cast.spring import ClickEvent, ZoomKeyframe, evaluate_camera_track, plan_zoom_keyframes


class VelvetCastTests(unittest.TestCase):
    def test_plan_zoom_keyframes_merges_nearby_clicks(self) -> None:
        clicks = [
            ClickEvent(time=1.0, x=0.2, y=0.3),
            ClickEvent(time=2.0, x=0.4, y=0.5),
            ClickEvent(time=8.0, x=0.8, y=0.7),
        ]
        kfs = plan_zoom_keyframes(clicks, zoom=2.2, hold_sec=2.0, merge_gap_sec=1.5)
        self.assertEqual(len(kfs), 2)
        self.assertGreater(kfs[0].end, 3.9)
        self.assertAlmostEqual(kfs[1].x, 0.8)

    def test_camera_track_stays_within_valid_crop_bounds(self) -> None:
        # Extreme corner click (0.0, 0.0) must still clamp safely to half_view
        kfs = [ZoomKeyframe(start=0.2, end=1.5, x=0.0, y=0.0, zoom=2.5)]
        track = evaluate_camera_track(kfs, fps=30, total_frames=60)
        peak = max(track, key=lambda c: c.zoom)
        self.assertGreater(peak.zoom, 2.2)
        for state in track:
            half = 0.5 / state.zoom
            self.assertGreaterEqual(state.x, half - 1e-6)
            self.assertLessEqual(state.x, 1.0 - half + 1e-6)
            self.assertGreaterEqual(state.y, half - 1e-6)
            self.assertLessEqual(state.y, 1.0 - half + 1e-6)

    def test_end_to_end_cli_render_mp4(self) -> None:
        if not shutil.which("ffmpeg"):
            self.skipTest("ffmpeg not installed")

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            raw_mp4 = tmp_path / "raw.mp4"
            out_mp4 = tmp_path / "polished.mp4"
            events_json = tmp_path / "events.json"

            # Synthesize a crisp 1-second 30fps test video via ffmpeg lavfi
            subprocess.check_call(
                [
                    "ffmpeg", "-y", "-v", "error",
                    "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=1",
                    "-c:v", "libx264", "-pix_fmt", "yuv420p", str(raw_mp4),
                ]
            )
            events_json.write_text(
                json.dumps({"clicks": [{"time": 0.25, "x": 0.3, "y": 0.4}]}),
                encoding="utf-8",
            )

            code = main([
                "render", str(raw_mp4),
                "--events", str(events_json),
                "--out", str(out_mp4),
                "--width", "640", "--height", "360",
                "--padding", "32", "--background", "grid",
            ])
            self.assertEqual(code, 0)
            self.assertTrue(out_mp4.is_file())
            w, h, fps, frames = probe_video(out_mp4)
            self.assertEqual((w, h), (640, 360))
            self.assertGreaterEqual(frames, 28)


if __name__ == "__main__":
    unittest.main()
