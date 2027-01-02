//! Reusable custom widgets and painting helpers.

use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2, vec2,
};

use super::theme::{Palette, mix};
use crate::display_system::DisplaySystem;

pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(14)
        .inner_margin(egui::Margin::same(16))
}

/// 与 `card_frame` 相同，但强制卡片占满可用宽度（避免内容较少的卡片缩成一团）。
pub fn full_card<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_frame(p)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn soft_frame(p: &Palette) -> egui::Frame {
    egui::Frame::NONE
        .fill(p.card_soft)
        .stroke(Stroke::NONE)
        .corner_radius(10)
        .inner_margin(egui::Margin::same(10))
}

pub fn card_title(ui: &mut Ui, title: &str, subtitle: Option<&str>, p: &Palette) {
    ui.label(egui::RichText::new(title).size(16.0).strong().color(p.text));
    if let Some(sub) = subtitle {
        ui.add_space(1.0);
        ui.label(egui::RichText::new(sub).size(12.5).color(p.muted));
    }
    ui.add_space(8.0);
}

pub fn primary_button(ui: &mut Ui, text: &str, p: &Palette) -> Response {
    let btn = egui::Button::new(
        egui::RichText::new(text)
            .size(14.0)
            .strong()
            .color(p.on_accent),
    )
    .fill(p.accent)
    .stroke(Stroke::NONE)
    .corner_radius(9)
    .min_size(vec2(0.0, 34.0));
    ui.add(btn)
}

pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(text)
            .min_size(vec2(0.0, 32.0))
            .corner_radius(9),
    )
}

pub fn danger_button(ui: &mut Ui, text: &str, p: &Palette) -> Response {
    let btn = egui::Button::new(egui::RichText::new(text).color(p.on_accent))
        .fill(p.danger)
        .stroke(Stroke::NONE)
        .corner_radius(9)
        .min_size(vec2(0.0, 32.0));
    ui.add(btn)
}

pub fn icon_button(ui: &mut Ui, glyph: &str, tooltip: &str) -> Response {
    let resp = ui.add(
        egui::Button::new(egui::RichText::new(glyph).size(14.0))
            .frame(false)
            .min_size(vec2(26.0, 26.0)),
    );
    if resp.hovered() {
        resp.clone().on_hover_text(tooltip)
    } else {
        resp
    }
}

/// A segmented control (radio group rendered as joined pill buttons).
/// Returns the newly selected index when the user picks a different one.
pub fn segmented(ui: &mut Ui, options: &[&str], selected: usize, p: &Palette) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, label) in options.iter().enumerate() {
            let is_sel = i == selected;
            let btn = egui::Button::new(egui::RichText::new(*label).size(13.5).color(if is_sel {
                p.on_accent
            } else {
                p.text
            }))
            .fill(if is_sel { p.accent } else { p.card_soft })
            .stroke(if is_sel {
                Stroke::NONE
            } else {
                Stroke::new(1.0, p.card_border)
            })
            .corner_radius(8)
            .min_size(vec2(0.0, 30.0));
            if ui.add(btn).clicked() && !is_sel {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// Custom on/off switch.
pub fn toggle_switch(ui: &mut Ui, value: &mut bool, p: &Palette) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let painter = ui.painter();
    let track = if *value {
        p.accent
    } else if p.dark {
        Color32::from_rgb(0x38, 0x44, 0x56)
    } else {
        Color32::from_rgb(0xCB, 0xD5, 0xE1)
    };
    painter.rect_filled(rect, 11, track);
    let r = 8.0;
    let cx = if *value {
        rect.right() - r - 3.0
    } else {
        rect.left() + r + 3.0
    };
    painter.circle_filled(Pos2::new(cx, rect.center().y), r, Color32::WHITE);
    resp
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Wallpaper,
    Monitors,
    Perspective,
    Settings,
    Help,
}

/// Draw a small vector icon centred at `center` within a `size` box.
pub fn draw_icon(painter: &egui::Painter, center: Pos2, size: f32, kind: IconKind, color: Color32) {
    let s = size;
    let stroke = Stroke::new(1.7, color);
    match kind {
        IconKind::Wallpaper => {
            let r = Rect::from_center_size(center, vec2(s * 0.86, s * 0.72));
            painter.rect_stroke(r, 3, stroke, StrokeKind::Inside);
            painter.circle_filled(
                Pos2::new(center.x - s * 0.18, center.y - s * 0.14),
                s * 0.07,
                color,
            );
            let p1 = Pos2::new(center.x - s * 0.32, center.y + s * 0.22);
            let p2 = Pos2::new(center.x - s * 0.06, center.y - s * 0.04);
            let p3 = Pos2::new(center.x + s * 0.10, center.y + s * 0.12);
            let p4 = Pos2::new(center.x + s * 0.20, center.y + s * 0.03);
            let p5 = Pos2::new(center.x + s * 0.34, center.y + s * 0.22);
            painter.add(egui::Shape::line(vec![p1, p2, p3, p4, p5], stroke));
        }
        IconKind::Monitors => {
            let big = Rect::from_min_size(
                center + vec2(-s * 0.46, -s * 0.42),
                vec2(s * 0.62, s * 0.42),
            );
            painter.rect_stroke(big, 2, stroke, StrokeKind::Inside);
            let small = Rect::from_min_size(
                center + vec2(-s * 0.10, -s * 0.06),
                vec2(s * 0.56, s * 0.40),
            );
            painter.rect_filled(small, 2, Color32::TRANSPARENT);
            painter.rect_stroke(small, 2, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    big.center_bottom() + vec2(0.0, s * 0.12),
                    big.center_bottom() + vec2(0.0, s * 0.02),
                ],
                stroke,
            );
        }
        IconKind::Perspective => {
            let pts = vec![
                Pos2::new(center.x - s * 0.22, center.y - s * 0.38),
                Pos2::new(center.x + s * 0.22, center.y - s * 0.38),
                Pos2::new(center.x + s * 0.42, center.y + s * 0.38),
                Pos2::new(center.x - s * 0.42, center.y + s * 0.38),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - s * 0.38),
                    Pos2::new(center.x, center.y + s * 0.38),
                ],
                Stroke::new(1.0, color.gamma_multiply(0.6)),
            );
        }
        IconKind::Settings => {
            for (i, y) in [-0.26f32, 0.0, 0.26].iter().enumerate() {
                let yy = center.y + y * s;
                painter.line_segment(
                    [
                        Pos2::new(center.x - s * 0.40, yy),
                        Pos2::new(center.x + s * 0.40, yy),
                    ],
                    stroke,
                );
                let kx = match i {
                    0 => -0.12,
                    1 => 0.14,
                    _ => -0.02,
                };
                painter.circle_filled(Pos2::new(center.x + kx * s, yy), s * 0.11, color);
            }
        }
        IconKind::Help => {
            painter.circle_stroke(center, s * 0.40, stroke);
            painter.text(
                center + vec2(0.0, -0.5),
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(s * 0.62),
                color,
            );
        }
    }
}

/// Sidebar navigation entry.
pub fn nav_item(ui: &mut Ui, icon: IconKind, label: &str, active: bool, p: &Palette) -> Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect.shrink2(vec2(2.0, 1.0)), 10, p.accent_soft);
    } else if hovered {
        painter.rect_filled(rect.shrink2(vec2(2.0, 1.0)), 10, p.card_soft);
    }
    let fg = if active {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.muted
    };
    let icon_center = Pos2::new(rect.left() + 24.0, rect.center().y);
    draw_icon(painter, icon_center, 19.0, icon, fg);
    painter.text(
        Pos2::new(rect.left() + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        if active { p.text } else { fg },
    );
    if active {
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 1.0, rect.center().y - 9.0),
            vec2(3.0, 18.0),
        );
        painter.rect_filled(bar, 2, p.accent);
    }
    if hovered {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Procedurally generated application icon (RGBA, `size` x `size`).
pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    let inside_round_rect = |x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| -> bool {
        let cx = x.clamp(x0 + r, x1 - r);
        let cy = y.clamp(y0 + r, y1 - r);
        let dx = x - cx;
        let dy = y - cy;
        dx * dx + dy * dy <= r * r
            || (x >= x0
                && x <= x1
                && y >= y0
                && y <= y1
                && (x - x0 >= r || x1 - x >= r || y - y0 >= r || y1 - y >= r))
    };
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let (nx, ny) = (fx / s, fy / s);
            // Background gradient (blue -> violet, diagonal).
            let t = (nx * 0.45 + ny * 0.55).clamp(0.0, 1.0);
            let mut col = [
                91.0 + (124.0 - 91.0) * t,
                141.0 + (92.0 - 141.0) * t,
                239.0 + (230.0 - 239.0) * t,
                255.0,
            ];
            let bg_mask = inside_round_rect(nx, ny, 0.02, 0.02, 0.98, 0.98, 0.22);
            if !bg_mask {
                col = [0.0, 0.0, 0.0, 0.0];
            } else {
                // Big monitor.
                if inside_round_rect(nx, ny, 0.17, 0.24, 0.67, 0.60, 0.045) {
                    col = [255.0, 255.0, 255.0, 255.0];
                }
                if inside_round_rect(nx, ny, 0.205, 0.275, 0.635, 0.565, 0.025) {
                    col = [24.0, 34.0, 64.0, 255.0];
                }
                // Small monitor in front.
                if inside_round_rect(nx, ny, 0.48, 0.43, 0.86, 0.74, 0.045) {
                    col = [255.0, 255.0, 255.0, 255.0];
                }
                if inside_round_rect(nx, ny, 0.51, 0.46, 0.83, 0.71, 0.02) {
                    col = [43.0, 99.0, 214.0, 255.0];
                }
                // Stand of the big monitor.
                if inside_round_rect(nx, ny, 0.38, 0.60, 0.46, 0.67, 0.01) {
                    col = [255.0, 255.0, 255.0, 255.0];
                }
                if inside_round_rect(nx, ny, 0.31, 0.66, 0.53, 0.70, 0.015) {
                    col = [255.0, 255.0, 255.0, 255.0];
                }
            }
            let idx = ((y * size + x) * 4) as usize;
            out[idx] = col[0] as u8;
            out[idx + 1] = col[1] as u8;
            out[idx + 2] = col[2] as u8;
            out[idx + 3] = col[3] as u8;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Monitor layout canvas (draggable)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct DragInfo {
    pub display: usize,
    pub start_offsets: Vec<(f64, f64)>,
    pub accum: Vec2,
}

#[derive(Default)]
pub struct LayoutDragState {
    pub drag: Option<DragInfo>,
    pub hover: Option<usize>,
}

pub struct CanvasOutcome {
    pub changed: bool,
    pub drag_ended: bool,
}

const DISPLAY_HUES: [Color32; 6] = [
    Color32::from_rgb(91, 141, 239),
    Color32::from_rgb(61, 190, 160),
    Color32::from_rgb(166, 122, 235),
    Color32::from_rgb(240, 170, 70),
    Color32::from_rgb(235, 110, 140),
    Color32::from_rgb(90, 180, 235),
];

/// Interactive visualisation of the PPI-normalised monitor layout. Dragging a
/// display updates `ds.state.offsets` (manual layout) live.
pub fn layout_canvas(
    ui: &mut Ui,
    ds: &mut DisplaySystem,
    p: Palette,
    height: f32,
    state: &mut LayoutDragState,
    interactive: bool,
) -> CanvasOutcome {
    let avail_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(avail_w, height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 12, p.preview_bg);
    painter.rect_stroke(
        rect,
        12,
        Stroke::new(1.0, p.card_border),
        StrokeKind::Inside,
    );

    let n = ds.displays.len();
    if n == 0 {
        return CanvasOutcome {
            changed: false,
            drag_ended: false,
        };
    }
    let pad = 18.0f32;

    // Bounding box of the layout including bezel cells.
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for d in &ds.displays {
        let x0 = d.ppi_norm_offset.0;
        let y0 = d.ppi_norm_offset.1;
        let x1 = x0 + d.ppi_norm_resolution.0 + d.ppi_norm_bezels.0;
        let y1 = y0 + d.ppi_norm_resolution.1 + d.ppi_norm_bezels.1;
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
    }
    let ext_w = (max_x - min_x).max(1.0) as f32;
    let ext_h = (max_y - min_y).max(1.0) as f32;
    let scale = ((avail_w - 2.0 * pad) / ext_w)
        .min((height - 2.0 * pad) / ext_h)
        .max(0.0001);
    let content_w = ext_w * scale;
    let content_h = ext_h * scale;
    let origin = Pos2::new(
        rect.left() + (rect.width() - content_w) / 2.0,
        rect.top() + (rect.height() - content_h) / 2.0,
    );
    let to_screen = |x: f64, y: f64| -> Pos2 {
        Pos2::new(
            origin.x + (x - min_x) as f32 * scale,
            origin.y + (y - min_y) as f32 * scale,
        )
    };
    let display_rect = |ds: &DisplaySystem, i: usize| -> Rect {
        let d = &ds.displays[i];
        let a = to_screen(d.ppi_norm_offset.0, d.ppi_norm_offset.1);
        let b = to_screen(
            d.ppi_norm_offset.0 + d.ppi_norm_resolution.0,
            d.ppi_norm_offset.1 + d.ppi_norm_resolution.1,
        );
        Rect::from_min_max(a, b)
    };
    let hit_test = |ds: &DisplaySystem, pos: Pos2| -> Option<usize> {
        (0..n).rev().find(|&i| display_rect(ds, i).contains(pos))
    };

    // Interaction.
    let mut outcome = CanvasOutcome {
        changed: false,
        drag_ended: false,
    };
    if interactive {
        if resp.drag_started() {
            let pos = resp.interact_pointer_pos();
            if let Some(pos) = pos
                && let Some(i) = hit_test(ds, pos)
            {
                let start_offsets: Vec<(f64, f64)> =
                    ds.displays.iter().map(|d| d.ppi_norm_offset).collect();
                state.drag = Some(DragInfo {
                    display: i,
                    start_offsets,
                    accum: Vec2::ZERO,
                });
            }
        }
        let mut end_drag = false;
        if let Some(info) = &mut state.drag {
            if resp.dragged() {
                info.accum += resp.drag_delta();
                if info.accum.length() > 0.0 {
                    let start = info.start_offsets[info.display];
                    let mut nx = start.0 + (info.accum.x / scale) as f64;
                    let mut ny = start.1 + (info.accum.y / scale) as f64;
                    // Edge/centre snapping against the other displays, then a
                    // coarse 4 px grid.
                    let di = &ds.displays[info.display];
                    let (wi, hi) = (di.ppi_norm_resolution.0, di.ppi_norm_resolution.1);
                    let threshold = (14.0 / scale) as f64;
                    let mut best_dx = f64::INFINITY;
                    let mut best_dy = f64::INFINITY;
                    let mut snap_x = None;
                    let mut snap_y = None;
                    for j in 0..n {
                        if j == info.display {
                            continue;
                        }
                        let dj = &ds.displays[j];
                        let (xj, yj) = dj.ppi_norm_offset;
                        let (wj, hj) = (dj.ppi_norm_resolution.0, dj.ppi_norm_resolution.1);
                        let (bwj, bhj) = (dj.ppi_norm_bezels.0, dj.ppi_norm_bezels.1);
                        let cand_x = [
                            xj,
                            xj + wj - wi,
                            xj + wj / 2.0 - wi / 2.0,
                            xj + wj - wi / 2.0,
                            xj - wi,
                            xj + wj + bwj,
                        ];
                        for c in cand_x {
                            let dist = (c - nx).abs();
                            if dist < threshold && dist < best_dx {
                                best_dx = dist;
                                snap_x = Some(c);
                            }
                        }
                        let cand_y = [
                            yj,
                            yj + hj - hi,
                            yj + hj / 2.0 - hi / 2.0,
                            yj + hj - hi / 2.0,
                            yj - hi,
                            yj + hj + bhj,
                        ];
                        for c in cand_y {
                            let dist = (c - ny).abs();
                            if dist < threshold && dist < best_dy {
                                best_dy = dist;
                                snap_y = Some(c);
                            }
                        }
                    }
                    if let Some(c) = snap_x {
                        nx = c;
                    } else {
                        nx = (nx / 4.0).round() * 4.0;
                    }
                    if let Some(c) = snap_y {
                        ny = c;
                    } else {
                        ny = (ny / 4.0).round() * 4.0;
                    }
                    let mut new_offsets = info.start_offsets.clone();
                    new_offsets[info.display] = (nx, ny);
                    let before: Vec<(f64, f64)> =
                        ds.displays.iter().map(|d| d.ppi_norm_offset).collect();
                    ds.set_offsets(new_offsets);
                    if ds
                        .displays
                        .iter()
                        .map(|d| d.ppi_norm_offset)
                        .collect::<Vec<_>>()
                        != before
                    {
                        outcome.changed = true;
                    }
                }
            }
            if resp.drag_stopped() {
                end_drag = true;
            }
        }
        if end_drag {
            state.drag = None;
            outcome.drag_ended = true;
        }
        let hovering = resp.hover_pos().and_then(|pos| hit_test(ds, pos));
        state.hover = hovering;
        if state.drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if hovering.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }

    // Paint displays.
    for i in 0..n {
        let d = &ds.displays[i];
        let r = display_rect(ds, i);
        let hue = DISPLAY_HUES[i % DISPLAY_HUES.len()];
        let (fill, stroke_c) = if p.dark {
            (mix(p.preview_bg, hue, 0.42), mix(hue, Color32::WHITE, 0.25))
        } else {
            (mix(p.bg, hue, 0.20), hue)
        };
        let active =
            state.drag.as_ref().map(|d| d.display == i).unwrap_or(false) || state.hover == Some(i);
        let stroke = if active {
            Stroke::new(2.5, mix(hue, Color32::WHITE, 0.35))
        } else {
            Stroke::new(1.5, stroke_c)
        };
        painter.rect_filled(r, 4, fill);
        painter.rect_stroke(r, 4, stroke, StrokeKind::Inside);

        // Bezel visualization (right / bottom cells).
        let bw = (d.ppi_norm_bezels.0 as f32 * scale).max(0.0);
        let bh = (d.ppi_norm_bezels.1 as f32 * scale).max(0.0);
        if bw > 0.5 {
            let br = Rect::from_min_max(
                Pos2::new(r.right(), r.top()),
                Pos2::new(r.right() + bw, r.bottom()),
            );
            painter.rect_filled(br, 1, mix(p.preview_bg, hue, 0.18));
        }
        if bh > 0.5 {
            let br = Rect::from_min_max(
                Pos2::new(r.left(), r.bottom()),
                Pos2::new(r.right(), r.bottom() + bh),
            );
            painter.rect_filled(br, 1, mix(p.preview_bg, hue, 0.18));
        }

        // Labels.
        let label_color = if p.dark {
            Color32::from_rgb(0xF2, 0xF6, 0xFC)
        } else {
            Color32::from_rgb(0x10, 0x1A, 0x2C)
        };
        if r.width() > 54.0 && r.height() > 40.0 {
            painter.text(
                r.center() - vec2(0.0, 8.0),
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                FontId::proportional((r.height() * 0.30).clamp(16.0, 30.0)),
                label_color,
            );
            if r.height() > 62.0 {
                painter.text(
                    r.center() + vec2(0.0, 14.0),
                    Align2::CENTER_CENTER,
                    format!("{}×{}", d.resolution.0, d.resolution.1),
                    FontId::proportional(11.0),
                    label_color.gamma_multiply(0.85),
                );
            }
        } else {
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                FontId::proportional(13.0),
                label_color,
            );
        }
    }

    // Hint text.
    if interactive && state.drag.is_none() {
        painter.text(
            Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0),
            Align2::RIGHT_BOTTOM,
            "拖动显示器可微调物理布局",
            FontId::proportional(11.0),
            p.faint,
        );
    }
    outcome
}

/// Draw a dashed-border placeholder (used when there is no preview yet).
pub fn placeholder_box(ui: &mut Ui, height: f32, title: &str, subtitle: &str, p: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 12, p.card_soft);
    painter.rect_stroke(
        rect,
        12,
        Stroke::new(1.0, p.card_border),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center() - vec2(0.0, 9.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(15.0),
        p.muted,
    );
    painter.text(
        rect.center() + vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        subtitle,
        FontId::proportional(12.5),
        p.faint,
    );
}

/// Format a profile-independent "friendly" file name for display.
pub fn short_path(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| path.display().to_string());
    name
}

/// Truncate a string to at most `max` characters, appending an ellipsis.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

/// A pill-shaped badge.
pub fn badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(11.5), fg);
    let size = vec2(galley.size().x + 14.0, galley.size().y + 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, fg);
}
