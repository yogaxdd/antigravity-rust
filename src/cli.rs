//! Perintah `antigravity` dari cmd/PowerShell (v0.2.1).
//!
//! Menu tray "Pasang perintah antigravity" / arg `--install-cli`
//! memasang shim `antigravity.cmd` + alias `agyhost.cmd` di
//! `%LOCALAPPDATA%\AgyHost\bin\` yang meneruskan semua arg ke exe
//! AgyHost saat ini (path absolut), lalu menambahkan folder bin itu
//! ke PATH user (HKCU\Environment, tanpa admin, idempotent,
//! broadcast WM_SETTINGCHANGE supaya terminal baru langsung kenal).
//!
//! Catatan penting: perintah `antigravity` ini membuka **AgyHost
//! kita** (host Rust), bukan Antigravity resmi Google. Bila PATH
//! sudah punya `antigravity` lain, itu dilaporkan, tapi shim kita
//! tetap dipasang (folder bin kita ditambahkan; urutan PATH user
//! menentukan mana yang menang di terminal baru).

use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::host_log;

/// Isi shim .cmd: teruskan semua arg apa adanya ke exe AgyHost.
pub fn shim_content(exe_path: &Path) -> String {
    format!("@echo off\r\n\"{}\" %*\r\n", exe_path.display())
}

/// Tambahkan folder bin ke string PATH bila belum ada (idempotent,
/// tidak peduli huruf besar/kecil dan slash penutup). Entri lama
/// dipertahankan apa adanya, termasuk %VAR% yang belum diekspansi.
pub fn path_with_bin(existing: &str, bin_dir: &Path) -> String {
    let bin = bin_dir.to_string_lossy().into_owned();
    let normalize = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_ascii_lowercase();
    let already = existing
        .split(';')
        .any(|entry| !entry.trim().is_empty() && normalize(entry) == normalize(&bin));
    if already {
        return existing.to_string();
    }
    let trimmed = existing.trim().trim_end_matches(';');
    if trimmed.is_empty() {
        bin
    } else {
        format!("{trimmed};{bin}")
    }
}

pub fn bin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("bin")
}

/// Cari `antigravity` lain yang sudah ada di PATH (di luar folder bin
/// kita). Hasilnya untuk laporan saja; pemasangan tetap jalan.
fn existing_antigravity_in_path(our_bin: &Path) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        if dir == our_bin {
            continue;
        }
        for name in ["antigravity.exe", "antigravity.cmd", "antigravity.bat"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Baca PATH user dari registry HKCU\Environment via reg.exe.
/// None = belum ada nilai Path (user baru).
fn read_user_path() -> Option<String> {
    let output = crate::win::hidden_command("reg.exe")
        .args(["query", r"HKCU\Environment", "/v", "Path"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Path") {
            let rest = rest.trim_start();
            for kind in ["REG_EXPAND_SZ", "REG_SZ"] {
                if let Some(value) = rest.strip_prefix(kind) {
                    return Some(value.trim().to_string());
                }
            }
        }
    }
    None
}

/// Tulis PATH user (REG_EXPAND_SZ supaya %VAR% lama tetap hidup) dan
/// broadcast WM_SETTINGCHANGE agar Explorer/terminal baru sadar.
fn write_user_path(value: &str) -> Result<(), String> {
    let output = crate::win::hidden_command("reg.exe")
        .args([
            "add",
            r"HKCU\Environment",
            "/v",
            "Path",
            "/t",
            "REG_EXPAND_SZ",
            "/d",
            value,
            "/f",
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Gagal menjalankan reg.exe: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Gagal menulis PATH user ke registry (reg.exe status {}).\n\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    crate::win::broadcast_setting_change();
    Ok(())
}

/// Pasang shim + PATH. Kembalikan ringkasan Bahasa Indonesia siap
/// tampil (message box / CLI).
pub fn install_cli(data_dir: &Path) -> Result<String, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Tidak bisa menentukan path exe AgyHost: {e}"))?;
    let bin = bin_dir(data_dir);
    std::fs::create_dir_all(&bin)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", bin.display()))?;
    let content = shim_content(&exe);
    for name in ["antigravity.cmd", "agyhost.cmd"] {
        std::fs::write(bin.join(name), &content)
            .map_err(|e| format!("Gagal menulis shim {name}: {e}"))?;
    }
    host_log!(
        "shim CLI dipasang: {}\\antigravity.cmd + agyhost.cmd -> {}",
        bin.display(),
        exe.display()
    );

    let existing = read_user_path().unwrap_or_default();
    let updated = path_with_bin(&existing, &bin);
    let path_changed = updated != existing;
    if path_changed {
        write_user_path(&updated)?;
        host_log!("folder bin ditambahkan ke PATH user: {}", bin.display());
    } else {
        host_log!("folder bin sudah ada di PATH user: {}", bin.display());
    }

    let mut summary = format!(
        "Perintah `antigravity` terpasang.\n\n\
         Shim: {}\\antigravity.cmd (alias: agyhost)\n\
         Mengarah ke: {}\n\
         PATH user: {}\n\n\
         Buka terminal BARU lalu ketik:\n\
         \x20 antigravity\n\
         \x20 antigravity --profile <slug>\n\
         \x20 antigravity --check-update\n\n\
         Catatan: perintah ini membuka AgyHost (host Rust kita), \
         bukan Antigravity resmi Google.",
        bin.display(),
        exe.display(),
        if path_changed {
            "folder bin ditambahkan"
        } else {
            "folder bin sudah ada"
        }
    );
    if let Some(other) = existing_antigravity_in_path(&bin) {
        host_log!(
            "PERINGATAN: PATH sudah punya antigravity lain: {}",
            other.display()
        );
        summary.push_str(&format!(
            "\n\nPeringatan: PATH kamu sudah punya antigravity lain di:\n{}\n\
             Shim kita tetap dipasang; mana yang menang di terminal baru \
             tergantung urutan PATH.",
            other.display()
        ));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shim_forwards_all_args() {
        let content = shim_content(Path::new(r"C:\Users\Yoga\AgyHost\AgyHost.exe"));
        assert_eq!(
            content,
            "@echo off\r\n\"C:\\Users\\Yoga\\AgyHost\\AgyHost.exe\" %*\r\n"
        );
    }

    #[test]
    fn path_add_is_idempotent() {
        let bin = Path::new(r"C:\Users\Yoga\AppData\Local\AgyHost\bin");
        // PATH kosong.
        assert_eq!(path_with_bin("", bin), bin.to_string_lossy());
        // PATH ada isi, entri %VAR% dipertahankan.
        let existing = r"%USERPROFILE%\bin;C:\Windows";
        let updated = path_with_bin(existing, bin);
        assert_eq!(updated, format!(r"{existing};{}", bin.display()));
        // Sekali lagi: tidak dobel.
        assert_eq!(path_with_bin(&updated, bin), updated);
        // Beda huruf besar/kecil + slash penutup tetap dianggap sama.
        let variant = r"c:\users\yoga\appdata\local\agyhost\bin\;C:\Windows";
        assert_eq!(path_with_bin(variant, bin), variant);
        // Titik koma penutup tidak menghasilkan entri kosong.
        assert_eq!(
            path_with_bin(r"C:\Windows;", bin),
            format!(r"C:\Windows;{}", bin.display())
        );
    }
}
