//! OAuth host EKSPERIMENTAL BERISIKO (bukan jalur utama add
//! account): consent screen bilang Antigravity, penerima token
//! Rustivity — risiko anti-abuse/ToS sedang-tinggi menurut laporan
//! riset. Jalur utama: login resmi di core lalu vault, atau import
//! JSON tervalidasi. Modul ini juga menyediakan refresh grant +
//! validasi import (refresh + userinfo) untuk switch account.
//!
//! Parameter terbukti dari REA host resmi
//! (dist/remote/signInUrls.js): client_id personal Antigravity,
//! scopes LS + aicode, prompt=consent, access_type=offline, PKCE
//! S256, redirect loopback /callback ala 9router. Client SECRET
//! TIDAK di-hardcode di repo publik: runtime diambil dari
//! settings.json/env user, atau dibaca dari instalasi resmi
//! Antigravity milik user sendiri di mesinnya (hanya di memori,
//! tidak disimpan/dicatat). Ini tetap impersonation client
//! Antigravity oleh Rustivity: risiko anti-abuse/ToS
//! sedang-tinggi, user mengonfirmasi sebelum sesi dimulai.
//! Code/token/secret tidak pernah di-log.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

pub const DEFAULT_CLIENT_ID: &str =
    "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com";
pub const SCOPES: &str = "https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs openid";
pub const CALLBACK_PATH: &str = "/callback";
/// Listener OAuth host hidup 10 menit penuh (bukan cepat tutup):
/// user butuh waktu login/consent di Chrome, dan callback manual
/// masih bisa ditempel selama jendela ini.
pub const LISTENER_TIMEOUT_SECS: u64 = 600;

/// Kontrol sesi OAuth host dari account manager.
pub enum OAuthControl {
    /// URL callback ditempel manual; diteruskan ke handler OAuth
    /// host ini (BUKAN listener core). Balasan Ok = code diterima.
    ManualCallback(String, Sender<Result<(), String>>),
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthAccount {
    pub email: String,
    pub refresh_token: String,
    pub access_token: String,
    pub id_token: String,
    pub expiry_epoch: i64,
}

fn json_number(raw: &str, key: &str) -> Option<i64> {
    let needle = format!("\"{key}\"");
    let pos = raw.find(&needle)?;
    let rest = raw[pos + needle.len()..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn percent_encode(raw: &str) -> String {
    let mut out = String::new();
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&raw[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn b64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = chunk.len();
        let mut v = [0u8; 3];
        v[..n].copy_from_slice(chunk);
        let x = ((v[0] as u32) << 16) | ((v[1] as u32) << 8) | v[2] as u32;
        out.push(T[(x >> 18) as usize & 63] as char);
        out.push(T[(x >> 12) as usize & 63] as char);
        if n > 1 {
            out.push(T[(x >> 6) as usize & 63] as char);
        }
        if n > 2 {
            out.push(T[x as usize & 63] as char);
        }
    }
    out
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Random lokal dari waktu nanos + pid + alamat, di-hash SHA-256.
/// Cukup untuk state/verifier sekali pakai di loopback.
fn random_token(label: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seed = format!(
        "{label}:{}:{nanos}:{:p}",
        std::process::id(),
        &label as *const _
    );
    crate::update::sha256_hex(seed.as_bytes())
}

pub fn pkce_challenge(verifier: &str) -> String {
    b64url(&hex_bytes(&crate::update::sha256_hex(verifier.as_bytes())))
}

pub fn auth_url(client_id: &str, redirect_uri: &str, state: &str, challenge: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}&code_challenge={}&code_challenge_method=S256",
        percent_encode(client_id),
        percent_encode(redirect_uri),
        percent_encode(SCOPES),
        percent_encode(state),
        percent_encode(challenge),
    )
}

/// Parse request line callback dummy/nyata. State wajib sama.
pub fn parse_callback_request(request: &str, expected_state: &str) -> Result<String, String> {
    let line = request.lines().next().ok_or("request callback kosong")?;
    let target = line
        .split_whitespace()
        .nth(1)
        .ok_or("target callback tidak ada")?;
    let (path, query) = target.split_once('?').ok_or("query callback tidak ada")?;
    if path != CALLBACK_PATH {
        return Err("path callback salah".into());
    }
    let mut code = String::new();
    let mut state = String::new();
    let mut error = String::new();
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "code" => code = percent_decode(v),
            "state" => state = percent_decode(v),
            "error" => error = percent_decode(v),
            _ => {}
        }
    }
    if !error.is_empty() {
        return Err(format!("Google menolak login: {error}"));
    }
    if state != expected_state {
        return Err("state callback tidak sama (kemungkinan callback basi)".into());
    }
    if code.is_empty() {
        return Err("code callback kosong".into());
    }
    Ok(code)
}

/// Error callback hanya fatal bila Google benar-benar menolak
/// (error=...) dengan state sesi ini. Request lain (favicon,
/// preconnect Chrome, callback basi state beda) TIDAK boleh
/// membunuh listener — itu akar listener cepat tutup v0.4.9.
pub fn callback_error_is_fatal(request: &str, expected_state: &str) -> bool {
    let Some(target) = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
    else {
        return false;
    };
    let Some((path, query)) = target.split_once('?') else {
        return false;
    };
    if path != CALLBACK_PATH {
        return false;
    }
    let mut state_ok = false;
    let mut has_error = false;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "state" => state_ok = percent_decode(v) == expected_state,
            "error" => has_error = !percent_decode(v).is_empty(),
            _ => {}
        }
    }
    state_ok && has_error
}

/// Parse URL callback manual (http://127.0.0.1:<port>/callback?...)
/// jadi code. Port dicocokkan pemanggil dengan port listener host.
pub fn parse_manual_callback_url(raw: &str, expected_state: &str) -> Result<String, String> {
    let rest = raw
        .trim()
        .strip_prefix("http://")
        .ok_or("URL callback OAuth host harus diawali http://")?;
    let (_authority, path_query) = rest
        .split_once('/')
        .ok_or("path callback OAuth host tidak ada")?;
    parse_callback_request(
        &format!("GET /{path_query} HTTP/1.1\r\n\r\n"),
        expected_state,
    )
}

/// Tunggu code callback di listener host sampai timeout/batal.
/// Request buruk diabaikan (listener tetap hidup); callback manual
/// lewat channel diterima setara callback browser.
pub fn wait_for_code(
    listener: &TcpListener,
    state: &str,
    control: &Receiver<OAuthControl>,
    timeout: Duration,
) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() >= deadline {
            return Err(format!(
                "login Google timeout {} menit; listener OAuth host ditutup. Klik OAuth host lagi untuk sesi baru",
                timeout.as_secs() / 60
            ));
        }
        match control.try_recv() {
            Ok(OAuthControl::Cancel) => {
                return Err("login Google dibatalkan; listener OAuth host ditutup".into());
            }
            Ok(OAuthControl::ManualCallback(url, reply)) => {
                match parse_manual_callback_url(&url, state) {
                    Ok(code) => {
                        let _ = reply.send(Ok(()));
                        return Ok(code);
                    }
                    Err(e) => {
                        // Callback manual salah/basi tidak membunuh
                        // listener; user masih bisa tempel yang benar.
                        let _ = reply.send(Err(e));
                    }
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                return Err("listener OAuth host ditutup (sesi berakhir)".into());
            }
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 16384];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                match parse_callback_request(&request, state) {
                    Ok(code) => {
                        let page = "<!doctype html><title>Rustivity</title><body style=\"font-family:system-ui;background:#160708;color:#fff7f2;text-align:center;padding:48px\"><h1>Login diterima</h1><p>Balik ke Rustivity, akunmu sedang disimpan.</p></body>";
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            page.len(),
                            page
                        );
                        return Ok(code);
                    }
                    Err(e) => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        if callback_error_is_fatal(&request, state) {
                            return Err(e);
                        }
                        // Selain penolakan Google ber-state sama:
                        // abaikan, listener tetap hidup.
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("listener OAuth host gagal: {e}")),
        }
    }
}

fn json_string(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = raw.find(&needle)?;
    let rest = raw[pos + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(match n {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                }
            }
            other => out.push(other),
        }
    }
    None
}

/// POST/GET via curl.exe; body/header rahasia lewat config stdin,
/// bukan argumen proses. Respons tidak di-log pemanggil.
fn curl_config(config: &str) -> Result<String, String> {
    use std::process::Stdio;
    let mut child = crate::win::hidden_command("curl.exe")
        .args(["-sS", "--max-time", "30", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl.exe tidak bisa jalan: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("stdin curl tertutup")?
        .write_all(config.as_bytes())
        .map_err(|e| format!("gagal kirim config curl: {e}"))?;
    let out = child
        .wait_with_output()
        .map_err(|e| format!("curl gagal: {e}"))?;
    let body = String::from_utf8_lossy(&out.stdout).into_owned();
    if body.trim().is_empty() {
        return Err(format!(
            "Google tidak membalas (curl status {})",
            out.status
        ));
    }
    Ok(body)
}

fn curl_escape(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

fn exchange_code(
    client_id: &str,
    client_secret: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<OAuthAccount, String> {
    let mut form = format!(
        "code={}&client_id={}&redirect_uri={}&grant_type=authorization_code&code_verifier={}",
        percent_encode(code),
        percent_encode(client_id),
        percent_encode(redirect_uri),
        percent_encode(verifier),
    );
    if !client_secret.trim().is_empty() {
        form.push_str(&format!(
            "&client_secret={}",
            percent_encode(client_secret.trim())
        ));
    }
    let config = format!(
        "url = \"https://oauth2.googleapis.com/token\"\nrequest = \"POST\"\nheader = \"Content-Type: application/x-www-form-urlencoded\"\ndata = \"{}\"\n",
        curl_escape(&form)
    );
    let body = curl_config(&config)?;
    if let Some(err) = json_string(&body, "error") {
        let desc = json_string(&body, "error_description").unwrap_or_default();
        return Err(format!(
            "tukar code ke token ditolak Google ({err} {desc}). Bila ini soal client_secret, isi google_client_secret di settings.json AgyHost (dari OAuth client milikmu) lalu coba lagi; import JSON tetap bisa dipakai."
        ));
    }
    let access = json_string(&body, "access_token").ok_or("access_token tidak ada di respons")?;
    let refresh = json_string(&body, "refresh_token").ok_or(
        "refresh_token tidak diberikan Google; coba lagi dan setujui consent sampai selesai",
    )?;
    Ok(OAuthAccount {
        email: String::new(),
        refresh_token: refresh,
        access_token: access,
        id_token: json_string(&body, "id_token").unwrap_or_default(),
        expiry_epoch: now_epoch() + json_number(&body, "expires_in").unwrap_or(3599),
    })
}

fn fetch_email(access_token: &str) -> Result<String, String> {
    let config = format!(
        "url = \"https://www.googleapis.com/oauth2/v2/userinfo\"\nheader = \"Authorization: Bearer {}\"\n",
        curl_escape(access_token)
    );
    let body = curl_config(&config)?;
    json_string(&body, "email").ok_or_else(|| "email userinfo tidak ada".to_string())
}

/// Cari pola client secret Google (GOCSPX-...) di byte binary.
/// Hanya dipakai runtime pada instalasi resmi milik user; hasil
/// tidak pernah di-log/disimpan. Kandidat terpanjang yang valid.
pub fn find_client_secret_in_bytes(bytes: &[u8]) -> Option<String> {
    let needle = b"GOCSPX-";
    let mut best: Option<String> = None;
    let mut start = 0;
    while start + needle.len() <= bytes.len() {
        let Some(pos) = bytes[start..]
            .windows(needle.len())
            .position(|w| w == needle)
            .map(|p| p + start)
        else {
            break;
        };
        let mut end = pos + needle.len();
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-' || bytes[end] == b'_')
            && end - pos < 80
        {
            end += 1;
        }
        if end - pos >= 20 {
            if let Ok(candidate) = std::str::from_utf8(&bytes[pos..end]) {
                if best
                    .as_ref()
                    .map(|b| candidate.len() > b.len())
                    .unwrap_or(true)
                {
                    best = Some(candidate.to_string());
                }
            }
        }
        start = pos + needle.len();
    }
    best
}

fn scan_file_for_client_secret(path: &std::path::Path) -> Option<String> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path).ok()?;
    let mut carry: Vec<u8> = Vec::new();
    loop {
        let mut chunk = vec![0u8; 1024 * 1024];
        let n = file.read(&mut chunk).ok()?;
        if n == 0 {
            return find_client_secret_in_bytes(&carry);
        }
        chunk.truncate(n);
        let mut window = carry.clone();
        window.extend_from_slice(&chunk);
        if let Some(secret) = find_client_secret_in_bytes(&window) {
            return Some(secret);
        }
        let keep = window.len().min(128);
        carry = window[window.len() - keep..].to_vec();
    }
}

/// Resolusi client secret runtime: settings/env user menang;
/// kosong -> scan binary core resmi milik user (core_path dan
/// Antigravity.exe di layout instalasi resmi). Mengembalikan
/// (secret, label sumber) — label saja yang boleh di-log.
pub fn resolve_client_secret_runtime(
    settings_secret: &str,
    core_path: Option<&std::path::Path>,
) -> (String, &'static str) {
    if !settings_secret.trim().is_empty() {
        return (settings_secret.trim().to_string(), "settings/env user");
    }
    if let Some(core) = core_path {
        let mut candidates = vec![core.to_path_buf()];
        if let Some(bin_dir) = core.parent() {
            // resources/bin/language_server.exe -> ../../Antigravity.exe
            if let Some(resources) = bin_dir.parent() {
                if let Some(app_dir) = resources.parent() {
                    candidates.push(app_dir.join("Antigravity.exe"));
                }
            }
            candidates.push(bin_dir.join("Antigravity.exe"));
        }
        for candidate in candidates {
            if candidate.is_file() {
                if let Some(secret) = scan_file_for_client_secret(&candidate) {
                    return (secret, "instalasi resmi user (runtime, memori saja)");
                }
            }
        }
    }
    (String::new(), "tidak ada (PKCE saja)")
}

/// Jalankan add account OAuth host. `open_url` membuka browser
/// default. Listener loopback hidup LISTENER_TIMEOUT_SECS (10
/// menit) atau sampai batal manual lewat channel kontrol.
pub fn add_account_google(
    client_id: &str,
    client_secret: &str,
    open_url: impl Fn(&str) -> bool,
    on_listening: impl Fn(u16, u64),
    control: Receiver<OAuthControl>,
) -> Result<OAuthAccount, String> {
    let client_id_owned = if client_id.trim().is_empty() {
        DEFAULT_CLIENT_ID.to_string()
    } else {
        client_id.trim().to_string()
    };
    let secret_owned = client_secret.to_string();
    let exchange_client_id = client_id_owned.clone();
    add_account_google_with_exchange(
        &client_id_owned,
        open_url,
        on_listening,
        control,
        move |code, verifier, redirect_uri| {
            let mut account = exchange_code(
                &exchange_client_id,
                &secret_owned,
                code,
                verifier,
                redirect_uri,
            )?;
            account.email = fetch_email(&account.access_token)?;
            Ok(account)
        },
    )
}

/// Alur auto OAuth persis yang dipakai tombol Tambah akun Google:
/// listener loopback persisten 10 menit -> browser -> callback
/// localhost otomatis -> tukar code -> email userinfo (di dalam
/// exchange). Exchange di-inject supaya test dummy bisa membuktikan
/// callback->akun tanpa jaringan/Google asli.
pub fn add_account_google_with_exchange(
    client_id: &str,
    open_url: impl Fn(&str) -> bool,
    on_listening: impl Fn(u16, u64),
    control: Receiver<OAuthControl>,
    exchange: impl Fn(&str, &str, &str) -> Result<OAuthAccount, String>,
) -> Result<OAuthAccount, String> {
    let client_id = if client_id.trim().is_empty() {
        DEFAULT_CLIENT_ID
    } else {
        client_id.trim()
    };
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("listener OAuth host lokal gagal: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("listener OAuth host gagal: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("port callback OAuth host tidak diketahui: {e}"))?
        .port();
    on_listening(port, LISTENER_TIMEOUT_SECS);
    let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let state = random_token("state");
    let verifier = random_token("verifier");
    let url = auth_url(client_id, &redirect_uri, &state, &pkce_challenge(&verifier));
    if !open_url(&url) {
        return Err("browser default tidak bisa dibuka untuk login Google".into());
    }
    let code = wait_for_code(
        &listener,
        &state,
        &control,
        Duration::from_secs(LISTENER_TIMEOUT_SECS),
    )?;
    let account = exchange(&code, &verifier, &redirect_uri)?;
    if !account.email.contains('@') {
        return Err("email userinfo hasil OAuth tidak valid".into());
    }
    if account.refresh_token.trim().is_empty() {
        return Err("refresh_token hasil OAuth kosong".into());
    }
    Ok(account)
}

/// Refresh grant akun tujuan sebelum switch: POST grant_type=
/// refresh_token ke oauth2.googleapis.com/token. Client secret
/// dari settings/env user bila ada; tanpa secret dicoba PKCE-less
/// dan error Google diteruskan jelas (jangan hardcode secret
/// Manager/9router). Respons tidak di-log.
pub fn refresh_grant(
    client_id: &str,
    client_secret: &str,
    grant: &crate::credstore::Grant,
) -> Result<crate::credstore::Grant, String> {
    if grant.is_fresh(now_epoch()) {
        return Ok(grant.clone());
    }
    let client_id = if client_id.trim().is_empty() {
        DEFAULT_CLIENT_ID
    } else {
        client_id.trim()
    };
    let mut form = format!(
        "client_id={}&refresh_token={}&grant_type=refresh_token",
        percent_encode(client_id),
        percent_encode(&grant.refresh_token)
    );
    if !client_secret.trim().is_empty() {
        form.push_str(&format!(
            "&client_secret={}",
            percent_encode(client_secret.trim())
        ));
    }
    let config = format!(
        "url = \"https://oauth2.googleapis.com/token\"\nrequest = \"POST\"\nheader = \"Content-Type: application/x-www-form-urlencoded\"\ndata = \"{}\"\n",
        curl_escape(&form)
    );
    let body = curl_config(&config)?;
    if let Some(err) = json_string(&body, "error") {
        let desc = json_string(&body, "error_description").unwrap_or_default();
        return Err(format!(
            "refresh token akun tujuan ditolak Google ({err} {desc}). Token bisa sudah dicabut/expired atau secret tidak cocok. Switch dibatalkan, akun lama tidak diubah."
        ));
    }
    let access = json_string(&body, "access_token")
        .ok_or("access_token tidak ada di respons refresh Google")?;
    let mut fresh = grant.clone();
    fresh.access_token = access;
    if let Some(refresh) = json_string(&body, "refresh_token") {
        fresh.refresh_token = refresh;
    }
    if let Some(id) = json_string(&body, "id_token") {
        fresh.id_token = Some(id);
    }
    fresh.expiry_epoch = now_epoch() + json_number(&body, "expires_in").unwrap_or(3599);
    // Verifikasi email grant hasil refresh = email tujuan.
    let email = fetch_email(&fresh.access_token)?;
    if !fresh.email.is_empty() && !email.eq_ignore_ascii_case(&fresh.email) {
        return Err("Email hasil refresh beda dari email akun tujuan; switch dibatalkan.".into());
    }
    fresh.email = email;
    Ok(fresh)
}

/// Cara grant tujuan disiapkan sebelum switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchGrantMode {
    /// Access vault masih segar: pakai langsung, tanpa refresh host.
    Fresh,
    /// Access kedaluwarsa + secret tersedia: refresh di host.
    HostRefresh,
    /// Access kedaluwarsa/kosong tanpa secret: tulis wrapper lengkap
    /// expiry lampau ke semua store, core resmi me-renew sendiri
    /// dari refresh_token. Switch tidak mentok client_secret.
    CoreRenew,
}

pub fn switch_grant_mode(
    grant: &crate::credstore::Grant,
    secret: &str,
    now: i64,
) -> SwitchGrantMode {
    if grant.is_fresh(now) {
        SwitchGrantMode::Fresh
    } else if !secret.trim().is_empty() {
        SwitchGrantMode::HostRefresh
    } else {
        SwitchGrantMode::CoreRenew
    }
}

/// Siapkan grant switch tanpa mewajibkan client_secret settings.
/// Bukti laporan riset: agy-switcher menyalin wrapper asli apa
/// adanya dan mengandalkan core me-renew dari refresh token;
/// Manager me-refresh di host hanya karena secret-nya tertanam.
pub fn prepare_switch_grant(
    client_id: &str,
    client_secret: &str,
    grant: &crate::credstore::Grant,
) -> Result<(crate::credstore::Grant, SwitchGrantMode), String> {
    let now = now_epoch();
    match switch_grant_mode(grant, client_secret, now) {
        SwitchGrantMode::Fresh => Ok((grant.clone(), SwitchGrantMode::Fresh)),
        SwitchGrantMode::HostRefresh => Ok((
            refresh_grant(client_id, client_secret, grant)?,
            SwitchGrantMode::HostRefresh,
        )),
        SwitchGrantMode::CoreRenew => {
            let mut g = grant.clone();
            // Expiry lampau memaksa core renew; access lama (bila
            // ada) dipertahankan apa adanya seperti byte asli.
            if g.expiry_epoch <= 0 || g.expiry_epoch > now - 60 {
                g.expiry_epoch = now - 60;
            }
            Ok((g, SwitchGrantMode::CoreRenew))
        }
    }
}

/// Validasi import: refresh token -> access segar + userinfo email
/// asli (pola Manager). Akun invalid = Err, bukan terimport bohong.
pub fn validate_import_account(
    client_id: &str,
    client_secret: &str,
    account: &crate::vault::AccountVault,
) -> Result<crate::vault::AccountVault, String> {
    let grant = account
        .to_grant()
        .ok_or("akun import tidak punya refresh_token")?;
    // Access import yang masih segar cukup diverifikasi userinfo;
    // selain itu refresh dulu.
    let fresh = if grant.is_fresh(now_epoch()) {
        let email = fetch_email(&grant.access_token)?;
        let mut g = grant.clone();
        g.email = email;
        g
    } else if client_secret.trim().is_empty() {
        // Tanpa secret host tidak bisa validasi refresh; simpan apa
        // adanya, core me-renew + verifikasi email saat switch.
        // Import tidak lagi gagal client_secret.
        grant.clone()
    } else {
        refresh_grant(client_id, client_secret, &grant)?
    };
    let mut validated = crate::vault::AccountVault::from_grant(&fresh);
    if validated.project_id.is_empty() {
        validated.project_id = account.project_id.clone();
    }
    Ok(validated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_url_pkce_and_scopes() {
        let url = auth_url(
            DEFAULT_CLIENT_ID,
            "http://127.0.0.1:12345/auth/callback",
            "state-dummy",
            &pkce_challenge("verifier-dummy"),
        );
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("access_type=offline"));
        assert!(url.contains("prompt=consent"));
        assert!(url.contains("openid"));
        assert!(!url.contains("client_secret"));
    }

    #[test]
    fn callback_parse_dummy_state_guard() {
        let req = "GET /callback?code=dummy%2Fcode&state=abc HTTP/1.1\r\nHost: x\r\n\r\n";
        assert_eq!(parse_callback_request(req, "abc").unwrap(), "dummy/code");
        assert!(parse_callback_request(req, "beda").is_err());
        assert!(parse_callback_request(
            "GET /callback?error=access_denied&state=abc HTTP/1.1\r\n\r\n",
            "abc"
        )
        .is_err());
    }

    #[test]
    fn listener_survives_bad_request_then_manual_callback() {
        use std::io::Write as _;
        use std::sync::mpsc;
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            wait_for_code(&listener, "state-dummy", &rx, Duration::from_secs(10))
        });
        // Request buruk (favicon) tidak boleh membunuh listener.
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = s.write_all(b"GET /favicon.ico HTTP/1.1\r\n\r\n");
        drop(s);
        std::thread::sleep(Duration::from_millis(200));
        // Callback manual salah state ditolak tapi listener hidup.
        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send(OAuthControl::ManualCallback(
            format!("http://127.0.0.1:{port}/callback?code=dummy&state=beda"),
            reply_tx,
        ))
        .unwrap();
        assert!(reply_rx.recv().unwrap().is_err());
        // Callback manual benar diterima handler host.
        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send(OAuthControl::ManualCallback(
            format!("http://127.0.0.1:{port}/callback?code=dummy%2Fcode&state=state-dummy"),
            reply_tx,
        ))
        .unwrap();
        assert!(reply_rx.recv().unwrap().is_ok());
        assert_eq!(waiter.join().unwrap().unwrap(), "dummy/code");
    }

    #[test]
    fn client_secret_runtime_scan_dummy() {
        let fake = format!("GOCSPX-{}", "dummySecretValue1234567890");
        let bytes = format!("binary\x00noise {fake} tail").into_bytes();
        assert_eq!(
            find_client_secret_in_bytes(&bytes).as_deref(),
            Some(fake.as_str())
        );
        assert!(find_client_secret_in_bytes(b"tidak ada secret").is_none());
        // Settings menang, label sumber saja yang di-log pemanggil.
        let (secret, source) = resolve_client_secret_runtime("dari-settings", None);
        assert_eq!(secret, "dari-settings");
        assert_eq!(source, "settings/env user");
        let (secret, source) = resolve_client_secret_runtime("", None);
        assert!(secret.is_empty());
        assert!(source.contains("PKCE"));
    }

    #[test]
    fn auto_oauth_callback_dummy_creates_profile_and_vault() {
        use std::io::Write as _;
        use std::sync::mpsc;
        let (url_tx, url_rx) = mpsc::channel::<String>();
        let (_control_tx, control_rx) = mpsc::channel::<OAuthControl>();
        let waiter = std::thread::spawn(move || {
            add_account_google_with_exchange(
                DEFAULT_CLIENT_ID,
                move |url| {
                    let _ = url_tx.send(url.to_string());
                    true
                },
                |_port, _secs| {},
                control_rx,
                |code, verifier, redirect_uri| {
                    assert_eq!(code, "dummy-code");
                    assert!(!verifier.is_empty());
                    assert!(redirect_uri.starts_with("http://127.0.0.1:"));
                    assert!(redirect_uri.ends_with("/callback"));
                    Ok(OAuthAccount {
                        email: "kedua@example.com".into(),
                        refresh_token: "1//dummy-refresh".into(),
                        access_token: "dummy-access".into(),
                        id_token: String::new(),
                        expiry_epoch: 1_800_000_000,
                    })
                },
            )
        });
        // Sentuh localhost callback seperti Chrome sesudah consent.
        let url = url_rx.recv().unwrap();
        let redirect = url
            .split("redirect_uri=")
            .nth(1)
            .and_then(|v| v.split('&').next())
            .map(percent_decode)
            .unwrap();
        let state = url
            .split("state=")
            .nth(1)
            .and_then(|v| v.split('&').next())
            .map(percent_decode)
            .unwrap();
        let port: u16 = redirect
            .trim_start_matches("http://127.0.0.1:")
            .trim_end_matches("/callback")
            .parse()
            .unwrap();
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = stream.write_all(
            format!(
                "GET /callback?code=dummy-code&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
            )
            .as_bytes(),
        );
        let account = waiter.join().unwrap().unwrap();
        assert_eq!(account.email, "kedua@example.com");

        // Kartu/profil + vault otomatis dari hasil callback.
        let base = std::env::temp_dir().join(format!(
            "rustivity-auto-oauth-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let mut store = crate::profile::ProfileStore::default();
        store.set_email(crate::profile::DEFAULT_SLUG, "utama@example.com");
        let profile = crate::vault::save_oauth_account_profile(
            &mut store,
            &base,
            &account.email,
            &account.refresh_token,
            &account.access_token,
            (!account.id_token.is_empty()).then_some(account.id_token.as_str()),
            account.expiry_epoch,
            |plain| Ok(plain.iter().map(|b| b ^ 0xA5).collect()),
        )
        .unwrap();
        assert_eq!(profile.email, "kedua@example.com");
        assert_ne!(profile.slug, crate::profile::DEFAULT_SLUG);
        crate::profile::save_store(&base, &store).unwrap();
        let loaded = crate::profile::load_store(&base);
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].email, "kedua@example.com");
        assert!(crate::vault::vault_has_refresh(
            &base,
            &profile.slug,
            |cipher| Ok(cipher.iter().map(|b| b ^ 0xA5).collect())
        ));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn listener_cancel_and_timeout() {
        use std::sync::mpsc;
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(OAuthControl::Cancel).unwrap();
        let err = wait_for_code(&listener, "s", &rx, Duration::from_secs(10)).unwrap_err();
        assert!(err.contains("dibatalkan"));
        let (_tx2, rx2) = mpsc::channel::<OAuthControl>();
        let err = wait_for_code(&listener, "s", &rx2, Duration::from_millis(50)).unwrap_err();
        assert!(err.contains("timeout"));
        assert_eq!(LISTENER_TIMEOUT_SECS, 600);
    }

    #[test]
    fn callback_error_fatal_only_google_reject_same_state() {
        assert!(callback_error_is_fatal(
            "GET /callback?error=access_denied&state=abc HTTP/1.1\r\n\r\n",
            "abc"
        ));
        assert!(!callback_error_is_fatal(
            "GET /callback?error=access_denied&state=beda HTTP/1.1\r\n\r\n",
            "abc"
        ));
        assert!(!callback_error_is_fatal(
            "GET /favicon.ico HTTP/1.1\r\n\r\n",
            "abc"
        ));
    }

    fn dummy_grant(expiry_epoch: i64) -> crate::credstore::Grant {
        crate::credstore::Grant {
            email: "dummy@example.com".into(),
            access_token: "access-dummy".into(),
            refresh_token: "1//refresh-dummy".into(),
            id_token: None,
            expiry_epoch,
            project_id: None,
        }
    }

    #[test]
    fn switch_mode_fresh_tanpa_refresh() {
        let now = 1_800_000_000;
        assert_eq!(
            switch_grant_mode(&dummy_grant(now + 3600), "", now),
            SwitchGrantMode::Fresh
        );
    }

    #[test]
    fn switch_mode_expired_tanpa_secret_core_renew() {
        let now = 1_800_000_000;
        assert_eq!(
            switch_grant_mode(&dummy_grant(now - 3600), "", now),
            SwitchGrantMode::CoreRenew
        );
        assert_eq!(
            switch_grant_mode(&dummy_grant(now - 3600), "secret-dummy", now),
            SwitchGrantMode::HostRefresh
        );
    }

    #[test]
    fn prepare_core_renew_expiry_lampau_tanpa_secret() {
        let mut grant = dummy_grant(0);
        grant.access_token.clear();
        let (prepared, mode) = prepare_switch_grant("", "", &grant).unwrap();
        assert_eq!(mode, SwitchGrantMode::CoreRenew);
        assert!(prepared.expiry_epoch > 0);
        assert!(prepared.expiry_epoch < now_epoch());
        assert_eq!(prepared.refresh_token, grant.refresh_token);
        assert!(prepared.validate().is_ok());
    }
}
