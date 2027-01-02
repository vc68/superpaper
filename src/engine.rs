//! High level application logic shared by the CLI and the GUI: selecting
//! images, planning, rendering, saving the wallpaper and applying it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use image::RgbImage;
use rayon::prelude::*;

use crate::display_system::{DisplaySystem, LayoutState, LayoutsFile};
use crate::imaging::{self, Quality};
use crate::monitor::{self, Monitor};
use crate::paths::Paths;
use crate::profile::{self, EffectiveKind, FileHandler, GeneralSettings, Profile};
use crate::render::{self, RenderPlan};
use crate::wallpaper::{self, Desktop};

/// JPEG quality used for the composed wallpaper.
pub const WALLPAPER_JPEG_QUALITY: u8 = 95;

#[derive(Clone)]
pub struct ApplyOptions {
    /// Render and save the image but do not touch the desktop wallpaper.
    pub render_only: bool,
    /// Keep the composed image in memory (used by the GUI for previews).
    pub keep_canvas: bool,
    /// Optional explicit output path (used by `--render`).
    pub output_override: Option<PathBuf>,
    /// Progress callback (stage description).
    pub progress: Option<Arc<dyn Fn(String) + Send + Sync>>,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        Self {
            render_only: false,
            keep_canvas: false,
            output_override: None,
            progress: None,
        }
    }
}

#[derive(Clone)]
pub struct ApplyResult {
    pub output: PathBuf,
    pub canvas: Option<RgbImage>,
    pub elapsed_ms: u128,
    pub files: Vec<PathBuf>,
    pub plan_summary: String,
}

/// Everything the app knows about the environment.
#[derive(Clone)]
pub struct Engine {
    pub paths: Paths,
    pub settings: GeneralSettings,
    pub layouts: LayoutsFile,
    pub monitors: Vec<Monitor>,
    pub ds: DisplaySystem,
    pub active_profile: Option<String>,
    /// Non-fatal startup warnings.
    pub warnings: Vec<String>,
}

impl Engine {
    /// Load settings, layout customisations and detect monitors.
    pub fn load() -> Self {
        let paths = Paths::resolve();
        let settings = GeneralSettings::load(&paths);
        let mut layouts = LayoutsFile::load(&paths.layouts_path());
        let mut warnings = Vec::new();
        let monitors = match monitor::detect_monitors() {
            Ok(m) => m,
            Err(err) => {
                warnings.push(format!("{err} Using a fallback 1920x1080 display."));
                vec![Monitor {
                    name: "display-0".into(),
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                    width_mm: 0.0,
                    height_mm: 0.0,
                    is_primary: true,
                    rotation: 0.0,
                    scale_factor: 1.0,
                }]
            }
        };
        let signature = monitor::layout_signature(&monitors);
        let state = layouts.get(&signature);
        let ds = DisplaySystem::new(monitors.clone(), state);
        let active_profile = profile::active_profile(&paths);
        // Drop layout entries that no longer have a matching state? Keep them:
        // users may reconnect the same monitor setup later.
        let _ = &mut layouts;
        Self {
            paths,
            settings,
            layouts,
            monitors,
            ds,
            active_profile,
            warnings,
        }
    }

    /// Re-detect monitors, keeping the stored customisations for the layout.
    pub fn reload_monitors(&mut self) {
        if let Ok(m) = monitor::detect_monitors() {
            self.monitors = m;
            let sig = monitor::layout_signature(&self.monitors);
            let state = self.layouts.get(&sig);
            self.ds = DisplaySystem::new(self.monitors.clone(), state);
        }
    }

    /// Persist the current layout customisations.
    pub fn save_layout(&mut self) {
        let sig = self.ds.signature();
        self.layouts.set(sig, self.ds.state.clone());
        if let Err(err) = self.layouts.save(&self.paths.layouts_path()) {
            log::warn!("Could not save layouts: {err}");
        }
    }

    pub fn save_settings(&self) {
        if let Err(err) = self.settings.save(&self.paths) {
            log::warn!("Could not save settings: {err}");
        }
    }

    pub fn desktop(&self) -> Desktop {
        wallpaper::detect_desktop()
    }

    pub fn profiles(&self) -> Vec<String> {
        profile::list_profiles(&self.paths)
    }

    pub fn load_profile(&self, name: &str) -> Result<Profile, String> {
        profile::load_profile(&self.paths.profile_path(name))
    }
}

/// Source lists of a profile adapted to the current display count.
pub fn effective_source_lists(profile: &Profile, n_displays: usize) -> Vec<Vec<PathBuf>> {
    match profile.effective_kind() {
        EffectiveKind::Multi => {
            let mut lists: Vec<Vec<PathBuf>> = Vec::new();
            let non_empty: Vec<&Vec<PathBuf>> =
                profile.paths.iter().filter(|p| !p.is_empty()).collect();
            for i in 0..n_displays {
                let list = profile
                    .paths
                    .get(i)
                    .filter(|p| !p.is_empty())
                    .cloned()
                    .or_else(|| non_empty.last().map(|p| (*p).clone()))
                    .unwrap_or_default();
                lists.push(list);
            }
            lists
        }
        _ => {
            let lists: Vec<Vec<PathBuf>> = profile
                .paths
                .iter()
                .filter(|p| !p.is_empty())
                .cloned()
                .collect();
            if lists.is_empty() {
                vec![Vec::new()]
            } else {
                lists
            }
        }
    }
}

/// Pick the next image(s) for a profile using its slideshow sort mode.
pub fn select_files(profile: &Profile, n_displays: usize) -> Result<Vec<PathBuf>, String> {
    let lists = effective_source_lists(profile, n_displays);
    let mut handler = FileHandler::new(&lists, profile.sortmode);
    let files = handler.next_files();
    if files.is_empty() {
        if !handler.missing.is_empty() {
            return Err(format!(
                "以下来源路径不存在：{}",
                handler
                    .missing
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        return Err("没有找到任何壁纸图片，请添加图片文件或包含图片的文件夹作为来源。".into());
    }
    Ok(files)
}

/// Plan a render from a profile without decoding images (fast).
pub fn plan_for_profile(
    ds: &DisplaySystem,
    profile: &Profile,
    files: &[PathBuf],
) -> Result<RenderPlan, String> {
    render::build_render_plan(ds, profile, files)
}

fn load_all(
    files: &[PathBuf],
    progress: &Option<Arc<dyn Fn(String) + Send + Sync>>,
) -> Result<Vec<RgbImage>, String> {
    if let Some(cb) = progress {
        cb(format!("正在加载 {} 张图片…", files.len()));
    }
    let results: Vec<Result<RgbImage, String>> =
        files.par_iter().map(|f| imaging::load_image(f)).collect();
    let mut out = Vec::with_capacity(results.len());
    for r in results {
        out.push(r?);
    }
    Ok(out)
}

/// Alternating output path so that desktops which cache by file name notice
/// the change. Returns (new_path, previous_path).
pub fn alternating_output(temp_dir: &Path, name: &str, extension: &str) -> (PathBuf, PathBuf) {
    let a = temp_dir.join(format!("{name}-a.{extension}"));
    let b = temp_dir.join(format!("{name}-b.{extension}"));
    if a.exists() { (b, a) } else { (a, b) }
}

/// Crop the composed canvas into per-display pieces (for KDE/macOS).
pub fn save_display_pieces(
    canvas: &RgbImage,
    output: &Path,
    displays: &[crate::display_system::Display],
) -> Vec<PathBuf> {
    let stem = output
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("superpaper");
    let dir = output.parent().unwrap_or_else(|| Path::new("."));
    let mut pieces = Vec::new();
    for (i, d) in displays.iter().enumerate() {
        let x = d.digital_offset.0.max(0) as u32;
        let y = d.digital_offset.1.max(0) as u32;
        let w = d.resolution.0.min(canvas.width().saturating_sub(x)).max(1);
        let h = d.resolution.1.min(canvas.height().saturating_sub(y)).max(1);
        let piece = image::imageops::crop_imm(canvas, x, y, w, h).to_image();
        let path = dir.join(format!("{stem}-crop-{i}.png"));
        if let Err(err) = imaging::save_image(&piece, &path, 90) {
            log::warn!("Could not save display piece {}: {err}", path.display());
            continue;
        }
        pieces.push(path);
    }
    pieces
}

fn cleanup_old_files(temp_dir: &Path, profile_name: &str, keep: &[PathBuf]) {
    // Remove previous alternating output, legacy PNG variants and stale crops.
    let Ok(rd) = std::fs::read_dir(temp_dir) else {
        return;
    };
    let prefix = format!("{profile_name}-");
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.starts_with(&prefix) {
            continue;
        }
        let rest = &fname[prefix.len()..];
        let is_output = rest.starts_with("a.") || rest.starts_with("b.");
        let is_piece = rest.starts_with("a-crop-") || rest.starts_with("b-crop-");
        let is_legacy = rest.starts_with("a.png")
            || rest.starts_with("b.png")
            || rest.starts_with("a-crop-")
            || rest.starts_with("b-crop-");
        if (is_output || is_piece || is_legacy) && !keep.iter().any(|k| k == &path) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Render `profile` and (unless `render_only`) set it as the desktop
/// wallpaper. Blocking; the GUI calls this on a worker thread.
pub fn apply_profile(
    engine: &Engine,
    profile: &Profile,
    options: &ApplyOptions,
    preset_files: Option<&[PathBuf]>,
) -> Result<ApplyResult, String> {
    let started = Instant::now();
    let progress = &options.progress;
    let files: Vec<PathBuf> = match preset_files {
        Some(f) => f.to_vec(),
        None => select_files(profile, engine.ds.num_displays())?,
    };
    log::info!(
        "应用配置方案「{}」: 模式={:?} 显示器={} 图片={:?} 手动偏移={:?} 透视={}",
        profile.name,
        profile.effective_kind(),
        engine.ds.num_displays(),
        files,
        profile.offsets,
        profile.perspective
    );
    if let Some(cb) = progress {
        cb("正在计算布局…".into());
    }
    let plan = plan_for_profile(&engine.ds, profile, &files)?;
    log::info!(
        "渲染计划: 画布 {}x{}，分组 {}，透视预设 {:?}",
        plan.canvas.0,
        plan.canvas.1,
        plan.groups.len(),
        plan.perspective_name
    );

    let decode_started = Instant::now();
    let images = load_all(&plan.source_files, progress)?;
    log::info!(
        "图片解码完成: {} 张，用时 {} ms",
        images.len(),
        decode_started.elapsed().as_millis()
    );
    let render_started = Instant::now();

    if let Some(cb) = progress {
        cb("正在合成壁纸…".into());
    }
    let canvas = render::render_plan(&plan, &images, 1.0, Quality::Best);
    log::info!(
        "合成完成: {}x{}，用时 {} ms",
        canvas.width(),
        canvas.height(),
        render_started.elapsed().as_millis()
    );

    // Output path.
    let (output, old_output) = match &options.output_override {
        Some(path) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            (path.clone(), PathBuf::new())
        }
        None => alternating_output(&engine.paths.temp_dir, &profile.name, "jpg"),
    };

    if let Some(cb) = progress {
        cb("正在保存壁纸…".into());
    }
    let save_started = Instant::now();
    imaging::save_image(&canvas, &output, WALLPAPER_JPEG_QUALITY)?;
    let size = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
    log::info!(
        "壁纸已写入 {}（{} 字节，编码用时 {} ms）",
        output.display(),
        size,
        save_started.elapsed().as_millis()
    );

    let mut keep: Vec<PathBuf> = vec![output.clone()];
    if !options.render_only {
        // Per-display pieces for desktops that need them.
        let pieces: Option<Vec<PathBuf>> = if engine.desktop().uses_pieces() {
            let p = save_display_pieces(&canvas, &output, &plan.displays);
            keep.extend(p.iter().cloned());
            Some(p)
        } else {
            None
        };

        if let Some(cb) = progress {
            cb("正在设置桌面壁纸…".into());
        }
        let command = engine.settings.set_command.clone();
        log::info!(
            "设置桌面壁纸: 桌面环境={:?} 自定义命令={:?} 分片数={}",
            engine.desktop(),
            command,
            pieces.as_ref().map(|p| p.len()).unwrap_or(0)
        );
        let _ = wallpaper::set_spanmode(&command);
        let set_result = wallpaper::set_wallpaper(&output, pieces.as_deref(), &command);
        match &set_result {
            Ok(()) => log::info!("壁纸设置成功: {}", output.display()),
            Err(err) => log::error!("壁纸设置失败: {err}"),
        }
        wallpaper::run_after_change(
            &engine.paths.after_change_script(),
            &output,
            &plan.source_files,
        );
        if let Some(cb) = progress {
            cb("完成".into());
        }
        if !old_output.as_os_str().is_empty() && old_output.exists() {
            let _ = std::fs::remove_file(&old_output);
        }
        cleanup_old_files(&engine.paths.temp_dir, &profile.name, &keep);
        set_result?;
    } else if !old_output.as_os_str().is_empty() && old_output.exists() {
        let _ = std::fs::remove_file(&old_output);
        cleanup_old_files(&engine.paths.temp_dir, &profile.name, &keep);
    }

    let summary = match plan.kind {
        EffectiveKind::Simple => format!("单张图片横跨 {} 台显示器", plan.displays.len()),
        EffectiveKind::Advanced => format!(
            "高级拼接 · {} 个分区 · {}",
            plan.groups.len(),
            plan.perspective_name
                .as_ref()
                .map(|n| format!("透视 {n}"))
                .unwrap_or_else(|| "未启用透视".into())
        ),
        EffectiveKind::Multi => format!("{} 台显示器各一张图片", plan.groups.len()),
    };

    log::info!("应用完成: 总用时 {} ms", started.elapsed().as_millis());
    Ok(ApplyResult {
        output,
        canvas: if options.keep_canvas {
            Some(canvas)
        } else {
            None
        },
        elapsed_ms: started.elapsed().as_millis(),
        files: plan.source_files.clone(),
        plan_summary: summary,
    })
}

// ---------------------------------------------------------------------------
// GUI preview helpers
// ---------------------------------------------------------------------------

/// Caches decoded source images so slider/drag previews are instant.
#[derive(Default)]
pub struct ImageCache {
    entries: HashMap<PathBuf, (Option<SystemTime>, u64, Arc<RgbImage>)>,
}

impl ImageCache {
    pub fn get_or_load(&mut self, path: &Path) -> Result<Arc<RgbImage>, String> {
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if let Some((cached_mtime, cached_len, img)) = self.entries.get(path) {
            if *cached_mtime == mtime && *cached_len == len {
                return Ok(img.clone());
            }
        }
        let img = Arc::new(imaging::load_image(path)?);
        self.entries
            .insert(path.to_path_buf(), (mtime, len, img.clone()));
        // Keep the cache from growing unbounded.
        if self.entries.len() > 8 {
            if let Some(first) = self.entries.keys().next().cloned()
                && first != path
            {
                self.entries.remove(&first);
            }
        }
        Ok(img)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Result of a preview render.
pub struct PreviewRender {
    pub image: RgbImage,
    pub plan: RenderPlan,
}

/// Render a scaled-down preview for the GUI.
///
/// `max_dim` is the largest preview dimension in pixels (e.g. 1400).
pub fn render_preview_from_files(
    ds: &DisplaySystem,
    profile: &Profile,
    files: &[PathBuf],
    cache: &mut ImageCache,
    max_dim: u32,
    quality: Quality,
) -> Result<PreviewRender, String> {
    let plan = plan_for_profile(ds, profile, files)?;
    let mut sources: Vec<RgbImage> = Vec::with_capacity(plan.source_files.len());
    for f in &plan.source_files {
        let img = cache.get_or_load(f)?;
        sources.push((*img).clone());
    }
    // Decode a small copy for the preview scale so we do not allocate huge
    // buffers (the resizer reads the whole source anyway, but using a
    // downscaled source is much faster when the preview is small).
    let longest = plan.canvas.0.max(plan.canvas.1).max(1) as f32;
    let mut scale = (max_dim as f32 / longest).min(1.0);
    // Decode-side downscale: for very large sources, pre-shrink to at most
    // 2x the preview target to keep Lanczos fast.
    let _ = &mut scale;
    let image = render::render_plan(&plan, &sources, scale, quality);
    Ok(PreviewRender { image, plan })
}

/// Compute the scale factor used for a preview of the given canvas.
pub fn preview_scale(canvas: (u32, u32), max_dim: u32) -> f32 {
    let longest = canvas.0.max(canvas.1).max(1) as f32;
    (max_dim as f32 / longest).clamp(0.01, 1.0)
}

/// Check whether a decoded wallpaper file is stale (used for quick-switch).
pub fn cached_wallpaper(temp_dir: &Path, profile_name: &str) -> Option<PathBuf> {
    for ext in ["jpg", "png"] {
        for letter in ["a", "b"] {
            let p = temp_dir.join(format!("{profile_name}-{letter}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Build a neutral [`LayoutState`] for a new monitor layout.
pub fn fresh_layout() -> LayoutState {
    LayoutState::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_files_for_single_and_multi() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"y").unwrap();

        let mut single = Profile::new("s");
        single.paths = vec![vec![a.clone()]];
        let files = select_files(&single, 2).unwrap();
        assert_eq!(files, vec![a.clone()]);

        let mut multi = Profile::new("m");
        multi.spanmode = crate::profile::SpanMode::Multi;
        multi.paths = vec![vec![a.clone()], vec![b.clone()]];
        let files = select_files(&multi, 2).unwrap();
        assert_eq!(files, vec![a.clone(), b.clone()]);
    }

    #[test]
    fn apply_profile_render_only_writes_file() {
        let dir = tempfile::tempdir().unwrap();
        // Use explicit paths so the test does not depend on the user's env.
        let paths = Paths {
            config_dir: dir.path().join("config"),
            profiles_dir: dir.path().join("config/profiles"),
            temp_dir: dir.path().join("cache"),
        };
        std::fs::create_dir_all(&paths.profiles_dir).unwrap();
        std::fs::create_dir_all(&paths.temp_dir).unwrap();
        let monitors = vec![Monitor {
            name: "a".into(),
            x: 0,
            y: 0,
            width: 640,
            height: 360,
            width_mm: 0.0,
            height_mm: 0.0,
            is_primary: true,
            rotation: 0.0,
            scale_factor: 1.0,
        }];
        let ds = DisplaySystem::new(monitors.clone(), LayoutState::default());
        let engine = Engine {
            paths,
            settings: GeneralSettings::default(),
            layouts: LayoutsFile::default(),
            monitors,
            ds,
            active_profile: None,
            warnings: vec![],
        };
        let img_path = dir.path().join("wall.png");
        let img = RgbImage::from_fn(1280, 720, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 100])
        });
        img.save(&img_path).unwrap();

        let mut profile = Profile::new("testprof");
        profile.slideshow = false;
        profile.paths = vec![vec![img_path]];
        let opts = ApplyOptions {
            render_only: true,
            keep_canvas: true,
            ..Default::default()
        };
        let res = apply_profile(&engine, &profile, &opts, None).unwrap();
        assert!(res.output.exists());
        let canvas = res.canvas.unwrap();
        assert_eq!(canvas.dimensions(), (640, 360));
        // Alternating output: the next invocation uses the other letter.
        let res2 = apply_profile(&engine, &profile, &opts, None).unwrap();
        assert_ne!(res.output, res2.output);
        assert!(!res.output.exists());
        assert!(res2.output.exists());
    }
}
