//! System tray Windows (v0.2.1) via Win32 langsung
//! (`Shell_NotifyIconW` + menu popup), tanpa crate tray baru.
//!
//! Ikon tray = ikon exe sendiri. Klik kiri/double-click = tampilkan
//! jendela. Klik kanan = menu Bahasa Indonesia: Buka Antigravity,
//! Ganti akun, Buka folder data profil, Cek update, Pasang perintah
//! `antigravity`, Buka log host, DevTools, centang "Tutup ke tray", Keluar.
//!
//! Semua aksi diteruskan ke event loop utama lewat callback; modul
//! ini tidak menyentuh core/profil sendiri. Ikon dihapus saat Tray
//! di-drop (jalur Keluar dan update-restart sama-sama melewatinya),
//! jadi tidak ada ikon hantu setelah proses keluar.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    SwitchAccount,
    OpenProfileData,
    CheckUpdate,
    InstallCli,
    OpenHostLog,
    OpenDevTools,
    ToggleCloseToTray,
    ToggleIntegratedTitlebar,
    Quit,
}

type Callback = Box<dyn Fn(TrayAction) + Send + Sync>;

static CALLBACK: OnceLock<Mutex<Option<Callback>>> = OnceLock::new();
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static INTEGRATED_TITLEBAR: AtomicBool = AtomicBool::new(true);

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
) -> Option<Tray> {
    set_close_to_tray(close_to_tray);
    set_integrated_titlebar(integrated_titlebar);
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
    use super::{close_to_tray, emit, integrated_titlebar, Tray, TrayAction};
    use crate::host_log;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        GetCursorPos, LoadIconW, LoadImageW, PostMessageW, RegisterClassW, SetForegroundWindow,
        TrackPopupMenu, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, MF_CHECKED,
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
        let tip = "Antigravity (AgyHost)";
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
        let items: [(usize, &str, bool); 10] = [
            (ID_SHOW, "Buka Antigravity", false),
            (ID_SWITCH, "Ganti akun", false),
            (ID_PROFILE_DATA, "Buka folder data profil", false),
            (ID_CHECK_UPDATE, "Cek update", false),
            (ID_INSTALL_CLI, "Pasang perintah antigravity", false),
            (ID_HOST_LOG, "Buka log host", false),
            (ID_DEVTOOLS, "DevTools", false),
            (ID_TOGGLE_CLOSE, "Tutup ke tray", close_to_tray()),
            (
                ID_TOGGLE_TITLEBAR,
                "Title bar terpadu",
                integrated_titlebar(),
            ),
            (ID_QUIT, "Keluar", false),
        ];
        for (index, (id, label, checked)) in items.iter().enumerate() {
            if index == 7 {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
            let flags = if *checked {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let label_w = wide(label);
            AppendMenuW(menu, flags, *id, label_w.as_ptr());
        }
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
                    ID_QUIT => Some(TrayAction::Quit),
                    _ => None,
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
