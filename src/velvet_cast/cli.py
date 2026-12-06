from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from . import __version__
from .recorder import record_screen_and_clicks
from .renderer import BACKGROUNDS, RenderConfig, render_polished_video
from .spring import ClickEvent, ZoomKeyframe


def _load_events(path: Path) -> tuple[list[ClickEvent], list[ZoomKeyframe] | None]:
    raw = json.loads(path.read_text(encoding="utf-8"))
    clicks = [
        ClickEvent(time=float(c["time"]), x=float(c["x"]), y=float(c["y"]))
        for c in raw.get("clicks", [])
    ]
    kfs = None
    if "keyframes" in raw and isinstance(raw["keyframes"], list):
        kfs = [
            ZoomKeyframe(
                start=float(k["start"]),
                end=float(k["end"]),
                x=float(k["x"]),
                y=float(k["y"]),
                zoom=float(k.get("zoom", 2.0)),
            )
            for k in raw["keyframes"]
        ]
    return clicks, kfs


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="velvet-cast",
        description="Free, open-source Screen Studio alternative — spring-physics auto-zoom and 60fps studio framing.",
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    sub = parser.add_subparsers(dest="command", required=True)

    p_rec = sub.add_parser("record", help="Record desktop screen + mouse click events (Windows native).")
    p_rec.add_argument("--out", default="./raw_capture.mp4", help="Output raw MP4 path.")
    p_rec.add_argument("--events", default="./events.json", help="Output click/cursor telemetry JSON path.")
    p_rec.add_argument("--fps", type=int, default=60)
    p_rec.add_argument("--duration", type=float, default=None, help="Optional recording limit in seconds.")

    p_ren = sub.add_parser("render", help="Render polished studio MP4 with spring-physics zoom from a recording.")
    p_ren.add_argument("input", help="Path to raw screen recording (.mp4/.webm).")
    p_ren.add_argument("--events", default=None, help="Path to clicks/keyframes JSON file.")
    p_ren.add_argument("--out", default="./polished.mp4", help="Output polished MP4 path.")
    p_ren.add_argument("--background", choices=sorted(BACKGROUNDS.keys()), default="obsidian")
    p_ren.add_argument("--zoom", type=float, default=2.0, help="Target click zoom level (default: 2.0).")
    p_ren.add_argument("--hold", type=float, default=2.2, help="Zoom hold seconds after each click (default: 2.2).")
    p_ren.add_argument("--padding", type=int, default=92)
    p_ren.add_argument("--radius", type=int, default=24)
    p_ren.add_argument("--width", type=int, default=1920)
    p_ren.add_argument("--height", type=int, default=1080)
    p_ren.add_argument("--no-ripples", action="store_true", help="Disable white click ripple rings.")

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    try:
        if args.command == "record":
            result = record_screen_and_clicks(
                Path(args.out),
                Path(args.events),
                fps=args.fps,
                duration=args.duration,
            )
            print(json.dumps({"recorded": str(Path(args.out).resolve()), "clicks": len(result["clicks"]), "duration": result["duration"]}, indent=2))
            return 0

        if args.command == "render":
            clicks: list[ClickEvent] = []
            keyframes: list[ZoomKeyframe] | None = None
            if args.events:
                clicks, keyframes = _load_events(Path(args.events))

            cfg = RenderConfig(
                out_width=args.width,
                out_height=args.height,
                padding=args.padding,
                corner_radius=args.radius,
                background=args.background,
                zoom=args.zoom,
                hold_sec=args.hold,
                show_ripples=not args.no_ripples,
            )
            summary = render_polished_video(
                Path(args.input),
                Path(args.out),
                clicks=clicks,
                keyframes=keyframes,
                config=cfg,
            )
            print(json.dumps(summary, indent=2))
            return 0
    except Exception as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
