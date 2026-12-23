//! Transaksi kredensial switch account (v0.4.8 test).
//!
//! Bukti Manager (lihat laporan riset): core 2.40+ membaca keyring
//! unified/legacy + `state.vscdb` sebagai sumber utama, file jetski
//! hanya fallback. Switch yang benar menulis SEMUA store dari grant
//! yang sama sesudah core lama mati (anti write-back), memverifikasi
//! baca-balik identitas, baru spawn core sekali. Project/conversation/
//! workspace tidak disentuh; store yang ditimpa dibackup dulu.
//!
//! Nilai token tidak pernah di-log; laporan hanya nama store.

use std::path::{Path, PathBuf};

use crate::storage::Json;
use crate::vault;

/// Satu grant OAuth lengkap akun tujuan (access segar hasil refresh).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub email: String,
    pub access_token: String,
    pub refresh_token: String,
    pub id_token: Option<String>,
    /// Epoch detik expiry access token.
    pub expiry_epoch: i64,
    pub project_id: Option<String>,
}

impl Grant {
    pub fn validate(&self) -> Result<(), String> {
        if self.email.trim().is_empty() || !self.email.contains('@') {
            return Err("Grant akun tujuan tidak punya email valid.".into());
        }
        // Access kosong/kedaluwarsa boleh: wrapper lengkap ditulis ke
        // semua store dan core resmi me-renew dari refresh_token
        // (pola agy-switcher; Manager me-refresh di host dengan
        // secret tertanam yang sengaja tidak ditiru).
        if self.refresh_token.trim().is_empty() {
            return Err("Refresh token akun tujuan kosong.".into());
        }
        if self.expiry_epoch <= 0 {
            return Err("Expiry token akun tujuan tidak valid.".into());
        }
        Ok(())
    }

    pub fn is_fresh(&self, now_epoch: i64) -> bool {
        !self.access_token.trim().is_empty() && self.expiry_epoch > now_epoch + 60
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyReport {
    pub written: Vec<String>,
    pub backed_up: Vec<String>,
    pub warnings: Vec<String>,
}

// --- JSON kecil di atas storage::Json ---

pub fn json_get<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    match value {
        Json::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

pub fn json_str(value: &Json, key: &str) -> Option<String> {
    match json_get(value, key) {
        Some(Json::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn json_set(value: &mut Json, key: &str, new: Json) {
    if let Json::Object(entries) = value {
        if let Some(slot) = entries.iter_mut().find(|(k, _)| k == key) {
            slot.1 = new;
        } else {
            entries.push((key.to_string(), new));
        }
    }
}

fn json_remove(value: &mut Json, key: &str) {
    if let Json::Object(entries) = value {
        entries.retain(|(k, _)| k != key);
    }
}

// --- Waktu RFC3339 <-> epoch (tanpa chrono) ---

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// RFC3339 mikrodetik UTC, format expiry file jetski Manager/core.
pub fn rfc3339_micros(epoch_secs: i64) -> String {
    let days = epoch_secs.div_euclid(86_400);
    let secs = epoch_secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000000Z",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// Parse RFC3339 (Z atau offset) / epoch string ke epoch detik.
pub fn parse_expiry_epoch(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if let Ok(n) = raw.parse::<i64>() {
        return Some(if n > 10_000_000_000 { n / 1000 } else { n });
    }
    // 2026-12-22T17:11:03.883Z / +07:00
    let (date, time) = raw.split_once('T')?;
    let mut dp = date.split('-');
    let y: i64 = dp.next()?.parse().ok()?;
    let mo: u32 = dp.next()?.parse().ok()?;
    let d: u32 = dp.next()?.parse().ok()?;
    let (time, offset_secs) = if let Some(t) = time.strip_suffix('Z') {
        (t, 0i64)
    } else if let Some(idx) = time.rfind(['+', '-']) {
        let (t, off) = time.split_at(idx);
        let sign = if off.starts_with('-') { -1 } else { 1 };
        let mut op = off[1..].split(':');
        let oh: i64 = op.next()?.parse().ok()?;
        let om: i64 = op.next().unwrap_or("0").parse().ok()?;
        (t, sign * (oh * 3600 + om * 60))
    } else {
        (time, 0)
    };
    let time = time.split('.').next()?;
    let mut tp = time.split(':');
    let h: i64 = tp.next()?.parse().ok()?;
    let mi: i64 = tp.next()?.parse().ok()?;
    let s: i64 = tp.next().unwrap_or("0").parse().ok()?;
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset_secs)
}

// --- Payload wrapper jetski / keyring legacy ---

pub fn wrapper_json(grant: &Grant) -> Json {
    let mut token = vec![
        (
            "access_token".to_string(),
            Json::String(grant.access_token.clone()),
        ),
        ("token_type".to_string(), Json::String("Bearer".into())),
        (
            "refresh_token".to_string(),
            Json::String(grant.refresh_token.clone()),
        ),
        (
            "expiry".to_string(),
            Json::String(rfc3339_micros(grant.expiry_epoch)),
        ),
        ("expires_in".to_string(), Json::Number("3599".into())),
    ];
    let mut root = vec![
        (
            "token".to_string(),
            Json::Object(std::mem::take(&mut token)),
        ),
        ("auth_method".to_string(), Json::String("consumer".into())),
        (
            "id_token_email".to_string(),
            Json::String(grant.email.clone()),
        ),
    ];
    if let Some(id) = &grant.id_token {
        root.push(("id_token".to_string(), Json::String(id.clone())));
    }
    Json::Object(root)
}

pub fn wrapper_bytes(grant: &Grant, pretty: bool) -> Vec<u8> {
    let compact = wrapper_json(grant).to_string_compact();
    if pretty {
        // Pretty sederhana: indentasi ulang via parser storage tidak
        // tersedia; core menerima JSON compact juga. Tetap beri
        // newline akhir seperti file Manager.
        format!("{compact}\n").into_bytes()
    } else {
        compact.into_bytes()
    }
}

/// Parse grant dari byte wrapper jetski/keyring. None bila bukan
/// wrapper (flat lama / byte asing) — jangan menebak identitas.
pub fn parse_wrapper(bytes: &[u8]) -> Option<Grant> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.trim();
    let decoded;
    let text = if let Some(b64) = text.strip_prefix("go-keyring-base64:") {
        decoded = String::from_utf8(vault::b64_decode(b64.trim())?).ok()?;
        &decoded
    } else {
        text
    };
    let root = crate::storage::parse_json(text).ok()?;
    let token = json_get(&root, "token")?;
    let email = json_str(&root, "id_token_email")
        .or_else(|| json_str(&root, "email"))
        .unwrap_or_default();
    let expiry_epoch = json_str(token, "expiry")
        .and_then(|e| parse_expiry_epoch(&e))
        .unwrap_or(0);
    Some(Grant {
        email,
        access_token: json_str(token, "access_token").unwrap_or_default(),
        refresh_token: json_str(token, "refresh_token").unwrap_or_default(),
        id_token: json_str(&root, "id_token"),
        expiry_epoch,
        project_id: None,
    })
}

/// Payload unified: pertahankan field asing payload lama, ganti
/// utuh satu grant (access+refresh+expiry+id dari akun yang sama).
pub fn unified_payload(old_raw: Option<&str>, grant: &Grant) -> Result<String, String> {
    let mut root = match old_raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let decoded;
            let raw = if let Some(b64) = raw.strip_prefix("go-keyring-base64:") {
                decoded = String::from_utf8(
                    vault::b64_decode(b64.trim())
                        .ok_or("Kredensial unified lama bukan base64 valid.")?,
                )
                .map_err(|_| "Kredensial unified lama bukan UTF-8.")?;
                &decoded
            } else {
                raw
            };
            crate::storage::parse_json(raw)
                .map_err(|e| format!("Kredensial unified lama bukan JSON valid: {e}"))?
        }
        None => Json::Object(vec![
            ("auth_method".into(), Json::String("consumer".into())),
            ("unified".into(), Json::Bool(true)),
            ("token".into(), Json::Object(Vec::new())),
        ]),
    };
    if !matches!(root, Json::Object(_)) {
        return Err("Kredensial unified lama bukan objek JSON.".into());
    }
    if json_get(&root, "token").is_none() {
        json_set(&mut root, "token", Json::Object(Vec::new()));
    }
    let mut token = json_get(&root, "token")
        .cloned()
        .unwrap_or(Json::Object(Vec::new()));
    if !matches!(token, Json::Object(_)) {
        token = Json::Object(Vec::new());
    }
    json_set(
        &mut token,
        "access_token",
        Json::String(grant.access_token.clone()),
    );
    json_set(
        &mut token,
        "refresh_token",
        Json::String(grant.refresh_token.clone()),
    );
    json_set(&mut token, "token_type", Json::String("Bearer".into()));
    json_set(
        &mut token,
        "expiry",
        Json::String(rfc3339_micros(grant.expiry_epoch)),
    );
    json_set(&mut token, "expires_in", Json::Number("3599".into()));
    json_set(&mut root, "token", token);
    json_set(
        &mut root,
        "id_token_email",
        Json::String(grant.email.clone()),
    );
    match &grant.id_token {
        Some(id) => json_set(&mut root, "id_token", Json::String(id.clone())),
        None => json_remove(&mut root, "id_token"),
    }
    Ok(root.to_string_compact())
}

pub fn version_at_least(version: &str, major: u64, minor: u64) -> bool {
    let mut parts = version
        .trim()
        .trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u64>().unwrap_or(0));
    let v_major = parts.next().unwrap_or(0);
    let v_minor = parts.next().unwrap_or(0);
    (v_major, v_minor) >= (major, minor)
}

// --- File store ---

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Gagal membuat folder {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("rustivity-tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("Gagal menulis {}: {e}", tmp.display()))?;
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path).map_err(|e| format!("Gagal menyimpan {}: {e}", path.display()))
}

fn backup_file(path: &Path, backup_dir: &Path, report: &mut ApplyReport) -> Result<(), String> {
    if !path.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(backup_dir)
        .map_err(|e| format!("Gagal membuat folder backup kredensial: {e}"))?;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let dest = backup_dir.join(format!("{}-{name}", report.backed_up.len()));
    std::fs::copy(path, &dest)
        .map_err(|e| format!("Gagal backup store {name} sebelum ditimpa: {e}"))?;
    report.backed_up.push(name);
    Ok(())
}

fn app_storage_paths(home: &Path) -> Vec<PathBuf> {
    ["Antigravity", "antigravity"]
        .iter()
        .map(|folder| {
            home.join("AppData")
                .join("Roaming")
                .join(folder)
                .join("app_storage.json")
        })
        .filter(|p| p.is_file())
        .collect()
}

fn state_db_paths(home: &Path) -> Vec<PathBuf> {
    [
        "Antigravity",
        "Antigravity IDE",
        "antigravity-ide",
        "antigravity_ide",
    ]
    .iter()
    .map(|folder| {
        home.join("AppData")
            .join("Roaming")
            .join(folder)
            .join("User")
            .join("globalStorage")
            .join("state.vscdb")
    })
    .filter(|p| p.is_file())
    .collect()
}

/// Kunci onboarding app_storage.json (Manager device.rs): cegah
/// kartu "One last thing" muncul lagi sesudah switch. Field lain
/// dipertahankan apa adanya.
fn sync_app_storage(path: &Path, grant: &Grant) -> Result<(), String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("Gagal membaca app_storage.json: {e}"))?;
    let mut root = crate::storage::parse_json(&raw)
        .map_err(|e| format!("app_storage.json bukan JSON valid: {e}"))?;
    if !matches!(root, Json::Object(_)) {
        return Err("app_storage.json bukan objek JSON.".into());
    }
    for key in [
        "agy.onboarding.lastLoginUsername",
        "jetski.onboarding.lastLoginUsername",
    ] {
        json_set(&mut root, key, Json::String(grant.email.clone()));
    }
    for key in [
        "agy.onboarding.lastLoginIsGcpTos",
        "jetski.onboarding.lastLoginIsGcpTos",
    ] {
        json_set(&mut root, key, Json::String("false".into()));
    }
    json_set(
        &mut root,
        "ide-install-wizard-shown",
        Json::String("true".into()),
    );
    write_atomic(path, root.to_string_compact().as_bytes())
}

// --- state.vscdb (protobuf unified state, pola Manager db.rs) ---

fn encode_varint(mut value: u64) -> Vec<u8> {
    let mut buf = Vec::new();
    while value >= 0x80 {
        buf.push((value & 0x7f | 0x80) as u8);
        value >>= 7;
    }
    buf.push(value as u8);
    buf
}

fn read_varint(data: &[u8], offset: usize) -> Result<(u64, usize), String> {
    let mut result = 0u64;
    let mut shift = 0u32;
    let mut pos = offset;
    loop {
        let byte = *data.get(pos).ok_or("protobuf tidak lengkap")?;
        result |= ((byte & 0x7f) as u64) << shift;
        pos += 1;
        if byte & 0x80 == 0 {
            return Ok((result, pos));
        }
        shift += 7;
        if shift >= 64 {
            return Err("varint protobuf terlalu panjang".into());
        }
    }
}

fn skip_field(data: &[u8], offset: usize, wire: u8) -> Result<usize, String> {
    match wire {
        0 => Ok(read_varint(data, offset)?.1),
        1 => Ok(offset + 8),
        2 => {
            let (len, start) = read_varint(data, offset)?;
            Ok(start + len as usize)
        }
        5 => Ok(offset + 4),
        other => Err(format!("wire type protobuf tidak dikenal: {other}")),
    }
}

fn len_field(field: u32, data: &[u8]) -> Vec<u8> {
    let mut out = encode_varint(((field as u64) << 3) | 2);
    out.extend(encode_varint(data.len() as u64));
    out.extend_from_slice(data);
    out
}

fn string_field(field: u32, value: &str) -> Vec<u8> {
    len_field(field, value.as_bytes())
}

fn topic_entry(sentinel: &str, payload: &[u8], raw: bool) -> Vec<u8> {
    let row = if raw {
        len_field(1, payload)
    } else {
        string_field(1, &vault::b64_encode(payload))
    };
    let entry = [string_field(1, sentinel), len_field(2, &row)].concat();
    len_field(1, &entry)
}

fn topic_entry_key(entry: &[u8]) -> Option<&str> {
    let mut offset = 0;
    while offset < entry.len() {
        let (tag, next) = read_varint(entry, offset).ok()?;
        let (wire, field) = ((tag & 7) as u8, (tag >> 3) as u32);
        if field == 1 && wire == 2 {
            let (len, start) = read_varint(entry, next).ok()?;
            return std::str::from_utf8(entry.get(start..start + len as usize)?).ok();
        }
        offset = skip_field(entry, next, wire).ok()?;
    }
    None
}

fn remove_topic_entry(data: &[u8], target: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut offset = 0;
    while offset < data.len() {
        let start = offset;
        let (tag, next) = read_varint(data, offset)?;
        let (wire, field) = ((tag & 7) as u8, (tag >> 3) as u32);
        let end = skip_field(data, next, wire)?;
        if end > data.len() {
            return Err("entry topic protobuf tidak lengkap".into());
        }
        let remove = field == 1 && wire == 2 && {
            let (len, content) = read_varint(data, next)?;
            topic_entry_key(&data[content..content + len as usize]) == Some(target)
        };
        if !remove {
            out.extend_from_slice(&data[start..end]);
        }
        offset = end;
    }
    Ok(out)
}

fn oauth_info_protobuf(grant: &Grant) -> Vec<u8> {
    let mut timestamp = encode_varint(1 << 3);
    timestamp.extend(encode_varint(grant.expiry_epoch.max(0) as u64));
    timestamp.extend(encode_varint(2 << 3));
    timestamp.extend(encode_varint(0));
    let mut out = Vec::new();
    out.extend(string_field(1, &grant.access_token));
    out.extend(string_field(2, "Bearer"));
    out.extend(string_field(3, &grant.refresh_token));
    out.extend(len_field(4, &timestamp));
    if let Some(id) = &grant.id_token {
        out.extend(string_field(5, id));
    }
    out
}

// --- SQLite mini via library sistem (winsqlite3.dll di Windows,
// libsqlite3 di Linux): tanpa dependensi C/bundled, exe tetap kecil.

mod sqlite {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::path::Path;

    type DbHandle = c_void;
    type Stmt = c_void;
    type OpenFn = unsafe extern "C" fn(*const c_char, *mut *mut DbHandle) -> c_int;
    type CloseFn = unsafe extern "C" fn(*mut DbHandle) -> c_int;
    type ExecFn = unsafe extern "C" fn(
        *mut DbHandle,
        *const c_char,
        Option<
            unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int,
        >,
        *mut c_void,
        *mut *mut c_char,
    ) -> c_int;
    type PrepareFn = unsafe extern "C" fn(
        *mut DbHandle,
        *const c_char,
        c_int,
        *mut *mut Stmt,
        *mut *const c_char,
    ) -> c_int;
    type BindTextFn = unsafe extern "C" fn(
        *mut Stmt,
        c_int,
        *const c_char,
        c_int,
        Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    type StepFn = unsafe extern "C" fn(*mut Stmt) -> c_int;
    type ColumnTextFn = unsafe extern "C" fn(*mut Stmt, c_int) -> *const u8;
    type FinalizeFn = unsafe extern "C" fn(*mut Stmt) -> c_int;
    type ErrmsgFn = unsafe extern "C" fn(*mut DbHandle) -> *const c_char;
    type BusyTimeoutFn = unsafe extern "C" fn(*mut DbHandle, c_int) -> c_int;

    struct Api {
        open: OpenFn,
        close: CloseFn,
        exec: ExecFn,
        prepare: PrepareFn,
        bind_text: BindTextFn,
        step: StepFn,
        column_text: ColumnTextFn,
        finalize: FinalizeFn,
        errmsg: ErrmsgFn,
        busy_timeout: BusyTimeoutFn,
    }

    #[cfg(windows)]
    fn load_api() -> Result<Api, String> {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
        let mut module = std::ptr::null_mut();
        for name in ["winsqlite3.dll\0", "sqlite3.dll\0"] {
            module = unsafe { LoadLibraryA(name.as_ptr()) };
            if !module.is_null() {
                break;
            }
        }
        if module.is_null() {
            return Err("winsqlite3.dll tidak ditemukan di Windows ini.".into());
        }
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let proc = unsafe { GetProcAddress(module, concat!($name, "\0").as_ptr()) };
                match proc {
                    Some(f) => unsafe {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(f)
                    },
                    None => return Err(format!("Simbol SQLite {} tidak ada.", $name)),
                }
            }};
        }
        Ok(Api {
            open: sym!("sqlite3_open", OpenFn),
            close: sym!("sqlite3_close", CloseFn),
            exec: sym!("sqlite3_exec", ExecFn),
            prepare: sym!("sqlite3_prepare_v2", PrepareFn),
            bind_text: sym!("sqlite3_bind_text", BindTextFn),
            step: sym!("sqlite3_step", StepFn),
            column_text: sym!("sqlite3_column_text", ColumnTextFn),
            finalize: sym!("sqlite3_finalize", FinalizeFn),
            errmsg: sym!("sqlite3_errmsg", ErrmsgFn),
            busy_timeout: sym!("sqlite3_busy_timeout", BusyTimeoutFn),
        })
    }

    #[cfg(not(windows))]
    fn load_api() -> Result<Api, String> {
        extern "C" {
            fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        }
        const RTLD_NOW: c_int = 2;
        let mut module = std::ptr::null_mut();
        for name in ["libsqlite3.so.0\0", "libsqlite3.so\0"] {
            module = unsafe { dlopen(name.as_ptr() as *const c_char, RTLD_NOW) };
            if !module.is_null() {
                break;
            }
        }
        if module.is_null() {
            return Err("libsqlite3 tidak ditemukan.".into());
        }
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let proc = unsafe { dlsym(module, concat!($name, "\0").as_ptr() as *const c_char) };
                if proc.is_null() {
                    return Err(format!("Simbol SQLite {} tidak ada.", $name));
                }
                unsafe { std::mem::transmute::<*mut c_void, $ty>(proc) }
            }};
        }
        Ok(Api {
            open: sym!("sqlite3_open", OpenFn),
            close: sym!("sqlite3_close", CloseFn),
            exec: sym!("sqlite3_exec", ExecFn),
            prepare: sym!("sqlite3_prepare_v2", PrepareFn),
            bind_text: sym!("sqlite3_bind_text", BindTextFn),
            step: sym!("sqlite3_step", StepFn),
            column_text: sym!("sqlite3_column_text", ColumnTextFn),
            finalize: sym!("sqlite3_finalize", FinalizeFn),
            errmsg: sym!("sqlite3_errmsg", ErrmsgFn),
            busy_timeout: sym!("sqlite3_busy_timeout", BusyTimeoutFn),
        })
    }

    pub struct Db {
        api: Api,
        handle: *mut DbHandle,
    }

    impl Db {
        pub fn open(path: &Path) -> Result<Db, String> {
            let api = load_api()?;
            let c_path = CString::new(path.to_string_lossy().as_bytes())
                .map_err(|_| "Path state.vscdb mengandung NUL.".to_string())?;
            let mut handle: *mut DbHandle = std::ptr::null_mut();
            let rc = unsafe { (api.open)(c_path.as_ptr(), &mut handle) };
            if rc != 0 || handle.is_null() {
                let msg = if handle.is_null() {
                    format!("sqlite3_open rc={rc}")
                } else {
                    let m = unsafe {
                        let ptr = (api.errmsg)(handle);
                        if ptr.is_null() {
                            format!("rc={rc}")
                        } else {
                            std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
                        }
                    };
                    unsafe { (api.close)(handle) };
                    m
                };
                return Err(format!("Gagal membuka state.vscdb: {msg}"));
            }
            unsafe { (api.busy_timeout)(handle, 2000) };
            Ok(Db { api, handle })
        }

        fn errmsg(&self) -> String {
            unsafe {
                let ptr = (self.api.errmsg)(self.handle);
                if ptr.is_null() {
                    "sqlite error".into()
                } else {
                    std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
                }
            }
        }

        pub fn exec(&self, sql: &str) -> Result<(), String> {
            let c_sql = CString::new(sql).map_err(|_| "SQL mengandung NUL.".to_string())?;
            let rc = unsafe {
                (self.api.exec)(
                    self.handle,
                    c_sql.as_ptr(),
                    None,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if rc != 0 {
                return Err(format!("SQLite exec gagal: {}", self.errmsg()));
            }
            Ok(())
        }

        fn prepare(&self, sql: &str) -> Result<*mut Stmt, String> {
            let c_sql = CString::new(sql).map_err(|_| "SQL mengandung NUL.".to_string())?;
            let mut stmt: *mut Stmt = std::ptr::null_mut();
            let rc = unsafe {
                (self.api.prepare)(
                    self.handle,
                    c_sql.as_ptr(),
                    -1,
                    &mut stmt,
                    std::ptr::null_mut(),
                )
            };
            if rc != 0 || stmt.is_null() {
                return Err(format!("SQLite prepare gagal: {}", self.errmsg()));
            }
            Ok(stmt)
        }

        fn bind(&self, stmt: *mut Stmt, index: c_int, value: &str) -> Result<(), String> {
            // SQLITE_TRANSIENT = (void*)-1
            let transient: Option<unsafe extern "C" fn(*mut c_void)> =
                unsafe { std::mem::transmute(-1isize) };
            let rc = unsafe {
                (self.api.bind_text)(
                    stmt,
                    index,
                    value.as_ptr() as *const c_char,
                    value.len() as c_int,
                    transient,
                )
            };
            if rc != 0 {
                return Err(format!("SQLite bind gagal: {}", self.errmsg()));
            }
            Ok(())
        }

        pub fn put(&self, key: &str, value: &str) -> Result<(), String> {
            let stmt =
                self.prepare("INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)")?;
            let result = (|| {
                self.bind(stmt, 1, key)?;
                self.bind(stmt, 2, value)?;
                let rc = unsafe { (self.api.step)(stmt) };
                if rc != 101 {
                    // SQLITE_DONE
                    return Err(format!(
                        "Gagal menulis state.vscdb kunci {key}: {}",
                        self.errmsg()
                    ));
                }
                Ok(())
            })();
            unsafe { (self.api.finalize)(stmt) };
            result
        }

        pub fn get(&self, key: &str) -> Option<String> {
            let stmt = self
                .prepare("SELECT value FROM ItemTable WHERE key = ?1")
                .ok()?;
            let result = (|| {
                self.bind(stmt, 1, key).ok()?;
                let rc = unsafe { (self.api.step)(stmt) };
                if rc != 100 {
                    return None; // bukan SQLITE_ROW
                }
                let ptr = unsafe { (self.api.column_text)(stmt, 0) };
                if ptr.is_null() {
                    return None;
                }
                Some(
                    unsafe { std::ffi::CStr::from_ptr(ptr as *const c_char) }
                        .to_string_lossy()
                        .into_owned(),
                )
            })();
            unsafe { (self.api.finalize)(stmt) };
            result
        }

        pub fn delete(&self, key: &str) {
            if let Ok(stmt) = self.prepare("DELETE FROM ItemTable WHERE key = ?1") {
                let _ = self.bind(stmt, 1, key);
                unsafe {
                    (self.api.step)(stmt);
                    (self.api.finalize)(stmt);
                }
            }
        }
    }

    impl Drop for Db {
        fn drop(&mut self) {
            unsafe { (self.api.close)(self.handle) };
        }
    }
}

/// Injeksi state.vscdb persis kunci Manager: oauthToken topic
/// (authState JSON + OAuthTokenInfo protobuf), userStatus,
/// cloudcode.userState, onboarding, hapus agentManagerInitState
/// basi. Kunci lain (project/workspace/settings) tidak disentuh.
fn inject_state_db(path: &Path, grant: &Grant) -> Result<(), String> {
    let conn = sqlite::Db::open(path)?;
    let current: Vec<u8> = conn
        .get("antigravityUnifiedStateSync.oauthToken")
        .and_then(|v| vault::b64_decode(&v))
        .unwrap_or_default();
    let mut topic = remove_topic_entry(&current, "oauthTokenInfoSentinelKey")?;
    topic = remove_topic_entry(&topic, "authStateWithContextSentinelKey")?;
    let project = grant
        .project_id
        .as_deref()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or("aicode-consumers");
    let auth_state = Json::Object(vec![
        ("state".into(), Json::String("signedIn".into())),
        (
            "context".into(),
            Json::Object(vec![
                ("project".into(), Json::String(project.into())),
                ("showProjectError".into(), Json::Bool(false)),
                ("errorMessage".into(), Json::String(String::new())),
                ("ineligibleMessage".into(), Json::String(String::new())),
            ]),
        ),
        (
            "token".into(),
            Json::Object(vec![
                (
                    "accessToken".into(),
                    Json::String(grant.access_token.clone()),
                ),
                (
                    "refreshToken".into(),
                    Json::String(grant.refresh_token.clone()),
                ),
                (
                    "expiry".into(),
                    Json::Number((grant.expiry_epoch * 1000).to_string()),
                ),
            ]),
        ),
    ]);
    topic.extend(topic_entry(
        "authStateWithContextSentinelKey",
        auth_state.to_string_compact().as_bytes(),
        true,
    ));
    topic.extend(topic_entry(
        "oauthTokenInfoSentinelKey",
        &oauth_info_protobuf(grant),
        false,
    ));
    let put = |key: &str, value: &str| conn.put(key, value);
    put(
        "antigravityUnifiedStateSync.oauthToken",
        &vault::b64_encode(&topic),
    )?;
    let user_status = [string_field(3, &grant.email), string_field(7, &grant.email)].concat();
    let user_entry = topic_entry("userStatusSentinelKey", &user_status, false);
    put(
        "antigravityUnifiedStateSync.userStatus",
        &vault::b64_encode(&user_entry),
    )?;
    let cloudcode = Json::Object(vec![
        ("state".into(), Json::String("signedIn".into())),
        (
            "context".into(),
            Json::Object(vec![
                (
                    "project".into(),
                    Json::String(grant.project_id.clone().unwrap_or_default()),
                ),
                ("showProjectError".into(), Json::Bool(false)),
                ("errorMessage".into(), Json::String(String::new())),
            ]),
        ),
        (
            "user".into(),
            Json::Object(vec![
                ("email".into(), Json::String(grant.email.clone())),
                ("name".into(), Json::String(grant.email.clone())),
            ]),
        ),
    ]);
    put("cloudcode.userState", &cloudcode.to_string_compact())?;
    match grant.project_id.as_deref().filter(|p| !p.trim().is_empty()) {
        Some(project_id) => {
            let payload = string_field(3, project_id);
            let entry = topic_entry("enterpriseGcpProjectId", &payload, false);
            put(
                "antigravityUnifiedStateSync.enterprisePreferences",
                &vault::b64_encode(&entry),
            )?;
        }
        None => conn.delete("antigravityUnifiedStateSync.enterprisePreferences"),
    }
    put("antigravityOnboarding", "true")?;
    put("agy.onboarding.lastLoginUsername", &grant.email)?;
    put("agy.onboarding.lastLoginIsGcpTos", "false")?;
    put("jetski.onboarding.lastLoginUsername", &grant.email)?;
    put("jetski.onboarding.lastLoginIsGcpTos", "false")?;
    conn.delete("jetskiStateSync.agentManagerInitState");
    Ok(())
}

// --- Windows Credential Manager (target Manager) ---

#[cfg(windows)]
mod credman {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
    const ERROR_NOT_FOUND: i32 = 1168;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        cred_type: u32,
        target_name: *const u16,
        comment: *const u16,
        last_written: FileTime,
        blob_size: u32,
        blob: *const u8,
        persist: u32,
        attribute_count: u32,
        attributes: *const std::ffi::c_void,
        target_alias: *const u16,
        user_name: *const u16,
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn CredReadW(
            target: *const u16,
            cred_type: u32,
            flags: u32,
            credential: *mut *mut CredentialW,
        ) -> i32;
        fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
        fn CredDeleteW(target: *const u16, cred_type: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut std::ffi::c_void);
    }

    fn wide(raw: &str) -> Vec<u16> {
        std::ffi::OsStr::new(raw)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn read(target: &str) -> Result<Option<String>, String> {
        let target_w = wide(target);
        let mut ptr_out: *mut CredentialW = ptr::null_mut();
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr_out) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NOT_FOUND) {
                return Ok(None);
            }
            return Err(format!("CredReadW {target} gagal: {err}"));
        }
        if ptr_out.is_null() {
            return Ok(None);
        }
        let result = unsafe {
            let cred = &*ptr_out;
            let bytes = if cred.blob.is_null() || cred.blob_size == 0 {
                &[][..]
            } else {
                std::slice::from_raw_parts(cred.blob, cred.blob_size as usize)
            };
            String::from_utf8(bytes.to_vec())
                .map_err(|_| format!("Kredensial {target} bukan UTF-8."))
        };
        unsafe { CredFree(ptr_out as *mut std::ffi::c_void) };
        result.map(Some)
    }

    pub fn write(target: &str, user: &str, value: &str) -> Result<(), String> {
        let target_w = wide(target);
        let user_w = wide(user);
        let secret = value.as_bytes();
        let cred = CredentialW {
            flags: 0,
            cred_type: CRED_TYPE_GENERIC,
            target_name: target_w.as_ptr(),
            comment: ptr::null(),
            last_written: FileTime { low: 0, high: 0 },
            blob_size: secret.len() as u32,
            blob: secret.as_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: ptr::null(),
            target_alias: ptr::null(),
            user_name: user_w.as_ptr(),
        };
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            return Err(format!(
                "CredWriteW {target} gagal: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn delete(target: &str) -> Result<(), String> {
        let target_w = wide(target);
        let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(ERROR_NOT_FOUND) {
                return Err(format!("CredDeleteW {target} gagal: {err}"));
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod credman {
    pub fn read(_target: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    pub fn write(_target: &str, _user: &str, _value: &str) -> Result<(), String> {
        Err("Credential Manager hanya ada di Windows.".into())
    }
    pub fn delete(_target: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Backend Credential Manager; test memakai fake in-memory supaya
/// tidak menyentuh kredensial asli mesin/CI.
pub trait CredStore {
    fn enabled(&self) -> bool {
        true
    }
    fn read(&self, target: &str) -> Result<Option<String>, String>;
    fn write(&self, target: &str, user: &str, value: &str) -> Result<(), String>;
    fn delete(&self, target: &str) -> Result<(), String>;
}

pub struct SystemCredStore;
impl CredStore for SystemCredStore {
    fn enabled(&self) -> bool {
        cfg!(windows)
    }
    fn read(&self, target: &str) -> Result<Option<String>, String> {
        credman::read(target)
    }
    fn write(&self, target: &str, user: &str, value: &str) -> Result<(), String> {
        credman::write(target, user, value)
    }
    fn delete(&self, target: &str) -> Result<(), String> {
        credman::delete(target)
    }
}

pub const KEYRING_TARGET: &str = "gemini:antigravity";
pub const KEYRING_USER: &str = "antigravity";
pub const UNIFIED_TARGET: &str = "gemini:antigravity-unified";
pub const UNIFIED_USER: &str = "antigravity-unified";

/// Baca grant aktif dari store yang pasti (keyring unified/legacy
/// lalu file jetski). Identitas antar-store beda = Err, jangan
/// snapshot campuran (pola agy-switcher).
pub fn read_active_grant(home: &Path) -> Result<Option<Grant>, String> {
    read_active_grant_with(home, &SystemCredStore)
}

pub fn read_active_grant_with(home: &Path, store: &dyn CredStore) -> Result<Option<Grant>, String> {
    let mut found: Vec<(&str, Grant)> = Vec::new();
    for (label, target) in [("unified", UNIFIED_TARGET), ("keyring", KEYRING_TARGET)] {
        if store.enabled() {
            if let Some(raw) = store.read(target)? {
                if let Some(grant) = parse_wrapper(raw.as_bytes()) {
                    if !grant.refresh_token.is_empty() {
                        found.push((label, grant));
                    }
                }
            }
        }
    }
    let jetski = home.join(".gemini").join("jetski-standalone-oauth-token");
    if let Ok(bytes) = std::fs::read(&jetski) {
        if let Some(grant) = parse_wrapper(&bytes) {
            if !grant.refresh_token.is_empty() {
                found.push(("jetski", grant));
            }
        }
    }
    let Some((_, first)) = found.first() else {
        return Ok(None);
    };
    for (label, grant) in &found[1..] {
        if !grant.email.is_empty()
            && !first.email.is_empty()
            && !grant.email.eq_ignore_ascii_case(&first.email)
        {
            return Err(format!(
                "Identitas kredensial antar-store beda ({label} vs store utama); snapshot ditolak supaya vault tidak tercampur."
            ));
        }
    }
    // Utamakan grant paling lengkap (access+email).
    let best = found
        .into_iter()
        .max_by_key(|(_, g)| (!g.access_token.is_empty()) as u8 + (!g.email.is_empty()) as u8)
        .map(|(_, g)| g);
    Ok(best)
}

/// Terapkan grant tujuan ke SEMUA store. Pemanggil wajib sudah
/// mematikan core dan menunggu exit (anti write-back); fungsi ini
/// menulis sesudah kill, lalu verifikasi baca-balik jetski +
/// keyring. Gagal di store utama = Err, spawn dibatalkan pemanggil.
pub fn apply_grant(
    home: &Path,
    data_dir: &Path,
    grant: &Grant,
    ide_version: &str,
) -> Result<ApplyReport, String> {
    apply_grant_with(home, data_dir, grant, ide_version, &SystemCredStore)
}

pub fn apply_grant_with(
    home: &Path,
    data_dir: &Path,
    grant: &Grant,
    ide_version: &str,
    store: &dyn CredStore,
) -> Result<ApplyReport, String> {
    grant.validate()?;
    let mut report = ApplyReport::default();
    let backup_dir = data_dir
        .join("credential-backup")
        .join(crate::profile::now_epoch().to_string());
    let gemini = home.join(".gemini");
    let jetski = gemini.join("jetski-standalone-oauth-token");
    let classic_dir = gemini.join("antigravity");
    let classic = classic_dir.join("antigravity-oauth-token");
    let oauth_creds = gemini.join("oauth_creds.json");
    let google_accounts = gemini.join("google_accounts.json");
    let marker = gemini.join("antigravity-unified-session");

    // Backup semua file yang akan ditimpa + nilai CredMan lama
    // (terenkripsi DPAPI di folder backup, bukan plaintext).
    for path in [&jetski, &classic, &oauth_creds, &google_accounts] {
        backup_file(path, &backup_dir, &mut report)?;
    }
    for path in app_storage_paths(home) {
        backup_file(&path, &backup_dir, &mut report)?;
    }
    let db_paths = state_db_paths(home);
    for path in &db_paths {
        backup_file(path, &backup_dir, &mut report)?;
        // Backup .vscdb.backup di samping DB seperti Manager.
        let _ = std::fs::copy(path, path.with_extension("vscdb.backup"));
    }
    if store.enabled() {
        for target in [KEYRING_TARGET, UNIFIED_TARGET] {
            if let Some(old) = store.read(target)? {
                match vault::dpapi_encrypt(old.as_bytes()) {
                    Ok(encrypted) => {
                        std::fs::create_dir_all(&backup_dir)
                            .map_err(|e| format!("Gagal membuat folder backup kredensial: {e}"))?;
                        let name = format!("credman-{}.bin", target.replace(':', "-"));
                        std::fs::write(backup_dir.join(&name), encrypted)
                            .map_err(|e| format!("Gagal backup CredMan {target}: {e}"))?;
                        report.backed_up.push(name);
                    }
                    Err(_) => report.warnings.push(format!(
                        "backup CredMan {target} dilewati: enkripsi tidak tersedia"
                    )),
                }
            }
        }
    }

    // 1) state.vscdb + onboarding app_storage.
    for path in &db_paths {
        inject_state_db(path, grant)?;
        report.written.push("state.vscdb".into());
    }
    for path in app_storage_paths(home) {
        match sync_app_storage(&path, grant) {
            Ok(()) => report.written.push("app_storage.json".into()),
            Err(e) => report.warnings.push(e),
        }
    }

    // 2) Keyring unified (2.40+ / marker / kredensial unified ada)
    //    lalu keyring legacy. Di non-Windows hanya peringatan.
    let unified_needed = version_at_least(ide_version, 2, 40)
        || marker.is_file()
        || (store.enabled() && store.read(UNIFIED_TARGET)?.is_some());
    if store.enabled() {
        if unified_needed {
            let old = store.read(UNIFIED_TARGET)?;
            let payload = unified_payload(old.as_deref(), grant)?;
            store.write(UNIFIED_TARGET, UNIFIED_USER, &payload)?;
            let back = store
                .read(UNIFIED_TARGET)?
                .ok_or("Kredensial unified hilang sesudah ditulis.")?;
            let parsed = parse_wrapper(back.as_bytes())
                .ok_or("Verifikasi kredensial unified gagal: payload tidak terbaca.")?;
            if !parsed.email.eq_ignore_ascii_case(&grant.email)
                || parsed.refresh_token != grant.refresh_token
            {
                return Err(
                    "Verifikasi kredensial unified gagal: identitas baca-balik beda.".into(),
                );
            }
            report.written.push(UNIFIED_TARGET.into());
            if !marker.is_file() {
                std::fs::create_dir_all(&gemini)
                    .map_err(|e| format!("Gagal membuat folder .gemini: {e}"))?;
                // Marker dibuat terakhir, tidak menimpa yang ada.
                match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&marker)
                {
                    Ok(_) => report.written.push("antigravity-unified-session".into()),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("Gagal membuat marker unified: {e}")),
                }
            }
        }
        let payload = String::from_utf8(wrapper_bytes(grant, false))
            .map_err(|_| "Payload keyring bukan UTF-8.".to_string())?;
        store.write(KEYRING_TARGET, KEYRING_USER, &payload)?;
        let back = store
            .read(KEYRING_TARGET)?
            .ok_or("Kredensial keyring hilang sesudah ditulis.")?;
        let parsed = parse_wrapper(back.as_bytes())
            .ok_or("Verifikasi keyring gagal: payload tidak terbaca.")?;
        if !parsed.email.eq_ignore_ascii_case(&grant.email)
            || parsed.refresh_token != grant.refresh_token
        {
            return Err("Verifikasi keyring gagal: identitas baca-balik beda.".into());
        }
        report.written.push(KEYRING_TARGET.into());
    }
    if !store.enabled() {
        let _ = unified_needed;
        report
            .warnings
            .push("Credential Manager dilewati (bukan Windows).".into());
    }

    // 3) File fallback: jetski wrapper, classic bila folder ada,
    //    oauth_creds flat, google_accounts active.
    write_atomic(&jetski, &wrapper_bytes(grant, true))?;
    report.written.push("jetski-standalone-oauth-token".into());
    if classic_dir.is_dir() {
        write_atomic(&classic, &wrapper_bytes(grant, true))?;
        report
            .written
            .push("antigravity/antigravity-oauth-token".into());
    }
    let mut creds = vec![
        (
            "access_token".to_string(),
            Json::String(grant.access_token.clone()),
        ),
        (
            "refresh_token".to_string(),
            Json::String(grant.refresh_token.clone()),
        ),
        ("token_type".to_string(), Json::String("Bearer".into())),
        (
            "expiry_date".to_string(),
            Json::Number((grant.expiry_epoch * 1000).to_string()),
        ),
    ];
    if let Some(id) = &grant.id_token {
        creds.push(("id_token".to_string(), Json::String(id.clone())));
    }
    creds.push((
        "scope".to_string(),
        Json::String(
            "https://www.googleapis.com/auth/userinfo.email openid https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.profile"
                .into(),
        ),
    ));
    write_atomic(
        &oauth_creds,
        Json::Object(creds).to_string_compact().as_bytes(),
    )?;
    report.written.push("oauth_creds.json".into());

    let mut accounts = std::fs::read_to_string(&google_accounts)
        .ok()
        .and_then(|raw| crate::storage::parse_json(&raw).ok())
        .filter(|v| matches!(v, Json::Object(_)))
        .unwrap_or_else(|| Json::Object(Vec::new()));
    json_set(&mut accounts, "active", Json::String(grant.email.clone()));
    if json_get(&accounts, "old").is_none() {
        json_set(&mut accounts, "old", Json::Array(Vec::new()));
    }
    write_atomic(&google_accounts, accounts.to_string_compact().as_bytes())?;
    report.written.push("google_accounts.json".into());

    // 4) Verifikasi baca-balik file jetski persis identitas tujuan.
    let back =
        std::fs::read(&jetski).map_err(|e| format!("Verifikasi file jetski gagal dibaca: {e}"))?;
    let parsed =
        parse_wrapper(&back).ok_or("Verifikasi file jetski gagal: wrapper tidak terbaca.")?;
    if !parsed.email.eq_ignore_ascii_case(&grant.email)
        || parsed.refresh_token != grant.refresh_token
        || parsed.access_token != grant.access_token
    {
        return Err("Verifikasi file jetski gagal: identitas baca-balik beda.".into());
    }
    Ok(report)
}

/// Kunci auth di state.vscdb yang WAJIB ikut dibersihkan saat
/// tambah akun manual. Akar bug profil 2 masuk akun utama:
/// clear lama hanya menghapus file token + CredMan, sedangkan
/// core 2.40+ membaca authState/userStatus/cloudcode dari
/// state.vscdb sebagai sumber utama sehingga tetap signed-in.
pub const STATE_DB_AUTH_KEYS: &[&str] = &[
    "antigravityUnifiedStateSync.oauthToken",
    "antigravityUnifiedStateSync.userStatus",
    "antigravityUnifiedStateSync.enterprisePreferences",
    "cloudcode.userState",
    "agy.onboarding.lastLoginUsername",
    "agy.onboarding.lastLoginIsGcpTos",
    "jetski.onboarding.lastLoginUsername",
    "jetski.onboarding.lastLoginIsGcpTos",
    "jetskiStateSync.agentManagerInitState",
];

/// Fingerprint email untuk log diagnostik tanpa menulis email
/// utuh: 8 hex pertama SHA-256 email lowercase.
pub fn email_fingerprint(email: &str) -> String {
    if email.trim().is_empty() {
        return "kosong".to_string();
    }
    crate::update::sha256_hex(email.trim().to_ascii_lowercase().as_bytes())[..8].to_string()
}

/// Diagnostik identitas aktif per store: label + fingerprint
/// email (atau "ada-tanpa-email"/"kosong"), TIDAK pernah token.
/// Dipakai log sebelum/sesudah deep-clear tambah akun manual.
pub fn active_identity_diagnostics(home: &Path) -> Vec<String> {
    active_identity_diagnostics_with(home, &SystemCredStore)
}

pub fn active_identity_diagnostics_with(home: &Path, store: &dyn CredStore) -> Vec<String> {
    let mut out = Vec::new();
    if store.enabled() {
        for (label, target) in [("unified", UNIFIED_TARGET), ("keyring", KEYRING_TARGET)] {
            match store.read(target) {
                Ok(Some(raw)) => {
                    let email = parse_wrapper(raw.as_bytes())
                        .map(|g| g.email)
                        .unwrap_or_default();
                    out.push(format!("{label}={}", email_fingerprint(&email)));
                }
                Ok(None) => out.push(format!("{label}=kosong")),
                Err(_) => out.push(format!("{label}=error-baca")),
            }
        }
    }
    let jetski = home.join(".gemini").join("jetski-standalone-oauth-token");
    match std::fs::read(&jetski) {
        Ok(bytes) => {
            let email = parse_wrapper(&bytes).map(|g| g.email).unwrap_or_default();
            out.push(format!("jetski={}", email_fingerprint(&email)));
        }
        Err(_) => out.push("jetski=kosong".to_string()),
    }
    let accounts = home.join(".gemini").join("google_accounts.json");
    let active = std::fs::read_to_string(&accounts)
        .ok()
        .and_then(|raw| crate::storage::parse_json(&raw).ok())
        .and_then(|v| json_str(&v, "active"))
        .unwrap_or_default();
    out.push(format!("google_accounts={}", email_fingerprint(&active)));
    for path in state_db_paths(home) {
        match sqlite::Db::open(&path) {
            Ok(conn) => {
                let present: Vec<&str> = STATE_DB_AUTH_KEYS
                    .iter()
                    .copied()
                    .filter(|key| conn.get(key).is_some())
                    .collect();
                out.push(format!(
                    "state.vscdb-auth-keys={}",
                    if present.is_empty() {
                        "kosong".to_string()
                    } else {
                        present.join("+")
                    }
                ));
            }
            Err(_) => out.push("state.vscdb=error-baca".to_string()),
        }
    }
    for path in app_storage_paths(home) {
        let email = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| crate::storage::parse_json(&raw).ok())
            .and_then(|v| {
                json_str(&v, "agy.onboarding.lastLoginUsername")
                    .or_else(|| json_str(&v, "jetski.onboarding.lastLoginUsername"))
            })
            .unwrap_or_default();
        out.push(format!("app_storage={}", email_fingerprint(&email)));
    }
    out
}

/// Verifikasi sesudah deep-clear: tidak ada identitas aktif yang
/// bisa membuat core signed-in akun lama. Err menyebut store yang
/// masih kotor (nama saja, tanpa nilai token/email utuh).
pub fn verify_no_active_identity(home: &Path) -> Result<Vec<String>, String> {
    verify_no_active_identity_with(home, &SystemCredStore)
}

pub fn verify_no_active_identity_with(
    home: &Path,
    store: &dyn CredStore,
) -> Result<Vec<String>, String> {
    let diagnostics = active_identity_diagnostics_with(home, store);
    let mut dirty = Vec::new();
    if let Ok(Some(grant)) = read_active_grant_with(home, store) {
        if !grant.refresh_token.is_empty() {
            dirty.push(format!("grant-aktif={}", email_fingerprint(&grant.email)));
        }
    }
    for path in [
        home.join(".gemini").join("jetski-standalone-oauth-token"),
        home.join(".gemini")
            .join("antigravity")
            .join("antigravity-oauth-token"),
        home.join(".gemini").join("oauth_creds.json"),
        home.join(".gemini").join("google_accounts.json"),
    ] {
        if path.is_file() {
            dirty.push(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    for path in state_db_paths(home) {
        let conn = sqlite::Db::open(&path)?;
        for key in STATE_DB_AUTH_KEYS {
            if conn.get(key).is_some() {
                dirty.push(format!("state.vscdb:{key}"));
            }
        }
    }
    for path in app_storage_paths(home) {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(value) = crate::storage::parse_json(&raw) {
                for key in [
                    "agy.onboarding.lastLoginUsername",
                    "jetski.onboarding.lastLoginUsername",
                ] {
                    if json_str(&value, key).is_some() {
                        dirty.push(format!("app_storage:{key}"));
                    }
                }
            }
        }
    }
    if dirty.is_empty() {
        Ok(diagnostics)
    } else {
        Err(format!(
            "deep-clear belum bersih, identitas akun lama masih ada di: {} (diagnostik: {})",
            dirty.join(", "),
            diagnostics.join(", ")
        ))
    }
}

fn clear_state_db_auth(path: &Path, report: &mut ApplyReport) -> Result<(), String> {
    let conn = sqlite::Db::open(path)?;
    for key in STATE_DB_AUTH_KEYS {
        if conn.get(key).is_some() {
            conn.delete(key);
            report.written.push(format!("hapus state.vscdb:{key}"));
        }
    }
    for key in STATE_DB_AUTH_KEYS {
        if conn.get(key).is_some() {
            return Err(format!(
                "Kunci auth state.vscdb {key} masih ada sesudah dihapus."
            ));
        }
    }
    Ok(())
}

fn clear_app_storage_identity(path: &Path, report: &mut ApplyReport) -> Result<(), String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("Gagal membaca app_storage.json: {e}"))?;
    let mut root = crate::storage::parse_json(&raw)
        .map_err(|e| format!("app_storage.json bukan JSON valid: {e}"))?;
    if !matches!(root, Json::Object(_)) {
        return Err("app_storage.json bukan objek JSON.".into());
    }
    for key in [
        "agy.onboarding.lastLoginUsername",
        "agy.onboarding.lastLoginIsGcpTos",
        "jetski.onboarding.lastLoginUsername",
        "jetski.onboarding.lastLoginIsGcpTos",
    ] {
        if json_get(&root, key).is_some() {
            json_remove(&mut root, key);
            report.written.push(format!("hapus app_storage:{key}"));
        }
    }
    write_atomic(path, root.to_string_compact().as_bytes())
}

/// Hapus kredensial aktif semua store (akun baru wajib layar
/// login): CredMan legacy+unified, file token, kunci auth
/// state.vscdb/app_storage ditangani deep-clear pemanggil untuk
/// storage; di sini store kredensial persis saja. Backup dulu.
pub fn clear_credential_stores(home: &Path, data_dir: &Path) -> Result<ApplyReport, String> {
    clear_credential_stores_with(home, data_dir, &SystemCredStore)
}

pub fn clear_credential_stores_with(
    home: &Path,
    data_dir: &Path,
    store: &dyn CredStore,
) -> Result<ApplyReport, String> {
    let mut report = ApplyReport::default();
    let backup_dir = data_dir
        .join("credential-backup")
        .join(format!("clear-{}", crate::profile::now_epoch()));
    let gemini = home.join(".gemini");
    // Backup state.vscdb/app_storage sebelum kunci auth dihapus
    // (project/workspace/settings di dalamnya tidak disentuh).
    for path in state_db_paths(home) {
        backup_file(&path, &backup_dir, &mut report)?;
        let _ = std::fs::copy(&path, path.with_extension("vscdb.backup"));
    }
    for path in app_storage_paths(home) {
        backup_file(&path, &backup_dir, &mut report)?;
    }
    for path in [
        gemini.join("jetski-standalone-oauth-token"),
        gemini.join("antigravity").join("antigravity-oauth-token"),
        gemini.join("oauth_creds.json"),
        gemini.join("google_accounts.json"),
        gemini.join("antigravity-unified-session"),
    ] {
        backup_file(&path, &backup_dir, &mut report)?;
        match std::fs::remove_file(&path) {
            Ok(()) => report.written.push(format!(
                "hapus {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Gagal menghapus {}: {e}", path.display())),
        }
    }
    if store.enabled() {
        for target in [KEYRING_TARGET, UNIFIED_TARGET] {
            if let Some(old) = store.read(target)? {
                if let Ok(encrypted) = vault::dpapi_encrypt(old.as_bytes()) {
                    std::fs::create_dir_all(&backup_dir)
                        .map_err(|e| format!("Gagal membuat folder backup kredensial: {e}"))?;
                    let name = format!("credman-{}.bin", target.replace(':', "-"));
                    std::fs::write(backup_dir.join(&name), encrypted)
                        .map_err(|e| format!("Gagal backup CredMan {target}: {e}"))?;
                    report.backed_up.push(name);
                }
            }
            store.delete(target)?;
            report.written.push(format!("hapus {target}"));
        }
    }
    // Store utama core 2.40+: kunci auth state.vscdb + identitas
    // onboarding app_storage.json. Tanpa ini profil baru tetap
    // signed-in akun utama walau file token sudah dihapus.
    for path in state_db_paths(home) {
        clear_state_db_auth(&path, &mut report)?;
    }
    for path in app_storage_paths(home) {
        clear_app_storage_identity(&path, &mut report)?;
    }
    // Verifikasi baca-balik: spawn core hanya boleh bila bersih.
    let diagnostics = verify_no_active_identity_with(home, store)?;
    report
        .written
        .push(format!("verifikasi-kosong[{}]", diagnostics.join(", ")));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeCredStore {
        map: std::sync::Mutex<std::collections::HashMap<String, String>>,
    }
    impl CredStore for FakeCredStore {
        fn read(&self, target: &str) -> Result<Option<String>, String> {
            Ok(self.map.lock().unwrap().get(target).cloned())
        }
        fn write(&self, target: &str, _user: &str, value: &str) -> Result<(), String> {
            self.map
                .lock()
                .unwrap()
                .insert(target.to_string(), value.to_string());
            Ok(())
        }
        fn delete(&self, target: &str) -> Result<(), String> {
            self.map.lock().unwrap().remove(target);
            Ok(())
        }
    }

    fn dummy_grant(email: &str) -> Grant {
        Grant {
            email: email.into(),
            access_token: "dummy-access".into(),
            refresh_token: "1//dummy-refresh".into(),
            id_token: Some("dummy-id".into()),
            expiry_epoch: 1_800_000_000,
            project_id: None,
        }
    }

    fn temp_base(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "rustivity-credstore-{tag}-{}-{}",
            std::process::id(),
            crate::profile::now_epoch()
        ))
    }

    #[test]
    fn wrapper_format_and_roundtrip() {
        let grant = dummy_grant("satu@example.com");
        let bytes = wrapper_bytes(&grant, true);
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"token\""));
        assert!(text.contains("\"auth_method\":\"consumer\""));
        assert!(text.contains("\"id_token_email\":\"satu@example.com\""));
        assert!(text.contains("\"expires_in\":3599"));
        assert!(text.contains(".000000Z"));
        let parsed = parse_wrapper(&bytes).unwrap();
        assert_eq!(parsed.email, grant.email);
        assert_eq!(parsed.access_token, grant.access_token);
        assert_eq!(parsed.refresh_token, grant.refresh_token);
        assert_eq!(parsed.expiry_epoch, grant.expiry_epoch);
        // Flat lama bukan wrapper: ditolak, bukan ditebak.
        assert!(parse_wrapper(br#"{"access_token":"x","refresh_token":"1//y"}"#).is_none());
    }

    #[test]
    fn unified_payload_preserves_unknown_fields() {
        let old = r#"{"auth_method":"consumer","unified":true,"custom_field":"keep","token":{"access_token":"old","refresh_token":"1//old","extra":"keep2"},"id_token_email":"lama@example.com","id_token":"old-id"}"#;
        let grant = dummy_grant("baru@example.com");
        let out = unified_payload(Some(old), &grant).unwrap();
        assert!(out.contains("\"custom_field\":\"keep\""));
        assert!(out.contains("\"extra\":\"keep2\""));
        let parsed = parse_wrapper(out.as_bytes()).unwrap();
        assert_eq!(parsed.email, "baru@example.com");
        assert_eq!(parsed.refresh_token, grant.refresh_token);
        // Template baru bila belum ada.
        let fresh = unified_payload(None, &grant).unwrap();
        assert!(fresh.contains("\"unified\":true"));
        assert_eq!(
            parse_wrapper(fresh.as_bytes()).unwrap().email,
            "baru@example.com"
        );
    }

    #[test]
    fn expiry_rfc3339_roundtrip() {
        for epoch in [0, 1_800_000_000, 1_767_225_600] {
            assert_eq!(
                parse_expiry_epoch(&rfc3339_micros(epoch)),
                Some(epoch),
                "{epoch}"
            );
        }
        assert_eq!(
            parse_expiry_epoch("2026-12-22T17:11:03.883Z"),
            parse_expiry_epoch("2026-12-23T00:11:03+07:00")
        );
        assert_eq!(parse_expiry_epoch("1800000000000"), Some(1_800_000_000));
    }

    #[test]
    fn apply_grant_writes_all_file_stores_and_state_db() {
        let base = temp_base("apply");
        let home = base.join("home");
        let data = base.join("data");
        // Store lama akun A + project/workspace yang tidak boleh disentuh.
        let gemini = home.join(".gemini");
        std::fs::create_dir_all(gemini.join("antigravity").join("brain")).unwrap();
        std::fs::write(
            gemini.join("antigravity").join("brain").join("chat.md"),
            b"keep",
        )
        .unwrap();
        std::fs::write(
            gemini.join("jetski-standalone-oauth-token"),
            wrapper_bytes(&dummy_grant("lama@example.com"), true),
        )
        .unwrap();
        let roaming = home.join("AppData").join("Roaming").join("Antigravity");
        std::fs::create_dir_all(roaming.join("User").join("globalStorage")).unwrap();
        std::fs::write(
            roaming.join("app_storage.json"),
            r#"{"projects.list":"keep","agy.onboarding.lastLoginUsername":"lama@example.com"}"#,
        )
        .unwrap();
        let db_path = roaming
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        {
            let conn = sqlite::Db::open(&db_path).unwrap();
            conn.exec("CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT)")
                .unwrap();
            conn.put("workbench.projects", "keep").unwrap();
            conn.put("jetskiStateSync.agentManagerInitState", "stale")
                .unwrap();
        }
        let grant = dummy_grant("baru@example.com");
        let fake = FakeCredStore::default();
        fake.write(
            UNIFIED_TARGET,
            UNIFIED_USER,
            r#"{"auth_method":"consumer","unified":true,"custom":"keep","token":{},"id_token_email":"lama@example.com"}"#,
        )
        .unwrap();
        let report = apply_grant_with(&home, &data, &grant, "2.42.0", &fake).unwrap();
        // Keyring legacy + unified fake terisi identitas baru,
        // field asing unified dipertahankan, marker dibuat.
        for target in [KEYRING_TARGET, UNIFIED_TARGET] {
            let raw = fake.read(target).unwrap().unwrap();
            assert_eq!(
                parse_wrapper(raw.as_bytes()).unwrap().email,
                "baru@example.com",
                "{target}"
            );
            assert!(report.written.iter().any(|w| w == target));
        }
        assert!(fake
            .read(UNIFIED_TARGET)
            .unwrap()
            .unwrap()
            .contains("\"custom\":\"keep\""));
        assert!(home.join(".gemini/antigravity-unified-session").is_file());
        for name in [
            "state.vscdb",
            "app_storage.json",
            "jetski-standalone-oauth-token",
            "antigravity/antigravity-oauth-token",
            "oauth_creds.json",
            "google_accounts.json",
        ] {
            assert!(
                report.written.iter().any(|w| w == name),
                "{name}: {report:?}"
            );
        }
        assert!(!report.backed_up.is_empty());
        // Identitas semua file = akun baru.
        let active = read_active_grant_with(&home, &fake).unwrap().unwrap();
        assert_eq!(active.email, "baru@example.com");
        let creds = std::fs::read_to_string(gemini.join("oauth_creds.json")).unwrap();
        assert!(creds.contains("\"expiry_date\":1800000000000"));
        let accounts = std::fs::read_to_string(gemini.join("google_accounts.json")).unwrap();
        assert!(accounts.contains("\"active\":\"baru@example.com\""));
        let app_storage = std::fs::read_to_string(roaming.join("app_storage.json")).unwrap();
        assert!(app_storage.contains("projects.list"));
        assert!(app_storage.contains("baru@example.com"));
        // state.vscdb: kunci auth baru, project utuh, state basi hilang.
        let conn = sqlite::Db::open(&db_path).unwrap();
        let get = |key: &str| -> Option<String> { conn.get(key) };
        assert_eq!(get("workbench.projects").as_deref(), Some("keep"));
        assert!(get("jetskiStateSync.agentManagerInitState").is_none());
        assert_eq!(
            get("agy.onboarding.lastLoginUsername").as_deref(),
            Some("baru@example.com")
        );
        let cloudcode = get("cloudcode.userState").unwrap();
        assert!(cloudcode.contains("baru@example.com"));
        let topic_b64 = get("antigravityUnifiedStateSync.oauthToken").unwrap();
        let topic = vault::b64_decode(&topic_b64).unwrap();
        let topic_text = String::from_utf8_lossy(&topic);
        assert!(topic_text.contains("authStateWithContextSentinelKey"));
        assert!(topic_text.contains("oauthTokenInfoSentinelKey"));
        assert!(topic_text.contains("signedIn"));
        assert!(db_path.with_extension("vscdb.backup").exists());
        // Chat/project tidak disentuh.
        assert_eq!(
            std::fs::read(gemini.join("antigravity").join("brain").join("chat.md")).unwrap(),
            b"keep"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn switch_two_accounts_roundtrip_dummy() {
        let base = temp_base("two-accounts");
        let home = base.join("home");
        let data = base.join("data");
        std::fs::create_dir_all(home.join(".gemini").join("antigravity")).unwrap();
        let fake = FakeCredStore::default();
        let mut a = dummy_grant("satu@example.com");
        a.refresh_token = "1//dummy-satu".into();
        let mut b = dummy_grant("dua@example.com");
        b.refresh_token = "1//dummy-dua".into();
        for grant in [&a, &b, &a] {
            apply_grant_with(&home, &data, grant, "2.42.0", &fake).unwrap();
            let active = read_active_grant_with(&home, &fake).unwrap().unwrap();
            assert_eq!(active.email, grant.email);
            assert_eq!(active.refresh_token, grant.refresh_token);
            let accounts =
                std::fs::read_to_string(home.join(".gemini/google_accounts.json")).unwrap();
            assert!(accounts.contains(&grant.email));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn add_manual_dummy_two_accounts_deep_clear_all_stores() {
        // Dummy dua akun: A aktif di SEMUA store -> deep-clear
        // tambah akun manual -> identitas kosong terverifikasi ->
        // login B -> semua store B, project/chat utuh.
        let base = temp_base("add-manual-two");
        let home = base.join("home");
        let data = base.join("data");
        let gemini = home.join(".gemini");
        std::fs::create_dir_all(gemini.join("antigravity").join("brain")).unwrap();
        std::fs::write(
            gemini.join("antigravity").join("brain").join("chat.md"),
            b"keep",
        )
        .unwrap();
        let roaming = home.join("AppData").join("Roaming").join("Antigravity");
        std::fs::create_dir_all(roaming.join("User").join("globalStorage")).unwrap();
        std::fs::write(
            roaming.join("app_storage.json"),
            r#"{"projects.list":"keep"}"#,
        )
        .unwrap();
        let db_path = roaming
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        {
            let conn = sqlite::Db::open(&db_path).unwrap();
            conn.exec("CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT)")
                .unwrap();
            conn.put("workbench.projects", "keep").unwrap();
        }
        let fake = FakeCredStore::default();
        let a = dummy_grant("utama@example.com");
        apply_grant_with(&home, &data, &a, "2.42.0", &fake).unwrap();
        assert_eq!(
            read_active_grant_with(&home, &fake).unwrap().unwrap().email,
            "utama@example.com"
        );
        let before = active_identity_diagnostics_with(&home, &fake).join(", ");
        assert!(
            before.contains(&email_fingerprint("utama@example.com")),
            "{before}"
        );
        assert!(
            !before.contains("utama@example.com"),
            "email utuh tidak di-log: {before}"
        );

        let report = clear_credential_stores_with(&home, &data, &fake).unwrap();
        assert!(
            report
                .written
                .iter()
                .any(|w| w.contains("state.vscdb:antigravityUnifiedStateSync.oauthToken")),
            "{report:?}"
        );
        assert!(report
            .written
            .iter()
            .any(|w| w.starts_with("verifikasi-kosong")));
        assert!(read_active_grant_with(&home, &fake).unwrap().is_none());
        assert!(verify_no_active_identity_with(&home, &fake).is_ok());
        {
            let conn = sqlite::Db::open(&db_path).unwrap();
            assert_eq!(conn.get("workbench.projects").as_deref(), Some("keep"));
            for key in STATE_DB_AUTH_KEYS {
                assert!(conn.get(key).is_none(), "{key} harus kosong");
            }
        }
        let app_storage = std::fs::read_to_string(roaming.join("app_storage.json")).unwrap();
        assert!(app_storage.contains("projects.list"));
        assert!(!app_storage.contains("utama@example.com"));

        // Login akun B sesudah Welcome: grant B masuk semua store.
        let b = dummy_grant("kedua@example.com");
        apply_grant_with(&home, &data, &b, "2.42.0", &fake).unwrap();
        let active = read_active_grant_with(&home, &fake).unwrap().unwrap();
        assert_eq!(active.email, "kedua@example.com");
        assert_ne!(active.email, a.email);
        assert_eq!(
            std::fs::read(gemini.join("antigravity").join("brain").join("chat.md")).unwrap(),
            b"keep"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn version_gate_unified() {
        assert!(version_at_least("2.42.0.0", 2, 40));
        assert!(version_at_least("2.40.1", 2, 40));
        assert!(!version_at_least("2.39.9", 2, 40));
        assert!(!version_at_least("", 2, 40));
    }
}
