# Superpaper（v3.0.0）

用 Rust 编写的多显示器壁纸管理器：**中文界面**、实时预览、高性能合成管线，单显示器和多显示器都能直接用。从 v3.0.0 起，仓库只包含 Rust 实现；旧版 Python 实现的 `.profile` 配置方案和 `general_settings` 设置可以直接沿用。

![Superpaper 中文界面](assets/screenshot.png)

## 亮点

- **更快**：图像解码、缩放、合成全部换成 Rust 实现（`image` + `fast_image_resize` SIMD + `rayon` 并行）。同一台机器上端到端实测（解码 → 合成 → 编码保存）：

  | 场景 | Python 版 | Rust 版 | 提速 |
  | --- | ---: | ---: | ---: |
  | 单张 4K 图铺满 1920×1080 | 975 ms | 123 ms | **7.9×** |
  | 单张 8K 图铺满 1920×1080 | 1296 ms | 232 ms | **5.6×** |
  | 高级拼接 4K | 989 ms | 127 ms | **7.8×** |
  | 高级拼接 8K | 1322 ms | 241 ms | **5.5×** |

  （Rust 版输出 JPEG 质量 95，旧版 Python 输出 PNG；两者都包含进程启动开销。测试图：7680×4320 / 3840×2160。）

- **全新界面**：基于 `egui / eframe` 即时模式 GUI，自带矢量图标、浅色/深色主题、圆角卡片与清晰的排版；完整中文字体已内置，没装中文字体的系统也能正常显示。
- **所见即所得的预览**：改任意参数（图片、模式、边框、透视、偏移）后约 0.1 秒内刷新预览，后台线程渲染、防抖合并，不卡界面。
- **单显示器同样好用**：只检测到 1 台显示器时，多屏专用选项（显示器布局拖拽、边框、透视、拼接区域）会自动收起并给出说明；单张图片、每屏一张、幻灯片轮播、快捷键、应用命令全部可用。插上第二台显示器后（回到窗口会自动重新检测，也可点「刷新显示器」），多屏功能自动出现。
- **多屏高级校正全部保留**：PPI 像素密度校正、边框（bezel）校正、对角线手动覆盖、手动像素偏移、拼接区域（每区一张图）、透视（swivel/tilt）校正。
- **配置方案**：新建 / 保存 / 重命名 / 删除，每个方案独立保存铺展模式、图片源、轮播设置与校正参数；完全兼容旧版 `.profile` 文件。
- **幻灯片轮播**：间隔、顺序（随机 / 按名称 / 每天随机）、暂停/继续/停止、切换下一张、全局快捷键（`global-hotkey`，X11 与 Windows 可用）。
- **内置文件选择器**：不需要 GTK/Portal 等系统依赖，可浏览文件夹、多选图片、整文件夹添加。
- **诊断日志**：设置页内置「诊断日志」查看器（可复制、清空），也可以在设置里开启日志文件 `superpaper.log`；命令行 `--debug` 同时输出到终端。
- **跨平台**：Linux（X11）、Windows、macOS 都实现了对应代码路径（见下方「已知限制」）。

## 安装与运行

需要 Rust 1.85 及以上。

```bash
cargo build --release
./target/release/superpaper          # 打开图形界面
```

也可以安装到 `~/.cargo/bin`：

```bash
cargo install --path .
superpaper                           # 之后任何位置直接运行
```

Linux 需要系统里有 `libxcb` 运行时（大多数桌面发行版默认已装）。

## 使用

### 图形界面

直接运行 `superpaper`（或 `superpaper -p 方案名` 预选某个配置方案）。

- **壁纸**：选择/新建配置方案 → 选择铺展方式 → 添加图片或文件夹 → 点击右上角 **立即应用**。
  - **单张图片**：一张图铺满整个桌面，最简单。
  - **高级拼接**：按校正参数把一张图铺到多台显示器上（多屏时显示细项：透视预设、拼接区域、手动偏移）。
  - **每屏一张**：每台显示器各用一张图。
- **显示器与布局**：显示器按物理比例可视化；多屏时可拖动显示器覆盖自动排列（带边缘吸附）、设置边框厚度（毫米）、手动填写对角线尺寸。单屏时只展示当前显示器信息。
- **透视校正**：按真实摆放方式建立模型（中心显示器、观看位置、每台显示器的左右旋转与上下俯仰），图片会被预先扭曲以保证坐在座位上看是横平竖直的。
- **幻灯片轮播**：在「壁纸」页底部，设置切换间隔与顺序后点「开始轮播」。
- **设置**：日志、全局快捷键、自定义壁纸命令（`{image}` 占位符）、文件选择器起始目录、诊断日志。
- **帮助与关于**：快速上手、单屏/多屏说明、命令行用法、文件位置与排查。

### 命令行

```bash
superpaper                              # 打开图形界面
superpaper -p "我的方案"                # 应用已保存的配置方案一次
superpaper -s ~/图片/全景.jpg           # 单张图片铺满所有显示器
superpaper -s a.jpg b.jpg               # 每屏一张
superpaper -s 全景.jpg --advanced       # 高级拼接（使用布局/配置中的校正参数）
superpaper -s 全景.jpg --advanced --perspective default \
          --spangroups 0 12 --offsets 0 0 40 -100 0 0
superpaper -s 全景.jpg -c 'feh --bg-fill {image}'   # 自定义设置壁纸命令
superpaper --render out.jpg -s 全景.jpg # 只生成合成图到指定文件，不修改壁纸
superpaper --list-monitors              # 列出显示器与布局信息
superpaper --list-profiles              # 列出配置方案
superpaper --debug                      # 输出详细日志到终端
```

参数含义：

| 参数 | 说明 |
| --- | --- |
| `-s, --setimages` | 要设置的图片，从左到右对应显示器；只有一张且未加 `--advanced` 时铺满所有显示器 |
| `-p, --profile` | 应用已保存的配置方案 |
| `-a, --advanced` | 使用高级拼接（像素密度、边框、偏移、透视） |
| `--perspective` | 指定透视预设名；`default` 表示布局默认预设，`disabled` 表示禁用 |
| `--spangroups` | 拼接区域，每个参数是一组显示器编号，如 `0 12 35` |
| `-o, --offsets` | 手动像素偏移，每台显示器一对 `x y` |
| `-c, --command` | 自定义设置壁纸命令，`{image}` 替换为合成图路径 |
| `--render` | 把合成结果写到指定路径（按扩展名选择 PNG / JPEG），不修改桌面 |
| `--gui` | 打开图形界面（可配合 `-p` 预选方案） |
| `-d, --debug` | 调试日志 |
| `--list-monitors` / `--list-profiles` | 列出显示器 / 配置方案 |

## 配置与文件位置

| 内容 | Linux | Windows | macOS |
| --- | --- | --- | --- |
| 配置（`profiles/*.profile`、`general_settings`、`layouts.json`） | `~/.config/superpaper`（或 `$XDG_CONFIG_HOME/superpaper`） | `%LOCALAPPDATA%\Superpaper` | `~/Library/Application Support/superpaper` |
| 合成后的壁纸缓存（`*-a.jpg` / `*-b.jpg`） | `~/.cache/superpaper/temp`（或 `$XDG_CACHE_HOME/superpaper/temp`） | `%LOCALAPPDATA%\Superpaper\temp` | `~/Library/Caches/superpaper/temp` |

也可以用环境变量 `SUPERPAPER_CONFIG_DIR`、`SUPERPAPER_CACHE_DIR` 临时覆盖（测试或便携使用很方便）。

**与旧版 Python 实现的兼容性**

- `.profile` 文件格式保持不变：旧版保存的配置方案可以直接读取，新版保存的方案也保持原有格式。
- `general_settings` 逐项兼容。
- 旧方案中的 `offsets`、`ppi`、`diagonal_inches`、`bezels` 字段会被识别；其中 `offsets`、`ppi`、`diagonal_inches` 会沿用旧版行为，让 `single` 模式走高级管线。
- 显示器的边框 / 对角线覆盖 / 透视预设保存在 `layouts.json`（以显示器布局签名为键）。旧版 Python 用进程随机哈希保存到 `display_systems.dat`，无法迁移，需要在新版界面中重新填写一次。

## 平台支持说明

- **Linux**：壁纸设置按桌面环境自动选择：Cinnamon / GNOME 系列 / MATE 用 `gsettings`，XFCE 用 `xfconf-query`，KDE 用 `qdbus` 执行 Plasma 脚本，LXQt/LXDE 用 `pcmanfm(-qt)`，i3/bspwm 或无桌面环境时回退 `feh`；也可以在设置里写自定义命令。
- **Windows**：通过 `SystemParametersInfoW` 设置壁纸，并写入 `WallpaperStyle=22`（跨屏铺展）。代码在 CI 中做交叉编译检查，但本次开发环境为 Linux，未在真实 Windows 上运行验证。
- **macOS**：通过 `osascript` 设置；每屏一张通过桌面分片实现。同样仅保证可编译。
- **KDE / XFCE**：壁纸设置逻辑已按上游实现移植，但本次未在对应桌面环境做真机验证；如果遇到问题可以在设置里改用自定义命令。

## 已知限制

- **没有系统托盘图标**：应用是普通窗口，轮播在窗口打开期间运行；关闭窗口即退出。旧版的托盘菜单、开机自启等尚未移植。
- **输出格式**：合成壁纸统一为 JPEG（质量 95），文件名在 `-a` / `-b` 之间轮换以绕过桌面缓存；`--render` 会根据扩展名输出 PNG 或 JPEG。
- **全局快捷键**：Linux 需要 X11；Wayland 下 `global-hotkey` 可能不可用，界面会在设置页给出提示，不影响其他功能。
- **透视预设存储**：保存在 `layouts.json` 中，与旧版的 `display_systems.dat` 不互通（见上）。
- **`run-after-wp-change.py`**：如果配置目录存在该钩子脚本，设置壁纸后会以 `python3` 执行（可用 `SUPERPAPER_PYTHON` 指定解释器），示例见 `example-script/`。

## 开发与测试

```bash
cargo test            # 30 个单元测试：配置解析/往返、布局与边框、透视投影、图像缩放与透视扭曲、合成计划、引擎端到端、日志等
cargo clippy --all-targets
cargo fmt --check
```

- **与旧版 Python 实现的一致性验证**：开发过程中用 `examples/parity_render.rs` 生成 5 个场景（单张、高级拼接、边框+偏移、透视、每屏一张），与旧版输出逐像素对比（降采样到 448×144 后平均绝对误差 ≤ 0.003，相关系数 ≥ 0.9986），确认布局计算、裁剪窗口和透视矩阵的移植一致。
- **代码结构**：
  - `src/monitor.rs` 显示器检测（`display-info` + `xrandr` 回退）与布局签名
  - `src/profile.rs` 配置方案 / 通用设置 / 轮播文件顺序
  - `src/display_system.rs` 像素密度归一化、自动列布局、边框、偏移与布局持久化
  - `src/perspective.rs` 透视校正三维建模与单应矩阵求解
  - `src/imaging.rs` 图片解码（含 EXIF 方向）、SIMD 缩放裁剪、双三次透视扭曲
  - `src/render.rs` 渲染计划与合成
  - `src/engine.rs` 选图、渲染、保存、设置壁纸、清理缓存
  - `src/wallpaper.rs` 各平台 / 桌面环境壁纸设置
  - `src/logging.rs` 日志（stderr / 文件 / 内存环形缓冲）
  - `src/gui/` 界面（主题、控件、页面、文件选择器、后台任务）
- **内置资源**：`assets/fonts/DroidSansFallbackFull.ttf`（Apache-2.0，中文回退字体）、示例配置方案。
- **示例脚本**：`example-script/run-after-wp-change.py` 是更改壁纸后的钩子脚本示例，放到配置目录即可生效。

## 许可证

MIT，与上游 Superpaper 一致。
