//! AgyHost v0.1 — host Rust ringan pengganti Electron untuk Antigravity.
//!
//! Arsitektur (pilihan A): UI/host = Rust + wry/tao + WebView2,
//! core agent = `language_server.exe` Go milik Google dari instalasi
//! Antigravity resmi user sendiri. Repo ini tidak membundel binary/UI
//! Google apa pun.
//!
//! Alur: locate core -> cek versi (peringatan bug SSD) -> spawn core
//! dengan flag resmi -> parse port loopback -> buka WebView2 ke UI core
//! dengan shim bridge -> jendela ditutup = core dimatikan (kill + job
//! object), tidak ada orphan.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod core;
mod log;
mod shim;
mod win;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebViewBuilder};

#[cfg(windows)]
use wry::WebViewBuilderExtWindows;

enum UserEvent {
    CoreExited,
}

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
                    "AgyHost v0.1 — host Rust untuk core Antigravity resmi.\n\n\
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

fn is_loopback_core_url(url: &str, port: u16) -> bool {
    url.starts_with(&format!("https://127.0.0.1:{port}/"))
        || url == format!("https://127.0.0.1:{port}")
        || url.starts_with(&format!("http://127.0.0.1:{port}/"))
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

fn main() {
    let data_dir = host_data_dir();
    log::init(&data_dir.join("logs").join("agy-host.log"));
    host_log!("=== AgyHost v0.1 start ===");

    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => fatal(&message),
    };

    // 1) Locate core dari instalasi resmi.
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

    // 3) Spawn core + tunggu port.
    let csrf_token = core::new_csrf_token();
    let running = match core::spawn_core(
        &core::CoreConfig {
            core_path: core_path.clone(),
            ide_version: ide_version.clone(),
            csrf_token: csrf_token.clone(),
            app_data_dir: args.app_data_dir.clone(),
        },
        Duration::from_secs(args.port_timeout_secs),
    ) {
        Ok(running) => running,
        Err(message) => fatal(&message),
    };
    let port = running.port;
    let running = Arc::new(Mutex::new(running));

    // 4) Jendela + WebView2.
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let window = match WindowBuilder::new()
        .with_title("Antigravity (AgyHost Rust)")
        .with_inner_size(tao::dpi::LogicalSize::new(1400.0, 900.0))
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(e) => {
            running.lock().unwrap().shutdown();
            fatal(&format!("Gagal membuat jendela: {e}"));
        }
    };

    // Monitor core: kalau core mati di tengah jalan, tutup host dengan
    // pesan jelas, jangan tinggalkan jendela UI yang menggantung.
    {
        let proxy = event_loop.create_proxy();
        let running_watch = Arc::clone(&running);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            let exited = {
                let mut guard = running_watch.lock().unwrap();
                matches!(guard.child.try_wait(), Ok(Some(_)))
            };
            if exited {
                let _ = proxy.send_event(UserEvent::CoreExited);
                break;
            }
        });
    }

    let home_dir = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let shim_js = shim::build_shim(&shim::ShimConfig {
        csrf_token: csrf_token.clone(),
        ide_version: ide_version.clone(),
        engine_port: port,
        home_dir: home_dir.clone(),
        tmp_dir: std::env::temp_dir().to_string_lossy().into_owned(),
        // Tebakan lokasi data core di Windows; UI mungkin tidak memakai
        // field ini. Ditandai belum terverifikasi di README.
        app_data_dir: format!("{home_dir}\\.gemini\\{}", args.app_data_dir),
    });

    let ui_url = format!("https://127.0.0.1:{port}/?csrf_token={csrf_token}");
    host_log!("membuka UI core: https://127.0.0.1:{port}/ (csrf disembunyikan dari log)");

    let mut web_context = WebContext::new(Some(data_dir.join("webview2")));
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&ui_url)
        .with_initialization_script_for_main_only(shim_js, true)
        .with_devtools(args.devtools)
        .with_autoplay(true)
        .with_clipboard(true)
        .with_permission_handler(|kind| match kind {
            // Voice butuh mic; izin akhir tetap di tangan Windows/user.
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .with_ipc_handler(|request| {
            let body = request.body().clone();
            if let Some(url) = body.strip_prefix("openUrl:") {
                open_external_checked(url);
            } else if body == "openSettings:mic" {
                host_log!("buka pengaturan privasi mikrofon Windows");
                win::open_external("ms-settings:privacy-microphone");
            } else if let Some(message) = body.strip_prefix("log:") {
                crate::log::line(&format!("[ui] {message}"));
            } else {
                crate::log::line(&format!("[ui ipc tidak dikenal] {body}"));
            }
        })
        .with_navigation_handler(move |url| {
            if is_loopback_core_url(&url, port)
                || url == "about:blank"
                || url.starts_with("data:")
                || url.starts_with("blob:")
            {
                true
            } else {
                // Navigasi top-level keluar dari core (mis. OAuth Google)
                // dibuka di browser default; WebView tetap di UI core.
                open_external_checked(&url);
                false
            }
        })
        .with_new_window_req_handler(move |url, _features| {
            if is_loopback_core_url(&url, port) {
                NewWindowResponse::Allow
            } else {
                open_external_checked(&url);
                NewWindowResponse::Deny
            }
        });

    // Sertifikat loopback core self-signed: WebView2 menolaknya secara
    // default. wry tidak mengekspos event ServerCertificateErrorDetected
    // untuk mengizinkan HANYA 127.0.0.1, jadi v0.1 memakai
    // --ignore-certificate-errors untuk seluruh WebView ini.
    // Mitigasi: navigasi top-level dikunci ke loopback core di atas dan
    // link eksternal dibuka di browser default (verifikasi normal).
    // Sisa risiko: subresource https dari origin lain di dalam UI juga
    // tidak diverifikasi sertifikatnya. Lihat README.
    #[cfg(windows)]
    let builder = builder.with_additional_browser_args(
        "--ignore-certificate-errors \
         --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
         --autoplay-policy=no-user-gesture-required",
    );

    let _webview = match builder.build(&window) {
        Ok(webview) => webview,
        Err(e) => {
            running.lock().unwrap().shutdown();
            fatal(&format!(
                "Gagal membuat WebView2: {e}\n\n\
                 Pastikan Microsoft Edge WebView2 Runtime terinstall \
                 (bawaan Windows 11; di Windows 10 install dari Microsoft)."
            ));
        }
    };

    host_log!("jendela siap; menunggu interaksi user");
    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                host_log!("jendela ditutup user; mematikan core");
                running.lock().unwrap().shutdown();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::CoreExited) => {
                host_log!("core berhenti di tengah jalan; menutup host");
                win::message_box(
                    "AgyHost",
                    "Core Antigravity berhenti di tengah jalan.\n\n\
                     Cek log host di %LOCALAPPDATA%\\AgyHost\\logs\\agy-host.log \
                     dan log core di %APPDATA%\\Antigravity\\logs\\language_server.log.",
                );
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
