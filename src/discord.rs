//! Discord Rich Presence lewat IPC lokal (named pipe
//! `discord-ipc-0..9`). Tanpa client ID fitur nonaktif; client ID
//! dari settings `discord_client_id` atau env
//! `AGY_DISCORD_CLIENT_ID` — tidak ada client ID orang lain yang
//! di-hardcode. Thread latar, reconnect backoff, Discord mati
//! tidak memblokir UI.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_CLIENT_ID: &str = "1584924108565782740";

#[derive(Clone)]
pub struct RpcState {
    pub profile: String,
    pub project: String,
    pub model: String,
}

pub struct DiscordHandle {
    stop: Arc<AtomicBool>,
    pub state: Arc<Mutex<RpcState>>,
}

impl DiscordHandle {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn json_escape(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Payload SET_ACTIVITY. `state` = profil aktif (nama saja, tanpa
/// email). Asset key `rustivity` harus di-upload pemilik app di
/// Discord Developer Portal.
pub fn activity_payload(
    pid: u32,
    profile: &str,
    project: &str,
    model: &str,
    version: &str,
    start_secs: u64,
    nonce: &str,
) -> String {
    let state = if model.trim().is_empty() {
        format!("{profile} · v{version}")
    } else {
        model.trim().to_string()
    };
    let details = if project.trim().is_empty() {
        "Workspace"
    } else {
        project.trim()
    };
    format!(
        "{{\"cmd\":\"SET_ACTIVITY\",\"args\":{{\"pid\":{pid},\"activity\":{{\"details\":\"{}\",\"state\":\"{}\",\"timestamps\":{{\"start\":{start_secs}}},\"assets\":{{\"large_image\":\"rustivity\",\"large_text\":\"Rustivity\"}},\"buttons\":[{{\"label\":\"Get Rustivity\",\"url\":\"https://github.com/yogaxdd/antigravity-rust\"}}]}}}},\"nonce\":\"{}\"}}",
        json_escape(details),
        json_escape(&state),
        json_escape(nonce)
    )
}

pub fn handshake_payload(client_id: &str) -> String {
    format!("{{\"v\":1,\"client_id\":\"{}\"}}", json_escape(client_id))
}

/// Frame IPC Discord: opcode u32 LE + panjang u32 LE + JSON.
pub fn frame(opcode: u32, payload: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload.as_bytes());
    out
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(windows)]
fn connect_pipe() -> Option<std::fs::File> {
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(file) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
        {
            return Some(file);
        }
    }
    None
}

#[cfg(not(windows))]
fn connect_pipe() -> Option<std::fs::File> {
    None
}

fn read_frame(file: &mut std::fs::File) -> std::io::Result<()> {
    let mut header = [0u8; 8];
    file.read_exact(&mut header)?;
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 1_048_576 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "frame Discord terlalu besar",
        ));
    }
    let mut body = vec![0u8; len];
    file.read_exact(&mut body)?;
    Ok(())
}

/// Mulai thread Rich Presence. `profile` awal; update lewat
/// `handle.state`. Berhenti saat `handle.stop()`.
pub fn start(client_id: String, profile: String, version: String) -> DiscordHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(RpcState {
        profile,
        project: String::new(),
        model: String::new(),
    }));
    let handle = DiscordHandle {
        stop: stop.clone(),
        state: state.clone(),
    };
    std::thread::spawn(move || {
        let start_secs = now_secs();
        let mut backoff = Duration::from_secs(2);
        let mut nonce = 0u64;
        while !stop.load(Ordering::Relaxed) {
            let Some(mut pipe) = connect_pipe() else {
                sleep_interruptible(&stop, backoff);
                backoff = (backoff * 2).min(Duration::from_secs(60));
                continue;
            };
            backoff = Duration::from_secs(2);
            let mut alive = pipe
                .write_all(&frame(0, &handshake_payload(&client_id)))
                .is_ok()
                && read_frame(&mut pipe).is_ok();
            let mut last_profile = String::new();
            while alive && !stop.load(Ordering::Relaxed) {
                let current = state.lock().map(|s| s.clone()).unwrap_or(RpcState {
                    profile: String::new(),
                    project: String::new(),
                    model: String::new(),
                });
                let key = format!("{}|{}|{}", current.profile, current.project, current.model);
                if key != last_profile {
                    nonce += 1;
                    let payload = activity_payload(
                        std::process::id(),
                        &current.profile,
                        &current.project,
                        &current.model,
                        &version,
                        start_secs,
                        &nonce.to_string(),
                    );
                    alive = pipe.write_all(&frame(1, &payload)).is_ok()
                        && read_frame(&mut pipe).is_ok();
                    last_profile = key;
                } else {
                    sleep_interruptible(&stop, Duration::from_secs(5));
                }
            }
            // Tutup pipe: activity hilang dari Discord.
            drop(pipe);
            sleep_interruptible(&stop, backoff);
        }
    });
    handle
}

fn sleep_interruptible(stop: &AtomicBool, total: Duration) {
    let mut waited = Duration::ZERO;
    while waited < total && !stop.load(Ordering::Relaxed) {
        let step = Duration::from_millis(200).min(total - waited);
        std::thread::sleep(step);
        waited += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_payload_shape() {
        let payload = activity_payload(
            42,
            "Akun utama",
            "antigravity-rust",
            "Gemini Hydrogen Low",
            "0.3.7",
            1_700_000_000,
            "1",
        );
        assert!(payload.contains("\"cmd\":\"SET_ACTIVITY\""), "{payload}");
        assert!(
            payload.contains("\"details\":\"antigravity-rust\""),
            "{payload}"
        );
        assert!(payload.contains("Get Rustivity"), "{payload}");
        assert!(
            payload.contains("\"state\":\"Akun utama · v0.3.7\""),
            "{payload}"
        );
        assert!(
            payload.contains("\"large_image\":\"rustivity\""),
            "{payload}"
        );
        assert!(payload.contains("\"start\":1700000000"), "{payload}");
        assert!(!payload.contains('@'), "tanpa email: {payload}");
    }

    #[test]
    fn framing_ipc() {
        let bytes = frame(1, "{}");
        assert_eq!(&bytes[0..4], &1u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &2u32.to_le_bytes());
        assert_eq!(&bytes[8..], b"{}");
        assert!(handshake_payload("123").contains("\"client_id\":\"123\""));
    }
}
