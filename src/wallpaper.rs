//! Setting the desktop wallpaper on Linux, Windows and macOS.
//!
//! On Linux the desktop environment is detected from the session environment
//! variables (same logic as the Python implementation) and its native tooling
//! is used: `gsettings` for GNOME family / Cinnamon / MATE, `xfconf-query` for
//! XFCE, Plasma scripting for KDE, `pcmanfm` for LXQt and `feh` as a fallback
//! for tiling window managers. A user supplied custom command always wins.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Gnome,
    Cinnamon,
    Mate,
    Xfce,
    Kde,
    Lxqt,
    I3,
    Bspwm,
    Unknown,
}

impl Desktop {
    pub fn label(&self) -> &'static str {
        match self {
            Desktop::Gnome => "GNOME 系列",
            Desktop::Cinnamon => "Cinnamon",
            Desktop::Mate => "MATE",
            Desktop::Xfce => "XFCE",
            Desktop::Kde => "KDE Plasma",
            Desktop::Lxqt => "LXQt/LXDE",
            Desktop::I3 => "i3",
            Desktop::Bspwm => "bspwm",
            Desktop::Unknown => "未知",
        }
    }

    /// Desktop environments that set wallpapers per display and therefore
    /// benefit from per-monitor image pieces.
    pub fn uses_pieces(&self) -> bool {
        matches!(self, Desktop::Kde) || cfg!(target_os = "macos")
    }
}

/// Lower-case tokens from `DESKTOP_SESSION`, `XDG_CURRENT_DESKTOP` and
/// `XDG_SESSION_DESKTOP`, split on `:` / `;`.
pub fn desktop_tokens() -> Vec<String> {
    let mut tokens = Vec::new();
    for var in [
        "DESKTOP_SESSION",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
    ] {
        if let Ok(value) = std::env::var(var) {
            for part in value.replace(';', ":").split(':') {
                let part = part
                    .trim()
                    .to_ascii_lowercase()
                    .replace('\\', "/")
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string();
                if !part.is_empty() && !tokens.contains(&part) {
                    tokens.push(part);
                }
            }
        }
    }
    tokens
}

/// Detect the current desktop environment.
pub fn detect_desktop() -> Desktop {
    let tokens = desktop_tokens();
    let any = |f: &dyn Fn(&str) -> bool| tokens.iter().any(|t| f(t));

    if any(&|t| {
        matches!(
            t,
            "gnome"
                | "unity"
                | "ubuntu"
                | "pop"
                | "zorin"
                | "pantheon"
                | "budgie"
                | "budgie-desktop"
                | "elementary"
                | "elementary-os"
        ) || t.starts_with("gnome-")
    }) {
        return Desktop::Gnome;
    }
    if any(&|t| t.contains("cinnamon")) {
        return Desktop::Cinnamon;
    }
    if any(&|t| t == "mate" || t.starts_with("mate-")) {
        return Desktop::Mate;
    }
    if std::env::var("KDE_FULL_SESSION")
        .map(|v| v == "true")
        .unwrap_or(false)
        || any(&|t| t.contains("plasma") || t.starts_with("kde"))
    {
        return Desktop::Kde;
    }
    if any(&|t| matches!(t, "xfce" | "xubuntu" | "ubuntustudio") || t.starts_with("xfce")) {
        return Desktop::Xfce;
    }
    if any(&|t| t == "lubuntu" || t.contains("lxqt") || t.contains("lxde")) {
        return Desktop::Lxqt;
    }
    if any(&|t| t == "i3" || t.starts_with("i3")) {
        return Desktop::I3;
    }
    if any(&|t| t.contains("bspwm")) {
        return Desktop::Bspwm;
    }
    Desktop::Unknown
}

#[cfg(target_os = "linux")]
fn command_exists(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| {
        let candidate = dir.join(program);
        candidate.is_file()
    })
}

#[allow(dead_code)]
fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("无法运行 {program}：{e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(target_os = "linux")]
fn gsettings_set(schema: &str, key: &str, value: &str) {
    let program = if Path::new("/usr/bin/gsettings").exists() {
        "/usr/bin/gsettings"
    } else {
        "gsettings"
    };
    if let Err(err) = run(program, &["set", schema, key, value]) {
        log::warn!("gsettings set {schema} {key} failed: {err}");
    }
}

/// Percent-encode a path into a `file://` URI.
pub fn file_uri(path: &Path) -> String {
    let path_str = path.to_string_lossy();
    let mut out = String::from("file://");
    // On Windows `C:\...` becomes file:///C:/...
    if cfg!(windows) {
        out.push('/');
    }
    for byte in path_str.as_bytes() {
        let c = *byte as char;
        let keep = c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '~' | ':');
        if keep && *byte < 0x80 {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out.replace('\\', "/")
}

// ---------------------------------------------------------------------------
// Linux
// ---------------------------------------------------------------------------

/// Configure the desktop environment to span one image over all displays.
pub fn set_spanmode(set_command: &str) -> Result<(), String> {
    if cfg!(target_os = "windows") {
        return windows_spanmode();
    }
    if cfg!(target_os = "macos") {
        return Ok(());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = set_command;
    #[cfg(target_os = "linux")]
    {
        if !set_command.trim().is_empty() {
            return Ok(());
        }
        match detect_desktop() {
            Desktop::Gnome => {
                gsettings_set("org.gnome.desktop.background", "picture-options", "spanned");
            }
            Desktop::Cinnamon => {
                gsettings_set(
                    "org.cinnamon.desktop.background",
                    "picture-options",
                    "spanned",
                );
            }
            Desktop::Mate => {
                gsettings_set("org.mate.background", "picture-options", "spanned");
            }
            Desktop::Lxqt => {
                let mut done = false;
                for prog in ["pcmanfm", "pcmanfm-qt"] {
                    if command_exists(prog) {
                        let _ = run(prog, &["--wallpaper-mode=stretch"]);
                        done = true;
                        break;
                    }
                }
                let _ = done;
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn set_wallpaper(
    output: &Path,
    pieces: Option<&[PathBuf]>,
    set_command: &str,
) -> Result<(), String> {
    // A user configured command takes precedence over DE detection.
    let cmd = set_command.trim();
    if !cmd.is_empty() {
        if cmd == "feh" {
            return run(
                "feh",
                &["--bg-scale", "--no-xinerama", &output.to_string_lossy()],
            );
        }
        let tokens = shell_words::split(cmd)
            .map_err(|e| format!("Could not parse custom set command: {e}"))?;
        let Some((program, args)) = tokens.split_first() else {
            return Err("自定义命令为空。".into());
        };
        let formatted: Vec<String> = args
            .iter()
            .map(|a| a.replace("{image}", &output.to_string_lossy()))
            .collect();
        return run(
            program,
            &formatted.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        );
    }

    let desktop = detect_desktop();
    let uri = file_uri(output);
    let path_str = output.to_string_lossy().to_string();
    match desktop {
        Desktop::Gnome => {
            gsettings_set("org.gnome.desktop.background", "picture-uri-dark", &uri);
            gsettings_set("org.gnome.desktop.background", "picture-uri", &uri);
            Ok(())
        }
        Desktop::Cinnamon => {
            gsettings_set("org.cinnamon.desktop.background", "picture-uri", &uri);
            Ok(())
        }
        Desktop::Mate => {
            gsettings_set("org.mate.background", "picture-filename", &path_str);
            Ok(())
        }
        Desktop::Xfce => xfce_set(output),
        Desktop::Kde => match pieces {
            Some(p) if !p.is_empty() => kde_set(p),
            _ => Err("KDE 需要按显示器拆分图片才能设置壁纸。".into()),
        },
        Desktop::Lxqt => {
            for prog in ["pcmanfm", "pcmanfm-qt"] {
                if command_exists(prog) {
                    return run(prog, &["-w", &path_str]);
                }
            }
            Err("未找到 pcmanfm 或 pcmanfm-qt。".into())
        }
        Desktop::I3 | Desktop::Bspwm => {
            if command_exists("feh") {
                run("feh", &["--bg-fill", &path_str])
            } else {
                Err("当前窗口管理器需要用 feh 来设置壁纸，请先安装 feh。".into())
            }
        }
        Desktop::Unknown => {
            if desktop_tokens().is_empty() {
                if command_exists("feh") {
                    run("feh", &["--bg-fill", &path_str])
                } else {
                    Err(
                        "没有检测到桌面环境，且系统未安装 feh。请在设置中填写自定义壁纸命令。"
                            .into(),
                    )
                }
            } else if command_exists("feh") {
                // Unknown but feh might work (e.g. minimal sessions).
                run("feh", &["--bg-fill", &path_str])
            } else {
                Err("无法识别当前桌面环境，请在设置中填写自定义壁纸命令。".into())
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn xfce_set(output: &Path) -> Result<(), String> {
    let path_str = output.to_string_lossy().to_string();
    let list = Command::new("xfconf-query")
        .args(["-c", "xfce4-desktop", "-p", "/backdrop", "-l"])
        .output()
        .map_err(|e| format!("Failed to run xfconf-query: {e}"))?;
    let props = String::from_utf8_lossy(&list.stdout);
    let mut touched = false;
    for prop in props.lines() {
        if prop.contains("image-style") && prop.contains("workspace0") {
            let _ = run(
                "xfconf-query",
                &["-c", "xfce4-desktop", "-p", prop, "-s", "6"],
            );
            touched = true;
        } else if prop.contains("last-image") && prop.contains("workspace0") {
            let _ = run(
                "xfconf-query",
                &["-c", "xfce4-desktop", "-p", prop, "-s", &path_str],
            );
            touched = true;
        }
    }
    if !touched {
        // Fall back to the first monitor's backdrop property.
        let _ = run(
            "xfconf-query",
            &[
                "-c",
                "xfce4-desktop",
                "-p",
                "/backdrop/screen0/monitor0/workspace0/last-image",
                "-s",
                &path_str,
            ],
        );
    }
    // Ask xfdesktop to reload its configuration (not fatal if missing).
    let _ = Command::new("xfdesktop").arg("--reload").spawn();
    Ok(())
}

#[cfg(target_os = "linux")]
fn kde_set(pieces: &[PathBuf]) -> Result<(), String> {
    let images: Vec<String> = pieces
        .iter()
        .map(|p| format!("\"{}\"", file_uri(p)))
        .collect();
    let script = format!(
        r#"
var desktopArray = [];
var allDesktops = desktops();
for (var i = 0; i < allDesktops.length; i++) {{
    var d = allDesktops[i];
    if (d.screen !== -1) desktopArray.push(d);
}}
function sortByScreenPos(a, b) {{
    var ga = screenGeometry(a.screen);
    var gb = screenGeometry(b.screen);
    if (ga.left !== gb.left) return ga.left - gb.left;
    return ga.top - gb.top;
}}
desktopArray.sort(sortByScreenPos);
var images = [{images}];
for (var k = 0; k < desktopArray.length && k < images.length; k++) {{
    var desktop = desktopArray[k];
    desktop.wallpaperPlugin = "org.kde.image";
    desktop.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"];
    desktop.writeConfig("Image", images[k]);
}}
"#,
        images = images.join(", ")
    );
    let program = ["qdbus6", "qdbus"]
        .into_iter()
        .find(|p| command_exists(p))
        .ok_or_else(|| "qdbus/qdbus6 is required to configure the KDE wallpaper.".to_string())?;
    run(
        program,
        &[
            "org.kde.plasmashell",
            "/PlasmaShell",
            "org.kde.PlasmaShell.evaluateScript",
            &script,
        ],
    )
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn windows_spanmode() -> Result<(), String> {
    set_windows_wallpaper_style("22", "0")
}

#[cfg(not(target_os = "windows"))]
fn windows_spanmode() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn set_windows_wallpaper_style(style: &str, tile: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            subkey: *const u16,
            options: u32,
            sam: u32,
            result: *mut isize,
        ) -> i32;
        fn RegSetValueExW(
            hkey: isize,
            value_name: *const u16,
            reserved: u32,
            kind: u32,
            data: *const u8,
            data_len: u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;

    let subkey: Vec<u16> = std::ffi::OsStr::new(r"Control Panel\Desktop")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut key: isize = 0;
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if rc != 0 {
        return Err(format!(
            "无法打开注册表键 Control Panel\\Desktop（错误码 {rc}）"
        ));
    }
    let set = |name: &str, value: &str| -> i32 {
        let name_w: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let value_w: Vec<u16> = std::ffi::OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            RegSetValueExW(
                key,
                name_w.as_ptr(),
                0,
                REG_SZ,
                value_w.as_ptr() as *const u8,
                (value_w.len() * 2) as u32,
            )
        }
    };
    let rc1 = set("WallpaperStyle", style);
    let rc2 = set("TileWallpaper", tile);
    unsafe {
        RegCloseKey(key);
    }
    if rc1 != 0 || rc2 != 0 {
        return Err(format!("写入壁纸样式失败（错误码 {rc1}, {rc2}）"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn set_wallpaper(
    output: &Path,
    _pieces: Option<&[PathBuf]>,
    set_command: &str,
) -> Result<(), String> {
    let cmd = set_command.trim();
    if !cmd.is_empty() {
        if cmd == "feh" {
            return Err("Windows 下不支持 feh 快捷方式。".into());
        }
        let tokens = shell_words::split(cmd)
            .map_err(|e| format!("Could not parse custom set command: {e}"))?;
        let Some((program, args)) = tokens.split_first() else {
            return Err("自定义命令为空。".into());
        };
        let formatted: Vec<String> = args
            .iter()
            .map(|a| a.replace("{image}", &output.to_string_lossy()))
            .collect();
        return run(
            program,
            &formatted.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        );
    }

    use std::os::windows::ffi::OsStrExt;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            pv_param: *mut core::ffi::c_void,
            win_ini: u32,
        ) -> i32;
    }
    const SPI_SETDESKWALLPAPER: u32 = 0x0014;
    const SPIF_UPDATEINIFILE: u32 = 0x01;
    const SPIF_SENDCHANGE: u32 = 0x02;

    // Make sure the desktop spans the composed canvas.
    let _ = set_windows_wallpaper_style("22", "0");
    let wide: Vec<u16> = output
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            wide.as_ptr() as *mut core::ffi::c_void,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok == 0 {
        Err(format!(
            "设置壁纸失败（SystemParametersInfoW 错误：{}）",
            std::io::Error::last_os_error()
        ))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// macOS
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
pub fn set_wallpaper(
    output: &Path,
    pieces: Option<&[PathBuf]>,
    set_command: &str,
) -> Result<(), String> {
    let cmd = set_command.trim();
    if !cmd.is_empty() {
        let tokens = shell_words::split(cmd)
            .map_err(|e| format!("Could not parse custom set command: {e}"))?;
        let Some((program, args)) = tokens.split_first() else {
            return Err("自定义命令为空。".into());
        };
        let formatted: Vec<String> = args
            .iter()
            .map(|a| a.replace("{image}", &output.to_string_lossy()))
            .collect();
        return run(
            program,
            &formatted.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        );
    }
    match pieces {
        Some(list) if !list.is_empty() => {
            for (i, piece) in list.iter().enumerate() {
                let script = format!(
                    "tell application \"System Events\" to set picture of desktop {} to POSIX file \"{}\"",
                    i + 1,
                    piece.to_string_lossy()
                );
                run("osascript", &["-e", &script])?;
            }
            Ok(())
        }
        _ => {
            let script = format!(
                "tell application \"Finder\" to set desktop picture to POSIX file \"{}\"",
                output.to_string_lossy()
            );
            run("osascript", &["-e", &script])
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub fn set_wallpaper(
    _output: &Path,
    _pieces: Option<&[PathBuf]>,
    _set_command: &str,
) -> Result<(), String> {
    Err("当前操作系统不支持设置壁纸。".into())
}

/// Run `<config_dir>/run-after-wp-change.py` if present.
pub fn run_after_change(script: &Path, output: &Path, sources: &[PathBuf]) {
    if !script.is_file() {
        return;
    }
    let python = std::env::var("SUPERPAPER_PYTHON").unwrap_or_else(|_| {
        if cfg!(windows) {
            "python".into()
        } else {
            "python3".into()
        }
    });
    let mut cmd = Command::new(python);
    cmd.arg(script).arg(output);
    for s in sources {
        cmd.arg(s);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => {}
        Ok(out) => log::warn!(
            "run-after-wp-change script failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Err(err) => log::warn!("Running run-after-wp-change script failed: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_encodes_special_characters() {
        assert_eq!(
            file_uri(Path::new("/home/user/Pictures/a b.jpg")),
            "file:///home/user/Pictures/a%20b.jpg"
        );
        assert_eq!(file_uri(Path::new("/tmp/x#1.png")), "file:///tmp/x%231.png");
    }

    #[test]
    fn desktop_tokens_split_and_lowercase() {
        // Reading env is process-global; just check the token splitting logic
        // via detect_desktop's helpers without mutating env.
        let tokens = desktop_tokens();
        // On CI / developer machines this is usually empty; nothing to assert
        // beyond it being well-formed.
        for t in tokens {
            assert!(!t.contains(':') && !t.contains(';') && t == t.to_lowercase());
        }
    }
}
