//! AgyHost v0.2.2 — host Rust ringan pengganti Electron untuk Antigravity.
//!
//! Arsitektur (pilihan A): UI/host = Rust + wry/tao + WebView2,
//! core agent = `language_server.exe` Go milik Google. Repo/ZIP ini
//! tidak membundel binary/UI Google apa pun. Bila core belum ada,
//! first-run menawarkan unduh installer resmi langsung dari Google
//! (klik user -> verifikasi Authenticode Google LLC -> install silent),
//! lalu AgyHost jalan sendiri tanpa pernah menjalankan Electron resmi.
//!
//! v0.2: fast switch account berbasis profil terpisah. Profil default
//! "Akun utama" = perilaku lama persis (home asli, data resmi kebawa).
//! Profil tambahan punya home sendiri; token+state core terisolasi per
//! profil. Ganti akun: pemilih di splash atau Ctrl+Shift+A di UI core.
//!
//! v0.2.1: self-update dari GitHub Releases (banner, klik user,
//! verifikasi SHA-256 digest API), system tray (tutup jendela =
//! sembunyi ke tray, core tetap jalan), dan perintah `antigravity`
//! dari cmd/PowerShell lewat shim + PATH user (--install-cli).
//!
//! v0.2.2: fix black screen "unauthorized" — core membuka port HTTP
//! RPC dan port HTTPS UI; host kini mengumpulkan semua kandidat port,
//! mengklasifikasikannya (petunjuk log + probe), dan memilih port
//! HTTPS untuk UI. Port HTTP hanya fallback terakhir.
//!
//! v0.2.9: account manager ala Antigravity-Manager secara UX tanpa
//! mengambil alih token — kartu akun (Aktif/Terakhir dipakai/status
//! login dari metadata file token core, isi token tidak pernah
//! dibaca host), switch satu klik dari pemilih maupun submenu tray,
//! splash "Pindah ke <nama>…", log auth diredaksi, dan URL yang
//! diminta core (ANTIGRAVITY_OPEN_URL) dibuka di browser default.
//!
//! v0.3.0: nativeStorage persisten di host per profil
//! (%LOCALAPPDATA%\AgyHost\storage\<slug>.json). Dulu berbasis
//! localStorage WebView2 yang origin-bound ke port acak core, jadi
//! flag onboarding selesai hilang dan modal "One last thing…"
//! muncul tiap buka.
//!
//! v0.3.1: zoom Ctrl+/Ctrl-/Ctrl+0 (WebView2 native, langkah 10%,
//! 50%–200%, tersimpan di settings), single-instance (mutex
//! Windows; instance kedua fokuskan jendela pertama lalu keluar),
//! dan deteksi Antigravity resmi/core asing dengan data sama ->
//! peringatan banner konflik conversation, tanpa membunuh proses
//! user.
//!
//! v0.3.2: optimasi RAM WebView2 — argumen browser hemat yang aman
//! sebagai default (fitur Edge tak terpakai dimatikan, cache dibatasi,
//! heap JS dibatasi wajar, crash reporter mati), mode agresif
//! --low-ram / toggle tray (GPU process dimatikan), dan ringkasan
//! RAM host+core+WebView2 dari menu tray.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod callback_proxy;
mod cli;
mod core;
mod credstore;
mod discord;
mod log;
mod oauth;
mod profile;
mod provision;
mod shim;
mod splash;
mod storage;
mod tray;
mod update;
mod vault;
mod win;

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebViewBuilder};

#[cfg(windows)]
use wry::WebViewBuilderExtWindows;

enum UserEvent {
    Status(u64, String),
    Progress(u64, f32, String),
    CoreReady(u64, Box<core::RunningCore>, String, Option<String>),
    StorageInject(u64, String),
    StorageUpdate(String, bool, String),
    CoreFailed(u64, String),
    CoreExited(u64),
    ProvisionDone(u64, Result<(), String>),
    UpdateCheckDone(Result<Option<update::UpdateInfo>, String>, bool),
    /// Cek update manual dari menu Rustivity di UI core
    /// (ipc update:check); sama seperti tray Cek update.
    CheckUpdate,
    /// Toggle mode hemat RAM dari menu Rustivity di UI core
    /// (ipc settings:toggleLowRam); sama seperti tray.
    ToggleLowRam,
    ToggleDiscordRpc,
    RpcProject(String),
    RpcModel(String),
    /// UI core signed_in (generation, email); email tidak di-log.
    /// Event generasi lama dibuang (akar looping v0.4.7).
    AuthSignedIn(u64, String),
    AuthLoginScreen(u64),
    AuthClear(u64),
    /// URL callback localhost ditempel user di account manager;
    /// diteruskan ke listener core lokal, tidak disimpan/di-log.
    AuthCallback(String),
    /// Tombol Bersihkan sesi & login ulang di account manager.
    DeepClearSession,
    RecoverProjects,
    UpdateNow,
    UpdateDismiss,
    UpdateProgress(String),
    UpdateFailed(String),
    UpdateReady(PathBuf),
    Tray(tray::TrayAction),
    Retry,
    SwitchAccount,
    SelectProfile(String),
    AddProfile(String),
    AddGoogleAccount,
    CancelGoogleAccount,
    OAuthDone(Result<oauth::OAuthAccount, String>),
    OAuthListening(u16, u64),
    AuthNoModel(u64),
    RepairBinding,
    DeleteProfile(String),
    ImportProfiles(String),
    ExportProfiles(String),
    ProvisionDownload,
    SnapshotToken(u64),
    WindowControl(String),
    DialogOpen(u64, bool),
}

/// Origin core yang boleh dinavigasi top-level; diisi setelah probe
/// skema selesai, sebelum host menavigasi ke UI core.
type AllowedOrigin = Arc<Mutex<Option<(core::UiScheme, u16)>>>;

struct Args {
    core_override: Option<PathBuf>,
    ide_version_override: Option<String>,
    app_data_dir: String,
    port_timeout_secs: u64,
    devtools: bool,
    profile: Option<String>,
    list_profiles: bool,
    check_update: bool,
    install_cli: bool,
    native_titlebar: bool,
    low_ram: bool,
}

const HELP: &str = concat!(
    "AgyHost v",
    env!("CARGO_PKG_VERSION"),
    " — host Rust untuk core Antigravity resmi.\n\n\
Opsi:\n\
\x20 --core <path>          path language_server.exe (atau env AGY_CORE_PATH)\n\
\x20 --ide-version <versi>  override versi Antigravity, mis. 2.42.1\n\
\x20 --app-data-dir <nama>  folder data core (default: antigravity)\n\
\x20 --port-timeout <detik> batas tunggu port core (default: 60)\n\
\x20 --profile <slug>       langsung start profil ini (default = Akun utama)\n\
\x20 --list-profiles        cetak daftar profil lalu keluar\n\
\x20 --check-update         cek versi terbaru di GitHub Releases lalu keluar\n\
\x20 --install-cli          pasang perintah `antigravity` + `agyhost` ke PATH user\n\
\x20 --devtools             aktifkan devtools WebView2\n\
\x20 --native-titlebar      title bar Windows bawaan (default: terpadu\n\
\x20                        frameless sebaris menu bar UI)\n\
\x20 --low-ram              mode hemat RAM agresif: GPU WebView2 mati,\n\
\x20                        heap JS + cache lebih kecil (render software)\n\n\
Fast switch account: Ctrl+Shift+A di UI, atau pemilih profil saat start\n\
bila ada lebih dari satu profil. ZIP ini tidak berisi language_server;\n\
bila core belum ada, first-run menawarkan unduh installer resmi dari\n\
Google (verifikasi tanda tangan Google LLC sebelum install).\n\n\
Self-update: AgyHost mengecek GitHub Releases di background dan \
menampilkan banner bila ada versi baru; update hanya jalan atas \
klik kamu dan SHA-256 ZIP-nya diverifikasi terhadap digest GitHub. \
Tutup jendela = sembunyi ke system tray (core tetap jalan); \
Keluar dari menu tray mematikan core bersih."
);

fn parse_args() -> Result<Args, String> {
    parse_args_from(std::env::args().skip(1))
}

fn parse_args_from(raw: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args {
        core_override: None,
        ide_version_override: None,
        app_data_dir: "antigravity".to_string(),
        port_timeout_secs: 60,
        devtools: cfg!(debug_assertions),
        profile: None,
        list_profiles: false,
        check_update: false,
        install_cli: false,
        native_titlebar: false,
        low_ram: false,
    };
    let mut iter = raw;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--core" => {
                let value = iter
                    .next()
                    .ok_or("--core butuh path ke language_server.exe")?;
                args.core_override = Some(PathBuf::from(value));
            }
            "--ide-version" => {
                args.ide_version_override = Some(
                    iter.next()
                        .ok_or("--ide-version butuh nomor versi, mis. 2.42.1")?,
                );
            }
            "--app-data-dir" => {
                args.app_data_dir = iter
                    .next()
                    .ok_or("--app-data-dir butuh nama folder data core")?;
            }
            "--port-timeout" => {
                let value = iter.next().ok_or("--port-timeout butuh detik")?;
                args.port_timeout_secs = value
                    .parse()
                    .map_err(|_| format!("--port-timeout tidak valid: {value}"))?;
            }
            "--profile" => {
                args.profile = Some(
                    iter.next()
                        .ok_or("--profile butuh slug profil (lihat --list-profiles)")?,
                );
            }
            "--list-profiles" => args.list_profiles = true,
            "--check-update" => args.check_update = true,
            "--install-cli" => args.install_cli = true,
            "--devtools" => args.devtools = true,
            "--native-titlebar" => args.native_titlebar = true,
            "--low-ram" => args.low_ram = true,
            "--help" | "-h" => return Err(HELP.to_string()),
            other => {
                return Err(format!(
                    "Argumen tidak dikenal: {other}\nJalankan dengan --help."
                ))
            }
        }
    }
    Ok(args)
}

/// Folder data host sendiri: %LOCALAPPDATA%\AgyHost
/// (log, profil WebView2, profiles.json, home profil tambahan).
fn host_data_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("AgyHost");
    }
    std::env::temp_dir().join("AgyHost")
}

/// Settings host sederhana di %LOCALAPPDATA%\AgyHost\settings.json:
/// close_to_tray + integrated_titlebar (default true) dan
/// zoom_percent global (default 100, langkah 10, rentang 50–200).
#[derive(Clone)]
struct HostSettings {
    close_to_tray: bool,
    integrated_titlebar: bool,
    zoom_percent: u32,
    low_ram: bool,
    discord_rpc: bool,
    discord_client_id: String,
    google_client_id: String,
    google_client_secret: String,
}

pub const ZOOM_MIN: u32 = 50;
pub const ZOOM_MAX: u32 = 200;
pub const ZOOM_STEP: u32 = 10;

/// Clamp + snap ke kelipatan langkah zoom.
fn zoom_clamp(percent: u32) -> u32 {
    let snapped = ((percent + ZOOM_STEP / 2) / ZOOM_STEP) * ZOOM_STEP;
    snapped.clamp(ZOOM_MIN, ZOOM_MAX)
}

/// Satu langkah zoom in (+1) / out (-1) dari persen sekarang.
fn zoom_step(current: u32, steps: i32) -> u32 {
    let next = current as i32 + steps * ZOOM_STEP as i32;
    zoom_clamp(next.clamp(0, 1000) as u32)
}

fn parse_zoom_setting(raw: &str) -> u32 {
    let needle = "\"zoom_percent\"";
    let Some(pos) = raw.find(needle) else {
        return 100;
    };
    let rest = raw[pos + needle.len()..].trim_start_matches(|c: char| c != ':');
    let rest = rest.trim_start_matches(':').trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().map(zoom_clamp).unwrap_or(100)
}

fn load_settings(data_dir: &std::path::Path) -> HostSettings {
    let raw = std::fs::read_to_string(data_dir.join("settings.json")).unwrap_or_default();
    HostSettings {
        close_to_tray: parse_bool_setting(&raw, "close_to_tray"),
        integrated_titlebar: parse_bool_setting(&raw, "integrated_titlebar"),
        zoom_percent: parse_zoom_setting(&raw),
        low_ram: parse_bool_setting_default(&raw, "low_ram", false),
        discord_rpc: parse_bool_setting_default(&raw, "discord_rpc", false),
        discord_client_id: std::env::var("AGY_DISCORD_CLIENT_ID")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| {
                let saved = parse_string_setting(&raw, "discord_client_id");
                if saved.trim().is_empty() {
                    discord::DEFAULT_CLIENT_ID.to_string()
                } else {
                    saved
                }
            }),
        google_client_id: std::env::var("AGY_GOOGLE_CLIENT_ID")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| parse_string_setting(&raw, "google_client_id")),
        google_client_secret: std::env::var("AGY_GOOGLE_CLIENT_SECRET")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| parse_string_setting(&raw, "google_client_secret")),
    }
}

fn parse_bool_setting(raw: &str, key: &str) -> bool {
    parse_bool_setting_default(raw, key, true)
}

fn parse_bool_setting_default(raw: &str, key: &str, default: bool) -> bool {
    let needle = format!("\"{key}\"");
    let Some(pos) = raw.find(&needle) else {
        return default;
    };
    let rest = raw[pos..].trim_start_matches(|c: char| c != ':');
    let rest = rest.trim_start_matches(':').trim_start();
    !rest.starts_with("false")
}

fn parse_string_setting(raw: &str, key: &str) -> String {
    let needle = format!("\"{key}\"");
    let Some(pos) = raw.find(&needle) else {
        return String::new();
    };
    let rest = raw[pos + needle.len()..].trim_start_matches(|c: char| c != ':');
    let rest = rest.trim_start_matches(':').trim_start();
    let Some(rest) = rest.strip_prefix('"') else {
        return String::new();
    };
    rest.chars().take_while(|c| *c != '"').collect()
}

fn save_settings(data_dir: &std::path::Path, settings: HostSettings) {
    let _ = std::fs::create_dir_all(data_dir);
    let body = format!(
        "{{\"close_to_tray\": {}, \"integrated_titlebar\": {}, \"zoom_percent\": {}, \"low_ram\": {}, \"discord_rpc\": {}, \"discord_client_id\": \"{}\", \"google_client_id\": \"{}\", \"google_client_secret\": \"{}\"}}\n",
        settings.close_to_tray,
        settings.integrated_titlebar,
        zoom_clamp(settings.zoom_percent),
        settings.low_ram,
        settings.discord_rpc,
        settings.discord_client_id.replace(['\\', '"'], ""),
        settings.google_client_id.replace(['\\', '"'], ""),
        settings.google_client_secret.replace(['\\', '"'], "")
    );
    if let Err(e) = std::fs::write(data_dir.join("settings.json"), body) {
        host_log!("PERINGATAN: gagal menyimpan settings.json: {e}");
    }
}

/// Argumen WebView2 hemat RAM (v0.3.2).
///
/// Default (aman): matikan fitur Edge yang tidak dipakai UI lokal ini
/// (OOUI PDF/Office, SmartScreen, Translate, MediaRouter, sync,
/// component update, optimization hints, autofill server), batasi
/// disk/media cache, batasi heap JS renderer ke 256 MB (renderer
/// terukur ~227 MB di LOQ Yoga; cap memaksa GC lebih rajin tanpa
/// mengubah perilaku), matikan crash reporter (proses Crashpad
/// ~2,3 MB), satu renderer process. GPU TETAP hidup di default:
/// GPU process ~88 MB memang kandidat besar, tapi mematikannya
/// memindahkan compositing ke CPU dan bisa bikin scroll/animasi
/// UI berat di laptop tanpa GPU diskrit aktif.
///
/// Mode low_ram (eksperimental, opt-in --low-ram / toggle tray,
/// restart): heap JS 128 MB + cache lebih kecil saja. GPU SENGAJA
/// tetap hidup: di LOQ Yoga --disable-gpu/software rendering
/// justru menaikkan RAM sampai ~1 GB (bukti tes 22 Des 2026),
/// jadi mode ini tidak menjanjikan turun — ukur sendiri lewat
/// tray Lihat pemakaian RAM (private working set).
fn browser_args(low_ram: bool) -> String {
    let mut args = String::from(
        "--ignore-certificate-errors \
         --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,InterestFeedContentSuggestions \
         --autoplay-policy=no-user-gesture-required \
         --disable-crash-reporter --noerrdialogs \
         --disable-component-update --disable-sync \
         --disable-background-networking \
         --renderer-process-limit=1",
    );
    if low_ram {
        args.push_str(
            " --disk-cache-size=16777216 --media-cache-size=4194304 \
             --js-flags=--max-old-space-size=128",
        );
    } else {
        args.push_str(
            " --disk-cache-size=33554432 --media-cache-size=8388608 \
             --js-flags=--max-old-space-size=256",
        );
    }
    args
}

fn fatal(message: &str) -> ! {
    host_log!("FATAL: {message}");
    win::attach_parent_console();
    eprintln!("{message}");
    win::message_box("AgyHost", message);
    std::process::exit(1);
}

fn is_loopback_core_url(url: &str, allowed: &AllowedOrigin) -> bool {
    let guard = allowed.lock().unwrap();
    match *guard {
        Some((scheme, port)) => {
            url.starts_with(&format!("{}://127.0.0.1:{port}/", scheme.as_str()))
                || url == format!("{}://127.0.0.1:{port}", scheme.as_str())
        }
        None => false,
    }
}

/// URL loopback ke port core tapi skemanya salah: blokir di tempat,
/// jangan lempar ke browser default.
fn is_loopback_wrong_scheme(url: &str, allowed: &AllowedOrigin) -> bool {
    let guard = allowed.lock().unwrap();
    match *guard {
        Some((_, port)) => {
            url.starts_with(&format!("http://127.0.0.1:{port}/"))
                || url.starts_with(&format!("https://127.0.0.1:{port}/"))
        }
        None => false,
    }
}

fn open_external_checked(url: &str) {
    // Log selalu diredaksi: URL auth membawa state/code di query.
    let shown = core::redact_sensitive(url);
    if url.starts_with("https://") || url.starts_with("http://") {
        host_log!("buka link eksternal di browser default: {shown}");
        if !win::open_external(url) {
            host_log!("PERINGATAN: gagal membuka browser default untuk {shown}");
        }
    } else {
        host_log!("link eksternal ditolak (skema bukan http/https): {shown}");
    }
}

/// Home asli user (profil default) dari env.
fn real_home() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// Kartu akun account manager dari state sekarang.
fn account_cards(state: &HostState) -> Vec<profile::AccountCard> {
    let mut cards = profile::account_cards(
        &state.store,
        &state.current.slug,
        &state.data_dir,
        real_home().as_deref(),
    );
    for card in &mut cards {
        // Email kartu dari vault / UI signed-in bila profil kosong
        // (akun manual login resmi: email tidak tampil bug LOQ).
        if card.profile.email.is_empty() {
            if card.profile.slug == state.current.slug
                && state.ui_signed_in
                && !state.signed_in_email.is_empty()
            {
                card.profile.email = state.signed_in_email.clone();
            } else if let Some(account) = vault::vault_path(&state.data_dir, &card.profile.slug)
                .and_then(|path| vault::load_account_vault(&path, vault::dpapi_decrypt).ok())
            {
                if !account.email.is_empty() {
                    card.profile.email = account.email;
                }
            }
        }
        // Badge Sudah login wajib vault ber-refresh_token, kecuali
        // akun current yang UI-nya memang signed-in sekarang.
        let current_signed_in =
            card.profile.slug == state.current.slug && state.ui_signed_in && !state.awaiting_login;
        if card.login == profile::LoginStatus::LoggedIn
            && !current_signed_in
            && !vault::vault_has_refresh(&state.data_dir, &card.profile.slug, vault::dpapi_decrypt)
        {
            card.login = profile::LoginStatus::NotLoggedIn;
        }
        if current_signed_in {
            card.login = profile::LoginStatus::LoggedIn;
        }
    }
    cards
}

fn callback_proxy_status() -> Option<splash::CallbackProxyStatus> {
    callback_proxy::global_status().map(|st| splash::CallbackProxyStatus {
        listener_port: st.listener_port,
        target_port: st.target_port,
        remaining_secs: st.remaining_secs,
        pending: st.pending,
        delivered: st.delivered,
    })
}

/// Picker account manager selalu dengan status OAuth host +
/// callback proxy persisten (countdown tetap tampil sesudah
/// refresh UI / restart core).
fn picker_html_state(state: &HostState, notice: Option<&str>) -> String {
    splash::picker_html_full(
        &account_cards(state),
        notice,
        oauth_status(state),
        callback_proxy_status(),
    )
}

/// Sinkronkan submenu tray "Ganti akun" dengan daftar akun sekarang.
fn sync_tray_accounts(state: &HostState) {
    tray::set_accounts(
        account_cards(state)
            .iter()
            .map(|card| tray::TrayAccount {
                slug: card.profile.slug.clone(),
                name: card.profile.name.clone(),
                active: card.is_current,
                logged_in: card.login == profile::LoginStatus::LoggedIn,
            })
            .collect(),
    );
}

/// Status login akun token-swap: vault akun ada, atau token aktif
/// sedang terikat akun ini. Bukan kandidat home terisolasi lama.
fn login_status_of(state: &HostState, slug: &str) -> profile::LoginStatus {
    if (slug == state.current.slug && state.ui_signed_in && !state.awaiting_login)
        || vault::vault_has_refresh(&state.data_dir, slug, vault::dpapi_decrypt)
        || (slug == state.token_owner
            && !state.awaiting_login
            && real_home()
                .map(|h| vault::active_token_exists(&h))
                .unwrap_or(false))
    {
        profile::LoginStatus::LoggedIn
    } else {
        profile::LoginStatus::NotLoggedIn
    }
}

/// Decode persen-encoding sederhana untuk nama profil dari IPC splash.
fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Encode komponen URI untuk fragment runtime shim.
fn percent_encode(raw: &str) -> String {
    let mut out = String::new();
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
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

struct SpawnParams {
    generation: u64,
    core_path: PathBuf,
    ide_version: String,
    app_data_dir: String,
    port_timeout: Duration,
    profile: profile::Profile,
    data_dir: PathBuf,
}

fn spawn_in_background(proxy: EventLoopProxy<UserEvent>, params: SpawnParams) {
    std::thread::spawn(move || {
        let generation = params.generation;
        let _ = proxy.send_event(UserEvent::Status(
            generation,
            format!("Menyalakan core ({})…", params.profile.name),
        ));
        // Csrf BARU tiap spawn (termasuk ganti akun / coba lagi).
        let csrf_token = core::new_csrf_token();
        // Token-swap v0.4.1: SATU home/data bersama semua akun.
        // Yang diganti hanya token core sebelum spawn (vault).
        let home_env = Vec::new();
        let app_data_dir = params.app_data_dir.clone();
        let home_dir = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_default();
        match core::spawn_core(
            &core::CoreConfig {
                core_path: params.core_path,
                ide_version: params.ide_version,
                csrf_token: csrf_token.clone(),
                app_data_dir: app_data_dir.clone(),
                profile_slug: params.profile.slug.clone(),
                home_env,
            },
            params.port_timeout,
        ) {
            Ok(running) => {
                // Snapshot storage persisten profil ini (v0.3.0):
                // kecil -> fragment runtime; besar -> evaluate_script
                // sesudah navigasi (getItems shim menunggu snapshot).
                let snapshot = storage::storage_path(&params.data_dir, profile::DEFAULT_SLUG)
                    .map(|path| storage::load_snapshot(&path).to_string_compact())
                    .unwrap_or_else(|| "{}".to_string());
                let sync_snapshot =
                    storage::sync_storage_path(&params.data_dir, profile::DEFAULT_SLUG)
                        .map(|path| storage::load_snapshot(&path).to_string_compact())
                        .unwrap_or_else(|| "{}".to_string());
                let storage_in_fragment =
                    snapshot.len() + sync_snapshot.len() <= storage::MAX_FRAGMENT_SNAPSHOT_BYTES;
                let storage_js = if storage_in_fragment {
                    None
                } else {
                    Some(format!(
                        "if(window.__agySetStorage)window.__agySetStorage({snapshot},{sync_snapshot});"
                    ))
                };
                let storage_fragment = if storage_in_fragment {
                    format!(",\"storage\":{snapshot},\"syncStorage\":{sync_snapshot}")
                } else {
                    ",\"storagePending\":true".to_string()
                };
                // Runtime per-spawn untuk shim lewat fragment (dibersihkan
                // shim dari URL sebelum script UI jalan).
                let runtime = format!(
                    "{{\"csrf\":\"{}\",\"profileSlug\":\"{}\",\"profileName\":\"{}\",\
                     \"home\":\"{}\",\"appDataDir\":\"{}\",\"runtimeDir\":\"{}\"{}}}",
                    json_escape(&csrf_token),
                    json_escape(&params.profile.slug),
                    json_escape(&params.profile.name),
                    json_escape(&home_dir),
                    json_escape(&format!("{home_dir}\\.gemini\\{app_data_dir}")),
                    json_escape(&home_dir),
                    storage_fragment,
                );
                let url = format!(
                    "{}://127.0.0.1:{}/?csrf_token={}#agyhost={}",
                    running.scheme.as_str(),
                    running.port,
                    csrf_token,
                    percent_encode(&runtime)
                );
                let _ = proxy.send_event(UserEvent::Status(
                    generation,
                    "Menghubungkan ke UI…".to_string(),
                ));
                let _ = proxy.send_event(UserEvent::CoreReady(
                    generation,
                    Box::new(running),
                    url,
                    storage_js,
                ));
            }
            Err(message) => {
                let _ = proxy.send_event(UserEvent::CoreFailed(generation, message));
            }
        }
    });
}

fn window_icon() -> Option<tao::window::Icon> {
    tao::window::Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok()
}

/// State host yang berubah selama app jalan (profil, core, generasi).
/// Generasi naik tiap ganti akun/retry/provision supaya hasil spawn
/// lama yang terlambat tidak menimpa state baru.
struct HostState {
    data_dir: PathBuf,
    store: profile::ProfileStore,
    current: profile::Profile,
    core_path: Option<PathBuf>,
    tried_paths: Vec<String>,
    ide_version: String,
    version_warned: bool,
    generation: u64,
    running: Option<Arc<Mutex<core::RunningCore>>>,
    provisioning: bool,
    pending_update: Option<update::UpdateInfo>,
    update_dismissed: bool,
    updating: bool,
    close_to_tray: bool,
    integrated_titlebar: bool,
    zoom_percent: u32,
    low_ram: bool,
    discord_rpc: bool,
    discord_client_id: String,
    google_client_id: String,
    google_client_secret: String,
    oauth_running: bool,
    /// Port listener OAuth host aktif (bukan port core).
    oauth_port: Option<u16>,
    oauth_deadline: Option<Instant>,
    oauth_control: Option<Sender<oauth::OAuthControl>>,
    switch_restarts: u8,
    no_model_reported_generation: u64,
    discord: Option<discord::DiscordHandle>,
    /// Peringatan core/app asing dengan data sama (banner konflik
    /// conversation); None = bersih. Diperbarui sebelum tiap spawn.
    conflict_warning: Option<String>,
    /// Slug akun pemilik token aktif di folder bersama sekarang.
    token_owner: String,
    /// Akun sebelum switch terakhir, buat rollback bila spawn gagal.
    pending_rollback: Option<String>,
    /// UI core melaporkan signed_in (email/plan tampil).
    ui_signed_in: bool,
    /// Layar login UI core sedang tampil (OAuth mungkin berjalan).
    ui_login_screen: bool,
    /// Ringkasan kandidat token terakhir yang di-log (anti spam).
    last_token_candidates: String,
    /// Email terikat akun current (vault/profil), kosong bila baru.
    bound_email: String,
    /// Email signed-in terakhir dari UI current (tidak di-log).
    signed_in_email: String,
    /// Akun current tanpa vault wajib lewat layar login dulu.
    awaiting_login: bool,
    /// Layar login benar-benar terlihat pada spawn current.
    login_screen_seen: bool,
    /// Retry clear bila akun baru langsung signed-in lama.
    fresh_clear_retries: u8,
    /// Email tujuan switch yang menunggu verifikasi UI; token_owner
    /// baru berubah sesudah email UI sama persis.
    pending_verify_email: String,
    /// Tambah akun manual: email akun sebelumnya yang TIDAK boleh
    /// jadi hasil login profil baru (akar profil 2 = akun utama).
    awaiting_previous_email: String,
    awaiting_previous_slug: String,
    /// Slug yang wajib login fresh walau vault lama ada (tambah
    /// akun manual baru / bersihkan sesi): vault lama dibackup,
    /// tidak diinjeksi diam-diam.
    force_fresh_slug: String,
}

impl HostState {
    /// Refresh account manager: rekonsiliasi kartu dari vault
    /// persisten sebelum picker dirender, supaya kartu manual
    /// tidak hilang sesudah refresh UI/restart host.
    fn reconcile_account_cards(&mut self) {
        let restored =
            vault::reconcile_vault_profiles(&self.data_dir, &mut self.store, vault::dpapi_decrypt);
        if !restored.is_empty() {
            host_log!(
                "kartu akun dipulihkan dari vault persisten: {}",
                restored.join(", ")
            );
            self.save_store();
        }
    }

    fn save_store(&self) {
        if let Err(e) = profile::save_store(&self.data_dir, &self.store) {
            host_log!("PERINGATAN: gagal menyimpan profiles.json: {e}");
        }
    }

    fn save_host_settings(&self) {
        save_settings(
            &self.data_dir,
            HostSettings {
                close_to_tray: self.close_to_tray,
                integrated_titlebar: self.integrated_titlebar,
                zoom_percent: self.zoom_percent,
                low_ram: self.low_ram,
                discord_rpc: self.discord_rpc,
                discord_client_id: self.discord_client_id.clone(),
                google_client_id: self.google_client_id.clone(),
                google_client_secret: self.google_client_secret.clone(),
            },
        );
    }

    /// Toggle mode hemat RAM (tray + menu Rustivity): simpan
    /// setting, sinkronkan centang tray, beri tahu user berlaku
    /// sesudah restart.
    fn toggle_low_ram(&mut self) {
        self.low_ram = !self.low_ram;
        tray::set_low_ram(self.low_ram);
        self.save_host_settings();
        host_log!(
            "mode hemat RAM: {} (berlaku sesudah restart)",
            if self.low_ram { "ON" } else { "OFF" }
        );
        win::message_box_info(
            "Rustivity — mode hemat RAM (eksperimental)",
            if self.low_ram {
                "Mode hemat RAM (eksperimental) diaktifkan: heap JS dan cache lebih kecil, GPU tetap hidup (mematikan GPU terbukti menaikkan RAM di sebagian laptop).\n\nRestart AgyHost untuk menerapkannya, lalu ukur lewat tray Lihat pemakaian RAM. Bila tidak turun, matikan lagi dari menu Rustivity atau tray."
            } else {
                "Mode hemat RAM dimatikan (kembali ke default aman, GPU hidup).\n\nRestart AgyHost untuk menerapkannya."
            },
        );
    }

    fn sync_discord(&mut self) {
        if let Some(handle) = &self.discord {
            if let Ok(mut state) = handle.state.lock() {
                state.profile = self.current.name.clone();
            }
        }
    }

    fn toggle_discord_rpc(&mut self) {
        self.discord_rpc = !self.discord_rpc;
        tray::set_discord_rpc(self.discord_rpc);
        self.save_host_settings();
        if self.discord_rpc {
            if self.discord_client_id.trim().is_empty() {
                win::message_box_info(
                    "Rustivity — Discord RPC",
                    "Discord Rich Presence aktif.\n\nBuat app di Discord Developer Portal, upload asset logo bernama rustivity, lalu isi discord_client_id di settings.json AgyHost atau env AGY_DISCORD_CLIENT_ID. Restart AgyHost sesudahnya.",
                );
            } else if self.discord.is_none() {
                self.discord = Some(discord::start(
                    self.discord_client_id.clone(),
                    self.current.name.clone(),
                    env!("CARGO_PKG_VERSION").to_string(),
                ));
            }
        } else if let Some(handle) = self.discord.take() {
            handle.stop();
        }
        host_log!(
            "discord rpc: {}",
            if self.discord_rpc { "ON" } else { "OFF" }
        );
    }

    /// Deteksi Antigravity resmi/core lain yang jalan dengan data
    /// sama (penyebab banner "This conversation is also open in
    /// another app"). Hanya relevan profil default, yang datanya
    /// sama persis dengan app resmi; profil tambahan terisolasi.
    /// Tidak pernah membunuh proses user — hanya peringatan.
    fn refresh_conflict_warning(&mut self) {
        let own_core_pid = self
            .running
            .as_ref()
            .map(|core| core.lock().unwrap().child.id());
        let foreign = win::foreign_antigravity_processes(
            &win::list_processes(),
            std::process::id(),
            own_core_pid,
        );
        if foreign.is_empty() {
            self.conflict_warning = None;
            return;
        }
        let list = foreign
            .iter()
            .map(|p| format!("{} (pid {})", p.exe_name, p.pid))
            .collect::<Vec<_>>()
            .join(", ");
        host_log!(
            "PERINGATAN konflik conversation: proses Antigravity/core asing terdeteksi: {list}"
        );
        self.conflict_warning = Some(format!(
            "Antigravity resmi / core lain terdeteksi sedang jalan: {list}. \
             Conversation yang sama terbuka di dua app bisa konflik \
             (banner \"also open in another app\"). Tutup app resmi / \
             instance lain dulu, lalu pakai satu app saja."
        ));
    }

    /// Snapshot token aktif ke vault akun pemiliknya (byte apa
    /// adanya, DPAPI). Dipanggil sesudah core mati / berkala sesudah
    /// login, supaya token hasil login akun baru tersimpan.
    fn snapshot_active_token(&mut self, slug: &str) -> Result<bool, String> {
        // Akun baru menunggu login / email signed-in tidak sama
        // dengan email terikat: jangan snapshot token lama ke vault.
        // Guard binding ketat semua slug: email UI wajib sama
        // email akun tujuan (bound_email current, atau email
        // profil/vault slug lain). Email kosong = tolak snapshot,
        // inilah akar vault Akun utama tertimpa token akun lain.
        let target_email = if slug == self.current.slug {
            self.bound_email.clone()
        } else {
            self.store
                .find(slug)
                .map(|p| p.email)
                .filter(|e| !e.is_empty())
                .or_else(|| {
                    vault::vault_path(&self.data_dir, slug)
                        .and_then(|path| {
                            vault::load_account_vault(&path, vault::dpapi_decrypt).ok()
                        })
                        .map(|a| a.email)
                })
                .unwrap_or_default()
        };
        if !vault::snapshot_allowed(self.awaiting_login, &target_email, &self.signed_in_email) {
            host_log!(
                "snapshot token akun {slug} dilewati: belum login baru terikat email yang sama"
            );
            return Ok(false);
        }
        let Some(home) = real_home() else {
            return Err("Home user tidak diketahui (USERPROFILE kosong).".into());
        };
        // Identitas store aktif wajib sama email signed-in UI;
        // beda/kosong = tolak, vault tidak tercampur.
        let Some(vault_file) = vault::vault_path(&self.data_dir, slug) else {
            return Err(format!("Slug akun tidak aman: {slug}"));
        };
        // Grant lengkap semua store; email store kosong diikat
        // email UI, email beda ditolak di dalam helper.
        let grant_saved = vault::snapshot_grant_with_email(
            &home,
            &vault_file,
            &self.signed_in_email.clone(),
            vault::dpapi_encrypt,
        )
        .unwrap_or(false);
        let (saved, candidates) = if grant_saved {
            (true, vault::discover_token_candidates(&home))
        } else {
            vault::snapshot_best_token(
                &home,
                &vault_file,
                vault::dpapi_encrypt,
                vault::dpapi_decrypt,
            )?
        };
        // Devlog kandidat: nama file + ukuran saja, tanpa isi/path
        // lengkap user. Hanya saat berubah, snapshot berkala tidak spam.
        let summary = candidates
            .iter()
            .map(|c| {
                format!(
                    "{} ({} B)",
                    c.path.file_name().unwrap_or_default().to_string_lossy(),
                    c.size
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        if summary != self.last_token_candidates {
            self.last_token_candidates = summary.clone();
            host_log!(
                "kandidat token core: {}",
                if summary.is_empty() {
                    "(kosong)".into()
                } else {
                    summary
                }
            );
        }
        if saved {
            if let Ok(mut account) = vault::load_account_vault(&vault_file, vault::dpapi_decrypt) {
                if account.email.is_empty() && !self.signed_in_email.is_empty() {
                    account.email = self.signed_in_email.clone();
                    let _ = vault::save_account_vault(&vault_file, &account, vault::dpapi_encrypt);
                }
                if !account.email.is_empty() {
                    self.store.set_email(slug, &account.email);
                    if slug == self.current.slug {
                        self.current.email = account.email.clone();
                        self.bound_email = account.email;
                    }
                    self.save_store();
                }
            }
        }
        Ok(saved)
    }

    /// Transaksi switch satu jalur (laporan riset): core lama sudah
    /// dimatikan pemanggil + ditunggu exit, snapshot akun lama hanya
    /// bila email UI terikat, refresh grant tujuan, tulis SEMUA
    /// store format benar (anti write-back karena sesudah kill),
    /// spawn sekali oleh pemanggil, verifikasi email UI sesudahnya.
    /// token_owner TIDAK berubah di sini; baru sesudah UI terbukti.
    /// Antigravity resmi (app Electron) sedang jalan? Switch
    /// harus berhenti SEBELUM tulis store: app resmi bisa
    /// write-back kredensial akun lama.
    fn official_app_running(&self) -> Option<String> {
        let own_core_pid = self
            .running
            .as_ref()
            .map(|core| core.lock().unwrap().child.id());
        let foreign = win::foreign_antigravity_processes(
            &win::list_processes(),
            std::process::id(),
            own_core_pid,
        );
        let apps: Vec<String> = foreign
            .iter()
            .filter(|p| p.exe_name.eq_ignore_ascii_case("Antigravity.exe"))
            .map(|p| format!("{} (pid {})", p.exe_name, p.pid))
            .collect();
        if apps.is_empty() {
            None
        } else {
            Some(apps.join(", "))
        }
    }

    /// Rollback grant akun sebelumnya (backup switch / vault-nya)
    /// ke semua store. Dipakai CoreRenew gagal + spawn gagal.
    fn rollback_to(&mut self, previous: &str) -> Result<(), String> {
        let home = real_home().ok_or("Home user tidak diketahui")?;
        let account =
            vault::load_account_vault(&vault::backup_path(&self.data_dir), vault::dpapi_decrypt)
                .or_else(|_| {
                    vault::vault_path(&self.data_dir, previous)
                        .ok_or_else(|| "slug rollback tidak aman".to_string())
                        .and_then(|path| vault::load_account_vault(&path, vault::dpapi_decrypt))
                })?;
        let grant = account
            .to_grant()
            .ok_or("backup grant akun sebelumnya kosong")?;
        let (grant, _mode) = oauth::prepare_switch_grant(
            &self.google_client_id,
            &self.google_client_secret,
            &grant,
        )?;
        credstore::apply_grant(&home, &self.data_dir, &grant, &self.ide_version)?;
        if let Some(profile) = self.store.find(previous) {
            self.current = profile;
        }
        self.token_owner = previous.to_string();
        self.bound_email = grant.email.clone();
        self.current.email = grant.email;
        self.awaiting_login = false;
        self.pending_verify_email.clear();
        Ok(())
    }

    fn prepare_token_for_current(&mut self) -> Result<(), String> {
        if let Some(apps) = self.official_app_running() {
            return Err(format!(
                "Antigravity resmi masih jalan: {apps}. Switch dibatalkan sebelum store kredensial ditulis supaya sesi akun aktif tidak tertimpa. Tutup app Antigravity resmi dulu (cek system tray), lalu klik akun tujuan lagi."
            ));
        }
        let home = real_home()
            .ok_or_else(|| "Home user tidak diketahui (USERPROFILE kosong).".to_string())?;
        let slugs: Vec<String> = self.store.profiles.iter().map(|p| p.slug.clone()).collect();
        let target = self.current.slug.clone();
        for slug in vault::migrate_legacy_profiles_except(
            &self.data_dir,
            &slugs,
            &target,
            vault::dpapi_encrypt,
        ) {
            host_log!("migrasi token profil lama {slug} -> vault (folder lama tidak dihapus)");
        }
        // Adopsi vault yatim warisan bug slug import untuk akun ini.
        if let Some(email) = (!self.current.email.is_empty()).then(|| self.current.email.clone()) {
            for orphan in [
                profile::slugify(email.split('@').next().unwrap_or("")),
                profile::slugify(&email),
            ] {
                if vault::adopt_orphan_vault(&self.data_dir, &orphan, &target) {
                    host_log!("vault yatim slug {orphan} diadopsi ke akun {target}");
                }
            }
        }
        let previous = self.token_owner.clone();
        // Email akun sebelumnya ditangkap SEBELUM clear/switch dari
        // semua sumber terikat; hasil login profil baru wajib beda.
        let previous_email = [
            self.signed_in_email.clone(),
            self.bound_email.clone(),
            self.store
                .find(&previous)
                .map(|p| p.email)
                .unwrap_or_default(),
            vault::vault_path(&self.data_dir, &previous)
                .and_then(|path| vault::load_account_vault(&path, vault::dpapi_decrypt).ok())
                .map(|a| a.email)
                .unwrap_or_default(),
            credstore::read_active_grant(&home)
                .ok()
                .flatten()
                .map(|g| g.email)
                .unwrap_or_default(),
            self.awaiting_previous_email.clone(),
        ]
        .into_iter()
        .find(|e| e.contains('@'))
        .unwrap_or_default();
        host_log!(
            "urutan switch: target={target} previous-terverifikasi={previous} previous-email-fp={} force-fresh={}",
            credstore::email_fingerprint(&previous_email),
            self.force_fresh_slug == target
        );
        if previous != target && self.store.find(&previous).is_some() {
            if self.ui_signed_in && self.snapshot_active_token(&previous)? {
                host_log!("token akun lama {previous} di-snapshot ke vault sebelum switch");
            }
            // Backup grant previous selalu (rollback tambah akun
            // manual bila hasil login ternyata email lama lagi).
            let backup = vault::backup_path(&self.data_dir);
            if let Some(vault_file) = vault::vault_path(&self.data_dir, &previous) {
                if let Ok(account) = vault::load_account_vault(&vault_file, vault::dpapi_decrypt) {
                    let _ = vault::save_account_vault(&backup, &account, vault::dpapi_encrypt);
                }
            }
        }
        // Tambah akun manual baru / bersihkan sesi: vault lama slug
        // ini TIDAK boleh diinjeksi (itu jalan profil 2 masuk akun
        // utama). Backup ke vault-backup, lalu wajib login fresh.
        let force_fresh = self.force_fresh_slug == target;
        if force_fresh {
            if let Some(vault_file) = vault::vault_path(&self.data_dir, &target) {
                if vault_file.is_file() {
                    let backup_dir = self.data_dir.join("vault-backup");
                    let _ = std::fs::create_dir_all(&backup_dir);
                    let dest = backup_dir.join(format!("{target}-{}.bin", profile::now_epoch()));
                    match std::fs::rename(&vault_file, &dest)
                        .or_else(|_| std::fs::copy(&vault_file, &dest).map(|_| ()))
                    {
                        Ok(()) => {
                            let _ = std::fs::remove_file(&vault_file);
                            host_log!(
                                "vault lama akun {target} dibackup sebelum login fresh manual"
                            );
                        }
                        Err(e) => {
                            return Err(format!(
                                "Vault lama akun {target} gagal dibackup sebelum login fresh: {e}"
                            ));
                        }
                    }
                }
            }
            self.force_fresh_slug.clear();
        }
        if vault::vault_exists(&self.data_dir, &target) {
            let vault_file = vault::vault_path(&self.data_dir, &target)
                .ok_or_else(|| format!("Slug akun tidak aman: {target}"))?;
            let account = vault::load_account_vault(&vault_file, vault::dpapi_decrypt)?;
            let mut grant = account.to_grant().ok_or_else(|| {
                format!(
                    "Vault akun {target} tidak punya refresh_token; login resmi akun itu lalu simpan ulang, atau import JSON valid."
                )
            })?;
            if grant.email.is_empty() {
                grant.email = self.current.email.clone();
            }
            if grant.email.is_empty() {
                return Err(format!(
                    "Vault akun {target} tidak terikat email; import ulang JSON email+refresh_token yang valid."
                ));
            }
            // Grant aktif lebih segar dari vault (core rotasi
            // refresh lalu host End Task sebelum snapshot): jangan
            // timpa store valid dengan vault basi. Snapshot grant
            // aktif ke vault, spawn tanpa injeksi ulang.
            let active = credstore::read_active_grant(&home).ok().flatten();
            host_log!(
                "diagnostik startup akun {target}: vault-refresh={} vault-expiry={} aktif-email-fp={} aktif-expiry={} aktif-lebih-segar={}",
                !grant.refresh_token.trim().is_empty(),
                grant.expiry_epoch,
                credstore::email_fingerprint(
                    active.as_ref().map(|g| g.email.as_str()).unwrap_or("")
                ),
                active.as_ref().map(|g| g.expiry_epoch).unwrap_or(0),
                active_grant_fresher(&grant, active.as_ref())
            );
            if active_grant_fresher(&grant, active.as_ref()) {
                let active = active.unwrap();
                let mut saved = vault::AccountVault::from_grant(&active);
                if saved.project_id.is_empty() {
                    saved.project_id = account.project_id.clone();
                }
                vault::save_account_vault(&vault_file, &saved, vault::dpapi_encrypt)?;
                host_log!(
                    "grant aktif akun {target} lebih segar dari vault; di-snapshot ke vault, store tidak ditimpa, spawn tanpa login"
                );
                self.awaiting_login = false;
                self.awaiting_previous_email.clear();
                self.awaiting_previous_slug.clear();
                self.bound_email = active.email.clone();
                self.pending_verify_email = active.email.clone();
                self.current.email = active.email.clone();
                self.store.set_email(&target, &active.email);
                self.save_store();
                self.ui_signed_in = false;
                self.ui_login_screen = false;
                self.login_screen_seen = false;
                self.signed_in_email.clear();
                self.pending_rollback =
                    pending_rollback_for(&previous, &target, self.store.find(&previous).is_some());
                return Ok(());
            }
            // Access segar dipakai langsung; kedaluwarsa tanpa
            // secret ditulis wrapper expiry lampau dan core resmi
            // me-renew sendiri. Switch tidak mentok client_secret.
            let (fresh, mode) = oauth::prepare_switch_grant(
                &self.google_client_id,
                &self.google_client_secret,
                &grant,
            )?;
            host_log!("switch {target}: mode grant {mode:?} (nilai token tidak dicatat)");
            if mode == oauth::SwitchGrantMode::HostRefresh {
                // Simpan grant segar (refresh bisa berotasi) ke vault.
                let mut saved = vault::AccountVault::from_grant(&fresh);
                if saved.project_id.is_empty() {
                    saved.project_id = account.project_id.clone();
                }
                vault::save_account_vault(&vault_file, &saved, vault::dpapi_encrypt)?;
            }
            let report = credstore::apply_grant(&home, &self.data_dir, &fresh, &self.ide_version)?;
            host_log!(
                "switch {target}: store ditulis [{}], backup [{}]{}",
                report.written.join(", "),
                report.backed_up.join(", "),
                if report.warnings.is_empty() {
                    String::new()
                } else {
                    format!("; peringatan [{}]", report.warnings.join("; "))
                }
            );
            self.awaiting_login = false;
            self.awaiting_previous_email.clear();
            self.awaiting_previous_slug.clear();
            self.bound_email = fresh.email.clone();
            self.pending_verify_email = fresh.email.clone();
            self.current.email = fresh.email.clone();
            self.store.set_email(&target, &fresh.email);
            self.save_store();
        } else if previous != target || self.awaiting_login || force_fresh {
            // Akun baru tanpa vault / login fresh manual: deep-clear
            // SEMUA store (file token, CredMan, state.vscdb,
            // app_storage, sesi/storage) lalu VERIFIKASI identitas
            // kosong sebelum spawn. Gagal bersih = spawn dibatalkan.
            host_log!(
                "diagnostik tambah-akun SEBELUM clear target={target}: [{}]",
                credstore::active_identity_diagnostics(&home).join(", ")
            );
            let clear = credstore::clear_credential_stores(&home, &self.data_dir)?;
            let report = vault::deep_clear_session(&home, &self.data_dir.clone())?;
            let diagnostics = credstore::verify_no_active_identity(&home).map_err(|e| {
                format!("Tambah akun manual dibatalkan sebelum spawn: {e}. Tutup Antigravity resmi, lalu coba lagi; log diagnostik ada di log host.")
            })?;
            host_log!(
                "tambah/switch akun tanpa vault {target}: kredensial [{}], token dihapus [{}], file sesi dibackup [{}], kunci auth storage [{}], credential manager [{}]; diagnostik SESUDAH clear [{}]; spawn core wajib Welcome + email kartu kosong",
                clear.written.join(", "),
                report.removed.join(", "),
                report.backed_up.join(", "),
                report.purged_storage_keys.join(", "),
                report.credential_targets.join(", "),
                diagnostics.join(", ")
            );
            self.awaiting_login = true;
            self.awaiting_previous_email = previous_email.clone();
            self.awaiting_previous_slug = if previous.is_empty() {
                self.awaiting_previous_slug.clone()
            } else {
                previous.clone()
            };
            self.bound_email.clear();
            self.pending_verify_email.clear();
            self.current.email.clear();
            self.store.set_email(&target, "");
            self.save_store();
            // Verifikasi email kartu benar-benar kosong.
            let card_email = self
                .store
                .find(&target)
                .map(|p| p.email)
                .unwrap_or_default();
            if !card_email.is_empty() || !self.bound_email.is_empty() {
                return Err(format!(
                    "Email kartu akun {target} belum kosong sesudah deep-clear; spawn dibatalkan supaya tidak masuk akun lama."
                ));
            }
        } else {
            // Start pertama akun lama tanpa vault: jangan utak-atik
            // store; snapshot menunggu signed-in UI terikat email.
            self.awaiting_login = false;
            self.bound_email = self.current.email.clone();
            self.pending_verify_email = self.current.email.clone();
            host_log!("start akun {target} tanpa vault; snapshot menunggu signed-in UI");
        }
        self.ui_signed_in = false;
        self.ui_login_screen = false;
        self.login_screen_seen = false;
        self.signed_in_email.clear();
        self.pending_rollback =
            pending_rollback_for(&previous, &target, self.store.find(&previous).is_some()).or_else(
                || {
                    pending_rollback_for(
                        &self.awaiting_previous_slug.clone(),
                        &target,
                        self.store.find(&self.awaiting_previous_slug).is_some(),
                    )
                },
            );
        Ok(())
    }

    /// Snapshot grant lengkap sebelum host/core ditutup (close,
    /// tray quit, relaunch, update). End Task tidak bisa dicegah,
    /// jadi snapshot berkala + grant aktif segar di startup yang
    /// menjaga sesi; jalur tutup normal wajib snapshot dulu.
    fn snapshot_before_exit(&mut self) {
        if self.ui_signed_in && !self.awaiting_login && self.running.is_some() {
            match self.snapshot_active_token(&self.current.slug.clone()) {
                Ok(saved) => host_log!(
                    "snapshot grant akun {} sebelum tutup: {}",
                    self.current.slug,
                    if saved { "tersimpan" } else { "dilewati" }
                ),
                Err(e) => host_log!("PERINGATAN: snapshot sebelum tutup gagal: {e}"),
            }
        }
    }

    fn stop_core(&mut self, allowed: &AllowedOrigin) {
        if let Some(old) = &self.running {
            let mut guard = old.lock().unwrap();
            host_log!(
                "stop core profil {} (pid {}) sebelum ganti profil/spawn ulang",
                self.current.slug,
                guard.child.id()
            );
            guard.shutdown();
        }
        self.running = None;
        *allowed.lock().unwrap() = None;
    }

    /// Deteksi versi + peringatan bug SSD sekali per core yang ditemukan.
    fn refresh_version(&mut self, override_version: Option<&str>) {
        let Some(core_path) = &self.core_path else {
            return;
        };
        self.ide_version = override_version
            .map(str::to_string)
            .or_else(|| core::detect_ide_version(core_path))
            .unwrap_or_else(|| {
                host_log!(
                    "PERINGATAN: versi Antigravity tidak terdeteksi; pakai 0.0.0. \
                     Gunakan --ide-version <versi> bila UI menolak."
                );
                "0.0.0".to_string()
            });
        if self.version_warned {
            return;
        }
        self.version_warned = true;
        match core::parse_version(&self.ide_version) {
            Some(version) if version < core::MIN_SAFE_VERSION => {
                let message = format!(
                    "PERINGATAN BUG SSD: Antigravity terdeteksi versi {}, \
                     di bawah 2.40.1.\n\n\
                     Versi lama punya bug fatal: task log command background \
                     di-rewrite penuh kira-kira tiap detik dan bisa menulis \
                     ratusan GB ke SSD dalam beberapa jam.\n\n\
                     Update Antigravity resmi ke 2.40.1+ dulu sebelum memakai \
                     host ini untuk command background panjang. Host tetap \
                     dilanjutkan atas risiko sendiri.",
                    self.ide_version
                );
                host_log!("{message}");
                win::message_box("AgyHost — peringatan bug SSD", &message);
            }
            Some(_) => {
                host_log!(
                    "versi Antigravity {} >= 2.40.1 (fix bug SSD)",
                    self.ide_version
                );
            }
            None => {
                host_log!(
                    "versi '{}' tidak bisa diparse; cek bug SSD manual",
                    self.ide_version
                );
            }
        }
    }
}

/// Validasi URL callback login yang ditempel user: hanya
/// http://localhost:<port>/auth/callback?<query> atau 127.0.0.1.
/// Mengembalikan (port, path+query). Query tidak pernah di-log.
fn parse_auth_callback(raw: &str) -> Result<(u16, String), String> {
    callback_proxy::parse_callback_url(raw)
}

/// Guard tambah akun manual: email hasil login fresh wajib ada,
/// beda dari email akun sebelumnya, dan tidak duplikat kartu lain.
fn fresh_login_email_allowed(previous_email: &str, other_emails: &[String], email: &str) -> bool {
    email.contains('@')
        && (previous_email.is_empty() || !previous_email.eq_ignore_ascii_case(email))
        && !other_emails
            .iter()
            .any(|e| !e.is_empty() && e.eq_ignore_ascii_case(email))
}

/// Tujuan callback manual: handler OAuth host bila sesi OAuth
/// host aktif, selain itu listener core. Port URL yang beda dari
/// port listener host = mismatch (callback sesi lama), bukan
/// diteruskan ke core.
#[derive(Debug, PartialEq, Eq)]
enum CallbackRoute {
    OAuthHost,
    Core,
    OAuthPortMismatch(u16),
}

fn callback_route(oauth_port: Option<u16>, url_port: u16) -> CallbackRoute {
    match oauth_port {
        Some(port) if port == url_port => CallbackRoute::OAuthHost,
        Some(port) => CallbackRoute::OAuthPortMismatch(port),
        None => CallbackRoute::Core,
    }
}

/// Status OAuth host untuk account manager (port + countdown).
fn oauth_status(state: &HostState) -> Option<splash::OAuthStatus> {
    if !state.oauth_running {
        return None;
    }
    let port = state.oauth_port?;
    let remaining = state
        .oauth_deadline
        .map(|d| d.saturating_duration_since(Instant::now()).as_secs())
        .unwrap_or(oauth::LISTENER_TIMEOUT_SECS);
    Some(splash::OAuthStatus {
        port,
        remaining_secs: remaining,
    })
}

/// Loop guard switch: maksimal 1 restart otomatis.
fn switch_restart_allowed(restarts: u8) -> bool {
    restarts < 1
}

/// Event auth hanya berlaku untuk generation core yang sedang jalan;
/// signed-in generasi lama tidak boleh mereset loop guard.
fn auth_event_current(event_generation: u64, current_generation: u64) -> bool {
    event_generation == current_generation && event_generation != 0
}

/// Startup/switch: grant aktif di store core bisa LEBIH SEGAR dari
/// vault (core me-renew + rotasi refresh token, lalu host di-End
/// Task sebelum snapshot). Menimpa store dengan vault basi = sesi
/// valid berubah Welcome/logout. Email sama + expiry aktif >=
/// vault + refresh beda/kosong di vault -> pakai grant aktif dan
/// snapshot ke vault, jangan injeksi vault basi.
fn active_grant_fresher(vault: &credstore::Grant, active: Option<&credstore::Grant>) -> bool {
    let Some(active) = active else { return false };
    !active.refresh_token.trim().is_empty()
        && !active.email.is_empty()
        && active.email.eq_ignore_ascii_case(&vault.email)
        && active.expiry_epoch >= vault.expiry_epoch
        && active.refresh_token != vault.refresh_token
}

/// Rollback pending hanya untuk switch antar akun berbeda.
/// Startup akun yang sama (previous == target) tidak boleh
/// rollback/stop core saat layar login tampil sesaat.
fn pending_rollback_for(previous: &str, target: &str, previous_exists: bool) -> Option<String> {
    if previous.is_empty() || previous == target || !previous_exists {
        None
    } else {
        Some(previous.to_string())
    }
}

fn main() {
    let data_dir = host_data_dir();
    let log_path = data_dir.join("logs").join("agy-host.log");
    log::init(&log_path);
    host_log!(concat!(
        "=== AgyHost v",
        env!("CARGO_PKG_VERSION"),
        " start ==="
    ));
    update::cleanup_old_exe();

    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => fatal(&message),
    };

    // Bersihkan trash hapus profil yang kemarin terkunci.
    let trashed = profile::cleanup_profile_trash(&data_dir);
    if trashed > 0 {
        host_log!("{trashed} folder trash profil lama dibersihkan");
    }

    let mut store = profile::load_store(&data_dir);
    // Kartu akun manual tidak boleh hilang sesudah restart host:
    // rekonsiliasi dari vault persisten + profiles.json backup.
    let restored = vault::reconcile_vault_profiles(&data_dir, &mut store, vault::dpapi_decrypt);
    if !restored.is_empty() {
        host_log!(
            "kartu akun dipulihkan dari vault persisten: {}",
            restored.join(", ")
        );
        if let Err(e) = profile::save_store(&data_dir, &store) {
            host_log!("PERINGATAN: gagal menyimpan profiles.json hasil rekonsiliasi: {e}");
        }
    }

    if args.list_profiles {
        win::attach_parent_console();
        println!("Profil AgyHost (data: {}):", data_dir.display());
        for card in profile::account_cards(
            &store,
            &store.last_profile,
            &data_dir,
            real_home().as_deref(),
        ) {
            let marker = if card.is_last {
                " (terakhir dipakai)"
            } else {
                ""
            };
            println!(
                "- {} [{}] — {}{marker}",
                card.profile.name,
                card.profile.slug,
                card.login.label()
            );
        }
        return;
    }

    if args.check_update {
        win::attach_parent_console();
        println!("AgyHost v{}", update::current_version());
        match update::check_for_update_fresh() {
            Ok(outcome) => {
                println!("Sumber cek: {}", outcome.source);
                match outcome.latest {
                    Some(latest) => println!("Terbaru di GitHub Releases: v{latest}"),
                    None => println!("Tidak ada rilis valid di GitHub Releases."),
                }
                match outcome.update {
                    Some(info) => {
                        println!("Update tersedia: v{}", info.version);
                        println!("Download: {}", info.download_url);
                        println!("Catatan rilis: {}", info.html_url);
                        if info.digest.is_some() {
                            println!("Atau buka AgyHost dan klik Update sekarang di banner.");
                        } else {
                            println!(
                                "Digest API tidak tersedia (jalur fallback):                                  update otomatis tidak dipasang tanpa verifikasi,                                  download manual dari halaman Releases."
                            );
                        }
                    }
                    None => println!("Sudah versi terbaru."),
                }
            }
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        return;
    }

    if args.install_cli {
        win::attach_parent_console();
        match cli::install_cli(&data_dir) {
            Ok(summary) => {
                println!("{summary}");
                return;
            }
            Err(message) => fatal(&message),
        }
    }

    // Profil awal: --profile eksplisit, atau terakhir dipakai.
    let initial_slug = args
        .profile
        .clone()
        .unwrap_or_else(|| store.last_profile.clone());
    let Some(initial_profile) = store.find(&initial_slug) else {
        fatal(&format!(
            "Profil \"{initial_slug}\" tidak ditemukan.\n\n\
             Lihat daftar profil: AgyHost.exe --list-profiles"
        ));
    };
    // Pemilih ditampilkan bila >1 profil dan user tidak memaksa --profile.
    let show_picker_first = args.profile.is_none() && !store.profiles.is_empty();

    // Locate core; belum ada BUKAN fatal lagi — first-run provision.
    let (core_path, tried_paths) = match core::locate_core(args.core_override.as_deref()) {
        Ok(path) => {
            host_log!("core ditemukan: {}", path.display());
            (Some(path), Vec::new())
        }
        Err(tried) => {
            host_log!("core tidak ditemukan; first-run provision ditawarkan");
            (
                None,
                tried
                    .iter()
                    .map(|p| format!("- {}", p.display()))
                    .collect::<Vec<_>>(),
            )
        }
    };

    // Single-instance (v0.3.1): instance kedua fokuskan jendela
    // instance pertama lalu keluar, jangan spawn core kedua.
    // Mode CLI di atas (--list-profiles/--check-update/--install-cli)
    // tetap boleh jalan berdampingan.
    let mut instance_guard = match win::acquire_single_instance() {
        Some(guard) => Some(guard),
        None => {
            host_log!(
                "instance AgyHost lain sudah jalan; fokuskan jendelanya, instance ini keluar"
            );
            win::focus_existing_instance();
            return;
        }
    };

    let host_settings = load_settings(&data_dir);
    let initial_token_owner = store.last_profile.clone();
    let mut state = HostState {
        data_dir: data_dir.clone(),
        store,
        current: initial_profile,
        core_path,
        tried_paths,
        ide_version: "0.0.0".to_string(),
        version_warned: false,
        generation: 0,
        running: None,
        provisioning: false,
        pending_update: None,
        update_dismissed: false,
        updating: false,
        close_to_tray: host_settings.close_to_tray,
        integrated_titlebar: !args.native_titlebar && host_settings.integrated_titlebar,
        zoom_percent: host_settings.zoom_percent,
        low_ram: args.low_ram || host_settings.low_ram,
        discord_rpc: host_settings.discord_rpc,
        discord_client_id: host_settings.discord_client_id.clone(),
        google_client_id: host_settings.google_client_id.clone(),
        google_client_secret: host_settings.google_client_secret.clone(),
        oauth_running: false,
        oauth_port: None,
        oauth_deadline: None,
        oauth_control: None,
        switch_restarts: 0,
        no_model_reported_generation: 0,
        discord: None,
        conflict_warning: None,
        token_owner: initial_token_owner,
        pending_rollback: None,
        ui_signed_in: false,
        ui_login_screen: false,
        last_token_candidates: String::new(),
        bound_email: String::new(),
        signed_in_email: String::new(),
        awaiting_login: false,
        login_screen_seen: false,
        fresh_clear_retries: 0,
        pending_verify_email: String::new(),
        awaiting_previous_email: String::new(),
        awaiting_previous_slug: String::new(),
        force_fresh_slug: String::new(),
    };
    if state.discord_rpc && !state.discord_client_id.trim().is_empty() {
        state.discord = Some(discord::start(
            state.discord_client_id.clone(),
            state.current.name.clone(),
            env!("CARGO_PKG_VERSION").to_string(),
        ));
    }
    state.refresh_version(args.ide_version_override.as_deref());
    state.refresh_conflict_warning();

    // Jendela + splash/picker/provision langsung.
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let window = match WindowBuilder::new()
        .with_title("Rustivity (AgyHost)")
        .with_inner_size(tao::dpi::LogicalSize::new(1400.0, 900.0))
        .with_window_icon(window_icon())
        // Terpadu: frameless, menu bar UI core jadi baris teratas.
        .with_decorations(!state.integrated_titlebar)
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(e) => fatal(&format!("Gagal membuat jendela: {e}")),
    };

    if state.integrated_titlebar {
        #[cfg(windows)]
        {
            use tao::platform::windows::WindowExtWindows;
            win::install_frameless(window.hwnd());
        }
        host_log!("title bar terpadu aktif (frameless, tombol overlay sebaris menu)");
    }

    let home_dir = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let shim_js = shim::build_shim(&shim::ShimConfig {
        csrf_token: core::new_csrf_token(),
        ide_version: state.ide_version.clone(),
        home_dir: home_dir.clone(),
        tmp_dir: std::env::temp_dir().to_string_lossy().into_owned(),
        app_data_dir: format!("{home_dir}\\.gemini\\{}", args.app_data_dir),
        integrated_titlebar: state.integrated_titlebar,
        zoom_percent: state.zoom_percent,
    });

    let log_path_text = log_path.to_string_lossy().into_owned();
    let initial_html = if state.core_path.is_none() {
        splash::provision_html(&state.tried_paths, &log_path_text)
    } else if show_picker_first {
        picker_html_state(&state, None)
    } else {
        splash::splash_html()
    };

    let allowed: AllowedOrigin = Arc::new(Mutex::new(None));
    let allowed_nav = Arc::clone(&allowed);
    let allowed_new_window = Arc::clone(&allowed);
    let ipc_proxy = event_loop.create_proxy();

    let mut web_context = WebContext::new(Some(data_dir.join("webview2")));
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_html(initial_html)
        .with_background_color((43, 3, 6, 255))
        .with_initialization_script_for_main_only(shim_js, true)
        .with_devtools(true) // selalu aktif: tray DevTools + --devtools sama-sama membuka
        .with_autoplay(true)
        .with_clipboard(true)
        .with_permission_handler(|kind| match kind {
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .with_ipc_handler(move |request| {
            let body = request.body().clone();
            if let Some(url) = body.strip_prefix("openUrl:") {
                open_external_checked(url);
            } else if let Some(action) = body.strip_prefix("window:") {
                let _ = ipc_proxy.send_event(UserEvent::WindowControl(action.to_string()));
            } else if body == "openSettings:notifications" {
                host_log!("buka pengaturan notifikasi Windows");
                win::open_external("ms-settings:notifications");
            } else if body == "openSettings:mic" {
                host_log!("buka pengaturan privasi mikrofon Windows");
                win::open_external("ms-settings:privacy-microphone");
            } else if let Some(rest) = body.strip_prefix("dialog:open:") {
                let mut parts = rest.split(':');
                if let (Some(id), Some(multiple)) = (
                    parts.next().and_then(|v| v.parse::<u64>().ok()),
                    parts.next(),
                ) {
                    let _ = ipc_proxy.send_event(UserEvent::DialogOpen(id, multiple == "1"));
                }
            } else if body == "retry:" {
                let _ = ipc_proxy.send_event(UserEvent::Retry);
            } else if body == "switchAccount:" {
                let _ = ipc_proxy.send_event(UserEvent::SwitchAccount);
            } else if let Some(slug) = body.strip_prefix("profile:select:") {
                host_log!("ipc profile:select slug={slug}");
                let _ = ipc_proxy.send_event(UserEvent::SelectProfile(slug.to_string()));
            } else if body == "profile:add-google" {
                let _ = ipc_proxy.send_event(UserEvent::AddGoogleAccount);
            } else if body == "profile:cancel-google" {
                let _ = ipc_proxy.send_event(UserEvent::CancelGoogleAccount);
            } else if body == "profile:repair-binding" {
                let _ = ipc_proxy.send_event(UserEvent::RepairBinding);
            } else if let Some(url) = body.strip_prefix("auth:callback:") {
                // URL callback berisi state/code: jangan pernah di-log.
                let _ = ipc_proxy.send_event(UserEvent::AuthCallback(percent_decode(url)));
            } else if let Some(rest) = body.strip_prefix("auth:") {
                // auth:<generation>:signed-in:<email> / login-screen /
                // clear / no-model. Generation guard anti event basi.
                let mut parts = rest.splitn(3, ':');
                let generation: u64 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                match (parts.next(), parts.next()) {
                    (Some("signed-in"), Some(email)) => {
                        let _ = ipc_proxy
                            .send_event(UserEvent::AuthSignedIn(generation, percent_decode(email)));
                    }
                    (Some("login-screen"), _) => {
                        let _ = ipc_proxy.send_event(UserEvent::AuthLoginScreen(generation));
                    }
                    (Some("clear"), _) => {
                        let _ = ipc_proxy.send_event(UserEvent::AuthClear(generation));
                    }
                    (Some("no-model"), _) => {
                        let _ = ipc_proxy.send_event(UserEvent::AuthNoModel(generation));
                    }
                    _ => {}
                }
            } else if let Some(name) = body.strip_prefix("profile:add:") {
                let name = percent_decode(name);
                host_log!("ipc profile:add nama={name:?}");
                let _ = ipc_proxy.send_event(UserEvent::AddProfile(name));
            } else if let Some(raw) = body.strip_prefix("profile:import:") {
                host_log!("ipc profile:import (isi file tidak dicatat)");
                let _ = ipc_proxy.send_event(UserEvent::ImportProfiles(percent_decode(raw)));
            } else if let Some(slug) = body.strip_prefix("profile:export:") {
                host_log!("ipc profile:export slug={slug} (nilai token tidak dicatat)");
                let _ = ipc_proxy.send_event(UserEvent::ExportProfiles(slug.to_string()));
            } else if let Some(slug) = body.strip_prefix("profile:delete:") {
                host_log!("ipc profile:delete slug={slug}");
                let _ = ipc_proxy.send_event(UserEvent::DeleteProfile(slug.to_string()));
            } else if body == "update:check" {
                let _ = ipc_proxy.send_event(UserEvent::CheckUpdate);
            } else if body == "settings:toggleLowRam" {
                let _ = ipc_proxy.send_event(UserEvent::ToggleLowRam);
            } else if body == "settings:toggleDiscordRpc" {
                let _ = ipc_proxy.send_event(UserEvent::ToggleDiscordRpc);
            } else if let Some(name) = body.strip_prefix("rpc:project:") {
                let _ = ipc_proxy.send_event(UserEvent::RpcProject(percent_decode(name)));
            } else if body == "projects:recover" {
                let _ = ipc_proxy.send_event(UserEvent::RecoverProjects);
            } else if body == "session:deep-clear" {
                let _ = ipc_proxy.send_event(UserEvent::DeepClearSession);
            } else if let Some(name) = body.strip_prefix("rpc:model:") {
                let _ = ipc_proxy.send_event(UserEvent::RpcModel(percent_decode(name)));
            } else if body == "update:now" {
                let _ = ipc_proxy.send_event(UserEvent::UpdateNow);
            } else if body == "update:dismiss" {
                let _ = ipc_proxy.send_event(UserEvent::UpdateDismiss);
            } else if body == "update:openReleases" {
                open_external_checked(update::RELEASES_PAGE);
            } else if body == "provision:download" {
                let _ = ipc_proxy.send_event(UserEvent::ProvisionDownload);
            } else if body == "provision:openDownloadPage" {
                open_external_checked(provision::DOWNLOAD_PAGE);
            } else if let Some(rest) = body.strip_prefix("storage:update:") {
                // storage:update:<slug>:<changes json ter-encode>
                if let Some((slug, encoded)) = rest.split_once(':') {
                    let _ = ipc_proxy.send_event(UserEvent::StorageUpdate(
                        slug.to_string(),
                        false,
                        percent_decode(encoded),
                    ));
                }
            } else if let Some(rest) = body.strip_prefix("storage:sync:") {
                if let Some((slug, encoded)) = rest.split_once(':') {
                    let _ = ipc_proxy.send_event(UserEvent::StorageUpdate(
                        slug.to_string(),
                        true,
                        percent_decode(encoded),
                    ));
                }
            } else if let Some(message) = body.strip_prefix("log:") {
                crate::log::line(&format!("[ui] {message}"));
            } else {
                crate::log::line(&format!("[ui ipc tidak dikenal] {body}"));
            }
        })
        .with_navigation_handler(move |url| {
            if is_loopback_core_url(&url, &allowed_nav)
                || url == "about:blank"
                || url.starts_with("data:")
                || url.starts_with("blob:")
            {
                true
            } else if is_loopback_wrong_scheme(&url, &allowed_nav) {
                host_log!(
                    "navigasi loopback skema salah diblokir: {}",
                    core::redact_sensitive(&url)
                );
                false
            } else {
                open_external_checked(&url);
                false
            }
        })
        .with_new_window_req_handler(move |url, _features| {
            if is_loopback_core_url(&url, &allowed_new_window) {
                NewWindowResponse::Allow
            } else if is_loopback_wrong_scheme(&url, &allowed_new_window) {
                host_log!(
                    "window.open loopback skema salah diblokir: {}",
                    core::redact_sensitive(&url)
                );
                NewWindowResponse::Deny
            } else {
                open_external_checked(&url);
                NewWindowResponse::Deny
            }
        });

    // Lihat README "Risiko sertifikat loopback": argumen harus ditentukan
    // sebelum skema core diketahui; navigasi dikunci ke origin probe.
    #[cfg(windows)]
    let builder = builder.with_additional_browser_args(browser_args(state.low_ram));
    host_log!(
        "mode hemat RAM: {}",
        if state.low_ram {
            "ON (GPU WebView2 mati, heap 128 MB)"
        } else {
            "default aman (GPU hidup, heap 256 MB)"
        }
    );

    let webview = match builder.build(&window) {
        Ok(webview) => webview,
        Err(e) => fatal(&format!(
            "Gagal membuat WebView2: {e}\n\n\
             Pastikan Microsoft Edge WebView2 Runtime terinstall \
             (bawaan Windows 11; di Windows 10 install dari Microsoft)."
        )),
    };

    // Zoom tersimpan diterapkan ke WebView2 native sejak splash.
    if let Err(e) = webview.zoom(state.zoom_percent as f64 / 100.0) {
        host_log!(
            "PERINGATAN: gagal menerapkan zoom {}%: {e}",
            state.zoom_percent
        );
    } else {
        host_log!("zoom awal {}% diterapkan", state.zoom_percent);
    }

    let proxy = event_loop.create_proxy();
    let app_data_dir_arg = args.app_data_dir.clone();
    let port_timeout = Duration::from_secs(args.port_timeout_secs);
    let core_override = args.core_override.clone();
    let ide_version_override = args.ide_version_override.clone();

    // Start awal: picker/provision menunggu klik; selain itu spawn.
    if state.core_path.is_some() && !show_picker_first {
        if let Err(e) = state.prepare_token_for_current() {
            fatal(&format!("Gagal menyiapkan token akun: {e}"));
        }
        state.generation += 1;
        state.store.mark_used(&state.current.slug.clone());
        state.save_store();
        spawn_in_background(
            proxy.clone(),
            SpawnParams {
                generation: state.generation,
                core_path: state.core_path.clone().unwrap(),
                ide_version: state.ide_version.clone(),
                app_data_dir: app_data_dir_arg.clone(),
                port_timeout,
                profile: state.current.clone(),
                data_dir: state.data_dir.clone(),
            },
        );
    }
    host_log!(
        "jendela tampil (core_ada={}, picker={}, profil={})",
        state.core_path.is_some(),
        show_picker_first,
        state.current.slug
    );

    // System tray: klik kiri tampilkan jendela, klik kanan menu.
    // Aksi diteruskan ke event loop; core tidak disentuh dari WndProc.
    let tray_proxy = proxy.clone();
    let mut tray_icon = tray::install(
        move |action| {
            let _ = tray_proxy.send_event(UserEvent::Tray(action));
        },
        state.close_to_tray,
        state.integrated_titlebar,
        state.low_ram,
    );
    if tray_icon.is_none() {
        host_log!("tray tidak tersedia; tutup jendela = keluar seperti biasa");
    }
    sync_tray_accounts(&state);

    // Cek update di background saat splash/pemilih tampil; tidak
    // memblokir start core. Gagal (offline/rate limit) cuma log.
    {
        host_log!(
            "cek update background dimulai (versi sekarang v{})",
            update::current_version()
        );
        let check_proxy = proxy.clone();
        std::thread::spawn(move || {
            let result = update::check_for_update();
            let _ = check_proxy.send_event(UserEvent::UpdateCheckDone(result, false));
        });
        // Banner ditampilkan ulang berkala selama pending & belum
        // dismiss, supaya tidak hilang karena navigasi splash -> UI.
        let banner_proxy = proxy.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(10));
            if banner_proxy
                .send_event(UserEvent::UpdateProgress(String::new()))
                .is_err()
            {
                break;
            }
        });
    }

    // Guard login: jangan membunuh core yang sedang menunggu login
    // (callback localhost ditangani core itu) tanpa konfirmasi user.
    fn confirm_leave_login(state: &HostState, target_slug: &str) -> bool {
        if state.running.is_none() || state.current.slug == target_slug {
            return true;
        }
        // Sudah signed_in di UI: jangan dialog, akunnya ada.
        // Dialog hanya bila benar-benar di layar login dan OAuth
        // mungkin sedang berjalan di Chrome: core yang menunggu
        // hasil login tidak dimatikan tanpa konfirmasi eksplisit.
        if state.ui_signed_in || !state.ui_login_screen {
            return true;
        }
        host_log!(
            "switch dari akun {} saat layar login tampil diminta; minta konfirmasi eksplisit sebelum core dimatikan",
            state.current.slug
        );
        win::confirm_box(
            "Rustivity — login belum selesai",
            &format!(
                "Akun \"{}\" sedang di layar login dan proses login di Chrome mungkin belum selesai.\n\n\
                 Kalau pindah akun sekarang, Rustivity harus me-restart core-nya, dan login yang sedang berjalan bisa gagal sehingga kamu harus mengulang dari awal.\n\n\
                 Selesaikan login dulu di Chrome, lalu kembali ke Rustivity. Kalau halaman sesudah login di Chrome error, pakai fallback di layar login: \"Copy sign-in link\" untuk membuka ulang link login, atau \"Trouble signing in? Enter authorization code\" untuk memasukkan kode otorisasi manual.\n\n\
                 Tetap pindah akun dan batalkan login ini?",
                state.current.name
            ),
        )
    }

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;

        // Helper lokal: spawn core untuk profil current (generasi baru).
        macro_rules! start_current {
            () => {{
                state.generation += 1;
                let generation = state.generation;
                if let Some(core_path) = state.core_path.clone() {
                    // Splash dulu: refresh grant tujuan bisa makan
                    // waktu jaringan, user harus lihat progres.
                    let needs_login = login_status_of(&state, &state.current.slug)
                        == profile::LoginStatus::NotLoggedIn;
                    let _ = webview.load_html(&splash::switching_html(
                        &state.current.name,
                        needs_login,
                    ));
                    let _ = webview.evaluate_script(&format!(
                        "window.__agyHostGeneration = {}",
                        generation
                    ));
                    if let Err(e) = state.prepare_token_for_current() {
                        host_log!("token-swap gagal: {e}");
                        state.pending_verify_email.clear();
                        let _ = webview.load_html(&picker_html_state(&state,
                            Some(&format!("Gagal pindah akun: {e}")),
                        ));
                        return;
                    }
                    state.refresh_conflict_warning();
                    sync_tray_accounts(&state);
                    spawn_in_background(
                        proxy.clone(),
                        SpawnParams {
                            generation,
                            core_path,
                            ide_version: state.ide_version.clone(),
                            app_data_dir: app_data_dir_arg.clone(),
                            port_timeout,
                            profile: state.current.clone(),
                            data_dir: state.data_dir.clone(),
                        },
                    );
                } else {
                    let _ = webview
                        .load_html(&splash::provision_html(&state.tried_paths, &log_path_text));
                }
            }};
        }

        // Banner update ditampilkan ulang setelah ganti halaman
        // (splash/pemilih/UI core) selama belum di-dismiss user.
        macro_rules! apply_update_banner {
            () => {{
                if !state.update_dismissed {
                    if let Some(info) = &state.pending_update {
                        let _ = webview
                            .evaluate_script(&splash::show_update_banner_js(
                                &info.version,
                                info.digest.is_some(),
                            ));
                    }
                }
            }};
        }

        // Banner peringatan konflik conversation (core/app asing).
        // Shim mendedupe pesan yang sudah ditutup user di halaman
        // yang sama, jadi aman ditampilkan ulang berkala.
        macro_rules! apply_conflict_warning {
            () => {{
                if let Some(warning) = &state.conflict_warning {
                    let _ = webview.evaluate_script(&format!(
                        "window.__agyHostWarn && window.__agyHostWarn(\"{}\")",
                        json_escape(warning)
                    ));
                }
            }};
        }

        macro_rules! show_window {
            () => {{
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }};
        }

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if state.close_to_tray && tray_icon.is_some() {
                    host_log!("jendela disembunyikan ke tray; core tetap jalan");
                    window.set_visible(false);
                } else {
                    host_log!("jendela ditutup user; mematikan core");
                    state.snapshot_before_exit();
                    state.stop_core(&allowed);
                    drop(tray_icon.take());
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                let _ = webview.evaluate_script(&format!(
                    "window.__agySetMaximized && window.__agySetMaximized({})",
                    window.is_maximized()
                ));
            }
            Event::UserEvent(UserEvent::Status(generation, status)) => {
                if generation == state.generation {
                    let _ = webview.evaluate_script(&splash::set_status_js(&status));
                }
            }
            Event::UserEvent(UserEvent::Progress(generation, pct, status)) => {
                if generation == state.generation {
                    let _ = webview.evaluate_script(&splash::set_progress_js(pct, &status));
                }
            }
            Event::UserEvent(UserEvent::CoreReady(generation, core_running, url, storage_js)) => {
                if generation != state.generation {
                    // Spawn lama (user sudah ganti akun): matikan, jangan tampil.
                    host_log!("core generasi lama siap; dimatikan (sudah ganti akun)");
                    let mut stale = *core_running;
                    stale.shutdown();
                    return;
                }
                host_log!(
                    "membuka UI core profil {}: {}://127.0.0.1:{}/ (csrf disembunyikan)",
                    state.current.slug,
                    core_running.scheme.as_str(),
                    core_running.port
                );
                *allowed.lock().unwrap() = Some((core_running.scheme, core_running.port));
                let shared = Arc::new(Mutex::new(*core_running));
                {
                    let monitor_proxy = proxy.clone();
                    let watch = Arc::clone(&shared);
                    std::thread::spawn(move || loop {
                        std::thread::sleep(Duration::from_secs(2));
                        let exited = {
                            let mut guard = watch.lock().unwrap();
                            matches!(guard.child.try_wait(), Ok(Some(_)))
                        };
                        if exited {
                            let _ = monitor_proxy.send_event(UserEvent::CoreExited(generation));
                            break;
                        }
                    });
                }
                state.running = Some(shared);
                // Callback proxy persisten: core baru siap, coba
                // teruskan antrean callback ke listener terbaru.
                if let Some(proxy) = callback_proxy::global_status() {
                    let _ = proxy;
                    callback_proxy::ensure_session().core_ready(None);
                }
                // pending_rollback TIDAK dibersihkan di sini: baru
                // sesudah email UI terverifikasi / login fresh sah.
                // Snapshot token berkala sesudah login akun baru:
                // token yang baru ditulis core tersimpan ke vault.
                {
                    let poll_proxy = proxy.clone();
                    std::thread::spawn(move || loop {
                        // Berkala selamanya selama generation ini:
                        // core bisa rotasi refresh token kapan pun;
                        // snapshot 2 menit saja bikin vault basi dan
                        // End Task sesudahnya = logout. Handler
                        // membuang event generation lama.
                        std::thread::sleep(Duration::from_secs(30));
                        if poll_proxy
                            .send_event(UserEvent::SnapshotToken(generation))
                            .is_err()
                        {
                            break;
                        }
                    });
                }
                if let Err(e) = webview.load_url(&url) {
                    host_log!("gagal navigasi ke UI core: {e}");
                }
                let _ = webview.evaluate_script(&format!(
                    "window.__agyHostGeneration = {}",
                    generation
                ));
                for delay_ms in [700_u64, 2000] {
                    let gen_proxy = proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(delay_ms));
                        let _ = gen_proxy.send_event(UserEvent::StorageInject(
                            generation,
                            format!("window.__agyHostGeneration = {}", generation),
                        ));
                    });
                }
                // Zoom tersimpan diterapkan lagi sesudah navigasi
                // (switch akun / spawn ulang tidak mereset zoom).
                let _ = webview.zoom(state.zoom_percent as f64 / 100.0);
                let _ = webview.evaluate_script(&format!(
                    "window.__agySetZoom && window.__agySetZoom({}, false)",
                    state.zoom_percent
                ));
                // Snapshot storage besar disuntik sesudah navigasi;
                // ulangi beberapa kali karena evaluate_script ke
                // halaman yang belum load bisa hilang (getItems shim
                // menunggu snapshot maks 5 detik).
                if let Some(js) = storage_js {
                    let _ = webview.evaluate_script(&js);
                    for delay_ms in [700_u64, 2000] {
                        let inject_proxy = proxy.clone();
                        let js = js.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(delay_ms));
                            let _ = inject_proxy
                                .send_event(UserEvent::StorageInject(generation, js));
                        });
                    }
                }
                // Banner update di atas UI core (halaman baru, elemen
                // banner lama hilang). Delay kecil supaya DOM siap;
                // evaluate_script ke halaman yang belum load bisa
                // hilang, jadi banner juga muncul lagi saat ganti akun.
                if (state.pending_update.is_some() && !state.update_dismissed)
                    || state.conflict_warning.is_some()
                {
                    let banner_proxy = proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(3));
                        let _ = banner_proxy
                            .send_event(UserEvent::UpdateProgress(String::new()));
                    });
                }
                apply_conflict_warning!();
            }
            Event::UserEvent(UserEvent::SnapshotToken(generation)) => {
                if generation == state.generation
                    && state.running.is_some()
                    && state.ui_signed_in
                    && !state.awaiting_login
                {
                    let had_vault = vault::vault_exists(&state.data_dir, &state.current.slug);
                    match state.snapshot_active_token(&state.current.slug.clone()) {
                        Ok(true) if !had_vault => {
                            host_log!(
                                "token akun {} tersimpan ke vault sesudah login",
                                state.current.slug
                            );
                            sync_tray_accounts(&state);
                        }
                        Ok(_) => {}
                        Err(e) => host_log!("PERINGATAN: snapshot token gagal: {e}"),
                    }
                }
            }
            Event::UserEvent(UserEvent::StorageInject(generation, js)) => {
                if generation == state.generation {
                    let _ = webview.evaluate_script(&js);
                }
            }
            Event::UserEvent(UserEvent::StorageUpdate(slug, sync, changes)) => {
                // Merge changes shim ke file storage profil secara
                // atomik. Log kunci saja, isi item tidak pernah dicatat.
                // Satu folder bersama: storage UI sama semua akun.
                let path = if sync {
                    storage::sync_storage_path(&state.data_dir, profile::DEFAULT_SLUG)
                } else {
                    storage::storage_path(&state.data_dir, profile::DEFAULT_SLUG)
                };
                match path {
                    Some(path) => match storage::apply_update(&path, &changes) {
                        Ok(outcome) => host_log!(
                            "storage {} profil {} diperbarui: {} kunci berubah ({}), total {} kunci{}",
                            if sync { "sinkron" } else { "nativeStorage" },
                            slug,
                            outcome.changed_keys.len(),
                            outcome.changed_keys.join(", "),
                            outcome.total_keys,
                            if outcome.backup_made {
                                ", backup .bak dibuat"
                            } else {
                                ""
                            }
                        ),
                        Err(e) => host_log!(
                            "PERINGATAN: update storage profil {slug} ditolak: {e}"
                        ),
                    },
                    None => host_log!(
                        "PERINGATAN: update storage slug tidak aman ditolak: {slug:?}"
                    ),
                }
            }
            Event::UserEvent(UserEvent::CoreFailed(generation, message)) => {
                if generation == state.generation {
                    host_log!("core gagal: {message}");
                    state.running = None;
                    // Rollback token-swap: kembalikan token backup
                    // dan akun sebelumnya bila spawn sesudah switch gagal.
                    if let Some(previous) = state.pending_rollback.take() {
                        if let Some(home) = real_home() {
                            let rollback = vault::load_account_vault(
                                &vault::backup_path(&state.data_dir),
                                vault::dpapi_decrypt,
                            )
                            .and_then(|account| {
                                account
                                    .to_grant()
                                    .ok_or_else(|| "backup grant kosong".to_string())
                            })
                            .and_then(|grant| {
                                oauth::prepare_switch_grant(
                                    &state.google_client_id,
                                    &state.google_client_secret,
                                    &grant,
                                )
                                .map(|(grant, _mode)| grant)
                            })
                            .and_then(|grant| {
                                credstore::apply_grant(
                                    &home,
                                    &state.data_dir,
                                    &grant,
                                    &state.ide_version,
                                )
                            });
                            match rollback {
                                Ok(_) => {
                                    host_log!("rollback kredensial ke akun {previous} sesudah spawn gagal");
                                    if let Some(profile) = state.store.find(&previous) {
                                        state.current = profile;
                                    }
                                    state.token_owner = previous;
                                }
                                Err(e) => {
                                    host_log!("PERINGATAN: rollback kredensial gagal: {e}")
                                }
                            }
                        }
                    }
                    let _ = webview.load_html(&splash::error_html(&message, &log_path_text));
                }
            }
            Event::UserEvent(UserEvent::CoreExited(generation)) => {
                if generation == state.generation && state.running.is_some() {
                    host_log!("core berhenti di tengah jalan");
                    state.running = None;
                    *allowed.lock().unwrap() = None;
                    let _ = webview.load_html(&splash::error_html(
                        "Core Antigravity berhenti di tengah jalan.\n\n\
                         Cek log host dan log core di \
                         %APPDATA%\\Antigravity\\logs\\language_server.log, \
                         lalu coba lagi.",
                        &log_path_text,
                    ));
                }
            }
            Event::UserEvent(UserEvent::DialogOpen(id, multiple)) => {
                let method = if multiple {
                    "dialog.showOpenMultipleFolderDialog"
                } else {
                    "dialog.showOpenDialog"
                };
                let paths = win::open_folder_dialog(multiple);
                host_log!(
                    "dialog {method} hasil={} folder (isi folder tidak dibaca)",
                    paths.len()
                );
                let json = format!(
                    "[{}]",
                    paths
                        .iter()
                        .map(|p| format!("\"{}\"", json_escape(&p.to_string_lossy())))
                        .collect::<Vec<_>>()
                        .join(",")
                );
                let _ = webview.evaluate_script(&format!(
                    "window.__agyDialogResult && window.__agyDialogResult({id}, {json})"
                ));
            }
            Event::UserEvent(UserEvent::Retry) => {
                host_log!("user menekan Coba lagi");
                state.stop_core(&allowed);
                // Core mungkin baru terinstall manual: cari lagi dulu.
                if state.core_path.is_none() {
                    if let Ok(path) = core::locate_core(core_override.as_deref()) {
                        host_log!("core sekarang ditemukan: {}", path.display());
                        state.core_path = Some(path);
                        state.refresh_version(ide_version_override.as_deref());
                    }
                }
                start_current!();
            }
            Event::UserEvent(UserEvent::SwitchAccount) => {
                host_log!("ganti akun diminta (Ctrl+Shift+A / tombol)");
                if !confirm_leave_login(&state, "") {
                    host_log!("ganti akun dibatalkan user (login belum selesai)");
                    return;
                }
                state.snapshot_before_exit();
                state.stop_core(&allowed);
                state.reconcile_account_cards();
                state.generation += 1;
                let _ = webview.load_html(&picker_html_state(&state,
                    None,
                ));
                apply_update_banner!();
            }
            Event::UserEvent(UserEvent::SelectProfile(slug)) => match state.store.find(&slug) {
                Some(profile) => {
                    host_log!(
                        "switch satu klik ke profil: {} [{}] (status login: {})",
                        profile.name,
                        profile.slug,
                        login_status_of(&state, &profile.slug).label()
                    );
                    if slug == state.current.slug && state.running.is_some() {
                        let identity_ok = state.ui_signed_in
                            && !state.bound_email.is_empty()
                            && state.signed_in_email.eq_ignore_ascii_case(&state.bound_email);
                        if identity_ok {
                            host_log!("profil tujuan sudah aktif, identitas UI cocok; tidak restart");
                            show_window!();
                            return;
                        }
                        host_log!("klik akun aktif tapi identitas UI belum cocok; paksa injeksi ulang sekali");
                    }
                    // Switch manual baru: loop guard mulai bersih di
                    // sini, BUKAN direset event signed-in.
                    state.switch_restarts = 0;
                    state.fresh_clear_retries = 0;
                    if !confirm_leave_login(&state, &slug) {
                        host_log!("switch dibatalkan user (login belum selesai)");
                        return;
                    }
                    if let Some(apps) = state.official_app_running() {
                        host_log!("switch dibatalkan sebelum tulis store: Antigravity resmi jalan {apps}");
                        let _ = webview.load_html(&picker_html_state(&state, Some(&format!("Antigravity resmi masih jalan: {apps}. Switch dibatalkan sebelum store kredensial ditulis, sesi akun aktif tidak diubah. Tutup app Antigravity resmi dulu (cek system tray), lalu klik akun tujuan lagi."))));
                        return;
                    }
                    state.stop_core(&allowed);
                    state.current = profile;
                state.sync_discord();
                    state.store.mark_used(&slug);
                    state.save_store();
                    start_current!();
                }
                None => {
                    host_log!("profil tidak ditemukan: {slug}");
                    let _ = webview.load_html(&picker_html_state(&state,
                        Some(&format!("Profil \"{slug}\" tidak ditemukan.")),
                    ));
                }
            },
            Event::UserEvent(UserEvent::AddProfile(name)) => match state.store.add(&name) {
                Ok(profile) => {
                    host_log!("urutan tambah akun: profil baru dibuat {} [{}], badge Belum login sampai login baru", profile.name, profile.slug);
                    state.fresh_clear_retries = 0;
                    state.switch_restarts = 0;
                    state.save_store();
                    if !confirm_leave_login(&state, &profile.slug) {
                        host_log!("tambah akun dibuat tapi switch dibatalkan user");
                        sync_tray_accounts(&state);
                        let _ = webview.load_html(&picker_html_state(&state,
                            Some("Akun baru sudah dibuat. Klik akunnya untuk masuk dan login."),
                        ));
                        return;
                    }
                    state.stop_core(&allowed);
                    // Profil baru manual WAJIB login fresh: vault
                    // lama slug sama tidak diinjeksi, deep-clear
                    // semua store + verifikasi Welcome/email kosong.
                    state.force_fresh_slug = profile.slug.clone();
                    state.awaiting_login = true;
                    state.current = profile;
                state.sync_discord();
                    state.store.mark_used(&state.current.slug.clone());
                    state.save_store();
                    start_current!();
                }
                Err(message) => {
                    host_log!("tambah profil gagal: {message}");
                    let _ = webview.load_html(&picker_html_state(&state,
                        Some(&message),
                    ));
                }
            },


            Event::UserEvent(UserEvent::AddGoogleAccount) => {
                if state.oauth_running {
                    let _ = webview.load_html(&picker_html_state(&state, None));
                    return;
                }
                if !win::confirm_box(
                    "Rustivity — OAuth host EKSPERIMENTAL BERISIKO",
                    "Auto OAuth: klik lanjut, browser Google dibuka, callback localhost diterima Rustivity otomatis, kartu/profil + vault dibuat otomatis, lalu langsung switch ke akun itu. Tidak perlu tempel callback manual.\n\nRisiko: consent screen bilang Antigravity tapi penerima token Rustivity (impersonation client Antigravity) — risiko anti-abuse/ToS sedang-tinggi. Client secret tidak di-hardcode di repo: runtime dari settings/env kamu atau instalasi resmi Antigravity di mesinmu sendiri, hanya di memori dan tidak dicatat.\n\nJalur lebih aman: Tambah akun manual (login resmi di core) atau import JSON. Tetap lanjut auto OAuth?",
                ) {
                    host_log!("OAuth host eksperimental dibatalkan user sesudah peringatan risiko");
                    return;
                }
                state.oauth_running = true;
                state.oauth_port = None;
                state.oauth_deadline = Some(Instant::now() + Duration::from_secs(oauth::LISTENER_TIMEOUT_SECS));
                host_log!("OAuth host eksperimental dimulai atas konfirmasi user; listener hidup {} detik", oauth::LISTENER_TIMEOUT_SECS);
                let _ = webview.load_html(&picker_html_state(&state, Some("Browser Google dibuka. Listener callback Rustivity hidup 10 menit — selesaikan login, lalu balik ke sini. UI Antigravity tidak perlu dibuka.")));
                let oauth_proxy = proxy.clone();
                let client_id = state.google_client_id.clone();
                let settings_secret = state.google_client_secret.clone();
                let core_path = state.core_path.clone();
                let port_proxy = proxy.clone();
                let (control_tx, control_rx) = std::sync::mpsc::channel::<oauth::OAuthControl>();
                state.oauth_control = Some(control_tx);
                std::thread::spawn(move || {
                    // Secret runtime: settings/env, else instalasi
                    // resmi user. Hanya label sumber yang di-log.
                    let (client_secret, source) = oauth::resolve_client_secret_runtime(
                        &settings_secret,
                        core_path.as_deref(),
                    );
                    host_log!("auto OAuth: sumber client secret runtime = {source} (nilai tidak dicatat)");
                    let result = oauth::add_account_google(&client_id, &client_secret, win::open_external, |port, secs| {
                        let _ = port_proxy.send_event(UserEvent::OAuthListening(port, secs));
                    }, control_rx);
                    let _ = oauth_proxy.send_event(UserEvent::OAuthDone(result));
                });
            }
            Event::UserEvent(UserEvent::CancelGoogleAccount) => {
                if let Some(tx) = state.oauth_control.take() {
                    let _ = tx.send(oauth::OAuthControl::Cancel);
                    host_log!("OAuth host dibatalkan manual dari account manager");
                }
            }
            Event::UserEvent(UserEvent::OAuthListening(port, secs)) => {
                state.oauth_port = Some(port);
                state.oauth_deadline = Some(Instant::now() + Duration::from_secs(secs));
                host_log!("listener callback OAuth host di 127.0.0.1:{port}/callback hidup {secs} detik");
                let _ = webview.load_html(&picker_html_state(&state, None));
            }
            Event::UserEvent(UserEvent::OAuthDone(result)) => {
                state.oauth_running = false;
                state.oauth_port = None;
                state.oauth_deadline = None;
                state.oauth_control = None;
                match result {
                    Ok(account) => {
                        // Callback otomatis -> kartu/profil + vault
                        // otomatis -> langsung switch token.
                        let profile = match vault::save_oauth_account_profile(
                            &mut state.store,
                            &state.data_dir.clone(),
                            &account.email,
                            &account.refresh_token,
                            &account.access_token,
                            (!account.id_token.is_empty()).then_some(account.id_token.as_str()),
                            account.expiry_epoch,
                            vault::dpapi_encrypt,
                        ) {
                            Ok(p) => p,
                            Err(e) => {
                                host_log!("auto OAuth: profil/vault otomatis gagal: {e}");
                                let _ = webview.load_html(&picker_html_state(&state, Some(&format!("Login Google berhasil tapi profil/vault otomatis gagal dibuat: {e}"))));
                                return;
                            }
                        };
                        state.save_store();
                        sync_tray_accounts(&state);
                        host_log!(
                            "auto OAuth: kartu/profil {} dibuat otomatis email-fp={} vault tersimpan; switch token otomatis",
                            profile.slug,
                            credstore::email_fingerprint(&account.email)
                        );
                        if profile.slug == state.current.slug
                            && state.ui_signed_in
                            && state.signed_in_email.eq_ignore_ascii_case(&account.email)
                        {
                            let _ = webview.load_html(&picker_html_state(&state, Some("Akun Google sudah aktif; kartu dan vault ter-update otomatis.")));
                            return;
                        }
                        if let Some(apps) = state.official_app_running() {
                            let _ = webview.load_html(&picker_html_state(&state, Some(&format!("Akun Google tersimpan otomatis, tapi switch dibatalkan: Antigravity resmi masih jalan: {apps}. Tutup app resmi, lalu klik akunnya."))));
                            return;
                        }
                        state.switch_restarts = 0;
                        state.fresh_clear_retries = 0;
                        state.stop_core(&allowed);
                        state.current = profile;
                        state.sync_discord();
                        state.store.mark_used(&state.current.slug.clone());
                        state.save_store();
                        start_current!();
                    }
                    Err(e) => {
                        host_log!("tambah akun Google gagal: {e}");
                        let _ = webview.load_html(&picker_html_state(&state, Some(&format!("Tambah akun Google gagal: {e}"))));
                    }
                }
            }
            Event::UserEvent(UserEvent::AuthNoModel(generation)) => {
                if !auth_event_current(generation, state.generation) {
                    return;
                }
                // Loop guard: maksimal 1 restart otomatis per switch
                // manual, sesudah itu account manager + error jelas.
                if state.no_model_reported_generation == state.generation {
                    return;
                }
                state.no_model_reported_generation = state.generation;
                host_log!("UI core No Model Selected; akun {} belum siap", state.current.slug);
                if switch_restart_allowed(state.switch_restarts) {
                    state.switch_restarts += 1;
                    state.stop_core(&allowed);
                    start_current!();
                } else {
                    state.stop_core(&allowed);
                    let _ = webview.load_html(&picker_html_state(&state, Some("Akun ini masuk tapi model tidak siap (No Model Selected) sesudah 1 restart. Loop dihentikan. Coba switch akun lain, tambah akun Google, atau import JSON token yang valid.")));
                }
            }

            Event::UserEvent(UserEvent::RepairBinding) => {
                // Perbaiki binding dari email UI: token aktif
                // disimpan ke akun yang emailnya sama dengan UI,
                // BUKAN menimpa vault akun current yang salah.
                if state.signed_in_email.is_empty() || !state.ui_signed_in {
                    win::message_box_info("Rustivity — perbaiki binding", "Buka UI core sampai email akun tampil dulu, lalu klik Perbaiki binding lagi.");
                    return;
                }
                let email = state.signed_in_email.clone();
                let target = match state.store.ensure_account(&email, "") {
                    Ok(p) => p,
                    Err(e) => { win::message_box("Rustivity — perbaiki binding", &e); return; }
                };
                // Snapshot langsung ke vault target (bound_email
                // sementara diset email UI supaya guard lolos).
                let saved_bound = state.bound_email.clone();
                state.bound_email = email.clone();
                let slug = target.slug.clone();
                let result = state.snapshot_active_token(&slug);
                state.bound_email = saved_bound;
                match result {
                    Ok(true) => {
                        state.token_owner = slug.clone();
                        state.save_store();
                        sync_tray_accounts(&state);
                        win::message_box_info("Rustivity — binding diperbaiki", "Token aktif tersimpan ke akun yang emailnya sama dengan UI. Vault akun lain tidak ditimpa.");
                    }
                    _ => win::message_box("Rustivity — perbaiki binding", "Token aktif tidak ketemu untuk disimpan. Cek devlog kandidat token."),
                }
            }
            Event::UserEvent(UserEvent::ExportProfiles(which)) => {
                // Export token: konfirmasi keras, dialog simpan,
                // nilai token tidak pernah masuk log.
                let profiles: Vec<profile::Profile> = if which == "all" {
                    state.store.all_profiles()
                } else {
                    state.store.find(&which).into_iter().collect()
                };
                if profiles.is_empty() {
                    win::message_box("Rustivity — export token", "Akun tidak ditemukan.");
                    return;
                }
                let mut accounts = Vec::new();
                let mut missing_refresh = Vec::new();
                for prof in &profiles {
                    let Some(vault_file) = vault::vault_path(&state.data_dir, &prof.slug)
                    else {
                        continue;
                    };
                    match vault::load_account_vault(&vault_file, vault::dpapi_decrypt) {
                        Ok(account) => {
                            let email = if account.email.is_empty() {
                                prof.email.clone()
                            } else {
                                account.email.clone()
                            };
                            // Export selalu plaintext Tools: bila
                            // refresh_token belum terparse, ekstrak
                            // dari byte token core di vault lokal.
                            let refresh = account
                                .to_grant()
                                .map(|g| g.refresh_token)
                                .filter(|r| !r.is_empty())
                                .unwrap_or_else(|| account.refresh_token.clone());
                            if refresh.is_empty() {
                                missing_refresh.push(prof.name.clone());
                            } else {
                                accounts.push(vault::AccountVault {
                                    email,
                                    refresh_token: refresh,
                                    ..Default::default()
                                });
                            }
                        }
                        Err(_) => missing_refresh.push(prof.name.clone()),
                    }
                }
                if accounts.is_empty() {
                    win::message_box(
                        "Rustivity — export token",
                        "Tidak ada vault token untuk akun ini. Login dulu akunnya, lalu export lagi.",
                    );
                    return;
                }
                if !accounts.is_empty() {
                    if !win::confirm_box(
                        "Rustivity — export token PLAINTEXT",
                        "PERINGATAN KERAS: file export berisi refresh_token PLAINTEXT, yaitu kredensial login akun Google kamu.\n\nSiapa pun yang punya file ini bisa memakai akunmu. Jangan share, jangan upload, jangan kirim ke chat. Simpan hanya di tempat aman dan hapus sesudah dipakai.\n\nTetap export?",
                    ) {
                        host_log!("export token dibatalkan user sesudah peringatan plaintext");
                        return;
                    }
                    let default_name = if which == "all" {
                        "rustivity-tokens.json"
                    } else {
                        "rustivity-token.json"
                    };
                    if let Some(path) = win::save_file_dialog(default_name, "JSON token") {
                        match std::fs::write(&path, vault::export_tools_json(&accounts)) {
                            Ok(()) => {
                                host_log!(
                                    "export token plaintext selesai: {} akun (nilai tidak dicatat)",
                                    accounts.len()
                                );
                                win::message_box_info(
                                    "Rustivity — export token",
                                    &format!(
                                        "Export {} akun selesai ke:\n{}\n\nFile ini plaintext berisi kredensial. Jangan share.",
                                        accounts.len(),
                                        path.display()
                                    ),
                                );
                            }
                            Err(e) => win::message_box(
                                "Rustivity — export token gagal",
                                &format!("Gagal menulis file export: {e}"),
                            ),
                        }
                    }
                }
                if !missing_refresh.is_empty() {
                    let names = missing_refresh.join(", ");
                    win::message_box(
                        "Rustivity — export token",
                        &format!(
                            "Akun {names} gagal export: refresh_token tidak ditemukan di vault maupun file token core lokal, jadi tidak ada yang bisa ditulis sebagai JSON plaintext {{email, refresh_token}}. Login ulang akun itu di Rustivity, lalu export lagi. Export tidak menghasilkan file terenkripsi/dpapi_b64."
                        ),
                    );
                }
            }
            Event::UserEvent(UserEvent::DeleteProfile(slug)) => {
                // Konfirmasi eksplisit sudah di UI (confirm dialog).
                // Profil aktif yang core-nya jalan: matikan core +
                // tunggu exit dulu, kalau tidak foldernya terkunci
                // (Access is denied os error 5 di LOQ).
                if state.current.slug == slug && state.running.is_some() {
                    host_log!("hapus profil aktif {slug}: mematikan core dulu");
                    state.stop_core(&allowed);
                    state.generation += 1;
                    if let Some(default) = state.store.find(profile::DEFAULT_SLUG) {
                        state.current = default;
                    }
                }
                match state.store.remove(&slug) {
                    Ok(removed) => {
                        host_log!("menghapus profil {} [{}]", removed.name, removed.slug);
                        state.save_store();
                        sync_tray_accounts(&state);
                        // Token-swap: hapus akun = hapus vault-nya saja.
                        // Folder data bersama + profil lama tidak disentuh.
                        match vault::delete_vault(&state.data_dir, &slug) {
                            Ok(()) => {
                                let _ = webview.load_html(&picker_html_state(&state,
                                    Some(&format!(
                                        "Akun \"{}\" sudah dihapus (vault token-nya dibuang; project/conversation bersama tetap ada).",
                                        removed.name
                                    )),
                                ));
                            }
                            Err(message) => {
                                host_log!("hapus vault akun gagal: {message}");
                                let _ = webview.load_html(&picker_html_state(&state,
                                    Some(&message),
                                ));
                            }
                        }
                    }
                    Err(message) => {
                        let _ = webview.load_html(&picker_html_state(&state,
                            Some(&message),
                        ));
                    }
                }
            }
            Event::UserEvent(UserEvent::ImportProfiles(raw)) => {
                // Import tervalidasi pola Manager: parser terstruktur,
                // refresh wajib 1//, tiap akun di-refresh + userinfo
                // email asli, dedup email, slug satu sumber. Akun
                // invalid dilaporkan gagal, bukan terimport bohong.
                let mut accounts = vault::parse_import_json(&raw);
                for (email, blob) in vault::parse_import_dpapi_json(&raw) {
                    if let Ok(plain) = vault::dpapi_decrypt(&blob) {
                        let mut account = vault::AccountVault::from_plain(&plain);
                        if account.email.is_empty() {
                            account.email = email;
                        }
                        if account.to_grant().is_some() {
                            accounts.push(account);
                        }
                    }
                }
                if accounts.is_empty() {
                    let _ = webview.load_html(&picker_html_state(&state,
                        Some("File import tidak berisi akun valid (butuh email + refresh_token berawalan 1//, format Rustivity/Tools/Manager/9router)."),
                    ));
                    return;
                }
                let mut imported = 0;
                let mut failures: Vec<String> = Vec::new();
                for account in accounts {
                    let validated = match oauth::validate_import_account(
                        &state.google_client_id,
                        &state.google_client_secret,
                        &account,
                    ) {
                        Ok(v) => v,
                        Err(e) => {
                            failures.push(e);
                            continue;
                        }
                    };
                    let profile = match state.store.ensure_account(&validated.email, "") {
                        Ok(p) => p,
                        Err(e) => {
                            failures.push(e);
                            continue;
                        }
                    };
                    // Adopsi/hapus vault yatim slug lama akun ini.
                    for orphan in [
                        profile::slugify(validated.email.split('@').next().unwrap_or("")),
                        profile::slugify(&validated.email),
                    ] {
                        let _ = vault::adopt_orphan_vault(
                            &state.data_dir,
                            &orphan,
                            &profile.slug,
                        );
                    }
                    let Some(vault_file) = vault::vault_path(&state.data_dir, &profile.slug)
                    else {
                        failures.push(format!("Slug akun tidak aman: {}", profile.slug));
                        continue;
                    };
                    match vault::save_account_vault(
                        &vault_file,
                        &validated,
                        vault::dpapi_encrypt,
                    ) {
                        Ok(()) => {
                            state.store.set_email(&profile.slug, &validated.email);
                            imported += 1;
                        }
                        Err(e) => failures.push(e),
                    }
                }
                state.save_store();
                sync_tray_accounts(&state);
                host_log!(
                    "import akun tervalidasi: {imported} tersimpan, {} gagal (nilai token tidak dicatat)",
                    failures.len()
                );
                let notice = if failures.is_empty() {
                    format!("{imported} akun terimport ke vault. Klik akunnya untuk switch (core di-restart sekali, project tetap sama).")
                } else {
                    format!(
                        "{imported} akun terimport, {} gagal: {}",
                        failures.len(),
                        failures.join(" | ")
                    )
                };
                let _ = webview.load_html(&picker_html_state(&state,
                    Some(&notice),
                ));
            }
            Event::UserEvent(UserEvent::ProvisionDownload) => {
                if state.provisioning {
                    host_log!("provision sudah berjalan; klik diabaikan");
                    return;
                }
                state.provisioning = true;
                state.generation += 1;
                let generation = state.generation;
                let provision_proxy = proxy.clone();
                let data_dir = state.data_dir.clone();
                host_log!("provision core dimulai atas klik user");
                std::thread::spawn(move || {
                    let status_proxy = provision_proxy.clone();
                    let result = provision::provision_core(&data_dir, move |status| {
                        // Status unduhan mengandung persen di ujung.
                        if let Some(pct) = status
                            .rsplit(' ')
                            .next()
                            .and_then(|t| t.strip_suffix('%'))
                            .and_then(|n| n.parse::<f32>().ok())
                        {
                            let _ = status_proxy
                                .send_event(UserEvent::Progress(generation, pct, status));
                        } else {
                            let _ = status_proxy.send_event(UserEvent::Status(generation, status));
                        }
                    });
                    let _ =
                        provision_proxy.send_event(UserEvent::ProvisionDone(generation, result));
                });
            }
            Event::UserEvent(UserEvent::ProvisionDone(generation, result)) => {
                state.provisioning = false;
                if generation != state.generation {
                    return;
                }
                match result {
                    Ok(()) => {
                        // Installer selesai; core bisa butuh sesaat muncul.
                        let mut found = None;
                        for _ in 0..30 {
                            if let Ok(path) = core::locate_core(core_override.as_deref()) {
                                found = Some(path);
                                break;
                            }
                            std::thread::sleep(Duration::from_secs(1));
                        }
                        match found {
                            Some(path) => {
                                host_log!("core hasil provision ditemukan: {}", path.display());
                                state.core_path = Some(path);
                                state.version_warned = false;
                                state.refresh_version(ide_version_override.as_deref());
                                start_current!();
                            }
                            None => {
                                let message = "Installer resmi selesai, tapi \
                                    language_server.exe tetap tidak ditemukan.\n\n\
                                    Coba buka Antigravity resmi sekali, atau \
                                    arahkan manual dengan --core <path>, lalu \
                                    tekan Coba lagi."
                                    .to_string();
                                let _ = webview
                                    .load_html(&splash::error_html(&message, &log_path_text));
                            }
                        }
                    }
                    Err(message) => {
                        host_log!("provision gagal: {message}");
                        let _ = webview
                            .load_html(&splash::provision_html(&state.tried_paths, &log_path_text));
                        let _ = webview.evaluate_script(&splash::set_status_js(
                            "Download/install gagal. Detail di log host; coba lagi.",
                        ));
                        win::message_box("AgyHost — download core gagal", &message);
                    }
                }
            }
            Event::UserEvent(UserEvent::CheckUpdate) => {
                // Dari menu Rustivity "Check for Updates" di UI core:
                // cek update host (GitHub Releases), hasil manual sama
                // seperti tray Cek update (banner/dialog).
                host_log!("cek update manual dari menu Rustivity");
                let check_proxy = proxy.clone();
                std::thread::spawn(move || {
                    let result =
                        update::check_for_update_fresh().map(|outcome| outcome.update);
                    let _ = check_proxy
                        .send_event(UserEvent::UpdateCheckDone(result, true));
                });
            }
            Event::UserEvent(UserEvent::ToggleLowRam) => {
                host_log!("toggle mode hemat RAM dari menu Rustivity");
                state.toggle_low_ram();
            }
            Event::UserEvent(UserEvent::ToggleDiscordRpc) => {
                state.toggle_discord_rpc();
            }
            Event::UserEvent(UserEvent::AuthSignedIn(generation, email)) => {
                if !auth_event_current(generation, state.generation) {
                    return;
                }
                if state.awaiting_login && !state.login_screen_seen {
                    // Akun baru langsung signed-in tanpa layar login =
                    // sesi/token lama bocor. Jangan tandai/snapshot;
                    // clear terverifikasi + restart core sekali-dua kali.
                    host_log!(
                        "PERINGATAN: akun baru {} langsung signed-in tanpa layar login; sesi lama ditolak, clear token + restart core",
                        state.current.slug
                    );
                    if state.fresh_clear_retries < 1 {
                        state.fresh_clear_retries += 1;
                        state.stop_core(&allowed);
                        state.token_owner = String::new();
                        start_current!();
                    } else {
                        state.stop_core(&allowed);
                        let _ = webview.load_html(&picker_html_state(&state,
                            Some("Akun baru masih terbaca login akun lama. Klik tombol Bersihkan sesi & login ulang di bawah: token, file sesi/state core, kunci auth storage, dan target Credential Manager dibersihkan (file sesi dibackup, vault akun lama aman), lalu core di-restart ke layar login. Tutup Antigravity resmi bila masih jalan."),
                        ));
                    }
                    return;
                }
                if state.awaiting_login && state.login_screen_seen {
                    // Hasil login manual wajib email beda dari akun
                    // sebelumnya + tidak duplikat kartu lain. Sama =
                    // berhenti + rollback, kartu baru email tetap
                    // kosong, snapshot ke vault baru ditolak.
                    let other_emails: Vec<String> = state
                        .store
                        .all_profiles()
                        .into_iter()
                        .filter(|p| p.slug != state.current.slug)
                        .map(|p| p.email)
                        .collect();
                    if !fresh_login_email_allowed(
                        &state.awaiting_previous_email.clone(),
                        &other_emails,
                        &email,
                    ) {
                        let target_slug = state.current.slug.clone();
                        let previous_slug = if !state.awaiting_previous_slug.is_empty() {
                            state.awaiting_previous_slug.clone()
                        } else {
                            state.pending_rollback.clone().unwrap_or_default()
                        };
                        host_log!(
                            "diagnostik tambah-akun DITOLAK target={target_slug} hasil-email-fp={} previous-email-fp={} login-screen=true kartu-email=kosong; rollback ke {previous_slug}",
                            credstore::email_fingerprint(&email),
                            credstore::email_fingerprint(&state.awaiting_previous_email)
                        );
                        state.stop_core(&allowed);
                        state.awaiting_login = false;
                        state.bound_email.clear();
                        state.current.email.clear();
                        state.store.set_email(&target_slug, "");
                        state.save_store();
                        let msg = if !previous_slug.is_empty()
                            && state.store.find(&previous_slug).is_some()
                        {
                            match state.rollback_to(&previous_slug) {
                                Ok(()) => "Login profil baru menghasilkan email yang sama dengan akun sebelumnya/kartu lain, jadi dihentikan dan sesi akun sebelumnya dipulihkan (rollback). Kartu profil baru tetap Belum login dan emailnya kosong. Login lagi dengan akun Google yang berbeda, atau pakai Tambah akun Google (auto OAuth).".to_string(),
                                Err(e) => format!("Login profil baru menghasilkan email sama dengan akun sebelumnya, dihentikan, tapi rollback gagal: {e}. Vault akun sebelumnya tidak dihapus; cek log host."),
                            }
                        } else {
                            "Login profil baru menghasilkan email yang sama dengan akun sebelumnya/kartu lain, jadi dihentikan. Kartu profil baru tetap Belum login. Login lagi dengan akun Google yang berbeda.".to_string()
                        };
                        state.generation += 1;
                        let _ = webview.load_html(&picker_html_state(&state, Some(&msg)));
                        return;
                    }
                    host_log!(
                        "diagnostik tambah-akun LOLOS target={} hasil-email-fp={} previous-email-fp={} login-screen=true",
                        state.current.slug,
                        credstore::email_fingerprint(&email),
                        credstore::email_fingerprint(&state.awaiting_previous_email)
                    );
                }
                if !state.bound_email.is_empty()
                    && !email.is_empty()
                    && !state.bound_email.eq_ignore_ascii_case(&email)
                {
                    // Verifikasi switch gagal: berhenti di account
                    // manager TANPA restart kedua. token_owner tetap
                    // akun terverifikasi sebelumnya.
                    host_log!(
                        "PERINGATAN: email UI beda dari email tujuan akun {}; switch berhenti tanpa restart kedua, snapshot ditolak",
                        state.current.slug
                    );
                    state.signed_in_email = email.clone();
                    state.ui_signed_in = true;
                    state.pending_verify_email.clear();
                    state.stop_core(&allowed);
                    state.generation += 1;
                    let _ = webview.load_html(&picker_html_state(&state,
                        Some("Switch berhenti: email yang tampil di UI beda dari email akun tujuan. Tidak ada restart kedua. Cek Perbaiki binding, atau import ulang JSON akun tujuan yang valid, lalu klik akunnya lagi."),
                    ));
                    return;
                }
                if !state.ui_signed_in {
                    host_log!("UI core signed_in; akun {} ditandai Sudah login", state.current.slug);
                }
                state.ui_signed_in = true;
                state.ui_login_screen = false;
                state.awaiting_login = false;
                state.awaiting_previous_email.clear();
                state.awaiting_previous_slug.clear();
                state.pending_rollback = None;
                callback_proxy::cancel_global();
                state.fresh_clear_retries = 0;
                // switch_restarts TIDAK direset di sini: event
                // signed-in generasi lama adalah akar looping.
                if email.contains('@')
                    && (state.pending_verify_email.is_empty()
                        || state.pending_verify_email.eq_ignore_ascii_case(&email))
                {
                    state.token_owner = state.current.slug.clone();
                    state.pending_verify_email.clear();
                }
                if email.contains('@') && email.len() <= 254 {
                    state.signed_in_email = email.clone();
                    // Email kartu hanya berubah bila login baru
                    // terdeteksi sesudah layar login akun ini, atau
                    // memang sudah terikat email yang sama. Signed-in
                    // akun aktif tidak menyalin email ke akun tujuan.
                    if state.login_screen_seen
                        || state.bound_email.is_empty()
                        || state.bound_email.eq_ignore_ascii_case(&email)
                    {
                        state.bound_email = email.clone();
                        state.current.email = email.clone();
                        state.store.set_email(&state.current.slug.clone(), &email);
                        state.save_store();
                    } else {
                        host_log!(
                            "email signed-in tidak diikat ke akun {}: belum ada layar login akun ini",
                            state.current.slug
                        );
                    }
                }
                let slug_now = state.current.slug.clone();
                match state.snapshot_active_token(&slug_now) {
                    Ok(saved) => {
                        // Verifikasi kartu+vault terikat email UI.
                        let vault_email = vault::vault_path(&state.data_dir, &slug_now)
                            .and_then(|path| {
                                vault::load_account_vault(&path, vault::dpapi_decrypt).ok()
                            })
                            .map(|a| a.email)
                            .unwrap_or_default();
                        host_log!(
                            "diagnostik binding akun {slug_now}: snapshot={saved} kartu-email-fp={} vault-email-fp={} ui-email-fp={}",
                            credstore::email_fingerprint(
                                &state.store.find(&slug_now).map(|p| p.email).unwrap_or_default()
                            ),
                            credstore::email_fingerprint(&vault_email),
                            credstore::email_fingerprint(&email)
                        );
                    }
                    Err(e) => host_log!("PERINGATAN: snapshot token sesudah signed-in gagal: {e}"),
                }
                sync_tray_accounts(&state);
            }
            Event::UserEvent(UserEvent::AuthLoginScreen(generation)) => {
                if !auth_event_current(generation, state.generation) {
                    return;
                }
                if !state.ui_login_screen {
                    host_log!("layar login UI core tampil (Welcome to Rustivity); core tidak dimatikan tanpa konfirmasi selama login");
                }
                state.ui_login_screen = true;
                state.login_screen_seen = true;
                // Sesi login: callback proxy host hidup 10 menit
                // melewati refresh UI/core restart.
                let proxy = callback_proxy::ensure_session();
                if let Some(st) = proxy.status() {
                    host_log!(
                        "callback proxy sesi login aktif: listener={:?} target={:?} sisa={} detik pending={}",
                        st.listener_port, st.target_port, st.remaining_secs, st.pending
                    );
                }
                state.ui_signed_in = false;
                state.signed_in_email.clear();
                if state.awaiting_login {
                    let card_email = state
                        .store
                        .find(&state.current.slug)
                        .map(|p| p.email)
                        .unwrap_or_default();
                    host_log!(
                        "diagnostik tambah-akun Welcome terverifikasi target={} kartu-email={} bound-email={} previous-email-fp={} generation={}",
                        state.current.slug,
                        if card_email.is_empty() { "kosong" } else { "TERISI" },
                        if state.bound_email.is_empty() { "kosong" } else { "TERISI" },
                        credstore::email_fingerprint(&state.awaiting_previous_email),
                        state.generation
                    );
                    if !card_email.is_empty() || !state.bound_email.is_empty() {
                        state.bound_email.clear();
                        state.current.email.clear();
                        state.store.set_email(&state.current.slug.clone(), "");
                        state.save_store();
                    }
                }
                // Switch tujuan malah Welcome = CoreRenew/grant
                // tujuan ditolak core. Jangan buang sesi akun
                // aktif: rollback grant akun sebelumnya, berhenti
                // di account manager dengan error jelas.
                if !state.pending_verify_email.is_empty() {
                    if let Some(previous) = state.pending_rollback.take() {
                        let target_name = state.current.name.clone();
                        host_log!("switch ke {target_name} gagal: core kembali ke layar login; rollback ke akun {previous}");
                        state.stop_core(&allowed);
                        let msg = match state.rollback_to(&previous) {
                            Ok(()) => format!("Switch ke {target_name} gagal: core kembali ke layar login (grant tujuan tidak diterima/di-renew). Sesi akun sebelumnya sudah dipulihkan ke semua store, tidak dibuang. Tutup Antigravity resmi bila jalan, lalu login resmi akun tujuan sekali atau import JSON valid, baru switch lagi."),
                            Err(e) => format!("Switch ke {target_name} gagal: core kembali ke layar login, dan rollback akun sebelumnya gagal: {e}. Cek log host; vault akun sebelumnya tidak dihapus."),
                        };
                        state.generation += 1;
                        let _ = webview.load_html(&picker_html_state(&state, Some(&msg)));
                    }
                }
            }
            Event::UserEvent(UserEvent::AuthClear(generation)) => {
                if !auth_event_current(generation, state.generation) {
                    return;
                }
                if state.ui_login_screen {
                    host_log!("state layar login dibersihkan (UI bukan layar login lagi)");
                }
                state.ui_login_screen = false;
            }
            Event::UserEvent(UserEvent::RecoverProjects) => {
                // Pemulihan Projects/conversation: merge storage
                // legacy/.bak + salin data profil lama yang belum
                // ada ke folder bersama. TIDAK menghapus apa pun,
                // sumber utuh, isi chat tidak di-log.
                state.stop_core(&allowed);
                let slugs: Vec<String> = state.store.profiles.iter().map(|p| p.slug.clone()).collect();
                let mut lines = Vec::new();
                match storage::recover_shared_storage(&state.data_dir) {
                    Ok((merged, checked)) => {
                        host_log!("pulihkan Projects: storage merge {merged} kunci; lokasi dicek: {}", checked.join(" | "));
                        lines.push(format!("Storage UI: {merged} kunci project/workspace dipulihkan dari storage lama/.bak."));
                    }
                    Err(e) => lines.push(format!("Storage UI gagal dipulihkan: {e}")),
                }
                if let Some(home) = real_home() {
                    let report = vault::recover_legacy_data(&home, &state.data_dir, &slugs);
                    host_log!("pulihkan Projects: {} file data lama disalin ke folder bersama, {} sudah ada; lokasi dicek: {}", report.copied_files, report.skipped_existing, report.checked.join(" | "));
                    lines.push(format!("Data core lama: {} file disalin ke folder bersama ({} sudah ada, tidak ditimpa).", report.copied_files, report.skipped_existing));
                    lines.push("Data kemungkinan masih ada di folder resmi ~/.gemini/antigravity atau profil lama; sumber tidak dihapus.".into());
                }
                win::message_box_info("Rustivity — Pulihkan Projects", &lines.join("\n\n"));
                start_current!();
            }
            Event::UserEvent(UserEvent::DeepClearSession) => {
                if win::confirm_box(
                    "Rustivity — bersihkan sesi & login ulang",
                    "Bersihkan sesi login aktif dan restart ke layar login?\n\nToken aktif, file sesi/state core (dibackup ke folder session-backup), kunci auth di storage UI, dan target Credential Manager antigravity/jetski/gemini akan dibersihkan. Vault token akun lama, project, dan conversation tidak dihapus.",
                ) {
                    state.stop_core(&allowed);
                    // Login ulang akun ini wajib fresh: vault lama
                    // dibackup di prepare, tidak diinjeksi lagi.
                    state.force_fresh_slug = state.current.slug.clone();
                    state.awaiting_login = true;
                    state.pending_verify_email.clear();
                    state.fresh_clear_retries = 0;
                    state.switch_restarts = 0;
                    if let Some(home) = real_home() {
                        match credstore::clear_credential_stores(&home, &state.data_dir) {
                            Ok(report) => host_log!(
                                "deep clear kredensial: [{}], backup [{}]",
                                report.written.join(", "),
                                report.backed_up.join(", ")
                            ),
                            Err(e) => host_log!("deep clear kredensial gagal: {e}"),
                        }
                        match vault::deep_clear_session(&home, &state.data_dir.clone()) {
                            Ok(report) => host_log!(
                                "deep clear sesi manual: token [{}], backup [{}], kunci auth [{}], credential [{}]",
                                report.removed.join(", "), report.backed_up.join(", "),
                                report.purged_storage_keys.join(", "), report.credential_targets.join(", ")
                            ),
                            Err(e) => host_log!("deep clear sesi manual gagal: {e}"),
                        }
                    }
                    start_current!();
                }
            }
            Event::UserEvent(UserEvent::AuthCallback(url)) => {
                // Query/state/code tidak disimpan dan tidak di-log.
                // Sesi OAuth host aktif: callback manual ke handler
                // OAuth host, BUKAN listener core (bug v0.4.9).
                let parsed = parse_auth_callback(&url);
                match parsed {
                    Err(e) => {
                        host_log!("callback manual ditolak: {e}");
                        win::message_box("Rustivity — callback gagal", &format!("URL callback tidak valid: {e}"));
                    }
                    Ok((url_port, _)) => match callback_route(state.oauth_port.filter(|_| state.oauth_running), url_port) {
                        CallbackRoute::OAuthHost => {
                            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
                            let sent = state.oauth_control.as_ref().map(|tx| {
                                tx.send(oauth::OAuthControl::ManualCallback(url.clone(), reply_tx))
                            });
                            match sent {
                                Some(Ok(())) => match reply_rx.recv_timeout(Duration::from_secs(3)) {
                                    Ok(Ok(())) => {
                                        host_log!("callback manual diterima handler OAuth host port {url_port}");
                                        win::message_box("Rustivity — callback terkirim", "URL callback diterima handler OAuth host Rustivity (bukan core). Akun sedang disimpan; tunggu account manager ter-update.");
                                    }
                                    Ok(Err(e)) => {
                                        host_log!("callback manual ditolak handler OAuth host: {e}");
                                        win::message_box("Rustivity — callback gagal", &format!("Handler OAuth host menolak callback ini: {e}\n\nListener OAuth host masih hidup; tempel URL callback dari sesi login yang sedang berjalan."));
                                    }
                                    Err(_) => {
                                        win::message_box("Rustivity — callback gagal", "Listener OAuth host tidak membalas (mungkin sudah timeout/batal). Klik OAuth host lagi untuk sesi baru.");
                                    }
                                },
                                _ => {
                                    host_log!("callback manual gagal: listener OAuth host sudah tutup");
                                    win::message_box("Rustivity — callback gagal", "Listener OAuth host sudah tutup (timeout 10 menit, dibatalkan, atau login sudah selesai). Klik OAuth host lagi untuk sesi baru, lalu tempel callback dari sesi itu.");
                                }
                            }
                        }
                        CallbackRoute::OAuthPortMismatch(host_port) => {
                            host_log!("callback manual port {url_port} beda dari listener OAuth host port {host_port}");
                            win::message_box("Rustivity — callback gagal", &format!("URL callback itu port {url_port}, sedangkan listener OAuth host yang sedang berjalan port {host_port}. Itu callback sesi lama — selesaikan login di Chrome dari sesi sekarang, atau tempel URL dengan port {host_port}. Callback tidak diteruskan ke core."));
                        }
                        CallbackRoute::Core => {
                            // Callback proxy persisten: listener core
                            // mati/refused BUKAN error final; code
                            // diantre terenkripsi memori 10 menit dan
                            // diteruskan ke listener core terbaru.
                            let proxy = callback_proxy::ensure_session();
                            match proxy.accept_manual(&url) {
                                Ok(callback_proxy::AcceptOutcome::Delivered(status)) => {
                                    host_log!("callback localhost diteruskan proxy ke core: HTTP {status}");
                                    win::message_box_info(
                                        "Rustivity — callback terkirim",
                                        &format!("URL callback sudah diteruskan ke listener core lokal (HTTP {status}).\n\nKembali ke Rustivity; login harusnya lanjut. Kalau masih di layar login, tunggu sebentar lalu klik Continue bila muncul."),
                                    );
                                }
                                Ok(callback_proxy::AcceptOutcome::Queued) => {
                                    let remaining = proxy
                                        .status()
                                        .map(|st| st.remaining_secs)
                                        .unwrap_or(callback_proxy::PROXY_TIMEOUT_SECS);
                                    host_log!("callback localhost diantre terenkripsi di proxy host; listener core belum siap, sisa {remaining} detik");
                                    win::message_box_info(
                                        "Rustivity — callback diantre",
                                        &format!("Callback diterima dan diantre terenkripsi di memori Rustivity (hidup {}:{:02} lagi). Listener core lama sudah mati, jadi callback diteruskan otomatis ke listener core terbaru begitu core siap — tidak perlu tempel ulang. Refresh halaman callback Chrome juga akan diterima host.\n\nBuka account manager untuk lihat countdown callback proxy.", remaining / 60, remaining % 60),
                                    );
                                    state.reconcile_account_cards();
                                    let _ = webview.load_html(&picker_html_state(&state, Some("Callback diantre terenkripsi di proxy host; diteruskan ke listener core terbaru begitu core siap.")));
                                }
                                Err(e) => {
                                    host_log!("callback localhost ditolak proxy: {e}");
                                    win::message_box(
                                        "Rustivity — callback gagal",
                                        &format!("Callback tidak valid untuk proxy host: {e}"),
                                    );
                                }
                            }
                        }
                    },
                }
            }
            Event::UserEvent(UserEvent::RpcModel(model)) => {
                if let Some(handle) = &state.discord {
                    if let Ok(mut rpc) = handle.state.lock() {
                        rpc.model = model.chars().take(80).collect();
                    }
                }
            }
            Event::UserEvent(UserEvent::RpcProject(project)) => {
                if let Some(handle) = &state.discord {
                    if let Ok(mut rpc) = handle.state.lock() {
                        rpc.project = project.chars().take(80).collect();
                    }
                }
            }
            Event::UserEvent(UserEvent::UpdateCheckDone(result, manual)) => {
                let sumber = if manual { "tray" } else { "background" };
                match result {
                    Ok(Some(info)) => {
                        host_log!(
                            "cek update ({sumber}): update tersedia v{} (sekarang v{})",
                            info.version,
                            update::current_version()
                        );
                        state.pending_update = Some(info);
                        state.update_dismissed = false;
                        if manual {
                            show_window!();
                        }
                        apply_update_banner!();
                    }
                    Ok(None) => {
                        host_log!(
                            "cek update ({sumber}): tidak ada versi baru (sekarang v{})",
                            update::current_version()
                        );
                        if manual {
                            win::message_box_info(
                                "AgyHost — cek update",
                                &format!(
                                    "Sudah versi terbaru (v{}).",
                                    update::current_version()
                                ),
                            );
                        }
                    }
                    Err(message) => {
                        // Background: diam saja di log. Manual: laporkan.
                        host_log!("cek update ({sumber}) gagal: {message}");
                        if manual {
                            win::message_box("AgyHost — cek update gagal", &message);
                        }
                    }
                }
            }
            Event::UserEvent(UserEvent::UpdateDismiss) => {
                state.update_dismissed = true;
            }
            Event::UserEvent(UserEvent::UpdateNow) => {
                if state.updating {
                    host_log!("update sudah berjalan; klik diabaikan");
                    return;
                }
                let Some(info) = state.pending_update.clone() else {
                    host_log!("update:now tanpa pending update; diabaikan");
                    return;
                };
                state.updating = true;
                let update_proxy = proxy.clone();
                let data_dir = state.data_dir.clone();
                host_log!("update ke v{} dimulai atas klik user", info.version);
                std::thread::spawn(move || {
                    let progress_proxy = update_proxy.clone();
                    let result = update::perform_update(&info, &data_dir, move |status| {
                        let _ = progress_proxy.send_event(UserEvent::UpdateProgress(status));
                    });
                    match result {
                        Ok(exe) => {
                            let _ = update_proxy.send_event(UserEvent::UpdateReady(exe));
                        }
                        Err(message) => {
                            let _ = update_proxy.send_event(UserEvent::UpdateFailed(message));
                        }
                    }
                });
            }
            Event::UserEvent(UserEvent::UpdateProgress(status)) => {
                if status.is_empty() {
                    // Sinyal tampilkan ulang banner (mis. setelah UI
                    // core selesai load).
                    apply_update_banner!();
                    apply_conflict_warning!();
                } else {
                    let _ = webview.evaluate_script(&splash::set_update_status_js(&status));
                }
            }
            Event::UserEvent(UserEvent::UpdateFailed(message)) => {
                state.updating = false;
                host_log!("update gagal: {message}");
                show_window!();
                let _ = webview.evaluate_script(&splash::show_update_error_js(&message));
                win::message_box("AgyHost — update gagal", &message);
            }
            Event::UserEvent(UserEvent::UpdateReady(exe)) => {
                host_log!("update terpasang; restart ke exe baru: {}", exe.display());
                state.snapshot_before_exit();
                state.stop_core(&allowed);
                drop(tray_icon.take());
                // Lepas mutex single-instance untuk proses baru.
                drop(instance_guard.take());
                let args: Vec<String> = std::env::args().skip(1).collect();
                match win::hidden_command(&exe).args(&args).spawn() {
                    Ok(_) => {
                        host_log!("proses baru jalan; proses lama keluar bersih");
                    }
                    Err(e) => {
                        win::message_box(
                            "AgyHost — update terpasang",
                            &format!(
                                "Versi baru sudah terpasang di {}, tapi gagal                                  dijalankan otomatis: {e}\n\nJalankan AgyHost.exe                                  manual untuk memakai versi baru.",
                                exe.display()
                            ),
                        );
                    }
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::WindowControl(action)) => {
                // electronNative window controls dari UI core.
                host_log!("window control dari UI: {action}");
                match action.as_str() {
                    "drag" => {
                        let _ = window.drag_window();
                    }
                    "toggleMaximize" => {
                        window.set_maximized(!window.is_maximized());
                        let _ = webview.evaluate_script(&format!(
                            "window.__agySetMaximized && window.__agySetMaximized({})",
                            window.is_maximized()
                        ));
                    }
                    _ if action.starts_with("resize:") => {
                        use tao::window::ResizeDirection;
                        let direction = match &action["resize:".len()..] {
                            "north" => Some(ResizeDirection::North),
                            "south" => Some(ResizeDirection::South),
                            "east" => Some(ResizeDirection::East),
                            "west" => Some(ResizeDirection::West),
                            "northeast" => Some(ResizeDirection::NorthEast),
                            "northwest" => Some(ResizeDirection::NorthWest),
                            "southeast" => Some(ResizeDirection::SouthEast),
                            "southwest" => Some(ResizeDirection::SouthWest),
                            _ => None,
                        };
                        if let Some(direction) = direction {
                            let _ = window.drag_resize_window(direction);
                        }
                    }
                    "zoomIn" | "zoomOut" | "zoomReset" => {
                        state.zoom_percent = match action.as_str() {
                            "zoomIn" => zoom_step(state.zoom_percent, 1),
                            "zoomOut" => zoom_step(state.zoom_percent, -1),
                            _ => 100,
                        };
                        if let Err(e) = webview.zoom(state.zoom_percent as f64 / 100.0) {
                            host_log!("PERINGATAN: zoom {}% gagal: {e}", state.zoom_percent);
                        }
                        state.save_host_settings();
                        let _ = webview.evaluate_script(&format!(
                            "window.__agySetZoom && window.__agySetZoom({}, true)",
                            state.zoom_percent
                        ));
                        host_log!("zoom {}%", state.zoom_percent);
                    }
                    "minimize" => window.set_minimized(true),
                    "maximize" => window.set_maximized(true),
                    "unmaximize" => window.set_maximized(false),
                    "toggleDevTools" => webview.open_devtools(),
                    "close" => {
                        if state.close_to_tray && tray_icon.is_some() {
                            window.set_visible(false);
                        } else {
                            state.snapshot_before_exit();
                            state.stop_core(&allowed);
                            drop(tray_icon.take());
                            *control_flow = ControlFlow::Exit;
                        }
                    }
                    "relaunch" => {
                        state.snapshot_before_exit();
                        state.stop_core(&allowed);
                        // Lepas mutex single-instance supaya instance
                        // baru tidak mengira kita masih jalan.
                        drop(instance_guard.take());
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = win::hidden_command(exe).spawn();
                        }
                        drop(tray_icon.take());
                        *control_flow = ControlFlow::Exit;
                    }
                    _ => host_log!("window control tidak dikenal: {action}"),
                }
            }
            Event::UserEvent(UserEvent::Tray(action)) => match action {
                tray::TrayAction::Show => {
                    show_window!();
                }
                tray::TrayAction::SwitchTo(slug) => {
                    show_window!();
                    host_log!("switch satu klik dari submenu tray ke profil {slug}");
                    let _ = proxy.send_event(UserEvent::SelectProfile(slug));
                }
                tray::TrayAction::SwitchAccount => {
                    show_window!();
                    host_log!("kelola akun dari tray");
                    if !confirm_leave_login(&state, "") {
                        host_log!("kelola akun dibatalkan user (login belum selesai)");
                        return;
                    }
                    state.stop_core(&allowed);
                    state.generation += 1;
                    let _ = webview.load_html(&picker_html_state(&state,
                        None,
                    ));
                    apply_update_banner!();
                }
                tray::TrayAction::OpenProfileData => {
                    // Folder .gemini profil aktif: default = home asli,
                    // tambahan = home profilnya. Di sinilah plugin +
                    // data core profil itu tinggal.
                    let home = profile::profile_home(&state.data_dir, &state.current.slug)
                        .unwrap_or_else(|| {
                            PathBuf::from(
                                std::env::var("USERPROFILE")
                                    .or_else(|_| std::env::var("HOME"))
                                    .unwrap_or_default(),
                            )
                        });
                    let folder = home.join(".gemini");
                    let _ = std::fs::create_dir_all(&folder);
                    host_log!(
                        "buka folder data profil {}: {}",
                        state.current.slug,
                        folder.display()
                    );
                    if !win::open_external(&folder.to_string_lossy()) {
                        win::message_box(
                            "AgyHost",
                            &format!("Gagal membuka folder:\n{}", folder.display()),
                        );
                    }
                }
                tray::TrayAction::CheckUpdate => {
                    host_log!("cek update manual dari tray");
                    let check_proxy = proxy.clone();
                    std::thread::spawn(move || {
                        let result =
                            update::check_for_update_fresh().map(|outcome| outcome.update);
                        let _ = check_proxy
                            .send_event(UserEvent::UpdateCheckDone(result, true));
                    });
                }
                tray::TrayAction::InstallCli => {
                    host_log!("pasang perintah antigravity dari tray");
                    match cli::install_cli(&state.data_dir) {
                        Ok(summary) => {
                            win::message_box_info("AgyHost — perintah antigravity", &summary)
                        }
                        Err(message) => {
                            win::message_box("AgyHost — pasang perintah gagal", &message)
                        }
                    }
                }
                tray::TrayAction::OpenHostLog => {
                    let log_file = state.data_dir.join("logs").join("agy-host.log");
                    host_log!("buka log host dari tray: {}", log_file.display());
                    if !win::open_external(&log_file.to_string_lossy()) {
                        win::message_box(
                            "AgyHost",
                            &format!("Gagal membuka log host:\n{}", log_file.display()),
                        );
                    }
                }
                tray::TrayAction::OpenDevTools => {
                    show_window!();
                    host_log!("devtools dibuka dari tray");
                    webview.open_devtools();
                }
                tray::TrayAction::ToggleCloseToTray => {
                    state.close_to_tray = !state.close_to_tray;
                    tray::set_close_to_tray(state.close_to_tray);
                    state.save_host_settings();
                    host_log!(
                        "tutup ke tray: {}",
                        if state.close_to_tray { "ON" } else { "OFF" }
                    );
                }
                tray::TrayAction::ShowRam => {
                    let core_pid = state
                        .running
                        .as_ref()
                        .map(|core| core.lock().unwrap().child.id());
                    let mut processes = win::list_processes();
                    win::fill_private_memory(&mut processes, std::process::id());
                    let summary = win::ram_summary(&processes, std::process::id(), core_pid);
                    host_log!("ringkasan RAM:\n{summary}");
                    win::message_box_info("Rustivity — pemakaian RAM", &summary);
                }
                tray::TrayAction::ToggleLowRam => {
                    state.toggle_low_ram();
                }
                tray::TrayAction::ToggleDiscordRpc => {
                    state.toggle_discord_rpc();
                }
                tray::TrayAction::ToggleIntegratedTitlebar => {
                    state.integrated_titlebar = !state.integrated_titlebar;
                    tray::set_integrated_titlebar(state.integrated_titlebar);
                    state.save_host_settings();
                    host_log!(
                        "title bar terpadu: {} (berlaku sesudah restart)",
                        if state.integrated_titlebar { "ON" } else { "OFF" }
                    );
                    win::message_box_info(
                        "AgyHost — title bar",
                        if state.integrated_titlebar {
                            "Title bar terpadu diaktifkan.\n\nRestart AgyHost untuk menerapkannya."
                        } else {
                            "Title bar Windows bawaan diaktifkan.\n\nRestart AgyHost untuk menerapkannya."
                        },
                    );
                }
                tray::TrayAction::RecoverProjects => {
                    let _ = proxy.send_event(UserEvent::RecoverProjects);
                }
                tray::TrayAction::InputCallback => {
                    // Jalur cadangan dari tray: dialog input Windows,
                    // lalu jalur validasi/redaksi yang sama persis
                    // dengan kolom callback account manager/overlay.
                    // URL tidak di-log dan tidak disimpan.
                    host_log!("input URL callback diminta dari tray");
                    let callback_proxy = proxy.clone();
                    std::thread::spawn(move || {
                        if let Some(url) = win::input_box(
                            "Rustivity \u{2014} URL callback",
                            "Tempel URL callback dari Chrome:\nhttp://localhost:<port>/auth/callback?...",
                        ) {
                            let _ = callback_proxy
                                .send_event(UserEvent::AuthCallback(url));
                        }
                    });
                }
                tray::TrayAction::Quit => {
                    host_log!("keluar dari tray; mematikan core bersih");
                    state.snapshot_before_exit();
                    state.stop_core(&allowed);
                    drop(tray_icon.take());
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_manual_routing_host_vs_core() {
        assert_eq!(callback_route(Some(2097), 2097), CallbackRoute::OAuthHost);
        assert_eq!(
            callback_route(Some(2097), 47095),
            CallbackRoute::OAuthPortMismatch(2097)
        );
        assert_eq!(callback_route(None, 47095), CallbackRoute::Core);
    }

    #[test]
    fn auth_callback_validation_strict() {
        assert_eq!(
            parse_auth_callback("http://localhost:38871/auth/callback?state=x&code=y")
                .unwrap()
                .0,
            38871
        );
        assert!(parse_auth_callback("http://127.0.0.1:1234/auth/callback?state=x").is_ok());
        assert!(parse_auth_callback("https://localhost:1/auth/callback?state=x").is_err());
        assert!(parse_auth_callback("http://evil.example:1/auth/callback?state=x").is_err());
        assert!(parse_auth_callback("http://localhost:1/other?state=x").is_err());
        assert!(parse_auth_callback("http://localhost:1/auth/callback").is_err());
        assert!(parse_auth_callback("http://user@localhost:1/auth/callback?state=x").is_err());
        assert!(parse_auth_callback("http://localhost:1/auth/callback?state=x#frag").is_err());
    }

    #[test]
    fn parse_cli_flags() {
        let args = parse_args_from(
            ["--install-cli".to_string(), "--check-update".to_string()].into_iter(),
        )
        .unwrap();
        assert!(args.install_cli);
        assert!(args.check_update);
        let args =
            parse_args_from(["--profile".to_string(), "kedua".to_string()].into_iter()).unwrap();
        assert_eq!(args.profile.as_deref(), Some("kedua"));
        assert!(!args.install_cli);
        assert!(parse_args_from(["--ngawur".to_string()].into_iter()).is_err());
    }

    #[test]
    fn settings_parse_defaults_true() {
        assert!(parse_bool_setting("", "close_to_tray"));
        assert!(parse_bool_setting(
            "{\"close_to_tray\": true}",
            "close_to_tray"
        ));
        assert!(!parse_bool_setting(
            "{\"close_to_tray\": false}",
            "close_to_tray"
        ));
        assert!(!parse_bool_setting(
            "{ \"integrated_titlebar\":false }",
            "integrated_titlebar"
        ));
        assert!(parse_bool_setting(
            "{\"close_to_tray\": false}",
            "integrated_titlebar"
        ));
        let args = parse_args_from(["--native-titlebar".to_string()].into_iter()).unwrap();
        assert!(args.native_titlebar);
    }

    #[test]
    fn zoom_step_clamp_reset() {
        assert_eq!(zoom_step(100, 1), 110);
        assert_eq!(zoom_step(100, -1), 90);
        assert_eq!(zoom_step(200, 1), 200);
        assert_eq!(zoom_step(50, -1), 50);
        assert_eq!(zoom_clamp(0), 50);
        assert_eq!(zoom_clamp(999), 200);
        assert_eq!(zoom_clamp(114), 110);
        assert_eq!(zoom_clamp(115), 120);
        assert_eq!(parse_zoom_setting(""), 100);
        assert_eq!(parse_zoom_setting("{\"zoom_percent\": 130}"), 130);
        assert_eq!(parse_zoom_setting("{\"zoom_percent\": 999}"), 200);
        assert_eq!(parse_zoom_setting("{\"zoom_percent\": \"x\"}"), 100);
    }

    #[test]
    fn browser_args_never_disables_gpu() {
        let default = browser_args(false);
        assert!(default.contains("--ignore-certificate-errors"));
        assert!(default.contains("--disable-crash-reporter"));
        assert!(default.contains("--max-old-space-size=256"));
        assert!(
            !default.contains("--disable-gpu"),
            "default GPU tetap hidup"
        );
        let low = browser_args(true);
        assert!(
            !low.contains("--disable-gpu"),
            "low_ram tidak boleh mematikan GPU: {low}"
        );
        assert!(low.contains("--max-old-space-size=128"));
        assert!(
            !low.contains("--disable-software-rasterizer"),
            "software rasterizer adalah pengganti GPU, jangan dimatikan"
        );
        // Fitur voice/login tidak disentuh argumen hemat.
        for args in [&default, &low] {
            assert!(!args.contains("disable-audio"));
            assert!(!args.contains("mute-audio"));
        }
    }

    #[test]
    fn low_ram_setting_and_flag() {
        assert!(!parse_bool_setting_default("", "low_ram", false));
        assert!(parse_bool_setting_default(
            "{\"low_ram\": true}",
            "low_ram",
            false
        ));
        assert!(!parse_bool_setting_default(
            "{\"low_ram\": false}",
            "low_ram",
            false
        ));
        let args = parse_args_from(["--low-ram".to_string()].into_iter()).unwrap();
        assert!(args.low_ram);
    }

    #[test]
    fn percent_codec_roundtrip() {
        assert_eq!(percent_decode("Akun%20Kedua"), "Akun Kedua");
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_encode("a b/c"), "a%20b%2Fc");
        assert_eq!(
            percent_decode(&percent_encode("Akun é / kedua")),
            "Akun é / kedua"
        );
    }

    #[test]
    fn switch_loop_guard_max_one_restart() {
        assert!(switch_restart_allowed(0));
        assert!(!switch_restart_allowed(1));
        assert!(!switch_restart_allowed(2));
        // Event generasi lama / belum ada generation dibuang.
        assert!(auth_event_current(7, 7));
        assert!(!auth_event_current(6, 7));
        assert!(!auth_event_current(0, 7));
        assert!(!auth_event_current(8, 7));
    }

    #[test]
    fn callback_path_variants_and_port_in_error() {
        for path in ["/auth/callback", "/oauth/callback", "/callback"] {
            let (port, pq) =
                parse_auth_callback(&format!("http://localhost:54321{path}?code=dummy&state=x"))
                    .unwrap();
            assert_eq!(port, 54321);
            assert!(pq.starts_with(path));
        }
        let err = parse_auth_callback("http://localhost:54321/lain?code=rahasia").unwrap_err();
        assert!(err.contains("/lain") && err.contains("54321") && !err.contains("rahasia"));
    }
    #[test]
    fn fresh_login_email_must_differ_from_previous() {
        // Dummy dua akun: profil 2 hasil login email utama ditolak,
        // email kedua diterima, duplikat kartu lain ditolak.
        assert!(!fresh_login_email_allowed(
            "utama@example.com",
            &[],
            "UTAMA@example.com"
        ));
        assert!(fresh_login_email_allowed(
            "utama@example.com",
            &["utama@example.com".into()],
            "kedua@example.com"
        ));
        assert!(!fresh_login_email_allowed(
            "utama@example.com",
            &["kedua@example.com".into()],
            "kedua@example.com"
        ));
        assert!(!fresh_login_email_allowed("utama@example.com", &[], ""));
    }

    #[test]
    fn startup_grant_aktif_segar_tidak_ditimpa_vault_basi() {
        let vault = credstore::Grant {
            email: "a@example.com".into(),
            access_token: String::new(),
            refresh_token: "refresh-lama".into(),
            id_token: None,
            expiry_epoch: 100,
            project_id: None,
        };
        let mut active = vault.clone();
        active.refresh_token = "refresh-baru-rotasi".into();
        active.expiry_epoch = 200;
        // Kill/restart persist: grant aktif hasil rotasi core menang.
        assert!(active_grant_fresher(&vault, Some(&active)));
        // Refresh sama = vault cukup, injeksi normal.
        let same = vault.clone();
        assert!(!active_grant_fresher(&vault, Some(&same)));
        // Email beda = akun lain di store, vault tujuan menang.
        let mut other = active.clone();
        other.email = "b@example.com".into();
        assert!(!active_grant_fresher(&vault, Some(&other)));
        // Aktif lebih tua dari vault = vault menang.
        let mut older = active.clone();
        older.expiry_epoch = 50;
        assert!(!active_grant_fresher(&vault, Some(&older)));
        assert!(!active_grant_fresher(&vault, None));
    }

    #[test]
    fn pending_rollback_startup_akun_sama_kosong() {
        assert_eq!(pending_rollback_for("default", "default", true), None);
        assert_eq!(
            pending_rollback_for("default", "akun-2", true).as_deref(),
            Some("default")
        );
        assert_eq!(pending_rollback_for("", "akun-2", true), None);
        assert_eq!(pending_rollback_for("default", "akun-2", false), None);
    }
}
