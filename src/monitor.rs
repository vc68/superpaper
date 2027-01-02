//! Monitor detection.
//!
//! Uses the cross-platform `display-info` crate (X11, Wayland, Windows,
//! macOS) and falls back to parsing `xrandr --query` on Linux when needed.
//! Monitors are normalised to non-negative virtual-desktop coordinates and
//! sorted left-to-right, top-to-bottom, matching the Python implementation.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    pub name: String,
    /// Virtual desktop X offset in pixels (non-negative after normalisation).
    pub x: i32,
    /// Virtual desktop Y offset in pixels (non-negative after normalisation).
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Physical size in millimetres, 0 when unknown.
    pub width_mm: f64,
    pub height_mm: f64,
    pub is_primary: bool,
    pub rotation: f32,
    pub scale_factor: f64,
}

impl Monitor {
    pub fn resolution(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn offset(&self) -> (i32, i32) {
        (self.x, self.y)
    }

    pub fn label(&self) -> String {
        format!("{} ({}x{})", self.name, self.width, self.height)
    }
}

/// Opt into per-monitor DPI awareness on Windows so monitor coordinates and
/// resolutions are reported in physical pixels. No-op elsewhere.
pub fn enable_dpi_awareness() {
    #[cfg(windows)]
    {
        // Handled inside `display-info` on Windows as well, but doing it early
        // also benefits SystemParametersInfoW when setting the wallpaper.
        #[link(name = "user32")]
        unsafe extern "system" {
            fn SetProcessDpiAwarenessContext(value: isize) -> i32;
        }
        const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
        // Failure (e.g. already set or old Windows) is fine.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }
}

/// Detect all connected monitors.
pub fn detect_monitors() -> Result<Vec<Monitor>, String> {
    enable_dpi_awareness();
    let mut monitors = Vec::new();
    match display_info::DisplayInfo::all() {
        Ok(infos) => {
            for info in infos {
                if info.width == 0 || info.height == 0 {
                    continue;
                }
                monitors.push(Monitor {
                    name: if info.name.is_empty() {
                        format!("display-{}", info.id)
                    } else {
                        info.name.clone()
                    },
                    x: info.x,
                    y: info.y,
                    width: info.width,
                    height: info.height,
                    width_mm: info.width_mm.max(0) as f64,
                    height_mm: info.height_mm.max(0) as f64,
                    is_primary: info.is_primary,
                    rotation: info.rotation,
                    scale_factor: info.scale_factor.max(1.0) as f64,
                });
            }
        }
        Err(err) => {
            log::warn!("display-info failed: {err}");
        }
    }

    #[cfg(target_os = "linux")]
    if monitors.is_empty()
        && let Some(parsed) = xrandr_fallback()
    {
        monitors = parsed;
    }

    if monitors.is_empty() {
        return Err("No displays were found.".to_string());
    }
    Ok(normalize_monitors(monitors))
}

/// Drop invalid entries, shift offsets so the top-left is (0, 0) and sort by
/// position (left-to-right, then top-to-bottom).
pub fn normalize_monitors(mut monitors: Vec<Monitor>) -> Vec<Monitor> {
    monitors.retain(|m| m.width > 0 && m.height > 0);
    if monitors.is_empty() {
        return monitors;
    }
    let min_x = monitors.iter().map(|m| m.x).min().unwrap_or(0);
    let min_y = monitors.iter().map(|m| m.y).min().unwrap_or(0);
    if min_x < 0 || min_y < 0 {
        for m in &mut monitors {
            m.x -= min_x;
            m.y -= min_y;
        }
    }
    monitors.sort_by(|a, b| {
        (a.x, a.y, &a.name, a.width, a.height).cmp(&(b.x, b.y, &b.name, b.width, b.height))
    });
    monitors
}

/// Stable signature of a monitor layout, used as key when persisting layout
/// customisations (offsets, bezels, diagonals, perspective presets).
pub fn layout_signature(monitors: &[Monitor]) -> String {
    monitors
        .iter()
        .map(|m| {
            format!(
                "{}@{}x{}+{}+{}:{}x{}mm",
                m.name,
                m.width,
                m.height,
                m.x,
                m.y,
                m.width_mm.round() as i64,
                m.height_mm.round() as i64
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Minimal `xrandr --query` parser used as a fallback.
#[cfg(target_os = "linux")]
fn xrandr_fallback() -> Option<Vec<Monitor>> {
    let output = std::process::Command::new("xrandr")
        .arg("--query")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let monitors = parse_xrandr_query(&text);
    if monitors.is_empty() {
        None
    } else {
        Some(monitors)
    }
}

/// Parse the output of `xrandr --query`.
pub fn parse_xrandr_query(text: &str) -> Vec<Monitor> {
    let mut monitors = Vec::new();
    for line in text.lines() {
        if !line.starts_with(|c: char| !c.is_whitespace()) {
            continue; // only top-level output lines
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 3 {
            continue;
        }
        let name = tokens[0].to_string();
        let connected = tokens[1] == "connected";
        if !connected {
            continue;
        }
        let geometry = tokens[2..].iter().find(|t| {
            let t = t.trim_end_matches(|c: char| !c.is_ascii_digit());
            t.contains('x') && t.contains('+')
        });
        let Some(geometry) = geometry else {
            continue;
        };
        let Some((w, h, x, y)) = parse_xrandr_geometry(geometry) else {
            continue;
        };
        if w == 0 || h == 0 {
            continue;
        }
        // Physical size token: "597mm" "x" "336mm"
        let mut width_mm = 0.0;
        let mut height_mm = 0.0;
        for pair in tokens.windows(3) {
            if pair[1] == "x" && pair[0].ends_with("mm") && pair[2].ends_with("mm") {
                width_mm = pair[0].trim_end_matches("mm").parse().unwrap_or(0.0);
                height_mm = pair[2].trim_end_matches("mm").parse().unwrap_or(0.0);
                break;
            }
        }
        let is_primary = tokens.iter().take(4).any(|t| *t == "primary");
        monitors.push(Monitor {
            name,
            x,
            y,
            width: w,
            height: h,
            width_mm,
            height_mm,
            is_primary,
            rotation: 0.0,
            scale_factor: 1.0,
        });
    }
    monitors
}

fn parse_xrandr_geometry(token: &str) -> Option<(u32, u32, i32, i32)> {
    // e.g. 1920x1080+0+0 or 2560x1440+1920+0
    let (w_str, rest) = token.split_once('x')?;
    let w: u32 = w_str.parse().ok()?;
    let (h_str, rest) = rest.split_once('+')?;
    let h: u32 = h_str.parse().ok()?;
    let (x_str, y_str) = rest.split_once('+')?;
    let x: i32 = x_str.parse().ok()?;
    let y: i32 = y_str.parse().ok()?;
    Some((w, h, x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Screen 0: minimum 8 x 8, current 4480 x 1440, maximum 32767 x 32767
DP-1 connected primary 2560x1440+0+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440     59.95*+
HDMI-1 connected 1920x1080+2560+360 (normal left inverted right x axis y axis) 527mm x 296mm
   1920x1080     60.00*+
DP-2 disconnected (normal left inverted right x axis y axis)
";

    #[test]
    fn parses_xrandr() {
        let mons = parse_xrandr_query(SAMPLE);
        assert_eq!(mons.len(), 2);
        assert_eq!(mons[0].name, "DP-1");
        assert_eq!((mons[0].width, mons[0].height), (2560, 1440));
        assert_eq!((mons[0].x, mons[0].y), (0, 0));
        assert_eq!((mons[0].width_mm, mons[0].height_mm), (597.0, 336.0));
        assert!(mons[0].is_primary);
        assert_eq!(mons[1].name, "HDMI-1");
        assert_eq!((mons[1].x, mons[1].y), (2560, 360));
        assert_eq!((mons[1].width_mm, mons[1].height_mm), (527.0, 296.0));
    }

    #[test]
    fn normalizes_negative_offsets_and_sorts() {
        let mk = |name: &str, x, y, w, h| Monitor {
            name: name.into(),
            x,
            y,
            width: w,
            height: h,
            width_mm: 0.0,
            height_mm: 0.0,
            is_primary: false,
            rotation: 0.0,
            scale_factor: 1.0,
        };
        let mons = normalize_monitors(vec![
            mk("right", 1920, 0, 1920, 1080),
            mk("left", -1920, -200, 1920, 1080),
        ]);
        assert_eq!(mons[0].name, "left");
        assert_eq!((mons[0].x, mons[0].y), (0, 0));
        assert_eq!(mons[1].name, "right");
        assert_eq!((mons[1].x, mons[1].y), (3840, 200));
    }
}
