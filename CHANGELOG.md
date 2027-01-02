# Changelog

## v3.0.0 — Rust 重写（2027-01-02）

整个仓库改用 Rust 实现，原先的 Python 实现已移除；`.profile` 配置方案与 `general_settings` 保持兼容。

### 新界面
- 基于 `egui / eframe` 的中文界面，浅色 / 深色主题、矢量图标、圆角卡片。
- 实时壁纸预览（后台线程渲染、防抖合并，改参数后约 0.1 秒刷新）。
- 可拖拽的显示器布局画布，边框厚度、手动对角线尺寸、自动排列。
- 透视校正编辑器（中心显示器、观看位置、每屏旋转与俯仰，支持多套预设）。
- 内置文件选择器（不依赖 GTK / Portal），支持多选图片、整文件夹添加。
- 内置 4 MB 中文字体 `DroidSansFallbackFull.ttf`（Apache-2.0），没装中文字体的系统也能正常显示。
- 诊断日志查看器（设置页实时显示、可复制 / 清空），可选写入 `superpaper.log`。

### 单显示器友好
- 只检测到 1 台显示器时，多屏专用选项（布局拖拽、边框、透视、拼接区域）自动收起并给出说明。
- 窗口重新获得焦点时自动重新检测显示器，也可手动「刷新显示器」；接上第二台显示器后多屏功能自动出现。

### 性能
- 图像解码、缩放、合成使用 `image` + `fast_image_resize`（SIMD）+ `rayon` 并行。
- 同机端到端实测（解码 → 合成 → 编码保存）比旧版 Python 实现快 5.5–7.9 倍：
  4K 单张 975 ms → 123 ms，8K 单张 1296 ms → 232 ms；高级拼接 4K 989 ms → 127 ms，8K 1322 ms → 241 ms。

### 引擎与功能
- 三种铺展模式：单张图片、高级拼接（PPI 像素密度、边框、对角线覆盖、手动偏移、拼接区域、透视）、每屏一张。
- 幻灯片轮播：间隔、顺序（随机 / 按名称 / 每天随机）、暂停 / 继续 / 停止、全局快捷键。
- 配置方案：新建 / 保存 / 重命名 / 删除；兼容旧版 `.profile` 与 `general_settings`。
- 壁纸设置：自动识别桌面环境（GNOME 系列 / Cinnamon / MATE 用 `gsettings`，XFCE 用 `xfconf-query`，KDE 用 `qdbus`，LXQt/LXDE 用 `pcmanfm(-qt)`，i3/bspwm 及回退用 `feh`），支持自定义命令（`{image}` 占位）和 `run-after-wp-change.py` 钩子；Windows 使用 `SystemParametersInfoW`，macOS 使用 `osascript`。
- 命令行：`-s/--setimages`、`-a/--advanced`、`--perspective`、`--spangroups`、`-o/--offsets`、`-p/--profile`、`-c/--command`、`-d/--debug`，以及 `--render PATH`、`--gui`、`--list-monitors`、`--list-profiles`。
- 日志：stderr、日志文件 `superpaper.log`（可在设置中开关）与内存环形缓冲。

### 测试与 CI
- 30 个单元测试：配置解析 / 往返、布局与边框、透视投影、图像缩放与透视扭曲、渲染计划、引擎端到端、日志等。
- 与旧版 Python 实现做了一致性比对：5 个场景（单张、高级拼接、边框 + 偏移、透视、每屏一张），降采样后平均绝对误差 ≤ 0.003、相关系数 ≥ 0.9986。
- `.github/workflows/ci.yml` 在 Linux、Windows、macOS 上执行格式检查、Clippy、测试、发布构建并上传产物。

### 已知限制
- 暂无系统托盘图标（窗口应用，轮播在窗口打开期间运行）。
- KDE / XFCE / Windows / macOS 的壁纸设置逻辑已实现并通过交叉编译检查，但本版本仅在 Linux / Cinnamon 上做过实机验证。
- 显示器的边框 / 对角线覆盖 / 透视预设保存在 `layouts.json`，与旧版 `display_systems.dat` 不互通。
