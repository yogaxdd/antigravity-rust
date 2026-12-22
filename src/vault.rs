//! Vault token per akun untuk switch account token-swap (v0.4.1).
//!
//! Satu folder data bersama untuk semua akun. Yang membedakan akun
//! hanya isi file token core (`jetski-standalone-oauth-token`):
//! sebelum switch, token aktif di-snapshot ke vault akun sekarang,
//! lalu token akun tujuan diinjeksi ke lokasi token core dan core
//! di-restart (persis cara Antigravity Tools/Manager bekerja).
//!
//! Vault di `%LOCALAPPDATA%\AgyHost\tokens\<slug>.bin`, terenkripsi
//! DPAPI user-scope (CryptProtectData) di Windows. Host menyalin
//! byte token apa adanya: tidak pernah parse, log, atau menampilkan
//! isinya. Jangan share folder tokens.

use std::path::{Path, PathBuf};

use crate::profile;

pub type CryptFn = fn(&[u8]) -> Result<Vec<u8>, String>;

pub fn tokens_root(data_dir: &Path) -> PathBuf {
    data_dir.join("tokens")
}

pub fn vault_path(data_dir: &Path, slug: &str) -> Option<PathBuf> {
    if slug != profile::DEFAULT_SLUG && profile::validate_slug(slug).is_err() {
        return None;
    }
    Some(tokens_root(data_dir).join(format!("{slug}.bin")))
}

pub fn backup_path(data_dir: &Path) -> PathBuf {
    tokens_root(data_dir).join(".backup.bin")
}

pub fn vault_exists(data_dir: &Path, slug: &str) -> bool {
    vault_path(data_dir, slug)
        .map(|p| {
            std::fs::metadata(&p)
                .map(|m| m.is_file() && m.len() > 0)
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// Kandidat lokasi token core di folder bersama (home asli).
pub fn active_token_candidates(real_home: &Path) -> Vec<PathBuf> {
    profile::token_file_candidates(Path::new(""), profile::DEFAULT_SLUG, Some(real_home))
}

pub fn active_token_exists(real_home: &Path) -> bool {
    !discover_token_candidates(real_home).is_empty()
}

/// Satu file kandidat token hasil scan agresif: path + ukuran.
/// Isi file TIDAK pernah dicatat; nama+ukuran saja buat devlog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenCandidate {
    pub path: PathBuf,
    pub size: u64,
}

fn tokenish_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.contains("jetski")
        || lower.contains("oauth")
        || lower.contains("token")
        || lower.contains("auth")
        || lower.contains("credential")
        || lower.contains("session"))
        && !lower.ends_with(".log")
        && !lower.contains("settings")
        && !lower.contains("keybindings")
}

fn scan_token_dir(dir: &Path, depth: usize, out: &mut Vec<TokenCandidate>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            let dir_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if matches!(
                dir_name.as_str(),
                "brain"
                    | "projects"
                    | "project"
                    | "conversations"
                    | "conversation"
                    | "workspace"
                    | "workspaces"
                    | "settings"
                    | "chats"
                    | "chat"
                    | "node_modules"
                    | "cache"
                    | "logs"
            ) {
                continue;
            }
            scan_token_dir(&path, depth - 1, out);
        } else if meta.is_file() && meta.len() > 0 && meta.len() <= 5_000_000 {
            let name = entry.file_name().to_string_lossy().into_owned();
            if tokenish_name(&name) && !is_protected_session_path(&path) {
                out.push(TokenCandidate {
                    path,
                    size: meta.len(),
                });
            }
        }
    }
}

/// Scan agresif kandidat file token core (v0.4.2): lokasi/format
/// token core tidak terdokumentasi dan snapshot lama bisa kosong
/// padahal UI signed_in. Cari nama jetski/oauth/token/auth di
/// ~/.gemini + AppData Antigravity (kedalaman terbatas), urut
/// mtime terbaru dulu. Kandidat lama yang dikenal selalu ikut.
pub fn discover_token_candidates(real_home: &Path) -> Vec<TokenCandidate> {
    let mut out: Vec<TokenCandidate> = Vec::new();
    for path in active_token_candidates(real_home) {
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.is_file() && meta.len() > 0 {
                out.push(TokenCandidate {
                    path,
                    size: meta.len(),
                });
            }
        }
    }
    for dir in [
        real_home.join(".gemini"),
        real_home
            .join("AppData")
            .join("Roaming")
            .join("Antigravity"),
        real_home.join("AppData").join("Local").join("Antigravity"),
    ] {
        scan_token_dir(&dir, 6, &mut out);
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out.sort_by_key(|c| {
        std::cmp::Reverse(
            std::fs::metadata(&c.path)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH),
        )
    });
    out
}

/// Snapshot kandidat token terbaik (mtime terbaru) ke vault,
/// mempertahankan email/refresh_token vault lama bila file token
/// baru tidak memuatnya. Mengembalikan (tersimpan, kandidat).
pub fn snapshot_best_token(
    real_home: &Path,
    vault_file: &Path,
    encrypt: CryptFn,
    decrypt: CryptFn,
) -> Result<(bool, Vec<TokenCandidate>), String> {
    let candidates = discover_token_candidates(real_home);
    let Some(best) = candidates.first() else {
        return Ok((false, candidates));
    };
    let old = load_account_vault(vault_file, decrypt).unwrap_or_default();
    if !snapshot_token_file(&best.path, vault_file, encrypt)? {
        return Ok((false, candidates));
    }
    let mut account = load_account_vault(vault_file, decrypt)?;
    let mut changed = false;
    if account.email.is_empty() && !old.email.is_empty() {
        account.email = old.email;
        changed = true;
    }
    if account.refresh_token.is_empty() && !old.refresh_token.is_empty() {
        account.refresh_token = old.refresh_token;
        changed = true;
    }
    if changed {
        save_account_vault(vault_file, &account, encrypt)?;
    }
    Ok((true, candidates))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Gagal membuat folder {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("Gagal menulis {}: {e}", tmp.display()))?;
    // Windows rename tidak menimpa file ada: hapus tujuan dulu.
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path).map_err(|e| format!("Gagal menyimpan {}: {e}", path.display()))
}

/// Snapshot file token (byte apa adanya) ke vault terenkripsi.
/// false = file token tidak ada/kosong, tidak ada yang disimpan.
pub fn snapshot_token_file(
    token_file: &Path,
    vault_file: &Path,
    encrypt: CryptFn,
) -> Result<bool, String> {
    let bytes = match std::fs::read(token_file) {
        Ok(bytes) if !bytes.is_empty() => bytes,
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("Gagal membaca file token core: {e}")),
    };
    // Ekstrak email/refresh_token bila file token core JSON;
    // byte utuh tetap disimpan sebagai fallback injeksi.
    let text = String::from_utf8_lossy(&bytes);
    let account = AccountVault {
        email: extract_json_string(&text, "email").unwrap_or_default(),
        refresh_token: extract_refresh_token(&bytes).unwrap_or_default(),
        core_token_b64: b64_encode(&bytes),
    };
    save_account_vault(vault_file, &account, encrypt)?;
    Ok(true)
}

/// Injeksi vault terdekripsi ke lokasi token core secara atomik.
pub fn inject_vault(vault_file: &Path, token_file: &Path, decrypt: CryptFn) -> Result<(), String> {
    let account = load_account_vault(vault_file, decrypt)?;
    write_atomic(token_file, &account.core_token_bytes()?)
}

/// Laporan penghapusan token aktif: nama file + hasil saja,
/// tanpa isi/path lengkap user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClearReport {
    pub removed: Vec<String>,
    pub already_missing: usize,
    pub remaining: Vec<String>,
}

/// Hapus SEMUA kandidat token aktif hasil discovery dan verifikasi
/// file benar-benar hilang. Pemanggil wajib snapshot/backup dulu.
pub fn clear_active_tokens_report(real_home: &Path) -> Result<ClearReport, String> {
    let mut paths = active_token_candidates(real_home);
    for cand in discover_token_candidates(real_home) {
        if !paths.contains(&cand.path) {
            paths.push(cand.path);
        }
    }
    let mut report = ClearReport::default();
    for path in &paths {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        match std::fs::remove_file(path) {
            Ok(()) => report.removed.push(name.clone()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                report.already_missing += 1;
            }
            Err(e) => {
                return Err(format!("Gagal menghapus token aktif {name}: {e}"));
            }
        }
        if path.exists() {
            report.remaining.push(name);
        }
    }
    for cand in discover_token_candidates(real_home) {
        let name = cand
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if !report.remaining.contains(&name) {
            report.remaining.push(name);
        }
    }
    if !report.remaining.is_empty() {
        return Err(format!(
            "Token aktif belum bersih; kandidat masih ada: {}",
            report.remaining.join(", ")
        ));
    }
    Ok(report)
}

/// Laporan pembersihan sesi dalam (v0.4.6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeepClearReport {
    pub removed: Vec<String>,
    pub backed_up: Vec<String>,
    pub purged_storage_keys: Vec<String>,
    pub credential_targets: Vec<String>,
}

fn sessionish_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.contains("jetski")
        || lower.contains("oauth")
        || lower.contains("token")
        || lower.contains("auth")
        || lower.contains("credential")
        || lower.contains("session")
        || lower.contains("account")
        || lower.contains("login"))
        && !lower.ends_with(".log")
}

/// Path yang DILARANG disentuh pembersihan sesi: chat/project/
/// workspace/settings/brain user. Guard eksplisit v0.4.6.
pub fn is_protected_session_path(path: &Path) -> bool {
    let parts: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    parts.iter().any(|part| {
        matches!(
            part.as_str(),
            "brain"
                | "projects"
                | "project"
                | "conversations"
                | "conversation"
                | "workspace"
                | "workspaces"
                | "settings"
                | "chats"
                | "chat"
        )
    }) || parts
        .last()
        .map(|n| n == "settings.json" || n == "config.json" || n == "keybindings.json")
        .unwrap_or(false)
}

fn scan_session_dir(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            let n = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if matches!(
                n.as_str(),
                "brain"
                    | "projects"
                    | "project"
                    | "conversations"
                    | "conversation"
                    | "workspace"
                    | "workspaces"
                    | "settings"
                    | "chats"
                    | "chat"
                    | "node_modules"
                    | "cache"
                    | "logs"
                    | "extensions"
            ) {
                continue;
            }
            scan_session_dir(&path, depth - 1, out);
        } else if meta.is_file() && meta.len() > 0 && meta.len() <= 50_000_000 {
            let name = entry.file_name().to_string_lossy().into_owned();
            if sessionish_name(&name) && !is_protected_session_path(&path) {
                out.push(path);
            }
        }
    }
}

/// File sesi core di luar kandidat token biasa: state DB/auth di
/// ~/.gemini/antigravity + config + AppData Antigravity. REA:
/// app_storage.json Electron di userData, data core di
/// ~/.gemini/<app_data_dir>; tidak ada keytar/safeStorage/Credential
/// Manager di host resmi, tapi target kredensial tetap dibersihkan
/// defensif di Windows.
pub fn session_files(real_home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in [
        real_home.join(".gemini"),
        real_home
            .join("AppData")
            .join("Roaming")
            .join("Antigravity"),
        real_home.join("AppData").join("Local").join("Antigravity"),
    ] {
        scan_session_dir(&dir, 5, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(windows)]
fn clear_credential_manager() -> Vec<String> {
    let mut removed = Vec::new();
    let Ok(output) = crate::win::hidden_command("cmdkey.exe")
        .arg("/list")
        .output()
    else {
        return removed;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let Some(target) = line.split(':').nth(1).map(|v| v.trim()) else {
            continue;
        };
        let lower = target.to_ascii_lowercase();
        if !(lower.contains("antigravity") || lower.contains("jetski") || lower.contains("gemini"))
        {
            continue;
        }
        if crate::win::hidden_command("cmdkey.exe")
            .arg(format!("/delete:{target}"))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            removed.push(target.to_string());
        }
    }
    removed
}
#[cfg(not(windows))]
fn clear_credential_manager() -> Vec<String> {
    Vec::new()
}

/// Pembersihan sesi dalam: token kandidat dihapus, file sesi/state
/// lain dipindah ke backup (bisa dipulihkan manual), kunci auth di
/// nativeStorage host + app_storage.json Electron dihapus, target
/// Credential Manager antigravity/jetski/gemini dihapus. Vault akun
/// lama di data_dir/tokens tidak disentuh.
pub fn deep_clear_session(real_home: &Path, data_dir: &Path) -> Result<DeepClearReport, String> {
    let mut report = DeepClearReport::default();
    let backup_dir = data_dir
        .join("session-backup")
        .join(profile::now_epoch().to_string());
    // Backup SEMUA file yang disentuh, termasuk token kandidat.
    for cand in discover_token_candidates(real_home) {
        if is_protected_session_path(&cand.path) {
            continue;
        }
        let _ = std::fs::create_dir_all(&backup_dir);
        let name = cand
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if std::fs::copy(&cand.path, backup_dir.join(format!("token-{name}"))).is_ok() {
            report.backed_up.push(name);
        }
    }
    let clear = clear_active_tokens_report(real_home)?;
    report.removed.extend(clear.removed);
    for path in session_files(real_home) {
        if is_protected_session_path(&path) {
            continue;
        }
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&backup_dir)
            .map_err(|e| format!("Gagal membuat backup sesi: {e}"))?;
        let dest = backup_dir.join(format!("{}-{}", report.backed_up.len(), name));
        if std::fs::rename(&path, &dest).is_ok()
            || std::fs::copy(&path, &dest)
                .map(|_| std::fs::remove_file(&path))
                .map(|r| r.is_ok())
                .unwrap_or(false)
        {
            report.backed_up.push(name);
        }
    }
    let mut storage_files = vec![real_home
        .join("AppData")
        .join("Roaming")
        .join("Antigravity")
        .join("app_storage.json")];
    if let Some(p) = crate::storage::storage_path(data_dir, profile::DEFAULT_SLUG) {
        storage_files.push(p);
    }
    if let Some(p) = crate::storage::sync_storage_path(data_dir, profile::DEFAULT_SLUG) {
        storage_files.push(p);
    }
    for file in storage_files {
        if let Ok(keys) = crate::storage::purge_auth_keys(&file) {
            report.purged_storage_keys.extend(keys);
        }
    }
    report.credential_targets = clear_credential_manager();
    Ok(report)
}

/// Laporan pemulihan Projects/conversation (v0.4.6): hanya menyalin
/// file yang BELUM ada di folder bersama, sumber tidak dihapus,
/// token/auth tidak disalin. Lokasi dicek dicatat pemanggil.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoverReport {
    pub checked: Vec<String>,
    pub copied_files: usize,
    pub skipped_existing: usize,
}

fn copy_missing_tree(src: &Path, dst: &Path, report: &mut RecoverReport, depth: usize) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let target = dst.join(&name);
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            copy_missing_tree(&path, &target, report, depth - 1);
        } else if meta.is_file() {
            let fname = name.to_string_lossy().into_owned();
            if sessionish_name(&fname) && !is_protected_session_path(&path) {
                continue;
            }
            if target.exists() {
                report.skipped_existing += 1;
                continue;
            }
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::copy(&path, &target).is_ok() {
                report.copied_files += 1;
            }
        }
    }
}

/// Merge data profil legacy (home terisolasi lama) ke folder bersama
/// resmi ~/.gemini/antigravity: salin hanya file yang belum ada,
/// sumber utuh. Ini jalur pemulihan bila Projects/conversation
/// terlihat hilang karena data kepisah per profil lama.
pub fn recover_legacy_data(real_home: &Path, data_dir: &Path, slugs: &[String]) -> RecoverReport {
    let mut report = RecoverReport::default();
    let shared = real_home.join(".gemini").join("antigravity");
    report.checked.push(shared.display().to_string());
    for slug in slugs {
        if slug == profile::DEFAULT_SLUG {
            continue;
        }
        let Some(home) = profile::profile_home(data_dir, slug) else {
            continue;
        };
        for sub in ["antigravity", "antigravity-ide"] {
            let src = home.join(".gemini").join(sub);
            if src.is_dir() {
                report.checked.push(src.display().to_string());
                copy_missing_tree(&src, &shared, &mut report, 8);
            }
        }
        // app_data_dir per profil lama di home bersama: antigravity-<slug>
        let src = real_home
            .join(".gemini")
            .join(format!("antigravity-{slug}"));
        if src.is_dir() {
            report.checked.push(src.display().to_string());
            copy_missing_tree(&src, &shared, &mut report, 8);
        }
    }
    report
}

pub fn clear_active_tokens(real_home: &Path) -> Result<(), String> {
    clear_active_tokens_report(real_home).map(|_| ())
}

/// Snapshot berkala hanya boleh untuk akun yang email signed-in
/// UI-nya sama dengan email terikat akun itu. Akun baru yang
/// menunggu login tidak pernah menerima snapshot token lama.
pub fn snapshot_allowed(awaiting_login: bool, bound_email: &str, signed_in_email: &str) -> bool {
    if awaiting_login || signed_in_email.is_empty() {
        return false;
    }
    !bound_email.is_empty() && bound_email.eq_ignore_ascii_case(signed_in_email)
}

pub fn delete_vault(data_dir: &Path, slug: &str) -> Result<(), String> {
    let Some(path) = vault_path(data_dir, slug) else {
        return Err(format!("Slug akun tidak aman: {slug}"));
    };
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Gagal menghapus vault akun {slug}: {e}")),
    }
    // Cegah token home terisolasi lama bangkit lagi bila slug yang
    // sama dibuat ulang. Hanya file tokennya, folder tidak disentuh.
    if let Some(home) = profile::profile_home(data_dir, slug) {
        let legacy = home.join(".gemini").join("jetski-standalone-oauth-token");
        match std::fs::remove_file(&legacy) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Vault terhapus, tapi token profil lama gagal dihapus: {e}"
                ))
            }
        }
    }
    Ok(())
}

/// Migrasi profil lama: token di home terisolasi profil tambahan
/// diimpor ke vault bila vault-nya belum ada. Folder profil lama
/// TIDAK dihapus. Mengembalikan slug yang termigrasi.
pub fn migrate_legacy_profiles(data_dir: &Path, slugs: &[String], encrypt: CryptFn) -> Vec<String> {
    migrate_legacy_profiles_except(data_dir, slugs, "", encrypt)
}

/// Migrasi legacy hanya sekali dan tidak pernah untuk akun target
/// yang sedang dibuka: akun baru/switch tanpa vault wajib layar
/// login, bukan menerima token home terisolasi lama diam-diam.
pub fn migrate_legacy_profiles_except(
    data_dir: &Path,
    slugs: &[String],
    except_slug: &str,
    encrypt: CryptFn,
) -> Vec<String> {
    let marker = tokens_root(data_dir).join(".legacy-migrated");
    if marker.exists() {
        return Vec::new();
    }
    let mut migrated = Vec::new();
    for slug in slugs {
        if slug == profile::DEFAULT_SLUG || slug == except_slug || vault_exists(data_dir, slug) {
            continue;
        }
        let Some(home) = profile::profile_home(data_dir, slug) else {
            continue;
        };
        let legacy = home.join(".gemini").join("jetski-standalone-oauth-token");
        let Some(vault) = vault_path(data_dir, slug) else {
            continue;
        };
        if snapshot_token_file(&legacy, &vault, encrypt).unwrap_or(false) {
            migrated.push(slug.clone());
        }
    }
    let _ = write_atomic(&marker, b"1");
    migrated
}

// --- DPAPI user-scope (Windows) / stub jujur (non-Windows) ---

#[cfg(windows)]
pub fn dpapi_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        );
        if ok == 0 {
            return Err("DPAPI CryptProtectData gagal.".into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        windows_sys::Win32::Foundation::LocalFree(output.pbData as _);
        Ok(bytes)
    }
}

#[cfg(windows)]
pub fn dpapi_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        );
        if ok == 0 {
            return Err("DPAPI CryptUnprotectData gagal (vault dibuat user Windows lain?).".into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        windows_sys::Win32::Foundation::LocalFree(output.pbData as _);
        Ok(bytes)
    }
}

#[cfg(not(windows))]
pub fn dpapi_encrypt(_plain: &[u8]) -> Result<Vec<u8>, String> {
    Err("Vault token hanya didukung di Windows (DPAPI).".into())
}

#[cfg(not(windows))]
pub fn dpapi_decrypt(_cipher: &[u8]) -> Result<Vec<u8>, String> {
    Err("Vault token hanya didukung di Windows (DPAPI).".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.iter().map(|b| b ^ 0xA5).collect())
    }
    fn stub_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
        Ok(cipher.iter().map(|b| b ^ 0xA5).collect())
    }

    fn temp_base(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "rustivity-vault-{tag}-{}-{}",
            std::process::id(),
            profile::now_epoch()
        ))
    }

    #[test]
    fn snapshot_inject_roundtrip_and_rollback() {
        let base = temp_base("roundtrip");
        let home = base.join("home");
        let data = base.join("data");
        let token = home.join(".gemini").join("jetski-standalone-oauth-token");
        std::fs::create_dir_all(token.parent().unwrap()).unwrap();
        std::fs::write(&token, b"token-akun-1").unwrap();

        // Snapshot akun 1, ganti token aktif akun 2, injeksi balik.
        let vault1 = vault_path(&data, "default").unwrap();
        assert!(snapshot_token_file(&token, &vault1, stub_encrypt).unwrap());
        assert!(vault_exists(&data, "default"));
        // Isi vault terenkripsi, bukan plaintext.
        assert_ne!(std::fs::read(&vault1).unwrap(), b"token-akun-1");
        std::fs::write(&token, b"token-akun-2").unwrap();
        let backup = backup_path(&data);
        assert!(snapshot_token_file(&token, &backup, stub_encrypt).unwrap());
        inject_vault(&vault1, &token, stub_decrypt).unwrap();
        assert_eq!(std::fs::read(&token).unwrap(), b"token-akun-1");
        // Rollback dari backup.
        inject_vault(&backup, &token, stub_decrypt).unwrap();
        assert_eq!(std::fs::read(&token).unwrap(), b"token-akun-2");
        // Token tidak ada: snapshot false, bukan error.
        clear_active_tokens(&home).unwrap();
        assert!(!active_token_exists(&home));
        assert!(!snapshot_token_file(&token, &vault1, stub_encrypt).unwrap());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn migrate_legacy_profile_token() {
        let base = temp_base("migrate");
        let data = base.join("data");
        let legacy_home = profile::profile_home(&data, "akun-2").unwrap();
        let legacy = legacy_home
            .join(".gemini")
            .join("jetski-standalone-oauth-token");
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(&legacy, b"token-lama").unwrap();
        let migrated = migrate_legacy_profiles(&data, &["akun-2".to_string()], stub_encrypt);
        assert_eq!(migrated, vec!["akun-2".to_string()]);
        assert!(vault_exists(&data, "akun-2"));
        // Folder lama tidak dihapus, migrasi kedua no-op.
        assert!(legacy.exists());
        assert!(migrate_legacy_profiles(&data, &["akun-2".to_string()], stub_encrypt).is_empty());
        // Hapus akun = hapus vault + token legacy agar tidak bangkit.
        delete_vault(&data, "akun-2").unwrap();
        assert!(!vault_exists(&data, "akun-2"));
        assert!(!legacy.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn import_9router_antigravity_dummy() {
        let raw = r#"[{"provider":"antigravity","accessToken":"dummy-access","refreshToken":"dummy-refresh-9router","expiresAt":123,"scope":"openid email","projectId":"aicode-consumers","email":"sembilan@example.com","name":"Sembilan","priority":1,"isActive":true}]"#;
        let accounts = parse_import_json(raw);
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].email, "sembilan@example.com");
        assert_eq!(accounts[0].refresh_token, "dummy-refresh-9router");
    }

    #[test]
    fn import_json_email_refresh_dummy() {
        // Token dummy palsu, bukan token asli siapa pun.
        let raw = r#"[
          {"email":"satu@example.com","refresh_token":"1//dummy-satu"},
          {"email":"dua@example.com","token":{"refresh_token":"1//dummy-dua"}},
          {"email":"satu@example.com","refresh_token":"1//dummy-satu"}
        ]"#;
        let accounts = parse_import_json(raw);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].email, "satu@example.com");
        assert_eq!(accounts[1].email, "dua@example.com");
        // Vault JSON roundtrip + injeksi refresh-only.
        let base = temp_base("import");
        let vault = base.join("akun.bin");
        save_account_vault(&vault, &accounts[0], stub_encrypt).unwrap();
        let loaded = load_account_vault(&vault, stub_decrypt).unwrap();
        assert_eq!(loaded, accounts[0]);
        let token = base.join("token");
        inject_vault(&vault, &token, stub_decrypt).unwrap();
        let written = std::fs::read_to_string(&token).unwrap();
        assert!(written.contains("access_token") && written.contains("expiry"));
        assert!(written.contains("refresh_token"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn discover_and_snapshot_aggressive_candidates() {
        let base = temp_base("discover");
        let home = base.join("home");
        let nested = home
            .join(".gemini")
            .join("antigravity")
            .join("oauth-token.json");
        std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::fs::write(&nested, br#"{"email":"x@example.com"}"#).unwrap();
        std::fs::write(nested.parent().unwrap().join("settings.json"), b"{}").unwrap();
        let cands = discover_token_candidates(&home);
        assert!(
            cands.iter().any(|c| c.path == nested && c.size > 0),
            "{cands:?}"
        );
        assert!(!cands.iter().any(|c| c.path.ends_with("settings.json")));
        assert!(active_token_exists(&home));
        let vault = base.join("data").join("akun.bin");
        let (saved, found) =
            snapshot_best_token(&home, &vault, stub_encrypt, stub_decrypt).unwrap();
        assert!(saved && !found.is_empty());
        assert_eq!(
            load_account_vault(&vault, stub_decrypt).unwrap().email,
            "x@example.com"
        );
        clear_active_tokens(&home).unwrap();
        assert!(!active_token_exists(&home));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clear_report_verified_and_new_account_no_inject() {
        let base = temp_base("clear-new");
        let home = base.join("home");
        let data = base.join("data");
        let token = home.join(".gemini").join("jetski-standalone-oauth-token");
        let nested = home
            .join(".gemini")
            .join("antigravity")
            .join("oauth-session.json");
        std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::fs::write(&token, b"token-lama").unwrap();
        std::fs::write(&nested, b"session-lama").unwrap();
        let old_vault = vault_path(&data, "default").unwrap();
        assert!(snapshot_token_file(&token, &old_vault, stub_encrypt).unwrap());
        let report = clear_active_tokens_report(&home).unwrap();
        assert!(report.removed.iter().any(|n| n.contains("jetski")));
        assert!(report.remaining.is_empty());
        assert!(!token.exists() && !nested.exists());
        assert!(!active_token_exists(&home));
        // Akun baru tanpa vault: tidak ada injeksi/snapshot lama.
        assert!(!vault_exists(&data, "2"));
        assert!(!snapshot_allowed(true, "", "lama@example.com"));
        assert!(!snapshot_allowed(
            false,
            "baru@example.com",
            "lama@example.com"
        ));
        assert!(snapshot_allowed(
            false,
            "baru@example.com",
            "BARU@example.com"
        ));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn legacy_migration_once_and_never_target() {
        let base = temp_base("legacy-once");
        let data = base.join("data");
        for slug in ["2", "akun-lama"] {
            let legacy = profile::profile_home(&data, slug)
                .unwrap()
                .join(".gemini")
                .join("jetski-standalone-oauth-token");
            std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
            std::fs::write(&legacy, b"token-legacy").unwrap();
        }
        let migrated = migrate_legacy_profiles_except(
            &data,
            &["2".to_string(), "akun-lama".to_string()],
            "2",
            stub_encrypt,
        );
        assert_eq!(migrated, vec!["akun-lama".to_string()]);
        assert!(!vault_exists(&data, "2"));
        assert!(
            migrate_legacy_profiles_except(&data, &["2".to_string()], "", stub_encrypt).is_empty()
        );
        assert!(!vault_exists(&data, "2"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn export_tools_plaintext_and_extract_refresh_dummy() {
        let accounts = vec![
            AccountVault {
                email: "satu@example.com".into(),
                refresh_token: "1//dummy".into(),
                core_token_b64: String::new(),
            },
            AccountVault {
                email: "dua@example.com".into(),
                refresh_token: String::new(),
                core_token_b64: b64_encode(b"core-byte"),
            },
        ];
        let json = export_tools_json(&accounts);
        assert!(json.contains("satu@example.com"));
        assert!(!json.contains("dua@example.com"));
        assert!(!json.contains("dpapi_b64"));
        assert_eq!(
            extract_refresh_token(br#"{"token":{"refreshToken":"1//dummy-nested-123456"}}"#)
                .as_deref(),
            Some("1//dummy-nested-123456")
        );
        assert_eq!(
            extract_refresh_token(b"prefix 1//dummy-pattern-1234567890 suffix").as_deref(),
            Some("1//dummy-pattern-1234567890")
        );
        let legacy =
            parse_import_dpapi_json(r#"[{"email":"lama@example.com","dpapi_b64":"AQID"}]"#);
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].1, vec![1, 2, 3]);
    }

    #[test]
    fn deep_clear_moves_session_and_keeps_vault() {
        let base = temp_base("deep-clear");
        let home = base.join("home");
        let data = base.join("data");
        let token = home.join(".gemini").join("jetski-standalone-oauth-token");
        let state = home
            .join(".gemini")
            .join("antigravity")
            .join("auth-state.db");
        std::fs::create_dir_all(state.parent().unwrap()).unwrap();
        std::fs::write(&token, b"token").unwrap();
        std::fs::write(&state, b"state").unwrap();
        let vault = vault_path(&data, "default").unwrap();
        assert!(snapshot_token_file(&token, &vault, stub_encrypt).unwrap());
        let app_storage = home
            .join("AppData")
            .join("Roaming")
            .join("Antigravity")
            .join("app_storage.json");
        std::fs::create_dir_all(app_storage.parent().unwrap()).unwrap();
        std::fs::write(&app_storage, r#"{"auth.user":"x","projects":"keep"}"#).unwrap();
        let report = deep_clear_session(&home, &data).unwrap();
        assert!(!token.exists() && !state.exists());
        assert!(vault_exists(&data, "default"));
        assert!(report.backed_up.iter().any(|n| n.contains("auth-state")));
        assert!(report
            .purged_storage_keys
            .iter()
            .any(|k| k.contains("auth")));
        assert!(std::fs::read_to_string(&app_storage)
            .unwrap()
            .contains("projects"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn deep_clear_never_touches_chat_project_workspace() {
        let base = temp_base("guard");
        let home = base.join("home");
        let data = base.join("data");
        for rel in [
            ".gemini/antigravity/brain/auth-chat.md",
            ".gemini/antigravity/projects/auth-project.json",
            ".gemini/antigravity/conversations/session-chat.json",
            ".gemini/antigravity/workspace/auth-workspace.json",
            ".gemini/config/config.json",
        ] {
            let path = home.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"keep").unwrap();
            assert!(is_protected_session_path(&path), "{rel}");
        }
        let token = home.join(".gemini").join("jetski-standalone-oauth-token");
        std::fs::write(&token, b"token").unwrap();
        deep_clear_session(&home, &data).unwrap();
        assert!(!token.exists());
        for rel in [
            ".gemini/antigravity/brain/auth-chat.md",
            ".gemini/antigravity/projects/auth-project.json",
            ".gemini/antigravity/conversations/session-chat.json",
            ".gemini/antigravity/workspace/auth-workspace.json",
            ".gemini/config/config.json",
        ] {
            assert_eq!(std::fs::read(home.join(rel)).unwrap(), b"keep", "{rel}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn recover_legacy_copies_missing_never_deletes_source() {
        let base = temp_base("recover");
        let home = base.join("home");
        let data = base.join("data");
        let legacy = profile::profile_home(&data, "akun-2")
            .unwrap()
            .join(".gemini")
            .join("antigravity")
            .join("brain")
            .join("chat-1.md");
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(&legacy, b"chat lama").unwrap();
        let shared_chat = home
            .join(".gemini")
            .join("antigravity")
            .join("brain")
            .join("chat-2.md");
        std::fs::create_dir_all(shared_chat.parent().unwrap()).unwrap();
        std::fs::write(&shared_chat, b"chat bersama").unwrap();
        let report = recover_legacy_data(&home, &data, &["akun-2".to_string()]);
        assert_eq!(report.copied_files, 1);
        assert!(legacy.exists());
        assert_eq!(
            std::fs::read(home.join(".gemini/antigravity/brain/chat-1.md")).unwrap(),
            b"chat lama"
        );
        assert_eq!(std::fs::read(&shared_chat).unwrap(), b"chat bersama");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn vault_path_rejects_traversal() {
        let data = Path::new("data");
        assert!(vault_path(data, "../evil").is_none());
        assert!(vault_path(data, "default").is_some());
        assert!(vault_path(data, "akun-2").is_some());
    }
}

/// Isi vault satu akun (terenkripsi DPAPI di disk).
/// Format Antigravity Tools: email + refresh_token. `core_token`
/// adalah byte file token core utuh (base64) sebagai fallback
/// injeksi, karena format file token core tidak terdokumentasi;
/// bila core_token kosong, switch menulis JSON
/// {email, refresh_token} ke lokasi token core (best-effort).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountVault {
    pub email: String,
    pub refresh_token: String,
    pub core_token_b64: String,
}

fn json_escape(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Ambil field string JSON pertama dengan nama `field` (parser
/// kecil toleran, cukup untuk format yang kita tulis / import).
pub fn extract_json_string(raw: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let mut from = 0;
    while let Some(rel) = raw[from..].find(&needle) {
        let start = from + rel + needle.len();
        let rest = raw[start..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = rest.chars();
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => return Some(out),
                        '\\' => match chars.next()? {
                            '"' => out.push('"'),
                            '\\' => out.push('\\'),
                            '/' => out.push('/'),
                            'n' => out.push('\n'),
                            'r' => out.push('\r'),
                            't' => out.push('\t'),
                            'u' => {
                                let hex: String = chars.by_ref().take(4).collect();
                                let code = u32::from_str_radix(&hex, 16).ok()?;
                                out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                            }
                            _ => return None,
                        },
                        c => out.push(c),
                    }
                }
                return None;
            }
        }
        from = start;
    }
    None
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(B64[(b[0] >> 2) as usize] as char);
        out.push(B64[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn b64_decode(raw: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::new();
    for ch in raw.bytes() {
        if ch == b'=' {
            break;
        }
        vals.push(B64.iter().position(|&c| c == ch)? as u32);
    }
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let n = (chunk[0] << 18)
            | (chunk[1] << 12)
            | (chunk.get(2).copied().unwrap_or(0) << 6)
            | chunk.get(3).copied().unwrap_or(0);
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

impl AccountVault {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"rustivity_vault\":1,\"email\":\"{}\",\"refresh_token\":\"{}\",\"core_token_b64\":\"{}\"}}",
            json_escape(&self.email),
            json_escape(&self.refresh_token),
            json_escape(&self.core_token_b64)
        )
    }

    /// Parse isi vault terdekripsi. Vault lama (byte token core
    /// mentah, pra format email) dikenali sebagai core_token saja.
    pub fn from_plain(plain: &[u8]) -> AccountVault {
        if let Ok(text) = std::str::from_utf8(plain) {
            if text.contains("\"rustivity_vault\"") {
                return AccountVault {
                    email: extract_json_string(text, "email").unwrap_or_default(),
                    refresh_token: extract_json_string(text, "refresh_token").unwrap_or_default(),
                    core_token_b64: extract_json_string(text, "core_token_b64").unwrap_or_default(),
                };
            }
        }
        AccountVault {
            email: String::new(),
            refresh_token: String::new(),
            core_token_b64: b64_encode(plain),
        }
    }

    /// Byte yang ditulis ke lokasi token core saat switch.
    pub fn core_token_bytes(&self) -> Result<Vec<u8>, String> {
        if !self.core_token_b64.is_empty() {
            return b64_decode(&self.core_token_b64)
                .filter(|b| !b.is_empty())
                .ok_or_else(|| "core_token di vault rusak.".to_string());
        }
        if self.refresh_token.is_empty() {
            return Err("Vault tidak punya refresh_token maupun token core.".into());
        }
        // Format oauth2.Token Go yang ditulis core ke
        // jetski-standalone-oauth-token: access_token kosong +
        // expiry lampau memaksa core refresh dari refresh_token.
        Ok(format!(
            "{{\"access_token\":\"\",\"token_type\":\"Bearer\",\"refresh_token\":\"{}\",\"expiry\":\"2000-01-01T00:00:00Z\"}}",
            json_escape(&self.refresh_token)
        )
        .into_bytes())
    }
}

pub fn save_account_vault(
    vault_file: &Path,
    account: &AccountVault,
    encrypt: CryptFn,
) -> Result<(), String> {
    let encrypted = encrypt(account.to_json().as_bytes())?;
    write_atomic(vault_file, &encrypted)
}

pub fn load_account_vault(vault_file: &Path, decrypt: CryptFn) -> Result<AccountVault, String> {
    let encrypted =
        std::fs::read(vault_file).map_err(|e| format!("Vault token tidak bisa dibaca: {e}"))?;
    if encrypted.is_empty() {
        return Err("Vault token kosong.".into());
    }
    Ok(AccountVault::from_plain(&decrypt(&encrypted)?))
}

/// Parse file import format Antigravity Tools: array JSON berisi
/// objek {email, refresh_token} (juga menerima objek tunggal /
/// token.refresh_token). Nilai token tidak pernah dicatat pemanggil.
pub fn parse_import_json(raw: &str) -> Vec<AccountVault> {
    // Format Tools {email, refresh_token} dan 9router provider
    // antigravity {accessToken, refreshToken, expiresAt, scope,
    // projectId, email/name, priority, isActive}. Hanya email +
    // refresh token yang diambil; accessToken tidak disimpan.
    let mut accounts = Vec::new();
    let mut from = 0;
    loop {
        let next = ["\"refresh_token\"", "\"refreshToken\""]
            .iter()
            .filter_map(|k| raw[from..].find(k).map(|rel| (from + rel, *k)))
            .min_by_key(|(at, _)| *at);
        let Some((at, key)) = next else { break };
        let key_name = key.trim_matches('"');
        // Email terdekat di objek yang sama: sebelum atau sesudah.
        let window_start = at.saturating_sub(3000);
        let window_end = (at + 3000).min(raw.len());
        let window = &raw[window_start..window_end];
        let email = {
            let rel_at = at - window_start;
            let mut best: Option<(usize, String)> = None;
            let mut scan = 0;
            while let Some(rel) = window[scan..].find("\"email\"") {
                let pos = scan + rel;
                if let Some(v) = extract_json_string(&window[pos..], "email") {
                    let dist = pos.abs_diff(rel_at);
                    if best.as_ref().map(|(d, _)| dist < *d).unwrap_or(true) {
                        best = Some((dist, v));
                    }
                }
                scan = pos + 7;
            }
            best.map(|(_, v)| v).unwrap_or_default()
        };
        let Some(refresh_token) = extract_json_string(&raw[at..], key_name) else {
            break;
        };
        from = at + key.len();
        if refresh_token.is_empty()
            || accounts
                .iter()
                .any(|a: &AccountVault| a.refresh_token == refresh_token)
        {
            continue;
        }
        accounts.push(AccountVault {
            email,
            refresh_token,
            core_token_b64: String::new(),
        });
    }
    accounts
}

/// Ekstrak refresh_token dari byte file token core lokal:
/// kunci JSON refresh_token/refreshToken (termasuk bersarang),
/// atau pola token Google 1//... di teks. Nilai tidak di-log.
pub fn extract_refresh_token(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    for key in ["refresh_token", "refreshToken"] {
        if let Some(v) = extract_json_string(&text, key) {
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    // Pola refresh token Google: 1// diikuti karakter token.
    let mut from = 0;
    while let Some(rel) = text[from..].find("1//") {
        let at = from + rel;
        let tail: String = text[at..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || "-_/.".contains(*c))
            .collect();
        if tail.len() >= 20 {
            return Some(tail.trim_end_matches('.').to_string());
        }
        from = at + 3;
    }
    None
}

/// Import lama format {email, dpapi_b64}: kembalikan (email, blob
/// DPAPI terdekode). Hanya import yang didukung; export tidak
/// pernah menghasilkan dpapi_b64 lagi.
pub fn parse_import_dpapi_json(raw: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = raw[from..].find("\"dpapi_b64\"") {
        let at = from + rel;
        let before = &raw[..at];
        let email = before
            .rfind("\"email\"")
            .and_then(|pos| extract_json_string(&before[pos..], "email"))
            .unwrap_or_default();
        let Some(b64) = extract_json_string(&raw[at..], "dpapi_b64") else {
            break;
        };
        from = at + 11;
        if let Some(blob) = b64_decode(&b64).filter(|b| !b.is_empty()) {
            out.push((email, blob));
        }
    }
    out
}

/// Export format Antigravity Tools: array {email, refresh_token}.
/// Hanya akun yang refresh_token-nya terparse; sisanya dilaporkan
/// pemanggil sebagai tidak bisa export plaintext.
pub fn export_tools_json(accounts: &[AccountVault]) -> String {
    let rows: Vec<String> = accounts
        .iter()
        .filter(|a| !a.refresh_token.is_empty())
        .map(|a| {
            format!(
                "{{\"email\":\"{}\",\"refresh_token\":\"{}\"}}",
                json_escape(&a.email),
                json_escape(&a.refresh_token)
            )
        })
        .collect();
    format!("[{}]", rows.join(","))
}
