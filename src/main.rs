//! AgyHost v0.1.1 — host Rust ringan pengganti Electron untuk Antigravity.
//!
//! Arsitektur (pilihan A): UI/host = Rust + wry/tao + WebView2,
//! core agent = `language_server.exe` Go milik Google dari instalasi
//! Antigravity resmi user sendiri. Repo ini tidak membundel binary/UI
//! Google apa pun.
//!
//! Alur: locate core -> cek versi (peringatan bug SSD) -> jendela +
//! splash gelap inline -> spawn core di background dengan flag resmi ->
//! parse port loopback -> probe skema http/https -> navigasi WebView2
//! ke UI core dengan shim bridge -> jendela ditutup = core dimatikan
//! (kill + job object), tidak ada orphan. Core gagal = halaman error
//! inline gaya sama, bukan dialog/putih polos.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod core;
mod log;
mod shim;
mod splash;
mod win;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebViewBuilder};

#[cfg(windows)]
use wry::WebViewBuilderExtWindows;

enum UserEvent {
    Status(String),
    CoreReady(Box<core::RunningCore>, String),
    CoreFailed(String),
    CoreExited,
    Retry,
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
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        core_override: None,
        ide_version_override: None,
        app_data_dir: "antigravity".to_string(),
        port_timeout_secs: 60,
        devtools: cfg!(debug_assertions),
    };
    let mut iter = std::env::args().skip(1);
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
            "--devtools" => args.devtools = true,
            "--help" | "-h" => {
                return Err(
                    "AgyHost v0.1.1 — host Rust untuk core Antigravity resmi.\n\n\
                     Opsi:\n\
                     \x20 --core <path>          path language_server.exe (atau env AGY_CORE_PATH)\n\
                     \x20 --ide-version <versi>  override versi Antigravity, mis. 2.42.1\n\
                     \x20 --app-data-dir <nama>  folder data core (default: antigravity)\n\
                     \x20 --port-timeout <detik> batas tunggu port core (default: 60)\n\
                     \x20 --devtools             aktifkan devtools WebView2"
                        .to_string(),
                );
            }
            other => {
                return Err(format!(
                    "Argumen tidak dikenal: {other}\nJalankan dengan --help."
                ))
            }
        }
    }
    Ok(args)
}

/// Folder data host sendiri: %LOCALAPPDATA%\AgyHost (log + profil WebView2).
fn host_data_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("AgyHost");
    }
    std::env::temp_dir().join("AgyHost")
}

fn fatal(message: &str) -> ! {
    host_log!("FATAL: {message}");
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

/// URL loopback ke port core tapi skemanya salah (mis. UI mencoba https
/// padahal probe bilang http): blokir di tempat, jangan lempar ke
/// browser default.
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
    if url.starts_with("https://") || url.starts_with("http://") {
        host_log!("buka link eksternal di browser default: {url}");
        if !win::open_external(url) {
            host_log!("PERINGATAN: gagal membuka browser default untuk {url}");
        }
    } else {
        host_log!("link eksternal ditolak (skema bukan http/https): {url}");
    }
}

struct SpawnParams {
    core_path: PathBuf,
    ide_version: String,
    csrf_token: String,
    app_data_dir: String,
    port_timeout: Duration,
}

fn spawn_in_background(proxy: EventLoopProxy<UserEvent>, params: SpawnParams) {
    std::thread::spawn(move || {
        let _ = proxy.send_event(UserEvent::Status("Menyalakan core…".to_string()));
        match core::spawn_core(
            &core::CoreConfig {
                core_path: params.core_path,
                ide_version: params.ide_version,
                csrf_token: params.csrf_token.clone(),
                app_data_dir: params.app_data_dir,
            },
            params.port_timeout,
        ) {
            Ok(running) => {
                let url = format!(
                    "{}://127.0.0.1:{}/?csrf_token={}",
                    running.scheme.as_str(),
                    running.port,
                    params.csrf_token
                );
                let _ = proxy.send_event(UserEvent::Status("Menghubungkan ke UI…".to_string()));
                let _ = proxy.send_event(UserEvent::CoreReady(Box::new(running), url));
            }
            Err(message) => {
                let _ = proxy.send_event(UserEvent::CoreFailed(message));
            }
        }
    });
}

fn window_icon() -> Option<tao::window::Icon> {
    // Ikon orbit+A 64x64 RGBA mentah, digenerate sendiri (assets/).
    tao::window::Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok()
}

fn main() {
    let data_dir = host_data_dir();
    let log_path = data_dir.join("logs").join("agy-host.log");
    log::init(&log_path);
    host_log!("=== AgyHost v0.1.1 start ===");

    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => fatal(&message),
    };

    // 1) Locate core dari instalasi resmi (cepat, sebelum splash).
    let core_path = match core::locate_core(args.core_override.as_deref()) {
        Ok(path) => path,
        Err(tried) => {
            let list = tried
                .iter()
                .map(|p| format!("- {}", p.display()))
                .collect::<Vec<_>>()
                .join("\n");
            fatal(&format!(
                "Core Antigravity (language_server.exe) tidak ditemukan.\n\n\
                 Path yang dicoba:\n{list}\n\n\
                 Install Antigravity resmi dulu, atau arahkan manual:\n\
                 AgyHost.exe --core \"C:\\path\\ke\\language_server.exe\"\n\
                 (atau set environment variable AGY_CORE_PATH)."
            ));
        }
    };
    host_log!("core ditemukan: {}", core_path.display());

    // 2) Versi + peringatan bug SSD.
    let ide_version = args
        .ide_version_override
        .clone()
        .or_else(|| core::detect_ide_version(&core_path))
        .unwrap_or_else(|| {
            host_log!(
                "PERINGATAN: versi Antigravity tidak terdeteksi; pakai 0.0.0. \
                 Gunakan --ide-version <versi> bila UI menolak."
            );
            "0.0.0".to_string()
        });
    match core::parse_version(&ide_version) {
        Some(version) if version < core::MIN_SAFE_VERSION => {
            let message = format!(
                "PERINGATAN BUG SSD: Antigravity terdeteksi versi {ide_version}, \
                 di bawah 2.40.1.\n\n\
                 Versi lama punya bug fatal: task log command background \
                 di-rewrite penuh kira-kira tiap detik dan bisa menulis \
                 ratusan GB ke SSD dalam beberapa jam.\n\n\
                 Update Antigravity resmi ke 2.40.1+ dulu sebelum memakai \
                 host ini untuk command background panjang. Host tetap \
                 dilanjutkan atas risiko sendiri."
            );
            host_log!("{message}");
            win::message_box("AgyHost — peringatan bug SSD", &message);
        }
        Some(_) => {
            host_log!("versi Antigravity {ide_version} >= 2.40.1 (fix bug SSD)");
        }
        None => {
            host_log!("versi '{ide_version}' tidak bisa diparse; cek bug SSD manual");
        }
    }

    // 3) Jendela + splash gelap langsung, core spawn di background.
    let csrf_token = core::new_csrf_token();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let window = match WindowBuilder::new()
        .with_title("Antigravity")
        .with_inner_size(tao::dpi::LogicalSize::new(1400.0, 900.0))
        .with_window_icon(window_icon())
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(e) => fatal(&format!("Gagal membuat jendela: {e}")),
    };

    let home_dir = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let shim_js = shim::build_shim(&shim::ShimConfig {
        csrf_token: csrf_token.clone(),
        ide_version: ide_version.clone(),
        home_dir: home_dir.clone(),
        tmp_dir: std::env::temp_dir().to_string_lossy().into_owned(),
        // Tebakan lokasi data core di Windows; UI mungkin tidak memakai
        // field ini. Ditandai belum terverifikasi di README.
        app_data_dir: format!("{home_dir}\\.gemini\\{}", args.app_data_dir),
    });

    let allowed: AllowedOrigin = Arc::new(Mutex::new(None));
    let allowed_nav = Arc::clone(&allowed);
    let allowed_new_window = Arc::clone(&allowed);
    let ipc_proxy = event_loop.create_proxy();

    let mut web_context = WebContext::new(Some(data_dir.join("webview2")));
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_html(splash::splash_html())
        .with_background_color((16, 16, 16, 255))
        .with_initialization_script_for_main_only(shim_js, true)
        .with_devtools(args.devtools)
        .with_autoplay(true)
        .with_clipboard(true)
        .with_permission_handler(|kind| match kind {
            // Voice butuh mic; izin akhir tetap di tangan Windows/user.
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .with_ipc_handler(move |request| {
            let body = request.body().clone();
            if let Some(url) = body.strip_prefix("openUrl:") {
                open_external_checked(url);
            } else if body == "openSettings:mic" {
                host_log!("buka pengaturan privasi mikrofon Windows");
                win::open_external("ms-settings:privacy-microphone");
            } else if body == "retry:" {
                let _ = ipc_proxy.send_event(UserEvent::Retry);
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
                host_log!("navigasi loopback skema salah diblokir: {url}");
                false
            } else {
                // Navigasi top-level keluar dari core (mis. OAuth Google)
                // dibuka di browser default; WebView tetap di UI core.
                open_external_checked(&url);
                false
            }
        })
        .with_new_window_req_handler(move |url, _features| {
            if is_loopback_core_url(&url, &allowed_new_window) {
                NewWindowResponse::Allow
            } else if is_loopback_wrong_scheme(&url, &allowed_new_window) {
                host_log!("window.open loopback skema salah diblokir: {url}");
                NewWindowResponse::Deny
            } else {
                open_external_checked(&url);
                NewWindowResponse::Deny
            }
        });

    // Sertifikat: skema core baru diketahui setelah probe, sedangkan
    // argumen browser WebView2 harus ditentukan saat WebView dibuat
    // (splash tampil duluan). Bila core ternyata HTTPS self-signed,
    // --ignore-certificate-errors dibutuhkan; bila HTTP, argumen ini
    // tidak berpengaruh ke UI utama (tidak ada TLS ke loopback) dan
    // hanya menyentuh subresource https di dalam UI. Mitigasi tetap:
    // navigasi top-level dikunci ke origin core hasil probe dan link
    // eksternal dibuka di browser default. Lihat README.
    #[cfg(windows)]
    let builder = builder.with_additional_browser_args(
        "--ignore-certificate-errors \
         --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
         --autoplay-policy=no-user-gesture-required",
    );

    let webview = match builder.build(&window) {
        Ok(webview) => webview,
        Err(e) => fatal(&format!(
            "Gagal membuat WebView2: {e}\n\n\
             Pastikan Microsoft Edge WebView2 Runtime terinstall \
             (bawaan Windows 11; di Windows 10 install dari Microsoft)."
        )),
    };

    let spawn_params = SpawnParams {
        core_path: core_path.clone(),
        ide_version: ide_version.clone(),
        csrf_token: csrf_token.clone(),
        app_data_dir: args.app_data_dir.clone(),
        port_timeout: Duration::from_secs(args.port_timeout_secs),
    };
    spawn_in_background(
        event_loop.create_proxy(),
        SpawnParams {
            core_path: spawn_params.core_path.clone(),
            ide_version: spawn_params.ide_version.clone(),
            csrf_token: spawn_params.csrf_token.clone(),
            app_data_dir: spawn_params.app_data_dir.clone(),
            port_timeout: spawn_params.port_timeout,
        },
    );

    let monitor_proxy = event_loop.create_proxy();
    let retry_proxy = event_loop.create_proxy();
    host_log!("splash tampil; core spawn di background");
    let mut running: Option<Arc<Mutex<core::RunningCore>>> = None;
    let log_path_text = log_path.to_string_lossy().into_owned();
    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                host_log!("jendela ditutup user; mematikan core");
                if let Some(running) = &running {
                    running.lock().unwrap().shutdown();
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Status(status)) => {
                let _ = webview.evaluate_script(&splash::set_status_js(&status));
            }
            Event::UserEvent(UserEvent::CoreReady(core_running, url)) => {
                host_log!(
                    "membuka UI core: {}://127.0.0.1:{}/ (csrf disembunyikan dari log)",
                    core_running.scheme.as_str(),
                    core_running.port
                );
                *allowed.lock().unwrap() = Some((core_running.scheme, core_running.port));
                let shared = Arc::new(Mutex::new(*core_running));
                // Monitor core: mati di tengah jalan -> halaman error
                // inline, jangan tinggalkan UI menggantung.
                {
                    let proxy = monitor_proxy.clone();
                    let watch = Arc::clone(&shared);
                    std::thread::spawn(move || loop {
                        std::thread::sleep(Duration::from_secs(2));
                        let exited = {
                            let mut guard = watch.lock().unwrap();
                            matches!(guard.child.try_wait(), Ok(Some(_)))
                        };
                        if exited {
                            let _ = proxy.send_event(UserEvent::CoreExited);
                            break;
                        }
                    });
                }
                running = Some(shared);
                if let Err(e) = webview.load_url(&url) {
                    host_log!("gagal navigasi ke UI core: {e}");
                }
            }
            Event::UserEvent(UserEvent::CoreFailed(message)) => {
                host_log!("core gagal: {message}");
                let _ = webview.load_html(&splash::error_html(&message, &log_path_text));
            }
            Event::UserEvent(UserEvent::CoreExited) => {
                host_log!("core berhenti di tengah jalan");
                running = None;
                let _ = webview.load_html(&splash::error_html(
                    "Core Antigravity berhenti di tengah jalan.\n\n\
                     Cek log host dan log core di \
                     %APPDATA%\\Antigravity\\logs\\language_server.log, \
                     lalu coba lagi.",
                    &log_path_text,
                ));
            }
            Event::UserEvent(UserEvent::Retry) => {
                host_log!("user menekan Coba lagi; spawn core ulang");
                if let Some(old) = &running {
                    old.lock().unwrap().shutdown();
                }
                running = None;
                *allowed.lock().unwrap() = None;
                let _ = webview.load_html(&splash::splash_html());
                spawn_in_background(
                    retry_proxy.clone(),
                    SpawnParams {
                        core_path: spawn_params.core_path.clone(),
                        ide_version: spawn_params.ide_version.clone(),
                        csrf_token: spawn_params.csrf_token.clone(),
                        app_data_dir: spawn_params.app_data_dir.clone(),
                        port_timeout: spawn_params.port_timeout,
                    },
                );
            }
            _ => {}
        }
    });
}
