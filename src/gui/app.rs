//! Application state, background jobs and frame logic for the GUI.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::CreationContext;
use egui::{Context, TextureHandle, TextureOptions};

use super::filepicker::FilePicker;
use super::theme::{self, Palette};
use super::widgets::LayoutDragState;
use crate::display_system::LayoutState;
use crate::engine::{self, ApplyOptions, ApplyResult, Engine, ImageCache, PreviewRender};
use crate::profile::{self, FileHandler, Profile, SortMode};
use crate::render::RenderPlan;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Wallpaper,
    Layout,
    Perspective,
    Settings,
    Help,
}

pub struct PreviewMsg {
    pub generation: u64,
    pub result: Result<PreviewRender, String>,
}

pub struct ThumbMsg {
    pub path: PathBuf,
    pub data: Option<(u32, u32, Vec<u8>)>,
}

pub enum ApplyMsg {
    Progress(String),
    Done(Result<ApplyResult, String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct HandlerKey {
    sortmode: SortMode,
    lists: Vec<Vec<PathBuf>>,
    displays: usize,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct GuiPrefs {
    dark: bool,
    #[serde(default)]
    window: Option<(f32, f32)>,
}

impl Default for GuiPrefs {
    fn default() -> Self {
        Self {
            dark: true,
            window: None,
        }
    }
}

pub struct Status {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct SuperpaperApp {
    pub engine: Engine,
    pub palette: Palette,
    pub dark: bool,
    pub page: Page,

    // Profile editing
    pub profiles: Vec<String>,
    pub profile: Profile,
    pub saved_profile: Profile,

    // Layout editing
    pub layout_dirty_since: Option<Instant>,
    pub last_saved_layout: LayoutState,
    pub layout_drag: LayoutDragState,

    // Preview
    pub preview_tex: Option<TextureHandle>,
    pub preview_canvas: (u32, u32),
    pub preview_summary: String,
    pub preview_error: Option<String>,
    pub preview_due: Option<Instant>,
    pub preview_in_flight: bool,
    pub preview_started: Option<Instant>,
    pub preview_generation: u64,
    preview_tx: Sender<PreviewMsg>,
    preview_rx: Receiver<PreviewMsg>,
    pub image_cache: Arc<Mutex<ImageCache>>,

    // Thumbnails
    pub thumbs: HashMap<PathBuf, Option<TextureHandle>>,
    thumb_pending: HashSet<PathBuf>,
    thumb_tx: Sender<ThumbMsg>,
    thumb_rx: Receiver<ThumbMsg>,

    // Apply job
    pub apply_in_flight: bool,
    pub apply_progress: String,
    apply_tx: Sender<ApplyMsg>,
    apply_rx: Receiver<ApplyMsg>,
    pub status: Option<Status>,

    // Slideshow
    pub handler: Option<FileHandler>,
    pub handler_key: Option<HandlerKey>,
    pub slideshow_running: bool,
    pub slideshow_paused: bool,
    pub next_slide_at: Option<Instant>,

    // Hotkeys
    hotkey_manager: Option<global_hotkey::GlobalHotKeyManager>,
    registered_hotkeys: Vec<global_hotkey::hotkey::HotKey>,
    pub hotkey_next_id: u32,
    pub hotkey_pause_id: u32,
    pub hotkey_error: Option<String>,

    // Presentation
    pub icon_tex: Option<TextureHandle>,
    pub selected_preset: Option<String>,

    // Dialogs
    pub picker: Option<FilePicker>,
    pub confirm_delete_profile: Option<String>,
    pub confirm_delete_preset: Option<String>,
    pub preset_name_edit: String,
    pub welcome_open: bool,
    pub new_profile_name: Option<String>,
    pub pending_list_clear: Option<usize>,

    // Settings scratch values
    pub settings_next_hotkey: String,
    pub settings_pause_hotkey: String,
    pub settings_dirty: bool,

    /// Context clone used by worker threads to wake up the UI.
    pub thumb_ctx: Option<Context>,
    /// Window focus state, used to refresh monitors when the user returns.
    pub was_focused: bool,
}

impl SuperpaperApp {
    pub fn new(cc: &CreationContext<'_>, engine: Engine, initial_profile: Option<String>) -> Self {
        let prefs = load_prefs(&engine);
        let dark = prefs.dark;
        let palette = theme::palette(dark);
        theme::install(&cc.egui_ctx, &palette);

        let (preview_tx, preview_rx) = channel();
        let (thumb_tx, thumb_rx) = channel();
        let (apply_tx, apply_rx) = channel();

        let profiles = engine.profiles();
        let explicit_profile = initial_profile.is_some();
        let initial = initial_profile
            .filter(|n| profiles.contains(n))
            .or_else(|| {
                engine
                    .active_profile
                    .clone()
                    .filter(|n| profiles.contains(n))
            })
            .or_else(|| {
                if profiles.iter().any(|p| p == "example") {
                    Some("example".to_string())
                } else {
                    profiles.first().cloned()
                }
            });
        let profile = match initial.as_deref().and_then(|n| engine.load_profile(n).ok()) {
            Some(p) => p,
            None => {
                let mut p = Profile::new("default");
                p.paths = vec![Vec::new()];
                p
            }
        };
        let saved_profile = profile.clone();
        let last_saved_layout = engine.ds.state.clone();
        let welcome_open = engine.settings.show_help && !explicit_profile;
        let settings_next_hotkey = engine.settings.hk_binding_next.clone().unwrap_or_default();
        let settings_pause_hotkey = engine.settings.hk_binding_pause.clone().unwrap_or_default();

        let mut app = Self {
            engine,
            palette,
            dark,
            page: Page::Wallpaper,
            profiles,
            profile,
            saved_profile,
            layout_dirty_since: None,
            last_saved_layout,
            layout_drag: LayoutDragState::default(),
            preview_tex: None,
            preview_canvas: (0, 0),
            preview_summary: String::new(),
            preview_error: None,
            preview_due: Some(Instant::now()),
            preview_in_flight: false,
            preview_started: None,
            preview_generation: 0,
            preview_tx,
            preview_rx,
            image_cache: Arc::new(Mutex::new(ImageCache::default())),
            thumbs: HashMap::new(),
            thumb_pending: HashSet::new(),
            thumb_tx,
            thumb_rx,
            apply_in_flight: false,
            apply_progress: String::new(),
            apply_tx,
            apply_rx,
            status: None,
            handler: None,
            handler_key: None,
            slideshow_running: false,
            slideshow_paused: false,
            next_slide_at: None,
            hotkey_manager: None,
            registered_hotkeys: Vec::new(),
            hotkey_next_id: 1,
            hotkey_pause_id: 2,
            hotkey_error: None,
            icon_tex: Some(cc.egui_ctx.load_texture(
                "sp-app-icon",
                egui::ColorImage::from_rgba_unmultiplied(
                    [64, 64],
                    &super::widgets::app_icon_rgba(64),
                ),
                TextureOptions::LINEAR,
            )),
            selected_preset: None,
            picker: None,
            confirm_delete_profile: None,
            confirm_delete_preset: None,
            preset_name_edit: String::new(),
            welcome_open,
            new_profile_name: None,
            pending_list_clear: None,
            settings_next_hotkey,
            settings_pause_hotkey,
            settings_dirty: false,
            thumb_ctx: Some(cc.egui_ctx.clone()),
            was_focused: true,
        };
        app.apply_logging_setting();
        log::info!(
            "界面初始化: 配置文件 {} · 配置方案「{}」（共 {} 个）· 显示器 {} 台 · 桌面环境 {} · 主题 {}",
            app.engine.paths.config_dir.display(),
            app.profile.name,
            app.profiles.len(),
            app.engine.ds.num_displays(),
            app.engine.desktop().label(),
            if dark { "深色" } else { "浅色" }
        );
        for (i, d) in app.engine.ds.displays.iter().enumerate() {
            log::info!(
                "显示器 {}: {} {}x{} @({}, {}) 物理 {:.0}x{:.0}mm PPI {:.1} 归一化 {:.0}x{:.0} 布局偏移 ({:.0},{:.0}) 边框 ({:.0},{:.0})px{}",
                i + 1,
                d.name,
                d.resolution.0,
                d.resolution.1,
                d.digital_offset.0,
                d.digital_offset.1,
                d.phys_size_mm.0,
                d.phys_size_mm.1,
                d.ppi,
                d.ppi_norm_resolution.0,
                d.ppi_norm_resolution.1,
                d.ppi_norm_offset.0,
                d.ppi_norm_offset.1,
                d.ppi_norm_bezels.0,
                d.ppi_norm_bezels.1,
                if d.phys_size_failed {
                    "（物理尺寸未检测到，使用 23 英寸默认值）"
                } else {
                    ""
                }
            );
        }
        app.setup_hotkeys();
        app
    }

    /// 把「启用日志」设置同步到日志系统（运行时生效）。
    pub fn apply_logging_setting(&self) {
        if self.engine.settings.logging {
            crate::logging::set_file(Some(&self.engine.paths.log_path()));
            log::info!("日志文件已启用: {}", self.engine.paths.log_path().display());
        } else {
            crate::logging::set_file(None);
        }
    }

    // ------------------------------------------------------------------
    // Theme
    // ------------------------------------------------------------------

    pub fn set_dark(&mut self, ctx: &Context, dark: bool) {
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        self.palette = theme::palette(dark);
        theme::install(ctx, &self.palette);
        let prefs = GuiPrefs { dark, window: None };
        let _ = std::fs::write(
            self.engine.paths.config_dir.join("gui_prefs.json"),
            serde_json::to_string_pretty(&prefs).unwrap_or_default(),
        );
    }

    // ------------------------------------------------------------------
    // Status helper
    // ------------------------------------------------------------------

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(Status {
            text: text.into(),
            error,
            at: Instant::now(),
        });
    }

    // ------------------------------------------------------------------
    // Profile management
    // ------------------------------------------------------------------

    pub fn profile_dirty(&self) -> bool {
        self.profile != self.saved_profile
    }

    pub fn select_profile(&mut self, name: &str) {
        if name == self.profile.name && self.new_profile_name.is_none() {
            return;
        }
        match self.engine.load_profile(name) {
            Ok(p) => {
                log::info!(
                    "切换配置方案: {}（模式 {}, 图片 {} 张, 轮播 {}）",
                    name,
                    p.spanmode.as_str(),
                    p.non_empty_source_lists(),
                    p.slideshow
                );
                self.profile = p;
                self.saved_profile = self.profile.clone();
                self.new_profile_name = None;
                self.handler = None;
                self.handler_key = None;
                self.slideshow_running = false;
                self.slideshow_paused = false;
                self.next_slide_at = None;
                self.sync_help_preset();
                self.mark_preview_dirty();
            }
            Err(err) => self.set_status(format!("无法加载配置方案：{err}"), true),
        }
    }

    fn sync_help_preset(&mut self) {
        // Keep the preset name edit box in sync with the profile selection.
        if self.profile.perspective == "default" || self.profile.perspective == "disabled" {
            self.preset_name_edit.clear();
        } else {
            self.preset_name_edit = self.profile.perspective.clone();
        }
    }

    pub fn new_profile(&mut self) {
        let mut base = "new_profile".to_string();
        let mut i = 2;
        while self.profiles.iter().any(|p| p == &base)
            || self.engine.paths.profile_path(&base).exists()
        {
            base = format!("new_profile_{i}");
            i += 1;
        }
        let mut profile = Profile::new(&base);
        profile.spanmode = self.profile.spanmode;
        profile.slideshow = self.profile.slideshow;
        profile.sortmode = self.profile.sortmode;
        profile.delay = self.profile.delay.clone();
        profile.paths = self.profile.paths.clone();
        profile.perspective = self.profile.perspective.clone();
        profile.offsets = self.profile.offsets.clone();
        profile.spangroups = self.profile.spangroups.clone();
        log::info!("新建配置方案（基于当前方案设置）: {}", base);
        self.profile = profile;
        self.saved_profile = Profile::new("__unsaved__");
        self.new_profile_name = Some(base);
        self.handler = None;
        self.handler_key = None;
        self.mark_preview_dirty();
    }

    pub fn save_profile(&mut self) {
        let name = self.profile.name.trim().to_string();
        if let Err(err) = profile::validate_profile_name(&name) {
            self.set_status(err, true);
            return;
        }
        let old_name = self.saved_profile.name.clone();
        let was_new = self.new_profile_name.is_some() || old_name.starts_with("__");
        self.profile.name = name.clone();
        // Do not overwrite an existing *other* profile when the user typed a
        // name that already exists.
        if was_new && old_name != name && self.engine.paths.profile_path(&name).exists() {
            self.set_status(
                format!("已存在名为「{name}」的配置方案，请换一个名称。"),
                true,
            );
            return;
        }
        match profile::save_profile(&self.engine.paths, &self.profile) {
            Ok(path) => {
                if !was_new && old_name != name {
                    let _ = profile::delete_profile(&self.engine.paths, &old_name);
                }
                self.saved_profile = self.profile.clone();
                self.profiles = self.engine.profiles();
                self.new_profile_name = None;
                self.handler = None;
                self.handler_key = None;
                log::info!(
                    "配置方案已保存: {}（名称 {}）",
                    path.display(),
                    self.profile.name
                );
                self.set_status(format!("配置方案已保存：{}", path.display()), false);
                self.mark_preview_dirty();
            }
            Err(err) => self.set_status(format!("保存配置方案失败：{err}"), true),
        }
    }

    pub fn delete_profile(&mut self, name: &str) {
        log::info!("删除配置方案: {}", name);
        match profile::delete_profile(&self.engine.paths, name) {
            Ok(()) => {
                self.profiles = self.engine.profiles();
                if self.profile.name == name {
                    if let Some(first) = self.profiles.first().cloned() {
                        self.profile = self
                            .engine
                            .load_profile(&first)
                            .unwrap_or_else(|_| Profile::new(&first));
                        self.saved_profile = self.profile.clone();
                    } else {
                        self.profile = Profile::new("default");
                        self.saved_profile = Profile::new("__unsaved__");
                    }
                    self.handler = None;
                    self.handler_key = None;
                    self.slideshow_running = false;
                    self.next_slide_at = None;
                    self.mark_preview_dirty();
                }
                self.set_status(format!("已删除配置方案「{name}」"), false);
            }
            Err(err) => self.set_status(format!("删除配置方案失败：{err}"), true),
        }
    }

    pub fn rename_profile_inline(&mut self, new_name: &str) {
        let new_name = new_name.trim().to_string();
        if new_name.is_empty() {
            return;
        }
        if self.new_profile_name.is_some() {
            self.profile.name = new_name.clone();
            self.saved_profile = Profile::new("__unsaved__");
        } else if new_name != self.profile.name {
            // Renaming an existing profile: save under the new name and
            // delete the old file.
            let old = self.profile.name.clone();
            self.profile.name = new_name.clone();
            if let Err(err) = profile::validate_profile_name(&new_name) {
                self.profile.name = old;
                self.set_status(err, true);
                return;
            }
            if let Err(err) = profile::save_profile(&self.engine.paths, &self.profile) {
                self.profile.name = old;
                self.set_status(format!("重命名配置方案失败：{err}"), true);
                return;
            }
            let _ = profile::delete_profile(&self.engine.paths, &old);
            self.saved_profile = self.profile.clone();
            self.profiles = self.engine.profiles();
            self.new_profile_name = None;
        }
    }

    // ------------------------------------------------------------------
    // Slideshow file handler
    // ------------------------------------------------------------------

    fn ensure_handler(&mut self) {
        let n = self.engine.ds.num_displays();
        let lists = engine::effective_source_lists(&self.profile, n);
        let key = HandlerKey {
            sortmode: self.profile.sortmode,
            lists,
            displays: n,
        };
        if self.handler_key.as_ref() != Some(&key) {
            self.handler = Some(FileHandler::new(&key.lists, key.sortmode));
            self.handler_key = Some(key);
        }
    }

    /// Files that would be used for the next apply / preview (non-consuming).
    pub fn preview_files(&mut self) -> Result<Vec<PathBuf>, String> {
        self.ensure_handler();
        let handler = self.handler.as_mut().expect("handler");
        let files = handler.peek_files();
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
            return Err("还没有图片——请在下方添加图片文件或包含图片的文件夹。".into());
        }
        Ok(files)
    }

    /// First source list's files (for summary text / thumbnails).
    pub fn first_list_count(&self) -> usize {
        self.handler
            .as_ref()
            .map(|h| h.first_list_files().len())
            .unwrap_or(0)
    }

    // ------------------------------------------------------------------
    // Preview rendering
    // ------------------------------------------------------------------

    pub fn mark_preview_dirty(&mut self) {
        // Debounce so dragging sliders does not queue dozens of renders.
        self.preview_due = Some(Instant::now() + Duration::from_millis(120));
    }

    fn start_preview_job(&mut self, ctx: &Context) {
        if self.preview_in_flight {
            return;
        }
        let files = match self.preview_files() {
            Ok(f) => f,
            Err(err) => {
                log::info!("预览: 暂不可用 — {err}");
                self.preview_error = Some(err);
                self.preview_tex = None;
                self.preview_summary.clear();
                self.preview_canvas = (0, 0);
                return;
            }
        };
        self.preview_generation = self.preview_generation.wrapping_add(1);
        let generation = self.preview_generation;
        self.preview_started = Some(Instant::now());
        log::info!(
            "预览: 开始渲染（方案「{}」，模式 {:?}，文件 {:?}）",
            self.profile.name,
            self.profile.effective_kind(),
            files
        );
        let ds = self.engine.ds.clone();
        let profile = self.profile.clone();
        let cache = self.image_cache.clone();
        let tx = self.preview_tx.clone();
        let ctx2 = ctx.clone();
        self.preview_in_flight = true;
        std::thread::spawn(move || {
            let result = {
                let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                engine::render_preview_from_files(
                    &ds,
                    &profile,
                    &files,
                    &mut cache,
                    1400,
                    crate::imaging::Quality::Fast,
                )
            };
            let _ = tx.send(PreviewMsg { generation, result });
            ctx2.request_repaint();
        });
    }

    fn poll_preview(&mut self, ctx: &Context) {
        let mut got_any = false;
        while let Ok(msg) = self.preview_rx.try_recv() {
            got_any = true;
            if msg.generation != self.preview_generation {
                continue; // stale
            }
            self.preview_in_flight = false;
            match msg.result {
                Ok(pr) => {
                    let (w, h) = (pr.image.width() as usize, pr.image.height() as usize);
                    log::info!(
                        "预览: 完成 {}x{}（画布 {}x{}，分组 {}，透视 {:?}），用时 {} ms",
                        w,
                        h,
                        pr.plan.canvas.0,
                        pr.plan.canvas.1,
                        pr.plan.groups.len(),
                        pr.plan.perspective_name,
                        self.preview_started
                            .take()
                            .map(|t| t.elapsed().as_millis())
                            .unwrap_or(0)
                    );
                    if w > 0 && h > 0 {
                        let color = egui::ColorImage::from_rgb([w, h], pr.image.as_raw());
                        self.preview_tex = Some(ctx.load_texture(
                            format!("preview-{}", self.preview_generation),
                            color,
                            TextureOptions::LINEAR,
                        ));
                        self.preview_canvas = pr.plan.canvas;
                        self.preview_summary = describe_plan(&pr.plan);
                        self.preview_error = None;
                    } else {
                        self.preview_error = Some("Preview image was empty.".into());
                        self.preview_tex = None;
                    }
                }
                Err(err) => {
                    log::warn!("预览: 无法生成 — {err}");
                    self.preview_error = Some(err);
                    self.preview_tex = None;
                    self.preview_summary.clear();
                    self.preview_canvas = (0, 0);
                }
            }
        }
        if !got_any && !self.preview_in_flight {
            // Nothing to do.
        }
        // Restart if a change came in while the previous job was running.
        if let Some(due) = self.preview_due {
            if !self.preview_in_flight && Instant::now() >= due {
                self.preview_due = None;
                self.start_preview_job(ctx);
            }
        }
    }

    // ------------------------------------------------------------------
    // Thumbnails
    // ------------------------------------------------------------------

    pub fn request_thumb(&mut self, path: &Path) {
        if self.thumbs.contains_key(path) || self.thumb_pending.contains(path) {
            return;
        }
        if !path.is_file() || !crate::profile::is_supported_image(path) {
            return;
        }
        if self.thumb_pending.len() > 250 {
            return;
        }
        self.thumb_pending.insert(path.to_path_buf());
        let tx = self.thumb_tx.clone();
        let ctx = self.thumb_ctx.clone();
        let path_buf = path.to_path_buf();
        std::thread::spawn(move || {
            let data = (|| -> Option<(u32, u32, Vec<u8>)> {
                let img = crate::imaging::load_image(&path_buf).ok()?;
                let thumb =
                    crate::imaging::resize_cover(&img, 112, 72, crate::imaging::Quality::Fast);
                Some((thumb.width(), thumb.height(), thumb.as_raw().to_vec()))
            })();
            let _ = tx.send(ThumbMsg {
                path: path_buf,
                data,
            });
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    fn poll_thumbs(&mut self, ctx: &Context) {
        while let Ok(msg) = self.thumb_rx.try_recv() {
            self.thumb_pending.remove(&msg.path);
            match msg.data {
                Some((w, h, rgb)) => {
                    let img = egui::ColorImage::from_rgb([w as usize, h as usize], &rgb);
                    let tex = ctx.load_texture(
                        format!("thumb-{}", msg.path.display()),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.thumbs.insert(msg.path, Some(tex));
                }
                None => {
                    self.thumbs.insert(msg.path, None);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Applying
    // ------------------------------------------------------------------

    pub fn apply_now(&mut self) {
        if self.apply_in_flight {
            return;
        }
        self.ensure_handler();
        let files = match self.handler.as_mut() {
            Some(h) => h.next_files(),
            None => Vec::new(),
        };
        if files.is_empty() {
            let msg = "没有可用的壁纸图片，请先添加图片文件或文件夹作为来源。";
            log::warn!("应用: 已取消 — {msg}");
            self.set_status(msg, true);
            return;
        }
        self.start_apply_files(files);
    }

    pub fn start_apply_files(&mut self, files: Vec<PathBuf>) {
        if self.apply_in_flight {
            return;
        }
        self.apply_in_flight = true;
        self.apply_progress = "正在准备…".into();
        log::info!(
            "应用: 开始（方案「{}」，{} 个文件）",
            self.profile.name,
            files.len()
        );
        let engine = self.engine.clone();
        let profile = self.profile.clone();
        let tx = self.apply_tx.clone();
        let ctx = self.thumb_ctx.clone();
        let tx_progress = tx.clone();
        let ctx_progress = ctx.clone();
        std::thread::spawn(move || {
            let opts = ApplyOptions {
                render_only: false,
                keep_canvas: true,
                output_override: None,
                progress: Some(Arc::new(move |stage: String| {
                    let _ = tx_progress.send(ApplyMsg::Progress(stage));
                    if let Some(ctx) = &ctx_progress {
                        ctx.request_repaint();
                    }
                })),
            };
            let result = engine::apply_profile(&engine, &profile, &opts, Some(&files));
            if result.is_ok() {
                profile::write_active_profile(&engine.paths, &profile.name);
            }
            let _ = tx.send(ApplyMsg::Done(result));
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    fn poll_apply(&mut self, ctx: &Context) {
        while let Ok(msg) = self.apply_rx.try_recv() {
            match msg {
                ApplyMsg::Progress(stage) => {
                    log::info!("应用进度: {stage}");
                    self.apply_progress = stage;
                }
                ApplyMsg::Done(result) => {
                    self.apply_in_flight = false;
                    self.apply_progress.clear();
                    match result {
                        Ok(res) => {
                            log::info!(
                                "应用: 成功 — 用时 {} ms，输出 {}，{}",
                                res.elapsed_ms,
                                res.output.display(),
                                res.plan_summary
                            );
                            self.engine.active_profile = Some(self.profile.name.clone());
                            // Show exactly what was set as the preview.
                            if let Some(canvas) = &res.canvas {
                                let (w, h) = (canvas.width() as usize, canvas.height() as usize);
                                let color = egui::ColorImage::from_rgb([w, h], canvas.as_raw());
                                self.preview_generation = self.preview_generation.wrapping_add(1);
                                self.preview_tex = Some(ctx.load_texture(
                                    format!("applied-{}", self.preview_generation),
                                    color,
                                    TextureOptions::LINEAR,
                                ));
                                self.preview_canvas = (canvas.width(), canvas.height());
                                self.preview_error = None;
                            }
                            self.preview_in_flight = false;
                            self.preview_due = None;
                            self.set_status(
                                format!(
                                    "已应用「{}」，用时 {} 毫秒 — {}",
                                    self.profile.name, res.elapsed_ms, res.plan_summary
                                ),
                                false,
                            );
                            if self.slideshow_running && !self.slideshow_paused {
                                self.next_slide_at = Some(
                                    Instant::now()
                                        + Duration::from_secs_f64(self.profile.delay_seconds()),
                                );
                            }
                        }
                        Err(err) => {
                            log::error!("应用: 失败 — {err}");
                            self.set_status(format!("设置壁纸失败：{err}"), true);
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Slideshow
    // ------------------------------------------------------------------

    pub fn toggle_slideshow_running(&mut self) {
        if self.slideshow_running {
            log::info!("轮播: 停止");
            self.slideshow_running = false;
            self.slideshow_paused = false;
            self.next_slide_at = None;
        } else {
            log::info!(
                "轮播: 开始（间隔 {} 秒，顺序 {}）",
                self.profile.delay_seconds(),
                self.profile.sortmode.as_str()
            );
            self.slideshow_running = true;
            self.slideshow_paused = false;
            self.next_slide_at = None;
            self.apply_now();
        }
    }

    pub fn toggle_slideshow_paused(&mut self) {
        if !self.slideshow_running {
            return;
        }
        self.slideshow_paused = !self.slideshow_paused;
        log::info!(
            "轮播: {}",
            if self.slideshow_paused {
                "暂停"
            } else {
                "继续"
            }
        );
        if self.slideshow_paused {
            self.next_slide_at = None;
        } else {
            self.next_slide_at =
                Some(Instant::now() + Duration::from_secs_f64(self.profile.delay_seconds()));
        }
    }

    fn tick_slideshow(&mut self) {
        if !self.slideshow_running || self.slideshow_paused || !self.profile.slideshow {
            return;
        }
        if self.next_slide_at.is_none() {
            // First apply happens immediately; schedule the next change.
            if !self.apply_in_flight {
                self.next_slide_at =
                    Some(Instant::now() + Duration::from_secs_f64(self.profile.delay_seconds()));
            }
            return;
        }
        if let Some(due) = self.next_slide_at
            && Instant::now() >= due
            && !self.apply_in_flight
        {
            self.ensure_handler();
            let files = match self.handler.as_mut() {
                Some(h) => h.next_files(),
                None => Vec::new(),
            };
            if files.is_empty() {
                self.slideshow_running = false;
                self.next_slide_at = None;
                log::warn!("轮播: 停止 — 没有可用图片");
                self.set_status("轮播已停止：没有找到图片。", true);
                return;
            }
            log::info!("轮播: 定时切换 -> {:?}", files);
            self.next_slide_at =
                Some(Instant::now() + Duration::from_secs_f64(self.profile.delay_seconds()));
            self.start_apply_files(files);
        }
    }

    /// Seconds remaining until the next slideshow change, if running.
    pub fn slideshow_remaining(&self) -> Option<f32> {
        if !self.slideshow_running || self.slideshow_paused {
            return None;
        }
        self.next_slide_at
            .map(|t| t.saturating_duration_since(Instant::now()).as_secs_f32())
    }

    // ------------------------------------------------------------------
    // Hotkeys
    // ------------------------------------------------------------------

    fn setup_hotkeys(&mut self) {
        use global_hotkey::GlobalHotKeyManager;
        self.hotkey_error = None;
        if let Some(m) = self.hotkey_manager.take() {
            let _ = m.unregister_all(&self.registered_hotkeys);
            self.registered_hotkeys.clear();
        }
        if !self.engine.settings.use_hotkeys {
            return;
        }
        let manager = match GlobalHotKeyManager::new() {
            Ok(m) => m,
            Err(err) => {
                self.hotkey_error = Some(format!("全局快捷键不可用：{err}"));
                return;
            }
        };
        let mut registered = 0;
        if let Some(hk) = parse_hotkey(self.engine.settings.hk_binding_next.as_deref()) {
            self.hotkey_next_id = hk.id;
            match manager.register(hk.clone()) {
                Ok(()) => {
                    registered += 1;
                    self.registered_hotkeys.push(hk);
                }
                Err(err) => self.hotkey_error = Some(format!("注册快捷键失败：{err}")),
            }
        }
        if let Some(hk) = parse_hotkey(self.engine.settings.hk_binding_pause.as_deref()) {
            self.hotkey_pause_id = hk.id;
            match manager.register(hk.clone()) {
                Ok(()) => {
                    registered += 1;
                    self.registered_hotkeys.push(hk);
                }
                Err(err) => self.hotkey_error = Some(format!("注册快捷键失败：{err}")),
            }
        }
        if let Some(err) = &self.hotkey_error {
            log::warn!("快捷键: {err}");
        } else {
            log::info!(
                "快捷键: 已注册 {} 个（下一张 {}，暂停/继续 {}）",
                registered,
                self.engine
                    .settings
                    .hk_binding_next
                    .as_deref()
                    .unwrap_or("-"),
                self.engine
                    .settings
                    .hk_binding_pause
                    .as_deref()
                    .unwrap_or("-")
            );
        }
        if registered > 0 {
            self.hotkey_manager = Some(manager);
        }
    }

    pub fn restart_hotkeys(&mut self) {
        self.setup_hotkeys();
    }

    fn poll_hotkeys(&mut self) {
        use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state() != HotKeyState::Pressed {
                continue;
            }
            if event.id() == self.hotkey_next_id {
                log::info!("快捷键触发: 下一张壁纸");
                self.apply_now();
            } else if event.id() == self.hotkey_pause_id {
                log::info!("快捷键触发: 暂停/继续轮播");
                self.toggle_slideshow_paused();
            }
        }
    }

    // ------------------------------------------------------------------
    // Layout persistence
    // ------------------------------------------------------------------

    fn maybe_save_layout(&mut self) {
        if self.engine.ds.state == self.last_saved_layout {
            self.layout_dirty_since = None;
            return;
        }
        let now = Instant::now();
        let since = *self.layout_dirty_since.get_or_insert(now);
        if now.duration_since(since) >= Duration::from_millis(400) {
            self.engine.save_layout();
            let offsets: Vec<(f64, f64)> = self
                .engine
                .ds
                .displays
                .iter()
                .map(|d| d.ppi_norm_offset)
                .collect();
            log::info!(
                "保存布局: 显示器 {} 台，手动偏移={:?}，边框(mm)={:?}，对角线覆盖={:?}，透视启用={} 默认预设={:?}",
                self.engine.ds.num_displays(),
                if self.engine.ds.state.offsets.is_some() {
                    Some(offsets)
                } else {
                    None
                },
                self.engine.ds.state.bezels_mm,
                self.engine.ds.state.diagonals_inches,
                self.engine.ds.state.use_perspective,
                self.engine.ds.state.default_perspective
            );
            self.last_saved_layout = self.engine.ds.state.clone();
            self.layout_dirty_since = None;
        }
    }

    pub fn rebuild_ds(&mut self) {
        self.engine.ds.rebuild();
        self.mark_preview_dirty();
    }

    // ------------------------------------------------------------------
    // Frame
    // ------------------------------------------------------------------

    pub fn logic_tick(&mut self, ctx: &Context) {
        self.poll_hotkeys();
        self.poll_preview(ctx);
        self.poll_thumbs(ctx);
        self.poll_apply(ctx);
        self.tick_slideshow();
        self.maybe_save_layout();

        // Keep repainting when something is in motion.
        let needs_repaint = self.apply_in_flight
            || self.preview_in_flight
            || self.preview_due.is_some()
            || (self.slideshow_running && !self.slideshow_paused)
            || self.slideshow_remaining().is_some();
        if needs_repaint {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

pub fn describe_plan(plan: &RenderPlan) -> String {
    let kind = match plan.kind {
        crate::profile::EffectiveKind::Simple => "单张图片铺满".to_string(),
        crate::profile::EffectiveKind::Advanced => {
            let mut s = format!("高级拼接 · {} 个分区", plan.groups.len());
            if let Some(name) = &plan.perspective_name {
                s.push_str(&format!(" · 透视「{name}」"));
            }
            s
        }
        crate::profile::EffectiveKind::Multi => format!("{} 台显示器各一张", plan.groups.len()),
    };
    format!("{} × {}   ·   {}", plan.canvas.0, plan.canvas.1, kind)
}

fn load_prefs(engine: &Engine) -> GuiPrefs {
    let path = engine.paths.config_dir.join("gui_prefs.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => GuiPrefs::default(),
    }
}

/// Parse bindings like `control+super+shift+w` into a `HotKey`.
fn parse_hotkey(binding: Option<&str>) -> Option<global_hotkey::hotkey::HotKey> {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    let binding = binding?.trim();
    if binding.is_empty() {
        return None;
    }
    let mut mods = Modifiers::empty();
    let mut code: Option<Code> = None;
    for raw in binding.split('+') {
        let token = raw.trim().to_ascii_lowercase();
        match token.as_str() {
            "control" | "ctrl" | "cmdorctrl" | "commandorcontrol" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "alt" | "option" => mods |= Modifiers::ALT,
            "super" | "win" | "meta" | "command" | "cmd" => mods |= Modifiers::META,
            "" => {}
            other => {
                let parsed = parse_key(other);
                if let Some(c) = parsed {
                    code = Some(c);
                }
            }
        }
    }
    let code = code?;
    Some(HotKey::new(Some(mods), code))
}

fn parse_key(token: &str) -> Option<global_hotkey::hotkey::Code> {
    use global_hotkey::hotkey::Code;
    let t = token.to_ascii_lowercase();
    let simple = match t.as_str() {
        "space" => Some(Code::Space),
        "enter" | "return" => Some(Code::Enter),
        "tab" => Some(Code::Tab),
        "escape" | "esc" => Some(Code::Escape),
        "backspace" => Some(Code::Backspace),
        "delete" | "del" => Some(Code::Delete),
        "insert" | "ins" => Some(Code::Insert),
        "home" => Some(Code::Home),
        "end" => Some(Code::End),
        "pageup" => Some(Code::PageUp),
        "pagedown" => Some(Code::PageDown),
        "up" => Some(Code::ArrowUp),
        "down" => Some(Code::ArrowDown),
        "left" => Some(Code::ArrowLeft),
        "right" => Some(Code::ArrowRight),
        "minus" => Some(Code::Minus),
        "equal" | "equals" => Some(Code::Equal),
        "comma" => Some(Code::Comma),
        "period" => Some(Code::Period),
        "slash" => Some(Code::Slash),
        "backslash" => Some(Code::Backslash),
        "semicolon" => Some(Code::Semicolon),
        "quote" => Some(Code::Quote),
        "backquote" => Some(Code::Backquote),
        "bracketleft" => Some(Code::BracketLeft),
        "bracketright" => Some(Code::BracketRight),
        _ => None,
    };
    if simple.is_some() {
        return simple;
    }
    // Function keys: f1..f24
    if let Some(rest) = t.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u8>() {
            return match n {
                1 => Some(Code::F1),
                2 => Some(Code::F2),
                3 => Some(Code::F3),
                4 => Some(Code::F4),
                5 => Some(Code::F5),
                6 => Some(Code::F6),
                7 => Some(Code::F7),
                8 => Some(Code::F8),
                9 => Some(Code::F9),
                10 => Some(Code::F10),
                11 => Some(Code::F11),
                12 => Some(Code::F12),
                _ => None,
            };
        }
    }
    if t.len() == 1 {
        let c = t.chars().next().unwrap();
        if c.is_ascii_alphabetic() {
            return letter_code(c.to_ascii_uppercase());
        }
        if c.is_ascii_digit() {
            return digit_code(c);
        }
    }
    None
}

fn letter_code(c: char) -> Option<global_hotkey::hotkey::Code> {
    use global_hotkey::hotkey::Code;
    Some(match c {
        'A' => Code::KeyA,
        'B' => Code::KeyB,
        'C' => Code::KeyC,
        'D' => Code::KeyD,
        'E' => Code::KeyE,
        'F' => Code::KeyF,
        'G' => Code::KeyG,
        'H' => Code::KeyH,
        'I' => Code::KeyI,
        'J' => Code::KeyJ,
        'K' => Code::KeyK,
        'L' => Code::KeyL,
        'M' => Code::KeyM,
        'N' => Code::KeyN,
        'O' => Code::KeyO,
        'P' => Code::KeyP,
        'Q' => Code::KeyQ,
        'R' => Code::KeyR,
        'S' => Code::KeyS,
        'T' => Code::KeyT,
        'U' => Code::KeyU,
        'V' => Code::KeyV,
        'W' => Code::KeyW,
        'X' => Code::KeyX,
        'Y' => Code::KeyY,
        'Z' => Code::KeyZ,
        _ => return None,
    })
}

fn digit_code(c: char) -> Option<global_hotkey::hotkey::Code> {
    use global_hotkey::hotkey::Code;
    Some(match c {
        '0' => Code::Digit0,
        '1' => Code::Digit1,
        '2' => Code::Digit2,
        '3' => Code::Digit3,
        '4' => Code::Digit4,
        '5' => Code::Digit5,
        '6' => Code::Digit6,
        '7' => Code::Digit7,
        '8' => Code::Digit8,
        '9' => Code::Digit9,
        _ => return None,
    })
}
