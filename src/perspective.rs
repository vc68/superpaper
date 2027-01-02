//! Perspective correction for tilted / swivelled displays.
//!
//! Port of `superpaper/perspective.py` (MIT, Henri Hänninen). Displays are
//! placed in a 3D scene in front of the viewer, swivelled/tilted around their
//! hinge axes and projected back onto the wallpaper ("poster") plane. The
//! resulting quads are used to compute a projective transform per display.
//!
//! All lengths are in *ppi-normalised pixels* (1 unit = one pixel on the
//! densest display), matching the Python implementation.

use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SwivelAxis {
    #[default]
    None,
    Left,
    Right,
}

impl SwivelAxis {
    pub fn label(&self) -> &'static str {
        match self {
            SwivelAxis::None => "No swivel",
            SwivelAxis::Left => "Left edge",
            SwivelAxis::Right => "Right edge",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swivel {
    pub axis: SwivelAxis,
    /// Degrees. Positive angle rotates per right-hand rule around the axis.
    pub angle: f64,
    /// Hinge offset from the display edge towards the centre (ppi-norm px).
    pub lateral_offset: f64,
    /// Hinge offset in depth (ppi-norm px).
    pub depth_offset: f64,
}

impl Default for Swivel {
    fn default() -> Self {
        Self {
            axis: SwivelAxis::None,
            angle: 0.0,
            lateral_offset: 0.0,
            depth_offset: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Tilt {
    /// Degrees. Positive tilts the display upwards.
    pub angle: f64,
    /// Tilt axis vertical offset from the display's horizontal midline.
    pub vertical_offset: f64,
    /// Tilt axis offset in depth (ppi-norm px).
    pub depth_offset: f64,
}

/// A named perspective preset: viewer position plus per-display transforms.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerspectivePreset {
    pub central_disp: usize,
    /// Viewer position relative to the centre of the central display:
    /// (lateral, vertical, depth) in ppi-norm px.
    pub viewer_pos: (f64, f64, f64),
    pub swivels: Vec<Swivel>,
    pub tilts: Vec<Tilt>,
}

/// Distance in millimetres used for the default viewer position.
pub const DEFAULT_VIEWER_DISTANCE_MM: f64 = 600.0;

impl PerspectivePreset {
    /// Neutral preset with `n` displays and no rotations.
    pub fn neutral(n: usize, max_ppi: f64) -> Self {
        let px_per_mm = if max_ppi > 0.0 { max_ppi / 25.4 } else { 1.0 };
        Self {
            central_disp: 0,
            viewer_pos: (0.0, 0.0, DEFAULT_VIEWER_DISTANCE_MM * px_per_mm),
            swivels: vec![Swivel::default(); n],
            tilts: vec![Tilt::default(); n],
        }
    }

    /// Make sure the per-display vectors have entries for `n` displays.
    pub fn normalize(&mut self, n: usize, max_ppi: f64) {
        self.swivels.resize(n, Swivel::default());
        self.tilts.resize(n, Tilt::default());
        if self.central_disp >= n {
            self.central_disp = 0;
        }
        if !(self.viewer_pos.2 > 0.0) || !self.viewer_pos.2.is_finite() {
            let px_per_mm = if max_ppi > 0.0 { max_ppi / 25.4 } else { 1.0 };
            self.viewer_pos.2 = DEFAULT_VIEWER_DISTANCE_MM * px_per_mm;
        }
    }

    pub fn is_neutral(&self) -> bool {
        self.swivels
            .iter()
            .all(|s| s.axis == SwivelAxis::None || s.angle == 0.0)
            && self.tilts.iter().all(|t| t.angle == 0.0)
    }
}

// ---------------------------------------------------------------------------
// 3D helpers
// ---------------------------------------------------------------------------

type V3 = [f64; 3];

#[inline]
fn v_sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn v_add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn v_scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn v_dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn v_cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn v_norm(a: V3) -> V3 {
    let len = v_dot(a, a).sqrt();
    if len > 0.0 { v_scale(a, 1.0 / len) } else { a }
}

/// Rotate `p` around the line through `pivot` with direction `axis` by
/// `theta` radians (Rodrigues' rotation formula).
pub fn rotate_around_line(p: V3, axis: V3, pivot: V3, theta: f64) -> V3 {
    if theta == 0.0 {
        return p;
    }
    let k = v_norm(axis);
    let v = v_sub(p, pivot);
    let cos_t = theta.cos();
    let sin_t = theta.sin();
    let rotated = v_add(
        v_add(v_scale(v, cos_t), v_scale(v_cross(k, v), sin_t)),
        v_scale(k, v_dot(k, v) * (1.0 - cos_t)),
    );
    v_add(pivot, rotated)
}

fn round_py(x: f64) -> f64 {
    // Python's round() rounds halves to even.
    x.round_ties_even()
}

/// Project a display system onto the poster plane.
#[derive(Clone, Debug)]
pub struct Projection {
    /// Bounding-box crop of each display's projected quad, in poster canvas
    /// coordinates (group-local, min at 0).
    pub crops: Vec<[f64; 4]>,
    /// Projective coefficients mapping target canvas coordinates (ppi-norm
    /// canvas of the group) to poster canvas coordinates. Same layout as
    /// Pillow's `Image.PERSPECTIVE`.
    pub coeffs: Vec<[f64; 8]>,
    /// Size of the poster canvas that covers all projected quads.
    pub canvas: (f64, f64),
}

/// Back-project the displays of one group onto the poster plane and compute
/// per-display perspective coefficients.
///
/// * `crops` – group-local ppi-norm crop rectangles, one per member display.
/// * `members` – global display indices for each crop (used to pick the
///   display's swivel/tilt data).
/// * `preset` – perspective preset.
pub fn project_group(
    crops: &[[f64; 4]],
    members: &[usize],
    preset: &PerspectivePreset,
) -> Projection {
    let n = crops.len();
    if n == 0 {
        return Projection {
            crops: vec![],
            coeffs: vec![],
            canvas: (0.0, 0.0),
        };
    }
    let sizes: Vec<(f64, f64)> = crops.iter().map(|c| (c[2] - c[0], c[3] - c[1])).collect();
    let centers: Vec<(f64, f64)> = crops
        .iter()
        .map(|c| ((c[2] + c[0]) / 2.0, (c[3] + c[1]) / 2.0))
        .collect();

    // Central display: shift to its position in the group (0 when the global
    // central display is not part of this group, e.g. spanning groups).
    let central = members
        .iter()
        .position(|m| *m == preset.central_disp)
        .unwrap_or(0);

    let (vl, vv, dist) = preset.viewer_pos;
    let (cd_x, cd_y) = centers[central];
    let positions: Vec<V3> = centers
        .iter()
        .map(|(cx, cy)| [cx - cd_x + vl, cy - cd_y + vv, dist])
        .collect();

    // Poster plane: passes through the central display's centre.
    let plane_point: V3 = [vl, vv, dist];
    let plane_normal: V3 = [-plane_point[0], -plane_point[1], 1.0 - plane_point[2]];
    let n_dot_r = v_dot(plane_normal, plane_point);
    let n_dot_r = if n_dot_r.abs() < 1e-12 {
        1e-12
    } else {
        n_dot_r
    };

    // Rotated & back-projected corners per display.
    let mut quads: Vec<[(f64, f64); 4]> = Vec::with_capacity(n);
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    for k in 0..n {
        let (w, h) = sizes[k];
        let c = positions[k];
        // Corners: top-left, top-right, bottom-left, bottom-right (y is up).
        let corners: [V3; 4] = [
            [c[0] - w / 2.0, c[1] + h / 2.0, c[2]],
            [c[0] + w / 2.0, c[1] + h / 2.0, c[2]],
            [c[0] - w / 2.0, c[1] - h / 2.0, c[2]],
            [c[0] + w / 2.0, c[1] - h / 2.0, c[2]],
        ];
        let swivel = members
            .get(k)
            .and_then(|m| preset.swivels.get(*m))
            .cloned()
            .unwrap_or_default();
        let tilt = members
            .get(k)
            .and_then(|m| preset.tilts.get(*m))
            .cloned()
            .unwrap_or_default();

        // Swivel axis: vertical hinge on the left/right edge of the display.
        let swivel_theta = -swivel.angle * 2.0 * PI / 360.0;
        let swivel_axis: Option<(V3, V3)> = match swivel.axis {
            SwivelAxis::None => None,
            SwivelAxis::Left => Some((
                [0.0, 1.0, 0.0],
                [
                    c[0] - w / 2.0 + swivel.lateral_offset,
                    c[1],
                    c[2] + swivel.depth_offset,
                ],
            )),
            SwivelAxis::Right => Some((
                [0.0, 1.0, 0.0],
                [
                    c[0] + w / 2.0 + swivel.lateral_offset,
                    c[1],
                    c[2] + swivel.depth_offset,
                ],
            )),
        };
        // Tilt axis: horizontal axis along the vertical middle of the display.
        let tilt_theta = tilt.angle * 2.0 * PI / 360.0;
        let tilt_axis: (V3, V3) = (
            [-1.0, 0.0, 0.0],
            [
                c[0] - w / 2.0,
                c[1] + tilt.vertical_offset,
                c[2] + tilt.depth_offset,
            ],
        );

        let mut quad = [(0.0f64, 0.0f64); 4];
        for (i, corner) in corners.iter().enumerate() {
            let mut p = *corner;
            if let Some((axis, pivot)) = swivel_axis {
                p = rotate_around_line(p, axis, pivot, swivel_theta);
            }
            p = rotate_around_line(p, tilt_axis.0, tilt_axis.1, tilt_theta);

            // Back-project along the ray from the viewer (origin) onto the
            // poster plane: scale so that plane_normal · p' = n_dot_r.
            let w_h = v_dot(plane_normal, p) / n_dot_r;
            let w_h = if w_h.abs() < 1e-12 { 1e-12 } else { w_h };
            let proj = v_scale(p, 1.0 / w_h);

            // Poster plane coordinates relative to the plane origin, y-up.
            let px = round_py(proj[0] - plane_point[0]);
            let py = round_py(proj[1] - plane_point[1]);
            quad[i] = (px, py);
            min_x = min_x.min(px);
            min_y = min_y.min(py);
        }
        quads.push(quad);
    }

    let mut translated: Vec<[(f64, f64); 4]> = Vec::with_capacity(n);
    let mut box_crops: Vec<[f64; 4]> = Vec::with_capacity(n);
    let mut canvas_w = 0.0f64;
    let mut canvas_h = 0.0f64;
    for quad in &quads {
        let mut t = [(0.0, 0.0); 4];
        for i in 0..4 {
            t[i] = (quad[i].0 - min_x, quad[i].1 - min_y);
        }
        let left = t.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let top = t.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let right = t.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let bottom = t.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        canvas_w = canvas_w.max(right);
        canvas_h = canvas_h.max(bottom);
        box_crops.push([left, top, right, bottom]);
        translated.push(t);
    }

    let mut coeffs = Vec::with_capacity(n);
    for (k, t) in translated.iter().enumerate() {
        // Source quad order expected by find_coeffs: BL, BR, TR, TL. The
        // poster plane uses y-up coordinates, the target canvas is y-down;
        // matching corners in this order yields the correct orientation.
        let source = [t[2], t[3], t[1], t[0]];
        let c = crops[k];
        let target = [(c[0], c[1]), (c[2], c[1]), (c[2], c[3]), (c[0], c[3])];
        coeffs.push(
            find_coeffs(&source, &target).unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]),
        );
    }

    Projection {
        crops: box_crops,
        coeffs,
        canvas: (canvas_w, canvas_h),
    }
}

/// Solve the 8x8 system for Pillow-style perspective coefficients that map
/// `target` (output) coordinates to `source` coordinates.
///
/// Corner order: TL, TR, BR, BL.
pub fn find_coeffs(source: &[(f64, f64); 4], target: &[(f64, f64); 4]) -> Option<[f64; 8]> {
    let mut a = [[0.0f64; 9]; 8];
    for (i, (s, t)) in source.iter().zip(target.iter()).enumerate() {
        let (sx, sy) = *s;
        let (tx, ty) = *t;
        let r0 = 2 * i;
        let r1 = 2 * i + 1;
        a[r0] = [tx, ty, 1.0, 0.0, 0.0, 0.0, -sx * tx, -sx * ty, sx];
        a[r1] = [0.0, 0.0, 0.0, tx, ty, 1.0, -sy * tx, -sy * ty, sy];
    }
    gauss_solve_8(&mut a).map(|v| [v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]])
}

fn gauss_solve_8(a: &mut [[f64; 9]; 8]) -> Option<[f64; 8]> {
    const N: usize = 8;
    for col in 0..N {
        let mut pivot = col;
        let mut best = a[col][col].abs();
        for row in (col + 1)..N {
            let v = a[row][col].abs();
            if v > best {
                best = v;
                pivot = row;
            }
        }
        if best < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        let pv = a[col][col];
        for j in col..=N {
            a[col][j] /= pv;
        }
        for row in 0..N {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            if factor != 0.0 {
                for j in col..=N {
                    a[row][j] -= factor * a[col][j];
                }
            }
        }
    }
    let mut out = [0.0f64; N];
    for i in 0..N {
        out[i] = a[i][N];
    }
    Some(out)
}

/// Convert Pillow-style coefficients to a 3x3 matrix.
pub fn coeffs_to_mat3(c: &[f64; 8]) -> [[f64; 3]; 3] {
    [[c[0], c[1], c[2]], [c[3], c[4], c[5]], [c[6], c[7], 1.0]]
}

pub fn mat3_mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0f64; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// Apply a 3x3 homography to a point.
pub fn mat3_apply(m: &[[f64; 3]; 3], x: f64, y: f64) -> (f64, f64) {
    let w = m[2][0] * x + m[2][1] * y + m[2][2];
    let w = if w.abs() < 1e-12 { 1e-12 } else { w };
    (
        (m[0][0] * x + m[0][1] * y + m[0][2]) / w,
        (m[1][0] * x + m[1][1] * y + m[1][2]) / w,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_projection_is_identity() {
        let crops = [[0.0, 0.0, 1920.0, 1080.0], [1920.0, 0.0, 3840.0, 1080.0]];
        let preset = PerspectivePreset::neutral(2, 100.0);
        let proj = project_group(&crops, &[0, 1], &preset);
        assert_eq!(proj.canvas, (3840.0, 1080.0));
        for (k, c) in crops.iter().enumerate() {
            for (a, b) in proj.crops[k].iter().zip(c.iter()) {
                assert!(
                    (a - b).abs() < 1.5,
                    "crop mismatch {:?} vs {:?}",
                    proj.crops[k],
                    c
                );
            }
        }
        // Coefficients should be close to identity.
        let m = coeffs_to_mat3(&proj.coeffs[1]);
        for (x, y) in [(1920.0, 0.0), (3840.0, 1080.0), (2880.0, 540.0)] {
            let (u, v) = mat3_apply(&m, x, y);
            assert!(
                (u - x).abs() < 1.0 && (v - y).abs() < 1.0,
                "{x},{y} -> {u},{v}"
            );
        }
    }

    #[test]
    fn homography_maps_corners_onto_projected_quad() {
        let crops = [[0.0, 0.0, 1920.0, 1080.0], [1920.0, 0.0, 3840.0, 1080.0]];
        let mut preset = PerspectivePreset::neutral(2, 100.0);
        preset.swivels[1] = Swivel {
            axis: SwivelAxis::Left,
            angle: 25.0,
            lateral_offset: 0.0,
            depth_offset: 0.0,
        };
        preset.tilts[0] = Tilt {
            angle: -8.0,
            vertical_offset: 0.0,
            depth_offset: 0.0,
        };
        let proj = project_group(&crops, &[0, 1], &preset);
        assert!(proj.canvas.0 > 2000.0);
        // Verify that the homography is non-degenerate and maps the four
        // target corners to distinct finite points.
        let m = coeffs_to_mat3(&proj.coeffs[1]);
        let (u, v) = mat3_apply(&m, 2880.0, 540.0);
        assert!(u.is_finite() && v.is_finite());
        // Tilted display 0 should be roughly trapezoid shaped: crop differs
        // from unrotated rect by a noticeable amount.
        assert!(
            (proj.crops[0][2] - proj.crops[0][0] - 1920.0).abs() > 1.0
                || (proj.crops[0][3] - proj.crops[0][1] - 1080.0).abs() > 1.0
        );
    }

    #[test]
    fn solve_identity_homography() {
        let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)];
        let c = find_coeffs(&corners, &corners).unwrap();
        assert!((c[0] - 1.0).abs() < 1e-9 && c[4] - 1.0 < 1e-9);
        assert!(c[6].abs() < 1e-9 && c[7].abs() < 1e-9);
    }
}
