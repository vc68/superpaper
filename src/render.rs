//! Wallpaper composition pipeline.
//!
//! A [`RenderPlan`] captures everything needed to draw the wallpaper for a
//! profile on the current display layout (groups, crops, perspective data,
//! output canvas). [`render_plan`] then draws it from the decoded source
//! images at full quality or at a reduced scale for instant GUI previews.

use crate::display_system::{Display, DisplaySystem};
use crate::imaging::{self, Quality};
use crate::perspective::{self, Projection};
use crate::profile::{EffectiveKind, Profile};

use image::RgbImage;
use rayon::prelude::*;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct GroupPlan {
    /// Indices into the display list.
    pub displays: Vec<usize>,
    /// Index into the source file list.
    pub image_index: usize,
    /// Crop rectangles in group-local ppi-normalised canvas coordinates,
    /// aligned with `displays`.
    pub crops: Vec<[f64; 4]>,
    /// Size of the ppi-normalised canvas of this group.
    pub canvas: (f64, f64),
    /// Perspective projection data, when enabled for this group.
    pub projection: Option<Projection>,
    /// Native resolution of each display in the group.
    pub resolutions: Vec<(u32, u32)>,
}

#[derive(Clone, Debug)]
pub struct RenderPlan {
    pub kind: EffectiveKind,
    pub displays: Vec<Display>,
    /// Final desktop canvas in pixels.
    pub canvas: (u32, u32),
    pub groups: Vec<GroupPlan>,
    /// Image files used by the groups.
    pub source_files: Vec<PathBuf>,
    /// Name of the perspective preset in use, if any.
    pub perspective_name: Option<String>,
}

/// Translate crops so the group's bounding top-left sits at (0, 0).
fn translate_group_crops(crops: &[[f64; 4]]) -> Vec<[f64; 4]> {
    if crops.is_empty() {
        return vec![];
    }
    let min_l = crops.iter().map(|c| c[0]).fold(f64::INFINITY, f64::min);
    let min_t = crops.iter().map(|c| c[1]).fold(f64::INFINITY, f64::min);
    crops
        .iter()
        .map(|c| [c[0] - min_l, c[1] - min_t, c[2] - min_l, c[3] - min_t])
        .collect()
}

/// Size of the canvas covering the crop rectangles.
pub fn crops_canvas(crops: &[[f64; 4]]) -> (f64, f64) {
    let mut w = 0.0f64;
    let mut h = 0.0f64;
    for c in crops {
        w = w.max(c[2]);
        h = h.max(c[3]);
    }
    (w, h)
}

/// Build a render plan for `profile` with the given (already selected) files.
///
/// For `Single` and `Advanced` profiles `files[0]` (per group) is used; for
/// `Multi` profiles one file per display is expected.
pub fn build_render_plan(
    ds: &DisplaySystem,
    profile: &Profile,
    files: &[PathBuf],
) -> Result<RenderPlan, String> {
    let n = ds.displays.len();
    if n == 0 {
        return Err("没有检测到显示器。".into());
    }
    let kind = profile.effective_kind();
    let manual = profile.manual_offsets(n);
    let all_crops = ds.crops(&manual);
    let canvas = ds.desktop_canvas();
    let perspective = ds.perspective_for(&profile.perspective);
    let perspective_name = perspective.map(|_| profile.perspective.clone());

    let mut groups: Vec<GroupPlan> = Vec::new();
    let mut sources: Vec<PathBuf> = Vec::new();

    match kind {
        EffectiveKind::Simple => {
            let Some(first) = files.first() else {
                return Err("没有找到这个配置方案可用的图片。".into());
            };
            let displays: Vec<usize> = (0..n).collect();
            let crops = translate_group_crops(&all_crops);
            let resolutions = ds.displays.iter().map(|d| d.resolution).collect();
            groups.push(GroupPlan {
                displays,
                image_index: 0,
                canvas: crops_canvas(&crops),
                crops,
                projection: None,
                resolutions,
            });
            sources.push(first.clone());
        }
        EffectiveKind::Multi => {
            if files.len() < n {
                return Err(format!(
                    "「每屏一张」模式需要为每台显示器各准备一张图片（需要 {n} 张，当前只有 {} 张）。",
                    files.len()
                ));
            }
            for i in 0..n {
                let res = ds.displays[i].resolution;
                groups.push(GroupPlan {
                    displays: vec![i],
                    image_index: i,
                    crops: vec![[0.0, 0.0, res.0 as f64, res.1 as f64]],
                    canvas: (res.0 as f64, res.1 as f64),
                    projection: None,
                    resolutions: vec![res],
                });
                sources.push(files[i].clone());
            }
        }
        EffectiveKind::Advanced => {
            let group_ids: Vec<Vec<usize>> = match &profile.spangroups {
                Some(gs) if !gs.is_empty() => {
                    let mut seen = vec![false; n];
                    let mut cleaned: Vec<Vec<usize>> = Vec::new();
                    for g in gs {
                        let mut members: Vec<usize> = Vec::new();
                        for &id in g {
                            if id >= n {
                                return Err(format!(
                                    "拼接分区引用了显示器 {id}，但当前只连接了 {n} 台显示器。"
                                ));
                            }
                            if !members.contains(&id) {
                                members.push(id);
                            }
                        }
                        if members.is_empty() {
                            continue;
                        }
                        members.sort_unstable();
                        for &m in &members {
                            seen[m] = true;
                        }
                        cleaned.push(members);
                    }
                    if cleaned.is_empty() {
                        vec![(0..n).collect()]
                    } else {
                        // Displays not mentioned in any group get their own group.
                        for (i, s) in seen.iter().enumerate() {
                            if !s {
                                cleaned.push(vec![i]);
                            }
                        }
                        cleaned
                    }
                }
                _ => vec![(0..n).collect()],
            };
            if files.len() < group_ids.len() {
                return Err(format!(
                    "该配置方案有 {} 个拼接区域，每个区域需要一张图片，但当前只提供了 {} 张。",
                    group_ids.len(),
                    files.len()
                ));
            }
            // Upstream keeps the crops in layout coordinates when there is
            // only one span group (the image covers the canvas from the
            // layout origin), and translates each group to its own top-left
            // when spanning groups are in use. Replicate both cases.
            let single_group = group_ids.len() == 1;
            for (gi, members) in group_ids.iter().enumerate() {
                let raw_crops: Vec<[f64; 4]> = members.iter().map(|&i| all_crops[i]).collect();
                let crops = if single_group {
                    raw_crops
                } else {
                    translate_group_crops(&raw_crops)
                };
                let canvas = crops_canvas(&crops);
                let projection =
                    perspective.map(|p| perspective::project_group(&crops, members, p));
                if let Some(proj) = &projection
                    && (proj.canvas.0 > 200_000.0 || proj.canvas.1 > 200_000.0)
                {
                    return Err(
                        "当前的透视设置会产生过大的中间图像。请减小旋转角度，或把观看距离调远一些。"
                            .into(),
                    );
                }
                let resolutions = members.iter().map(|&i| ds.displays[i].resolution).collect();
                groups.push(GroupPlan {
                    displays: members.clone(),
                    image_index: gi,
                    canvas,
                    crops,
                    projection,
                    resolutions,
                });
                sources.push(files[gi].clone());
            }
        }
    }

    Ok(RenderPlan {
        kind,
        displays: ds.displays.clone(),
        canvas,
        groups,
        source_files: sources,
        perspective_name,
    })
}

/// Render the plan from decoded source images.
///
/// `scale` < 1.0 renders a smaller preview (geometry stays exact, only output
/// resolution is reduced). `sources[i]` must correspond to `plan.groups[i]`.
pub fn render_plan(
    plan: &RenderPlan,
    sources: &[RgbImage],
    scale: f32,
    quality: Quality,
) -> RgbImage {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale as f64
    } else {
        1.0
    };
    let out_w = ((plan.canvas.0 as f64) * scale).round().max(1.0) as u32;
    let out_h = ((plan.canvas.1 as f64) * scale).round().max(1.0) as u32;

    match plan.kind {
        EffectiveKind::Simple => {
            let Some(src) = sources.first() else {
                return RgbImage::new(out_w, out_h);
            };
            imaging::resize_cover(src, out_w, out_h, quality)
        }
        EffectiveKind::Multi => {
            let mut pieces: Vec<(i32, i32, RgbImage)> = Vec::new();
            for (g, src) in plan.groups.iter().zip(sources.iter()) {
                let disp_i = g.displays[0];
                let d = &plan.displays[disp_i];
                let dw = ((d.resolution.0 as f64) * scale).round().max(1.0) as u32;
                let dh = ((d.resolution.1 as f64) * scale).round().max(1.0) as u32;
                let img = imaging::resize_cover(src, dw, dh, quality);
                pieces.push((
                    (d.digital_offset.0 as f64 * scale).round() as i32,
                    (d.digital_offset.1 as f64 * scale).round() as i32,
                    img,
                ));
            }
            imaging::compose_canvas((out_w, out_h), &pieces)
        }
        EffectiveKind::Advanced => {
            // Render each group in parallel, then compose in order.
            let group_pieces: Vec<Vec<(i32, i32, RgbImage)>> = plan
                .groups
                .par_iter()
                .zip(sources.par_iter())
                .map(|(g, src)| render_advanced_group(plan, g, src, scale, quality))
                .collect();
            let mut pieces: Vec<(i32, i32, RgbImage)> = Vec::new();
            for gp in group_pieces {
                pieces.extend(gp);
            }
            imaging::compose_canvas((out_w, out_h), &pieces)
        }
    }
}

fn render_advanced_group(
    plan: &RenderPlan,
    g: &GroupPlan,
    src: &RgbImage,
    scale: f64,
    quality: Quality,
) -> Vec<(i32, i32, RgbImage)> {
    let mut out = Vec::with_capacity(g.displays.len());
    let iw = src.width() as f64;
    let ih = src.height() as f64;
    if iw < 1.0 || ih < 1.0 {
        return out;
    }

    // Geometry mapping the ppi-normalised group canvas to source pixels:
    // the source is scaled to cover the canvas and centre-cropped.
    let (canvas_to_src, canvas_w, _canvas_h) = if let Some(proj) = &g.projection {
        let (pcw, pch) = proj.canvas;
        let s = (pcw / iw).max(pch / ih);
        let sw = (s * iw).round().max(1.0);
        let sh = (s * ih).round().max(1.0);
        let cl = ((sw - pcw) / 2.0).round_ties_even();
        let ct = ((sh - pch) / 2.0).round_ties_even();
        let kx = iw / sw;
        let ky = ih / sh;
        // poster canvas (x,y) -> source (u,v)
        let m = [[kx, 0.0, kx * cl], [0.0, ky, ky * ct], [0.0, 0.0, 1.0]];
        (m, pcw, pch)
    } else {
        let (gcw, gch) = g.canvas;
        let s = (gcw / iw).max(gch / ih);
        let sw = (s * iw).round().max(1.0);
        let sh = (s * ih).round().max(1.0);
        let cl = ((sw - gcw) / 2.0).round_ties_even();
        let ct = ((sh - gch) / 2.0).round_ties_even();
        let kx = iw / sw;
        let ky = ih / sh;
        let m = [[kx, 0.0, kx * cl], [0.0, ky, ky * ct], [0.0, 0.0, 1.0]];
        (m, gcw, gch)
    };
    let _ = canvas_w;

    for (k, &disp_i) in g.displays.iter().enumerate() {
        let d = &plan.displays[disp_i];
        let dw = ((d.resolution.0 as f64) * scale).round().max(1.0) as u32;
        let dh = ((d.resolution.1 as f64) * scale).round().max(1.0) as u32;
        let crop = g.crops[k];
        let crop_w = (crop[2] - crop[0]).max(1.0);
        let crop_h = (crop[3] - crop[1]).max(1.0);

        let img = if let Some(proj) = &g.projection {
            // Display-local pixel -> group ppi-normalised canvas coordinate
            // (pixel centres at integer positions).
            let sx = crop_w / dw as f64;
            let sy = crop_h / dh as f64;
            let t = [
                [sx, 0.0, crop[0] + 0.5 * sx - 0.5],
                [0.0, sy, crop[1] + 0.5 * sy - 0.5],
                [0.0, 0.0, 1.0],
            ];
            let h_target_to_poster = perspective::coeffs_to_mat3(&proj.coeffs[k]);
            let m = perspective::mat3_mul(
                &canvas_to_src,
                &perspective::mat3_mul(&h_target_to_poster, &t),
            );
            imaging::warp_perspective(src, dw, dh, &m)
        } else {
            // Source-space region covering this display's crop rectangle.
            let u0 = canvas_to_src[0][0] * crop[0] + canvas_to_src[0][2];
            let u1 = canvas_to_src[0][0] * crop[2] + canvas_to_src[0][2];
            let v0 = canvas_to_src[1][1] * crop[1] + canvas_to_src[1][2];
            let v1 = canvas_to_src[1][1] * crop[3] + canvas_to_src[1][2];
            imaging::resize_crop(src, (u0, v0, u1 - u0, v1 - v0), dw, dh, quality)
        };
        out.push((
            (d.digital_offset.0 as f64 * scale).round() as i32,
            (d.digital_offset.1 as f64 * scale).round() as i32,
            img,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Monitor;
    use crate::profile::SpanMode;

    fn monitor(name: &str, x: i32, y: i32, w: u32, h: u32, mmw: f64, mmh: f64) -> Monitor {
        Monitor {
            name: name.into(),
            x,
            y,
            width: w,
            height: h,
            width_mm: mmw,
            height_mm: mmh,
            is_primary: false,
            rotation: 0.0,
            scale_factor: 1.0,
        }
    }

    fn dual_setup() -> DisplaySystem {
        DisplaySystem::new(
            vec![
                monitor("a", 0, 0, 1920, 1080, 509.0, 286.0),
                monitor("b", 1920, 0, 1920, 1080, 509.0, 286.0),
            ],
            Default::default(),
        )
    }

    #[test]
    fn simple_plan_resizes_to_desktop_canvas() {
        let ds = dual_setup();
        let profile = Profile::new("p");
        let plan = build_render_plan(&ds, &profile, &[PathBuf::from("x.png")]).unwrap();
        assert_eq!(plan.kind, EffectiveKind::Simple);
        assert_eq!(plan.canvas, (3840, 1080));
        let src = RgbImage::from_pixel(100, 100, image::Rgb([10, 20, 30]));
        let out = render_plan(&plan, &[src], 1.0, Quality::Fast);
        assert_eq!(out.dimensions(), (3840, 1080));
        assert_eq!(*out.get_pixel(500, 500), image::Rgb([10, 20, 30]));
    }

    #[test]
    fn multi_plan_uses_one_image_per_display() {
        let ds = dual_setup();
        let mut profile = Profile::new("p");
        profile.spanmode = SpanMode::Multi;
        let files = vec![PathBuf::from("a.png"), PathBuf::from("b.png")];
        let plan = build_render_plan(&ds, &profile, &files).unwrap();
        assert_eq!(plan.groups.len(), 2);
        let red = RgbImage::from_pixel(50, 50, image::Rgb([255, 0, 0]));
        let green = RgbImage::from_pixel(50, 50, image::Rgb([0, 255, 0]));
        let out = render_plan(&plan, &[red, green], 1.0, Quality::Fast);
        assert_eq!(out.dimensions(), (3840, 1080));
        assert_eq!(*out.get_pixel(100, 100), image::Rgb([255, 0, 0]));
        assert_eq!(*out.get_pixel(2000, 100), image::Rgb([0, 255, 0]));
        // Not enough images
        assert!(build_render_plan(&ds, &profile, &files[..1]).is_err());
    }

    #[test]
    fn advanced_plan_translates_group_crops() {
        let ds = dual_setup();
        let mut profile = Profile::new("p");
        profile.spanmode = SpanMode::Advanced;
        profile.perspective = "disabled".into();
        let plan = build_render_plan(&ds, &profile, &[PathBuf::from("x.png")]).unwrap();
        assert_eq!(plan.groups.len(), 1);
        let g = &plan.groups[0];
        assert_eq!(g.displays, vec![0, 1]);
        assert_eq!(
            g.crops,
            vec![[0.0, 0.0, 1920.0, 1080.0], [1920.0, 0.0, 3840.0, 1080.0]]
        );
        assert_eq!(g.canvas, (3840.0, 1080.0));
        assert!(g.projection.is_none());

        // Solid colour crops: left half from the left of the image, right
        // half from the right.
        let src = RgbImage::from_fn(800, 400, |x, _| image::Rgb([(x * 255 / 799) as u8, 0, 0]));
        let out = render_plan(&plan, &[src], 1.0, Quality::Fast);
        assert_eq!(out.dimensions(), (3840, 1080));
        let left = out.get_pixel(100, 500);
        let right = out.get_pixel(3700, 500);
        assert!(
            left[0] < 20 && right[0] > 180,
            "left {left:?} right {right:?}"
        );
    }

    #[test]
    fn advanced_plan_with_perspective_runs() {
        let ds = DisplaySystem::new(
            vec![
                monitor("a", 0, 0, 1920, 1080, 509.0, 286.0),
                monitor("b", 1920, 0, 1920, 1080, 509.0, 286.0),
            ],
            {
                let mut st = crate::display_system::LayoutState::default();
                st.use_perspective = true;
                st.default_perspective = Some("desk".into());
                let mut preset = crate::perspective::PerspectivePreset::neutral(2, ds_ppi());
                preset.swivels[1] = crate::perspective::Swivel {
                    axis: crate::perspective::SwivelAxis::Left,
                    angle: 18.0,
                    lateral_offset: 0.0,
                    depth_offset: 0.0,
                };
                st.presets.insert("desk".into(), preset);
                st
            },
        );
        let mut profile = Profile::new("p");
        profile.spanmode = SpanMode::Advanced;
        let plan = build_render_plan(&ds, &profile, &[PathBuf::from("x.png")]).unwrap();
        assert!(plan.groups[0].projection.is_some());
        let src = RgbImage::from_pixel(640, 360, image::Rgb([40, 80, 120]));
        let out = render_plan(&plan, &[src], 0.5, Quality::Fast);
        assert!(out.width() > 1900 && out.height() > 500);
        // Centre of left display is still painted (not left black).
        let px = out.get_pixel(400, out.height() / 2);
        assert!(px[2] > 60, "expected painted pixel, got {px:?}");
    }

    fn ds_ppi() -> f64 {
        1920.0 / 509.0 * 25.4
    }
}
