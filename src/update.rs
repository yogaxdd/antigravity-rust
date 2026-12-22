//! Self-update AgyHost dari GitHub Releases (v0.2.1).
//!
//! Cek: GET api.github.com/repos/yogaxdd/antigravity-rust/releases
//! (list, bukan /latest, karena rilis kita prerelease dan /latest
//! mengecualikan prerelease). Tag semver tertinggi yang lebih baru dari
//! versi berjalan dipilih; draft diabaikan. Asset
//! `AgyHost-windows-portable.zip` wajib ada dan URL unduhnya wajib pola
//! github.com/yogaxdd/antigravity-rust/releases/download/...
//!
//! Update hanya atas klik user. ZIP diunduh pakai curl.exe bawaan
//! Windows (progres % ke banner), SHA-256-nya diverifikasi terhadap
//! `digest` dari API GitHub — digest hilang/mismatch = berhenti, file
//! dihapus, tidak ada yang dipasang. Ekstrak pakai PowerShell
//! `Expand-Archive` bawaan Windows (tanpa crate zip baru; andal untuk
//! ZIP buatan Compress-Archive/Actions). Exe berjalan diganti trik
//! rename (exe lama -> .old, exe baru -> nama exe berjalan), lalu
//! pemanggil mematikan core, menjalankan exe baru, dan keluar bersih.
//! File .old dibersihkan saat start berikutnya.
//!
//! Cek update gagal (offline/rate limit) hanya dicatat di log dan
//! tidak mengganggu UI; cek manual dari tray/CLI melaporkan hasilnya.
//!
//! v0.4.0: curl tidak lagi memakai `-f` (exit 22 tanpa konteks).
//! HTTP status + cuplikan body ditangkap dan diklasifikasikan
//! (403 rate limit / 404 / 429 / 5xx / offline). Bila API gagal,
//! fallback tanpa API membaca feed Atom Releases, lalu halaman
//! HTML Releases. Hasil fallback tidak punya digest API, jadi
//! update-nya TIDAK dipasang otomatis: user diarahkan membuka
//! halaman Releases. Install tetap wajib verifikasi SHA-256.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::host_log;
use crate::provision;

pub const RELEASES_API: &str =
    "https://api.github.com/repos/yogaxdd/antigravity-rust/releases?per_page=20";
pub const RELEASES_PAGE: &str = "https://github.com/yogaxdd/antigravity-rust/releases";
pub const RELEASES_ATOM: &str = "https://github.com/yogaxdd/antigravity-rust/releases.atom";
const USER_AGENT: &str = concat!(
    "Rustivity/",
    env!("CARGO_PKG_VERSION"),
    " (AgyHost; +https://github.com/yogaxdd/antigravity-rust)"
);
const HTTP_STATUS_MARKER: &str = "\n__AGY_HTTP_STATUS__:";
const ASSET_NAME: &str = "AgyHost-windows-portable.zip";
const DOWNLOAD_PREFIX: &str = "https://github.com/yogaxdd/antigravity-rust/releases/download/";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Versi semver sederhana: inti x.y.z + prerelease opsional
/// ("0.2.1", "v0.3.0-beta.1"). Build metadata (+...) diabaikan
/// sesuai semver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub core: (u64, u64, u64),
    pub pre: Vec<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<SemVer> {
        let raw = raw.trim();
        let raw = raw
            .strip_prefix('v')
            .or_else(|| raw.strip_prefix('V'))
            .unwrap_or(raw);
        let raw = raw.split('+').next()?;
        let (core_raw, pre_raw) = match raw.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (raw, None),
        };
        let mut parts = core_raw.split('.');
        let major: u64 = parts.next()?.parse().ok()?;
        let minor: u64 = parts.next().unwrap_or("0").parse().ok()?;
        let patch: u64 = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let pre: Vec<String> = match pre_raw {
            Some(p) => {
                if p.is_empty() {
                    return None;
                }
                let ids: Vec<String> = p.split('.').map(str::to_string).collect();
                if ids.iter().any(|i| {
                    i.is_empty() || !i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                }) {
                    return None;
                }
                ids
            }
            None => Vec::new(),
        };
        Some(SemVer {
            core: (major, minor, patch),
            pre,
        })
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.core.cmp(&other.core) {
            Ordering::Equal => {}
            ord => return ord,
        }
        // Rilis penuh > prerelease dengan inti sama.
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(other.pre.iter()) {
                    let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        // Identifier numerik < alfanumerik (semver).
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        }
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Info update yang siap ditawarkan ke user.
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    /// Versi tanpa prefix v, mis. "0.2.1".
    pub version: String,
    pub tag: String,
    pub download_url: String,
    /// Digest dari API, format "sha256:<hex>". None = API tidak
    /// menyediakannya; update WAJIB ditolak saat klik (tanpa
    /// verifikasi tidak ada install).
    pub digest: Option<String>,
    pub html_url: String,
}

// ---- JSON parser minimal (cukup untuk respons API GitHub) ----

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(raw: &'a str) -> Option<Json> {
        let mut p = JsonParser {
            bytes: raw.as_bytes(),
            pos: 0,
        };
        let value = p.value()?;
        p.ws();
        if p.pos == p.bytes.len() {
            Some(value)
        } else {
            None
        }
    }

    fn ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.bytes.get(self.pos).copied()
    }

    fn value(&mut self) -> Option<Json> {
        match self.peek()? {
            b'{' => {
                self.pos += 1;
                let mut pairs = Vec::new();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Some(Json::Obj(pairs));
                }
                loop {
                    let key = match self.value()? {
                        Json::Str(s) => s,
                        _ => return None,
                    };
                    if self.peek() != Some(b':') {
                        return None;
                    }
                    self.pos += 1;
                    let val = self.value()?;
                    pairs.push((key, val));
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            return Some(Json::Obj(pairs));
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Some(Json::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            return Some(Json::Arr(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'"' => self.string().map(Json::Str),
            b't' => self.literal("true", Json::Bool(true)),
            b'f' => self.literal("false", Json::Bool(false)),
            b'n' => self.literal("null", Json::Null),
            _ => self.number(),
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Option<Json> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && matches!(
                self.bytes[self.pos],
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
            )
        {
            self.pos += 1;
        }
        if start == self.pos {
            return None;
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f64>()
            .ok()
            .map(Json::Num)
    }

    fn string(&mut self) -> Option<String> {
        // self.bytes[self.pos] == '"'
        self.pos += 1;
        let mut out = String::new();
        loop {
            let b = *self.bytes.get(self.pos)?;
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(self.bytes.get(self.pos..self.pos + 4)?)
                                .ok()?;
                            let mut code = u32::from_str_radix(hex, 16).ok()?;
                            self.pos += 4;
                            // Pasangan surrogate.
                            if (0xD800..0xDC00).contains(&code)
                                && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                            {
                                let hex2 = std::str::from_utf8(
                                    self.bytes.get(self.pos + 2..self.pos + 6)?,
                                )
                                .ok()?;
                                if let Ok(low) = u32::from_str_radix(hex2, 16) {
                                    if (0xDC00..0xE000).contains(&low) {
                                        code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                        self.pos += 6;
                                    }
                                }
                            }
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // Salin satu karakter UTF-8 utuh.
                    let start = self.pos - 1;
                    let mut end = self.pos;
                    while end < self.bytes.len() && (self.bytes[end] & 0xC0) == 0x80 {
                        end += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.bytes[start..end]).ok()?);
                    self.pos = end;
                }
            }
        }
    }
}

/// Pilih update dari JSON list releases: tag semver tertinggi yang
/// lebih baru dari `current`, bukan draft, punya asset ZIP portable
/// dengan URL unduh pola repo ini. None = sudah terbaru / tidak ada
/// kandidat valid.
pub fn select_update(raw_json: &str, current: &str) -> Option<UpdateInfo> {
    let current_ver = SemVer::parse(current)?;
    let root = JsonParser::parse(raw_json)?;
    let releases = root.as_arr()?;
    let mut best: Option<(SemVer, UpdateInfo)> = None;
    for release in releases {
        if release.get("draft").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        let Some(tag) = release.get("tag_name").and_then(Json::as_str) else {
            continue;
        };
        let Some(version) = SemVer::parse(tag) else {
            continue;
        };
        if version <= current_ver {
            continue;
        }
        let Some(assets) = release.get("assets").and_then(Json::as_arr) else {
            continue;
        };
        let Some(asset) = assets
            .iter()
            .find(|a| a.get("name").and_then(Json::as_str) == Some(ASSET_NAME))
        else {
            continue;
        };
        let Some(url) = asset.get("browser_download_url").and_then(Json::as_str) else {
            continue;
        };
        if !url.starts_with(DOWNLOAD_PREFIX) || url.contains(char::is_whitespace) {
            host_log!("update: URL asset ditolak (bukan pola repo ini): {url}");
            continue;
        }
        let info = UpdateInfo {
            version: tag.trim_start_matches(['v', 'V']).to_string(),
            tag: tag.to_string(),
            download_url: url.to_string(),
            digest: asset
                .get("digest")
                .and_then(Json::as_str)
                .map(str::to_string),
            html_url: release
                .get("html_url")
                .and_then(Json::as_str)
                .unwrap_or(RELEASES_PAGE)
                .to_string(),
        };
        if best.as_ref().is_none_or(|(v, _)| version > *v) {
            best = Some((version, info));
        }
    }
    best.map(|(_, info)| info)
}

/// Tag tertinggi yang valid di list (untuk --check-update), apa pun
/// hubungannya dengan versi berjalan.
pub fn latest_tag(raw_json: &str) -> Option<String> {
    let root = JsonParser::parse(raw_json)?;
    let mut best: Option<(SemVer, String)> = None;
    for release in root.as_arr()? {
        if release.get("draft").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        let tag = release.get("tag_name").and_then(Json::as_str)?;
        if let Some(version) = SemVer::parse(tag) {
            if best.as_ref().is_none_or(|(v, _)| version > *v) {
                best = Some((version, tag.trim_start_matches(['v', 'V']).to_string()));
            }
        }
    }
    best.map(|(_, v)| v)
}

/// Error fetch terstruktur: pesan siap tampil (Bahasa Indonesia,
/// tidak menakutkan) + apakah layak di-retry sekali.
#[derive(Debug, Clone)]
struct FetchError {
    message: String,
    retryable: bool,
}

impl FetchError {
    fn new(message: String, retryable: bool) -> Self {
        Self { message, retryable }
    }
}

/// Cuplikan body satu baris, maks ~180 char, buat konteks error.
/// Body GitHub (mis. JSON rate limit) membantu diagnosis; tidak
/// pernah berisi kredensial kita karena request-nya tanpa auth.
fn body_snippet(body: &str) -> String {
    let one_line: String = body
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let trimmed = one_line.trim();
    let mut out: String = trimmed.chars().take(180).collect();
    if trimmed.chars().count() > 180 {
        out.push('…');
    }
    out
}

/// Klasifikasi HTTP error dari GitHub jadi pesan Indonesia jelas.
/// `source` = "GitHub API" / "feed Atom Releases" / "halaman Releases".
fn classify_http_error(source: &str, status: u16, body: &str) -> FetchError {
    let lower = body.to_ascii_lowercase();
    let snippet = body_snippet(body);
    let detail = if snippet.is_empty() {
        String::new()
    } else {
        format!("\n\nDetail dari GitHub: {snippet}")
    };
    match status {
        403 if lower.contains("rate limit") => FetchError::new(
            format!(
                "{source} kena rate limit GitHub (HTTP 403). Ini batas \
                 request tanpa login dari alamat IP ini, bukan error di \
                 Rustivity. Tunggu beberapa menit lalu coba lagi, atau \
                 buka halaman Releases manual:\n{RELEASES_PAGE}{detail}"
            ),
            false,
        ),
        403 => FetchError::new(
            format!(
                "{source} menolak request (HTTP 403). Bisa jadi rate \
                 limit atau pembatasan GitHub sementara. Coba lagi \
                 nanti, atau buka halaman Releases manual:\n\
                 {RELEASES_PAGE}{detail}"
            ),
            false,
        ),
        404 => FetchError::new(
            format!(
                "{source} tidak ditemukan (HTTP 404). URL rilis mungkin \
                 berubah. Buka halaman Releases manual:\n\
                 {RELEASES_PAGE}{detail}"
            ),
            false,
        ),
        429 => FetchError::new(
            format!(
                "{source} kena rate limit GitHub (HTTP 429). Tunggu \
                 beberapa menit lalu coba lagi, atau buka halaman \
                 Releases manual:\n{RELEASES_PAGE}{detail}"
            ),
            true,
        ),
        500..=599 => FetchError::new(
            format!(
                "Server GitHub sedang bermasalah (HTTP {status} dari \
                 {source}). Ini gangguan di sisi GitHub; coba lagi \
                 beberapa menit lagi.{detail}"
            ),
            true,
        ),
        _ => FetchError::new(
            format!(
                "{source} membalas HTTP {status}. Coba lagi nanti, atau \
                 buka halaman Releases manual:\n{RELEASES_PAGE}{detail}"
            ),
            false,
        ),
    }
}

/// Klasifikasi kegagalan curl tanpa HTTP status (jaringan).
/// Exit 22 = HTTP error (mode -f lama); sekarang tidak dipakai,
/// tapi tetap diklasifikasikan jujur bila muncul.
fn classify_curl_exit(source: &str, code: Option<i32>, stderr: &str) -> FetchError {
    let snippet = body_snippet(stderr);
    let detail = if snippet.is_empty() {
        String::new()
    } else {
        format!("\n\nDetail curl: {snippet}")
    };
    match code {
        Some(6) => FetchError::new(
            format!(
                "Tidak bisa menemukan alamat GitHub (DNS gagal) saat \
                 menghubungi {source}. Cek koneksi internet/DNS, lalu \
                 coba lagi.{detail}"
            ),
            true,
        ),
        Some(7) => FetchError::new(
            format!(
                "Tidak bisa tersambung ke GitHub ({source}). Kemungkinan \
                 offline atau jaringan memblokir github.com. Cek \
                 koneksi, lalu coba lagi.{detail}"
            ),
            true,
        ),
        Some(22) => FetchError::new(
            format!(
                "GitHub membalas error HTTP ke {source} (curl exit 22) \
                 tanpa status yang terbaca. Coba lagi nanti, atau buka \
                 halaman Releases manual:\n{RELEASES_PAGE}{detail}"
            ),
            true,
        ),
        Some(28) => FetchError::new(
            format!(
                "Koneksi ke GitHub ({source}) timeout. Jaringan mungkin \
                 lambat; coba lagi.{detail}"
            ),
            true,
        ),
        Some(35) | Some(51) | Some(60) => FetchError::new(
            format!(
                "Koneksi aman (TLS) ke GitHub ({source}) gagal. Cek jam \
                 sistem dan antivirus/proxy yang mencegat HTTPS, lalu \
                 coba lagi.{detail}"
            ),
            false,
        ),
        Some(other) => FetchError::new(
            format!(
                "Gagal menghubungi {source} (curl exit {other}). \
                 Kemungkinan offline. Cek koneksi, lalu coba lagi.{detail}"
            ),
            true,
        ),
        None => FetchError::new(
            format!(
                "Gagal menghubungi {source} (curl berhenti tanpa kode). \
                 Cek koneksi, lalu coba lagi.{detail}"
            ),
            true,
        ),
    }
}

/// Pisahkan body dan HTTP status dari output curl `-w` marker.
fn split_http_status(raw: &str) -> Option<(&str, u16)> {
    let idx = raw.rfind(HTTP_STATUS_MARKER)?;
    let status: u16 = raw[idx + HTTP_STATUS_MARKER.len()..].trim().parse().ok()?;
    Some((&raw[..idx], status))
}

/// Satu kali GET via curl.exe bawaan Windows, tanpa `-f` supaya
/// HTTP status + body error tetap tertangkap.
fn fetch_url_once(source: &str, url: &str, accept: &str) -> Result<String, FetchError> {
    let write_out = format!("{HTTP_STATUS_MARKER}%{{http_code}}");
    let output = crate::win::hidden_command("curl.exe")
        .args([
            "-sSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "20",
            "-H",
            accept,
            "-A",
            USER_AGENT,
            "-w",
            &write_out,
            url,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            FetchError::new(
                format!("Gagal menjalankan curl.exe bawaan Windows: {e}"),
                false,
            )
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        // Bila status HTTP tetap terbaca, klasifikasi dari status itu
        // lebih informatif daripada exit code curl.
        if let Some((body, status)) = split_http_status(&stdout) {
            if !(200..300).contains(&status) {
                return Err(classify_http_error(source, status, body));
            }
        }
        return Err(classify_curl_exit(
            source,
            output.status.code(),
            &String::from_utf8_lossy(&output.stderr),
        ));
    }
    let Some((body, status)) = split_http_status(&stdout) else {
        return Err(FetchError::new(
            format!(
                "Respons {source} tidak bisa dibaca (status HTTP hilang). \
                 Coba lagi nanti."
            ),
            true,
        ));
    };
    if !(200..300).contains(&status) {
        return Err(classify_http_error(source, status, body));
    }
    if body.len() > 8 * 1024 * 1024 {
        return Err(FetchError::new(
            format!("Respons {source} terlalu besar, ditolak demi keamanan."),
            false,
        ));
    }
    Ok(body.to_string())
}

/// GET dengan retry sekali jeda singkat untuk error yang layak
/// diulang (timeout/5xx/429/jaringan sesaat).
fn fetch_url(source: &str, url: &str, accept: &str) -> Result<String, String> {
    match fetch_url_once(source, url, accept) {
        Ok(body) => Ok(body),
        Err(first) if first.retryable => {
            host_log!(
                "cek update: {source} gagal, retry sekali: {}",
                first.message.lines().next().unwrap_or("")
            );
            std::thread::sleep(std::time::Duration::from_millis(900));
            fetch_url_once(source, url, accept).map_err(|e| e.message)
        }
        Err(first) => Err(first.message),
    }
}

/// Ambil list releases dari API GitHub via curl.exe bawaan Windows.
pub fn fetch_releases() -> Result<String, String> {
    // Header versi API GitHub tetap dikirim lewat Accept gabungan
    // tidak bisa dua -H di helper ini; Accept JSON cukup, API
    // version default GitHub stabil untuk endpoint releases.
    fetch_url(
        "GitHub API",
        RELEASES_API,
        "Accept: application/vnd.github+json",
    )
}

/// Ekstrak semua tag rilis dari teks Atom/HTML: pola
/// `releases/tag/<tag>` dan `releases/download/<tag>/...`.
/// Tag divalidasi semver; duplikat dibuang urutan kemunculan.
pub fn extract_release_tags(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    // Atom GitHub: link alternate releases/tag/<tag> dan id
    // tag:github.com,2008:Repository/<id>/<tag>. HTML: href
    // releases/tag/<tag> dan releases/download/<tag>/...
    for marker in ["releases/tag/", "releases/download/"] {
        let mut rest = text;
        while let Some(idx) = rest.find(marker) {
            let after = &rest[idx + marker.len()..];
            let tag: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
                .collect();
            if SemVer::parse(&tag).is_some() && !tags.contains(&tag) {
                tags.push(tag);
            }
            rest = after;
        }
    }
    let mut rest = text;
    while let Some(idx) = rest.find("Repository/") {
        let after = &rest[idx + "Repository/".len()..];
        if let Some((_, tag_part)) = after.split_once('/') {
            let tag: String = tag_part
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
                .collect();
            if SemVer::parse(&tag).is_some() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        rest = after;
    }
    tags
}

/// Pilih update dari daftar tag fallback (Atom/HTML). Digest tidak
/// tersedia di jalur ini, jadi `digest: None` dan perform_update
/// akan menolak install otomatis (user diarahkan ke Releases).
pub fn select_fallback_update(tags: &[String], current: &str) -> Option<UpdateInfo> {
    let current_ver = SemVer::parse(current)?;
    let mut best: Option<(SemVer, String)> = None;
    for tag in tags {
        let Some(version) = SemVer::parse(tag) else {
            continue;
        };
        if version <= current_ver {
            continue;
        }
        if best.as_ref().is_none_or(|(v, _)| version > *v) {
            best = Some((version, tag.clone()));
        }
    }
    let (_, tag) = best?;
    Some(UpdateInfo {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        download_url: format!("{DOWNLOAD_PREFIX}{tag}/{ASSET_NAME}"),
        digest: None,
        html_url: format!("{RELEASES_PAGE}/tag/{tag}"),
        tag,
    })
}

/// Tag tertinggi dari daftar tag fallback, apa pun hubungannya
/// dengan versi berjalan (untuk --check-update).
pub fn latest_fallback_tag(tags: &[String]) -> Option<String> {
    let mut best: Option<(SemVer, String)> = None;
    for tag in tags {
        if let Some(version) = SemVer::parse(tag) {
            if best.as_ref().is_none_or(|(v, _)| version > *v) {
                best = Some((version, tag.trim_start_matches(['v', 'V']).to_string()));
            }
        }
    }
    best.map(|(_, v)| v)
}

/// Hasil cek update lengkap: versi terbaru yang terlihat, update
/// yang bisa ditawarkan (bila lebih baru), dan sumber datanya.
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    pub latest: Option<String>,
    pub update: Option<UpdateInfo>,
    /// "GitHub API" / "feed Atom Releases" / "halaman Releases".
    pub source: &'static str,
}

fn check_via_api() -> Result<CheckOutcome, String> {
    let raw = fetch_releases()?;
    Ok(CheckOutcome {
        latest: latest_tag(&raw),
        update: select_update(&raw, current_version()),
        source: "GitHub API",
    })
}

fn check_via_fallback(
    source: &'static str,
    url: &str,
    accept: &str,
) -> Result<CheckOutcome, String> {
    let raw = fetch_url(source, url, accept)?;
    let tags = extract_release_tags(&raw);
    if tags.is_empty() {
        return Err(format!(
            "{source} terbaca tapi tidak ada tag rilis valid di dalamnya. \
             Buka halaman Releases manual:\n{RELEASES_PAGE}"
        ));
    }
    Ok(CheckOutcome {
        latest: latest_fallback_tag(&tags),
        update: select_fallback_update(&tags, current_version()),
        source,
    })
}

/// Cek update tanpa cache: API dulu, gagal -> Atom, gagal -> HTML.
/// Semua gagal = pesan gabungan yang jelas (manual boleh dialog,
/// background cukup log oleh pemanggil).
pub fn check_for_update_fresh() -> Result<CheckOutcome, String> {
    let api_err = match check_via_api() {
        Ok(outcome) => return Ok(outcome),
        Err(e) => e,
    };
    host_log!(
        "cek update: GitHub API gagal, coba fallback Atom: {}",
        api_err.lines().next().unwrap_or("")
    );
    let atom_err = match check_via_fallback(
        "feed Atom Releases",
        RELEASES_ATOM,
        "Accept: application/atom+xml",
    ) {
        Ok(outcome) => {
            host_log!("cek update: fallback Atom berhasil");
            return Ok(outcome);
        }
        Err(e) => e,
    };
    host_log!(
        "cek update: fallback Atom gagal, coba halaman HTML: {}",
        atom_err.lines().next().unwrap_or("")
    );
    match check_via_fallback("halaman Releases", RELEASES_PAGE, "Accept: text/html") {
        Ok(outcome) => {
            host_log!("cek update: fallback halaman Releases berhasil");
            Ok(outcome)
        }
        Err(html_err) => Err(format!(
            "Cek update belum berhasil. Rustivity tetap bisa dipakai \
             seperti biasa; coba lagi nanti atau buka halaman Releases \
             manual:\n{RELEASES_PAGE}\n\n\
             — GitHub API: {}\n\
             — Feed Atom: {}\n\
             — Halaman Releases: {}",
            api_err.lines().next().unwrap_or("gagal"),
            atom_err.lines().next().unwrap_or("gagal"),
            html_err.lines().next().unwrap_or("gagal"),
        )),
    }
}

// Cache hasil cek terakhir (sukses saja) supaya cek background
// berulang tidak menghajar GitHub / kena rate limit. Cek manual
// memakai jalur fresh.
static CHECK_CACHE: std::sync::Mutex<Option<(std::time::Instant, CheckOutcome)>> =
    std::sync::Mutex::new(None);
const CHECK_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Cek update dengan cache 10 menit untuk hasil sukses terakhir.
pub fn check_outcome_cached() -> Result<CheckOutcome, String> {
    if let Ok(cache) = CHECK_CACHE.lock() {
        if let Some((at, outcome)) = cache.as_ref() {
            if at.elapsed() < CHECK_CACHE_TTL {
                host_log!(
                    "cek update: pakai cache hasil cek terakhir ({})",
                    outcome.source
                );
                return Ok(outcome.clone());
            }
        }
    }
    let outcome = check_for_update_fresh()?;
    if let Ok(mut cache) = CHECK_CACHE.lock() {
        *cache = Some((std::time::Instant::now(), outcome.clone()));
    }
    Ok(outcome)
}

/// Cek update sekali: Ok(Some) = ada versi baru, Ok(None) = terbaru.
/// Memakai cache; cek manual sebaiknya `check_for_update_fresh`.
pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    Ok(check_outcome_cached()?.update)
}

// ---- SHA-256 murni (tanpa crate) untuk verifikasi digest ZIP ----

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// Verifikasi digest API ("sha256:<hex>") terhadap isi file.
/// Digest hilang/format salah/mismatch = Err, pemanggil wajib berhenti
/// dan menghapus file; tidak ada install tanpa verifikasi.
pub fn verify_digest(digest: Option<&str>, data: &[u8]) -> Result<(), String> {
    let Some(digest) = digest else {
        return Err(
            "Digest SHA-256 asset update ini tidak tersedia (cek update \
             lewat jalur fallback tanpa GitHub API, atau API tidak \
             menyediakannya).\n\n\
             Update otomatis dibatalkan: Rustivity tidak memasang update \
             tanpa verifikasi. Buka halaman Releases dan download manual \
             bila tetap mau:\nhttps://github.com/yogaxdd/antigravity-rust/releases"
                .to_string(),
        );
    };
    let Some(expected) = digest.strip_prefix("sha256:") else {
        return Err(format!(
            "Format digest dari GitHub API tidak dikenal: {digest}\n\n\
             Update dibatalkan demi keamanan."
        ));
    };
    let expected = expected.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "Digest dari GitHub API tidak valid: {digest}\n\nUpdate dibatalkan demi keamanan."
        ));
    }
    let actual = sha256_hex(data);
    if actual != expected {
        return Err(format!(
            "SHA-256 ZIP update TIDAK cocok dengan digest GitHub.\n\n\
             Diharapkan: {expected}\nDidapat:    {actual}\n\n\
             File dihapus dan tidak dipasang. Coba lagi, atau download \
             manual dari halaman Releases."
        ));
    }
    Ok(())
}

// ---- Unduh, ekstrak, ganti exe ----

fn ps_quote(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}

/// Ekstrak ZIP update pakai PowerShell Expand-Archive bawaan Windows,
/// kembalikan path AgyHost.exe hasil ekstrak. Dipilih karena tanpa
/// dependensi baru dan andal untuk ZIP Compress-Archive dari Actions.
pub fn extract_update_zip(zip_path: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let _ = std::fs::remove_dir_all(dest_dir);
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Gagal membuat folder ekstrak update: {e}"))?;
    let script = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        ps_quote(zip_path),
        ps_quote(dest_dir)
    );
    let output = crate::win::hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Gagal menjalankan PowerShell untuk ekstrak update: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Ekstrak ZIP update gagal (PowerShell status {}).\n\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let exe = dest_dir.join("AgyHost.exe");
    let meta = std::fs::metadata(&exe).map_err(|_| {
        "ZIP update tidak berisi AgyHost.exe di root-nya. Update dibatalkan.".to_string()
    })?;
    if meta.len() < 100 * 1024 {
        return Err(format!(
            "AgyHost.exe hasil ekstrak cuma {} byte, mencurigakan. Update dibatalkan.",
            meta.len()
        ));
    }
    let mut magic = [0u8; 2];
    use std::io::Read;
    let mut file = std::fs::File::open(&exe)
        .map_err(|e| format!("Gagal membaca AgyHost.exe hasil ekstrak: {e}"))?;
    file.read_exact(&mut magic)
        .map_err(|e| format!("Gagal membaca AgyHost.exe hasil ekstrak: {e}"))?;
    if &magic != b"MZ" {
        return Err(
            "AgyHost.exe hasil ekstrak bukan file exe Windows (magic MZ hilang). \
             Update dibatalkan."
                .to_string(),
        );
    }
    Ok(exe)
}

/// Path file .old di samping exe berjalan.
pub fn old_exe_path(current_exe: &Path) -> PathBuf {
    let mut name = current_exe.as_os_str().to_os_string();
    name.push(".old");
    PathBuf::from(name)
}

/// Bersihkan sisa .old dari update sebelumnya. Best-effort dengan
/// retry singkat di background: proses lama bisa masih keluar saat
/// proses baru start, jadi file-nya mungkin masih terkunci sesaat.
pub fn cleanup_old_exe() {
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    let old = old_exe_path(&current);
    if !old.exists() {
        return;
    }
    std::thread::spawn(move || {
        for attempt in 0..10 {
            match std::fs::remove_file(&old) {
                Ok(()) => {
                    host_log!("sisa update dibersihkan: {}", old.display());
                    return;
                }
                Err(e) => {
                    if attempt == 9 {
                        host_log!(
                            "PERINGATAN: gagal menghapus {}: {e} (tidak fatal)",
                            old.display()
                        );
                    } else {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                }
            }
        }
    });
}

/// Ganti exe berjalan dengan exe baru: rename lama -> .old (Windows
/// mengizinkan rename exe yang sedang jalan), salin baru -> nama exe
/// berjalan. Gagal di tengah = rollback rename. Folder exe tidak
/// writable = error Indonesia jelas.
pub fn swap_exe(new_exe: &Path) -> Result<PathBuf, String> {
    let current = std::env::current_exe()
        .map_err(|e| format!("Tidak bisa menentukan path exe berjalan: {e}"))?;
    let dir = current.parent().map(Path::to_path_buf).unwrap_or_default();
    // Tes writable lebih dulu supaya error-nya jelas sebelum rename apa pun.
    let probe = dir.join(".agyhost-update-probe");
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
        }
        Err(e) => {
            return Err(format!(
                "Folder AgyHost tidak bisa ditulis: {}\n\n{e}\n\n\
                 Pindahkan AgyHost.exe ke folder yang bisa ditulis \
                 (mis. folder user sendiri), atau download versi baru \
                 manual dari halaman Releases:\n{RELEASES_PAGE}",
                dir.display()
            ));
        }
    }
    let old = old_exe_path(&current);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&current, &old).map_err(|e| {
        format!(
            "Gagal mengganti exe lama (rename ke .old): {e}\n\n\
             Update manual dari halaman Releases:\n{RELEASES_PAGE}"
        )
    })?;
    match std::fs::copy(new_exe, &current) {
        Ok(_) => {
            host_log!(
                "exe diganti: {} (lama disimpan sebagai {} sampai start berikutnya)",
                current.display(),
                old.display()
            );
            Ok(current)
        }
        Err(e) => {
            // Rollback: kembalikan exe lama.
            let rollback = std::fs::rename(&old, &current);
            Err(format!(
                "Gagal memasang exe baru: {e}\n\n{}",
                if rollback.is_ok() {
                    "Exe lama sudah dikembalikan, AgyHost tetap versi sekarang."
                } else {
                    "ROLLBACK GAGAL: rename manual AgyHost.exe.old menjadi \
                     AgyHost.exe di folder yang sama."
                }
            ))
        }
    }
}

/// Seluruh alur update atas klik user: unduh ZIP (progres %) ->
/// verifikasi SHA-256 vs digest API -> ekstrak -> ganti exe.
/// Ok(path exe baru) = pemanggil mematikan core, menjalankan exe itu,
/// lalu keluar bersih. Err = pesan Indonesia siap tampil; file
/// unduhan yang gagal verifikasi sudah dihapus.
pub fn perform_update(
    info: &UpdateInfo,
    data_dir: &Path,
    mut on_status: impl FnMut(String),
) -> Result<PathBuf, String> {
    if info.digest.is_none() {
        // Tolak sebelum unduh apa pun.
        return Err(verify_digest(None, &[]).unwrap_err());
    }
    let downloads = data_dir.join("downloads");
    std::fs::create_dir_all(&downloads)
        .map_err(|e| format!("Gagal membuat folder unduhan: {e}"))?;
    let zip_path = downloads.join(format!("AgyHost-{}-update.zip", info.version));

    on_status(format!("Mengunduh AgyHost v{}… 0%", info.version));
    let mut last_pct = -1i32;
    let version = info.version.clone();
    provision::download_with_progress(&info.download_url, &zip_path, |pct| {
        let whole = pct as i32;
        if whole != last_pct {
            last_pct = whole;
            on_status(format!("Mengunduh AgyHost v{version}… {whole}%"));
        }
    })?;

    on_status("Memverifikasi SHA-256…".to_string());
    let data = std::fs::read(&zip_path)
        .map_err(|e| format!("Gagal membaca ZIP update hasil unduhan: {e}"))?;
    if let Err(e) = verify_digest(info.digest.as_deref(), &data) {
        let _ = std::fs::remove_file(&zip_path);
        return Err(e);
    }
    host_log!(
        "SHA-256 ZIP update v{} cocok dengan digest GitHub",
        info.version
    );

    on_status("Mengekstrak update…".to_string());
    let extract_dir = data_dir.join("update-extract");
    let new_exe = extract_update_zip(&zip_path, &extract_dir)?;
    let _ = std::fs::remove_file(&zip_path);

    on_status("Memasang versi baru…".to_string());
    let installed = swap_exe(&new_exe)?;
    let _ = std::fs::remove_dir_all(&extract_dir);
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> SemVer {
        SemVer::parse(s).unwrap()
    }

    #[test]
    fn semver_ordering() {
        assert!(v("v0.2.1") > v("0.2.0"));
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("1.2"), v("1.2.0"));
        // Prerelease < rilis penuh inti sama; urutan antar-prerelease.
        assert!(v("0.3.0-beta.1") < v("0.3.0"));
        assert!(v("0.3.0-alpha") < v("0.3.0-alpha.1"));
        assert!(v("0.3.0-alpha.1") < v("0.3.0-alpha.beta"));
        assert!(v("0.3.0-beta.2") < v("0.3.0-beta.11"));
        assert!(v("0.3.0-rc.1") > v("0.3.0-beta.11"));
        assert!(v("0.2.1+build5") == v("0.2.1"));
        assert!(SemVer::parse("bukan-versi").is_none());
        assert!(SemVer::parse("v1.2.3.4").is_none());
        assert!(SemVer::parse("").is_none());
    }

    const RELEASES_JSON: &str = r#"[
      {"tag_name":"v0.2.0","draft":false,"prerelease":true,
       "html_url":"https://github.com/yogaxdd/antigravity-rust/releases/tag/v0.2.0",
       "assets":[{"name":"AgyHost-windows-portable.zip",
         "browser_download_url":"https://github.com/yogaxdd/antigravity-rust/releases/download/v0.2.0/AgyHost-windows-portable.zip",
         "digest":"sha256:d4a2040c8d1cd41a43acd093043728842fd43e87d21e0a11be7ee46fe096baa2"}]},
      {"tag_name":"v0.3.0","draft":true,"prerelease":true,
       "assets":[{"name":"AgyHost-windows-portable.zip",
         "browser_download_url":"https://github.com/yogaxdd/antigravity-rust/releases/download/v0.3.0/AgyHost-windows-portable.zip",
         "digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}]},
      {"tag_name":"v0.2.1","draft":false,"prerelease":true,
       "html_url":"https://github.com/yogaxdd/antigravity-rust/releases/tag/v0.2.1",
       "assets":[{"name":"lain.zip",
         "browser_download_url":"https://github.com/yogaxdd/antigravity-rust/releases/download/v0.2.1/lain.zip"},
        {"name":"AgyHost-windows-portable.zip",
         "browser_download_url":"https://github.com/yogaxdd/antigravity-rust/releases/download/v0.2.1/AgyHost-windows-portable.zip",
         "digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}
    ]"#;

    #[test]
    fn select_picks_highest_non_draft() {
        let info = select_update(RELEASES_JSON, "0.2.0").unwrap();
        assert_eq!(info.version, "0.2.1");
        assert_eq!(info.tag, "v0.2.1");
        assert!(info
            .download_url
            .ends_with("/v0.2.1/AgyHost-windows-portable.zip"));
        assert_eq!(
            info.digest.as_deref(),
            Some("sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        // Sudah di versi tertinggi non-draft: tidak ada update.
        assert!(select_update(RELEASES_JSON, "0.2.1").is_none());
        assert!(select_update(RELEASES_JSON, "0.3.0").is_none());
        assert_eq!(latest_tag(RELEASES_JSON).as_deref(), Some("0.2.1"));
    }

    #[test]
    fn select_rejects_foreign_url_and_garbage() {
        let evil = r#"[{"tag_name":"v9.9.9","draft":false,"assets":[
          {"name":"AgyHost-windows-portable.zip",
           "browser_download_url":"https://evil.example.com/AgyHost-windows-portable.zip",
           "digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}]"#;
        assert!(select_update(evil, "0.2.0").is_none());
        assert!(select_update("bukan json", "0.2.0").is_none());
        assert!(select_update("[]", "0.2.0").is_none());
        assert!(select_update(r#"{"message":"rate limit"}"#, "0.2.0").is_none());
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(&vec![b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn digest_verification_logic() {
        let data = b"isi zip";
        let good = format!("sha256:{}", sha256_hex(data));
        assert!(verify_digest(Some(&good), data).is_ok());
        // Digest hilang = tolak.
        assert!(verify_digest(None, data).is_err());
        // Mismatch = tolak.
        let bad = format!("sha256:{}", "0".repeat(64));
        assert!(verify_digest(Some(&bad), data).is_err());
        // Format salah = tolak.
        assert!(verify_digest(Some("md5:abc"), data).is_err());
        assert!(verify_digest(Some("sha256:xyz"), data).is_err());
    }
    #[test]
    fn classify_http_errors() {
        let rate = classify_http_error(
            "GitHub API",
            403,
            r#"{"message":"API rate limit exceeded for 1.2.3.4."}"#,
        );
        assert!(rate.message.contains("rate limit"));
        assert!(rate.message.contains("HTTP 403"));
        assert!(!rate.retryable);

        let forbidden = classify_http_error("GitHub API", 403, "Forbidden");
        assert!(forbidden.message.contains("HTTP 403"));

        let not_found = classify_http_error("feed Atom Releases", 404, "Not Found");
        assert!(not_found.message.contains("HTTP 404"));
        assert!(!not_found.retryable);

        let server = classify_http_error("GitHub API", 503, "Service Unavailable");
        assert!(server.message.contains("Server GitHub"));
        assert!(server.retryable);

        let too_many = classify_http_error("GitHub API", 429, "");
        assert!(too_many.message.contains("429"));
        assert!(too_many.retryable);
    }

    #[test]
    fn classify_curl_exits() {
        // Exit 22 lama tidak lagi jadi pesan generik menakutkan.
        let http = classify_curl_exit("GitHub API", Some(22), "curl: (22) error 403");
        assert!(http.message.contains("exit 22"));
        assert!(http.retryable);
        assert!(classify_curl_exit("GitHub API", Some(6), "")
            .message
            .contains("DNS"));
        assert!(classify_curl_exit("GitHub API", Some(7), "")
            .message
            .contains("offline"));
        assert!(classify_curl_exit("GitHub API", Some(28), "")
            .message
            .contains("timeout"));
        assert!(classify_curl_exit("GitHub API", Some(60), "")
            .message
            .contains("TLS"));
    }

    #[test]
    fn split_status_marker() {
        let raw = format!("{{\"ok\":true}}{HTTP_STATUS_MARKER}200");
        let (body, status) = split_http_status(&raw).unwrap();
        assert_eq!(body, "{\"ok\":true}");
        assert_eq!(status, 200);
        assert!(split_http_status("tanpa marker").is_none());
    }

    const ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry><id>tag:github.com,2008:Repository/1/v0.4.0</id>
    <link rel="alternate" type="text/html"
      href="https://github.com/yogaxdd/antigravity-rust/releases/tag/v0.4.0"/>
    <title>v0.4.0</title></entry>
  <entry><id>tag:github.com,2008:Repository/1/v0.3.9</id>
    <link rel="alternate" type="text/html"
      href="https://github.com/yogaxdd/antigravity-rust/releases/tag/v0.3.9"/>
    <title>v0.3.9</title></entry>
</feed>"#;

    const RELEASES_HTML: &str = r#"<html><body>
      <a href="/yogaxdd/antigravity-rust/releases/tag/v0.4.1">v0.4.1</a>
      <a href="/yogaxdd/antigravity-rust/releases/download/v0.4.1/AgyHost-windows-portable.zip">zip</a>
      <a href="/yogaxdd/antigravity-rust/releases/tag/v0.3.9">v0.3.9</a>
      <a href="/yogaxdd/antigravity-rust/releases/tag/bukan-versi">x</a>
    </body></html>"#;

    #[test]
    fn parse_atom_and_html_fallback() {
        let atom_tags = extract_release_tags(ATOM);
        assert_eq!(atom_tags, vec!["v0.4.0", "v0.3.9"]);
        let info = select_fallback_update(&atom_tags, "0.3.9").unwrap();
        assert_eq!(info.version, "0.4.0");
        assert_eq!(
            info.download_url,
            "https://github.com/yogaxdd/antigravity-rust/releases/download/v0.4.0/AgyHost-windows-portable.zip"
        );
        // Fallback tanpa digest: install otomatis wajib ditolak.
        assert!(info.digest.is_none());
        assert!(verify_digest(info.digest.as_deref(), b"zip").is_err());
        assert!(select_fallback_update(&atom_tags, "0.4.0").is_none());
        assert_eq!(latest_fallback_tag(&atom_tags).as_deref(), Some("0.4.0"));

        let html_tags = extract_release_tags(RELEASES_HTML);
        assert_eq!(html_tags, vec!["v0.4.1", "v0.3.9"]);
        let info = select_fallback_update(&html_tags, "0.4.0").unwrap();
        assert_eq!(info.version, "0.4.1");
        assert_eq!(
            info.html_url,
            "https://github.com/yogaxdd/antigravity-rust/releases/tag/v0.4.1"
        );
        assert!(extract_release_tags("<html>kosong</html>").is_empty());
    }
}
