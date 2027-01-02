//! Wallpaper profiles, general settings and slideshow file handling.
//!
//! The on-disk formats are compatible with the Python implementation:
//! `.profile` files and the `general_settings` file use simple `key=value`
//! lines, so existing installations can be used without migration.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::Paths;

/// Extensions recognised as wallpaper images (same list as the Python version).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    ".jpg", ".jpeg", ".png", ".bmp", ".gif", ".tiff", ".tif", ".webp",
];

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let e = format!(".{}", e.to_ascii_lowercase());
            SUPPORTED_EXTENSIONS.contains(&e.as_str())
        })
        .unwrap_or(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpanMode {
    Single,
    Advanced,
    Multi,
}

impl SpanMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            SpanMode::Single => "single",
            SpanMode::Advanced => "advanced",
            SpanMode::Multi => "multi",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            SpanMode::Single => "单张图片",
            SpanMode::Advanced => "高级拼接",
            SpanMode::Multi => "每屏一张",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "single" => Some(SpanMode::Single),
            "advanced" => Some(SpanMode::Advanced),
            "multi" => Some(SpanMode::Multi),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortMode {
    Shuffle,
    Alphabetical,
    DateSeededShuffle,
}

impl SortMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            SortMode::Shuffle => "shuffle",
            SortMode::Alphabetical => "alphabetical",
            SortMode::DateSeededShuffle => "date_seeded_shuffle",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            SortMode::Shuffle => "随机",
            SortMode::Alphabetical => "按名称",
            SortMode::DateSeededShuffle => "每天随机",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "shuffle" => Some(SortMode::Shuffle),
            "alphabetical" => Some(SortMode::Alphabetical),
            "date_seeded_shuffle" => Some(SortMode::DateSeededShuffle),
            _ => None,
        }
    }
}

/// How a profile's images are laid out, following the Python semantics:
/// a `single` profile that carries legacy PPI/offset data runs the advanced
/// pipeline instead of the plain stretch/cover one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectiveKind {
    Simple,
    Advanced,
    Multi,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub spanmode: SpanMode,
    pub spangroups: Option<Vec<Vec<usize>>>,
    pub slideshow: bool,
    /// Slideshow delays in seconds (the first one is used).
    pub delay: Vec<f64>,
    pub sortmode: SortMode,
    /// Legacy PPI values per display.
    pub ppi: Option<Vec<f64>>,
    /// Legacy diagonal sizes in inches per display.
    pub diagonal_inches: Option<Vec<f64>>,
    /// Manual offsets in ppi-normalised pixels, one (x, y) pair per display.
    pub offsets: Option<Vec<(i64, i64)>>,
    /// Legacy per-display bezel thicknesses in millimetres.
    pub bezels: Option<Vec<f64>>,
    pub hotkey: Option<String>,
    /// Perspective preset name, `"default"` or `"disabled"`.
    pub perspective: String,
    /// Source paths per display (`display1paths`, `display2paths`, ...).
    pub paths: Vec<Vec<PathBuf>>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "default".to_string(),
            spanmode: SpanMode::Single,
            spangroups: None,
            slideshow: true,
            delay: vec![600.0],
            sortmode: SortMode::Shuffle,
            ppi: None,
            diagonal_inches: None,
            offsets: None,
            bezels: None,
            hotkey: None,
            perspective: "default".to_string(),
            paths: Vec::new(),
        }
    }
}

impl Profile {
    /// New profile with sensible defaults and one empty source list.
    pub fn new(name: &str) -> Self {
        let mut p = Self::default();
        p.name = name.to_string();
        p.paths = vec![Vec::new()];
        p
    }

    /// Parse the `key=value` profile format.
    pub fn parse(text: &str, fallback_name: &str) -> Result<Self, String> {
        let mut profile = Self::default();
        profile.name = fallback_name.to_string();
        let mut raw_paths: BTreeMap<usize, Vec<PathBuf>> = BTreeMap::new();
        let mut saw_name = false;

        for (lineno, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!(
                    "line {}: expected 'key=value', got '{}'",
                    lineno + 1,
                    line
                ));
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "name" => {
                    if !value.is_empty() {
                        profile.name = value.to_string();
                        saw_name = true;
                    }
                }
                "spanmode" => {
                    if let Some(mode) = SpanMode::parse(value) {
                        profile.spanmode = mode;
                    }
                }
                "spangroups" => {
                    profile.spangroups = parse_spangroups(value);
                }
                "slideshow" => profile.slideshow = value.eq_ignore_ascii_case("true"),
                "delay" => {
                    let delays: Vec<f64> = value
                        .split(';')
                        .filter_map(|s| s.trim().parse::<f64>().ok())
                        .filter(|d| d.is_finite() && *d > 0.0)
                        .collect();
                    if !delays.is_empty() {
                        profile.delay = delays;
                    }
                }
                "sortmode" => {
                    if let Some(mode) = SortMode::parse(value) {
                        profile.sortmode = mode;
                    }
                }
                "offsets" => {
                    let mut offs = Vec::new();
                    for token in value.split(';') {
                        let mut parts = token.split(',');
                        let x = parts.next().and_then(|v| v.trim().parse::<i64>().ok());
                        let y = parts.next().and_then(|v| v.trim().parse::<i64>().ok());
                        offs.push(match (x, y) {
                            (Some(x), Some(y)) => (x, y),
                            _ => (0, 0),
                        });
                    }
                    profile.offsets = Some(offs);
                }
                "bezels" => {
                    let bez: Vec<f64> = value
                        .split(';')
                        .filter_map(|s| s.trim().parse::<f64>().ok())
                        .collect();
                    profile.bezels = Some(bez);
                }
                "ppi" => {
                    let ppis: Vec<f64> = value
                        .split(';')
                        .filter_map(|s| s.trim().parse::<f64>().ok())
                        .collect();
                    profile.ppi = Some(ppis);
                }
                "diagonal_inches" => {
                    let diags: Vec<f64> = value
                        .split(';')
                        .filter_map(|s| s.trim().parse::<f64>().ok())
                        .collect();
                    profile.diagonal_inches = Some(diags);
                }
                "hotkey" => {
                    if !value.is_empty() {
                        profile.hotkey = Some(value.to_string());
                    }
                }
                "perspective" => {
                    if !value.is_empty() {
                        profile.perspective = value.to_string();
                    }
                }
                other => {
                    if let Some(rest) = other.strip_prefix("display")
                        && let Some(idx_str) = rest.strip_suffix("paths")
                        && let Ok(idx) = idx_str.parse::<usize>()
                        && idx >= 1
                    {
                        let list: Vec<PathBuf> = value
                            .split(';')
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty())
                            .map(PathBuf::from)
                            .collect();
                        raw_paths.insert(idx, list);
                    }
                }
            }
        }
        let _ = saw_name;
        profile.paths = raw_paths.into_values().collect();
        if profile.paths.is_empty() {
            profile.paths = vec![Vec::new()];
        }
        Ok(profile)
    }

    /// Serialise back to the `.profile` format understood by both the Rust
    /// and the Python implementation.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("name={}\n", self.name));
        out.push_str(&format!("spanmode={}\n", self.spanmode.as_str()));
        if let Some(groups) = &self.spangroups
            && !groups.is_empty()
        {
            let text = groups
                .iter()
                .map(|g| g.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(""))
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&format!("spangroups={text}\n"));
        }
        out.push_str(&format!("slideshow={}\n", self.slideshow));
        let delays = self
            .delay
            .iter()
            .map(|d| {
                if (d.fract()).abs() < 1e-9 {
                    format!("{}", *d as i64)
                } else {
                    format!("{d}")
                }
            })
            .collect::<Vec<_>>()
            .join(";");
        out.push_str(&format!("delay={delays}\n"));
        out.push_str(&format!("sortmode={}\n", self.sortmode.as_str()));
        if let Some(inches) = &self.diagonal_inches
            && !inches.is_empty()
        {
            out.push_str(&format!(
                "diagonal_inches={}\n",
                inches
                    .iter()
                    .map(|v| format!("{v}"))
                    .collect::<Vec<_>>()
                    .join(";")
            ));
        }
        if let Some(offs) = &self.offsets
            && !offs.is_empty()
        {
            out.push_str(&format!(
                "offsets={}\n",
                offs.iter()
                    .map(|(x, y)| format!("{x},{y}"))
                    .collect::<Vec<_>>()
                    .join(";")
            ));
        }
        if let Some(bez) = &self.bezels
            && !bez.is_empty()
        {
            out.push_str(&format!(
                "bezels={}\n",
                bez.iter()
                    .map(|v| format!("{v}"))
                    .collect::<Vec<_>>()
                    .join(";")
            ));
        }
        if let Some(hk) = &self.hotkey
            && !hk.is_empty()
        {
            out.push_str(&format!("hotkey={hk}\n"));
        }
        out.push_str(&format!("perspective={}\n", self.perspective));
        for (i, paths) in self.paths.iter().enumerate() {
            out.push_str(&format!(
                "display{}paths={}\n",
                i + 1,
                paths
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join(";")
            ));
        }
        out
    }

    /// See [`EffectiveKind`].
    pub fn effective_kind(&self) -> EffectiveKind {
        let ppimode = self.offsets.is_some()
            || self.ppi.is_some()
            || self.diagonal_inches.is_some()
            || self.bezels.is_some();
        match self.spanmode {
            SpanMode::Single if ppimode => EffectiveKind::Advanced,
            SpanMode::Single => EffectiveKind::Simple,
            SpanMode::Advanced => EffectiveKind::Advanced,
            SpanMode::Multi => EffectiveKind::Multi,
        }
    }

    /// Number of source lists that carry at least one path.
    pub fn non_empty_source_lists(&self) -> usize {
        self.paths.iter().filter(|p| !p.is_empty()).count()
    }

    /// Manual pixel offsets for the given number of displays. Includes the
    /// legacy bezel-thickness offsets from old profiles.
    pub fn manual_offsets(&self, num_displays: usize) -> Vec<(i64, i64)> {
        let mut offs = vec![(0i64, 0i64); num_displays];
        if let Some(list) = &self.offsets {
            for (dst, src) in offs.iter_mut().zip(list.iter()) {
                *dst = *src;
            }
        }
        if let Some(bezels) = &self.bezels
            && !bezels.is_empty()
            && self.effective_kind() == EffectiveKind::Advanced
        {
            // Legacy: bezels in the profile are horizontal gaps in mm, the
            // pixel size is derived from the highest PPI (default 100).
            let max_ppi = self
                .ppi
                .as_ref()
                .and_then(|p| {
                    p.iter()
                        .cloned()
                        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))))
                })
                .unwrap_or(100.0);
            let mut cumulative = 0i64;
            for (i, bez_mm) in bezels.iter().enumerate().take(num_displays).skip(1) {
                cumulative += (max_ppi / 25.4 * bez_mm).round_ties_even() as i64;
                offs[i].0 += cumulative;
                // Python also applies the cumulative sum to every following
                // display, replicate that behaviour.
                for off in offs.iter_mut().skip(i + 1) {
                    off.0 += cumulative;
                }
            }
        }
        offs
    }

    pub fn delay_seconds(&self) -> f64 {
        self.delay
            .iter()
            .cloned()
            .find(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(600.0)
    }
}

fn parse_spangroups(value: &str) -> Option<Vec<Vec<usize>>> {
    let mut groups = Vec::new();
    for token in value.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let mut ids = Vec::new();
        for ch in token.chars() {
            if let Some(d) = ch.to_digit(10) {
                ids.push(d as usize);
            } else {
                return None;
            }
        }
        ids.sort_unstable();
        ids.dedup();
        if !ids.is_empty() {
            groups.push(ids);
        }
    }
    if groups.is_empty() {
        None
    } else {
        Some(groups)
    }
}

/// Read the profile if it exists.
pub fn load_profile(path: &Path) -> Result<Profile, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let fallback = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("profile");
    Profile::parse(&text, fallback)
}

/// Sorted list of available profile names (file stems).
pub fn list_profiles(paths: &Paths) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(&paths.profiles_dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) == Some("profile") {
                        p.file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_string())
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    names
}

/// Validate a profile name for use as a file name.
pub fn validate_profile_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Profile name cannot be empty.".into());
    }
    if trimmed.contains(['/', '\\', ';', '=', '\n', '\r']) || trimmed == "." || trimmed == ".." {
        return Err("Profile name contains characters that are not allowed.".into());
    }
    Ok(())
}

pub fn save_profile(paths: &Paths, profile: &Profile) -> Result<PathBuf, String> {
    validate_profile_name(&profile.name)?;
    let path = paths.profile_path(profile.name.trim());
    std::fs::write(&path, profile.to_text()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

pub fn delete_profile(paths: &Paths, name: &str) -> Result<(), String> {
    let path = paths.profile_path(name);
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// Name of the last applied profile, if recorded.
pub fn active_profile(paths: &Paths) -> Option<String> {
    std::fs::read_to_string(paths.running_profile_path())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn write_active_profile(paths: &Paths, name: &str) {
    let _ = std::fs::write(paths.running_profile_path(), format!("{name}\n"));
}

/// Application wide settings, compatible with `general_settings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeneralSettings {
    pub logging: bool,
    pub use_hotkeys: bool,
    pub hk_binding_next: Option<String>,
    pub hk_binding_pause: Option<String>,
    pub set_command: String,
    pub browse_default_dir: String,
    pub show_help: bool,
    pub warn_large_img: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            logging: false,
            use_hotkeys: cfg!(not(target_os = "macos")),
            hk_binding_next: Some("control+super+w".to_string()),
            hk_binding_pause: Some("control+super+shift+p".to_string()),
            set_command: String::new(),
            browse_default_dir: String::new(),
            show_help: true,
            warn_large_img: true,
        }
    }
}

impl GeneralSettings {
    pub fn load(paths: &Paths) -> Self {
        let path = paths.settings_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            let settings = Self::default();
            let _ = settings.save(paths);
            return settings;
        };
        let mut s = Self::default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "logging" => s.logging = value.eq_ignore_ascii_case("true"),
                "use hotkeys" => s.use_hotkeys = value.eq_ignore_ascii_case("true"),
                "next wallpaper hotkey" => {
                    s.hk_binding_next = Some(value.to_string()).filter(|v| !v.is_empty())
                }
                "pause wallpaper hotkey" => {
                    s.hk_binding_pause = Some(value.to_string()).filter(|v| !v.is_empty())
                }
                "set_command" => s.set_command = value.to_string(),
                "browse_default_dir" => s.browse_default_dir = value.to_string(),
                "show_help_at_start" => s.show_help = !value.eq_ignore_ascii_case("false"),
                "warn_large_img" => s.warn_large_img = !value.eq_ignore_ascii_case("false"),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        let mut out = String::new();
        out.push_str(&format!("logging={}\n", self.logging));
        out.push_str(&format!("use hotkeys={}\n", self.use_hotkeys));
        if let Some(hk) = &self.hk_binding_next
            && !hk.is_empty()
        {
            out.push_str(&format!("next wallpaper hotkey={hk}\n"));
        }
        if let Some(hk) = &self.hk_binding_pause
            && !hk.is_empty()
        {
            out.push_str(&format!("pause wallpaper hotkey={hk}\n"));
        }
        out.push_str(&format!("show_help_at_start={}\n", self.show_help));
        out.push_str(&format!("set_command={}\n", self.set_command));
        out.push_str(&format!("browse_default_dir={}\n", self.browse_default_dir));
        out.push_str(&format!("warn_large_img={}\n", self.warn_large_img));
        std::fs::write(paths.settings_path(), out)
    }
}

// ---------------------------------------------------------------------------
// Slideshow file handling
// ---------------------------------------------------------------------------

/// Small deterministic PRNG (SplitMix64) so we do not need the `rand` crate.
#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

fn now_nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut rng = Rng::new(seed);
    for i in (1..items.len()).rev() {
        let j = rng.below(i + 1);
        items.swap(i, j);
    }
}

/// Expand a list of source paths (files and directories, non-recursive) into
/// image files.
pub fn expand_sources(sources: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut missing = Vec::new();
    for src in sources {
        if src.is_file() {
            if is_supported_image(src) {
                files.push(src.clone());
            }
        } else if src.is_dir() {
            let mut dir_files: Vec<PathBuf> = std::fs::read_dir(src)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .filter(|p| p.is_file() && is_supported_image(p))
                        .collect()
                })
                .unwrap_or_default();
            dir_files.sort();
            files.extend(dir_files);
        } else {
            missing.push(src.clone());
        }
    }
    (files, missing)
}

struct ImageList {
    /// Original ordered list after expanding sources.
    files: Vec<PathBuf>,
    counter: usize,
    /// Seed salt per list so different displays do not shuffle identically.
    salt: u64,
}

impl ImageList {
    fn arrange(&mut self, sortmode: SortMode) {
        match sortmode {
            SortMode::Alphabetical => self.files.sort(),
            SortMode::Shuffle => {
                let seed = now_nanos() ^ self.salt;
                shuffle(&mut self.files, seed);
            }
            SortMode::DateSeededShuffle => {
                let hour = now_nanos() / 3_600_000_000_000;
                shuffle(&mut self.files, hour ^ self.salt);
            }
        }
    }

    fn peek(&mut self, sortmode: SortMode) -> Option<PathBuf> {
        if self.files.is_empty() {
            return None;
        }
        if self.counter >= self.files.len() {
            self.counter = 0;
            self.arrange(sortmode);
        }
        self.files.get(self.counter).cloned()
    }

    fn next(&mut self, sortmode: SortMode) -> Option<PathBuf> {
        let f = self.peek(sortmode)?;
        self.counter += 1;
        Some(f)
    }
}

/// Provides the next wallpaper image(s) for a profile, one per display list.
pub struct FileHandler {
    pub paths: Vec<Vec<PathBuf>>,
    pub sortmode: SortMode,
    lists: Vec<ImageList>,
    /// Sources that did not exist when the handler was created.
    pub missing: Vec<PathBuf>,
}

impl FileHandler {
    pub fn new(paths: &[Vec<PathBuf>], sortmode: SortMode) -> Self {
        let mut lists = Vec::new();
        let mut missing = Vec::new();
        for (i, source_list) in paths.iter().enumerate() {
            let (mut files, miss) = expand_sources(source_list);
            missing.extend(miss);
            let mut list = ImageList {
                files: Vec::new(),
                counter: 0,
                salt: 0x1000_0000_0000_0000u64.wrapping_mul(i as u64 + 1),
            };
            // Start from a deterministic order, then arrange per mode.
            files.sort();
            list.files = files;
            list.arrange(sortmode);
            lists.push(list);
        }
        Self {
            paths: paths.to_vec(),
            sortmode,
            lists,
            missing,
        }
    }

    /// Rebuild after sources or sort mode changed.
    pub fn rebuild(&mut self) {
        *self = Self::new(&self.paths, self.sortmode);
    }

    fn all_have_files(&self) -> bool {
        !self.lists.is_empty() && self.lists.iter().all(|l| !l.files.is_empty())
    }

    /// Next image for every display list. Empty when any list has no images.
    pub fn next_files(&mut self) -> Vec<PathBuf> {
        if !self.all_have_files() {
            return Vec::new();
        }
        let mode = self.sortmode;
        let mut out = Vec::with_capacity(self.lists.len());
        for idx in 0..self.lists.len() {
            let mut picked: Option<PathBuf> = None;
            for _attempt in 0..3 {
                match self.lists[idx].next(mode) {
                    Some(f) if f.is_file() => {
                        picked = Some(f);
                        break;
                    }
                    _ => {
                        // The list wrapped around or a file vanished: re-expand
                        // this list from its sources and try again.
                        let (mut files, _) = expand_sources(&self.paths[idx]);
                        files.sort();
                        let salt = self.lists[idx].salt;
                        let mut fresh = ImageList {
                            files,
                            counter: 0,
                            salt,
                        };
                        fresh.arrange(mode);
                        self.lists[idx] = fresh;
                    }
                }
            }
            match picked {
                Some(f) => out.push(f),
                None => return Vec::new(),
            }
        }
        out
    }

    /// Peek at the next image for every list without consuming it.
    pub fn peek_files(&mut self) -> Vec<PathBuf> {
        if !self.all_have_files() {
            return Vec::new();
        }
        let mode = self.sortmode;
        self.lists.iter_mut().filter_map(|l| l.peek(mode)).collect()
    }

    /// All files of the first source list (for thumbnails / counts).
    pub fn first_list_files(&self) -> &[PathBuf] {
        self.lists
            .first()
            .map(|l| l.files.as_slice())
            .unwrap_or(&[])
    }
}

// ---------------------------------------------------------------------------
// CLI profile construction
// ---------------------------------------------------------------------------

/// Build a transient profile from command line arguments, mirroring
/// `CLIProfileData`.
pub fn cli_profile(
    files: &[String],
    advanced: bool,
    perspective: Option<String>,
    spangroups: Option<Vec<Vec<usize>>>,
    offsets: Option<Vec<(i64, i64)>>,
) -> Profile {
    let mut profile = Profile::new("cli");
    if files.len() == 1 && !advanced {
        profile.spanmode = SpanMode::Single;
    } else if advanced {
        profile.spanmode = SpanMode::Advanced;
    } else {
        profile.spanmode = SpanMode::Multi;
    }
    if let Some(p) = perspective {
        profile.perspective = p;
    } else {
        profile.perspective = "default".to_string();
    }
    profile.spangroups = spangroups;
    profile.offsets = offsets;
    profile.slideshow = false;
    let real: Vec<PathBuf> = files
        .iter()
        .map(|f| std::fs::canonicalize(f).unwrap_or_else(|_| PathBuf::from(f)))
        .collect();
    if profile.spanmode == SpanMode::Multi {
        profile.paths = real.into_iter().map(|p| vec![p]).collect();
    } else {
        profile.paths = vec![real];
    }
    profile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_example_profile() {
        let text = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/profiles/example.profile"),
        )
        .unwrap();
        let p = Profile::parse(&text, "x").unwrap();
        assert_eq!(p.name, "example");
        assert_eq!(p.spanmode, SpanMode::Single);
        assert!(p.slideshow);
        assert_eq!(p.delay, vec![120.0]);
        assert_eq!(p.sortmode, SortMode::Shuffle);
        assert_eq!(p.hotkey.as_deref(), Some("control+super+shift+h"));
        assert_eq!(
            p.paths,
            vec![vec![PathBuf::from("/home"), PathBuf::from("/")]]
        );
        assert_eq!(p.effective_kind(), EffectiveKind::Simple);
    }

    #[test]
    fn roundtrip_profile() {
        let mut p = Profile::new("demo");
        p.spanmode = SpanMode::Advanced;
        p.spangroups = Some(vec![vec![0], vec![1, 2]]);
        p.slideshow = false;
        p.delay = vec![30.0, 45.5];
        p.sortmode = SortMode::Alphabetical;
        p.offsets = Some(vec![(0, 0), (40, -100)]);
        p.bezels = Some(vec![1.5, 2.25]);
        p.hotkey = Some("control+alt+w".into());
        p.perspective = "desk".into();
        p.paths = vec![
            vec![PathBuf::from("/a b/c.jpg"), PathBuf::from("/d=e.png")],
            vec![PathBuf::from("/x/y.webp")],
        ];
        let text = p.to_text();
        let q = Profile::parse(&text, "fallback").unwrap();
        assert_eq!(p, q);
        assert!(text.contains("spanmode=advanced"));
        assert!(text.contains("spangroups=0,12"));
        assert!(text.contains("display2paths=/x/y.webp"));
    }

    #[test]
    fn old_offsets_force_advanced() {
        let p = Profile::parse("name=a\nspanmode=single\noffsets=0,0;10,20\n", "a").unwrap();
        assert_eq!(p.effective_kind(), EffectiveKind::Advanced);
        assert_eq!(p.manual_offsets(3), vec![(0, 0), (10, 20), (0, 0)]);
    }

    #[test]
    fn spangroups_multidigit_chars() {
        assert_eq!(
            parse_spangroups("0,12,35"),
            Some(vec![vec![0], vec![1, 2], vec![3, 5]])
        );
        assert_eq!(parse_spangroups("bad"), None);
    }

    #[test]
    fn file_handler_cycles_and_shuffles() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..4 {
            std::fs::write(dir.path().join(format!("img{i}.png")), b"x").unwrap();
        }
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        let mut fh = FileHandler::new(&[vec![dir.path().to_path_buf()]], SortMode::Alphabetical);
        assert_eq!(fh.first_list_files().len(), 4);
        let mut seen = Vec::new();
        for _ in 0..4 {
            let files = fh.next_files();
            assert_eq!(files.len(), 1);
            seen.push(files[0].clone());
        }
        seen.sort();
        assert_eq!(seen.len(), 4);
        // Wraps around and keeps returning files.
        let files = fh.next_files();
        assert_eq!(files.len(), 1);
        assert!(files[0].is_file());
    }

    #[test]
    fn file_handler_missing_source() {
        let fh = FileHandler::new(
            &[vec![PathBuf::from("/definitely/missing/path")]],
            SortMode::Shuffle,
        );
        assert_eq!(fh.missing.len(), 1);
        let mut fh = fh;
        assert!(fh.next_files().is_empty());
    }
}
