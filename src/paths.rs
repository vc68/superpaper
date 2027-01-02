//! Filesystem locations used by Superpaper.
//!
//! Layout matches the Python implementation on Linux (`~/.config/superpaper`
//! and `~/.cache/superpaper/temp`) so existing profiles and settings keep
//! working after upgrading.

use std::path::{Path, PathBuf};

const EXAMPLE_PROFILE: &str = include_str!("../assets/profiles/example.profile");
const EXAMPLE_MULTI_PROFILE: &str = include_str!("../assets/profiles/example_multi.profile");

#[derive(Clone, Debug)]
pub struct Paths {
    /// Configuration directory (profiles, general settings, layout database).
    pub config_dir: PathBuf,
    /// Profiles directory.
    pub profiles_dir: PathBuf,
    /// Directory for composed wallpaper images (cache).
    pub temp_dir: PathBuf,
}

impl Paths {
    /// Resolve the platform specific directories and make sure they exist.
    pub fn resolve() -> Self {
        let config_dir = env_path("SUPERPAPER_CONFIG_DIR").unwrap_or_else(default_config_dir);
        let temp_dir = env_path("SUPERPAPER_CACHE_DIR").unwrap_or_else(default_temp_dir);
        let profiles_dir = config_dir.join("profiles");
        let paths = Self {
            config_dir,
            profiles_dir,
            temp_dir,
        };
        let _ = paths.ensure();
        paths
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.temp_dir)?;
        let first_run = !self.profiles_dir.exists();
        std::fs::create_dir_all(&self.profiles_dir)?;
        if first_run {
            // Materialize the bundled example profiles on first start.
            let _ = std::fs::write(self.profiles_dir.join("example.profile"), EXAMPLE_PROFILE);
            let _ = std::fs::write(
                self.profiles_dir.join("example_multi.profile"),
                EXAMPLE_MULTI_PROFILE,
            );
        }
        Ok(())
    }

    pub fn profile_path(&self, name: &str) -> PathBuf {
        self.profiles_dir.join(format!("{name}.profile"))
    }

    pub fn settings_path(&self) -> PathBuf {
        self.config_dir.join("general_settings")
    }

    pub fn layouts_path(&self) -> PathBuf {
        self.config_dir.join("layouts.json")
    }

    pub fn running_profile_path(&self) -> PathBuf {
        self.config_dir.join("running_profile")
    }

    pub fn after_change_script(&self) -> PathBuf {
        self.config_dir.join("run-after-wp-change.py")
    }

    pub fn log_path(&self) -> PathBuf {
        self.temp_dir.join("superpaper.log")
    }

    pub fn exists(path: &Path) -> bool {
        path.exists()
    }
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn home_dir() -> PathBuf {
    env_path("HOME")
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn xdg_dir(env_key: &str, fallback_rel: &str) -> PathBuf {
    match env_path(env_key) {
        Some(dir) if dir.is_absolute() => dir,
        _ => home_dir().join(fallback_rel),
    }
}

pub fn default_config_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        env_path("LOCALAPPDATA")
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"))
            .join("Superpaper")
    } else if cfg!(target_os = "macos") {
        home_dir()
            .join("Library")
            .join("Application Support")
            .join("superpaper")
    } else {
        xdg_dir("XDG_CONFIG_HOME", ".config").join("superpaper")
    }
}

pub fn default_temp_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        env_path("LOCALAPPDATA")
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"))
            .join("Superpaper")
            .join("temp")
    } else if cfg!(target_os = "macos") {
        home_dir()
            .join("Library")
            .join("Caches")
            .join("superpaper")
            .join("temp")
    } else {
        xdg_dir("XDG_CACHE_HOME", ".cache")
            .join("superpaper")
            .join("temp")
    }
}
