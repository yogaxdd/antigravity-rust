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

/// Baca snapshot items profil. File belum ada / rusak / bukan object /
/// terlalu besar -> object kosong (UI mulai dari nol, host tetap jalan;
/// file rusak tidak ditimpa sampai update berikutnya berhasil merge
/// dari kosong — dicatat pemanggil lewat log bila perlu).
pub fn load_snapshot(path: &Path) -> Json {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Json::Object(Vec::new());
    };
    if raw.len() > MAX_STORAGE_BYTES {
        return Json::Object(Vec::new());
    }
    match parse_json(&raw) {
        Ok(value @ Json::Object(_)) => value,
        _ => Json::Object(Vec::new()),
    }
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

/// Terapkan update JSON dari shim ke file storage profil secara
/// atomik (tulis tmp di folder sama lalu rename). Mengembalikan
/// kunci yang berubah. Validasi: update harus object JSON dan
/// ukurannya wajar; hasil akhir juga dibatasi.
pub fn apply_update(path: &Path, update_raw: &str) -> Result<Vec<String>, String> {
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
    let mut items = match load_snapshot(path) {
        Json::Object(entries) => entries,
        _ => Vec::new(),
    };
    let changed = merge_changes(&mut items, changes);
    let body = Json::Object(items).to_string_compact();
    if body.len() > MAX_STORAGE_BYTES {
        return Err(format!(
            "storage profil melebihi batas {} byte",
            MAX_STORAGE_BYTES
        ));
    }
    write_atomic(path, &body)?;
    Ok(changed)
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

        let changed = apply_update(&path, r#"{"onboardingDone":true}"#).unwrap();
        assert_eq!(changed, vec!["onboardingDone"]);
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
