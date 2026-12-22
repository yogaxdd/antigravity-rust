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
}

/// Daftar kartu akun: default pertama, lalu tambahan urut nama,
/// lengkap status aktif/terakhir/login (metadata token saja).
pub fn account_cards(
    store: &ProfileStore,
    current_slug: &str,
    data_dir: &Path,
    real_home: Option<&Path>,
) -> Vec<AccountCard> {
    store
        .all_profiles()
        .into_iter()
        .map(|profile| {
            let login =
                login_status(token_file_path(data_dir, &profile.slug, real_home).as_deref());
            AccountCard {
                is_current: profile.slug == current_slug,
                is_last: profile.slug == store.last_profile,
                profile,
                login,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileStore {
    /// Profil tambahan saja; default selalu implisit, tidak disimpan.
    pub profiles: Vec<Profile>,
    pub last_profile: String,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            last_profile: DEFAULT_SLUG.to_string(),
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
    out.push_str("\",\n  \"profiles\": [");
    for (i, p) in store.profiles.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\"slug\": \"{}\", \"name\": \"{}\", \"created_at\": {}, \"last_used_at\": {}}}",
            json_escape(&p.slug),
            json_escape(&p.name),
            p.created_at,
            p.last_used_at
        ));
    }
    if !store.profiles.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("]\n}\n");
    out
}

/// Parser kecil khusus format yang kita tulis sendiri (tanpa crate JSON).
/// Toleran terhadap spasi/urutan field; field asing diabaikan. Entri
/// dengan slug tidak valid dibuang, bukan membuat host gagal start.
pub fn store_from_json(raw: &str) -> ProfileStore {
    let mut store = ProfileStore::default();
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
            created_at: extract_u64_field(chunk, "created_at").unwrap_or(0),
            last_used_at: extract_u64_field(chunk, "last_used_at").unwrap_or(0),
        });
    }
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

pub fn load_store(data_dir: &Path) -> ProfileStore {
    match std::fs::read_to_string(store_path(data_dir)) {
        Ok(raw) => store_from_json(&raw),
        Err(_) => ProfileStore::default(),
    }
}

pub fn save_store(data_dir: &Path, store: &ProfileStore) -> Result<(), String> {
    std::fs::create_dir_all(data_dir)
        .map_err(|e| format!("Gagal membuat folder data AgyHost: {e}"))?;
    let path = store_path(data_dir);
    let tmp = data_dir.join("profiles.json.tmp");
    std::fs::write(&tmp, store_to_json(store))
        .map_err(|e| format!("Gagal menulis {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("Gagal menyimpan {}: {e}", path.display()))?;
    Ok(())
}

impl ProfileStore {
    /// Daftar tampil: default selalu pertama, lalu tambahan urut nama.
    pub fn all_profiles(&self) -> Vec<Profile> {
        let mut all = vec![Profile {
            slug: DEFAULT_SLUG.to_string(),
            name: DEFAULT_NAME.to_string(),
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
        let now = now_epoch();
        let profile = Profile {
            slug,
            name,
            created_at: now,
            last_used_at: 0,
        };
        self.profiles.push(profile.clone());
        Ok(profile)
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
        if self.last_profile == slug {
            self.last_profile = DEFAULT_SLUG.to_string();
        }
        Ok(removed)
    }
}

/// Hapus folder profil tambahan. Pengaman keras: slug harus valid dan
/// target harus persis <data_dir>/profiles/<slug> — tidak pernah di luar.
pub fn delete_profile_dir(data_dir: &Path, slug: &str) -> Result<(), String> {
    validate_slug(slug)?;
    let root = profiles_root(data_dir);
    let target = root.join(slug);
    if target.parent() != Some(root.as_path()) {
        return Err(format!(
            "Path profil tidak aman, penghapusan ditolak: {}",
            target.display()
        ));
    }
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| {
            format!(
                "Gagal menghapus folder profil {}: {e}\n\
                 Pastikan tidak ada proses yang memakai folder itu.",
                target.display()
            )
        })?;
    }
    Ok(())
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
        // Token profil kedua ada; default tidak.
        let token = token_file_path(&data, &p.slug, Some(&real_home)).unwrap();
        std::fs::create_dir_all(token.parent().unwrap()).unwrap();
        std::fs::write(&token, b"dummy").unwrap();

        let cards = account_cards(&store, &p.slug, &data, Some(&real_home));
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].profile.slug, DEFAULT_SLUG);
        assert_eq!(cards[0].login, LoginStatus::NotLoggedIn);
        assert!(!cards[0].is_current && !cards[0].is_last);
        assert_eq!(cards[1].profile.slug, p.slug);
        assert_eq!(cards[1].login, LoginStatus::LoggedIn);
        assert!(cards[1].is_current && cards[1].is_last);
        assert_eq!(cards[1].login.label(), "Sudah login");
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
