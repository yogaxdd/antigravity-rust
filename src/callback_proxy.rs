//! Callback proxy host persisten selama sesi login core.
//!
//! Akar bug LOQ v0.4.11: callback manual hanya diteruskan sekali
//! ke port listener core asal. Sesudah refresh Chrome / restart
//! core / refresh account manager listener itu sudah mati
//! (refused) dan code dibuang, padahal sesi login belum selesai.
//!
//! Proxy ini hidup 10 menit melewati refresh UI dan restart core:
//! menerima callback manual maupun callback Chrome langsung
//! (host mengikat port callback asal sesudah listener core mati,
//! jadi refresh halaman callback Chrome sampai ke host), menyimpan
//! path+query terenkripsi di memori saja (DPAPI di Windows), lalu
//! meneruskannya ke listener core terbaru — port asal, atau port
//! redirect_uri auth URL core terbaru yang terdaftar — begitu core
//! siap. Code/state tidak pernah di-log dan tidak ditulis ke disk.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const PROXY_TIMEOUT_SECS: u64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProxyStatus {
    pub listener_port: Option<u16>,
    pub target_port: Option<u16>,
    pub remaining_secs: u64,
    pub pending: bool,
    pub delivered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptOutcome {
    Delivered(u16),
    Queued,
}

enum Control {
    Manual {
        port: u16,
        path_query: String,
        reply: Sender<Result<AcceptOutcome, String>>,
    },
    CoreReady {
        port: Option<u16>,
    },
    Cancel,
}

struct Inner {
    deadline: Instant,
    target_port: Option<u16>,
    listener_port: Option<u16>,
    pending_encrypted: Option<Vec<u8>>,
    delivered: bool,
    active: bool,
    mem_key: Vec<u8>,
}

pub struct CallbackProxy {
    inner: Arc<Mutex<Inner>>,
    tx: Sender<Control>,
}

static GLOBAL: OnceLock<Mutex<Option<Arc<CallbackProxy>>>> = OnceLock::new();

fn global_slot() -> &'static Mutex<Option<Arc<CallbackProxy>>> {
    GLOBAL.get_or_init(|| Mutex::new(None))
}

/// Sesi proxy global: dibuat sekali per sesi login, dipakai ulang
/// melewati refresh account manager / restart core. Sesi kedaluwarsa
/// diganti sesi baru.
pub fn ensure_session() -> Arc<CallbackProxy> {
    let mut slot = global_slot().lock().unwrap();
    if let Some(proxy) = slot.as_ref() {
        if proxy.status().is_some() {
            return Arc::clone(proxy);
        }
    }
    let proxy = Arc::new(CallbackProxy::start(Duration::from_secs(
        PROXY_TIMEOUT_SECS,
    )));
    *slot = Some(Arc::clone(&proxy));
    proxy
}

pub fn global_status() -> Option<ProxyStatus> {
    let slot = global_slot().lock().unwrap();
    slot.as_ref().and_then(|p| p.status())
}

pub fn cancel_global() {
    let mut slot = global_slot().lock().unwrap();
    if let Some(proxy) = slot.take() {
        proxy.cancel();
    }
}

/// Daftarkan listener core terbaru dari auth URL yang core minta
/// dibuka (redirect_uri=http://127.0.0.1:<port>/callback). URL
/// tidak diubah; host hanya belajar port tujuan callback.
pub fn register_auth_url(url: &str) -> Option<u16> {
    let port = redirect_uri_port(url)?;
    let proxy = ensure_session();
    proxy.core_ready(Some(port));
    Some(port)
}

pub fn redirect_uri_port(url: &str) -> Option<u16> {
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key == "redirect_uri" {
            let decoded = percent_decode(value);
            let (port, _) = parse_callback_url(&format!("{decoded}?state=x")).ok()?;
            return Some(port);
        }
    }
    None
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

/// Validasi URL callback: hanya http://localhost:<port> atau
/// 127.0.0.1, path callback dikenal, query berisi code/state.
/// Mengembalikan (port, path+query). Query tidak pernah di-log.
pub fn parse_callback_url(raw: &str) -> Result<(u16, String), String> {
    let url = raw.trim();
    if url.len() > 4096 {
        return Err("URL kepanjangan".into());
    }
    if url.contains('#') || url.contains(char::is_whitespace) {
        return Err("URL mengandung fragment/spasi".into());
    }
    let rest = url
        .strip_prefix("http://")
        .ok_or("harus diawali http://localhost: atau http://127.0.0.1:")?;
    let (authority, path_query) = rest.split_once('/').ok_or("path callback tidak ada")?;
    if authority.contains('@') {
        return Err("userinfo tidak diizinkan".into());
    }
    let (host, port_raw) = authority
        .rsplit_once(':')
        .ok_or("port localhost tidak ada")?;
    if host != "localhost" && host != "127.0.0.1" {
        return Err("host harus localhost atau 127.0.0.1".into());
    }
    let port: u16 = port_raw.parse().map_err(|_| "port tidak valid")?;
    if port == 0 {
        return Err("port tidak valid".into());
    }
    let pq = format!("/{path_query}");
    let (path, query) = pq
        .split_once('?')
        .ok_or("query callback (state/code) tidak ada")?;
    if !matches!(path, "/auth/callback" | "/oauth/callback" | "/callback") {
        return Err(format!(
            "path callback tidak dikenal: {path} (diterima /auth/callback, /oauth/callback, /callback; port terdeteksi {port})"
        ));
    }
    if query.is_empty() || !(query.contains("code=") || query.contains("state=")) {
        return Err(format!(
            "query callback di path {path} port {port} harus berisi code/state"
        ));
    }
    Ok((port, pq))
}

fn forward_to(port: u16, path_query: &str) -> Result<u16, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(900))
        .map_err(|e| format!("listener core di localhost:{port} tidak menjawab ({e})"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let req =
        format!("GET {path_query} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("gagal kirim callback ({e})"))?;
    let mut buf = [0u8; 512];
    let n = stream
        .read(&mut buf)
        .map_err(|e| format!("gagal baca respons core ({e})"))?;
    let head = String::from_utf8_lossy(&buf[..n]);
    head.split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "respons core tidak dikenal".to_string())
}

/// Enkripsi memori saja: DPAPI user-scope di Windows; fallback
/// keystream SHA-256 berkunci acak per sesi (kunci tidak pernah
/// meninggalkan memori proses). Plaintext code tidak disimpan.
fn encrypt_memory(plain: &[u8], mem_key: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        let _ = mem_key;
        let cipher = crate::vault::dpapi_encrypt(plain)?;
        let mut out = b"DPAPI1".to_vec();
        out.extend_from_slice(&cipher);
        Ok(out)
    }
    #[cfg(not(windows))]
    {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|e| format!("random gagal: {e}"))?;
        let mut out = b"MEM1".to_vec();
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&xor_keystream(plain, mem_key, &nonce));
        Ok(out)
    }
}

fn decrypt_memory(cipher: &[u8], mem_key: &[u8]) -> Result<Vec<u8>, String> {
    if let Some(rest) = cipher.strip_prefix(b"DPAPI1") {
        let _ = mem_key;
        return crate::vault::dpapi_decrypt(rest);
    }
    if let Some(rest) = cipher.strip_prefix(b"MEM1") {
        if rest.len() < 16 {
            return Err("cipher callback rusak".into());
        }
        let (nonce, body) = rest.split_at(16);
        return Ok(xor_keystream(body, mem_key, nonce));
    }
    Err("format cipher callback tidak dikenal".into())
}

fn xor_keystream(data: &[u8], key: &[u8], nonce: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u64 = 0;
    while out.len() < data.len() {
        let mut seed = Vec::new();
        seed.extend_from_slice(key);
        seed.extend_from_slice(nonce);
        seed.extend_from_slice(&counter.to_le_bytes());
        let block = crate::update::sha256_hex(&seed);
        let block_bytes: Vec<u8> = (0..block.len())
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(block.get(i..i + 2)?, 16).ok())
            .collect();
        for b in block_bytes {
            if out.len() >= data.len() {
                break;
            }
            out.push(data[out.len()] ^ b);
        }
        counter += 1;
    }
    out
}

impl CallbackProxy {
    pub fn start(timeout: Duration) -> Self {
        let mut mem_key = vec![0u8; 32];
        let _ = getrandom::fill(&mut mem_key);
        let inner = Arc::new(Mutex::new(Inner {
            deadline: Instant::now() + timeout,
            target_port: None,
            listener_port: None,
            pending_encrypted: None,
            delivered: false,
            active: true,
            mem_key,
        }));
        let (tx, rx) = std::sync::mpsc::channel::<Control>();
        let thread_inner = Arc::clone(&inner);
        std::thread::spawn(move || proxy_loop(thread_inner, rx));
        Self { inner, tx }
    }

    pub fn status(&self) -> Option<ProxyStatus> {
        let inner = self.inner.lock().unwrap();
        if !inner.active || Instant::now() >= inner.deadline {
            return None;
        }
        Some(ProxyStatus {
            listener_port: inner.listener_port,
            target_port: inner.target_port,
            remaining_secs: inner
                .deadline
                .saturating_duration_since(Instant::now())
                .as_secs(),
            pending: inner.pending_encrypted.is_some(),
            delivered: inner.delivered,
        })
    }

    /// Terima callback manual: coba teruskan sekarang; listener
    /// core mati bukan error final — callback diantre terenkripsi
    /// dan proxy mengikat port asal untuk refresh Chrome.
    pub fn accept_manual(&self, raw_url: &str) -> Result<AcceptOutcome, String> {
        let (port, path_query) = parse_callback_url(raw_url)?;
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        self.tx
            .send(Control::Manual {
                port,
                path_query,
                reply: reply_tx,
            })
            .map_err(|_| "callback proxy host sudah tutup".to_string())?;
        reply_rx
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| "callback proxy host tidak membalas".to_string())?
    }

    pub fn core_ready(&self, port: Option<u16>) {
        let _ = self.tx.send(Control::CoreReady { port });
    }

    pub fn cancel(&self) {
        let _ = self.tx.send(Control::Cancel);
        let mut inner = self.inner.lock().unwrap();
        inner.active = false;
        inner.pending_encrypted = None;
        inner.listener_port = None;
    }

    #[cfg(test)]
    fn pending_cipher_contains(&self, needle: &[u8]) -> bool {
        let inner = self.inner.lock().unwrap();
        inner
            .pending_encrypted
            .as_ref()
            .map(|c| c.windows(needle.len()).any(|w| w == needle))
            .unwrap_or(false)
    }
}

fn store_pending(inner: &Arc<Mutex<Inner>>, port: u16, path_query: &str) -> Result<(), String> {
    let mut guard = inner.lock().unwrap();
    let encrypted = encrypt_memory(path_query.as_bytes(), &guard.mem_key.clone())?;
    guard.pending_encrypted = Some(encrypted);
    guard.target_port = Some(port);
    guard.delivered = false;
    guard.active = true;
    Ok(())
}

/// Coba teruskan antrean ke target. Listener host yang mengikat
/// port target dilepas dulu supaya core bisa menjawab di port itu.
fn try_forward(
    inner: &Arc<Mutex<Inner>>,
    listener: &mut Option<TcpListener>,
) -> Option<Result<u16, String>> {
    let (target, cipher, mem_key) = {
        let guard = inner.lock().unwrap();
        (
            guard.target_port?,
            guard.pending_encrypted.clone()?,
            guard.mem_key.clone(),
        )
    };
    if listener
        .as_ref()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        == Some(target)
    {
        *listener = None;
        inner.lock().unwrap().listener_port = None;
    }
    let plain = match decrypt_memory(&cipher, &mem_key) {
        Ok(p) => p,
        Err(e) => return Some(Err(e)),
    };
    let path_query = String::from_utf8_lossy(&plain).into_owned();
    match forward_to(target, &path_query) {
        Ok(status) if (200..400).contains(&status) => {
            let mut guard = inner.lock().unwrap();
            guard.pending_encrypted = None;
            guard.delivered = true;
            crate::host_log!(
                "callback proxy: callback diteruskan ke listener core port {target} (HTTP {status})"
            );
            Some(Ok(status))
        }
        Ok(status) => Some(Err(format!(
            "listener core port {target} membalas HTTP {status}"
        ))),
        Err(e) => Some(Err(e)),
    }
}

fn proxy_loop(inner: Arc<Mutex<Inner>>, rx: Receiver<Control>) {
    let mut listener: Option<TcpListener> = None;
    let mut next_retry = Instant::now();
    loop {
        {
            let guard = inner.lock().unwrap();
            if !guard.active || Instant::now() >= guard.deadline {
                break;
            }
        }
        // Kontrol manual / core siap / batal.
        loop {
            match rx.try_recv() {
                Ok(Control::Cancel) => {
                    let mut guard = inner.lock().unwrap();
                    guard.active = false;
                    guard.pending_encrypted = None;
                    guard.listener_port = None;
                    return;
                }
                Ok(Control::Manual {
                    port,
                    path_query,
                    reply,
                }) => {
                    let outcome = store_pending(&inner, port, &path_query).map(|()| {
                        match try_forward(&inner, &mut listener) {
                            Some(Ok(status)) => AcceptOutcome::Delivered(status),
                            _ => AcceptOutcome::Queued,
                        }
                    });
                    if matches!(outcome, Ok(AcceptOutcome::Queued)) {
                        crate::host_log!(
                            "callback proxy: listener core port {port} belum menjawab; callback diantre terenkripsi di memori, proxy tetap hidup"
                        );
                        next_retry = Instant::now() + Duration::from_secs(2);
                    }
                    let _ = reply.send(outcome);
                }
                Ok(Control::CoreReady { port }) => {
                    if let Some(port) = port {
                        let mut guard = inner.lock().unwrap();
                        if guard.target_port != Some(port) {
                            crate::host_log!(
                                "callback proxy: listener core terbaru terdaftar port {port}"
                            );
                        }
                        guard.target_port = Some(port);
                    }
                    next_retry = Instant::now();
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        // Retry antrean berkala / saat core siap.
        let has_pending = inner.lock().unwrap().pending_encrypted.is_some();
        if has_pending && Instant::now() >= next_retry {
            match try_forward(&inner, &mut listener) {
                Some(Ok(_)) => {}
                _ => next_retry = Instant::now() + Duration::from_secs(2),
            }
        }
        // Listener host: ikat port callback asal bila bebas (core
        // mati) supaya refresh Chrome sampai ke host; tanpa target
        // ikat port acak. Bila core masih memegang port, bind gagal
        // dan Chrome langsung ke core seperti biasa.
        // Listener awal port acak wajib pindah mengikat port
        // callback asal begitu target diketahui, supaya refresh
        // Chrome ke port asal sampai ke host sesudah core mati.
        {
            let target = inner.lock().unwrap().target_port;
            if let (Some(target), Some(bound)) = (target, listener.as_ref()) {
                if bound.local_addr().map(|a| a.port()).ok() != Some(target) {
                    listener = None;
                    inner.lock().unwrap().listener_port = None;
                }
            }
        }
        if listener.is_none() {
            let target = inner.lock().unwrap().target_port;
            let bind_port = target.unwrap_or(0);
            if let Ok(bound) = TcpListener::bind(("127.0.0.1", bind_port)) {
                let _ = bound.set_nonblocking(true);
                let port = bound.local_addr().map(|a| a.port()).ok();
                inner.lock().unwrap().listener_port = port;
                if let Some(port) = port {
                    crate::host_log!(
                        "callback proxy host hidup di 127.0.0.1:{port} selama sesi login"
                    );
                }
                listener = Some(bound);
            }
        }
        if let Some(bound) = listener.as_ref() {
            match bound.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut buf = [0u8; 16384];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let target = request
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("")
                        .to_string();
                    let listener_port = bound.local_addr().map(|a| a.port()).unwrap_or(0);
                    let parsed =
                        parse_callback_url(&format!("http://127.0.0.1:{listener_port}{target}"));
                    match parsed {
                        Ok((port, path_query)) => {
                            let page = "<!doctype html><title>Rustivity</title><body style=\"font-family:system-ui;background:#160708;color:#fff7f2;text-align:center;padding:48px\"><h1>Callback diterima Rustivity</h1><p>Balik ke Rustivity. Callback diteruskan ke core begitu listener-nya siap; jangan refresh berulang.</p></body>";
                            let _ = write!(
                                stream,
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                page.len(),
                                page
                            );
                            drop(stream);
                            if store_pending(&inner, port, &path_query).is_ok() {
                                crate::host_log!(
                                    "callback proxy: callback Chrome diterima host port {port}, diantre terenkripsi di memori"
                                );
                                next_retry = Instant::now() + Duration::from_millis(300);
                            }
                        }
                        Err(_) => {
                            let _ = write!(
                                stream,
                                "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(80));
                }
                Err(_) => {
                    listener = None;
                    inner.lock().unwrap().listener_port = None;
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(120));
        }
    }
    let mut guard = inner.lock().unwrap();
    guard.active = false;
    guard.pending_encrypted = None;
    guard.listener_port = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_core() -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            req
        });
        (port, handle)
    }

    fn dead_port() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        port
    }

    #[test]
    fn manual_callback_queued_encrypted_then_forwarded_to_latest_core() {
        let proxy = CallbackProxy::start(Duration::from_secs(30));
        let old_port = dead_port();
        let outcome = proxy
            .accept_manual(&format!(
                "http://127.0.0.1:{old_port}/callback?code=dummy-secret-code&state=dummy-state"
            ))
            .unwrap();
        assert_eq!(outcome, AcceptOutcome::Queued);
        // Antrean terenkripsi: code dummy tidak ada di cipher memori.
        assert!(!proxy.pending_cipher_contains(b"dummy-secret-code"));
        assert!(proxy.status().unwrap().pending);
        // Refresh UI/core restart disimulasikan status tetap hidup,
        // lalu core terbaru siap di port lain.
        std::thread::sleep(Duration::from_millis(250));
        assert!(proxy.status().is_some());
        let (core_port, core) = dummy_core();
        proxy.core_ready(Some(core_port));
        let req = core.join().unwrap();
        assert!(req.contains("/callback?code=dummy-secret-code"));
        std::thread::sleep(Duration::from_millis(200));
        let status = proxy.status().unwrap();
        assert!(!status.pending && status.delivered);
        proxy.cancel();
    }

    #[test]
    fn chrome_refresh_hits_host_listener_after_core_listener_dies() {
        let proxy = CallbackProxy::start(Duration::from_secs(30));
        let old_port = dead_port();
        // Manual pertama gagal ke core mati -> proxy mengikat port asal.
        assert_eq!(
            proxy
                .accept_manual(&format!(
                    "http://127.0.0.1:{old_port}/callback?code=first-dummy&state=s1"
                ))
                .unwrap(),
            AcceptOutcome::Queued
        );
        // Tunggu listener host mengikat port asal, lalu refresh Chrome.
        let mut bound = false;
        for _ in 0..50 {
            if proxy.status().and_then(|s| s.listener_port) == Some(old_port) {
                bound = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(bound, "listener host tidak mengikat port callback asal");
        let mut stream = TcpStream::connect(("127.0.0.1", old_port)).unwrap();
        stream
            .write_all(
                format!(
                    "GET /callback?code=refresh-dummy&state=s1 HTTP/1.1\r\nHost: 127.0.0.1:{old_port}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("Callback diterima Rustivity"));
        assert!(!proxy.pending_cipher_contains(b"refresh-dummy"));
        // Core terbaru siap: callback hasil refresh diteruskan.
        let (core_port, core) = dummy_core();
        proxy.core_ready(Some(core_port));
        let req = core.join().unwrap();
        assert!(req.contains("code=refresh-dummy"));
        proxy.cancel();
    }

    #[test]
    fn redirect_uri_port_from_auth_url() {
        let url = "https://accounts.google.com/o/oauth2/v2/auth?client_id=x&redirect_uri=http%3A%2F%2F127.0.0.1%3A64623%2Fcallback&state=dummy";
        assert_eq!(redirect_uri_port(url), Some(64623));
        assert_eq!(redirect_uri_port("https://example.com/?x=1"), None);
        assert_eq!(PROXY_TIMEOUT_SECS, 600);
    }
}
