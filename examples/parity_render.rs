//! Dev tool: render the parity scenarios used to compare against the Python
//! reference composites (see tools/parity_py.py at the repository parent).
//!
//! Usage: cargo run --release --example parity_render -- <images_dir> <out_dir>

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use superpaper::display_system::{DisplaySystem, LayoutState};
use superpaper::imaging::{self, Quality};
use superpaper::monitor::Monitor;
use superpaper::perspective::{PerspectivePreset, Swivel, SwivelAxis, Tilt};
use superpaper::profile::{Profile, SpanMode};
use superpaper::render;

fn monitors() -> Vec<Monitor> {
    let mk = |name: &str, x, y, w, h, mmw, mmh| Monitor {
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
    };
    vec![
        mk("A", 0, 0, 2560, 1440, 597.0, 336.0),
        mk("B", 2560, 120, 1920, 1200, 553.0, 311.0),
    ]
}

fn perspective_preset(max_ppi: f64) -> PerspectivePreset {
    let px_per_mm = max_ppi / 25.4;
    let mut p = PerspectivePreset::neutral(2, max_ppi);
    p.viewer_pos = (0.0, 0.0, 600.0 * px_per_mm);
    p.swivels[1] = Swivel {
        axis: SwivelAxis::Left,
        angle: 20.0,
        lateral_offset: 0.0,
        depth_offset: 0.0,
    };
    p.tilts[0] = Tilt {
        angle: -5.0,
        vertical_offset: 0.0,
        depth_offset: 0.0,
    };
    p
}

fn render_scenario(
    name: &str,
    spanmode: SpanMode,
    files: &[PathBuf],
    state: LayoutState,
    perspective: &str,
    offsets: Option<Vec<(i64, i64)>>,
    out_dir: &Path,
) {
    let mons = monitors();
    let mut ds = DisplaySystem::new(mons, state);
    ds.rebuild();
    let mut profile = Profile::new("parity");
    profile.spanmode = spanmode;
    profile.perspective = perspective.into();
    profile.offsets = offsets;
    profile.slideshow = false;
    let plan = render::build_render_plan(&ds, &profile, files).unwrap();
    if std::env::var("PARITY_DEBUG").is_ok() {
        for d in &ds.displays {
            eprintln!(
                "{name}: {} res={:?} norm={:?} off={:?} bez={:?} crop={:?}",
                d.name,
                d.resolution,
                d.ppi_norm_resolution,
                d.ppi_norm_offset,
                d.ppi_norm_bezels,
                d.crop_with_offset(
                    profile
                        .manual_offsets(2)
                        .iter()
                        .enumerate()
                        .find(|(i, _)| ds.displays[*i].name == d.name)
                        .map(|(_, o)| *o)
                        .unwrap_or((0, 0))
                )
            );
        }
        for g in &plan.groups {
            eprintln!("{name}: group crops={:?} canvas={:?}", g.crops, g.canvas);
        }
    }
    let sources: Vec<_> = plan
        .source_files
        .iter()
        .map(|f| imaging::load_image(f).unwrap())
        .collect();
    let canvas = render::render_plan(&plan, &sources, 1.0, Quality::Best);
    let out = out_dir.join(format!("{name}.png"));
    imaging::save_image(&canvas, &out, 95).unwrap();
    println!(
        "{name}: {}x{} canvas {:?} groups {} -> {}",
        canvas.width(),
        canvas.height(),
        plan.canvas,
        plan.groups.len(),
        out.display()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let images = PathBuf::from(
        args.get(1)
            .cloned()
            .unwrap_or_else(|| "../../e2e/images".into()),
    );
    let out_dir = PathBuf::from(
        args.get(2)
            .cloned()
            .unwrap_or_else(|| "../../e2e/rust".into()),
    );
    std::fs::create_dir_all(&out_dir).unwrap();
    let pano = images.join("pano.jpg");
    let s0 = images.join("single0.jpg");
    let s1 = images.join("single1.jpg");

    render_scenario(
        "simple",
        SpanMode::Single,
        &[pano.clone()],
        LayoutState::default(),
        "disabled",
        None,
        &out_dir,
    );

    let mut plain = LayoutState::default();
    plain.use_perspective = false;
    render_scenario(
        "advanced_plain",
        SpanMode::Advanced,
        &[pano.clone()],
        plain,
        "disabled",
        None,
        &out_dir,
    );

    let mut bez = LayoutState::default();
    bez.bezels_mm = vec![(12.0, 0.0), (0.0, 10.0)];
    render_scenario(
        "advanced_bezels_offsets",
        SpanMode::Advanced,
        &[pano.clone()],
        bez,
        "disabled",
        Some(vec![(0, 0), (-100, 50)]),
        &out_dir,
    );

    let dummy = DisplaySystem::new(monitors(), LayoutState::default());
    let max_ppi = dummy.max_ppi();
    let mut persp = LayoutState::default();
    persp.use_perspective = true;
    persp.default_perspective = Some("desk".into());
    let mut presets = BTreeMap::new();
    presets.insert("desk".into(), perspective_preset(max_ppi));
    persp.presets = presets;
    render_scenario(
        "advanced_perspective",
        SpanMode::Advanced,
        &[pano],
        persp,
        "desk",
        None,
        &out_dir,
    );

    render_scenario(
        "multi",
        SpanMode::Multi,
        &[s0, s1],
        LayoutState::default(),
        "disabled",
        None,
        &out_dir,
    );
}
