//! 界面布局：侧边栏、顶栏、各个页面与对话框。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Align, Color32, Context, Layout, RichText, Ui, vec2};

use super::app::{Page, SuperpaperApp};
use super::filepicker::{FilePicker, PickerPurpose, PickerResult, default_picker_dir};
use super::theme::{Palette, mix};
use super::widgets::{
    IconKind, badge, card_title, danger_button, draw_icon, full_card, icon_button, layout_canvas,
    nav_item, placeholder_box, primary_button, secondary_button, segmented, short_path, soft_frame,
    toggle_switch, truncate,
};
use crate::profile::{self, SortMode, SpanMode};
use crate::wallpaper;

struct SourceList {
    index: usize,
    title: String,
    detail: String,
}

impl SuperpaperApp {
    fn source_lists(&self) -> Vec<SourceList> {
        let n = self.engine.ds.num_displays();
        match self.profile.effective_kind() {
            profile::EffectiveKind::Simple => vec![SourceList {
                index: 0,
                title: "图片".into(),
                detail: "一张图片铺满整个桌面".into(),
            }],
            profile::EffectiveKind::Multi => (0..n)
                .map(|i| {
                    let d = &self.engine.ds.displays[i];
                    SourceList {
                        index: i,
                        title: format!("显示器 {}", i + 1),
                        detail: format!("{}  ·  {}×{}", d.name, d.resolution.0, d.resolution.1),
                    }
                })
                .collect(),
            profile::EffectiveKind::Advanced => match &self.profile.spangroups {
                Some(gs) if !gs.is_empty() => {
                    let groups = self.effective_groups();
                    groups
                        .iter()
                        .enumerate()
                        .map(|(k, g)| SourceList {
                            index: k,
                            title: format!("拼接区域 {}", k + 1),
                            detail: format!(
                                "包含显示器 {}",
                                g.iter()
                                    .map(|i| (i + 1).to_string())
                                    .collect::<Vec<_>>()
                                    .join("、")
                            ),
                        })
                        .collect()
                }
                _ => vec![SourceList {
                    index: 0,
                    title: "图片".into(),
                    detail: "一张图片按校正参数铺满所有显示器".into(),
                }],
            },
        }
    }

    /// 归一化后的拼接分组：每台显示器恰好属于一个分组，按最小成员编号排序。
    pub fn effective_groups(&self) -> Vec<Vec<usize>> {
        let n = self.engine.ds.num_displays();
        let mut merged: Vec<Vec<usize>> = Vec::new();
        for g in self.profile.spangroups.iter().flatten() {
            let mut members: Vec<usize> = g
                .iter()
                .copied()
                .filter(|&i| i < n)
                .filter(|i| !merged.iter().any(|m| m.contains(i)))
                .collect();
            members.sort_unstable();
            members.dedup();
            if !members.is_empty() {
                merged.push(members);
            }
        }
        if merged.is_empty() {
            return vec![(0..n).collect()];
        }
        for i in 0..n {
            if !merged.iter().any(|m| m.contains(&i)) {
                merged.push(vec![i]);
            }
        }
        merged.sort_by_key(|m| m[0]);
        merged
    }

    fn set_display_group(&mut self, display: usize, target: usize) {
        let mut groups = self.effective_groups();
        for g in &mut groups {
            g.retain(|&i| i != display);
        }
        while groups.len() <= target {
            groups.push(Vec::new());
        }
        groups[target].push(display);
        groups.retain(|g| !g.is_empty());
        for g in &mut groups {
            g.sort_unstable();
        }
        groups.sort_by_key(|g| g[0]);
        if groups.len() <= 1 {
            self.profile.spangroups = None;
        } else {
            self.profile.spangroups = Some(groups);
        }
        self.handler = None;
        self.handler_key = None;
        self.mark_preview_dirty();
    }

    pub fn add_source_paths(&mut self, list: usize, paths: Vec<PathBuf>) {
        if self.profile.paths.len() <= list {
            self.profile.paths.resize(list + 1, Vec::new());
        }
        let mut added = 0;
        for p in paths {
            if !self.profile.paths[list].contains(&p) {
                log::info!("添加来源: 列表 {} <- {}", list + 1, p.display());
                self.profile.paths[list].push(p);
                added += 1;
            }
        }
        if added == 0 {
            log::info!("添加来源: 列表 {} 没有新增条目", list + 1);
        }
        self.handler = None;
        self.handler_key = None;
        self.mark_preview_dirty();
    }

    fn remove_source_path(&mut self, list: usize, idx: usize) {
        if let Some(list_ref) = self.profile.paths.get_mut(list)
            && idx < list_ref.len()
        {
            let removed = list_ref.remove(idx);
            log::info!("移除来源: 列表 {} <- {}", list + 1, removed.display());
        }
        self.handler = None;
        self.handler_key = None;
        self.mark_preview_dirty();
    }

    pub fn open_picker(&mut self, purpose: PickerPurpose) {
        let start = default_picker_dir(&self.engine.settings.browse_default_dir);
        log::info!(
            "打开文件选择器: {:?}，起始目录 {}",
            purpose,
            start.display()
        );
        self.picker = Some(FilePicker::new(purpose, start));
    }

    fn add_images(&mut self, list: usize) {
        self.open_picker(PickerPurpose::AddImages { list });
    }

    fn add_folder(&mut self, list: usize) {
        self.open_picker(PickerPurpose::AddFolder { list });
    }

    fn on_layout_state_changed(&mut self) {
        self.rebuild_ds();
    }
}

// ===========================================================================
// 根框架
// ===========================================================================

impl eframe::App for SuperpaperApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // 窗口重新获得焦点时自动刷新显示器（支持热插拔）。
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_focused {
            let before = self.engine.ds.signature();
            self.engine.reload_monitors();
            if self.engine.ds.signature() != before {
                self.last_saved_layout = self.engine.ds.state.clone();
                self.mark_preview_dirty();
            }
        }
        self.was_focused = focused;

        self.logic_tick(&ctx);
        let p = self.palette;

        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(218.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(12, 14)),
            )
            .show(ui, |ui| {
                self.sidebar(ui, p);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(p.bg).inner_margin(egui::Margin {
                left: 24,
                right: 24,
                top: 16,
                bottom: 0,
            }))
            .show(ui, |ui| {
                self.topbar(ui, p);
                ui.add_space(4.0);
                self.status_banner(ui, p);
                egui::ScrollArea::vertical()
                    .id_salt("page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(4.0);
                        match self.page {
                            Page::Wallpaper => self.page_wallpaper(ui, p),
                            Page::Layout => self.page_layout(ui, p),
                            Page::Perspective => self.page_perspective(ui, p),
                            Page::Settings => self.page_settings(ui, p),
                            Page::Help => self.page_help(ui, p),
                        }
                        ui.add_space(24.0);
                    });
            });

        self.dialogs(&ctx, p);
    }
}

impl SuperpaperApp {
    fn sidebar(&mut self, ui: &mut Ui, p: Palette) {
        // 品牌栏
        ui.horizontal(|ui| {
            if let Some(tex) = &self.icon_tex {
                ui.add(
                    egui::Image::from_texture(egui::load::SizedTexture::new(
                        tex.id(),
                        vec2(34.0, 34.0),
                    ))
                    .corner_radius(9),
                );
            }
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(
                    RichText::new("Superpaper")
                        .size(17.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .size(11.0)
                        .color(p.faint),
                );
            });
        });
        ui.add_space(18.0);
        ui.label(RichText::new("工作区").size(10.5).strong().color(p.faint));
        ui.add_space(2.0);
        let items = [
            (Page::Wallpaper, IconKind::Wallpaper, "壁纸"),
            (Page::Layout, IconKind::Monitors, "显示器与布局"),
            (Page::Perspective, IconKind::Perspective, "透视校正"),
            (Page::Settings, IconKind::Settings, "设置"),
            (Page::Help, IconKind::Help, "帮助与关于"),
        ];
        for (page, icon, label) in items {
            if nav_item(ui, icon, label, self.page == page, &p).clicked() && self.page != page {
                self.page = page;
                log::info!("切换页面 -> {}", label);
            }
            ui.add_space(2.0);
        }

        // 底部区域
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.add_space(2.0);
            ui.label(
                RichText::new("Rust 版  ·  MIT 许可证")
                    .size(10.5)
                    .color(p.faint),
            );
            ui.add_space(6.0);
            let desktop = self.engine.desktop();
            ui.horizontal(|ui| {
                let dot = ui
                    .allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover())
                    .0;
                ui.painter().circle_filled(dot.center(), 3.5, p.success);
                ui.label(
                    RichText::new(format!(
                        "{}  ·  {} 台显示器",
                        desktop.label(),
                        self.engine.ds.num_displays()
                    ))
                    .size(11.5)
                    .color(p.muted),
                );
            });
            ui.add_space(6.0);
            let theme_label = if self.dark {
                "切换到浅色模式"
            } else {
                "切换到深色模式"
            };
            let resp = ui.add(
                egui::Button::new(RichText::new(theme_label).size(12.5).color(p.muted))
                    .frame(false)
                    .min_size(vec2(ui.available_width(), 28.0)),
            );
            if resp.clicked() {
                let dark = !self.dark;
                let ctx = ui.ctx().clone();
                self.set_dark(&ctx, dark);
                log::info!("切换主题: {}", if dark { "深色" } else { "浅色" });
            }
            ui.separator();
        });
    }

    fn topbar(&mut self, ui: &mut Ui, p: Palette) {
        let title = match self.page {
            Page::Wallpaper => "壁纸",
            Page::Layout => "显示器与布局",
            Page::Perspective => "透视校正",
            Page::Settings => "设置",
            Page::Help => "帮助与关于",
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(24.0).strong().color(p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.apply_in_flight {
                    ui.add(egui::Spinner::new().size(16.0));
                    ui.label(RichText::new("正在应用…").color(p.muted));
                } else {
                    let btn = egui::Button::new(
                        RichText::new("立即应用")
                            .size(14.0)
                            .strong()
                            .color(p.on_accent),
                    )
                    .fill(p.accent)
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(10)
                    .min_size(vec2(112.0, 36.0));
                    if ui
                        .add(btn)
                        .on_hover_text("根据当前设置合成壁纸并设置为桌面背景")
                        .clicked()
                    {
                        log::info!("用户点击「立即应用」");
                        self.apply_now();
                    }
                }
                ui.add_space(4.0);
                if self.slideshow_running {
                    let label = if self.slideshow_paused {
                        "继续"
                    } else {
                        "暂停"
                    };
                    if secondary_button(ui, label).clicked() {
                        self.toggle_slideshow_paused();
                    }
                }
                let dirty = self.profile_dirty();
                let name = truncate(&self.profile.name, 20);
                let chip_color = if dirty { p.warning } else { p.muted };
                let prefix = if dirty { "● " } else { "" };
                ui.label(
                    RichText::new(format!("{prefix}{name}"))
                        .size(12.5)
                        .color(chip_color),
                )
                .on_hover_text(if dirty {
                    "当前配置方案有未保存的修改"
                } else {
                    "当前配置方案"
                });
            });
        });
        ui.add_space(2.0);
    }

    fn status_banner(&mut self, ui: &mut Ui, p: Palette) {
        if self.apply_in_flight {
            soft_frame(&p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(
                        RichText::new(if self.apply_progress.is_empty() {
                            "正在处理…"
                        } else {
                            self.apply_progress.as_str()
                        })
                        .size(12.5)
                        .color(p.text),
                    );
                });
            });
            ui.add_space(6.0);
            return;
        }
        let Some(status) = &self.status else { return };
        let age = status.at.elapsed();
        if !(status.error || age < Duration::from_secs(12)) {
            return;
        }
        let fg = if status.error { p.danger } else { p.success };
        let bg = mix(p.card_soft, fg, 0.12);
        let mut dismiss = false;
        egui::Frame::NONE
            .fill(bg)
            .corner_radius(9)
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&status.text).size(12.5).color(fg));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, "×", "关闭提示").clicked() {
                            dismiss = true;
                        }
                    });
                });
            });
        if dismiss {
            self.status = None;
        }
        ui.add_space(6.0);
    }

    // ==================================================================
    // 壁纸页面
    // ==================================================================

    fn page_wallpaper(&mut self, ui: &mut Ui, p: Palette) {
        let n_displays = self.engine.ds.num_displays();

        // 多屏时提示物理尺寸检测失败的显示器
        let failed: Vec<usize> = self
            .engine
            .ds
            .displays
            .iter()
            .enumerate()
            .filter(|(_, d)| d.phys_size_failed)
            .map(|(i, _)| i)
            .collect();
        if n_displays > 1
            && !failed.is_empty()
            && self.profile.effective_kind() == profile::EffectiveKind::Advanced
        {
            let names = failed
                .iter()
                .map(|i| format!("{}（{}）", i + 1, self.engine.ds.displays[*i].name))
                .collect::<Vec<_>>()
                .join("、");
            egui::Frame::NONE
                .fill(mix(p.card_soft, p.warning, 0.14))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "未能检测到显示器 {names} 的物理尺寸，暂按 23 英寸估算。请到「显示器与布局」中填写真实对角线尺寸，以便正确进行像素密度校正。"
                            ))
                            .size(12.5)
                            .color(p.warning),
                        );
                    });
                });
            ui.add_space(10.0);
        }

        // --- 配置方案卡片 ---------------------------------------------
        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("配置方案").size(14.0).strong().color(p.text));
                let current_label = if self.new_profile_name.is_some() {
                    format!("{}（未保存）", self.profile.name)
                } else {
                    self.profile.name.clone()
                };
                egui::ComboBox::from_id_salt("profile_combo")
                    .width(200.0)
                    .selected_text(current_label)
                    .show_ui(ui, |ui| {
                        let names = self.profiles.clone();
                        for name in names {
                            let selected =
                                self.new_profile_name.is_none() && name == self.profile.name;
                            if ui.selectable_label(selected, &name).clicked() && !selected {
                                self.select_profile(&name);
                            }
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile.name)
                        .desired_width(170.0)
                        .hint_text("配置方案名称"),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, "删除").clicked() {
                        self.confirm_delete_profile = Some(self.profile.name.clone());
                    }
                    let can_save = self.profile_dirty() || self.new_profile_name.is_some();
                    if ui
                        .add_enabled(
                            can_save,
                            egui::Button::new("保存").min_size(vec2(72.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.save_profile();
                    }
                    if secondary_button(ui, "新建").clicked() {
                        self.new_profile();
                    }
                });
            });
            if self.profile_dirty() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("当前配置方案有未保存的修改，点击「保存」即可保留。")
                        .size(12.0)
                        .color(p.warning),
                );
            }
        });
        ui.add_space(12.0);

        // --- 铺展模式 + 预览 ------------------------------------------
        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                let idx = match self.profile.spanmode {
                    SpanMode::Single => 0,
                    SpanMode::Advanced => 1,
                    SpanMode::Multi => 2,
                };
                if let Some(sel) = segmented(ui, &["单张图片", "高级拼接", "每屏一张"], idx, &p)
                {
                    self.profile.spanmode = match sel {
                        0 => SpanMode::Single,
                        1 => SpanMode::Advanced,
                        _ => SpanMode::Multi,
                    };
                    self.handler = None;
                    self.handler_key = None;
                    self.mark_preview_dirty();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(rem) = self.slideshow_remaining() {
                        badge(
                            ui,
                            &format!("{:.0} 秒后切换", rem.ceil()),
                            p.accent,
                            mix(p.card_soft, p.accent, 0.16),
                        );
                    }
                });
            });
            ui.add_space(2.0);
            let desc = match self.profile.spanmode {
                SpanMode::Single => "一张图片拉伸铺满整个桌面，最简单。",
                SpanMode::Advanced => {
                    "一张图片按像素密度、边框、偏移与透视校正铺到显示器上；多屏时效果最佳，可在下方与「显示器与布局」中细调。"
                }
                SpanMode::Multi => "每台显示器各显示一张图片。",
            };
            ui.label(RichText::new(desc).size(12.5).color(p.muted));
            if n_displays == 1 && self.profile.spanmode == SpanMode::Advanced {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("当前只检测到 1 台显示器，高级拼接与多屏布局选项会在连接第二台显示器后自动启用。")
                        .size(12.0)
                        .color(p.faint),
                );
            }
            ui.add_space(10.0);

            // 预览
            if let Some(tex) = self.preview_tex.clone() {
                let tex_size = tex.resolution_vec2();
                let aspect = if tex_size.y > 0.0 {
                    tex_size.x / tex_size.y
                } else {
                    16.0 / 9.0
                };
                let avail_w = ui.available_width();
                let max_h = 330.0f32;
                let mut w = avail_w - 14.0;
                let mut h = w / aspect;
                if h > max_h {
                    h = max_h;
                    w = h * aspect;
                }
                ui.vertical_centered(|ui| {
                    egui::Frame::NONE
                        .fill(p.preview_bg)
                        .corner_radius(12)
                        .stroke(egui::Stroke::new(1.0, p.card_border))
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Image::from_texture(egui::load::SizedTexture::new(
                                    tex.id(),
                                    vec2(w, h),
                                ))
                                .corner_radius(8),
                            );
                        });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if self.preview_summary.is_empty() {
                            "预览"
                        } else {
                            self.preview_summary.as_str()
                        })
                        .size(12.0)
                        .color(p.muted),
                    );
                    if self.preview_in_flight || self.preview_due.is_some() {
                        ui.add(egui::Spinner::new().size(11.0));
                    }
                });
            } else if let Some(err) = &self.preview_error {
                placeholder_box(ui, 150.0, "暂时没有可预览的内容", err, &p);
            } else {
                let msg = if self.preview_in_flight {
                    "正在渲染预览…"
                } else {
                    "正在准备预览…"
                };
                placeholder_box(ui, 150.0, msg, "", &p);
            }
        });
        ui.add_space(12.0);

        // --- 图片来源卡片 ---------------------------------------------
        let lists = self.source_lists();
        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("图片来源").size(16.0).strong().color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if lists.len() == 1 {
                        if secondary_button(ui, "添加文件夹…").clicked() {
                            self.add_folder(lists[0].index);
                        }
                        if secondary_button(ui, "添加图片…").clicked() {
                            self.add_images(lists[0].index);
                        }
                    }
                });
            });
            ui.label(
                RichText::new(format!(
                    "可以添加图片文件或整个文件夹（不递归子文件夹）。支持 {}。",
                    profile::SUPPORTED_EXTENSIONS.join(" ")
                ))
                .size(12.0)
                .color(p.muted),
            );
            ui.add_space(8.0);

            for list in &lists {
                if lists.len() > 1 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&list.title).size(13.5).strong().color(p.text));
                        ui.label(RichText::new(&list.detail).size(12.0).color(p.muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if secondary_button(ui, "添加文件夹…").clicked() {
                                self.add_folder(list.index);
                            }
                            if secondary_button(ui, "添加图片…").clicked() {
                                self.add_images(list.index);
                            }
                        });
                    });
                }

                let paths: Vec<PathBuf> = self
                    .profile
                    .paths
                    .get(list.index)
                    .cloned()
                    .unwrap_or_default();
                soft_frame(&p).show(ui, |ui| {
                    if paths.is_empty() {
                        ui.add_space(6.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("这里还没有图片").size(13.5).color(p.muted));
                            ui.label(
                                RichText::new("添加几张图片，或者选一个存放壁纸的文件夹。")
                                    .size(12.0)
                                    .color(p.faint),
                            );
                            ui.add_space(4.0);
                        });
                        ui.add_space(4.0);
                    }
                    let mut remove: Option<usize> = None;
                    for (idx, path) in paths.iter().enumerate() {
                        let is_dir = path.is_dir();
                        if !is_dir {
                            self.request_thumb(path);
                        }
                        ui.horizontal(|ui| {
                            let (thumb_rect, _) =
                                ui.allocate_exact_size(vec2(56.0, 36.0), egui::Sense::hover());
                            let painter = ui.painter_at(thumb_rect);
                            if is_dir {
                                painter.rect_filled(
                                    thumb_rect,
                                    6,
                                    mix(p.card_soft, p.accent, 0.18),
                                );
                                draw_icon(
                                    &painter,
                                    thumb_rect.center(),
                                    19.0,
                                    IconKind::Wallpaper,
                                    p.accent,
                                );
                            } else if let Some(Some(tex)) = self.thumbs.get(path) {
                                painter.image(
                                    tex.id(),
                                    thumb_rect,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    Color32::WHITE,
                                );
                            } else {
                                painter.rect_filled(thumb_rect, 6, p.card);
                                painter.rect_stroke(
                                    thumb_rect,
                                    6,
                                    egui::Stroke::new(1.0, p.card_border),
                                    egui::StrokeKind::Inside,
                                );
                                draw_icon(
                                    &painter,
                                    thumb_rect.center(),
                                    17.0,
                                    IconKind::Wallpaper,
                                    p.faint,
                                );
                            }
                            ui.vertical(|ui| {
                                ui.add_space(1.0);
                                ui.label(
                                    RichText::new(if is_dir {
                                        format!("{}/", truncate(&short_path(path), 40))
                                    } else {
                                        truncate(&short_path(path), 40)
                                    })
                                    .size(13.5)
                                    .color(p.text),
                                );
                                ui.label(
                                    RichText::new(truncate(&path.display().to_string(), 60))
                                        .size(11.0)
                                        .color(p.faint),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(ui, "×", "移除来源").clicked() {
                                    remove = Some(idx);
                                }
                                if is_dir {
                                    badge(ui, "文件夹", p.muted, p.card);
                                }
                            });
                        });
                        ui.add_space(2.0);
                    }
                    if let Some(idx) = remove {
                        self.remove_source_path(list.index, idx);
                    }
                });
                ui.add_space(8.0);
            }
        });
        ui.add_space(12.0);

        // --- 幻灯片轮播卡片 -------------------------------------------
        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                let mut enabled = self.profile.slideshow;
                if toggle_switch(ui, &mut enabled, &p).changed() {
                    self.profile.slideshow = enabled;
                    if !enabled && self.slideshow_running {
                        self.toggle_slideshow_running();
                    }
                    self.mark_preview_dirty();
                }
                ui.label(
                    RichText::new("幻灯片轮播")
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new("按设定的时间自动切换来源中的图片")
                        .size(12.0)
                        .color(p.muted),
                );
            });
            if self.profile.slideshow {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("切换间隔").size(13.0).color(p.muted));
                    let mut delay = self.profile.delay_seconds();
                    if ui
                        .add(
                            egui::DragValue::new(&mut delay)
                                .speed(5.0)
                                .range(5.0..=86400.0)
                                .suffix(" 秒"),
                        )
                        .changed()
                    {
                        self.profile.delay = vec![delay];
                        if self.slideshow_running && !self.slideshow_paused {
                            self.next_slide_at =
                                Some(Instant::now() + Duration::from_secs_f64(delay));
                        }
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new("顺序").size(13.0).color(p.muted));
                    egui::ComboBox::from_id_salt("sortmode_combo")
                        .width(150.0)
                        .selected_text(self.profile.sortmode.label())
                        .show_ui(ui, |ui| {
                            for mode in [
                                SortMode::Shuffle,
                                SortMode::Alphabetical,
                                SortMode::DateSeededShuffle,
                            ] {
                                if ui
                                    .selectable_value(
                                        &mut self.profile.sortmode,
                                        mode,
                                        mode.label(),
                                    )
                                    .changed()
                                {
                                    self.handler = None;
                                    self.handler_key = None;
                                    self.mark_preview_dirty();
                                }
                            }
                        });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if self.slideshow_running {
                        let pause_label = if self.slideshow_paused {
                            "继续"
                        } else {
                            "暂停"
                        };
                        if secondary_button(ui, pause_label).clicked() {
                            self.toggle_slideshow_paused();
                        }
                        if secondary_button(ui, "停止").clicked() {
                            self.toggle_slideshow_running();
                        }
                        if !self.slideshow_paused {
                            ui.add(egui::Spinner::new().size(13.0));
                        }
                        let state = if self.slideshow_paused {
                            "已暂停".to_string()
                        } else if let Some(rem) = self.slideshow_remaining() {
                            format!("轮播中 · {:.0} 秒后切换", rem.ceil())
                        } else {
                            "轮播中".to_string()
                        };
                        ui.label(RichText::new(state).size(12.5).color(p.accent));
                    } else if secondary_button(ui, "开始轮播").clicked() {
                        self.toggle_slideshow_running();
                    }
                    if secondary_button(ui, "切换下一张").clicked() {
                        self.apply_now();
                    }
                    ui.label(
                        RichText::new(format!("共 {} 张图片", self.first_list_count()))
                            .size(12.0)
                            .color(p.faint),
                    );
                });
                if self.engine.settings.use_hotkeys {
                    let next = self
                        .engine
                        .settings
                        .hk_binding_next
                        .clone()
                        .unwrap_or_default();
                    let pause = self
                        .engine
                        .settings
                        .hk_binding_pause
                        .clone()
                        .unwrap_or_default();
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!(
                            "快捷键： {next} 切换下一张   ·   {pause} 暂停 / 继续"
                        ))
                        .size(11.5)
                        .color(p.faint),
                    );
                }
            }
        });
        ui.add_space(12.0);

        // --- 高级选项（仅多屏 + 高级拼接时显示） ----------------------
        if self.profile.spanmode == SpanMode::Advanced && n_displays > 1 {
            self.ui_advanced_options(ui, p);
        }
    }

    fn ui_advanced_options(&mut self, ui: &mut Ui, p: Palette) {
        let n = self.engine.ds.num_displays();
        full_card(ui, &p, |ui| {
            card_title(
                ui,
                "高级拼接选项",
                Some("校正参数根据显示器布局自动计算，可在「显示器与布局」中细调。"),
                &p,
            );

            // 透视预设
            ui.horizontal(|ui| {
                ui.label(RichText::new("透视预设").size(13.0).color(p.muted));
                let presets: Vec<String> = self.engine.ds.state.presets.keys().cloned().collect();
                let label = if self.profile.perspective == "default" {
                    match &self.engine.ds.state.default_perspective {
                        Some(d) => format!("默认（{d}）"),
                        None => "默认（未设置）".to_string(),
                    }
                } else if self.profile.perspective == "disabled" {
                    "已禁用".to_string()
                } else {
                    self.profile.perspective.clone()
                };
                egui::ComboBox::from_id_salt("profile_perspective")
                    .width(200.0)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut self.profile.perspective,
                                "default".to_string(),
                                "默认",
                            )
                            .changed()
                        {
                            self.mark_preview_dirty();
                        }
                        for name in &presets {
                            if ui
                                .selectable_value(&mut self.profile.perspective, name.clone(), name)
                                .changed()
                            {
                                self.mark_preview_dirty();
                            }
                        }
                        if ui
                            .selectable_value(
                                &mut self.profile.perspective,
                                "disabled".to_string(),
                                "已禁用",
                            )
                            .changed()
                        {
                            self.mark_preview_dirty();
                        }
                    });
                if self.profile.perspective != "disabled" && !self.engine.ds.state.use_perspective {
                    ui.label(
                        RichText::new("当前布局尚未启用透视校正。")
                            .size(12.0)
                            .color(p.warning),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, "编辑透视 →").clicked() {
                        self.page = Page::Perspective;
                    }
                });
            });
            ui.add_space(8.0);

            // 拼接分区
            let mut use_groups = self.profile.spangroups.is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut use_groups, "使用多个拼接区域").changed() {
                    if use_groups {
                        self.profile.spangroups = Some((0..n).map(|i| vec![i]).collect());
                    } else {
                        self.profile.spangroups = None;
                    }
                    self.handler = None;
                    self.handler_key = None;
                    self.mark_preview_dirty();
                }
                ui.label(
                    RichText::new("每个拼接区域各用一张图片，在该区域内的显示器之间拼接。")
                        .size(12.0)
                        .color(p.muted),
                );
            });
            if use_groups {
                let groups = self.effective_groups();
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for i in 0..n {
                        let current = groups.iter().position(|g| g.contains(&i)).unwrap_or(0);
                        ui.label(
                            RichText::new(format!("显示器 {}：", i + 1))
                                .size(12.5)
                                .color(p.muted),
                        );
                        let mut chosen = current;
                        egui::ComboBox::from_id_salt(("group_combo", i))
                            .width(84.0)
                            .selected_text(format!("区域 {}", current + 1))
                            .show_ui(ui, |ui| {
                                for g in 0..groups.len() {
                                    ui.selectable_value(&mut chosen, g, format!("区域 {}", g + 1));
                                }
                            });
                        if chosen != current {
                            self.set_display_group(i, chosen);
                        }
                        ui.add_space(8.0);
                    }
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new("提示：把需要共用一张图片的显示器选到同一个区域。")
                        .size(11.5)
                        .color(p.faint),
                );
            }
            ui.add_space(10.0);

            // 手动偏移
            let mut offsets_enabled = self.profile.offsets.is_some();
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut offsets_enabled, "启用手动像素偏移")
                    .changed()
                {
                    if offsets_enabled {
                        self.profile.offsets = Some(vec![(0, 0); n]);
                    } else {
                        self.profile.offsets = None;
                    }
                    self.mark_preview_dirty();
                }
                ui.label(
                    RichText::new("微调每台显示器上图片的落点（单位为像素密度归一化像素）。")
                        .size(12.0)
                        .color(p.muted),
                );
            });
            if let Some(offs) = &mut self.profile.offsets {
                if offs.len() < n {
                    offs.resize(n, (0, 0));
                }
                ui.add_space(2.0);
                let mut offs_changed = false;
                ui.horizontal_wrapped(|ui| {
                    for i in 0..n {
                        ui.label(
                            RichText::new(format!("{}：", i + 1))
                                .size(12.5)
                                .color(p.muted),
                        );
                        offs_changed |= ui
                            .add(
                                egui::DragValue::new(&mut offs[i].0)
                                    .speed(1.0)
                                    .prefix("x ")
                                    .range(-20000..=20000),
                            )
                            .changed();
                        offs_changed |= ui
                            .add(
                                egui::DragValue::new(&mut offs[i].1)
                                    .speed(1.0)
                                    .prefix("y ")
                                    .range(-20000..=20000),
                            )
                            .changed();
                        ui.add_space(8.0);
                    }
                });
                if offs_changed {
                    self.mark_preview_dirty();
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if secondary_button(ui, "打开显示器布局 →").clicked() {
                    self.page = Page::Layout;
                }
                if secondary_button(ui, "编辑透视 →").clicked() {
                    self.page = Page::Perspective;
                }
            });
        });
        ui.add_space(12.0);
    }

    // ==================================================================
    // 显示器与布局页面
    // ==================================================================

    fn page_layout(&mut self, ui: &mut Ui, p: Palette) {
        let n = self.engine.ds.num_displays();
        let mut layout_changed = false;
        let mut save_now = false;

        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("显示器布局")
                        .size(16.0)
                        .strong()
                        .color(p.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, "自动排列").clicked() {
                        self.engine.ds.reset_layout();
                        layout_changed = true;
                        save_now = true;
                    }
                    if secondary_button(ui, "刷新显示器").clicked() {
                        self.engine.reload_monitors();
                        self.last_saved_layout = self.engine.ds.state.clone();
                        self.layout_drag = Default::default();
                        layout_changed = true;
                    }
                });
            });
            let desc = if n > 1 {
                "显示器按物理比例绘制。拖动显示器可以覆盖自动排列，边框间隙会自动计入。"
            } else {
                "当前只检测到 1 台显示器，壁纸会按这块屏幕的尺寸合成。拖动微调、像素密度、边框和透视等高级功能会在连接第二台显示器后自动出现。"
            };
            ui.label(RichText::new(desc).size(12.5).color(p.muted));
            ui.add_space(8.0);
            let mut drag_state = std::mem::take(&mut self.layout_drag);
            let outcome = layout_canvas(ui, &mut self.engine.ds, p, 300.0, &mut drag_state, n > 1);
            self.layout_drag = drag_state;
            if outcome.changed {
                layout_changed = true;
            }
            if outcome.drag_ended {
                save_now = true;
            }
            ui.add_space(6.0);
            let (lw, lh) = self.engine.ds.layout_canvas();
            let (dw, dh) = self.engine.ds.desktop_canvas();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "布局画布 {:.0}×{:.0} px   ·   桌面画布 {}×{} px",
                        lw, lh, dw, dh
                    ))
                    .size(12.0)
                    .color(p.muted),
                );
                if n > 1 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let manual = self.engine.ds.state.offsets.is_some();
                        badge(
                            ui,
                            if manual {
                                "手动布局"
                            } else {
                                "自动布局"
                            },
                            if manual { p.accent } else { p.muted },
                            if manual {
                                mix(p.card_soft, p.accent, 0.18)
                            } else {
                                p.card_soft
                            },
                        );
                    });
                }
            });
        });
        ui.add_space(12.0);

        if n == 1 {
            // 单显示器：只展示检测到的信息，界面保持简洁
            full_card(ui, &p, |ui| {
                card_title(ui, "当前显示器", None, &p);
                let d = &self.engine.ds.displays[0];
                let (diag_mm, diag_in) = d.diagonal_size();
                let size_text = if d.phys_size_failed {
                    format!("未检测到（按 23 英寸估算，{diag_in}″ / {:.0} mm）", diag_mm)
                } else {
                    format!(
                        "{diag_in}″（{:.0}×{:.0} mm，{:.0} mm 对角线）",
                        d.phys_size_mm.0, d.phys_size_mm.1, diag_mm
                    )
                };
                let rows = [
                    ("名称", d.name.clone()),
                    ("分辨率", format!("{}×{}", d.resolution.0, d.resolution.1)),
                    (
                        "桌面位置",
                        format!("({}, {})", d.digital_offset.0, d.digital_offset.1),
                    ),
                    ("物理尺寸", size_text),
                    ("像素密度", format!("{:.1} ppi", d.ppi)),
                    (
                        "壁纸设置方式",
                        format!("{}", desktop_setter_description(self)),
                    ),
                ];
                egui::Grid::new("single_display_grid")
                    .num_columns(2)
                    .spacing([24.0, 8.0])
                    .show(ui, |ui| {
                        for (k, v) in rows {
                            ui.label(RichText::new(k).size(13.0).color(p.muted));
                            ui.label(RichText::new(v).size(13.0).color(p.text));
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("提示：单显示器时推荐使用「单张图片」或「每屏一张」模式，并配合幻灯片轮播自动换壁纸。")
                        .size(12.0)
                        .color(p.faint),
                );
            });
            ui.add_space(12.0);
        } else {
            // 多显示器：完整的表格编辑
            full_card(ui, &p, |ui| {
                card_title(
                    ui,
                    "显示器列表",
                    Some(
                        "对角线尺寸用于计算像素密度校正；边框厚度表示该显示器右侧和下方的缝隙，请填写毫米数。",
                    ),
                    &p,
                );
                let px_per_mm = self.engine.ds.px_per_mm();

                // 表头
                ui.horizontal(|ui| {
                    let widths = [150.0, 112.0, 136.0, 96.0, 70.0, 94.0, 94.0];
                    let heads = [
                        "显示器",
                        "分辨率",
                        "检测到的尺寸",
                        "对角线",
                        "PPI",
                        "右边框 (mm)",
                        "下边框 (mm)",
                    ];
                    for (w, h) in widths.iter().zip(heads.iter()) {
                        ui.allocate_ui_with_layout(
                            vec2(*w, 20.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(RichText::new(*h).size(11.5).strong().color(p.faint));
                            },
                        );
                    }
                });
                ui.separator();

                let mut diag_changes: Vec<(usize, f64)> = Vec::new();
                let mut bezel_changes: Vec<(usize, f64, f64)> = Vec::new();
                let mut clear_diag = false;
                let overrides_active = self.engine.ds.state.diagonals_inches.is_some();

                for i in 0..n {
                    let d = self.engine.ds.displays[i].clone();
                    let (_, detected_in) = d.diagonal_size();
                    let current_diag = self
                        .engine
                        .ds
                        .state
                        .diagonals_inches
                        .as_ref()
                        .and_then(|v| v.get(i).copied())
                        .unwrap_or(detected_in);
                    let mut bez = self
                        .engine
                        .ds
                        .state
                        .bezels_mm
                        .get(i)
                        .copied()
                        .unwrap_or((0.0, 0.0));

                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(150.0, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(format!("{}", i + 1))
                                        .size(12.5)
                                        .strong()
                                        .color(p.accent),
                                );
                                ui.label(
                                    RichText::new(truncate(&d.name, 14))
                                        .size(13.0)
                                        .color(p.text),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(112.0, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(format!("{}×{}", d.resolution.0, d.resolution.1))
                                        .size(12.5)
                                        .color(p.text),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(136.0, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let text = if d.phys_size_failed {
                                    "未检测到（按 23″ 估算）".to_string()
                                } else {
                                    format!(
                                        "{detected_in}″（{:.0}×{:.0} mm）",
                                        d.detected_phys_size_mm.0, d.detected_phys_size_mm.1
                                    )
                                };
                                ui.label(RichText::new(text).size(12.0).color(
                                    if d.phys_size_failed {
                                        p.warning
                                    } else {
                                        p.muted
                                    },
                                ));
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(96.0, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let mut val = current_diag;
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut val)
                                            .speed(0.1)
                                            .range(5.0..=120.0)
                                            .suffix("″")
                                            .max_decimals(1),
                                    )
                                    .changed()
                                {
                                    diag_changes.push((i, val));
                                }
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(70.0, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(format!("{:.1}", d.ppi))
                                        .size(12.5)
                                        .color(p.muted),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(94.0, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut bez.0)
                                            .speed(0.5)
                                            .range(0.0..=200.0)
                                            .max_decimals(1),
                                    )
                                    .changed()
                                {
                                    bezel_changes.push((i, bez.0, bez.1));
                                }
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(94.0, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut bez.1)
                                            .speed(0.5)
                                            .range(0.0..=200.0)
                                            .max_decimals(1),
                                    )
                                    .changed()
                                {
                                    bezel_changes.push((i, bez.0, bez.1));
                                }
                            },
                        );
                    });
                }

                if !diag_changes.is_empty() {
                    let mut diags: Vec<f64> = (0..n)
                        .map(|i| {
                            self.engine
                                .ds
                                .state
                                .diagonals_inches
                                .as_ref()
                                .and_then(|v| v.get(i).copied())
                                .unwrap_or_else(|| self.engine.ds.displays[i].diagonal_size().1)
                        })
                        .collect();
                    for (i, v) in diag_changes {
                        diags[i] = v;
                    }
                    self.engine.ds.state.diagonals_inches = Some(diags);
                    layout_changed = true;
                }
                if !bezel_changes.is_empty() {
                    if self.engine.ds.state.bezels_mm.len() < n {
                        self.engine.ds.state.bezels_mm.resize(n, (0.0, 0.0));
                    }
                    for (i, h, v) in bezel_changes {
                        self.engine.ds.state.bezels_mm[i] = (h, v);
                    }
                    self.engine.ds.state.offsets = None;
                    layout_changed = true;
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = if overrides_active {
                        "恢复检测到的对角线尺寸"
                    } else {
                        "手动输入对角线尺寸"
                    };
                    if secondary_button(ui, label).clicked() {
                        if overrides_active {
                            clear_diag = true;
                        } else {
                            let diags: Vec<f64> = (0..n)
                                .map(|i| self.engine.ds.displays[i].diagonal_size().1)
                                .collect();
                            self.engine.ds.state.diagonals_inches = Some(diags);
                        }
                        layout_changed = true;
                    }
                    ui.label(
                        RichText::new(format!(
                            "{} · 当前比例 {:.2} 像素/毫米",
                            if overrides_active {
                                "使用手动尺寸"
                            } else {
                                "使用检测到的尺寸"
                            },
                            px_per_mm
                        ))
                        .size(12.0)
                        .color(p.muted),
                    );
                });
                if clear_diag {
                    self.engine.ds.state.diagonals_inches = None;
                }
            });
            ui.add_space(12.0);

            // 透视 / 高级说明
            full_card(ui, &p, |ui| {
                card_title(ui, "多屏进阶", None, &p);
                ui.label(
                    RichText::new(
                        "• 像素密度校正：不同 PPI 的显示器会按物理尺寸等比缩放，圆形跨屏不会变形。",
                    )
                    .size(12.5)
                    .color(p.muted),
                );
                ui.label(
                    RichText::new("• 边框校正：把显示器右边框、下边框的毫米数填进上表，图片会自动延伸到边框后面。")
                        .size(12.5)
                        .color(p.muted),
                );
                ui.label(
                    RichText::new(
                        "• 透视校正：显示器有倾斜或转角时，在「透视校正」页面按真实摆放角度建模。",
                    )
                    .size(12.5)
                    .color(p.muted),
                );
            });
        }

        if layout_changed {
            self.on_layout_state_changed();
        }
        if save_now {
            self.engine.save_layout();
            self.last_saved_layout = self.engine.ds.state.clone();
            self.layout_dirty_since = None;
        }
    }

    // ==================================================================
    // 透视校正页面
    // ==================================================================

    fn page_perspective(&mut self, ui: &mut Ui, p: Palette) {
        let n = self.engine.ds.num_displays();
        let max_ppi = self.engine.ds.max_ppi();
        let px_per_mm = self.engine.ds.px_per_mm();
        let mut state_changed = false;

        if n == 1 {
            egui::Frame::NONE
                .fill(mix(p.card_soft, p.accent, 0.12))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("透视校正主要用于多台显示器的拼接。当前只有 1 台显示器，通常不需要设置；连接更多显示器后可以在这里按真实摆放角度微调。")
                            .size(12.5)
                            .color(p.muted),
                    );
                });
            ui.add_space(10.0);
        }

        if self.selected_preset.is_none()
            || !self
                .engine
                .ds
                .state
                .presets
                .contains_key(self.selected_preset.as_ref().unwrap())
        {
            self.selected_preset = self
                .engine
                .ds
                .state
                .default_perspective
                .clone()
                .filter(|d| self.engine.ds.state.presets.contains_key(d))
                .or_else(|| self.engine.ds.state.presets.keys().next().cloned());
        }

        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                let mut enabled = self.engine.ds.state.use_perspective;
                if toggle_switch(ui, &mut enabled, &p).changed() {
                    self.engine.ds.state.use_perspective = enabled;
                    state_changed = true;
                }
                ui.label(
                    RichText::new("启用透视校正")
                        .size(16.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new("修正倾斜或带转角的显示器画面")
                        .size(12.5)
                        .color(p.muted),
                );
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "把真实摆放方式建成模型：先指定你坐在哪块屏幕前，再为每块屏幕设置旋转（swivel）和俯仰（tilt）角度，程序会把图片预变形，让坐在座位上的你看到横平竖直的画面。",
                )
                .size(12.5)
                .color(p.muted),
            );
            ui.add_space(10.0);

            let preset_names: Vec<String> = self.engine.ds.state.presets.keys().cloned().collect();
            ui.horizontal(|ui| {
                ui.label(RichText::new("预设").size(13.0).color(p.muted));
                let selected_label = self
                    .selected_preset
                    .clone()
                    .unwrap_or_else(|| "— 暂无 —".to_string());
                egui::ComboBox::from_id_salt("persp_preset_combo")
                    .width(190.0)
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for name in &preset_names {
                            if ui
                                .selectable_label(
                                    self.selected_preset.as_deref() == Some(name.as_str()),
                                    name,
                                )
                                .clicked()
                            {
                                self.selected_preset = Some(name.clone());
                            }
                        }
                    });
                if secondary_button(ui, "新建预设").clicked() {
                    let mut name = "预设".to_string();
                    let mut k = 2;
                    while self.engine.ds.state.presets.contains_key(&name) {
                        name = format!("预设_{k}");
                        k += 1;
                    }
                    self.engine.ds.state.presets.insert(
                        name.clone(),
                        crate::perspective::PerspectivePreset::neutral(n, max_ppi),
                    );
                    self.selected_preset = Some(name);
                    state_changed = true;
                }
                if let Some(name) = self.selected_preset.clone() {
                    let is_default =
                        self.engine.ds.state.default_perspective.as_deref() == Some(name.as_str());
                    if secondary_button(ui, "删除预设").clicked() {
                        self.confirm_delete_preset = Some(name.clone());
                    }
                    let mut def = is_default;
                    if ui.checkbox(&mut def, "设为当前布局的默认预设").changed() {
                        self.engine.ds.state.default_perspective =
                            if def { Some(name.clone()) } else { None };
                        state_changed = true;
                    }
                    let used_by_profile = self.profile.perspective == name
                        || (self.profile.perspective == "default" && is_default);
                    if used_by_profile {
                        badge(
                            ui,
                            "当前配置正在使用",
                            p.accent,
                            mix(p.card_soft, p.accent, 0.18),
                        );
                    }
                }
            });
        });
        ui.add_space(12.0);

        let selected = self.selected_preset.clone();
        if let Some(name) = selected {
            let mut changed = false;
            if let Some(preset) = self.engine.ds.state.presets.get_mut(&name) {
                preset.normalize(n, max_ppi);
                full_card(ui, &p, |ui| {
                    ui.label(
                        RichText::new(format!("正在编辑「{name}」"))
                            .size(15.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.add_space(6.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("中心显示器").size(13.0).color(p.muted));
                        for i in 0..n {
                            let sel = preset.central_disp == i;
                            let btn = egui::Button::new(
                                RichText::new(format!("{}", i + 1)).color(if sel {
                                    p.on_accent
                                } else {
                                    p.text
                                }),
                            )
                            .fill(if sel { p.accent } else { p.card_soft })
                            .min_size(vec2(32.0, 28.0))
                            .corner_radius(7);
                            if ui.add(btn).clicked() && !sel {
                                preset.central_disp = i;
                                changed = true;
                            }
                        }
                        ui.add_space(14.0);
                        ui.label(RichText::new("观看位置").size(13.0).color(p.muted));
                        let mut lat = preset.viewer_pos.0 / px_per_mm;
                        let mut ver = preset.viewer_pos.1 / px_per_mm;
                        let mut dist = preset.viewer_pos.2 / px_per_mm;
                        if ui
                            .add(
                                egui::DragValue::new(&mut lat)
                                    .speed(5.0)
                                    .range(-2000.0..=2000.0)
                                    .prefix("左右 ")
                                    .suffix(" mm"),
                            )
                            .changed()
                        {
                            preset.viewer_pos.0 = lat * px_per_mm;
                            changed = true;
                        }
                        if ui
                            .add(
                                egui::DragValue::new(&mut ver)
                                    .speed(5.0)
                                    .range(-2000.0..=2000.0)
                                    .prefix("上下 ")
                                    .suffix(" mm"),
                            )
                            .changed()
                        {
                            preset.viewer_pos.1 = ver * px_per_mm;
                            changed = true;
                        }
                        if ui
                            .add(
                                egui::DragValue::new(&mut dist)
                                    .speed(10.0)
                                    .range(50.0..=5000.0)
                                    .prefix("距离 ")
                                    .suffix(" mm"),
                            )
                            .changed()
                        {
                            preset.viewer_pos.2 = dist.max(1.0) * px_per_mm;
                            changed = true;
                        }
                    });
                    ui.label(
                        RichText::new("观看位置相对于中心显示器中心的偏移（毫米），「距离」表示你离屏幕有多远。")
                            .size(11.5)
                            .color(p.faint),
                    );
                    ui.add_space(10.0);

                    for i in 0..n {
                        let disp_name = format!(
                            "显示器 {}  ·  {}  ·  {}×{}",
                            i + 1,
                            self.engine.ds.displays[i].name,
                            self.engine.ds.displays[i].resolution.0,
                            self.engine.ds.displays[i].resolution.1
                        );
                        soft_frame(&p).show(ui, |ui| {
                            ui.label(RichText::new(disp_name).size(13.0).strong().color(p.text));
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("左右旋转").size(12.5).color(p.muted));
                                let sw = &mut preset.swivels[i];
                                egui::ComboBox::from_id_salt(("swivel_axis", i))
                                    .width(112.0)
                                    .selected_text(sw.axis.label())
                                    .show_ui(ui, |ui| {
                                        for axis in [
                                            crate::perspective::SwivelAxis::None,
                                            crate::perspective::SwivelAxis::Left,
                                            crate::perspective::SwivelAxis::Right,
                                        ] {
                                            if ui
                                                .selectable_value(&mut sw.axis, axis, axis.label())
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut sw.angle)
                                            .speed(0.5)
                                            .range(-80.0..=80.0)
                                            .prefix("角度 ")
                                            .suffix("°"),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                                let mut lat = sw.lateral_offset / px_per_mm;
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut lat)
                                            .speed(2.0)
                                            .range(-500.0..=500.0)
                                            .prefix("转轴内移 ")
                                            .suffix(" mm"),
                                    )
                                    .changed()
                                {
                                    sw.lateral_offset = lat * px_per_mm;
                                    changed = true;
                                }
                                let mut dep = sw.depth_offset / px_per_mm;
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut dep)
                                            .speed(2.0)
                                            .range(-500.0..=500.0)
                                            .prefix("转轴前后 ")
                                            .suffix(" mm"),
                                    )
                                    .changed()
                                {
                                    sw.depth_offset = dep * px_per_mm;
                                    changed = true;
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("上下俯仰").size(12.5).color(p.muted));
                                let ti = &mut preset.tilts[i];
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut ti.angle)
                                            .speed(0.5)
                                            .range(-80.0..=80.0)
                                            .prefix("角度 ")
                                            .suffix("°"),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                                let mut ver = ti.vertical_offset / px_per_mm;
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut ver)
                                            .speed(2.0)
                                            .range(-500.0..=500.0)
                                            .prefix("转轴位置 ")
                                            .suffix(" mm"),
                                    )
                                    .changed()
                                {
                                    ti.vertical_offset = ver * px_per_mm;
                                    changed = true;
                                }
                                let mut dep = ti.depth_offset / px_per_mm;
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut dep)
                                            .speed(2.0)
                                            .range(-500.0..=500.0)
                                            .prefix("转轴前后 ")
                                            .suffix(" mm"),
                                    )
                                    .changed()
                                {
                                    ti.depth_offset = dep * px_per_mm;
                                    changed = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                    }
                    ui.label(
                        RichText::new("角度为正时：左右旋转会把屏幕朝你转进来，上下俯仰会把屏幕顶部朝你倾斜（符合右手定则）。")
                            .size(11.5)
                            .color(p.faint),
                    );
                });
            }
            if changed {
                state_changed = true;
            }
        } else {
            full_card(ui, &p, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new("还没有透视预设").size(14.0).color(p.muted));
                    ui.label(
                        RichText::new("点上方「新建预设」，按照显示器的真实摆放角度填写后，跨屏画面就会被自动拉直。")
                            .size(12.0)
                            .color(p.faint),
                    );
                    ui.add_space(10.0);
                });
            });
        }

        if state_changed {
            self.on_layout_state_changed();
        }
    }

    // ==================================================================
    // 设置页面
    // ==================================================================

    fn page_settings(&mut self, ui: &mut Ui, p: Palette) {
        full_card(ui, &p, |ui| {
            card_title(ui, "常规", Some("配置写入 general_settings。"), &p);

            ui.horizontal(|ui| {
                let mut v = self.engine.settings.logging;
                if toggle_switch(ui, &mut v, &p).changed() {
                    self.engine.settings.logging = v;
                    self.settings_dirty = true;
                }
                ui.label(RichText::new("启用日志").size(13.5).color(p.text));
                ui.label(
                    RichText::new(format!("写入 {}", self.engine.paths.log_path().display()))
                        .size(12.0)
                        .color(p.muted),
                );
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let mut v = self.engine.settings.use_hotkeys;
                if toggle_switch(ui, &mut v, &p).changed() {
                    self.engine.settings.use_hotkeys = v;
                    self.settings_dirty = true;
                }
                ui.label(RichText::new("启用全局快捷键").size(13.5).color(p.text));
                ui.label(
                    RichText::new("支持 X11 与 Windows；Wayland 下可能不可用")
                        .size(12.0)
                        .color(p.muted),
                );
            });
            egui::Grid::new("hotkey_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("下一张壁纸").size(13.0).color(p.muted));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.settings_next_hotkey)
                                .desired_width(240.0)
                                .hint_text("例如 control+super+w"),
                        )
                        .changed()
                    {
                        self.engine.settings.hk_binding_next =
                            Some(self.settings_next_hotkey.trim().to_string());
                        self.settings_dirty = true;
                    }
                    ui.end_row();
                    ui.label(RichText::new("暂停/继续轮播").size(13.0).color(p.muted));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.settings_pause_hotkey)
                                .desired_width(240.0)
                                .hint_text("例如 control+super+shift+p"),
                        )
                        .changed()
                    {
                        self.engine.settings.hk_binding_pause =
                            Some(self.settings_pause_hotkey.trim().to_string());
                        self.settings_dirty = true;
                    }
                    ui.end_row();
                });
            if let Some(err) = &self.hotkey_error {
                ui.label(RichText::new(err).size(12.0).color(p.warning));
            }
            ui.add_space(8.0);

            ui.label(RichText::new("自定义设置壁纸命令").size(13.5).color(p.text));
            ui.label(
                RichText::new("设置后优先于桌面环境自动检测；用 {image} 代表合成后的图片路径。留空表示自动选择。")
                    .size(12.0)
                    .color(p.muted),
            );
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.engine.settings.set_command)
                        .desired_width(ui.available_width())
                        .hint_text("例如 feh --bg-fill {image}   或   gsettings set org.gnome.desktop.background picture-uri file://{image}"),
                )
                .changed()
            {
                self.settings_dirty = true;
            }
            ui.add_space(8.0);

            ui.label(
                RichText::new("文件选择器默认起始文件夹")
                    .size(13.5)
                    .color(p.text),
            );
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.engine.settings.browse_default_dir)
                        .desired_width(ui.available_width())
                        .hint_text("留空则从「图片」文件夹开始"),
                )
                .changed()
            {
                self.settings_dirty = true;
            }
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                let mut v = self.engine.settings.show_help;
                if toggle_switch(ui, &mut v, &p).changed() {
                    self.engine.settings.show_help = v;
                    self.settings_dirty = true;
                }
                ui.label(
                    RichText::new("启动时显示欢迎与帮助")
                        .size(13.5)
                        .color(p.text),
                );
            });
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                if primary_button(ui, "保存设置", &p).clicked() {
                    self.settings_dirty = false;
                    self.engine.save_settings();
                    self.apply_logging_setting();
                    self.restart_hotkeys();
                    self.set_status("设置已保存。", false);
                    log::info!(
                        "保存设置: 日志={} 快捷键={} 自定义命令={:?}",
                        self.engine.settings.logging,
                        self.engine.settings.use_hotkeys,
                        self.engine.settings.set_command
                    );
                }
                if self.settings_dirty {
                    ui.label(RichText::new("有未保存的修改").size(12.0).color(p.warning));
                }
            });
        });
        ui.add_space(12.0);

        full_card(ui, &p, |ui| {
            card_title(ui, "桌面环境", None, &p);
            let desktop = self.engine.desktop();
            egui::Grid::new("desktop_grid")
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("检测到的桌面").size(13.0).color(p.muted));
                    ui.label(RichText::new(desktop.label()).size(13.0).color(p.text));
                    ui.end_row();
                    ui.label(RichText::new("壁纸设置方式").size(13.0).color(p.muted));
                    ui.label(
                        RichText::new(desktop_setter_description(self))
                            .size(13.0)
                            .color(p.text),
                    );
                    ui.end_row();
                    ui.label(RichText::new("配置文件夹").size(13.0).color(p.muted));
                    ui.label(
                        RichText::new(self.engine.paths.config_dir.display().to_string())
                            .size(13.0)
                            .color(p.text),
                    );
                    ui.end_row();
                    ui.label(RichText::new("缓存文件夹").size(13.0).color(p.muted));
                    ui.label(
                        RichText::new(self.engine.paths.temp_dir.display().to_string())
                            .size(13.0)
                            .color(p.text),
                    );
                    ui.end_row();
                });
        });
        ui.add_space(12.0);

        // 诊断日志卡片
        full_card(ui, &p, |ui| {
            card_title(
                ui,
                "诊断日志",
                Some("最近的操作与诊断信息（时间为 UTC），排查问题时可以先看这里。"),
                &p,
            );
            let lines = crate::logging::recent_lines();
            egui::Frame::NONE
                .fill(p.input_bg)
                .corner_radius(9)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("diag_log_scroll")
                        .max_height(170.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if lines.is_empty() {
                                ui.label(RichText::new("暂无日志").size(12.0).color(p.faint));
                            }
                            for line in lines.iter().rev().take(150) {
                                let color = if line.contains("[ERROR]") {
                                    p.danger
                                } else if line.contains("[WARN") {
                                    p.warning
                                } else {
                                    p.muted
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(line).monospace().size(11.0).color(color),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                });
            ui.add_space(6.0);
            let mut copy = false;
            let mut clear = false;
            ui.horizontal_wrapped(|ui| {
                if secondary_button(ui, "复制全部日志").clicked() {
                    copy = true;
                }
                if secondary_button(ui, "清空显示").clicked() {
                    clear = true;
                }
                match crate::logging::log_path() {
                    Some(path) => ui.label(
                        RichText::new(format!("日志文件：{}", path.display()))
                            .size(11.5)
                            .color(p.faint),
                    ),
                    None => ui.label(
                        RichText::new("开启上方「启用日志」并保存后，日志会同时写入日志文件。")
                            .size(11.5)
                            .color(p.faint),
                    ),
                };
            });
            if copy {
                ui.ctx().copy_text(lines.join("\n"));
                self.set_status("已复制诊断日志到剪贴板。", false);
            }
            if clear {
                crate::logging::clear_ring();
            }
        });
        ui.add_space(12.0);

        full_card(ui, &p, |ui| {
            card_title(ui, "关于", None, &p);
            ui.label(
                RichText::new("跨平台多显示器壁纸管理器，支持像素密度、边框与透视校正")
                    .size(13.0)
                    .color(p.text),
            );
            ui.label(
                RichText::new(format!(
                    "版本 {} · MIT 许可证 · 基于 Henri Hänninen 的 Superpaper 用 Rust 重写。",
                    env!("CARGO_PKG_VERSION")
                ))
                .size(12.0)
                .color(p.muted),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.hyperlink_to("项目主页", "https://github.com/vc68/superpaper");
                ui.label(RichText::new("·").color(p.faint));
                ui.hyperlink_to("上游项目", "https://github.com/hhannine/superpaper");
            });
        });
    }

    // ==================================================================
    // 帮助页面
    // ==================================================================

    fn page_help(&mut self, ui: &mut Ui, p: Palette) {
        full_card(ui, &p, |ui| {
            card_title(ui, "快速上手", None, &p);
            let steps = [
                "在「壁纸」页面顶部选择或新建一个配置方案。",
                "选择铺展方式：单张图片（最简单）、高级拼接（多屏校正）、每屏一张（每块屏幕各一张图）。",
                "在「图片来源」中添加图片或整个文件夹。",
                "点击右上角「立即应用」，程序会合成壁纸并立即设置为桌面背景。",
                "需要自动换壁纸时，打开「幻灯片轮播」并设置切换间隔，再点「开始轮播」。",
            ];
            for (i, step) in steps.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        rect.center(),
                        11.0,
                        mix(p.card_soft, p.accent, 0.25),
                    );
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("{}", i + 1),
                        egui::FontId::proportional(12.0),
                        p.accent,
                    );
                    ui.label(RichText::new(*step).size(13.0).color(p.text));
                });
            }
        });
        ui.add_space(12.0);

        full_card(ui, &p, |ui| {
            card_title(ui, "单显示器也能很好用", None, &p);
            ui.label(
                RichText::new(
                    "只有一块屏幕时，直接使用「单张图片」或「每屏一张」即可：添加图片或文件夹，打开幻灯片轮播，设置间隔并开始轮播，壁纸就会按你选定的顺序自动更换，也支持全局快捷键切换下一张。\n\n「高级拼接」「像素密度校正」「边框校正」「透视校正」和「显示器布局」都是为多屏拼接准备的：检测到 2 台及以上显示器时，这些选项会自动出现在界面中，无需额外配置。",
                )
                .size(12.5)
                .color(p.text),
            );
        });
        ui.add_space(12.0);

        full_card(ui, &p, |ui| {
            card_title(ui, "多屏拼接原理", None, &p);
            let items = [
                (
                    "单张图片",
                    "图片等比缩放铺满整个桌面并居中裁切，不做任何校正。",
                ),
                (
                    "高级拼接",
                    "每台显示器从原图中裁出自己的区域，并按像素密度缩放：PPI 更高的屏幕会显示更多像素，所以 4K 27″ 与 1440p 25″ 并排时圆形不会变形。",
                ),
                (
                    "边框校正",
                    "在「显示器与布局」里填写每台显示器右边、下边的边框厚度（毫米）。画面会向边框后方延伸，跨屏线条保持连续。",
                ),
                (
                    "手动偏移",
                    "当真实显示器摆放与自动布局不一致时，用像素偏移微调每块屏幕的取景位置。",
                ),
                (
                    "透视校正",
                    "显示器有倾斜或转角时，先选中心显示器和你与它的距离，再为每块屏幕填写左右旋转和上下俯仰角度，程序会预先扭曲画面进行补偿。",
                ),
                ("每屏一张", "每块屏幕各用一张图片，等比铺满各自的分辨率。"),
            ];
            for (title, body) in items {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(112.0, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.label(RichText::new(title).size(13.0).strong().color(p.accent));
                        },
                    );
                    ui.add(egui::Label::new(RichText::new(body).size(12.5).color(p.text)).wrap());
                });
                ui.add_space(4.0);
            }
        });
        ui.add_space(12.0);

        full_card(ui, &p, |ui| {
            card_title(ui, "命令行用法", Some("不打开窗口也能使用同一套引擎。"), &p);
            let code = "superpaper -s ~/图片/全景.jpg            # 单张图片铺满桌面\nsuperpaper -s a.jpg b.jpg                    # 每屏一张\nsuperpaper -s 全景.jpg --advanced --perspective default\nsuperpaper -p \"我的方案\"                     # 应用已保存的配置\nsuperpaper --render out.jpg -s 全景.jpg      # 只生成文件，不设置壁纸\nsuperpaper --list-monitors  --list-profiles";
            egui::Frame::NONE
                .fill(p.input_bg)
                .corner_radius(9)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(code).monospace().size(12.0).color(p.text))
                            .wrap(),
                    );
                });
        });
        ui.add_space(12.0);

        full_card(ui, &p, |ui| {
            card_title(ui, "文件位置与排查", None, &p);
            ui.label(
                RichText::new(format!(
                    "配置方案、设置和布局数据保存在 {}（.profile 文件与旧版 Superpaper 通用）。",
                    self.engine.paths.config_dir.display()
                ))
                .size(12.5)
                .color(p.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "合成后的壁纸缓存在 {}，并在 -a / -b 两个文件名之间轮换，确保桌面能感知到变化。如果壁纸没有更新，可以在「设置」里填写自定义命令，或打开日志查看设置壁纸时的报错。",
                    self.engine.paths.temp_dir.display()
                ))
                .size(12.5)
                .color(p.text),
            );
            if !self.engine.warnings.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("启动时的提示")
                        .size(13.0)
                        .strong()
                        .color(p.warning),
                );
                for w in &self.engine.warnings {
                    ui.label(RichText::new(format!("• {w}")).size(12.0).color(p.warning));
                }
            }
        });
    }

    // ==================================================================
    // 对话框
    // ==================================================================

    fn dialogs(&mut self, ctx: &Context, p: Palette) {
        // 文件选择器
        if let Some(picker) = &mut self.picker {
            let result = picker.show(ctx, &p);
            match result {
                PickerResult::Pending => {}
                PickerResult::Cancelled => self.picker = None,
                PickerResult::Picked { list, paths } => {
                    self.picker = None;
                    self.add_source_paths(list, paths);
                }
            }
        }

        // 欢迎窗口
        if self.welcome_open {
            let mut dont_show = !self.engine.settings.show_help;
            let mut got_it = false;
            egui::Window::new("欢迎使用 Superpaper")
                .id(egui::Id::unique("welcome_window"))
                .collapsible(false)
                .resizable(false)
                .default_width(480.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("让每一块屏幕都有好看的壁纸。")
                            .size(18.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Superpaper 可以把一张图片无缝铺到所有显示器上（支持像素密度、边框和透视校正），也可以让每块屏幕显示不同的图片；单显示器时就是一个带幻灯片轮播和快捷键的壁纸管理器。\n\n1. 选择或新建一个配置方案，并选择铺展方式。\n2. 添加图片或包含壁纸的文件夹。\n3. 点击右上角「立即应用」。",
                        )
                        .size(13.0)
                        .color(p.muted),
                    );
                    ui.add_space(10.0);
                    ui.checkbox(&mut dont_show, "启动时不再显示这个帮助");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "开始使用", &p).clicked() {
                            got_it = true;
                        }
                        if secondary_button(ui, "查看帮助页面").clicked() {
                            self.page = Page::Help;
                            got_it = true;
                        }
                    });
                });
            if got_it {
                self.welcome_open = false;
            }
            let new_show_help = !dont_show;
            if new_show_help != self.engine.settings.show_help {
                self.engine.settings.show_help = new_show_help;
                self.engine.save_settings();
            }
        }

        // 删除配置方案确认
        if let Some(name) = self.confirm_delete_profile.clone() {
            let mut close = false;
            let mut confirmed = false;
            egui::Window::new("删除配置方案")
                .id(egui::Id::unique("confirm_delete_profile"))
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("确定要删除配置方案「{name}」吗？"))
                            .size(14.0)
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new("只会删除配置方案文件，不会动你的图片和文件夹。")
                            .size(12.5)
                            .color(p.muted),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if danger_button(ui, "删除", &p).clicked() {
                            confirmed = true;
                        }
                        if secondary_button(ui, "取消").clicked() {
                            close = true;
                        }
                    });
                });
            if confirmed {
                self.delete_profile(&name);
                self.confirm_delete_profile = None;
            } else if close {
                self.confirm_delete_profile = None;
            }
        }

        // 删除透视预设确认
        if let Some(name) = self.confirm_delete_preset.clone() {
            let mut close = false;
            let mut confirmed = false;
            egui::Window::new("删除透视预设")
                .id(egui::Id::unique("confirm_delete_preset"))
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("确定要删除透视预设「{name}」吗？"))
                            .size(14.0)
                            .color(p.text),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if danger_button(ui, "删除", &p).clicked() {
                            confirmed = true;
                        }
                        if secondary_button(ui, "取消").clicked() {
                            close = true;
                        }
                    });
                });
            if confirmed {
                self.engine.ds.state.presets.remove(&name);
                if self.engine.ds.state.default_perspective.as_deref() == Some(name.as_str()) {
                    self.engine.ds.state.default_perspective = None;
                }
                if self.selected_preset.as_deref() == Some(name.as_str()) {
                    self.selected_preset = None;
                }
                if self.profile.perspective == name {
                    self.profile.perspective = "default".into();
                }
                self.confirm_delete_preset = None;
                self.on_layout_state_changed();
            } else if close {
                self.confirm_delete_preset = None;
            }
        }
    }
}

/// 当前壁纸设置方式的描述文字。
fn desktop_setter_description(app: &SuperpaperApp) -> String {
    let command = app.engine.settings.set_command.trim();
    if !command.is_empty() {
        return format!("自定义命令：{command}");
    }
    match app.engine.desktop() {
        wallpaper::Desktop::Gnome => "gsettings（org.gnome.desktop.background）".to_string(),
        wallpaper::Desktop::Cinnamon => "gsettings（org.cinnamon.desktop.background）".to_string(),
        wallpaper::Desktop::Mate => "gsettings（org.mate.background）".to_string(),
        wallpaper::Desktop::Xfce => "xfconf-query（xfce4-desktop）".to_string(),
        wallpaper::Desktop::Kde => "qdbus 调用 Plasma 脚本".to_string(),
        wallpaper::Desktop::Lxqt => "pcmanfm / pcmanfm-qt".to_string(),
        wallpaper::Desktop::I3 | wallpaper::Desktop::Bspwm => "feh --bg-fill".to_string(),
        wallpaper::Desktop::Unknown => "feh（或自定义命令）".to_string(),
    }
}
