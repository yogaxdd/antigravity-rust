//! System tray Windows (v0.2.1) via Win32 langsung
//! (`Shell_NotifyIconW` + menu popup), tanpa crate tray baru.
//!
//! Ikon tray = ikon exe sendiri. Klik kiri/double-click = tampilkan
//! jendela. Klik kanan = menu Bahasa Indonesia: Buka Antigravity,
//! submenu Ganti akun (daftar akun, klik = switch satu klik tanpa
//! membuka pemilih; "Kelola akun…" membuka account manager),
//! Buka folder data profil, Cek update, Pasang perintah
//! `antigravity`, Buka log host, DevTools, centang "Tutup ke tray", Keluar.
//!
//! Semua aksi diteruskan ke event loop utama lewat callback; modul
//! ini tidak menyentuh core/profil sendiri. Ikon dihapus saat Tray
//! di-drop (jalur Keluar dan update-restart sama-sama melewatinya),
//! jadi tidak ada ikon hantu setelah proses keluar.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    /// Buka account manager (pemilih akun).
    SwitchAccount,
    /// Switch langsung ke akun ini (slug) dari submenu tray.
    SwitchTo(String),
    OpenProfileData,
    CheckUpdate,
    InstallCli,
    OpenHostLog,
    OpenDevTools,
    ToggleCloseToTray,
    ToggleIntegratedTitlebar,
    ShowRam,
    ToggleLowRam,
    ToggleDiscordRpc,
    /// Dialog input URL callback localhost (jalur cadangan saat
    /// layar login core tidak terjangkau account manager).
    InputCallback,
    RecoverProjects,
    Quit,
}

type Callback = Box<dyn Fn(TrayAction) + Send + Sync>;

static CALLBACK: OnceLock<Mutex<Option<Callback>>> = OnceLock::new();
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static INTEGRATED_TITLEBAR: AtomicBool = AtomicBool::new(true);
static LOW_RAM: AtomicBool = AtomicBool::new(false);
static DISCORD_RPC: AtomicBool = AtomicBool::new(false);
static ACCOUNTS: OnceLock<Mutex<Vec<TrayAccount>>> = OnceLock::new();

/// Satu akun di submenu tray "Ganti akun".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayAccount {
    pub slug: String,
    pub name: String,
    pub active: bool,
    pub logged_in: bool,
}

/// Perbarui daftar akun submenu tray (dipanggil tiap profil/akun
/// berubah). Token tidak pernah ikut: hanya nama + status login.
pub fn set_accounts(accounts: Vec<TrayAccount>) {
    let slot = ACCOUNTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = slot.lock() {
        *guard = accounts;
    }
}

pub fn accounts() -> Vec<TrayAccount> {
    ACCOUNTS
        .get()
        .and_then(|slot| slot.lock().ok().map(|g| g.clone()))
        .unwrap_or_default()
}

/// ID menu item akun ke-i di submenu (jauh dari ID menu utama).
pub const ID_ACCOUNT_BASE: usize = 2000;

/// Model submenu akun: (id, label, tercentang aktif). Murni, bisa
/// di-unit-test tanpa Win32.
pub fn account_menu_items(accounts: &[TrayAccount]) -> Vec<(usize, String, bool)> {
    accounts
        .iter()
        .enumerate()
        .map(|(i, account)| {
            let status = if account.logged_in {
                "Sudah login"
            } else {
                "Belum login"
            };
            (
                ID_ACCOUNT_BASE + i,
                format!("{} ({status})", account.name),
                account.active,
            )
        })
        .collect()
}

/// Slug akun dari ID menu submenu; None bila ID bukan item akun.
pub fn account_slug_for_id(accounts: &[TrayAccount], id: usize) -> Option<String> {
    let index = id.checked_sub(ID_ACCOUNT_BASE)?;
    accounts.get(index).map(|a| a.slug.clone())
}

fn emit(action: TrayAction) {
    if let Some(slot) = CALLBACK.get() {
        if let Ok(guard) = slot.lock() {
            if let Some(callback) = guard.as_ref() {
                callback(action);
            }
        }
    }
}

/// Perbarui centang menu "Tutup ke tray" (state sebenarnya disimpan
/// pemanggil di settings.json).
pub fn set_close_to_tray(enabled: bool) {
    CLOSE_TO_TRAY.store(enabled, Ordering::Relaxed);
}

pub fn close_to_tray() -> bool {
    CLOSE_TO_TRAY.load(Ordering::Relaxed)
}

/// Perbarui centang menu "Title bar terpadu" (berlaku sesudah restart).
pub fn set_integrated_titlebar(enabled: bool) {
    INTEGRATED_TITLEBAR.store(enabled, Ordering::Relaxed);
}

pub fn integrated_titlebar() -> bool {
    INTEGRATED_TITLEBAR.load(Ordering::Relaxed)
}

/// Perbarui centang menu "Mode hemat RAM (eksperimental)" (berlaku sesudah restart).
pub fn set_low_ram(enabled: bool) {
    LOW_RAM.store(enabled, Ordering::Relaxed);
}

pub fn low_ram() -> bool {
    LOW_RAM.load(Ordering::Relaxed)
}

pub fn set_discord_rpc(enabled: bool) {
    DISCORD_RPC.store(enabled, Ordering::Relaxed);
}

pub fn discord_rpc() -> bool {
    DISCORD_RPC.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub struct Tray {
    hwnd: windows_sys::Win32::Foundation::HWND,
}

// HWND hanya dipakai dari thread event loop (dibuat + di-drop di sana).
#[cfg(windows)]
unsafe impl Send for Tray {}

#[cfg(not(windows))]
pub struct Tray;

/// Pasang ikon tray. None = gagal (host tetap jalan tanpa tray,
/// perilaku tutup jendela kembali normal). Callback dipanggil dari
/// thread event loop (WndProc jendela message-only).
pub fn install(
    callback: impl Fn(TrayAction) + Send + Sync + 'static,
    close_to_tray: bool,
    integrated_titlebar: bool,
    low_ram: bool,
) -> Option<Tray> {
    set_close_to_tray(close_to_tray);
    set_integrated_titlebar(integrated_titlebar);
    set_low_ram(low_ram);
    let slot = CALLBACK.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(Box::new(callback));
    }
    imp::install()
}

#[cfg(windows)]
impl Drop for Tray {
    fn drop(&mut self) {
        imp::remove(self.hwnd);
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Tray;
    pub fn install() -> Option<Tray> {
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::{
        account_menu_items, account_slug_for_id, accounts, close_to_tray, discord_rpc, emit,
        integrated_titlebar, low_ram, Tray, TrayAction,
    };
    use crate::host_log;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        GetCursorPos, LoadIconW, LoadImageW, PostMessageW, RegisterClassW, SetForegroundWindow,
        TrackPopupMenu, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, MF_CHECKED, MF_POPUP,
        MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP,
        WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL,
        WM_RBUTTONUP, WNDCLASSW,
    };

    const WM_TRAYICON: u32 = WM_APP + 1;
    const TRAY_ID: u32 = 1;
    const ID_SHOW: usize = 1001;
    const ID_SWITCH: usize = 1002;
    const ID_PROFILE_DATA: usize = 1003;
    const ID_CHECK_UPDATE: usize = 1004;
    const ID_INSTALL_CLI: usize = 1005;
    const ID_TOGGLE_CLOSE: usize = 1006;
    const ID_QUIT: usize = 1007;
    const ID_HOST_LOG: usize = 1008;
    const ID_DEVTOOLS: usize = 1009;
    const ID_TOGGLE_TITLEBAR: usize = 1010;
    const ID_SHOW_RAM: usize = 1011;
    const ID_TOGGLE_LOW_RAM: usize = 1012;
    const ID_TOGGLE_DISCORD: usize = 1013;
    const ID_INPUT_CALLBACK: usize = 1014;
    const ID_RECOVER_PROJECTS: usize = 1015;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn load_icon() -> HICON {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            // Ikon exe dari winresource (resource id 1, assets/icon.ico).
            // MAKEINTRESOURCE(1): integer kecil sebagai pointer resource.
            #[allow(clippy::manual_dangling_ptr)]
            let resource_id = 1usize as *const u16;
            let icon = LoadImageW(instance, resource_id, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
            if !icon.is_null() {
                return icon;
            }
            LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
        }
    }

    fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAYICON;
        data.hIcon = load_icon();
        let tip = "Rustivity (AgyHost)";
        for (dst, src) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = src;
        }
        data
    }

    unsafe fn show_menu(hwnd: HWND) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let append = |menu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU,
                      id: usize,
                      label: &str,
                      checked: bool| {
            let flags = if checked {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let label_w = wide(label);
            AppendMenuW(menu, flags, id, label_w.as_ptr());
        };
        append(menu, ID_SHOW, "Buka Rustivity", false);
        // Submenu Ganti akun: klik akun = switch satu klik langsung,
        // tanpa membuka pemilih. "Kelola akun…" membuka account
        // manager (tambah/hapus/status lengkap).
        let submenu = CreatePopupMenu();
        if !submenu.is_null() {
            for (id, label, active) in account_menu_items(&accounts()) {
                append(submenu, id, &label, active);
            }
            AppendMenuW(submenu, MF_SEPARATOR, 0, std::ptr::null());
            append(submenu, ID_SWITCH, "Kelola akun\u{2026}", false);
            let label_w = wide("Ganti akun");
            AppendMenuW(
                menu,
                MF_STRING | MF_POPUP,
                submenu as usize,
                label_w.as_ptr(),
            );
        } else {
            append(menu, ID_SWITCH, "Ganti akun", false);
        }
        append(
            menu,
            ID_INPUT_CALLBACK,
            "Masukkan URL callback\u{2026}",
            false,
        );
        append(menu, ID_RECOVER_PROJECTS, "Pulihkan Projects", false);
        append(menu, ID_PROFILE_DATA, "Buka folder data profil", false);
        append(menu, ID_CHECK_UPDATE, "Cek update", false);
        append(menu, ID_INSTALL_CLI, "Pasang perintah antigravity", false);
        append(menu, ID_HOST_LOG, "Buka log host", false);
        append(menu, ID_DEVTOOLS, "DevTools", false);
        append(menu, ID_SHOW_RAM, "Lihat pemakaian RAM", false);
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        append(menu, ID_TOGGLE_CLOSE, "Tutup ke tray", close_to_tray());
        append(
            menu,
            ID_TOGGLE_TITLEBAR,
            "Title bar terpadu",
            integrated_titlebar(),
        );
        append(
            menu,
            ID_TOGGLE_LOW_RAM,
            "Mode hemat RAM (eksperimental)",
            low_ram(),
        );
        append(
            menu,
            ID_TOGGLE_DISCORD,
            "Discord Rich Presence",
            discord_rpc(),
        );
        append(menu, ID_QUIT, "Keluar", false);
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        // Wajib supaya menu tertutup saat klik di luar.
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAYICON => {
                let event = (lparam & 0xFFFF) as u32;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => emit(TrayAction::Show),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                let action = match id {
                    ID_SHOW => Some(TrayAction::Show),
                    ID_SWITCH => Some(TrayAction::SwitchAccount),
                    ID_PROFILE_DATA => Some(TrayAction::OpenProfileData),
                    ID_CHECK_UPDATE => Some(TrayAction::CheckUpdate),
                    ID_INSTALL_CLI => Some(TrayAction::InstallCli),
                    ID_HOST_LOG => Some(TrayAction::OpenHostLog),
                    ID_DEVTOOLS => Some(TrayAction::OpenDevTools),
                    ID_TOGGLE_CLOSE => Some(TrayAction::ToggleCloseToTray),
                    ID_TOGGLE_TITLEBAR => Some(TrayAction::ToggleIntegratedTitlebar),
                    ID_SHOW_RAM => Some(TrayAction::ShowRam),
                    ID_TOGGLE_LOW_RAM => Some(TrayAction::ToggleLowRam),
                    ID_TOGGLE_DISCORD => Some(TrayAction::ToggleDiscordRpc),
                    ID_INPUT_CALLBACK => Some(TrayAction::InputCallback),
                    ID_RECOVER_PROJECTS => Some(TrayAction::RecoverProjects),
                    ID_QUIT => Some(TrayAction::Quit),
                    _ => account_slug_for_id(&accounts(), id).map(TrayAction::SwitchTo),
                };
                if let Some(action) = action {
                    emit(action);
                }
                0
            }
            WM_DESTROY => 0,
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn install() -> Option<Tray> {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class_name = wide("AgyHostTrayWindow");
            let class = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            if RegisterClassW(&class) == 0 {
                host_log!("PERINGATAN: RegisterClassW tray gagal; jalan tanpa tray");
                return None;
            }
            // Jendela message-only (HWND_MESSAGE = -3).
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                -3isize as HWND,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                host_log!("PERINGATAN: CreateWindowExW tray gagal; jalan tanpa tray");
                return None;
            }
            let data = notify_data(hwnd);
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                host_log!("PERINGATAN: Shell_NotifyIconW NIM_ADD gagal; jalan tanpa tray");
                DestroyWindow(hwnd);
                return None;
            }
            host_log!("ikon tray terpasang");
            Some(Tray { hwnd })
        }
    }

    pub fn remove(hwnd: HWND) {
        unsafe {
            let mut data: NOTIFYICONDATAW = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = hwnd;
            data.uID = TRAY_ID;
            Shell_NotifyIconW(NIM_DELETE, &data);
            DestroyWindow(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_accounts() -> Vec<TrayAccount> {
        vec![
            TrayAccount {
                slug: "default".into(),
                name: "Akun utama".into(),
                active: false,
                logged_in: true,
            },
            TrayAccount {
                slug: "akun-kedua".into(),
                name: "Akun Kedua".into(),
                active: true,
                logged_in: false,
            },
        ]
    }

    #[test]
    fn account_submenu_items() {
        let items = account_menu_items(&sample_accounts());
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].0, ID_ACCOUNT_BASE);
        assert_eq!(items[0].1, "Akun utama (Sudah login)");
        assert!(!items[0].2);
        assert_eq!(items[1].1, "Akun Kedua (Belum login)");
        assert!(items[1].2, "akun aktif tercentang");
        assert_eq!(
            account_slug_for_id(&sample_accounts(), ID_ACCOUNT_BASE + 1).as_deref(),
            Some("akun-kedua")
        );
        assert_eq!(account_slug_for_id(&sample_accounts(), 1001), None);
        assert_eq!(
            account_slug_for_id(&sample_accounts(), ID_ACCOUNT_BASE + 99),
            None
        );
    }
}
