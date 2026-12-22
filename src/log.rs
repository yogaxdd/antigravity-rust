//! Log host sederhana ke file (folder data AgyHost sendiri) + stderr.
//! Sengaja tanpa crate logging: kebutuhan v0.1 cuma jejak debug yang jelas.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static LOG_FILE: OnceLock<Mutex<File>> = OnceLock::new();

pub fn init(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = LOG_FILE.set(Mutex::new(file));
    }
}

fn timestamp() -> String {
    // Epoch detik cukup untuk korelasi log; format tanggal lokal butuh crate
    // tambahan dan tidak penting untuk v0.1.
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

pub fn line(msg: &str) {
    let rendered = format!("[{}] {}\n", timestamp(), msg);
    eprint!("{rendered}");
    if let Some(file) = LOG_FILE.get() {
        if let Ok(mut guard) = file.lock() {
            let _ = guard.write_all(rendered.as_bytes());
            let _ = guard.flush();
        }
    }
}

#[macro_export]
macro_rules! host_log {
    ($($arg:tt)*) => {
        $crate::log::line(&format!($($arg)*))
    };
}
