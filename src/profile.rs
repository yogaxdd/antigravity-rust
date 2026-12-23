//! Profil akun untuk fast switch (v0.2).
//!
//! - Profil default "Akun utama": perilaku lama persis — HOME/USERPROFILE
//!   asli, `--app_data_dir antigravity`, login+data Antigravity resmi kebawa.
//! - Profil tambahan: home sendiri di
//!   `%LOCALAPPDATA%\AgyHost\profiles\<slug>\home`. Core di-spawn dengan
//!   env HOME+USERPROFILE menunjuk ke sana, jadi state+token core
//!   (`$HOME/.gemini/...`, termasuk `jetski-standalone-oauth-token`)
//!   terisolasi per profil.
//!
//! Host TIDAK pernah membaca/menyalin/mencatat isi token. Yang disimpan
//! host hanya metadata profil di `profiles.json` (nama, slug, waktu).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_SLUG: &str = "default";
pub const DEFAULT_NAME: &str = "Akun utama";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub slug: String,
    pub name: String,
    /// Email akun (dari import JSON / token core), tampil di
    /// account manager. Kosong bila belum diketahui.
    pub email: String,
    pub created_at: u64,
    pub last_used_at: u64,
}

impl Profile {
    pub fn is_default(&self) -> bool {
        self.slug == DEFAULT_SLUG
    }
}

/// Status login profil untuk account manager, dideteksi HANYA dari
/// metadata file token core (keberadaan + ukuran). Isi token tidak
/// pernah dibaca/di-parse/dicatat host — token tetap milik core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStatus {
    /// File token ada dan tidak kosong: core pernah login di profil ini.
    LoggedIn,
    /// File token tidak ada/kosong: profil baru, akan muncul layar login.
    NotLoggedIn,
    /// Metadata tidak bisa dibaca (izin/path aneh): jangan mengklaim.
    Unknown,
}

impl LoginStatus {
    pub fn label(self) -> &'static str {
        match self {
            LoginStatus::LoggedIn => "Sudah login",
            LoginStatus::NotLoggedIn => "Belum login",
            LoginStatus::Unknown => "Status login tidak diketahui",
        }
    }
}

/// Path file token core untuk profil. Default = home asli user
/// (`<home>/.gemini/jetski-standalone-oauth-token`, sama seperti app
/// resmi); tambahan = home profilnya. None bila home asli tidak
/// diketahui (default tanpa USERPROFILE/HOME).
pub fn token_file_path(data_dir: &Path, slug: &str, real_home: Option<&Path>) -> Option<PathBuf> {
    let home = match profile_home(data_dir, slug) {
        Some(home) => home,
        None => real_home?.to_path_buf(),
    };
    Some(home.join(".gemini").join("jetski-standalone-oauth-token"))
}

/// Kandidat path file token core untuk satu profil. Profil tambahan:
/// satu path di home profilnya. Akun utama: core/app resmi versi
/// berbeda menyimpan token di subfolder .gemini yang berbeda
/// (root .gemini, antigravity, antigravity-app) atau AppData
/// Roaming\\Antigravity — screenshot LOQ menunjukkan Akun utama
/// "Belum login" padahal sudah login karena hanya satu kandidat
/// yang dicek. Semua hanya metadata, isi tidak pernah dibaca.
pub fn token_file_candidates(
    data_dir: &Path,
    slug: &str,
    real_home: Option<&Path>,
) -> Vec<PathBuf> {
    if let Some(home) = profile_home(data_dir, slug) {
        return vec![home.join(".gemini").join("jetski-standalone-oauth-token")];
    }
    let Some(home) = real_home else {
        return Vec::new();
    };
    let name = "jetski-standalone-oauth-token";
    vec![
        home.join(".gemini").join(name),
        home.join(".gemini").join("antigravity").join(name),
        home.join(".gemini").join("antigravity-app").join(name),
        home.join("AppData")
            .join("Roaming")
            .join("Antigravity")
            .join(name),
        home.join("AppData")
            .join("Roaming")
            .join("Antigravity")
            .join(".gemini")
            .join(name),
        home.join("AppData")
            .join("Local")
            .join("Antigravity")
            .join(name),
        home.join("AppData")
            .join("Local")
            .join("Antigravity")
            .join(".gemini")
            .join(name),
    ]
}

/// Status login dari beberapa kandidat: satu saja ada+tidak kosong
/// = Sudah login. Semua tidak ada = Belum login. Kandidat kosong
/// (home tidak diketahui) = Unknown, jangan mengklaim.
pub fn login_status_candidates(candidates: &[PathBuf]) -> LoginStatus {
    if candidates.is_empty() {
        return LoginStatus::Unknown;
    }
    let mut saw_unknown = false;
    for path in candidates {
        match login_status(Some(path)) {
            LoginStatus::LoggedIn => return LoginStatus::LoggedIn,
            LoginStatus::Unknown => saw_unknown = true,
            LoginStatus::NotLoggedIn => {}
        }
    }
    if saw_unknown {
        LoginStatus::Unknown
    } else {
        LoginStatus::NotLoggedIn
    }
}

/// Status login satu profil. Profil tambahan: home-nya diketahui
/// persis, token tidak ada = Belum login. Akun utama: lokasi token
/// core/app resmi bisa di luar kandidat yang kita tahu (core bisa
/// signed_in lewat jalur lain), jadi tidak ketemu = Unknown,
/// BUKAN "Belum login" (badge bohong di screenshot LOQ).
#[allow(dead_code)] // jalur lama pra token-swap, dipertahankan buat test kandidat
pub fn login_status_for(data_dir: &Path, slug: &str, real_home: Option<&Path>) -> LoginStatus {
    let status = login_status_candidates(&token_file_candidates(data_dir, slug, real_home));
    if slug == DEFAULT_SLUG && status == LoginStatus::NotLoggedIn {
        LoginStatus::Unknown
    } else {
        status
    }
}

/// Status login dari metadata file token saja (exists + len > 0).
/// SENGAJA tidak membuka file: isi token bukan urusan host.
pub fn login_status(token_path: Option<&Path>) -> LoginStatus {
    let Some(path) = token_path else {
        return LoginStatus::Unknown;
    };
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() > 0 => LoginStatus::LoggedIn,
        Ok(_) => LoginStatus::NotLoggedIn,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => LoginStatus::NotLoggedIn,
        Err(_) => LoginStatus::Unknown,
    }
}

/// Satu kartu akun untuk pemilih/tray account manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountCard {
    pub profile: Profile,
    /// Profil yang sedang aktif/dipilih host sekarang.
    pub is_current: bool,
    /// Profil terakhir dipakai (dari profiles.json).
    pub is_last: bool,
    pub login: LoginStatus,
    /// Email sama dengan akun lain: jangan klaim akun berbeda.
    pub duplicate_email: bool,
}

/// Daftar kartu akun: default pertama, lalu tambahan urut nama,
/// lengkap status aktif/terakhir/login (metadata token saja).
pub fn account_cards(
    store: &ProfileStore,
    current_slug: &str,
    data_dir: &Path,
    real_home: Option<&Path>,
) -> Vec<AccountCard> {
    let profiles = store.all_profiles();
    profiles
        .iter()
        .cloned()
        .map(|profile| {
            let duplicate_email = !profile.email.is_empty()
                && profiles.iter().any(|other| {
                    other.slug != profile.slug && other.email.eq_ignore_ascii_case(&profile.email)
                });
            // Token-swap v0.4.1: badge dari vault akun / token aktif
            // yang terikat akun current, bukan home terisolasi lama.
            let login = if crate::vault::vault_exists(data_dir, &profile.slug)
                || (profile.slug == current_slug
                    && real_home
                        .map(crate::vault::active_token_exists)
                        .unwrap_or(false))
            {
                LoginStatus::LoggedIn
            } else {
                LoginStatus::NotLoggedIn
            };
            AccountCard {
                is_current: profile.slug == current_slug,
                is_last: profile.slug == store.last_profile,
                profile,
                login,
                duplicate_email,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileStore {
    /// Profil tambahan saja; default selalu implisit, tidak disimpan.
    pub profiles: Vec<Profile>,
    pub last_profile: String,
    pub default_email: String,
    /// Slug yang sengaja dihapus user. Merge save/load dan
    /// rekonsiliasi vault menghormatinya, jadi kartu terhapus tidak
    /// bangkit lagi, tapi kartu manual tidak hilang tertimpa store basi.
    pub deleted_slugs: Vec<String>,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            last_profile: DEFAULT_SLUG.to_string(),
            default_email: String::new(),
            deleted_slugs: Vec::new(),
        }
    }
}

pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Nama tampil -> slug aman untuk path: huruf kecil ASCII, angka, `-`.
/// Spasi/simbol jadi `-`, run `-` diringkas, ujung dipotong, maks 40 char.
/// Hasil kosong / "default" / nama Windows terlarang = ditolak pemanggil.
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true; // sekaligus memotong dash di awal
    for ch in name.trim().chars() {
        let mapped = match ch {
            'a'..='z' | '0'..='9' => Some(ch),
            'A'..='Z' => Some(ch.to_ascii_lowercase()),
            _ => None,
        };
        match mapped {
            Some(c) => {
                slug.push(c);
                last_dash = false;
            }
            None => {
                if !last_dash {
                    slug.push('-');
                    last_dash = true;
                }
            }
        }
        if slug.len() >= 40 {
            break;
        }
    }
    slug.trim_end_matches('-').to_string()
}

/// Slug valid = hasil slugify yang stabil, bukan default, bukan nama
/// device Windows, dan tidak mengandung traversal apa pun.
pub fn validate_slug(slug: &str) -> Result<(), String> {
    if slug.is_empty() {
        return Err("Nama profil tidak menghasilkan slug yang valid. Pakai huruf/angka.".into());
    }
    if slug == DEFAULT_SLUG {
        return Err("Nama profil tidak boleh \"default\" (itu profil Akun utama).".into());
    }
    if slugify(slug) != slug {
        return Err(format!("Slug profil tidak aman: {slug}"));
    }
    const RESERVED: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
        "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    if RESERVED.contains(&slug) {
        return Err(format!("Nama profil \"{slug}\" terlarang di Windows."));
    }
    Ok(())
}

pub fn validate_display_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Nama profil kosong.".into());
    }
    if trimmed.chars().count() > 60 {
        return Err("Nama profil kepanjangan (maks 60 karakter).".into());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("Nama profil mengandung karakter kontrol.".into());
    }
    Ok(trimmed.to_string())
}

/// Folder root profil tambahan: <data_dir>/profiles
pub fn profiles_root(data_dir: &Path) -> PathBuf {
    data_dir.join("profiles")
}

/// Home profil tambahan: <data_dir>/profiles/<slug>/home.
/// None untuk default (pakai home asli, jangan diubah).
pub fn profile_home(data_dir: &Path, slug: &str) -> Option<PathBuf> {
    if slug == DEFAULT_SLUG {
        None
    } else {
        Some(profiles_root(data_dir).join(slug).join("home"))
    }
}

/// --app_data_dir core per profil. Default = base persis ("antigravity",
/// data resmi tidak berubah). Tambahan = "<base>-<slug>" supaya state
/// core terpisah walau resolusi home core mengabaikan env (known folder
/// Windows): tes LOQ v0.2.7 menunjukkan akun kedua masih membaca state
/// akun pertama hanya dengan override HOME+USERPROFILE.
pub fn app_data_dir_for(base: &str, slug: &str) -> String {
    if slug == DEFAULT_SLUG {
        base.to_string()
    } else {
        format!("{base}-{slug}")
    }
}

/// Folder-folder profil tambahan yang harus dibuat host sebelum spawn
/// (home + AppData Roaming/Local + Temp di dalam home profil).
/// Kosong untuk default.
pub fn profile_dirs(data_dir: &Path, slug: &str) -> Vec<PathBuf> {
    match profile_home(data_dir, slug) {
        None => Vec::new(),
        Some(home) => vec![
            home.clone(),
            home.join("AppData").join("Roaming"),
            home.join("AppData").join("Local"),
            home.join("AppData").join("Local").join("Temp"),
        ],
    }
}

/// Env isolasi yang harus dipasang ke proses core.
/// Default = kosong (warisi env asli persis seperti v0.1).
/// Tambahan = semua jalur home/appdata/temp menunjuk ke home profil:
/// core Go di Windows bisa membaca known folders / env lain selain
/// USERPROFILE, jadi semuanya dialihkan, bukan cuma HOME+USERPROFILE.
pub fn home_env(data_dir: &Path, slug: &str) -> Vec<(&'static str, String)> {
    let Some(home) = profile_home(data_dir, slug) else {
        return Vec::new();
    };
    let home_str = home.to_string_lossy().into_owned();
    // HOMEDRIVE+HOMEPATH: turunan home profil (mis. "C:" + "\Users\...").
    let (drive, path) = match home_str.find(':') {
        Some(1) => (home_str[..2].to_string(), home_str[2..].to_string()),
        _ => (String::new(), home_str.clone()),
    };
    let roaming = home.join("AppData").join("Roaming");
    let local = home.join("AppData").join("Local");
    let temp = local.join("Temp");
    vec![
        ("HOME", home_str.clone()),
        ("USERPROFILE", home_str),
        ("HOMEDRIVE", drive),
        ("HOMEPATH", path),
        ("APPDATA", roaming.to_string_lossy().into_owned()),
        ("LOCALAPPDATA", local.to_string_lossy().into_owned()),
        ("TEMP", temp.to_string_lossy().into_owned()),
        ("TMP", temp.to_string_lossy().into_owned()),
    ]
}

pub fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("profiles.json")
}

fn json_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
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

pub fn store_to_json(store: &ProfileStore) -> String {
    let mut out = String::from("{\n  \"last_profile\": \"");
    out.push_str(&json_escape(&store.last_profile));
    out.push_str("\",\n  \"default_email\": \"");
    out.push_str(&json_escape(&store.default_email));
    out.push_str("\",\n  \"profiles\": [");
    for (i, p) in store.profiles.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\"slug\": \"{}\", \"name\": \"{}\", \"email\": \"{}\", \"created_at\": {}, \"last_used_at\": {}}}",
            json_escape(&p.slug),
            json_escape(&p.name),
            json_escape(&p.email),
            p.created_at,
            p.last_used_at
        ));
    }
    if !store.profiles.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n  \"deleted_slugs\": [");
    for (i, slug) in store.deleted_slugs.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("\"{}\"", json_escape(slug)));
    }
    out.push_str("]\n}\n");
    out
}

/// Parser kecil khusus format yang kita tulis sendiri (tanpa crate JSON).
/// Toleran terhadap spasi/urutan field; field asing diabaikan. Entri
/// dengan slug tidak valid dibuang, bukan membuat host gagal start.
pub fn store_from_json(raw: &str) -> ProfileStore {
    let mut store = ProfileStore::default();
    if let Some(email) = extract_string_field(raw, "default_email") {
        store.default_email = email;
    }
    if let Some(last) = extract_string_field(raw, "last_profile") {
        if last == DEFAULT_SLUG || validate_slug(&last).is_ok() {
            store.last_profile = last;
        }
    }
    // Setiap objek profil dikenali dari field "slug"-nya; field lain
    // dibaca dari potongan teks sampai objek berikutnya.
    let mut search_from = 0usize;
    while let Some(rel) = raw[search_from..].find("\"slug\"") {
        let start = search_from + rel;
        let next = raw[start + 6..]
            .find("\"slug\"")
            .map(|n| start + 6 + n)
            .unwrap_or(raw.len());
        let chunk = &raw[start..next];
        search_from = next;
        let Some(slug) = extract_string_field(chunk, "slug") else {
            continue;
        };
        if validate_slug(&slug).is_err() {
            continue;
        }
        if store.profiles.iter().any(|p| p.slug == slug) {
            continue;
        }
        let name = extract_string_field(chunk, "name")
            .and_then(|n| validate_display_name(&n).ok())
            .unwrap_or_else(|| slug.clone());
        store.profiles.push(Profile {
            slug,
            name,
            email: extract_string_field(chunk, "email").unwrap_or_default(),
            created_at: extract_u64_field(chunk, "created_at").unwrap_or(0),
            last_used_at: extract_u64_field(chunk, "last_used_at").unwrap_or(0),
        });
    }
    if let Some(start) = raw.find("\"deleted_slugs\"") {
        let tail = &raw[start..];
        if let Some(open) = tail.find('[') {
            if let Some(close) = tail[open..].find(']') {
                for part in tail[open + 1..open + close].split(',') {
                    let slug = part.trim().trim_matches('"').to_string();
                    if validate_slug(&slug).is_ok() && !store.deleted_slugs.contains(&slug) {
                        store.deleted_slugs.push(slug);
                    }
                }
            }
        }
    }
    store
        .profiles
        .retain(|p| !store.deleted_slugs.contains(&p.slug));
    // last_profile menunjuk profil yang sudah tidak ada -> balik default.
    if store.last_profile != DEFAULT_SLUG
        && !store.profiles.iter().any(|p| p.slug == store.last_profile)
    {
        store.last_profile = DEFAULT_SLUG.to_string();
    }
    store
}

fn extract_string_field(raw: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let start = raw.find(&needle)? + needle.len();
    let rest = raw[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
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
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000c}'),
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
    None
}

fn extract_u64_field(raw: &str, field: &str) -> Option<u64> {
    let needle = format!("\"{field}\"");
    let start = raw.find(&needle)? + needle.len();
    let rest = raw[start..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn store_backup_path(data_dir: &Path) -> PathBuf {
    data_dir.join("profiles.json.bak")
}

/// Gabung dua store tanpa menghilangkan kartu manual: profil di
/// disk yang tidak ada di memori (store basi instance lama / save
/// sebelumnya) dipertahankan, kecuali slug tombstone terhapus.
/// Field profil memori menang; email kosong diisi dari disk.
pub fn merge_store(memory: &ProfileStore, disk: &ProfileStore) -> ProfileStore {
    let mut merged = memory.clone();
    for slug in &disk.deleted_slugs {
        if !merged.deleted_slugs.contains(slug) {
            merged.deleted_slugs.push(slug.clone());
        }
    }
    merged
        .profiles
        .retain(|p| !merged.deleted_slugs.contains(&p.slug));
    for disk_profile in &disk.profiles {
        if merged.deleted_slugs.contains(&disk_profile.slug) {
            continue;
        }
        match merged
            .profiles
            .iter_mut()
            .find(|p| p.slug == disk_profile.slug)
        {
            Some(existing) => {
                if existing.email.is_empty() {
                    existing.email = disk_profile.email.clone();
                }
                if existing.created_at == 0 {
                    existing.created_at = disk_profile.created_at;
                }
                existing.last_used_at = existing.last_used_at.max(disk_profile.last_used_at);
            }
            None => merged.profiles.push(disk_profile.clone()),
        }
    }
    if merged.default_email.is_empty() {
        merged.default_email = disk.default_email.clone();
    }
    if merged.last_profile == DEFAULT_SLUG
        && disk.last_profile != DEFAULT_SLUG
        && merged.profiles.iter().any(|p| p.slug == disk.last_profile)
    {
        merged.last_profile = disk.last_profile.clone();
    }
    merged
}

fn load_store_file(path: &Path) -> Option<ProfileStore> {
    std::fs::read_to_string(path)
        .ok()
        .map(|raw| store_from_json(&raw))
}

/// Load profiles.json dengan fallback .bak/.tmp dan merge union:
/// file utama rusak/kosong tidak boleh menghilangkan kartu akun
/// manual yang masih ada di backup.
pub fn load_store(data_dir: &Path) -> ProfileStore {
    let main = load_store_file(&store_path(data_dir));
    let backup = load_store_file(&store_backup_path(data_dir));
    let tmp = load_store_file(&data_dir.join("profiles.json.tmp"));
    let mut store = main.unwrap_or_default();
    if let Some(backup) = backup {
        store = merge_store(&store, &backup);
    }
    if let Some(tmp) = tmp {
        store = merge_store(&store, &tmp);
    }
    store
}

/// Save profiles.json persisten terverifikasi: merge dengan disk
/// dulu (store basi tidak menimpa kartu baru), backup .bak, tulis
/// tmp unik, ganti file utama, lalu baca balik dan pastikan semua
/// profil hasil merge benar-benar ada di disk.
pub fn save_store(data_dir: &Path, store: &ProfileStore) -> Result<(), String> {
    std::fs::create_dir_all(data_dir)
        .map_err(|e| format!("Gagal membuat folder data AgyHost: {e}"))?;
    let disk = load_store(data_dir);
    let merged = merge_store(store, &disk);
    let path = store_path(data_dir);
    if path.is_file() {
        let _ = std::fs::copy(&path, store_backup_path(data_dir));
    }
    let tmp = data_dir.join(format!("profiles.json.tmp-{}", std::process::id()));
    std::fs::write(&tmp, store_to_json(&merged))
        .map_err(|e| format!("Gagal menulis {}: {e}", tmp.display()))?;
    // Windows: hapus tujuan dulu sebelum rename (pola vault/credstore).
    let _ = std::fs::remove_file(&path);
    if let Err(e) = std::fs::rename(&tmp, &path) {
        // Pulihkan backup supaya profiles.json tidak hilang total.
        let _ = std::fs::copy(store_backup_path(data_dir), &path);
        return Err(format!("Gagal menyimpan {}: {e}", path.display()));
    }
    let verified = load_store_file(&path).unwrap_or_default();
    for profile in &merged.profiles {
        if !verified.profiles.iter().any(|p| p.slug == profile.slug) {
            return Err(format!(
                "Verifikasi profiles.json gagal: profil {} tidak ada sesudah save",
                profile.slug
            ));
        }
    }
    Ok(())
}

impl ProfileStore {
    /// Daftar tampil: default selalu pertama, lalu tambahan urut nama.
    pub fn all_profiles(&self) -> Vec<Profile> {
        let mut all = vec![Profile {
            slug: DEFAULT_SLUG.to_string(),
            name: DEFAULT_NAME.to_string(),
            email: self.default_email.clone(),
            created_at: 0,
            last_used_at: 0,
        }];
        let mut extra = self.profiles.clone();
        extra.sort_by_key(|a| a.name.to_lowercase());
        all.extend(extra);
        all
    }

    pub fn find(&self, slug: &str) -> Option<Profile> {
        self.all_profiles().into_iter().find(|p| p.slug == slug)
    }

    pub fn add(&mut self, display_name: &str) -> Result<Profile, String> {
        let name = validate_display_name(display_name)?;
        let slug = slugify(&name);
        validate_slug(&slug)?;
        if self.profiles.iter().any(|p| p.slug == slug) {
            return Err(format!(
                "Profil dengan nama mirip \"{name}\" sudah ada (slug {slug}). Pakai nama lain."
            ));
        }
        self.deleted_slugs.retain(|d| d != &slug);
        let now = now_epoch();
        let profile = Profile {
            slug,
            name,
            email: String::new(),
            created_at: now,
            last_used_at: 0,
        };
        self.profiles.push(profile.clone());
        Ok(profile)
    }

    /// Satu sumber kebenaran slug akun dari email: cari profil
    /// ber-email sama (termasuk default), lalu profil slug
    /// localpart / slug email-penuh warisan bug lama, baru buat
    /// profil slug localpart unik. Import/OAuth/repair WAJIB lewat
    /// sini supaya vault tidak nyangkut slug yatim lagi.
    pub fn ensure_account(&mut self, email: &str, name_hint: &str) -> Result<Profile, String> {
        let email = email.trim();
        if !email.is_empty() {
            if let Some(existing) = self
                .all_profiles()
                .into_iter()
                .find(|p| p.email.eq_ignore_ascii_case(email))
            {
                return Ok(existing);
            }
        }
        let localpart = email.split('@').next().unwrap_or("");
        let base_slug = slugify(localpart);
        let full_slug = slugify(email);
        for candidate in [&base_slug, &full_slug] {
            if !candidate.is_empty() && candidate != DEFAULT_SLUG {
                if let Some(existing) = self.find(candidate) {
                    if existing.email.is_empty() || existing.email.eq_ignore_ascii_case(email) {
                        self.set_email(candidate, email);
                        let mut profile = existing;
                        profile.email = email.to_string();
                        return Ok(profile);
                    }
                }
            }
        }
        let name = if !name_hint.trim().is_empty() {
            name_hint.trim().to_string()
        } else if !localpart.is_empty() {
            localpart.to_string()
        } else {
            "akun-import".to_string()
        };
        // Slug unik dari localpart; nama tampil boleh email/localpart.
        let mut slug = if base_slug.is_empty() || base_slug == DEFAULT_SLUG {
            "akun-import".to_string()
        } else {
            base_slug.clone()
        };
        let mut suffix = 2;
        while self.find(&slug).is_some() {
            slug = format!("{}-{}", base_slug.trim_end_matches('-'), suffix);
            suffix += 1;
            if suffix > 999 {
                return Err("Terlalu banyak akun dengan nama mirip.".into());
            }
        }
        validate_slug(&slug)?;
        self.deleted_slugs.retain(|d| d != &slug);
        let profile = Profile {
            slug,
            name: validate_display_name(&name).unwrap_or_else(|_| "Akun".into()),
            email: email.to_string(),
            created_at: now_epoch(),
            last_used_at: 0,
        };
        self.profiles.push(profile.clone());
        Ok(profile)
    }

    pub fn set_email(&mut self, slug: &str, email: &str) {
        if slug == DEFAULT_SLUG {
            self.default_email = email.to_string();
        } else if let Some(p) = self.profiles.iter_mut().find(|p| p.slug == slug) {
            p.email = email.to_string();
        }
    }

    pub fn mark_used(&mut self, slug: &str) {
        self.last_profile = slug.to_string();
        if let Some(p) = self.profiles.iter_mut().find(|p| p.slug == slug) {
            p.last_used_at = now_epoch();
        }
    }

    pub fn remove(&mut self, slug: &str) -> Result<Profile, String> {
        if slug == DEFAULT_SLUG {
            return Err("Profil Akun utama tidak bisa dihapus.".into());
        }
        validate_slug(slug)?;
        let pos = self
            .profiles
            .iter()
            .position(|p| p.slug == slug)
            .ok_or_else(|| format!("Profil {slug} tidak ditemukan."))?;
        let removed = self.profiles.remove(pos);
        if !self.deleted_slugs.contains(&slug.to_string()) {
            self.deleted_slugs.push(slug.to_string());
        }
        if self.last_profile == slug {
            self.last_profile = DEFAULT_SLUG.to_string();
        }
        Ok(removed)
    }
}

/// Hasil hapus folder profil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteOutcome {
    /// Folder benar-benar terhapus.
    Deleted,
    /// Folder masih terkunci proses lain (os error 5 di LOQ):
    /// di-rename ke folder trash di dalam profiles/ dan dibersihkan
    /// saat start berikutnya. Metadata profil sudah dihapus pemanggil.
    Trashed(PathBuf),
}

/// Bersihkan atribut read-only rekursif (file core kadang read-only;
/// remove_dir_all Windows gagal Access denied karenanya).
fn clear_readonly_recursive(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(path) {
                for entry in entries.flatten() {
                    clear_readonly_recursive(&entry.path());
                }
            }
        }
    }
}

/// Coba hapus folder beberapa kali jeda singkat (handle proses yang
/// baru mati kadang belum lepas). true = terhapus/tidak ada.
fn remove_dir_retry(target: &Path, attempts: u32, delay: std::time::Duration) -> bool {
    for attempt in 0..attempts.max(1) {
        if !target.exists() {
            return true;
        }
        clear_readonly_recursive(target);
        if std::fs::remove_dir_all(target).is_ok() || !target.exists() {
            return true;
        }
        if attempt + 1 < attempts {
            std::thread::sleep(delay);
        }
    }
    !target.exists()
}

/// Nama folder trash unik di dalam profiles/: .trash-<slug>-<epoch>
/// (+suffix bila bentrok). Murni untuk unit test.
pub fn trash_dir_name(slug: &str, epoch: u64, exists: impl Fn(&str) -> bool) -> String {
    let base = format!(".trash-{slug}-{epoch}");
    if !exists(&base) {
        return base;
    }
    for n in 2..1000 {
        let candidate = format!("{base}-{n}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    format!("{base}-x")
}

/// Hapus folder profil tambahan. Pengaman keras: slug harus valid dan
/// target harus persis <data_dir>/profiles/<slug> — tidak pernah di
/// luar. Bila masih terkunci sesudah retry, rename ke .trash-* di
/// folder profiles yang sama (metadata dihapus pemanggil, trash
/// dibersihkan cleanup_profile_trash saat start berikutnya).
pub fn delete_profile_dir(data_dir: &Path, slug: &str) -> Result<DeleteOutcome, String> {
    validate_slug(slug)?;
    let root = profiles_root(data_dir);
    let target = root.join(slug);
    if target.parent() != Some(root.as_path()) {
        return Err(format!(
            "Path profil tidak aman, penghapusan ditolak: {}",
            target.display()
        ));
    }
    if !target.exists() {
        return Ok(DeleteOutcome::Deleted);
    }
    if remove_dir_retry(&target, 5, std::time::Duration::from_millis(200)) {
        return Ok(DeleteOutcome::Deleted);
    }
    // Masih terkunci: rename ke trash di root yang sama. Rename
    // folder yang file-nya terbuka kadang tetap bisa di Windows
    // bila handle tidak mengunci direktori induknya.
    let trash_name = trash_dir_name(slug, now_epoch(), |name| root.join(name).exists());
    let trash = root.join(&trash_name);
    match std::fs::rename(&target, &trash) {
        Ok(()) => Ok(DeleteOutcome::Trashed(trash)),
        Err(e) => Err(format!(
            "Gagal menghapus folder profil {}: {e}\n\
             Folder masih dipakai proses lain. Tutup AgyHost dan \
             Antigravity resmi, lalu hapus folder itu manual.",
            target.display()
        )),
    }
}

/// Bersihkan folder .trash-* sisa hapus profil yang terkunci,
/// dipanggil saat start. Hanya entri .trash-* persis di dalam
/// profiles/ yang disentuh. Mengembalikan jumlah yang terhapus.
pub fn cleanup_profile_trash(data_dir: &Path) -> usize {
    let root = profiles_root(data_dir);
    let Ok(entries) = std::fs::read_dir(&root) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.starts_with(".trash-")
            && path.parent() == Some(root.as_path())
            && remove_dir_retry(&path, 3, std::time::Duration::from_millis(100))
        {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_names() {
        assert_eq!(slugify("Akun Kedua"), "akun-kedua");
        assert_eq!(slugify("  Yoga (sekolah)!! "), "yoga-sekolah");
        assert_eq!(slugify("../../etc/passwd"), "etc-passwd");
        assert_eq!(slugify("a--b__c"), "a-b-c");
        assert_eq!(slugify("!!!"), "");
        assert!(slugify(&"x".repeat(100)).len() <= 40);
    }

    #[test]
    fn validate_slugs() {
        assert!(validate_slug("akun-kedua").is_ok());
        assert!(validate_slug("default").is_err());
        assert!(validate_slug("").is_err());
        assert!(validate_slug("../evil").is_err());
        assert!(validate_slug("a/b").is_err());
        assert!(validate_slug("con").is_err());
        assert!(validate_slug("Akun").is_err());
    }

    #[test]
    fn store_json_roundtrip() {
        let mut store = ProfileStore::default();
        let p = store.add("Akun \"Kedua\" \\ sekolah").unwrap();
        store.mark_used(&p.slug);
        let json = store_to_json(&store);
        let back = store_from_json(&json);
        assert_eq!(back, store);
        assert_eq!(back.last_profile, p.slug);
    }

    #[test]
    fn store_from_json_tolerates_garbage() {
        assert_eq!(store_from_json("bukan json"), ProfileStore::default());
        let raw = r#"{"last_profile":"hilang","profiles":[
            {"slug":"../evil","name":"Evil"},
            {"slug":"ok-1","name":"OK","created_at":123,"last_used_at":456}
        ]}"#;
        let store = store_from_json(raw);
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(store.profiles[0].created_at, 123);
        assert_eq!(store.last_profile, DEFAULT_SLUG);
    }

    #[test]
    fn home_env_default_vs_extra() {
        let data = Path::new(r"C:\Users\Yoga\AppData\Local\AgyHost");
        assert!(home_env(data, DEFAULT_SLUG).is_empty());
        assert!(profile_home(data, DEFAULT_SLUG).is_none());
        assert!(profile_dirs(data, DEFAULT_SLUG).is_empty());
        let env = home_env(data, "akun-kedua");
        let get = |k: &str| {
            env.iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("env {k} hilang"))
        };
        // Semua jalur home/appdata/temp harus di dalam home profil,
        // tidak ada yang menunjuk home asli.
        for key in [
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
        ] {
            let v = get(key);
            assert!(
                v.contains("akun-kedua"),
                "{key}={v} tidak terisolasi ke profil"
            );
            assert!(!v.starts_with(r"C:\Users\Yoga\.gemini"), "{key}={v}");
        }
        assert_eq!(get("HOME"), get("USERPROFILE"));
        assert!(get("APPDATA").ends_with(r"AppData\Roaming"));
        assert!(get("LOCALAPPDATA").ends_with(r"AppData\Local"));
        assert_eq!(get("TEMP"), get("TMP"));
        // HOMEDRIVE+HOMEPATH merekonstruksi home profil.
        assert_eq!(
            format!("{}{}", get("HOMEDRIVE"), get("HOMEPATH")),
            get("HOME")
        );
        assert_eq!(profile_dirs(data, "akun-kedua").len(), 4);
    }

    #[test]
    fn app_data_dir_per_profile() {
        // Default tidak berubah: data Antigravity resmi tetap kebawa.
        assert_eq!(app_data_dir_for("antigravity", DEFAULT_SLUG), "antigravity");
        assert_eq!(
            app_data_dir_for("antigravity", "akun-kedua"),
            "antigravity-akun-kedua"
        );
        // Base custom dari --app-data-dir tetap diisolasi per profil.
        assert_eq!(app_data_dir_for("custom", "akun-2"), "custom-akun-2");
        assert_eq!(app_data_dir_for("custom", DEFAULT_SLUG), "custom");
    }

    #[test]
    fn login_status_from_metadata_only() {
        let base = std::env::temp_dir().join(format!(
            "agyhost-test-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let data = base.join("data");
        let real_home = base.join("real-home");
        // Belum ada file token: belum login (profil baru + default).
        assert_eq!(
            login_status(token_file_path(&data, "akun-kedua", Some(&real_home)).as_deref()),
            LoginStatus::NotLoggedIn
        );
        assert_eq!(
            login_status(token_file_path(&data, DEFAULT_SLUG, Some(&real_home)).as_deref()),
            LoginStatus::NotLoggedIn
        );
        // Home asli tidak diketahui: jangan mengklaim status default.
        assert_eq!(
            login_status(token_file_path(&data, DEFAULT_SLUG, None).as_deref()),
            LoginStatus::Unknown
        );
        // File token ada + tidak kosong: sudah login. Isinya tidak
        // dibaca host; test cukup menulis byte dummy.
        let token = token_file_path(&data, "akun-kedua", Some(&real_home)).unwrap();
        std::fs::create_dir_all(token.parent().unwrap()).unwrap();
        std::fs::write(&token, b"dummy").unwrap();
        assert_eq!(login_status(Some(&token)), LoginStatus::LoggedIn);
        // File kosong dianggap belum login.
        std::fs::write(&token, b"").unwrap();
        assert_eq!(login_status(Some(&token)), LoginStatus::NotLoggedIn);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn account_cards_carry_status() {
        let base = std::env::temp_dir().join(format!(
            "agyhost-cards-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let data = base.join("data");
        let real_home = base.join("real-home");
        let mut store = ProfileStore::default();
        let p = store.add("Akun Kedua").unwrap();
        store.mark_used(&p.slug);
        // Vault profil kedua ada; default tidak.
        let vault = crate::vault::vault_path(&data, &p.slug).unwrap();
        std::fs::create_dir_all(vault.parent().unwrap()).unwrap();
        std::fs::write(&vault, b"dummy").unwrap();

        let cards = account_cards(&store, &p.slug, &data, Some(&real_home));
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].profile.slug, DEFAULT_SLUG);
        // Token-swap: tanpa vault/token aktif = Belum login.
        assert_eq!(cards[0].login, LoginStatus::NotLoggedIn);
        assert!(!cards[0].is_current && !cards[0].is_last);
        assert_eq!(cards[1].profile.slug, p.slug);
        assert_eq!(cards[1].login, LoginStatus::LoggedIn);
        assert!(cards[1].is_current && cards[1].is_last);
        assert_eq!(cards[1].login.label(), "Sudah login");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn default_login_candidates_cover_official_locations() {
        let base = std::env::temp_dir().join(format!(
            "agyhost-cand-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let data = base.join("data");
        let real_home = base.join("real-home");
        let candidates = token_file_candidates(&data, DEFAULT_SLUG, Some(&real_home));
        assert!(candidates.len() >= 4, "{candidates:?}");
        assert!(candidates
            .iter()
            .all(|p| p.ends_with("jetski-standalone-oauth-token")));
        // Belum ada satu pun: belum login.
        assert_eq!(
            login_status_candidates(&candidates),
            LoginStatus::NotLoggedIn
        );
        // Token hanya di kandidat antigravity-app: tetap Sudah login
        // (bug screenshot: Akun utama dibilang Belum login).
        let alt = real_home
            .join(".gemini")
            .join("antigravity-app")
            .join("jetski-standalone-oauth-token");
        std::fs::create_dir_all(alt.parent().unwrap()).unwrap();
        std::fs::write(&alt, b"dummy").unwrap();
        assert_eq!(login_status_candidates(&candidates), LoginStatus::LoggedIn);
        // Home tidak diketahui: Unknown, bukan Belum login.
        assert!(token_file_candidates(&data, DEFAULT_SLUG, None).is_empty());
        assert_eq!(login_status_candidates(&[]), LoginStatus::Unknown);
        // Profil tambahan: satu kandidat di home profilnya saja.
        let extra = token_file_candidates(&data, "akun-2", Some(&real_home));
        assert_eq!(extra.len(), 1);
        assert!(extra[0].to_string_lossy().contains("akun-2"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn delete_profile_retry_readonly_and_trash_cleanup() {
        let base = std::env::temp_dir().join(format!(
            "agyhost-del-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let data = base.join("data");
        let target = profiles_root(&data).join("akun-2");
        std::fs::create_dir_all(target.join("home").join(".gemini")).unwrap();
        let file = target.join("home").join(".gemini").join("state.db");
        std::fs::write(&file, b"x").unwrap();
        // File read-only tidak boleh menggagalkan hapus.
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).unwrap();
        assert_eq!(
            delete_profile_dir(&data, "akun-2").unwrap(),
            DeleteOutcome::Deleted
        );
        assert!(!target.exists());
        // Slug berbahaya/default ditolak, tidak menyentuh luar profiles.
        assert!(delete_profile_dir(&data, DEFAULT_SLUG).is_err());
        assert!(delete_profile_dir(&data, "../evil").is_err());
        // Trash: nama unik + cleanup hanya .trash-* di profiles.
        assert_eq!(trash_dir_name("akun-2", 42, |_| false), ".trash-akun-2-42");
        assert_eq!(
            trash_dir_name("akun-2", 42, |n| n == ".trash-akun-2-42"),
            ".trash-akun-2-42-2"
        );
        let trash = profiles_root(&data).join(".trash-akun-2-42");
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::write(trash.join("sisa.txt"), b"x").unwrap();
        let keep = profiles_root(&data).join("akun-3");
        std::fs::create_dir_all(&keep).unwrap();
        assert_eq!(cleanup_profile_trash(&data), 1);
        assert!(!trash.exists());
        assert!(keep.exists(), "folder profil asli tidak ikut terhapus");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_account_slug_one_source() {
        let mut store = ProfileStore::default();
        let a = store
            .ensure_account("aryartf11995@example.com", "")
            .unwrap();
        assert_eq!(a.slug, "aryartf11995");
        let b = store
            .ensure_account("ARYARTF11995@example.com", "")
            .unwrap();
        assert_eq!(a.slug, b.slug);
        assert_eq!(store.profiles.len(), 1);
        // Warisan bug lama: profil slug email-penuh email kosong
        // diadopsi, bukan buat profil baru.
        let mut legacy = ProfileStore::default();
        let old = legacy.add("dua@example.com").unwrap();
        assert_eq!(old.slug, "dua-example-com");
        let adopted = legacy.ensure_account("dua@example.com", "").unwrap();
        assert_eq!(adopted.slug, "dua-example-com");
        assert_eq!(adopted.email, "dua@example.com");
        assert_eq!(legacy.profiles.len(), 1);
        // Default ber-email sama tidak diduplikat.
        let mut main = ProfileStore::default();
        main.set_email(DEFAULT_SLUG, "utama@example.com");
        let found = main.ensure_account("utama@example.com", "").unwrap();
        assert_eq!(found.slug, DEFAULT_SLUG);
        assert!(main.profiles.is_empty());
    }

    #[test]
    fn store_persists_across_restart_and_stale_save() {
        let base = std::env::temp_dir().join(format!(
            "agyhost-store-persist-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut store = ProfileStore::default();
        let p = store.add("2").unwrap();
        store.set_email(&p.slug, "kedua@example.com");
        save_store(&base, &store).unwrap();
        // Restart host: kartu akun manual tetap ada.
        let loaded = load_store(&base);
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].email, "kedua@example.com");
        // Save dari store basi (instance lama tanpa akun 2) tidak
        // boleh menghilangkan kartu yang sudah ada di disk.
        save_store(&base, &ProfileStore::default()).unwrap();
        assert_eq!(load_store(&base).profiles.len(), 1);
        // File utama rusak: fallback backup tetap memulihkan kartu.
        std::fs::write(store_path(&base), "rusak").unwrap();
        assert_eq!(load_store(&base).profiles.len(), 1);
        // Hapus sengaja: tombstone menang, kartu tidak bangkit.
        let mut loaded = load_store(&base);
        loaded.remove(&p.slug).unwrap();
        save_store(&base, &loaded).unwrap();
        assert!(load_store(&base).profiles.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn add_remove_rules() {
        let mut store = ProfileStore::default();
        assert!(store.add("default").is_err());
        assert!(store.add("   ").is_err());
        let p = store.add("Akun Kedua").unwrap();
        assert!(store.add("akun kedua").is_err()); // slug sama
        assert!(store.remove(DEFAULT_SLUG).is_err());
        assert_eq!(store.remove(&p.slug).unwrap().slug, p.slug);
        assert!(store.remove(&p.slug).is_err());
    }
}
