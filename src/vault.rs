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

/// Lokasi token aktif: kandidat ada+tidak kosong dengan mtime
/// terbaru; bila tidak ada, kandidat utama `~/.gemini/<token>`
/// (tempat core menulis token sesudah login).
pub fn active_token_path(real_home: &Path) -> PathBuf {
    let candidates = active_token_candidates(real_home);
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for path in &candidates {
        if let Ok(meta) = std::fs::metadata(path) {
            if meta.is_file() && meta.len() > 0 {
                let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                if best.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
                    best = Some((modified, path.clone()));
                }
            }
        }
    }
    best.map(|(_, p)| p).unwrap_or_else(|| {
        candidates.into_iter().next().unwrap_or_else(|| {
            real_home
                .join(".gemini")
                .join("jetski-standalone-oauth-token")
        })
    })
}

pub fn active_token_exists(real_home: &Path) -> bool {
    active_token_candidates(real_home).iter().any(|p| {
        std::fs::metadata(p)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    })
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
    let encrypted = encrypt(&bytes)?;
    write_atomic(vault_file, &encrypted)?;
    Ok(true)
}

/// Injeksi vault terdekripsi ke lokasi token core secara atomik.
pub fn inject_vault(vault_file: &Path, token_file: &Path, decrypt: CryptFn) -> Result<(), String> {
    let encrypted =
        std::fs::read(vault_file).map_err(|e| format!("Vault token tidak bisa dibaca: {e}"))?;
    if encrypted.is_empty() {
        return Err("Vault token kosong.".into());
    }
    let bytes = decrypt(&encrypted)?;
    if bytes.is_empty() {
        return Err("Token hasil dekripsi kosong.".into());
    }
    write_atomic(token_file, &bytes)
}

/// Hapus semua kandidat token aktif (buat layar login akun baru).
/// Pemanggil wajib snapshot/backup dulu.
pub fn clear_active_tokens(real_home: &Path) -> Result<(), String> {
    for path in active_token_candidates(real_home) {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Gagal menghapus token aktif {}: {e}",
                    path.display()
                ))
            }
        }
    }
    Ok(())
}

pub fn delete_vault(data_dir: &Path, slug: &str) -> Result<(), String> {
    let Some(path) = vault_path(data_dir, slug) else {
        return Err(format!("Slug akun tidak aman: {slug}"));
    };
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Gagal menghapus vault akun {slug}: {e}")),
    }
}

/// Migrasi profil lama: token di home terisolasi profil tambahan
/// diimpor ke vault bila vault-nya belum ada. Folder profil lama
/// TIDAK dihapus. Mengembalikan slug yang termigrasi.
pub fn migrate_legacy_profiles(data_dir: &Path, slugs: &[String], encrypt: CryptFn) -> Vec<String> {
    let mut migrated = Vec::new();
    for slug in slugs {
        if slug == profile::DEFAULT_SLUG || vault_exists(data_dir, slug) {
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
        // Hapus akun = hapus vault saja.
        delete_vault(&data, "akun-2").unwrap();
        assert!(!vault_exists(&data, "akun-2"));
        assert!(legacy.exists());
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
