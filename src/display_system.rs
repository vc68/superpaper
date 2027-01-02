//! Per-layout display geometry: PPI normalisation, bezel corrections,
//! automatic column layout, manual offsets and persistence of user edits.
//!
//! This mirrors `Display` / `DisplaySystem` in the Python implementation,
//! simplified to a pure data model that can be cheaply recomputed whenever
//! the user changes something in the GUI.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::monitor::{Monitor, layout_signature};
use crate::perspective::PerspectivePreset;

/// Physical size assumed when the monitor does not report its dimensions:
/// a 23" 16:9 display in millimetres (matches the Python fallback).
const FALLBACK_PHYS_MM: (f64, f64) = (509.0, 286.0);

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub name: String,
    pub resolution: (u32, u32),
    pub digital_offset: (i32, i32),
    /// Physical size in mm, width/height oriented like the resolution.
    pub phys_size_mm: (f64, f64),
    pub detected_phys_size_mm: (f64, f64),
    pub phys_size_failed: bool,
    /// Pixels per inch.
    pub ppi: f64,
    /// Resolution normalised so the densest display has its native pixels.
    pub ppi_norm_resolution: (f64, f64),
    /// Position in the ppi-normalised layout canvas (includes bezels and
    /// manual layout edits).
    pub ppi_norm_offset: (f64, f64),
    /// Bezel thickness (horizontal, vertical) in ppi-normalised pixels.
    pub ppi_norm_bezels: (f64, f64),
}

impl Display {
    fn new(monitor: &Monitor) -> Self {
        let res = monitor.resolution();
        let detected = phys_size_oriented(monitor.width_mm, monitor.height_mm, res);
        let (phys, failed) = match detected {
            Some(mm) => (mm, false),
            None => (
                phys_size_oriented(FALLBACK_PHYS_MM.0, FALLBACK_PHYS_MM.1, res).unwrap(),
                true,
            ),
        };
        let ppi = compute_ppi(res, phys);
        Self {
            name: monitor.name.clone(),
            resolution: res,
            digital_offset: monitor.offset(),
            phys_size_mm: phys,
            detected_phys_size_mm: phys,
            phys_size_failed: failed,
            ppi,
            ppi_norm_resolution: (res.0 as f64, res.1 as f64),
            ppi_norm_offset: (0.0, 0.0),
            ppi_norm_bezels: (0.0, 0.0),
        }
    }

    /// Diagonal size as (millimetres, inches rounded to 0.1).
    pub fn diagonal_size(&self) -> (f64, f64) {
        let diag_mm = (self.phys_size_mm.0.powi(2) + self.phys_size_mm.1.powi(2)).sqrt();
        (diag_mm.round(), (diag_mm / 25.4 * 10.0).round() / 10.0)
    }

    /// Override the physical size with a user supplied diagonal in inches.
    pub fn set_diagonal_inches(&mut self, inches: f64) {
        let (w, h) = self.resolution;
        if inches <= 0.0 || w == 0 {
            return;
        }
        let ratio = h as f64 / w as f64;
        let phys_width_inch = inches / (1.0 + ratio * ratio).sqrt();
        let phys_height_inch = ratio * phys_width_inch;
        self.phys_size_mm = (phys_width_inch * 25.4, phys_height_inch * 25.4);
        self.ppi = w as f64 / phys_width_inch;
    }

    /// Offset rectangle and normalized resolution as a crop tuple
    /// `[left, top, right, bottom]` in the ppi-normalised layout canvas.
    pub fn crop_with_offset(&self, manual: (i64, i64)) -> [f64; 4] {
        let left = (self.ppi_norm_offset.0 + manual.0 as f64).round();
        let top = (self.ppi_norm_offset.1 + manual.1 as f64).round();
        let right = left + self.ppi_norm_resolution.0.round();
        let bottom = top + self.ppi_norm_resolution.1.round();
        [left, top, right, bottom]
    }
}

fn phys_size_oriented(width_mm: f64, height_mm: f64, res: (u32, u32)) -> Option<(f64, f64)> {
    if width_mm > 0.0 && height_mm > 0.0 {
        let landscape = res.0 >= res.1;
        let lo = width_mm.min(height_mm);
        let hi = width_mm.max(height_mm);
        Some(if landscape { (hi, lo) } else { (lo, hi) })
    } else {
        None
    }
}

fn compute_ppi(res: (u32, u32), phys_mm: (f64, f64)) -> f64 {
    if phys_mm.0 > 0.0 && phys_mm.1 > 0.0 && res.0 > 0 {
        (res.0 as f64 / phys_mm.0) * 25.4
    } else {
        0.0
    }
}

/// Per-layout customisations persisted between sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutState {
    /// Manual layout offsets in ppi-normalised px. `None` means automatic
    /// column layout.
    pub offsets: Option<Vec<(f64, f64)>>,
    /// Bezel thickness (horizontal, vertical) per display in millimetres.
    pub bezels_mm: Vec<(f64, f64)>,
    /// User supplied diagonal sizes in inches, `None` for automatic.
    pub diagonals_inches: Option<Vec<f64>>,
    /// Master switch for perspective corrections.
    pub use_perspective: bool,
    /// Preset used when a profile asks for the `default` perspective.
    pub default_perspective: Option<String>,
    /// Named perspective presets.
    pub presets: BTreeMap<String, PerspectivePreset>,
}

impl LayoutState {
    pub fn ensure_sizes(&mut self, n: usize) {
        if self.bezels_mm.len() < n {
            self.bezels_mm.resize(n, (0.0, 0.0));
        }
        self.bezels_mm.truncate(n);
        if let Some(diags) = &mut self.diagonals_inches {
            if diags.len() < n {
                diags.resize(n, 0.0);
            }
            diags.truncate(n);
            if diags.iter().any(|d| !(*d > 0.0) || !d.is_finite()) {
                self.diagonals_inches = None;
            }
        }
        if let Some(offs) = &self.offsets
            && (offs.len() != n || offs.iter().any(|o| !o.0.is_finite() || !o.1.is_finite()))
        {
            self.offsets = None;
        }
        if let Some(def) = &self.default_perspective
            && !self.presets.contains_key(def)
        {
            self.default_perspective = None;
        }
    }
}

/// Resolved display geometry for the current monitor layout.
#[derive(Clone, Debug)]
pub struct DisplaySystem {
    pub monitors: Vec<Monitor>,
    pub state: LayoutState,
    pub displays: Vec<Display>,
}

impl DisplaySystem {
    pub fn new(monitors: Vec<Monitor>, mut state: LayoutState) -> Self {
        let n = monitors.len();
        state.ensure_sizes(n);
        let mut ds = Self {
            monitors,
            state,
            displays: Vec::new(),
        };
        ds.rebuild();
        ds
    }

    pub fn signature(&self) -> String {
        layout_signature(&self.monitors)
    }

    pub fn num_displays(&self) -> usize {
        self.displays.len()
    }

    /// Recompute all derived display values from monitors + layout state.
    pub fn rebuild(&mut self) {
        let n = self.monitors.len();
        self.state.ensure_sizes(n);
        let mut displays: Vec<Display> = self.monitors.iter().map(Display::new).collect();

        // User supplied diagonal overrides.
        if let Some(diags) = &self.state.diagonals_inches {
            for (dsp, inches) in displays.iter_mut().zip(diags.iter()) {
                if *inches > 0.0 {
                    dsp.set_diagonal_inches(*inches);
                }
            }
        }

        let max_ppi = displays.iter().map(|d| d.ppi).fold(0.0f64, f64::max);
        let px_per_mm = max_ppi / 25.4;
        for (i, dsp) in displays.iter_mut().enumerate() {
            let rel = if max_ppi > 0.0 {
                dsp.ppi / max_ppi
            } else {
                1.0
            };
            dsp.ppi_norm_resolution = (
                (dsp.resolution.0 as f64 / rel).round(),
                (dsp.resolution.1 as f64 / rel).round(),
            );
            let bez = self.state.bezels_mm.get(i).copied().unwrap_or((0.0, 0.0));
            dsp.ppi_norm_bezels = (bez.0.max(0.0) * px_per_mm, bez.1.max(0.0) * px_per_mm);
        }
        self.displays = displays;
        self.apply_layout();
    }

    /// Apply manual offsets or compute the default column layout.
    fn apply_layout(&mut self) {
        let offsets = match &self.state.offsets {
            Some(offs) if offs.len() == self.displays.len() => offs.clone(),
            _ => self.auto_layout_offsets(),
        };
        for (dsp, off) in self.displays.iter_mut().zip(offsets.iter()) {
            dsp.ppi_norm_offset = *off;
        }
    }

    /// Reset manual layout and return to the automatic column arrangement.
    pub fn reset_layout(&mut self) {
        self.state.offsets = None;
        self.apply_layout();
    }

    pub fn set_offsets(&mut self, offsets: Vec<(f64, f64)>) {
        if offsets.len() == self.displays.len() {
            self.state.offsets = Some(offsets);
            self.apply_layout();
        }
    }

    pub fn max_ppi(&self) -> f64 {
        self.displays.iter().map(|d| d.ppi).fold(0.0f64, f64::max)
    }

    /// Pixels per millimetre for the densest display (used by the GUI to
    /// convert between mm and ppi-normalised px).
    pub fn px_per_mm(&self) -> f64 {
        let m = self.max_ppi() / 25.4;
        if m > 0.0 { m } else { 1.0 }
    }

    /// Automatic physical layout: displays are grouped into columns based on
    /// their horizontal overlap in the digital layout, stacked top-to-bottom
    /// within a column and columns are placed left-to-right, vertically
    /// centred, using ppi-normalised sizes plus bezel gaps.
    pub fn auto_layout_offsets(&self) -> Vec<(f64, f64)> {
        let n = self.displays.len();
        if n == 0 {
            return vec![];
        }
        // Build columns.
        let mut columns: Vec<Vec<usize>> = Vec::new();
        for i in 0..n {
            match columns.last_mut() {
                None => columns.push(vec![i]),
                Some(col) => {
                    let last = *col.last().unwrap();
                    if fits_in_column(&self.displays[i], &self.displays[last]) {
                        col.push(i);
                    } else {
                        columns.push(vec![i]);
                    }
                }
            }
        }
        // Sort members of each column by digital y.
        for col in &mut columns {
            col.sort_by_key(|&i| (self.displays[i].digital_offset.1, i));
        }

        let col_size = |col: &Vec<usize>| -> (f64, f64) {
            let w = col
                .iter()
                .map(|&i| {
                    let d = &self.displays[i];
                    d.ppi_norm_resolution.0 + d.ppi_norm_bezels.0
                })
                .fold(0.0f64, f64::max);
            let h = col
                .iter()
                .map(|&i| {
                    let d = &self.displays[i];
                    d.ppi_norm_resolution.1 + d.ppi_norm_bezels.1
                })
                .sum::<f64>();
            (w, h)
        };
        let col_sizes: Vec<(f64, f64)> = columns.iter().map(col_size).collect();
        let max_col_h = col_sizes.iter().map(|s| s.1).fold(0.0f64, f64::max);

        let mut offsets = vec![(0.0f64, 0.0f64); n];
        let mut current_left = 0.0f64;
        for (col, size) in columns.iter().zip(col_sizes.iter()) {
            let col_x = current_left;
            let col_y = ((max_col_h - size.1) / 2.0).round_ties_even();
            let max_dsp_w = col
                .iter()
                .map(|&i| {
                    let d = &self.displays[i];
                    d.ppi_norm_resolution.0 + d.ppi_norm_bezels.0
                })
                .fold(0.0f64, f64::max);
            let mut current_top = 0.0f64;
            for &i in col {
                let d = &self.displays[i];
                let dsp_w = d.ppi_norm_resolution.0 + d.ppi_norm_bezels.0;
                let x = col_x + ((max_dsp_w - dsp_w) / 2.0).round_ties_even();
                offsets[i] = (x, col_y + current_top);
                current_top += d.ppi_norm_resolution.1 + d.ppi_norm_bezels.1;
            }
            current_left += size.0;
        }
        offsets
    }

    /// Crop rectangles in the ppi-normalised canvas for each display,
    /// including manual pixel offsets.
    pub fn crops(&self, manual_offsets: &[(i64, i64)]) -> Vec<[f64; 4]> {
        self.displays
            .iter()
            .enumerate()
            .map(|(i, d)| d.crop_with_offset(manual_offsets.get(i).copied().unwrap_or((0, 0))))
            .collect()
    }

    /// Canvas size in ppi-normalised pixels covering the layout.
    pub fn layout_canvas(&self) -> (f64, f64) {
        let mut w = 0.0f64;
        let mut h = 0.0f64;
        for d in &self.displays {
            w = w.max(d.ppi_norm_offset.0 + d.ppi_norm_resolution.0 + d.ppi_norm_bezels.0);
            h = h.max(d.ppi_norm_offset.1 + d.ppi_norm_resolution.1 + d.ppi_norm_bezels.1);
        }
        (w, h)
    }

    /// Desktop canvas derived from real resolutions and digital offsets.
    pub fn desktop_canvas(&self) -> (u32, u32) {
        desktop_canvas(&self.displays)
    }

    /// Bezel thickness per display in millimetres.
    pub fn bezels_mm(&self) -> Vec<(f64, f64)> {
        let px_per_mm = self.px_per_mm();
        self.displays
            .iter()
            .map(|d| {
                (
                    (d.ppi_norm_bezels.0 / px_per_mm * 100.0).round() / 100.0,
                    (d.ppi_norm_bezels.1 / px_per_mm * 100.0).round() / 100.0,
                )
            })
            .collect()
    }

    /// Resolve which perspective preset a profile selects.
    pub fn perspective_for(&self, profile_perspective: &str) -> Option<&PerspectivePreset> {
        if !self.state.use_perspective || profile_perspective == "disabled" {
            return None;
        }
        let name = if profile_perspective == "default" || profile_perspective.is_empty() {
            self.state.default_perspective.as_deref()?
        } else {
            profile_perspective
        };
        self.state.presets.get(name)
    }
}

fn fits_in_column(disp: &Display, col_last: &Display) -> bool {
    let center = disp.digital_offset.0 as f64 + disp.resolution.0 as f64 / 2.0;
    let left = col_last.digital_offset.0 as f64;
    let right = left + col_last.resolution.0 as f64;
    center > left && center < right
}

/// Bounding canvas of the desktop: max(right), max(bottom).
pub fn desktop_canvas(displays: &[Display]) -> (u32, u32) {
    let mut w = 0u32;
    let mut h = 0u32;
    for d in displays {
        w = w.max((d.digital_offset.0.max(0) as u32).saturating_add(d.resolution.0));
        h = h.max((d.digital_offset.1.max(0) as u32).saturating_add(d.resolution.1));
    }
    (w.max(1), h.max(1))
}

// ---------------------------------------------------------------------------
// Persistence
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LayoutsFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub layouts: BTreeMap<String, LayoutState>,
}

fn default_version() -> u32 {
    1
}

impl LayoutsFile {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self {
                version: 1,
                layouts: BTreeMap::new(),
            },
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into());
        std::fs::write(path, text)
    }

    pub fn get(&self, signature: &str) -> LayoutState {
        self.layouts.get(signature).cloned().unwrap_or_default()
    }

    pub fn set(&mut self, signature: String, state: LayoutState) {
        self.layouts.insert(signature, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Monitor;

    fn mon(name: &str, x: i32, y: i32, w: u32, h: u32, mmw: f64, mmh: f64) -> Monitor {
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

    #[test]
    fn ppi_and_normalised_resolution() {
        // 27" 4K (597x336mm) + 25" 1440p (553x311mm)
        let monitors = vec![
            mon("a", 0, 0, 3840, 2160, 597.0, 336.0),
            mon("b", 3840, 0, 2560, 1440, 553.0, 311.0),
        ];
        let ds = DisplaySystem::new(monitors, LayoutState::default());
        assert!((ds.displays[0].ppi - 3840.0 / 597.0 * 25.4).abs() < 0.01);
        assert!(!ds.displays[0].phys_size_failed);
        // Display b has lower ppi, so its normalised resolution is larger.
        assert!(ds.displays[1].ppi_norm_resolution.0 > 2560.0);
        // Normalised resolution of the densest display is unchanged.
        assert_eq!(ds.displays[0].ppi_norm_resolution, (3840.0, 2160.0));
        assert_eq!(ds.layout_canvas().1, ds.displays[0].ppi_norm_resolution.1);
    }

    #[test]
    fn fallback_phys_size_for_unknown_monitors() {
        let ds = DisplaySystem::new(
            vec![mon("rdp", 0, 0, 1920, 1080, 0.0, 0.0)],
            LayoutState::default(),
        );
        assert!(ds.displays[0].phys_size_failed);
        assert_eq!(ds.displays[0].phys_size_mm, (509.0, 286.0));
        assert!((ds.displays[0].diagonal_size().1 - 23.0).abs() < 0.1);
    }

    #[test]
    fn diagonal_override_updates_ppi() {
        let mut state = LayoutState::default();
        state.diagonals_inches = Some(vec![27.0]);
        state.bezels_mm = vec![(0.0, 0.0)];
        let ds = DisplaySystem::new(vec![mon("a", 0, 0, 3840, 2160, 0.0, 0.0)], state);
        // 27" 16:9 has a width of ~23.53in -> ppi ~163.2
        assert!(
            (ds.displays[0].ppi - 163.2).abs() < 0.5,
            "ppi={}",
            ds.displays[0].ppi
        );
    }

    #[test]
    fn column_layout_side_by_side_and_stacked() {
        // Left 1080p monitor, right two stacked 1080p monitors (same ppi via mm).
        let m = |name: &str, x, y, w, h| {
            mon(
                name,
                x,
                y,
                w,
                h,
                509.0 * w as f64 / 1920.0,
                286.0 * h as f64 / 1080.0,
            )
        };
        let monitors = vec![
            m("left", 0, 100, 1920, 1080),
            m("rt", 1920, 0, 1920, 1080),
            m("rb", 1920, 1080, 1920, 1080),
        ];
        let ds = DisplaySystem::new(monitors, LayoutState::default());
        let o: Vec<(f64, f64)> = ds.displays.iter().map(|d| d.ppi_norm_offset).collect();
        // left column: x=0, vertically centered: height 1080 in column of 2160 -> y=540
        assert_eq!(o[0], (0.0, 540.0));
        // right column at x=1920, displays stacked from top
        assert_eq!(o[1], (1920.0, 0.0));
        assert_eq!(o[2], (1920.0, 1080.0));
    }

    #[test]
    fn bezels_shift_layout_and_crops_include_manual_offsets() {
        let mut state = LayoutState::default();
        // The bezel of a display sits on its right/bottom edge, so the
        // bezel configured for display 0 creates the gap before display 1.
        state.bezels_mm = vec![(10.0, 0.0), (0.0, 0.0)];
        let monitors = vec![
            mon("a", 0, 0, 1920, 1080, 509.0, 286.0),
            mon("b", 1920, 0, 1920, 1080, 509.0, 286.0),
        ];
        let mut ds = DisplaySystem::new(monitors, state);
        let px = ds.px_per_mm();
        assert_eq!(ds.displays[1].ppi_norm_offset.0, 1920.0 + 10.0 * px);
        let crops = ds.crops(&[(0, 0), (40, -100)]);
        assert_eq!(crops[1][0], (1920.0 + 10.0 * px + 40.0).round());
        assert_eq!(crops[1][1], -100.0);
        assert_eq!(crops[1][2] - crops[1][0], 1920.0);
        // Resetting layout keeps bezels but clears manual offsets
        ds.reset_layout();
        assert!(ds.state.offsets.is_none());
    }

    #[test]
    fn layouts_file_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layouts.json");
        let mut file = LayoutsFile::default();
        let mut state = LayoutState::default();
        state.use_perspective = true;
        state.default_perspective = Some("living room".into());
        state
            .presets
            .insert("living room".into(), PerspectivePreset::neutral(2, 160.0));
        file.set("sig".into(), state.clone());
        file.save(&path).unwrap();
        let loaded = LayoutsFile::load(&path);
        assert_eq!(loaded.get("sig"), state);
        assert_eq!(loaded.get("other"), LayoutState::default());
    }
}
