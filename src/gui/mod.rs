//! Graphical user interface (egui / eframe).

mod app;
mod filepicker;
mod pages;
mod theme;
mod widgets;

use std::sync::Arc;

pub use app::SuperpaperApp;

use crate::engine::Engine;

pub fn run(engine: Option<Engine>, profile: Option<String>) -> Result<(), String> {
    let engine = engine.unwrap_or_else(Engine::load);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Superpaper")
            .with_app_id("superpaper")
            .with_inner_size([1220.0, 840.0])
            .with_min_inner_size([1020.0, 700.0])
            .with_icon(Arc::new(build_icon())),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Superpaper",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(app::SuperpaperApp::new(cc, engine, profile)))
        }),
    )
    .map_err(|e| format!("无法启动图形界面：{e}"))
}

fn build_icon() -> egui::IconData {
    let size = 64u32;
    egui::IconData {
        rgba: widgets::app_icon_rgba(size),
        width: size,
        height: size,
    }
}

/// 内置的中文字体作为回退字体，保证在没有安装中文字体的系统上界面也能正常显示。
fn setup_fonts(ctx: &egui::Context) {
    const CJK_FONT: &[u8] = include_bytes!("../../assets/fonts/DroidSansFallbackFull.ttf");
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "cjk-fallback".to_string(),
        Arc::new(egui::FontData::from_static(CJK_FONT)),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.push("cjk-fallback".to_string());
        }
    }
    ctx.set_fonts(fonts);
}
