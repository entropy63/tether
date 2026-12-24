//! A plain text log file. Small, rotated once, and by rule free of personal data:
//! callers log what happened (kinds, counts, seconds), never names, ids or paths.

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 256 * 1024;

pub struct FileLogger {
    path: PathBuf,
    inner: Mutex<Inner>,
}

struct Inner {
    file: Option<File>,
    written: u64,
}

impl FileLogger {
    /// Opens (appending) the log file and installs this as the global logger.
    pub fn install(path: PathBuf) -> Result<(), log::SetLoggerError> {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let logger = FileLogger::open(path);
        log::set_boxed_logger(Box::new(logger))?;
        log::set_max_level(LevelFilter::Info);
        Ok(())
    }

    pub fn open(path: PathBuf) -> Self {
        let file = OpenOptions::new().create(true).append(true).open(&path).ok();
        let written = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        Self { path, inner: Mutex::new(Inner { file, written }) }
    }

    fn rotate(&self, inner: &mut Inner) {
        inner.file = None;
        let mut old = self.path.clone().into_os_string();
        old.push(".1");
        let _ = fs::rename(&self.path, PathBuf::from(old));
        inner.file = OpenOptions::new().create(true).append(true).open(&self.path).ok();
        inner.written = 0;
    }
}

impl Log for FileLogger {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= Level::Info
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = format!("{} {:<5} {}\n", utc_stamp(now_secs()), r.level(), r.args());
        let Ok(mut inner) = self.inner.lock() else { return };
        if inner.written + line.len() as u64 > MAX_BYTES {
            self.rotate(&mut inner);
        }
        if let Some(f) = inner.file.as_mut() {
            if f.write_all(line.as_bytes()).is_ok() {
                inner.written += line.len() as u64;
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(f) = inner.file.as_mut() {
                let _ = f.flush();
            }
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `2026-12-24T15:10:45Z` from Unix seconds (civil-from-days, no date crate needed).
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_known_dates() {
        assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_stamp(1_782_313_845), "2026-06-24T15:10:45Z");
        assert_eq!(utc_stamp(1_798_125_045), "2026-12-24T15:10:45Z");
        assert_eq!(utc_stamp(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn file_logger_writes_and_rotates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tether.log");
        let logger = FileLogger::open(path.clone());
        let rec = |msg: &str| logger.log(&Record::builder().args(format_args!("{msg}")).level(Level::Info).build());
        rec("hello");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.ends_with(" INFO  hello\n"), "{text}");
        let big = "x".repeat(1000);
        for _ in 0..300 {
            rec(&big);
        }
        assert!(dir.path().join("tether.log.1").exists());
        assert!(fs::metadata(&path).unwrap().len() <= MAX_BYTES);
    }

    #[test]
    fn debug_lines_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tether.log");
        let logger = FileLogger::open(path.clone());
        logger.log(&Record::builder().args(format_args!("secret")).level(Level::Debug).build());
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
    }
}
