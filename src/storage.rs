//! Storage persisten host per profil (v0.3.0).
//!
//! Akar bug onboarding "One last thing…" muncul tiap buka: shim
//! `nativeStorage` lama berbasis `localStorage` WebView2, sedangkan
//! origin UI `http://127.0.0.1:<port acak>` berubah tiap spawn core,
//! jadi localStorage origin lama tidak terbaca dan flag onboarding
//! selesai hilang tiap buka.
//!
//! Sekarang items disimpan host di
//! `%LOCALAPPDATA%\AgyHost\storage\<slug>.json` (profil default slug
//! `default`; folder data resmi Antigravity tidak disentuh). Host
//! membaca snapshot saat spawn profil dan menyuntikkannya ke shim;
//! `updateItems` di shim mengirim changes via ipc, host merge ke
//! file secara atomik (tmp+rename), null = hapus. Isi item tidak
//! pernah dicatat ke log (kunci saja).
//!
//! Tanpa serde: parser/serializer JSON kecil di sini mempertahankan
//! nilai apa adanya (angka disimpan sebagai teks mentahnya).

use std::path::{Path, PathBuf};

/// Batas ukuran file storage per profil (wajar untuk settings UI).
pub const MAX_STORAGE_BYTES: usize = 4 * 1024 * 1024;
/// Batas satu kiriman update dari shim.
pub const MAX_UPDATE_BYTES: usize = 1024 * 1024;
/// Snapshot di atas ukuran ini tidak dimasukkan fragment URL runtime
/// (URL kepanjangan); host menyuntikkannya via evaluate_script dan
/// getItems shim menunggu snapshot itu.
pub const MAX_FRAGMENT_SNAPSHOT_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// Angka disimpan mentah persis teks asalnya.
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn as_object(&self) -> Option<&Vec<(String, Json)>> {
        match self {
            Json::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn to_string_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Number(raw) => out.push_str(raw),
            Json::String(value) => write_json_string(out, value),
            Json::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Json::Object(entries) => {
                out.push('{');
                for (i, (key, value)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(out, key);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_json_string(out: &mut String, raw: &str) {
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Parser JSON rekursif dengan batas kedalaman; menolak trailing data.
pub fn parse_json(raw: &str) -> Result<Json, String> {
    let bytes = raw.as_bytes();
    let mut pos = 0usize;
    let value = parse_value(bytes, &mut pos, 0)?;
    skip_ws(bytes, &mut pos);
    if pos != bytes.len() {
        return Err(format!("data ekstra sesudah JSON di byte {pos}"));
    }
    Ok(value)
}

fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() && matches!(bytes[*pos], b' ' | b'\t' | b'\n' | b'\r') {
        *pos += 1;
    }
}

fn parse_value(bytes: &[u8], pos: &mut usize, depth: usize) -> Result<Json, String> {
    if depth > 64 {
        return Err("JSON terlalu dalam".into());
    }
    skip_ws(bytes, pos);
    let Some(&byte) = bytes.get(*pos) else {
        return Err("JSON terpotong".into());
    };
    match byte {
        b'{' => {
            *pos += 1;
            let mut entries: Vec<(String, Json)> = Vec::new();
            skip_ws(bytes, pos);
            if bytes.get(*pos) == Some(&b'}') {
                *pos += 1;
                return Ok(Json::Object(entries));
            }
            loop {
                skip_ws(bytes, pos);
                let key = match parse_value(bytes, pos, depth + 1)? {
                    Json::String(key) => key,
                    _ => return Err("kunci object JSON harus string".into()),
                };
                skip_ws(bytes, pos);
                if bytes.get(*pos) != Some(&b':') {
                    return Err("object JSON tanpa ':'".into());
                }
                *pos += 1;
                let value = parse_value(bytes, pos, depth + 1)?;
                // Kunci duplikat: yang terakhir menang (perilaku JSON.parse).
                if let Some(slot) = entries.iter_mut().find(|(k, _)| *k == key) {
                    slot.1 = value;
                } else {
                    entries.push((key, value));
                }
                skip_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b'}') => {
                        *pos += 1;
                        return Ok(Json::Object(entries));
                    }
                    _ => return Err("object JSON tidak tertutup".into()),
                }
            }
        }
        b'[' => {
            *pos += 1;
            let mut items = Vec::new();
            skip_ws(bytes, pos);
            if bytes.get(*pos) == Some(&b']') {
                *pos += 1;
                return Ok(Json::Array(items));
            }
            loop {
                items.push(parse_value(bytes, pos, depth + 1)?);
                skip_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b']') => {
                        *pos += 1;
                        return Ok(Json::Array(items));
                    }
                    _ => return Err("array JSON tidak tertutup".into()),
                }
            }
        }
        b'"' => Ok(Json::String(parse_string(bytes, pos)?)),
        b't' => parse_literal(bytes, pos, "true", Json::Bool(true)),
        b'f' => parse_literal(bytes, pos, "false", Json::Bool(false)),
        b'n' => parse_literal(bytes, pos, "null", Json::Null),
        b'-' | b'0'..=b'9' => parse_number(bytes, pos),
        _ => Err(format!("karakter JSON tidak dikenal di byte {pos}")),
    }
}

fn parse_literal(
    bytes: &[u8],
    pos: &mut usize,
    literal: &str,
    value: Json,
) -> Result<Json, String> {
    if bytes[*pos..].starts_with(literal.as_bytes()) {
        *pos += literal.len();
        Ok(value)
    } else {
        Err(format!("literal JSON tidak valid di byte {pos}"))
    }
}

fn parse_number(bytes: &[u8], pos: &mut usize) -> Result<Json, String> {
    let start = *pos;
    if bytes.get(*pos) == Some(&b'-') {
        *pos += 1;
    }
    match bytes.get(*pos) {
        Some(b'0') => *pos += 1,
        Some(b'1'..=b'9') => {
            while matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
                *pos += 1;
            }
        }
        _ => return Err("angka JSON tidak valid".into()),
    }
    if bytes.get(*pos) == Some(&b'.') {
        *pos += 1;
        if !matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
            return Err("angka JSON tidak valid sesudah '.'".into());
        }
        while matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
            *pos += 1;
        }
    }
    if matches!(bytes.get(*pos), Some(b'e' | b'E')) {
        *pos += 1;
        if matches!(bytes.get(*pos), Some(b'+' | b'-')) {
            *pos += 1;
        }
        if !matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
            return Err("eksponen JSON tidak valid".into());
        }
        while matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
            *pos += 1;
        }
    }
    Ok(Json::Number(
        String::from_utf8_lossy(&bytes[start..*pos]).into_owned(),
    ))
}

fn parse_string(bytes: &[u8], pos: &mut usize) -> Result<String, String> {
    // bytes[*pos] == '"'
    *pos += 1;
    let mut out = String::new();
    loop {
        let Some(&byte) = bytes.get(*pos) else {
            return Err("string JSON tidak tertutup".into());
        };
        match byte {
            b'"' => {
                *pos += 1;
                return Ok(out);
            }
            b'\\' => {
                *pos += 1;
                let Some(&esc) = bytes.get(*pos) else {
                    return Err("escape JSON terpotong".into());
                };
                *pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{08}'),
                    b'f' => out.push('\u{0c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let unit = parse_hex4(bytes, pos)?;
                        if (0xD800..0xDC00).contains(&unit) {
                            // Surrogate pair: \uD83D\uDE00
                            if bytes.get(*pos) == Some(&b'\\') && bytes.get(*pos + 1) == Some(&b'u')
                            {
                                *pos += 2;
                                let low = parse_hex4(bytes, pos)?;
                                let combined =
                                    0x10000 + ((unit - 0xD800) << 10) + (low.wrapping_sub(0xDC00));
                                out.push(char::from_u32(combined).unwrap_or('\u{FFFD}'));
                            } else {
                                out.push('\u{FFFD}');
                            }
                        } else {
                            out.push(char::from_u32(unit).unwrap_or('\u{FFFD}'));
                        }
                    }
                    _ => return Err("escape JSON tidak dikenal".into()),
                }
            }
            0x00..=0x1F => return Err("karakter kontrol mentah di string JSON".into()),
            _ => {
                // Salin satu char UTF-8 utuh.
                let rest = &bytes[*pos..];
                let text = std::str::from_utf8(rest)
                    .map_err(|_| "string JSON bukan UTF-8 valid".to_string())?;
                let ch = text.chars().next().ok_or("string JSON terpotong")?;
                out.push(ch);
                *pos += ch.len_utf8();
            }
        }
    }
}

fn parse_hex4(bytes: &[u8], pos: &mut usize) -> Result<u32, String> {
    let slice = bytes
        .get(*pos..*pos + 4)
        .ok_or("escape \\u JSON terpotong")?;
    let text = std::str::from_utf8(slice).map_err(|_| "escape \\u bukan UTF-8")?;
    let value = u32::from_str_radix(text, 16).map_err(|_| "escape \\u bukan hex")?;
    *pos += 4;
    Ok(value)
}

/// Slug aman untuk nama file storage: `default` atau slug profil valid
/// (huruf kecil ASCII, angka, `-`, tidak diawali/diakhiri `-`).
pub fn is_safe_storage_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !slug.starts_with('-')
        && !slug.ends_with('-')
}

/// File storage nativeStorage profil: <data_dir>/storage/<slug>.json
pub fn storage_path(data_dir: &Path, slug: &str) -> Option<PathBuf> {
    is_safe_storage_slug(slug).then(|| data_dir.join("storage").join(format!("{slug}.json")))
}

/// File storage sinkron `__AGY_HOST__.storage` profil.
pub fn sync_storage_path(data_dir: &Path, slug: &str) -> Option<PathBuf> {
    is_safe_storage_slug(slug).then(|| data_dir.join("storage").join(format!("{slug}.sync.json")))
}

/// Path backup storage: `<file>.bak` di folder yang sama.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "storage.json".into());
    name.push_str(".bak");
    path.with_file_name(name)
}

fn parse_snapshot_raw(raw: &str) -> Option<Json> {
    if raw.len() > MAX_STORAGE_BYTES {
        return None;
    }
    match parse_json(raw) {
        Ok(value @ Json::Object(_)) => Some(value),
        _ => None,
    }
}

/// Baca snapshot items profil. File belum ada -> object kosong.
/// File ada tapi rusak / bukan object / terlalu besar -> coba
/// backup `.bak` dulu (anti-wipe v0.3.5: state project/workspace
/// UI tidak boleh hilang cuma karena file utama rusak); kosong
/// hanya bila backup juga tidak terbaca.
/// Kunci storage yang mungkin menyimpan sesi/auth UI. Nilai tidak
/// pernah dibaca pemanggil untuk log; hanya nama kunci yang cocok.
pub fn is_auth_storage_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "auth",
        "oauth",
        "token",
        "session",
        "credential",
        "account",
        "login",
        "signedin",
        "signed_in",
        "jetski",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        && !lower.contains("project")
        && !lower.contains("workspace")
        && !lower.contains("conversation")
}

/// Hapus kunci auth/sesi dari file storage JSON (nativeStorage host
/// atau app_storage.json Electron), backup .bak dulu. Mengembalikan
/// nama kunci yang dihapus. Kunci project/workspace tidak disentuh.
pub fn purge_auth_keys(path: &Path) -> Result<Vec<String>, String> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Ok(Vec::new());
    };
    let Some(Json::Object(mut items)) = parse_snapshot_raw(&raw) else {
        return Ok(Vec::new());
    };
    let removed: Vec<String> = items
        .iter()
        .filter(|(k, _)| is_auth_storage_key(k))
        .map(|(k, _)| k.clone())
        .collect();
    if removed.is_empty() {
        return Ok(removed);
    }
    let _ = std::fs::copy(path, backup_path(path));
    items.retain(|(k, _)| !is_auth_storage_key(k));
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, Json::Object(items).to_string_compact())
        .map_err(|e| format!("Gagal menulis storage bersih {}: {e}", tmp.display()))?;
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path)
        .map_err(|e| format!("Gagal menyimpan storage bersih {}: {e}", path.display()))?;
    Ok(removed)
}

/// Pemulihan Projects dari storage legacy/.bak (v0.4.6): merge
/// kunci non-auth dari semua storage/<slug>.json + .bak ke
/// storage bersama default.json. Sumber tidak dihapus, tujuan
/// dibackup .bak dulu, kunci yang sudah ada di tujuan menang
/// kecuali kunci project/workspace/conversation dari sumber yang
/// lebih kaya (panjang JSON lebih besar) — data lama tidak hilang.
pub fn recover_shared_storage(data_dir: &Path) -> Result<(usize, Vec<String>), String> {
    let Some(shared) = storage_path(data_dir, "default") else {
        return Ok((0, Vec::new()));
    };
    let mut checked = vec![shared.display().to_string()];
    let mut items = match load_snapshot(&shared) {
        Json::Object(items) => items,
        _ => Vec::new(),
    };
    let mut merged = 0usize;
    let dir = data_dir.join("storage");
    let mut sources: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if (name.ends_with(".json") || name.ends_with(".json.bak")) && path != shared {
                sources.push(path);
            }
        }
    }
    sources.sort();
    for source in sources {
        checked.push(source.display().to_string());
        let Json::Object(source_items) = load_snapshot(&source) else {
            continue;
        };
        for (key, value) in source_items {
            if is_auth_storage_key(&key) {
                continue;
            }
            match items.iter_mut().find(|(k, _)| *k == key) {
                None => {
                    items.push((key, value));
                    merged += 1;
                }
                Some(slot) => {
                    let lower = key.to_ascii_lowercase();
                    let rich = lower.contains("project")
                        || lower.contains("workspace")
                        || lower.contains("conversation");
                    if rich && value.to_string_compact().len() > slot.1.to_string_compact().len() {
                        slot.1 = value;
                        merged += 1;
                    }
                }
            }
        }
    }
    if merged > 0 {
        if shared.exists() {
            let _ = std::fs::copy(&shared, backup_path(&shared));
        }
        if let Some(parent) = shared.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = shared.with_extension("tmp");
        std::fs::write(&tmp, Json::Object(items).to_string_compact())
            .map_err(|e| format!("Gagal menulis storage pemulihan: {e}"))?;
        let _ = std::fs::remove_file(&shared);
        std::fs::rename(&tmp, &shared)
            .map_err(|e| format!("Gagal menyimpan storage pemulihan: {e}"))?;
    }
    Ok((merged, checked))
}

pub fn load_snapshot(path: &Path) -> Json {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Json::Object(Vec::new());
    };
    if let Some(value) = parse_snapshot_raw(&raw) {
        return value;
    }
    if let Ok(backup_raw) = std::fs::read_to_string(backup_path(path)) {
        if let Some(value) = parse_snapshot_raw(&backup_raw) {
            return value;
        }
    }
    Json::Object(Vec::new())
}

/// Merge changes (object; null = hapus) ke items. Mengembalikan kunci
/// yang berubah untuk log (isi tidak pernah dicatat).
pub fn merge_changes(items: &mut Vec<(String, Json)>, changes: &[(String, Json)]) -> Vec<String> {
    let mut changed = Vec::new();
    for (key, value) in changes {
        changed.push(key.clone());
        if matches!(value, Json::Null) {
            items.retain(|(k, _)| k != key);
        } else if let Some(slot) = items.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value.clone();
        } else {
            items.push((key.clone(), value.clone()));
        }
    }
    changed
}

/// Hasil apply_update untuk log host (kunci saja, isi tidak dicatat).
pub struct ApplyOutcome {
    pub changed_keys: Vec<String>,
    /// Jumlah kunci sesudah merge.
    pub total_keys: usize,
    /// Backup `.bak` dibuat sebelum merge ini (merge besar /
    /// file lama rusak).
    pub backup_made: bool,
}

/// Terapkan update JSON dari shim ke file storage profil secara
/// atomik (tulis tmp di folder sama lalu rename). Validasi: update
/// harus object JSON dan ukurannya wajar; hasil akhir juga dibatasi.
///
/// Anti-wipe (v0.3.5, Projects hilang sesudah update):
/// - Hasil merge KOSONG tidak pernah menimpa file yang sebelumnya
///   berisi — update ditolak, file lama utuh.
/// - File lama ada tapi rusak/terlalu besar: dibackup ke `.bak`
///   dulu sebelum merge dari snapshot backup/kosong, jadi isi lama
///   tidak hilang diam-diam.
/// - Merge yang menghapus banyak kunci (>=5 dan >= separuh) atau
///   menyusutkan file >50%: backup `.bak` dibuat sebelum menulis.
pub fn apply_update(path: &Path, update_raw: &str) -> Result<ApplyOutcome, String> {
    if update_raw.len() > MAX_UPDATE_BYTES {
        return Err(format!(
            "update storage terlalu besar ({} byte)",
            update_raw.len()
        ));
    }
    let parsed = parse_json(update_raw)?;
    let Some(changes) = parsed.as_object() else {
        return Err("update storage bukan object JSON".into());
    };
    let existing_raw = std::fs::read_to_string(path).ok();
    let existing_corrupt = existing_raw
        .as_deref()
        .is_some_and(|raw| !raw.trim().is_empty() && parse_snapshot_raw(raw).is_none());
    let mut items = match load_snapshot(path) {
        Json::Object(entries) => entries,
        _ => Vec::new(),
    };
    let before_keys = items.len();
    let before_bytes = existing_raw.as_deref().map_or(0, str::len);
    let changed = merge_changes(&mut items, changes);
    if items.is_empty() && before_keys > 0 {
        return Err(format!(
            "anti-wipe: hasil merge kosong menolak menimpa storage berisi {before_keys} kunci"
        ));
    }
    let body = Json::Object(items).to_string_compact();
    if body.len() > MAX_STORAGE_BYTES {
        return Err(format!(
            "storage profil melebihi batas {} byte",
            MAX_STORAGE_BYTES
        ));
    }
    let total_keys = body_keys_hint(&body).unwrap_or(before_keys);
    let deleted = before_keys.saturating_sub(total_keys);
    let big_shrink = before_bytes > 0 && body.len() * 2 < before_bytes;
    let mut backup_made = false;
    if (existing_corrupt || (deleted >= 5 && deleted * 2 >= before_keys) || big_shrink)
        && existing_raw.is_some()
        // Backup isi lama persis apa adanya sebelum ditimpa.
        && std::fs::copy(path, backup_path(path)).is_ok()
    {
        backup_made = true;
    }
    write_atomic(path, &body)?;
    Ok(ApplyOutcome {
        changed_keys: changed,
        total_keys,
        backup_made,
    })
}

fn body_keys_hint(body: &str) -> Option<usize> {
    match parse_json(body) {
        Ok(Json::Object(entries)) => Some(entries.len()),
        _ => None,
    }
}

fn write_atomic(path: &Path, body: &str) -> Result<(), String> {
    let parent = path.parent().ok_or("path storage tanpa folder induk")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("gagal membuat folder storage: {e}"))?;
    let tmp = parent.join(format!(
        ".{}.tmp-{}",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "storage".into()),
        std::process::id()
    ));
    std::fs::write(&tmp, body).map_err(|e| format!("gagal menulis storage sementara: {e}"))?;
    // rename di Windows gagal bila target ada di sebagian filesystem;
    // std::fs::rename memakai MoveFileEx REPLACE_EXISTING di Windows.
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("gagal mengganti file storage: {e}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(pairs: Vec<(&str, Json)>) -> Json {
        Json::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    #[test]
    fn json_roundtrip_preserves_values() {
        let raw = r#"{"onboardingDone":true,"count":42,"ratio":-1.5e3,"name":"Yoga \"x\"","nested":{"a":[1,null,"é😀"]},"empty":{}}"#;
        let parsed = parse_json(raw).unwrap();
        let back = parse_json(&parsed.to_string_compact()).unwrap();
        assert_eq!(parsed, back);
        assert!(parsed.to_string_compact().contains("-1.5e3"));
    }

    #[test]
    fn json_rejects_garbage_and_trailing() {
        assert!(parse_json("bukan json").is_err());
        assert!(parse_json("{} ekstra").is_err());
        assert!(parse_json("{\"a\":}").is_err());
        assert!(parse_json("[1,]").is_err());
        assert!(parse_json("01").is_err());
    }

    #[test]
    fn merge_update_and_delete() {
        let mut items = vec![
            ("a".to_string(), Json::Number("1".into())),
            ("b".to_string(), Json::Bool(true)),
        ];
        let changes = vec![
            ("a".to_string(), Json::Number("2".into())),
            ("b".to_string(), Json::Null),
            ("c".to_string(), Json::String("x".into())),
        ];
        let changed = merge_changes(&mut items, &changes);
        assert_eq!(changed, vec!["a", "b", "c"]);
        assert_eq!(
            Json::Object(items).to_string_compact(),
            r#"{"a":2,"c":"x"}"#
        );
    }

    #[test]
    fn apply_update_persists_atomically_and_validates() {
        let dir = std::env::temp_dir().join(format!("agyhost-storage-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = storage_path(&dir, "akun-ke-2").unwrap();
        assert!(
            path.ends_with("storage/akun-ke-2.json") || path.ends_with(r"storage\akun-ke-2.json")
        );

        let outcome = apply_update(&path, r#"{"onboardingDone":true}"#).unwrap();
        assert_eq!(outcome.changed_keys, vec!["onboardingDone"]);
        assert_eq!(outcome.total_keys, 1);
        assert!(!outcome.backup_made);
        assert_eq!(
            load_snapshot(&path),
            obj(vec![("onboardingDone", Json::Bool(true))])
        );

        apply_update(&path, r#"{"onboardingDone":null,"theme":"dark"}"#).unwrap();
        assert_eq!(
            load_snapshot(&path),
            obj(vec![("theme", Json::String("dark".into()))])
        );

        // Bukan object / rusak / terlalu besar ditolak, file lama utuh.
        assert!(apply_update(&path, "[1,2]").is_err());
        assert!(apply_update(&path, "{rusak").is_err());
        let big = format!("{{\"k\":\"{}\"}}", "x".repeat(MAX_UPDATE_BYTES));
        assert!(apply_update(&path, &big).is_err());
        assert_eq!(
            load_snapshot(&path),
            obj(vec![("theme", Json::String("dark".into()))])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_missing_or_corrupt_is_empty_object() {
        let dir =
            std::env::temp_dir().join(format!("agyhost-storage-test2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("default.json");
        assert_eq!(load_snapshot(&path), Json::Object(Vec::new()));
        std::fs::write(&path, "bukan json").unwrap();
        assert_eq!(load_snapshot(&path), Json::Object(Vec::new()));
        std::fs::write(&path, "[1,2,3]").unwrap();
        assert_eq!(load_snapshot(&path), Json::Object(Vec::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn anti_wipe_empty_result_never_overwrites() {
        let dir =
            std::env::temp_dir().join(format!("agyhost-storage-test3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = storage_path(&dir, "default").unwrap();
        apply_update(&path, r#"{"projects":["a"],"theme":"dark"}"#).unwrap();
        // Hapus semua kunci sekaligus -> ditolak, file lama utuh.
        let err = apply_update(&path, r#"{"projects":null,"theme":null}"#)
            .err()
            .expect("merge kosong harus ditolak");
        assert!(err.contains("anti-wipe"), "{err}");
        assert_eq!(
            load_snapshot(&path),
            obj(vec![
                ("projects", Json::Array(vec![Json::String("a".into())])),
                ("theme", Json::String("dark".into())),
            ])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn anti_wipe_corrupt_file_backed_up_and_backup_snapshot_used() {
        let dir =
            std::env::temp_dir().join(format!("agyhost-storage-test4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("storage")).unwrap();
        let path = storage_path(&dir, "default").unwrap();
        // File utama rusak, backup sehat -> snapshot dari backup.
        std::fs::write(&path, "{rusak total").unwrap();
        std::fs::write(backup_path(&path), r#"{"projects":["x"]}"#).unwrap();
        assert_eq!(
            load_snapshot(&path),
            obj(vec![(
                "projects",
                Json::Array(vec![Json::String("x".into())])
            )])
        );
        // Update berikutnya: file rusak dibackup dulu (backup_made),
        // hasil merge mempertahankan isi backup.
        let outcome = apply_update(&path, r#"{"theme":"dark"}"#).unwrap();
        assert!(outcome.backup_made);
        assert_eq!(outcome.total_keys, 2);
        assert_eq!(
            std::fs::read_to_string(backup_path(&path)).unwrap(),
            "{rusak total"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn anti_wipe_big_delete_makes_backup() {
        let dir =
            std::env::temp_dir().join(format!("agyhost-storage-test5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = storage_path(&dir, "default").unwrap();
        apply_update(
            &path,
            r#"{"a":1,"b":2,"c":3,"d":4,"e":5,"f":6,"g":7,"h":8}"#,
        )
        .unwrap();
        // Hapus 6 dari 8 kunci: backup dibuat, sisa tetap tersimpan.
        let outcome = apply_update(
            &path,
            r#"{"a":null,"b":null,"c":null,"d":null,"e":null,"f":null}"#,
        )
        .unwrap();
        assert!(outcome.backup_made);
        assert_eq!(outcome.total_keys, 2);
        let backup = std::fs::read_to_string(backup_path(&path)).unwrap();
        assert!(backup.contains("\"a\":1"), "{backup}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn purge_auth_keys_keeps_projects() {
        let dir =
            std::env::temp_dir().join(format!("rustivity-storage-purge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app_storage.json");
        std::fs::write(&path, r#"{"auth.session":"x","oauth_token":"y","projects.list":"keep","workspace.authNote":"keep2"}"#).unwrap();
        let removed = purge_auth_keys(&path).unwrap();
        assert_eq!(removed.len(), 2);
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("projects.list"));
        assert!(!after.contains("oauth_token"));
        assert!(backup_path(&path).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recover_shared_storage_merges_legacy_and_bak() {
        let dir = std::env::temp_dir().join(format!(
            "rustivity-storage-recover-{}-{}",
            std::process::id(),
            crate::profile::now_epoch()
        ));
        let storage = dir.join("storage");
        std::fs::create_dir_all(&storage).unwrap();
        std::fs::write(storage.join("default.json"), r#"{"projects.list":"[]"}"#).unwrap();
        std::fs::write(
            storage.join("akun-2.json"),
            r#"{"projects.list":"[\"GensEx\",\"pb\"]","auth.session":"x"}"#,
        )
        .unwrap();
        std::fs::write(
            storage.join("akun-2.json.bak"),
            r#"{"workspace.recent":"w"}"#,
        )
        .unwrap();
        let (merged, checked) = recover_shared_storage(&dir).unwrap();
        assert!(merged >= 2 && checked.len() >= 3);
        let after = std::fs::read_to_string(storage.join("default.json")).unwrap();
        assert!(after.contains("GensEx") && after.contains("workspace.recent"));
        assert!(!after.contains("auth.session"));
        assert!(storage.join("akun-2.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_slug_safety() {
        assert!(is_safe_storage_slug("default"));
        assert!(is_safe_storage_slug("akun-ke-2"));
        assert!(!is_safe_storage_slug(""));
        assert!(!is_safe_storage_slug("../evil"));
        assert!(!is_safe_storage_slug("Akun"));
        assert!(!is_safe_storage_slug("-akun"));
        assert!(!is_safe_storage_slug("akun-"));
        assert!(storage_path(Path::new("data"), "../evil").is_none());
    }
}
