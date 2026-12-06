use clap::ValueEnum;
use rayon::prelude::*;

use crate::spring::CameraState;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BackdropStyle {
    Obsidian,
    Grid,
    Slate,
    StudioWhite,
}

#[derive(Debug, Clone, Copy)]
pub struct Ripple {
    pub x: f64,
    pub y: f64,
    pub progress: f64, // 0.0 .. 1.0
}

pub struct Compositor {
    pub out_w: usize,
    pub out_h: usize,
    pub box_x: usize,
    pub box_y: usize,
    pub box_w: usize,
    pub box_h: usize,
    backdrop_with_shadow: Vec<u8>, // RGB24 pre-composited studio background + soft shadow
    box_alpha: Vec<u8>,            // box_w * box_h anti-aliased rounded-rect mask
    bezel_alpha: Vec<u8>,          // box_w * box_h hairline specular border
    bezel_color: [u8; 3],
}

fn sdf_rounded_rect(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
    let hx = w * 0.5;
    let hy = h * 0.5;
    let cx = (px - hx).abs() - (hx - r);
    let cy = (py - hy).abs() - (hy - r);
    let out_d = cx.max(0.0).hypot(cy.max(0.0));
    let in_d = cx.max(cy).min(0.0);
    out_d + in_d - r
}

fn build_backdrop_rgb(w: usize, h: usize, style: BackdropStyle) -> Vec<u8> {
    let (top, bot, has_grid) = match style {
        BackdropStyle::Obsidian => ([22.0_f32, 22.0, 26.0], [3.0_f32, 3.0, 4.0], false),
        BackdropStyle::Grid => ([22.0, 22.0, 26.0], [4.0, 4.0, 6.0], true),
        BackdropStyle::Slate => ([44.0, 44.0, 50.0], [9.0, 9.0, 12.0], false),
        BackdropStyle::StudioWhite => ([250.0, 250.0, 252.0], [216.0, 216.0, 222.0], false),
    };

    let mut buf = vec![0u8; w * h * 3];
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;

    buf.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        let ny = (y as f32) / hf;
        for x in 0..w {
            let nx = ((x as f32) / wf) * 2.0 - 1.0;
            let d = (nx * 0.8).hypot((ny - 0.15) * 1.1);
            let radial = (1.0 - d).clamp(0.0, 1.0);
            let mix = 0.35 * (1.0 - ny) + 0.65 * radial;
            let mut r = (bot[0] + (top[0] - bot[0]) * mix).clamp(0.0, 255.0) as u8;
            let mut g = (bot[1] + (top[1] - bot[1]) * mix).clamp(0.0, 255.0) as u8;
            let mut b = (bot[2] + (top[2] - bot[2]) * mix).clamp(0.0, 255.0) as u8;

            if has_grid && x >= 18 && y >= 18 && (x - 18) % 32 == 0 && (y - 18) % 32 == 0 {
                r = r.saturating_add(34);
                g = g.saturating_add(34);
                b = b.saturating_add(38);
            }
            let i = x * 3;
            row[i] = r;
            row[i + 1] = g;
            row[i + 2] = b;
        }
    });

    buf
}

fn box_blur_separable(mask: &mut [f32], w: usize, h: usize, radius: usize) {
    if radius == 0 {
        return;
    }
    let mut temp = vec![0.0_f32; w * h];
    let inv = 1.0 / ((radius * 2 + 1) as f32);

    // Horizontal pass
    temp.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        let src_row = &mask[y * w..(y + 1) * w];
        let mut sum = src_row[0] * (radius as f32 + 1.0);
        for k in 1..=radius {
            sum += src_row[k.min(w - 1)];
        }
        for x in 0..w {
            out_row[x] = sum * inv;
            let add_idx = (x + radius + 1).min(w - 1);
            let sub_idx = x.saturating_sub(radius);
            sum += src_row[add_idx] - src_row[sub_idx];
        }
    });

    // Vertical pass
    for x in 0..w {
        let mut sum = temp[x] * (radius as f32 + 1.0);
        for k in 1..=radius {
            sum += temp[k.min(h - 1) * w + x];
        }
        for y in 0..h {
            mask[y * w + x] = sum * inv;
            let add_y = (y + radius + 1).min(h - 1);
            let sub_y = y.saturating_sub(radius);
            sum += temp[add_y * w + x] - temp[sub_y * w + x];
        }
    }
}

impl Compositor {
    pub fn new(
        out_w: usize,
        out_h: usize,
        src_w: usize,
        src_h: usize,
        padding: usize,
        corner_radius: usize,
        style: BackdropStyle,
    ) -> Self {
        let avail_w = out_w.saturating_sub(padding * 2).max(2);
        let avail_h = out_h.saturating_sub(padding * 2).max(2);
        let scale = (avail_w as f64 / src_w.max(1) as f64).min(avail_h as f64 / src_h.max(1) as f64);
        let box_w = (((src_w as f64 * scale).round() as usize) / 2 * 2).max(2);
        let box_h = (((src_h as f64 * scale).round() as usize) / 2 * 2).max(2);
        let box_x = (out_w - box_w) / 2;
        let box_y = (out_h - box_h) / 2;
        let r = (corner_radius as f32).min((box_w.min(box_h) as f32) * 0.45);

        let mut backdrop = build_backdrop_rgb(out_w, out_h, style);

        // Precompute soft studio drop shadow using 3-pass separable box blur (~Gaussian)
        let mut shadow = vec![0.0_f32; out_w * out_h];
        let shadow_off_y = 14usize;
        for y in 0..box_h {
            let sy = y + box_y + shadow_off_y;
            if sy >= out_h {
                continue;
            }
            for x in 0..box_w {
                let d = sdf_rounded_rect(x as f32 + 0.5, y as f32 + 0.5, box_w as f32, box_h as f32, r);
                if d <= 0.0 {
                    shadow[sy * out_w + (box_x + x)] = 1.0;
                }
            }
        }
        let blur_r = (padding / 4).clamp(6, 26);
        for _ in 0..3 {
            box_blur_separable(&mut shadow, out_w, out_h, blur_r);
        }

        let shadow_strength = match style {
            BackdropStyle::StudioWhite => 0.28_f32,
            _ => 0.72_f32,
        };
        for i in 0..(out_w * out_h) {
            let a = (shadow[i] * shadow_strength).clamp(0.0, 1.0);
            if a > 0.001 {
                let inv = 1.0 - a;
                let p = i * 3;
                backdrop[p] = (backdrop[p] as f32 * inv) as u8;
                backdrop[p + 1] = (backdrop[p + 1] as f32 * inv) as u8;
                backdrop[p + 2] = (backdrop[p + 2] as f32 * inv) as u8;
            }
        }

        // Precompute rounded-rect mask + 1.2px specular bezel
        let mut box_alpha = vec![0u8; box_w * box_h];
        let mut bezel_alpha = vec![0u8; box_w * box_h];
        for y in 0..box_h {
            for x in 0..box_w {
                let d = sdf_rounded_rect(x as f32 + 0.5, y as f32 + 0.5, box_w as f32, box_h as f32, r);
                let a = (0.5 - d).clamp(0.0, 1.0);
                box_alpha[y * box_w + x] = (a * 255.0).round() as u8;
                let rim = (1.0 - (d + 0.6).abs() / 1.1).clamp(0.0, 1.0);
                bezel_alpha[y * box_w + x] = (rim * 58.0).round() as u8;
            }
        }

        let bezel_color = match style {
            BackdropStyle::StudioWhite => [0, 0, 0],
            _ => [255, 255, 255],
        };

        Self {
            out_w,
            out_h,
            box_x,
            box_y,
            box_w,
            box_h,
            backdrop_with_shadow: backdrop,
            box_alpha,
            bezel_alpha,
            bezel_color,
        }
    }

    /// Render a single frame in parallel across all CPU cores into `out_buf` (RGB24).
    pub fn render_frame(
        &self,
        src_rgb: &[u8],
        src_w: usize,
        src_h: usize,
        cam: CameraState,
        ripple: Option<Ripple>,
        out_buf: &mut [u8],
    ) {
        assert_eq!(out_buf.len(), self.out_w * self.out_h * 3);
        out_buf.copy_from_slice(&self.backdrop_with_shadow);

        let crop_w = ((src_w as f64) / cam.zoom).max(2.0);
        let crop_h = ((src_h as f64) / cam.zoom).max(2.0);
        let left = (cam.x * (src_w as f64) - crop_w * 0.5).clamp(0.0, (src_w as f64) - crop_w);
        let top = (cam.y * (src_h as f64) - crop_h * 0.5).clamp(0.0, (src_h as f64) - crop_h);

        let step_x = crop_w / (self.box_w as f64);
        let step_y = crop_h / (self.box_h as f64);

        // Precompute click ripple center in destination box space if active
        let ripple_box = ripple.and_then(|rp| {
            let rx_src = rp.x * (src_w as f64);
            let ry_src = rp.y * (src_h as f64);
            if rx_src >= left && rx_src <= left + crop_w && ry_src >= top && ry_src <= top + crop_h {
                let bx = ((rx_src - left) / crop_w) * (self.box_w as f64);
                let by = ((ry_src - top) / crop_h) * (self.box_h as f64);
                let radius = 12.0 + rp.progress * 38.0;
                let alpha = ((1.0 - rp.progress) * 0.88).clamp(0.0, 1.0);
                Some((bx as f32, by as f32, radius as f32, alpha as f32))
            } else {
                None
            }
        });

        let box_x = self.box_x;
        let box_y = self.box_y;
        let box_w = self.box_w;
        let box_h = self.box_h;
        let out_w = self.out_w;
        let box_alpha = &self.box_alpha;
        let bezel_alpha = &self.bezel_alpha;
        let bezel_col = self.bezel_color;

        let slice_start = box_y * out_w * 3;
        let slice_end = (box_y + box_h) * out_w * 3;
        let active_rows = &mut out_buf[slice_start..slice_end];

        active_rows.par_chunks_mut(out_w * 3).enumerate().for_each(|(dy, out_row)| {
            let sy_f = top + (dy as f64 + 0.5) * step_y - 0.5;
            let sy0 = (sy_f.floor().max(0.0) as usize).min(src_h - 1);
            let sy1 = (sy0 + 1).min(src_h - 1);
            let fy = (sy_f - (sy0 as f64)).clamp(0.0, 1.0) as f32;
            let fy_inv = 1.0 - fy;

            let row0 = sy0 * src_w * 3;
            let row1 = sy1 * src_w * 3;

            for dx in 0..box_w {
                let ma = box_alpha[dy * box_w + dx];
                if ma == 0 {
                    continue;
                }

                let sx_f = left + (dx as f64 + 0.5) * step_x - 0.5;
                let sx0 = (sx_f.floor().max(0.0) as usize).min(src_w - 1);
                let sx1 = (sx0 + 1).min(src_w - 1);
                let fx = (sx_f - (sx0 as f64)).clamp(0.0, 1.0) as f32;
                let fx_inv = 1.0 - fx;

                let w00 = fx_inv * fy_inv;
                let w10 = fx * fy_inv;
                let w01 = fx_inv * fy;
                let w11 = fx * fy;

                let p00 = row0 + sx0 * 3;
                let p10 = row0 + sx1 * 3;
                let p01 = row1 + sx0 * 3;
                let p11 = row1 + sx1 * 3;

                let mut r = src_rgb[p00] as f32 * w00
                    + src_rgb[p10] as f32 * w10
                    + src_rgb[p01] as f32 * w01
                    + src_rgb[p11] as f32 * w11;
                let mut g = src_rgb[p00 + 1] as f32 * w00
                    + src_rgb[p10 + 1] as f32 * w10
                    + src_rgb[p01 + 1] as f32 * w01
                    + src_rgb[p11 + 1] as f32 * w11;
                let mut b = src_rgb[p00 + 2] as f32 * w00
                    + src_rgb[p10 + 2] as f32 * w10
                    + src_rgb[p01 + 2] as f32 * w01
                    + src_rgb[p11 + 2] as f32 * w11;

                if let Some((rcx, rcy, rrad, ralpha)) = ripple_box {
                    let dist = ((dx as f32 - rcx).hypot(dy as f32 - rcy) - rrad).abs();
                    if dist < 2.2 {
                        let ring = ((2.2 - dist) / 2.2) * ralpha;
                        r = r * (1.0 - ring) + 255.0 * ring;
                        g = g * (1.0 - ring) + 255.0 * ring;
                        b = b * (1.0 - ring) + 255.0 * ring;
                    }
                }

                let dst_i = (box_x + dx) * 3;
                if ma == 255 {
                    out_row[dst_i] = r as u8;
                    out_row[dst_i + 1] = g as u8;
                    out_row[dst_i + 2] = b as u8;
                } else {
                    let a = ma as f32 / 255.0;
                    let inv = 1.0 - a;
                    out_row[dst_i] = (r * a + out_row[dst_i] as f32 * inv) as u8;
                    out_row[dst_i + 1] = (g * a + out_row[dst_i + 1] as f32 * inv) as u8;
                    out_row[dst_i + 2] = (b * a + out_row[dst_i + 2] as f32 * inv) as u8;
                }

                let ba = bezel_alpha[dy * box_w + dx];
                if ba > 0 {
                    let a = ba as f32 / 255.0;
                    let inv = 1.0 - a;
                    out_row[dst_i] = (bezel_col[0] as f32 * a + out_row[dst_i] as f32 * inv) as u8;
                    out_row[dst_i + 1] = (bezel_col[1] as f32 * a + out_row[dst_i + 1] as f32 * inv) as u8;
                    out_row[dst_i + 2] = (bezel_col[2] as f32 * a + out_row[dst_i + 2] as f32 * inv) as u8;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compositor_renders_rounded_frame_and_preserves_backdrop_corners() {
        let comp = Compositor::new(320, 180, 320, 180, 24, 16, BackdropStyle::Obsidian);
        let src = vec![240u8; 320 * 180 * 3];
        let mut out = vec![0u8; 320 * 180 * 3];
        comp.render_frame(
            &src,
            320,
            180,
            CameraState { x: 0.5, y: 0.5, zoom: 1.5 },
            Some(Ripple { x: 0.5, y: 0.5, progress: 0.2 }),
            &mut out,
        );
        // Top-left corner outside padded frame stays dark studio backdrop
        assert!(out[0] < 40);
        // Center pixel inside bright source frame is bright
        let center = (90 * 320 + 160) * 3;
        assert!(out[center] > 200);
    }
}
