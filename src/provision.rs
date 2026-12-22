//! Auto-provision core saat first-run (v0.2): bila `language_server`
//! tidak ditemukan, host menawarkan unduh installer resmi langsung
//! dari Google — atas klik user, tidak pernah diam-diam.
//!
//! Model distribusi yang disengaja: ZIP AgyHost TIDAK berisi binary
//! Google (tertutup, redistribusi, cepat basi). Core selalu datang
//! langsung dari Google ke PC user. Alurnya:
//!
//! Resolusi URL installer Windows x64 resmi dengan parse halaman
//! https://antigravity.google/download (cari URL bucket
//! antigravity-hub .../windows-x64/Antigravity-x64.exe), fallback feed
//! rilis hub antigravity-hub-auto-updater...run.app/releases (JSON
//! version+execution_id) lalu susun URL bucket yang sama. URL hasil
//! resolusi divalidasi ketat (host+prefix+suffix) sebelum dipakai;
//! URL tebakan tidak pernah di-hardcode.
//!
//! Unduh pakai `curl.exe` bawaan Windows (TLS sistem, progres %
//! diteruskan ke splash) ke folder data AgyHost. Verifikasi
//! Authenticode via PowerShell `Get-AuthenticodeSignature`: status
//! harus Valid dan signer `O=Google LLC`. Gagal = file dihapus,
//! berhenti, tidak ada yang dijalankan. Terakhir installer NSIS
//! silent per-user (`/S`) dijalankan, installer dihapus, pemanggil
//! mencari core lagi. Electron resmi boleh tetap ada di disk;
//! AgyHost tidak pernah menjalankannya.

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::host_log;

pub const DOWNLOAD_PAGE: &str = "https://antigravity.google/download";
const RELEASES_FEED: &str =
    "https://antigravity-hub-auto-updater-974169037036.us-central1.run.app/releases";
const HUB_PREFIX: &str = "https://storage.googleapis.com/antigravity-public/antigravity-hub/";
const WIN_X64_SUFFIX: &str = "/windows-x64/Antigravity-x64.exe";

/// URL installer hanya dipercaya bila persis pola bucket hub resmi:
/// https, host storage.googleapis.com, prefix antigravity-hub, suffix
/// artifact Windows x64, tanpa query/fragment/userinfo/traversal.
pub fn validate_installer_url(url: &str) -> Result<(), String> {
    let reject = |why: &str| Err(format!("URL installer ditolak ({why}): {url}"));
    if url.trim() != url || url.contains(char::is_whitespace) {
        return reject("mengandung spasi");
    }
    if !url.starts_with(HUB_PREFIX) {
        return reject("bukan bucket antigravity-hub resmi");
    }
    if !url.ends_with(WIN_X64_SUFFIX) {
        return reject("bukan artifact windows-x64/Antigravity-x64.exe");
    }
    if url.contains('?') || url.contains('#') || url.contains('@') || url.contains('\\') {
        return reject("query/fragment/userinfo tidak diizinkan");
    }
    let middle = &url[HUB_PREFIX.len()..url.len() - WIN_X64_SUFFIX.len()];
    // middle = "<versi>-<build>", mis. "2.42.1-5902526466359296"
    let Some((version, build)) = middle.rsplit_once('-') else {
        return reject("format versi-build tidak dikenal");
    };
    let version_ok = !version.is_empty()
        && version
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    let build_ok = !build.is_empty() && build.chars().all(|c| c.is_ascii_digit());
    if !version_ok || !build_ok || middle.contains('/') {
        return reject("format versi-build tidak dikenal");
    }
    Ok(())
}

/// Cari URL installer Windows x64 di HTML halaman download resmi.
pub fn parse_download_page(html: &str) -> Option<String> {
    let mut search_from = 0usize;
    while let Some(rel) = html[search_from..].find(HUB_PREFIX) {
        let start = search_from + rel;
        let tail = &html[start..];
        let end = tail
            .find(|c: char| c == '"' || c == '\'' || c == '<' || c == '>' || c.is_whitespace())
            .unwrap_or(tail.len());
        let candidate = tail[..end].trim_end_matches(['\\', ')', ']', ',']);
        if validate_installer_url(candidate).is_ok() {
            return Some(candidate.to_string());
        }
        search_from = start + HUB_PREFIX.len();
    }
    None
}

/// Susun URL installer dari JSON feed rilis hub:
/// `[{"version":"2.42.1","execution_id":"5902..."}, ...]` atau
/// `{"versions":[...]}`. Entri pertama = terbaru.
pub fn parse_releases_feed(raw: &str) -> Option<String> {
    let version = extract_json_string(raw, "version")?;
    let execution_id = extract_json_string(raw, "execution_id")?;
    let url = format!("{HUB_PREFIX}{version}-{execution_id}{WIN_X64_SUFFIX}");
    validate_installer_url(&url).ok()?;
    Some(url)
}

fn extract_json_string(raw: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let start = raw.find(&needle)? + needle.len();
    let rest = raw[start..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Klasifikasi output Get-AuthenticodeSignature: baris 1 status,
/// baris 2 subject signer. Lolos hanya Valid + O=Google LLC.
pub fn signature_is_google(output: &str) -> bool {
    let mut lines = output.lines().map(str::trim).filter(|l| !l.is_empty());
    let status_ok = lines
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("Valid"));
    let subject_ok = lines
        .next()
        .is_some_and(|s| s.contains("O=Google LLC") || s.contains("O = Google LLC"));
    status_ok && subject_ok
}

/// Ambil persen dari output progress curl (`--progress-bar`):
/// baris seperti `####                  12.3%`. None bila tidak ada.
pub fn parse_curl_percent(line: &str) -> Option<f32> {
    let pct = line.rfind('%')?;
    let before = &line[..pct];
    let number: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let value: f32 = number.parse().ok()?;
    if (0.0..=100.0).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn curl_fetch_text(url: &str) -> Result<String, String> {
    let output = crate::win::hidden_command("curl.exe")
        .args(["-fsSL", "--max-time", "30", "-A", "AgyHost/0.2", url])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Gagal menjalankan curl.exe bawaan Windows: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "curl gagal mengambil {url} (status {})",
            output.status
        ));
    }
    if output.stdout.len() > 8 * 1024 * 1024 {
        return Err(format!("Respons {url} terlalu besar, ditolak."));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Resolusi URL installer resmi: halaman download dulu, feed rilis
/// sebagai fallback. Error Bahasa Indonesia siap tampil.
pub fn resolve_installer_url() -> Result<String, String> {
    let mut errors: Vec<String> = Vec::new();
    match curl_fetch_text(DOWNLOAD_PAGE) {
        Ok(html) => {
            if let Some(url) = parse_download_page(&html) {
                host_log!("URL installer dari halaman download resmi: {url}");
                return Ok(url);
            }
            errors.push("halaman download tidak memuat URL installer Windows x64".into());
        }
        Err(e) => errors.push(e),
    }
    match curl_fetch_text(RELEASES_FEED) {
        Ok(raw) => {
            if let Some(url) = parse_releases_feed(&raw) {
                host_log!("URL installer dari feed rilis hub: {url}");
                return Ok(url);
            }
            errors.push("feed rilis hub tidak memuat versi valid".into());
        }
        Err(e) => errors.push(e),
    }
    Err(format!(
        "Tidak bisa menemukan URL installer resmi Antigravity.\n\n{}\n\n\
         Cek koneksi internet, atau download manual dari {DOWNLOAD_PAGE} \
         lalu tekan Coba lagi.",
        errors.join("\n")
    ))
}

/// Unduh file apa pun dengan progres % (curl.exe bawaan Windows).
/// Dipakai provision core dan self-update. URL divalidasi pemanggil.
pub fn download_with_progress(
    url: &str,
    dest: &Path,
    mut on_progress: impl FnMut(f32),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Gagal membuat folder unduhan: {e}"))?;
    }
    let partial = {
        let mut name = dest.as_os_str().to_os_string();
        name.push(".part");
        PathBuf::from(name)
    };
    let _ = std::fs::remove_file(&partial);

    host_log!("mengunduh dari {url}");
    let mut child = crate::win::hidden_command("curl.exe")
        .args([
            "-fL",
            "--progress-bar",
            "--connect-timeout",
            "30",
            "--speed-limit",
            "1024",
            "--speed-time",
            "60",
            "-A",
            "AgyHost/0.2",
            "-o",
        ])
        .arg(&partial)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Gagal menjalankan curl.exe bawaan Windows: {e}"))?;

    // curl menulis progress ke stderr dengan \r; baca per potongan.
    if let Some(stderr) = child.stderr.take() {
        let mut reader = BufReader::new(stderr);
        let mut buf = [0u8; 512];
        let mut pending = String::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    pending.push_str(&String::from_utf8_lossy(&buf[..n]));
                    // Ambil persen terakhir yang terlihat di potongan ini.
                    if let Some(pct) = pending
                        .split(['\r', '\n'])
                        .filter_map(parse_curl_percent)
                        .next_back()
                    {
                        on_progress(pct);
                    }
                    if pending.len() > 4096 {
                        pending = pending.split_off(pending.len() - 512);
                    }
                }
                Err(_) => break,
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("Menunggu curl selesai gagal: {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&partial);
        return Err(format!(
            "Unduhan gagal (curl status {status}).\n\n\
             Cek koneksi internet lalu coba lagi."
        ));
    }
    let size = std::fs::metadata(&partial).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        let _ = std::fs::remove_file(&partial);
        return Err("File hasil unduhan kosong. Cek koneksi lalu coba lagi.".to_string());
    }
    std::fs::rename(&partial, dest)
        .map_err(|e| format!("Gagal menyimpan unduhan ke {}: {e}", dest.display()))?;
    host_log!("unduhan selesai: {} ({} KB)", dest.display(), size / 1024);
    Ok(())
}

/// Unduh installer resmi: validasi URL bucket + cek ukuran minimum
/// (installer resmi ~190 MB; jauh di bawah itu = bukan installer utuh).
pub fn download_installer(
    url: &str,
    dest: &Path,
    on_progress: impl FnMut(f32),
) -> Result<(), String> {
    validate_installer_url(url)?;
    download_with_progress(url, dest, on_progress)?;
    let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if size < 50 * 1024 * 1024 {
        let _ = std::fs::remove_file(dest);
        return Err(format!(
            "File hasil unduhan cuma {} MB, jauh dari ukuran installer resmi \
             (~190 MB). File dihapus, tidak dijalankan.",
            size / (1024 * 1024)
        ));
    }
    Ok(())
}

/// Verifikasi Authenticode = Google LLC. Gagal = Err, pemanggil wajib
/// menghapus file dan tidak menjalankan apa pun.
pub fn verify_google_signature(installer: &Path) -> Result<(), String> {
    let path = installer.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{path}'; \
         Write-Output $s.Status; \
         if ($s.SignerCertificate) {{ Write-Output $s.SignerCertificate.Subject }}"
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
        .map_err(|e| format!("Gagal menjalankan PowerShell untuk verifikasi tanda tangan: {e}"))?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    host_log!(
        "hasil verifikasi Authenticode: {}",
        text.trim().replace('\n', " | ")
    );
    if signature_is_google(&text) {
        Ok(())
    } else {
        Err(
            "Verifikasi tanda tangan installer GAGAL: bukan installer resmi \
             Google LLC yang valid.\n\nFile dihapus dan tidak dijalankan. \
             Download manual dari halaman resmi bila perlu."
                .to_string(),
        )
    }
}

/// Jalankan installer NSIS silent per-user dan tunggu selesai.
pub fn run_silent_install(installer: &Path) -> Result<(), String> {
    host_log!("menjalankan installer silent: {} /S", installer.display());
    let mut child = crate::win::hidden_command(installer)
        .arg("/S")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Gagal menjalankan installer resmi: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(10 * 60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    host_log!("installer selesai: {status}");
                    return Ok(());
                }
                return Err(format!(
                    "Installer resmi selesai dengan status {status}.\n\n\
                     Coba install manual dari {DOWNLOAD_PAGE}, lalu tekan Coba lagi."
                ));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(
                        "Installer resmi tidak selesai dalam 10 menit dan dihentikan.\n\n\
                         Coba install manual dari halaman download resmi, lalu tekan Coba lagi."
                            .to_string(),
                    );
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => return Err(format!("Menunggu installer gagal: {e}")),
        }
    }
}

pub fn installer_path(data_dir: &Path) -> PathBuf {
    data_dir.join("downloads").join("Antigravity-x64.exe")
}

/// Seluruh alur provision: resolusi -> unduh (progres) -> verifikasi ->
/// install silent -> hapus installer. Status teks diteruskan ke splash.
pub fn provision_core(data_dir: &Path, mut on_status: impl FnMut(String)) -> Result<(), String> {
    on_status("Mencari installer resmi di antigravity.google…".to_string());
    let url = resolve_installer_url()?;
    let dest = installer_path(data_dir);
    on_status("Mengunduh core resmi dari Google… 0%".to_string());
    let mut last_pct = -1i32;
    download_installer(&url, &dest, |pct| {
        let whole = pct as i32;
        if whole != last_pct {
            last_pct = whole;
            on_status(format!("Mengunduh core resmi dari Google… {whole}%"));
        }
    })?;
    on_status("Memverifikasi tanda tangan Google LLC…".to_string());
    if let Err(e) = verify_google_signature(&dest) {
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }
    on_status("Menginstall core resmi (silent, per-user)…".to_string());
    let install_result = run_silent_install(&dest);
    let _ = std::fs::remove_file(&dest);
    install_result
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "https://storage.googleapis.com/antigravity-public/antigravity-hub/2.42.1-5902526466359296/windows-x64/Antigravity-x64.exe";

    #[test]
    fn validate_urls() {
        assert!(validate_installer_url(GOOD).is_ok());
        assert!(validate_installer_url(
            "https://evil.example.com/antigravity-public/antigravity-hub/2.42.1-123/windows-x64/Antigravity-x64.exe"
        )
        .is_err());
        assert!(validate_installer_url(&format!("{GOOD}?x=1")).is_err());
        assert!(validate_installer_url(
            "https://storage.googleapis.com/antigravity-public/antigravity-hub/2.42.1-123/windows-arm/Antigravity-arm64.exe"
        )
        .is_err());
        assert!(validate_installer_url(
            "https://storage.googleapis.com/antigravity-public/antigravity-hub/latest/windows-x64/Antigravity-x64.exe"
        )
        .is_err());
    }

    #[test]
    fn parse_page_and_feed() {
        let html = format!(r#"<a href="{GOOD}">Download x64</a>"#);
        assert_eq!(parse_download_page(&html).as_deref(), Some(GOOD));
        assert_eq!(parse_download_page("<html>kosong</html>"), None);
        let feed = r#"[{"version":"2.42.1","execution_id":"5902526466359296"}]"#;
        assert_eq!(parse_releases_feed(feed).as_deref(), Some(GOOD));
        let feed_obj = r#"{"versions":[{"version":"2.42.1","execution_id":"5902526466359296"}]}"#;
        assert_eq!(parse_releases_feed(feed_obj).as_deref(), Some(GOOD));
        assert_eq!(parse_releases_feed(r#"[{"version":"x"}]"#), None);
    }

    #[test]
    fn signature_classification() {
        assert!(signature_is_google(
            "Valid\nCN=Google LLC, O=Google LLC, L=Mountain View, S=California, C=US\n"
        ));
        assert!(!signature_is_google("NotSigned\n"));
        assert!(!signature_is_google("Valid\nCN=Evil, O=Evil Corp\n"));
        assert!(!signature_is_google(""));
    }

    #[test]
    fn curl_percent_parsing() {
        assert_eq!(
            parse_curl_percent("####                  12.3%"),
            Some(12.3)
        );
        assert_eq!(parse_curl_percent("100.0%"), Some(100.0));
        assert_eq!(parse_curl_percent("tidak ada persen"), None);
        assert_eq!(parse_curl_percent("999%"), None);
    }
}
