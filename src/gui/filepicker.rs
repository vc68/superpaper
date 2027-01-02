//! 内置的图片文件 / 文件夹选择器（不依赖系统原生对话框）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Align2, Context};

use super::theme::Palette;
use crate::profile::is_supported_image;

#[derive(Clone, Debug, PartialEq)]
pub enum PickerPurpose {
    /// 向指定来源列表添加图片文件。
    AddImages { list: usize },
    /// 向指定来源列表添加文件夹（使用其中所有图片）。
    AddFolder { list: usize },
}

pub enum PickerResult {
    Pending,
    Cancelled,
    Picked { list: usize, paths: Vec<PathBuf> },
}

pub struct FilePicker {
    pub purpose: PickerPurpose,
    pub dir: PathBuf,
    pub selected: HashSet<PathBuf>,
    pub path_edit: String,
    pub error: Option<String>,
}

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
}

impl FilePicker {
    pub fn new(purpose: PickerPurpose, start_dir: PathBuf) -> Self {
        let dir = if start_dir.is_dir() {
            start_dir
        } else {
            dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
        };
        let path_edit = dir.display().to_string();
        Self {
            purpose,
            dir,
            selected: HashSet::new(),
            path_edit,
            error: None,
        }
    }

    fn list_entries(&self) -> Vec<Entry> {
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(name) = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
            else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                dirs.push(Entry {
                    path,
                    name,
                    is_dir: true,
                    size: 0,
                });
            } else if meta.is_file() && is_supported_image(&path) {
                files.push(Entry {
                    path,
                    name,
                    is_dir: false,
                    size: meta.len(),
                });
            }
        }
        dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        dirs.extend(files);
        dirs
    }

    fn navigate(&mut self, dir: PathBuf) {
        if dir.is_dir() {
            self.dir = dir;
            self.path_edit = self.dir.display().to_string();
            self.error = None;
            self.selected.clear();
        } else {
            self.error = Some(format!("不是有效的文件夹：{}", dir.display()));
        }
    }

    pub fn show(&mut self, ctx: &Context, p: &Palette) -> PickerResult {
        let mut result = PickerResult::Pending;
        let (title, is_images) = match &self.purpose {
            PickerPurpose::AddImages { .. } => ("添加图片", true),
            PickerPurpose::AddFolder { .. } => ("添加图片文件夹", false),
        };
        let list_idx = match &self.purpose {
            PickerPurpose::AddImages { list } | PickerPurpose::AddFolder { list } => *list,
        };
        let entries = self.list_entries();

        egui::Window::new(title)
            .id(egui::Id::unique("sp_file_picker"))
            .collapsible(false)
            .resizable(true)
            .default_size([660.0, 520.0])
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                // 路径栏
                ui.horizontal(|ui| {
                    if ui.button("上一级").clicked()
                        && let Some(parent) = self.dir.parent()
                    {
                        let parent = parent.to_path_buf();
                        self.navigate(parent);
                    }
                    if ui.button("主目录").clicked()
                        && let Some(home) = dirs::home_dir()
                    {
                        self.navigate(home);
                    }
                    if ui.button("图片").clicked()
                        && let Some(pics) = dirs::picture_dir()
                    {
                        self.navigate(pics);
                    }
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.path_edit)
                            .desired_width((ui.available_width() - 52.0).max(120.0))
                            .hint_text("输入文件夹路径后按回车"),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let path = PathBuf::from(self.path_edit.trim());
                        self.navigate(path);
                    }
                    if ui.button("前往").clicked() {
                        let path = PathBuf::from(self.path_edit.trim());
                        self.navigate(path);
                    }
                });
                if let Some(err) = &self.error {
                    ui.colored_label(p.danger, err);
                }
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!("当前文件夹：{}", self.dir.display()))
                        .size(12.5)
                        .color(p.muted),
                );
                ui.add_space(4.0);

                // 文件列表
                egui::ScrollArea::vertical()
                    .max_height(310.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if entries.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(if is_images {
                                        "这个文件夹里没有子文件夹，也没有支持的图片。"
                                    } else {
                                        "这里没有子文件夹。点击下方「选择当前文件夹」即可使用它。"
                                    })
                                    .color(p.muted),
                                );
                            });
                            ui.add_space(24.0);
                        }
                        for e in &entries {
                            if e.is_dir {
                                let btn = egui::Button::new(
                                    egui::RichText::new(format!("{}/", e.name)).size(14.0),
                                )
                                .frame(false)
                                .min_size(egui::vec2(ui.available_width(), 26.0));
                                if ui.add(btn).clicked() {
                                    self.navigate(e.path.clone());
                                }
                            } else {
                                let mut checked = self.selected.contains(&e.path);
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut checked, "").changed() {
                                        if checked {
                                            self.selected.insert(e.path.clone());
                                        } else {
                                            self.selected.remove(&e.path);
                                        }
                                    }
                                    ui.label(e.name.clone());
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(format_size(e.size))
                                                    .size(11.5)
                                                    .color(p.faint),
                                            );
                                        },
                                    );
                                });
                            }
                        }
                    });

                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if is_images {
                        let count = self.selected.len();
                        if ui
                            .add_enabled(
                                count > 0,
                                egui::Button::new(format!("添加选中的 {count} 张图片")),
                            )
                            .clicked()
                        {
                            let mut paths: Vec<PathBuf> = self.selected.iter().cloned().collect();
                            paths.sort();
                            result = PickerResult::Picked {
                                list: list_idx,
                                paths,
                            };
                        }
                        if ui.button("全选当前文件夹").clicked() {
                            for e in &entries {
                                if !e.is_dir {
                                    self.selected.insert(e.path.clone());
                                }
                            }
                        }
                        if ui.button("清空选择").clicked() {
                            self.selected.clear();
                        }
                    } else if ui.button("选择当前文件夹").clicked() {
                        result = PickerResult::Picked {
                            list: list_idx,
                            paths: vec![self.dir.clone()],
                        };
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("取消").clicked() {
                            result = PickerResult::Cancelled;
                        }
                    });
                });
            });

        result
    }
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// 默认起始目录。
pub fn default_picker_dir(preferred: &str) -> PathBuf {
    if !preferred.trim().is_empty() {
        let p = Path::new(preferred.trim());
        if p.is_dir() {
            return p.to_path_buf();
        }
    }
    if let Some(pics) = dirs::picture_dir()
        && pics.is_dir()
    {
        return pics;
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}
