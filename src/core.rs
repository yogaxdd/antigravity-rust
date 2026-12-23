//! Locate + spawn core `language_server` Google dari instalasi resmi,
//! lalu tunggu port loopback-nya muncul dan probe skemanya (HTTP/HTTPS).
//!
//! Host ini TIDAK membundel binary/UI Google apa pun; core selalu diambil
//! dari instalasi Antigravity resmi milik user sendiri.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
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
    /// Slug profil aktif (untuk log; default = perilaku lama persis).
    pub profile_slug: String,
    /// Env isolasi profil tambahan (HOME/USERPROFILE/APPDATA/dll). Kosong untuk
    /// profil default: core mewarisi env asli, login+data resmi kebawa.
    pub home_env: Vec<(&'static str, String)>,
}

/// Skema yang benar-benar dilayani core di port loopback-nya.
/// Jangan diasumsikan: tes LOQ pertama (22 Des 2026) menunjukkan core
/// membalas plain HTTP padahal host membuka https, hasilnya
/// ERR_SSL_PROTOCOL_ERROR di WebView2. Karena itu skema di-probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiScheme {
    Http,
    Https,
}

impl UiScheme {
    pub fn as_str(self) -> &'static str {
        match self {
            UiScheme::Http => "http",
            UiScheme::Https => "https",
        }
    }
}

/// Satu kandidat port loopback core dari output/log core.
///
/// Core membuka DUA port: port HTTP (extension/RPC, root-nya membalas
/// "unauthorized" karena RPC butuh header x-codeium-csrf-token) dan port
/// HTTPS yang melayani UI embedded. Tes LOQ v0.2.1 (22 Des 2026) kena
/// black screen "unauthorized" karena host memakai port pertama yang
/// ter-parse — ternyata port HTTP. Karena itu semua kandidat dikumpulkan
/// dulu, diklasifikasi, dan port HTTPS yang dipilih untuk UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortCandidate {
    pub port: u16,
    /// Petunjuk skema dari teks baris log di sekitar port (bila ada).
    pub hint: Option<UiScheme>,
    /// Asal kandidat: "stdout" / "stderr" / "ls-log".
    pub source: &'static str,
}

/// Kandidat + hasil probe skema sungguhan ke port-nya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedCandidate {
    pub candidate: PortCandidate,
    pub probed: Option<UiScheme>,
}

impl ClassifiedCandidate {
    /// Tingkat prioritas untuk UI (kecil = lebih diutamakan):
    /// HTTPS terbukti probe > HTTPS dari petunjuk log > HTTP terbukti
    /// (fallback) > HTTP dari petunjuk > tidak diketahui.
    fn tier(&self) -> u8 {
        match (self.probed, self.candidate.hint) {
            (Some(UiScheme::Https), _) => 0,
            (None, Some(UiScheme::Https)) => 1,
            (Some(UiScheme::Http), _) => 2,
            (None, Some(UiScheme::Http)) => 3,
            (None, None) => 4,
        }
    }

    fn scheme(&self) -> UiScheme {
        self.probed
            .or(self.candidate.hint)
            .unwrap_or(UiScheme::Https)
    }

    fn reason(&self) -> &'static str {
        match self.tier() {
            0 => "port HTTPS terbukti dari probe",
            1 => "port HTTPS dari petunjuk log",
            2 => "fallback port HTTP terbukti dari probe",
            3 => "fallback port HTTP dari petunjuk log",
            _ => "skema tidak diketahui, default HTTPS",
        }
    }
}

/// Urutkan kandidat untuk UI: HTTPS dulu, HTTP hanya fallback terakhir.
/// Urutan asli dipertahankan di dalam tingkat yang sama.
pub fn ranked_candidates(candidates: &[ClassifiedCandidate]) -> Vec<(u16, UiScheme, &'static str)> {
    let mut indexed: Vec<(usize, &ClassifiedCandidate)> = candidates.iter().enumerate().collect();
    indexed.sort_by_key(|(idx, c)| (c.tier(), *idx));
    indexed
        .into_iter()
        .map(|(_, c)| (c.candidate.port, c.scheme(), c.reason()))
        .collect()
}

/// Pilih kandidat UI terbaik: (port, skema, alasan).
pub fn choose_ui_candidate(
    candidates: &[ClassifiedCandidate],
) -> Option<(u16, UiScheme, &'static str)> {
    ranked_candidates(candidates).into_iter().next()
}

pub struct RunningCore {
    pub child: Child,
    pub port: u16,
    pub scheme: UiScheme,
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
                let pid = self.child.id();
                host_log!("mematikan core lama (pid {pid}) sebelum spawn berikutnya...");
                let _ = self.child.kill();
                // Tunggu exit sungguhan (maks 5 dtk) supaya port/state
                // core lama tidak kepakai core profil berikutnya.
                let deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    match self.child.try_wait() {
                        Ok(Some(status)) => {
                            host_log!("core lama (pid {pid}) sudah mati: {status}");
                            break;
                        }
                        _ if Instant::now() >= deadline => {
                            host_log!(
                                "PERINGATAN: core lama (pid {pid}) belum mati sesudah 5 dtk; lanjut spawn"
                            );
                            break;
                        }
                        _ => std::thread::sleep(Duration::from_millis(50)),
                    }
                }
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
    extract_port_candidates(line, "log")
        .into_iter()
        .next()
        .map(|c| c.port)
}

fn valid_port(digits: &str) -> Option<u16> {
    let port: u32 = digits.parse().ok()?;
    if (1024..=65535).contains(&port) {
        Some(port as u16)
    } else {
        None
    }
}

/// Petunjuk skema dari kata kunci terdekat dengan posisi port di baris
/// log (lowercase): https/tls/ssl -> HTTPS; http polos/extension -> HTTP
/// (extension server core adalah RPC HTTP). Kata kunci yang paling dekat
/// menang, supaya baris berisi dua port tidak tertukar petunjuknya.
fn hint_near(lower: &str, pos: usize) -> Option<UiScheme> {
    let mut best: Option<(usize, UiScheme)> = None;
    let mut consider = |idx: usize, scheme: UiScheme| {
        let dist = idx.abs_diff(pos);
        if dist <= 96 && best.map(|(d, _)| dist < d).unwrap_or(true) {
            best = Some((dist, scheme));
        }
    };
    for (idx, _) in lower.match_indices("https") {
        consider(idx, UiScheme::Https);
    }
    for (idx, _) in lower.match_indices("http") {
        // "https" sudah ditangani di atas; jangan hitung sebagai http.
        if !lower[idx..].starts_with("https") {
            consider(idx, UiScheme::Http);
        }
    }
    for kw in ["tls", "ssl"] {
        for (idx, _) in lower.match_indices(kw) {
            consider(idx, UiScheme::Https);
        }
    }
    for (idx, _) in lower.match_indices("extension") {
        consider(idx, UiScheme::Http);
    }
    best.map(|(_, scheme)| scheme)
}

/// Semua kandidat port dari satu baris output/log core, beserta petunjuk
/// skemanya. Menangani bentuk URL loopback (`https://127.0.0.1:<port>`,
/// `http://localhost:<port>`) dan bentuk prosa core
/// ("listening on random port at <port> for HTTPS",
/// "--extension_server_port <port>").
pub fn extract_port_candidates(line: &str, source: &'static str) -> Vec<PortCandidate> {
    let lower = line.to_ascii_lowercase();
    let mut out: Vec<PortCandidate> = Vec::new();
    let push = |out: &mut Vec<PortCandidate>, port: u16, hint: Option<UiScheme>| {
        if let Some(existing) = out.iter_mut().find(|c| c.port == port) {
            // Petunjuk HTTPS menang atas HTTP untuk port yang sama:
            // URL https eksplisit lebih bisa dipercaya daripada kata
            // "http" yang kebetulan dekat.
            if hint == Some(UiScheme::Https) || existing.hint.is_none() {
                existing.hint = hint;
            }
        } else {
            out.push(PortCandidate { port, hint, source });
        }
    };

    for needle in ["127.0.0.1:", "localhost:"] {
        let mut search_from = 0;
        while let Some(found) = lower[search_from..].find(needle) {
            let idx = search_from + found;
            let start = idx + needle.len();
            let digits: String = lower[start..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Some(port) = valid_port(&digits) {
                // Skema URL eksplisit tepat sebelum host adalah petunjuk
                // terkuat; selain itu kata kunci terdekat.
                let hint = if lower[..idx].ends_with("https://") {
                    Some(UiScheme::Https)
                } else if lower[..idx].ends_with("http://") {
                    Some(UiScheme::Http)
                } else {
                    hint_near(&lower, idx)
                };
                push(&mut out, port, hint);
            }
            search_from = start;
        }
    }

    // Bentuk prosa: "port at 45157 for HTTPS", "port: 1234",
    // "extension_server_port 1234", "https_server_port=1234".
    for (idx, _) in lower.match_indices("port") {
        let rest = &lower[idx + 4..];
        let trimmed = rest
            .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '=' | '"' | '\''));
        let trimmed = trimmed.strip_prefix("at ").unwrap_or(trimmed);
        let trimmed = trimmed.trim_start();
        let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Some(port) = valid_port(&digits) {
            // Nama flag majemuk adalah petunjuk pasti dan mengalahkan
            // kata kunci terdekat (flag berikutnya bisa lebih dekat).
            let before = &lower[..idx];
            let hint = if before.ends_with("extension_server_") || before.ends_with("http_server_")
            {
                Some(UiScheme::Http)
            } else if before.ends_with("https_server_") {
                Some(UiScheme::Https)
            } else {
                hint_near(&lower, idx)
            };
            push(&mut out, port, hint);
        }
    }

    out
}

/// Gabungkan kandidat baru ke daftar; true bila port-nya baru atau
/// petunjuknya berubah (perlu probe/klasifikasi ulang).
fn merge_candidate(list: &mut Vec<ClassifiedCandidate>, new: PortCandidate) -> bool {
    if let Some(existing) = list.iter_mut().find(|c| c.candidate.port == new.port) {
        let upgraded = matches!(
            (existing.candidate.hint, new.hint),
            (None, Some(_)) | (Some(UiScheme::Http), Some(UiScheme::Https))
        );
        if upgraded {
            existing.candidate.hint = new.hint;
            return true;
        }
        return false;
    }
    list.push(ClassifiedCandidate {
        candidate: new,
        probed: None,
    });
    true
}

/// Redaksi baris log core sebelum ditulis ke log host: query string
/// URL dibuang (URL auth Google + callback localhost membawa
/// state/code), dan nilai kunci sensitif (state/code/token/csrf)
/// diganti `<redacted>`. Host tidak pernah mencatat state/code/token.
pub fn redact_sensitive(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    // 1) Query string URL: https://host/path?<redacted>
    while let Some(q) = rest.find('?') {
        // Hanya anggap query bila sebelum '?' ada "://" di token yang sama.
        let before = &rest[..q];
        let token_start = before
            .rfind(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .map(|i| i + 1)
            .unwrap_or(0);
        if before[token_start..].contains("://") {
            out.push_str(&rest[..=q]);
            out.push_str("<redacted>");
            let after = &rest[q + 1..];
            let end = after
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                .unwrap_or(after.len());
            rest = &after[end..];
        } else {
            out.push_str(&rest[..=q]);
            rest = &rest[q + 1..];
        }
    }
    out.push_str(rest);
    // 2) Pasangan kunci sensitif di luar URL.
    for key in [
        "state=",
        "code=",
        "access_token=",
        "refresh_token=",
        "id_token=",
        "csrf_token=",
        "csrf=",
        "token=",
    ] {
        let mut result = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(pos) = rest.find(key) {
            // Hindari mencocokkan di tengah kata lain (mis. "encode=").
            let boundary = pos == 0
                || !rest[..pos]
                    .chars()
                    .last()
                    .map(|c| c.is_ascii_alphanumeric() || c == '_')
                    .unwrap_or(false);
            result.push_str(&rest[..pos + key.len()]);
            let after = &rest[pos + key.len()..];
            if boundary && !after.starts_with("<redacted>") {
                let end = after
                    .find(|c: char| {
                        c.is_whitespace() || c == '&' || c == '"' || c == '\'' || c == ','
                    })
                    .unwrap_or(after.len());
                if end > 0 {
                    result.push_str("<redacted>");
                    rest = &after[end..];
                    continue;
                }
            }
            rest = after;
        }
        result.push_str(rest);
        out = result;
    }
    out
}

/// URL yang diminta core untuk dibuka host, pola resmi host Electron
/// (`ANTIGRAVITY_OPEN_URL: <url>` di stdout core, mis. sign-in).
/// Hanya http/https yang diterima; sisanya ditolak.
pub fn extract_open_url(line: &str) -> Option<String> {
    let rest = line.split("ANTIGRAVITY_OPEN_URL:").nth(1)?.trim_start();
    let url = rest.split_whitespace().next()?;
    if url.starts_with("https://") || url.starts_with("http://") {
        Some(url.to_string())
    } else {
        None
    }
}

fn spawn_output_reader<R: Read + Send + 'static>(
    stream: R,
    label: &'static str,
    port_tx: std::sync::mpsc::Sender<PortCandidate>,
) {
    std::thread::spawn(move || {
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    for candidate in extract_port_candidates(&line, label) {
                        let _ = port_tx.send(candidate);
                    }
                    // Core minta host membuka URL (mis. sign-in Google):
                    // buka di browser default seperti host Electron
                    // resmi. Callback localhost-nya urusan core yang
                    // sedang jalan — host tidak membunuh core selama
                    // login berlangsung.
                    if let Some(url) = extract_open_url(&line) {
                        // Daftarkan port redirect_uri listener core
                        // terbaru ke callback proxy persisten host.
                        let _ = crate::callback_proxy::register_auth_url(&url);
                        host_log!(
                            "core meminta buka URL di browser default: {}",
                            redact_sensitive(&url)
                        );
                        if !win::open_external(&url) {
                            host_log!("PERINGATAN: gagal membuka browser default untuk URL core");
                        }
                    }
                    crate::log::line(&format!("[core {label}] {}", redact_sensitive(&line)));
                }
                Err(_) => break,
            }
        }
    });
}

/// Baca tambahan isi LS log sejak snapshot (hindari port basi run lama)
/// dan kembalikan SEMUA kandidat port di dalamnya, urut kemunculan.
fn scan_ls_log_tail(path: &Path, snapshot_len: u64) -> Vec<PortCandidate> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };
    if meta.len() <= snapshot_len {
        return Vec::new();
    }
    if file.seek(SeekFrom::Start(snapshot_len)).is_err() {
        return Vec::new();
    }
    let mut tail = String::new();
    if file
        .take(4 * 1024 * 1024)
        .read_to_string(&mut tail)
        .is_err()
    {
        return Vec::new();
    }
    let mut out: Vec<ClassifiedCandidate> = Vec::new();
    for line in tail.lines() {
        for candidate in extract_port_candidates(line, "ls-log") {
            merge_candidate(&mut out, candidate);
        }
    }
    out.into_iter().map(|c| c.candidate).collect()
}

/// Klasifikasi respons probe HTTP polos ke port core.
/// - Diawali `HTTP/` -> server plain HTTP.
/// - Byte lain (mis. record TLS alert 0x15) -> server TLS/HTTPS; dia
///   menolak request polos kita di level protokol.
/// - Kosong -> belum bisa disimpulkan (koneksi ditutup/reset/timeout),
///   pemanggil retry dulu sebelum menyerah ke default HTTPS.
pub fn classify_probe_response(bytes: &[u8]) -> Option<UiScheme> {
    if bytes.is_empty() {
        return None;
    }
    if bytes.starts_with(b"HTTP/") {
        Some(UiScheme::Http)
    } else {
        Some(UiScheme::Https)
    }
}

fn probe_snippet(bytes: &[u8]) -> String {
    if bytes.starts_with(b"HTTP/") {
        let text = String::from_utf8_lossy(bytes);
        let first_line = text.lines().next().unwrap_or("").trim();
        first_line.chars().take(120).collect()
    } else {
        let hex: Vec<String> = bytes.iter().take(8).map(|b| format!("{b:02x}")).collect();
        format!("byte awal non-HTTP: {}", hex.join(" "))
    }
}

/// Satu percobaan probe: GET / polos tanpa csrf (token tidak pernah
/// masuk request probe/log). None = belum konklusif, retry.
fn probe_once(port: u16) -> Option<(UiScheme, String)> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream =
        std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(700)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(700)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(700)));
    let request = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return None;
    }
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() >= 1024 || buf.starts_with(b"HTTP/") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    classify_probe_response(&buf).map(|scheme| (scheme, probe_snippet(&buf)))
}

/// Probe skema satu kandidat port dengan retry terbatas. None = belum
/// konklusif (port belum siap / respons kosong), bukan bukti HTTP.
pub fn probe_candidate(port: u16, attempts: u32) -> Option<UiScheme> {
    for attempt in 1..=attempts {
        if let Some((scheme, snippet)) = probe_once(port) {
            host_log!(
                "probe kandidat port {port}: {} ({snippet}) [percobaan {attempt}]",
                scheme.as_str()
            );
            return Some(scheme);
        }
        if attempt < attempts {
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    host_log!("probe kandidat port {port}: belum konklusif setelah {attempts} percobaan");
    None
}

/// Probe skema UI core dengan retry (core bisa saja belum siap menerima
/// koneksi saat port pertama ter-parse). Bila semua percobaan tidak
/// konklusif, default HTTPS seperti asumsi lama dan catat di log.
pub fn probe_ui_scheme(port: u16) -> UiScheme {
    probe_candidate(port, 8).unwrap_or_else(|| {
        host_log!("probe skema port {port}: tidak konklusif; default https (perilaku lama)");
        UiScheme::Https
    })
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

    let mut command = crate::win::hidden_command(&config.core_path);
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

    for (key, value) in &config.home_env {
        // Folder profil dibuat pemanggil (profile_dirs); isinya
        // (state+token) murni urusan core, host tidak membaca token.
        command.env(key, value);
    }
    // Diagnostik isolasi profil (tanpa token): env yang benar-benar
    // dipasang ke core, supaya devlog/log membuktikan profil aktif.
    let env_summary = if config.home_env.is_empty() {
        "warisi env asli (profil default)".to_string()
    } else {
        config
            .home_env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    host_log!(
        "spawn core: {} (ide_version={}, app_data_dir={}, profil={}, env: {})",
        config.core_path.display(),
        config.ide_version,
        config.app_data_dir,
        config.profile_slug,
        env_summary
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

    let (port_tx, port_rx) = channel::<PortCandidate>();
    if let Some(stdout) = child.stdout.take() {
        spawn_output_reader(stdout, "stdout", port_tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_output_reader(stderr, "stderr", port_tx.clone());
    }
    drop(port_tx);

    match wait_for_ui_port(
        &mut child,
        &port_rx,
        ls_log.as_deref(),
        ls_snapshot,
        port_timeout,
    ) {
        Ok((port, scheme)) => {
            host_log!(
                "core siap di {}://127.0.0.1:{port}/ (pid {})",
                scheme.as_str(),
                child.id()
            );
            Ok(RunningCore {
                child,
                port,
                scheme,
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

fn log_candidates(candidates: &[ClassifiedCandidate], chosen: Option<u16>) {
    for c in candidates {
        host_log!(
            "kandidat port {} (sumber {}, petunjuk {}, probe {}){}",
            c.candidate.port,
            c.candidate.source,
            c.candidate.hint.map(|h| h.as_str()).unwrap_or("-"),
            c.probed.map(|h| h.as_str()).unwrap_or("-"),
            if chosen == Some(c.candidate.port) {
                " <- DIPILIH untuk UI"
            } else {
                ""
            }
        );
    }
}

fn tcp_ready_once(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_ok()
}

/// Tunggu kandidat port core, kumpulkan semuanya selama jendela singkat
/// sesudah kandidat pertama (core membuka port HTTP RPC dan port HTTPS
/// UI; urutan log tidak bisa dipercaya), lalu pilih port HTTPS untuk UI.
/// Port HTTP hanya fallback terakhir. Mengembalikan (port, skema).
fn wait_for_ui_port(
    child: &mut Child,
    port_rx: &Receiver<PortCandidate>,
    ls_log: Option<&Path>,
    ls_snapshot: u64,
    timeout: Duration,
) -> Result<(u16, UiScheme), String> {
    /// Jendela pengumpulan sesudah kandidat pertama: cukup untuk port
    /// kedua core muncul di log, tidak lama terasa di splash.
    const COLLECT_WINDOW: Duration = Duration::from_secs(3);

    let deadline = Instant::now() + timeout;
    let mut candidates: Vec<ClassifiedCandidate> = Vec::new();
    let mut collect_deadline: Option<Instant> = None;
    let mut last_ls_scan = Instant::now() - Duration::from_secs(1);

    // Klasifikasi kandidat yang baru/berubah; kembalikan pilihan HTTPS
    // yang sudah bisa dihubungi bila ada (boleh langsung dipakai).
    fn classify_new(candidates: &mut [ClassifiedCandidate]) {
        for c in candidates.iter_mut() {
            if c.probed.is_none() {
                c.probed = probe_candidate(c.candidate.port, 2);
            }
        }
    }

    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "Core Antigravity berhenti sendiri sebelum UI siap (status: {status}).\n\n\
                 Cek log host dan log core di %APPDATA%\\Antigravity\\logs\\language_server.log.\n\
                 Coba juga buka Antigravity resmi sekali untuk memastikan instalasinya sehat."
            ));
        }

        let mut changed = false;
        match port_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(candidate) => {
                host_log!(
                    "kandidat port {} dari {} (petunjuk {})",
                    candidate.port,
                    candidate.source,
                    candidate.hint.map(|h| h.as_str()).unwrap_or("-")
                );
                changed = merge_candidate(&mut candidates, candidate);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {}
        }
        // Kuras kandidat lain yang sudah antre tanpa menunggu.
        while let Ok(candidate) = port_rx.try_recv() {
            host_log!(
                "kandidat port {} dari {} (petunjuk {})",
                candidate.port,
                candidate.source,
                candidate.hint.map(|h| h.as_str()).unwrap_or("-")
            );
            changed |= merge_candidate(&mut candidates, candidate);
        }

        if last_ls_scan.elapsed() >= Duration::from_millis(500) {
            last_ls_scan = Instant::now();
            if let Some(path) = ls_log {
                for candidate in scan_ls_log_tail(path, ls_snapshot) {
                    if merge_candidate(&mut candidates, candidate.clone()) {
                        host_log!(
                            "kandidat port {} dari LS log {} (petunjuk {})",
                            candidate.port,
                            path.display(),
                            candidate.hint.map(|h| h.as_str()).unwrap_or("-")
                        );
                        changed = true;
                    }
                }
            }
        }

        if !candidates.is_empty() && collect_deadline.is_none() {
            collect_deadline = Some(Instant::now() + COLLECT_WINDOW);
            host_log!(
                "kandidat pertama ketemu; mengumpulkan kandidat port lain selama {} detik                  (UI ada di port HTTPS, port HTTP RPC membalas unauthorized)",
                COLLECT_WINDOW.as_secs()
            );
        }

        if changed {
            classify_new(&mut candidates);
            // Port HTTPS ketemu dan bisa dihubungi: langsung pakai,
            // tidak perlu menunggu jendela pengumpulan habis.
            if let Some((port, scheme, reason)) = choose_ui_candidate(&candidates) {
                if scheme == UiScheme::Https && tcp_ready_once(port) {
                    log_candidates(&candidates, Some(port));
                    host_log!("memilih port UI {port} ({reason})");
                    return Ok((port, scheme));
                }
            }
        }

        let collect_done = collect_deadline
            .map(|d| Instant::now() >= d)
            .unwrap_or(false);
        if collect_done || Instant::now() >= deadline {
            if candidates.is_empty() {
                break;
            }
            // Klasifikasi final dengan retry lebih sabar, lalu coba
            // kandidat urut prioritas (HTTPS dulu, HTTP fallback).
            for c in candidates.iter_mut() {
                if c.probed.is_none() {
                    c.probed = probe_candidate(c.candidate.port, 4);
                }
            }
            for (port, scheme, reason) in ranked_candidates(&candidates) {
                if scheme == UiScheme::Http {
                    host_log!(
                        "PERINGATAN: tidak ada kandidat port HTTPS; fallback ke port HTTP {port}.                          Bila UI menampilkan unauthorized, core versi ini mungkin hanya                          melayani UI di port HTTPS yang tidak terdeteksi — kirim log host."
                    );
                }
                if wait_tcp_ready(port, Duration::from_secs(10)) {
                    log_candidates(&candidates, Some(port));
                    host_log!("memilih port UI {port} ({reason})");
                    return Ok((port, scheme));
                }
                host_log!("kandidat port {port} belum bisa dihubungi; coba kandidat berikutnya");
            }
            log_candidates(&candidates, None);
            return Err(
                "Port core terdeteksi tapi tidak ada yang bisa dihubungi.\n\n\
                 Cek log host (folder data AgyHost) untuk daftar kandidat port-nya,\
                 lalu coba lagi. Bila berulang, buka Antigravity resmi sekali untuk\
                 memastikan instalasinya sehat."
                    .to_string(),
            );
        }
    }

    Err(format!(
        "Port UI core tidak muncul dalam {} detik.\n\n\
         Core mungkin gagal start atau format log-nya berubah di versi ini.\n\
         Cek log host (folder data AgyHost) dan \
         %APPDATA%\\Antigravity\\logs\\language_server.log.\n\
         Naikkan batas waktu dengan --port-timeout <detik> bila laptop sedang lambat.",
        timeout.as_secs()
    ))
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
    fn redact_auth_log_lines() {
        // URL auth Google: query (state/code_challenge/...) dibuang.
        let line = "open https://accounts.google.com/o/oauth2/auth?client_id=x&state=RAHASIA&code_challenge=abc now";
        let redacted = redact_sensitive(line);
        assert!(!redacted.contains("RAHASIA"), "{redacted}");
        assert!(!redacted.contains("code_challenge"), "{redacted}");
        assert!(redacted.contains("https://accounts.google.com/o/oauth2/auth?<redacted>"));
        // Callback localhost: state/code tidak boleh masuk log host.
        let line = "GET http://localhost:38871/auth/callback?state=RAHASIA&code=RAHASIA2 HTTP/1.1";
        let redacted = redact_sensitive(line);
        assert!(!redacted.contains("RAHASIA"), "{redacted}");
        // Pasangan kunci sensitif di luar URL.
        let redacted = redact_sensitive("auth done access_token=RAHASIA refresh_token=RAHASIA2 ok");
        assert!(!redacted.contains("RAHASIA"), "{redacted}");
        assert!(redacted.contains("access_token=<redacted>"));
        // Baris biasa tidak berubah; "encode=" bukan "code=".
        assert_eq!(
            redact_sensitive("listening on random port at 45157 for HTTPS"),
            "listening on random port at 45157 for HTTPS"
        );
        assert_eq!(redact_sensitive("encode=utf8"), "encode=utf8");
    }

    #[test]
    fn extract_open_url_official_pattern() {
        assert_eq!(
            extract_open_url("ANTIGRAVITY_OPEN_URL: https://accounts.google.com/o/oauth2/auth?x=1")
                .as_deref(),
            Some("https://accounts.google.com/o/oauth2/auth?x=1")
        );
        assert_eq!(
            extract_open_url("ANTIGRAVITY_OPEN_URL: file:///etc/passwd"),
            None
        );
        assert_eq!(extract_open_url("baris biasa"), None);
    }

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
    fn classify_probe_responses() {
        assert_eq!(
            classify_probe_response(b"HTTP/1.1 401 Unauthorized\r\n"),
            Some(UiScheme::Http)
        );
        assert_eq!(
            classify_probe_response(b"HTTP/1.0 200 OK\r\n"),
            Some(UiScheme::Http)
        );
        // TLS alert record: 0x15 0x03 0x03 ...
        assert_eq!(
            classify_probe_response(&[0x15, 0x03, 0x03, 0x00, 0x02, 0x02, 0x28]),
            Some(UiScheme::Https)
        );
        assert_eq!(classify_probe_response(b""), None);
    }

    #[test]
    fn probe_detects_plain_http_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        assert_eq!(probe_ui_scheme(port), UiScheme::Http);
    }

    fn classified(
        port: u16,
        hint: Option<UiScheme>,
        probed: Option<UiScheme>,
    ) -> ClassifiedCandidate {
        ClassifiedCandidate {
            candidate: PortCandidate {
                port,
                hint,
                source: "test",
            },
            probed,
        }
    }

    #[test]
    fn extract_two_ports_http_first_then_https() {
        // Urutan log yang bikin black screen "unauthorized" di v0.2.1:
        // port HTTP RPC muncul duluan, port HTTPS UI belakangan.
        let mut list: Vec<ClassifiedCandidate> = Vec::new();
        for line in [
            "Language server listening on random port at 51234 for HTTP",
            "Language server listening on random port at 51235 for HTTPS",
        ] {
            for c in extract_port_candidates(line, "stdout") {
                merge_candidate(&mut list, c);
            }
        }
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].candidate.hint, Some(UiScheme::Http));
        assert_eq!(list[1].candidate.hint, Some(UiScheme::Https));
        // Probe mengkonfirmasi: HTTP membalas HTTP/, HTTPS TLS alert.
        list[0].probed = Some(UiScheme::Http);
        list[1].probed = Some(UiScheme::Https);
        let (port, scheme, _) = choose_ui_candidate(&list).unwrap();
        assert_eq!((port, scheme), (51235, UiScheme::Https));
    }

    #[test]
    fn extract_two_ports_https_first_then_http() {
        let mut list: Vec<ClassifiedCandidate> = Vec::new();
        for line in [
            "UI ready at https://127.0.0.1:45157/?csrf_token=redacted",
            "extension server listening on http://127.0.0.1:45158/",
        ] {
            for c in extract_port_candidates(line, "stderr") {
                merge_candidate(&mut list, c);
            }
        }
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].candidate.hint, Some(UiScheme::Https));
        assert_eq!(list[1].candidate.hint, Some(UiScheme::Http));
        // Tanpa probe pun petunjuk log cukup memilih HTTPS.
        let (port, scheme, _) = choose_ui_candidate(&list).unwrap();
        assert_eq!((port, scheme), (45157, UiScheme::Https));
    }

    #[test]
    fn choose_falls_back_to_http_only_when_no_https() {
        let list = vec![
            classified(40001, Some(UiScheme::Http), Some(UiScheme::Http)),
            classified(40002, None, Some(UiScheme::Http)),
        ];
        let (port, scheme, reason) = choose_ui_candidate(&list).unwrap();
        assert_eq!((port, scheme), (40001, UiScheme::Http));
        assert!(reason.contains("fallback"));
        // Ranking: HTTP terbukti tetap di atas petunjuk HTTP saja.
        let ranked = ranked_candidates(&list);
        assert_eq!(ranked[0].0, 40001);
    }

    #[test]
    fn probe_result_beats_wrong_hint() {
        // Petunjuk log bisa meleset; probe sungguhan yang menang.
        let list = vec![
            classified(40001, Some(UiScheme::Https), Some(UiScheme::Http)),
            classified(40002, Some(UiScheme::Http), Some(UiScheme::Https)),
        ];
        let (port, scheme, _) = choose_ui_candidate(&list).unwrap();
        assert_eq!((port, scheme), (40002, UiScheme::Https));
    }

    #[test]
    fn extract_extension_and_https_server_port_flags() {
        let cands = extract_port_candidates(
            "starting --extension_server_port 41001 --https_server_port 41002",
            "stdout",
        );
        assert_eq!(cands.len(), 2);
        assert_eq!(cands[0].hint, Some(UiScheme::Http));
        assert_eq!(cands[1].hint, Some(UiScheme::Https));
        // Port 0 (minta acak) bukan kandidat.
        assert!(extract_port_candidates("--https_server_port 0", "stdout").is_empty());
    }

    #[test]
    fn csrf_token_shape() {
        let token = new_csrf_token();
        assert_eq!(token.len(), 36);
        assert_eq!(token.as_bytes()[14], b'4');
    }
}
