use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ClickEvent {
    pub time: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ZoomKeyframe {
    pub start: f64,
    pub end: f64,
    pub x: f64,
    pub y: f64,
    #[serde(default = "default_zoom")]
    pub zoom: f64,
}

fn default_zoom() -> f64 {
    2.0
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EventsFile {
    #[serde(default)]
    pub clicks: Vec<ClickEvent>,
    #[serde(default)]
    pub keyframes: Option<Vec<ZoomKeyframe>>,
}

#[derive(Debug, Clone, Copy)]
pub struct CameraState {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

/// Convert raw click timestamps into smooth, non-jittery zoom segments.
pub fn plan_zoom_keyframes(
    clicks: &[ClickEvent],
    zoom: f64,
    hold_sec: f64,
    lead_in_sec: f64,
    merge_gap_sec: f64,
) -> Vec<ZoomKeyframe> {
    if clicks.is_empty() {
        return Vec::new();
    }

    let mut ordered = clicks.to_vec();
    ordered.sort_by(|a, b| a.time.total_cmp(&b.time));

    let mut segments: Vec<ZoomKeyframe> = Vec::new();
    for click in ordered {
        let seg_start = (click.time - lead_in_sec).max(0.0);
        let seg_end = click.time + hold_sec;
        let cx = click.x.clamp(0.0, 1.0);
        let cy = click.y.clamp(0.0, 1.0);

        if let Some(prev) = segments.last_mut() {
            if seg_start <= prev.end + merge_gap_sec {
                prev.x = prev.x * 0.35 + cx * 0.65;
                prev.y = prev.y * 0.35 + cy * 0.65;
                prev.end = prev.end.max(seg_end);
                prev.zoom = prev.zoom.max(zoom);
                continue;
            }
        }

        segments.push(ZoomKeyframe {
            start: seg_start,
            end: seg_end,
            x: cx,
            y: cy,
            zoom,
        });
    }

    segments
}

/// Sub-stepped 2nd-order spring integrator for buttery-smooth camera motion.
pub struct Spring1D {
    pub value: f64,
    pub velocity: f64,
    pub stiffness: f64,
    pub damping: f64,
}

impl Spring1D {
    pub fn new(value: f64, stiffness: f64, damping: f64) -> Self {
        Self {
            value,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub fn step(&mut self, target: f64, dt: f64) -> f64 {
        let sub_steps = ((dt / (1.0 / 120.0)).ceil() as usize).max(1);
        let h = dt / (sub_steps as f64);
        for _ in 0..sub_steps {
            let force = (target - self.value) * self.stiffness;
            let accel = force - self.velocity * self.damping;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        self.value
    }
}

pub fn evaluate_camera_track(
    keyframes: &[ZoomKeyframe],
    fps: u32,
    total_frames: usize,
    stiffness: f64,
) -> Vec<CameraState> {
    let damping = 2.0 * stiffness.sqrt() * 0.96;
    let mut sx = Spring1D::new(0.5, stiffness, damping);
    let mut sy = Spring1D::new(0.5, stiffness, damping);
    let mut sz = Spring1D::new(1.0, stiffness, damping);

    let safe_fps = fps.max(1) as f64;
    let dt = 1.0 / safe_fps;
    let mut track = Vec::with_capacity(total_frames);

    for frame in 0..total_frames {
        let t = (frame as f64) / safe_fps;
        let mut tx = 0.5;
        let mut ty = 0.5;
        let mut tz = 1.0;

        for kf in keyframes {
            if t >= kf.start && t <= kf.end {
                tx = kf.x;
                ty = kf.y;
                tz = kf.zoom;
                break;
            }
        }

        let zoom = sz.step(tz, dt).max(1.0);
        let half = 0.5 / zoom;
        let x = sx.step(tx, dt).clamp(half, 1.0 - half);
        let y = sy.step(ty, dt).clamp(half, 1.0 - half);
        track.push(CameraState { x, y, zoom });
    }

    track
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_nearby_clicks_into_single_hold() {
        let clicks = vec![
            ClickEvent { time: 1.0, x: 0.2, y: 0.3 },
            ClickEvent { time: 2.0, x: 0.4, y: 0.5 },
            ClickEvent { time: 8.0, x: 0.8, y: 0.7 },
        ];
        let kfs = plan_zoom_keyframes(&clicks, 2.2, 2.0, 0.18, 1.5);
        assert_eq!(kfs.len(), 2);
        assert!(kfs[0].end > 3.9);
        assert!((kfs[1].x - 0.8).abs() < 1e-6);
    }

    #[test]
    fn camera_clamps_safely_at_extreme_corners() {
        let kfs = vec![ZoomKeyframe {
            start: 0.1,
            end: 1.5,
            x: 0.0,
            y: 0.0,
            zoom: 2.5,
        }];
        let track = evaluate_camera_track(&kfs, 60, 120, 105.0);
        let peak = track
            .iter()
            .map(|c| c.zoom)
            .fold(1.0_f64, |acc, v| acc.max(v));
        assert!(peak > 2.2);
        for st in track {
            let half = 0.5 / st.zoom;
            assert!(st.x >= half - 1e-6 && st.x <= 1.0 - half + 1e-6);
            assert!(st.y >= half - 1e-6 && st.y <= 1.0 - half + 1e-6);
        }
    }
}
