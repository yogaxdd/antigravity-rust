//! Locate + spawn core `language_server` Google dari instalasi resmi,
//! lalu tunggu port HTTPS loopback-nya muncul.
//!
//! Host ini TIDAK membundel binary/UI Google apa pun; core selalu diambil
//! dari instalasi Antigravity resmi milik user sendiri.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::host_log;
use crate::win;

/// Versi App minimum yang sudah berisi fix bug SSD (task log di-rewrite
/// penuh tiap detik). Di bawah ini host memberi peringatan keras.
pub const MIN_SAFE_VERSION: (u32, u32, u32) = (2, 40, 1);

pub struct CoreConfig {
    pub core_path: PathBuf,
    pub ide_version: String,
    pub csrf_token: String,
    pub app_data_dir: String,
}

pub struct RunningCore {
    pub child: Child,
    pub port: u16,
    // Job guard harus hidup selama core hidup; drop = core dimatikan kernel.
    pub _job: Option<win::JobGuard>,
}

impl RunningCore {
    pub fn shutdown(&mut self) {
        // Kill manual dulu (bersih + tercatat di log), job object jadi
        // pengaman kedua kalau host mati mendadak sebelum sempat kill.
        match self.child.try_wait() {
            Ok(Some(status)) => {
                host_log!("core sudah berhenti sendiri: {status}");
            }
            _ => {
                host_log!("mematikan core (pid {})...", self.child.id());
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }
}

/// Kandidat path core, urut prioritas: override eksplisit, env, layout baru,
/// layout lama. Mengembalikan path pertama yang ada, atau daftar yang dicoba.
pub fn locate_core(override_path: Option<&Path>) -> Result<PathBuf, Vec<PathBuf>> {
    let mut tried: Vec<PathBuf> = Vec::new();

    if let Some(path) = override_path {
        tried.push(path.to_path_buf());
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        return Err(tried);
    }

    if let Ok(env_path) = std::env::var("AGY_CORE_PATH") {
        if !env_path.trim().is_empty() {
            let path = PathBuf::from(env_path.trim());
            tried.push(path.clone());
            if path.is_file() {
                return Ok(path);
            }
            return Err(tried);
        }
    }

    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data)
            .join("Programs")
            .join("Antigravity");
        // Layout baru (Antigravity 2.x).
        tried.push(
            base.join("resources")
                .join("bin")
                .join("language_server.exe"),
        );
        // Layout lama (extension VS Code-style).
        tried.push(
            base.join("resources")
                .join("app")
                .join("extensions")
                .join("antigravity")
                .join("bin")
                .join("language_server_windows_x64.exe"),
        );
    }

    for candidate in &tried {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }
    Err(tried)
}

/// Path log language_server resmi; Electron membaca URL core dari sini.
pub fn ls_log_path() -> Option<PathBuf> {
    std::env::var("APPDATA").ok().map(|appdata| {
        PathBuf::from(appdata)
            .join("Antigravity")
            .join("logs")
            .join("language_server.log")
    })
}

/// "2.42.1.0" -> (2, 42, 1). None bila tidak bisa diparse.
pub fn parse_version(raw: &str) -> Option<(u32, u32, u32)> {
    let mut parts = raw.trim().split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().unwrap_or("0").parse().ok()?;
    let patch: u32 = parts
        .next()
        .unwrap_or("0")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok()?;
    Some((major, minor, patch))
}

/// Deteksi versi Antigravity dari FileVersionInfo Antigravity.exe di root
/// instalasi (diturunkan dari path core). Tidak andal 100% — pemanggil
/// menyediakan override --ide-version.
pub fn detect_ide_version(core_path: &Path) -> Option<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    // Layout baru: <root>/resources/bin/language_server.exe
    if let Some(root) = core_path.ancestors().nth(3) {
        candidates.push(root.join("Antigravity.exe"));
    }
    // Layout lama: <root>/resources/app/extensions/antigravity/bin/*.exe
    if let Some(root) = core_path.ancestors().nth(6) {
        candidates.push(root.join("Antigravity.exe"));
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local_app_data)
                .join("Programs")
                .join("Antigravity")
                .join("Antigravity.exe"),
        );
    }
    for candidate in candidates {
        if candidate.is_file() {
            if let Some(version) = win::file_version(&candidate) {
                host_log!("versi terdeteksi dari {}: {version}", candidate.display());
                return Some(version);
            }
        }
    }
    None
}

/// UUID v4 dari getrandom untuk csrf_token core.
pub fn new_csrf_token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Fallback lemah hanya bila OS RNG gagal (sangat jarang):
        // campur waktu + pid supaya token tetap tidak bisa ditebak persis.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seed = nanos ^ ((std::process::id() as u128) << 64);
        bytes.copy_from_slice(&seed.to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40; // version 4
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // variant RFC 4122
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

/// Cari pola `127.0.0.1:<port>` / `localhost:<port>` di satu baris log.
/// Port 0 dan port di luar rentang valid diabaikan.
pub fn extract_loopback_port(line: &str) -> Option<u16> {
    for needle in ["127.0.0.1:", "localhost:"] {
        let mut search_from = 0;
        while let Some(found) = line[search_from..].find(needle) {
            let start = search_from + found + needle.len();
            let digits: String = line[start..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(port) = digits.parse::<u32>() {
                if (1024..=65535).contains(&port) {
                    return Some(port as u16);
                }
            }
            search_from = start;
        }
    }
    None
}

fn spawn_output_reader<R: Read + Send + 'static>(
    stream: R,
    label: &'static str,
    port_tx: std::sync::mpsc::Sender<u16>,
) {
    std::thread::spawn(move || {
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    if let Some(port) = extract_loopback_port(&line) {
                        let _ = port_tx.send(port);
                    }
                    crate::log::line(&format!("[core {label}] {line}"));
                }
                Err(_) => break,
            }
        }
    });
}

/// Baca tambahan isi LS log sejak snapshot (hindari port basi run lama).
fn scan_ls_log_tail(path: &Path, snapshot_len: u64) -> Option<u16> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len <= snapshot_len {
        return None;
    }
    file.seek(SeekFrom::Start(snapshot_len)).ok()?;
    let mut tail = String::new();
    file.take(4 * 1024 * 1024).read_to_string(&mut tail).ok()?;
    // Ambil kemunculan terakhir: yang paling baru ditulis core.
    tail.lines().rev().find_map(extract_loopback_port)
}

/// Spawn core dengan flag yang sama seperti host Electron resmi, lalu
/// tunggu port-nya. Error berupa pesan Bahasa Indonesia siap tampil.
pub fn spawn_core(config: &CoreConfig, port_timeout: Duration) -> Result<RunningCore, String> {
    let ls_log = ls_log_path();
    let ls_snapshot = ls_log
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0);

    let mut command = Command::new(&config.core_path);
    command
        .arg("--standalone")
        .arg("--override_ide_name")
        .arg("antigravity")
        .arg("--subclient_type")
        .arg("hub")
        .arg("--override_ide_version")
        .arg(&config.ide_version)
        .arg("--override_user_agent_name")
        .arg("antigravity")
        .arg("--https_server_port")
        .arg("0")
        .arg("--csrf_token")
        .arg(&config.csrf_token)
        .arg("--app_data_dir")
        .arg(&config.app_data_dir)
        .arg("--api_server_url")
        .arg("https://generativelanguage.googleapis.com")
        .arg("--cloud_code_endpoint")
        .arg("https://daily-cloudcode-pa.googleapis.com")
        .arg("--enable_sidecars")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    host_log!(
        "spawn core: {} (ide_version={}, app_data_dir={})",
        config.core_path.display(),
        config.ide_version,
        config.app_data_dir
    );

    let mut child = command.spawn().map_err(|e| {
        format!(
            "Gagal menjalankan core Antigravity di {}.\n\nError: {e}\n\n\
             Pastikan Antigravity resmi terinstall dan bisa dibuka normal dulu.",
            config.core_path.display()
        )
    })?;

    let job = win::assign_to_job(&child);
    if job.is_none() {
        host_log!(
            "PERINGATAN: job object gagal dibuat; core hanya dimatikan manual saat jendela ditutup"
        );
    }

    let (port_tx, port_rx) = channel::<u16>();
    if let Some(stdout) = child.stdout.take() {
        spawn_output_reader(stdout, "stdout", port_tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_output_reader(stderr, "stderr", port_tx.clone());
    }
    drop(port_tx);

    match wait_for_port(
        &mut child,
        &port_rx,
        ls_log.as_deref(),
        ls_snapshot,
        port_timeout,
    ) {
        Ok(port) => {
            host_log!(
                "core siap di https://127.0.0.1:{port}/ (pid {})",
                child.id()
            );
            Ok(RunningCore {
                child,
                port,
                _job: job,
            })
        }
        Err(message) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(message)
        }
    }
}

fn wait_for_port(
    child: &mut Child,
    port_rx: &Receiver<u16>,
    ls_log: Option<&Path>,
    ls_snapshot: u64,
    timeout: Duration,
) -> Result<u16, String> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "Core Antigravity berhenti sendiri sebelum UI siap (status: {status}).\n\n\
                 Cek log host dan log core di %APPDATA%\\Antigravity\\logs\\language_server.log.\n\
                 Coba juga buka Antigravity resmi sekali untuk memastikan instalasinya sehat."
            ));
        }

        match port_rx.recv_timeout(Duration::from_millis(250)) {
            Ok(port) => {
                if wait_tcp_ready(port, Duration::from_secs(10)) {
                    return Ok(port);
                }
                host_log!("port {port} terdeteksi tapi belum bisa dihubungi; lanjut menunggu...");
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {}
        }

        if let Some(path) = ls_log {
            if let Some(port) = scan_ls_log_tail(path, ls_snapshot) {
                host_log!("port {port} ditemukan dari LS log {}", path.display());
                if wait_tcp_ready(port, Duration::from_secs(10)) {
                    return Ok(port);
                }
            }
        }

        if Instant::now() >= deadline {
            return Err(format!(
                "Port UI core tidak muncul dalam {} detik.\n\n\
                 Core mungkin gagal start atau format log-nya berubah di versi ini.\n\
                 Cek log host (folder data AgyHost) dan \
                 %APPDATA%\\Antigravity\\logs\\language_server.log.\n\
                 Naikkan batas waktu dengan --port-timeout <detik> bila laptop sedang lambat.",
                timeout.as_secs()
            ));
        }
    }
}

fn wait_tcp_ready(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    loop {
        if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_ok() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_port_from_url() {
        assert_eq!(
            extract_loopback_port("listening on https://127.0.0.1:45157/ ready"),
            Some(45157)
        );
        assert_eq!(extract_loopback_port("no port here"), None);
        assert_eq!(extract_loopback_port("https://127.0.0.1:0/"), None);
        assert_eq!(
            extract_loopback_port("http://localhost:8080/path"),
            Some(8080)
        );
    }

    #[test]
    fn parse_versions() {
        assert_eq!(parse_version("2.42.1.0"), Some((2, 42, 1)));
        assert_eq!(parse_version("2.40.1"), Some((2, 40, 1)));
        assert_eq!(parse_version("bukan versi"), None);
        assert!(parse_version("2.39.0").unwrap() < MIN_SAFE_VERSION);
    }

    #[test]
    fn csrf_token_shape() {
        let token = new_csrf_token();
        assert_eq!(token.len(), 36);
        assert_eq!(token.as_bytes()[14], b'4');
    }
}
