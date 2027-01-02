//! 日志：写入 stderr / 日志文件，并保留一份内存环形缓冲供界面「诊断日志」查看。
//!
//! - 默认级别：Info（界面内的诊断日志始终可用）
//! - `debug=true` 或启用日志设置时，Info 级别的日志也会输出到 stderr / 日志文件
//! - Warn 及以上始终输出到 stderr

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};

const RING_CAPACITY: usize = 800;

static RING: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static FILE: OnceLock<Mutex<Option<File>>> = OnceLock::new();
static LOG_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static DEBUG_STDERR: AtomicBool = AtomicBool::new(false);

fn ring() -> &'static Mutex<VecDeque<String>> {
    RING.get_or_init(|| Mutex::new(VecDeque::with_capacity(RING_CAPACITY)))
}

fn file_slot() -> &'static Mutex<Option<File>> {
    FILE.get_or_init(|| Mutex::new(None))
}

fn path_slot() -> &'static Mutex<Option<PathBuf>> {
    LOG_PATH.get_or_init(|| Mutex::new(None))
}

struct Logger;

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "[{}] [{:<5}] {}: {}",
            now_string(),
            record.level(),
            record.target(),
            record.args()
        );
        // 环形缓冲（界面里可查看）
        if let Ok(mut r) = ring().lock() {
            if r.len() >= RING_CAPACITY {
                r.pop_front();
            }
            r.push_back(line.clone());
        }
        // stderr：警告以上始终输出，Info 仅在调试/启用日志时输出
        let to_stderr = match record.level() {
            Level::Error | Level::Warn => true,
            _ => DEBUG_STDERR.load(Ordering::Relaxed),
        };
        if to_stderr {
            let _ = writeln!(std::io::stderr(), "{line}");
        }
        // 日志文件
        if let Ok(mut guard) = file_slot().lock()
            && let Some(file) = guard.as_mut()
        {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = file_slot().lock()
            && let Some(file) = guard.as_mut()
        {
            let _ = file.flush();
        }
    }
}

/// 初始化日志系统。`debug` 让 Info 级别也输出到 stderr；`log_file` 额外写入日志文件。
pub fn init(debug: bool, log_file: Option<&Path>) {
    DEBUG_STDERR.store(debug, Ordering::Relaxed);
    if let Some(path) = log_file {
        set_file(Some(path));
    }
    let logger = Logger;
    let _ = log::set_boxed_logger(Box::new(logger));
    log::set_max_level(LevelFilter::Info);
}

/// 运行时开启 / 关闭日志文件（界面里切换「启用日志」时调用）。
pub fn set_file(path: Option<&Path>) {
    let mut guard = file_slot().lock().unwrap_or_else(|e| e.into_inner());
    *guard = path.and_then(|p| {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        File::create(p).ok()
    });
    let mut pguard = path_slot().lock().unwrap_or_else(|e| e.into_inner());
    *pguard = path.map(|p| p.to_path_buf());
}

/// 当前日志文件路径（未启用时为 None）。
pub fn log_path() -> Option<PathBuf> {
    path_slot().lock().ok().and_then(|g| g.clone())
}

/// 最近的日志（旧 → 新）。
pub fn recent_lines() -> Vec<String> {
    ring()
        .lock()
        .map(|r| r.iter().cloned().collect())
        .unwrap_or_default()
}

/// 清空内存中的诊断日志（不影响日志文件）。
pub fn clear_ring() {
    if let Ok(mut r) = ring().lock() {
        r.clear();
    }
}

fn now_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// 公历日期（Howard Hinnant 的 civil_from_days 算法）。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19723), (2024, 1, 1));
        assert_eq!(civil_from_days(20454), (2026, 1, 1));
    }
}
