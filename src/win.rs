//! Utilitas khusus Windows: job object (core mati bareng host),
//! FileVersionInfo, buka browser default, dan message box error.
//! Di non-Windows semua fungsi jadi stub supaya `cargo check` di Linux jalan.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Child, Command};

/// CREATE_NO_WINDOW: proses anak console (curl/PowerShell/reg/core)
/// tidak membuka jendela cmd hitam yang bikin orang mengira virus.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Command yang di Windows selalu memakai CREATE_NO_WINDOW.
/// Semua spawn proses anak host wajib lewat sini, kecuali membuka
/// browser/folder/log yang memang harus terlihat (ShellExecuteW).
pub fn hidden_command<S: AsRef<OsStr>>(program: S) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Pegangan job object Windows. Selama handle ini hidup, proses core yang
/// dimasukkan ke job akan dimatikan kernel saat handle ditutup — termasuk
/// kalau host crash/kill, jadi tidak ada orphan language_server.
#[cfg(windows)]
pub struct JobGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

// Handle job dimiliki eksklusif oleh guard ini dan hanya ditutup sekali
// di Drop; aksesnya selalu lewat Mutex<RunningCore>, jadi aman dikirim
// antar-thread (monitor core).
#[cfg(windows)]
unsafe impl Send for JobGuard {}
#[cfg(windows)]
unsafe impl Sync for JobGuard {}

#[cfg(not(windows))]
pub struct JobGuard;

#[cfg(windows)]
impl Drop for JobGuard {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Masukkan child ke job object KILL_ON_JOB_CLOSE. Gagal = None
/// (host tetap jalan, fallback-nya kill manual saat jendela ditutup).
#[cfg(windows)]
pub fn assign_to_job(child: &Child) -> Option<JobGuard> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            windows_sys::Win32::Foundation::CloseHandle(job);
            return None;
        }
        let child_handle = child.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
        if AssignProcessToJobObject(job, child_handle) == 0 {
            windows_sys::Win32::Foundation::CloseHandle(job);
            return None;
        }
        Some(JobGuard { handle: job })
    }
}

#[cfg(not(windows))]
pub fn assign_to_job(_child: &Child) -> Option<JobGuard> {
    None
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Baca FileVersion dari metadata exe (mis. Antigravity.exe) -> "2.42.1.0".
/// None bila exe tidak punya version resource / gagal dibaca.
#[cfg(windows)]
pub fn file_version(path: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };

    let path_w = wide(&path.to_string_lossy());
    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(path_w.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            path_w.as_ptr(),
            0,
            size,
            buffer.as_mut_ptr() as *mut core::ffi::c_void,
        ) == 0
        {
            return None;
        }
        let sub_block = wide("\\");
        let mut value_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut value_len: u32 = 0;
        if VerQueryValueW(
            buffer.as_ptr() as *const core::ffi::c_void,
            sub_block.as_ptr(),
            &mut value_ptr,
            &mut value_len,
        ) == 0
            || value_ptr.is_null()
            || (value_len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = &*(value_ptr as *const VS_FIXEDFILEINFO);
        if info.dwSignature != 0xFEEF_04BD {
            return None;
        }
        let ms = info.dwFileVersionMS;
        let ls = info.dwFileVersionLS;
        Some(format!(
            "{}.{}.{}.{}",
            ms >> 16,
            ms & 0xFFFF,
            ls >> 16,
            ls & 0xFFFF
        ))
    }
}

#[cfg(not(windows))]
pub fn file_version(_path: &Path) -> Option<String> {
    None
}

/// Buka URL di browser default. Pemanggil wajib memvalidasi skema dulu.
#[cfg(windows)]
pub fn open_external(url: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb = wide("open");
    let target = wide(url);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW mengembalikan HINSTANCE > 32 bila sukses.
    (result as isize) > 32
}

#[cfg(not(windows))]
pub fn open_external(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    std::process::Command::new(program).arg(url).spawn().is_ok()
}

/// Dialog error native — penting karena binary GUI tidak punya konsol.
#[cfg(windows)]
pub fn message_box(title: &str, message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
    message_box_icon(title, message, MB_ICONERROR);
}

/// Dialog info native (ikon i, bukan error).
#[cfg(windows)]
pub fn message_box_info(title: &str, message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
    message_box_icon(title, message, MB_ICONINFORMATION);
}

#[cfg(windows)]
fn message_box_icon(
    title: &str,
    message: &str,
    icon: windows_sys::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK};
    let title_w = wide(title);
    let message_w = wide(message);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message_w.as_ptr(),
            title_w.as_ptr(),
            MB_OK | icon,
        );
    }
}

#[cfg(not(windows))]
pub fn message_box(title: &str, message: &str) {
    eprintln!("[{title}] {message}");
}

#[cfg(not(windows))]
pub fn message_box_info(title: &str, message: &str) {
    println!("[{title}] {message}");
}

/// Dialog konfirmasi Ya/Tidak. true = user memilih Ya.
#[cfg(windows)]
pub fn confirm_box(title: &str, message: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONWARNING, MB_YESNO,
    };
    let title_w = wide(title);
    let message_w = wide(message);
    let result = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message_w.as_ptr(),
            title_w.as_ptr(),
            MB_YESNO | MB_ICONWARNING,
        )
    };
    result == IDYES
}

#[cfg(not(windows))]
pub fn confirm_box(_title: &str, _message: &str) -> bool {
    true
}

/// Dialog input teks Windows (jalur cadangan callback localhost
/// dari tray). None = user batal/kosong. Nilai input TIDAK pernah
/// di-log pemanggil; URL callback membawa state/code.
#[cfg(windows)]
pub fn input_box(title: &str, prompt: &str) -> Option<String> {
    let title = title.replace('\'', "''");
    let prompt = prompt.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; \
         [Microsoft.VisualBasic.Interaction]::InputBox('{prompt}', '{title}', '')"
    );
    let output = hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\r', '\n'])
        .trim()
        .to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

#[cfg(not(windows))]
pub fn input_box(_title: &str, _prompt: &str) -> Option<String> {
    None
}

/// Tempel ke konsol parent (terminal yang menjalankan exe) supaya
/// output CLI seperti --list-profiles/--help terlihat meski binary GUI.
/// Gagal (dijalankan dari Explorer) = diam saja.
#[cfg(windows)]
pub fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
pub fn attach_parent_console() {}

/// Broadcast WM_SETTINGCHANGE ("Environment") supaya terminal/Explorer
/// baru membaca PATH user yang baru ditulis --install-cli.
#[cfg(windows)]
pub fn broadcast_setting_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    let area = wide("Environment");
    let mut result: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            area.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            5000,
            &mut result,
        );
    }
}

#[cfg(not(windows))]
pub fn broadcast_setting_change() {}

/// Titlebar terpadu (v0.2.6): subclass WndProc jendela frameless.
/// - WM_NCCALCSIZE -> client area memenuhi seluruh jendela (tidak ada
///   title bar Windows dobel di atas menu bar UI core).
/// - WM_GETMINMAXINFO -> maximize dibatasi work area monitor, jadi
///   tidak menutupi taskbar.
/// - WM_NCHITTEST -> tepi jendela tetap resize/caption untuk bagian
///   yang benar-benar kena parent (sebagian besar mouse diterima
///   WebView2; resize/drag utama lewat ipc shim).
///   Style WS_THICKFRAME|WS_CAPTION dipertahankan supaya Aero Snap
///   dan shadow DWM tetap bekerja.
#[cfg(windows)]
static FRAMELESS_OLD_PROC: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
pub fn install_frameless(hwnd: isize) {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWLP_WNDPROC, GWL_STYLE,
        SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CAPTION, WS_THICKFRAME,
    };
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            style | (WS_CAPTION | WS_THICKFRAME) as isize,
        );
        let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, frameless_proc as *const () as isize);
        FRAMELESS_OLD_PROC.store(old, Ordering::SeqCst);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

#[cfg(not(windows))]
pub fn install_frameless(_hwnd: isize) {}

#[cfg(windows)]
unsafe extern "system" fn frameless_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, GetWindowRect, IsZoomed, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION,
        HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, MINMAXINFO, WM_GETMINMAXINFO,
        WM_NCCALCSIZE, WM_NCHITTEST,
    };
    match msg {
        WM_NCCALCSIZE if wparam != 0 => 0,
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam as *mut MINMAXINFO);
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if !monitor.is_null() {
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(monitor, &mut mi) != 0 {
                    let work = mi.rcWork;
                    let full = mi.rcMonitor;
                    info.ptMaxPosition.x = work.left - full.left;
                    info.ptMaxPosition.y = work.top - full.top;
                    info.ptMaxSize.x = work.right - work.left;
                    info.ptMaxSize.y = work.bottom - work.top;
                    info.ptMaxTrackSize = info.ptMaxSize;
                }
            }
            0
        }
        WM_NCHITTEST => {
            if IsZoomed(hwnd) != 0 {
                return HTCLIENT as isize;
            }
            let mut rect: windows_sys::Win32::Foundation::RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return HTCLIENT as isize;
            }
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let border = 8;
            let left = x < rect.left + border;
            let right = x >= rect.right - border;
            let top = y < rect.top + border;
            let bottom = y >= rect.bottom - border;
            let hit = match (top, bottom, left, right) {
                (true, _, true, _) => HTTOPLEFT,
                (true, _, _, true) => HTTOPRIGHT,
                (_, true, true, _) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTTOP,
                (_, true, _, _) => HTBOTTOM,
                (_, _, true, _) => HTLEFT,
                (_, _, _, true) => HTRIGHT,
                _ if y < rect.top + 36 => HTCAPTION,
                _ => HTCLIENT,
            };
            hit as isize
        }
        _ => {
            let old = FRAMELESS_OLD_PROC.load(Ordering::SeqCst);
            if old != 0 {
                let proc: unsafe extern "system" fn(
                    windows_sys::Win32::Foundation::HWND,
                    u32,
                    windows_sys::Win32::Foundation::WPARAM,
                    windows_sys::Win32::Foundation::LPARAM,
                )
                    -> windows_sys::Win32::Foundation::LRESULT = std::mem::transmute(old);
                CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
            } else {
                windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW(
                    hwnd, msg, wparam, lparam,
                )
            }
        }
    }
}

/// Single-instance (v0.3.1): mutex Windows bernama. Instance kedua
/// tidak boleh spawn core kedua (conversation yang sama terbuka di
/// dua app -> banner konflik dari core); dia memfokuskan jendela
/// instance pertama lalu keluar.
#[cfg(windows)]
pub struct InstanceGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(not(windows))]
pub struct InstanceGuard;

/// Some(guard) = instance pertama; None = sudah ada instance lain.
#[cfg(windows)]
pub fn acquire_single_instance() -> Option<InstanceGuard> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name = wide("Local\\AgyHost.SingleInstance");
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            // Gagal membuat mutex bukan alasan memblokir user.
            return Some(InstanceGuard {
                handle: std::ptr::null_mut(),
            });
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            windows_sys::Win32::Foundation::CloseHandle(handle);
            return None;
        }
        Some(InstanceGuard { handle })
    }
}

#[cfg(not(windows))]
pub fn acquire_single_instance() -> Option<InstanceGuard> {
    Some(InstanceGuard)
}

/// Fokuskan jendela AgyHost instance pertama (termasuk yang sembunyi
/// ke tray): cari jendela milik proses AgyHost.exe lain, restore +
/// foreground. Best-effort; false bila tidak ketemu.
#[cfg(windows)]
pub fn focus_existing_instance() -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    type WinBool = i32;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow, ShowWindow,
        SW_RESTORE, SW_SHOW,
    };

    struct Search {
        own_pid: u32,
        found: HWND,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> WinBool {
        let search = &mut *(lparam as *mut Search);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == search.own_pid {
            return 1;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return 1;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        windows_sys::Win32::Foundation::CloseHandle(process);
        if ok == 0 {
            return 1;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
        if path.ends_with("\\agyhost.exe") || path.ends_with("/agyhost.exe") {
            // Jendela utama (bukan tooltip tray dsb): yang pernah
            // terlihat atau jendela pertama yang cocok.
            search.found = hwnd;
            if IsWindowVisible(hwnd) != 0 {
                return 0;
            }
        }
        1
    }

    let mut search = Search {
        own_pid: std::process::id(),
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut search as *mut Search as LPARAM);
        if search.found.is_null() {
            return false;
        }
        ShowWindow(search.found, SW_SHOW);
        ShowWindow(search.found, SW_RESTORE);
        SetForegroundWindow(search.found) != 0
    }
}

#[cfg(not(windows))]
pub fn focus_existing_instance() -> bool {
    false
}

/// Satu proses dari snapshot ToolHelp: pid, pid induk, nama exe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_name: String,
    /// Private working set byte (0 = tidak terbaca): halaman
    /// resident yang tidak dishare proses lain. Inilah angka
    /// kolom Memory Task Manager, adil dijumlah antar-proses.
    pub private_ws_bytes: u64,
    /// Private bytes (commit) byte; 0 = tidak terbaca.
    pub private_bytes: u64,
}

/// Private working set + private bytes satu proses via
/// QueryWorkingSetEx (halaman resident dengan ShareCount 0 /
/// tidak shared) dan PROCESS_MEMORY_COUNTERS_EX. (0,0) bila gagal.
#[cfg(windows)]
fn private_memory(pid: u32) -> (u64, u64) {
    use windows_sys::Win32::System::Memory::{
        VirtualQueryEx, MEMORY_BASIC_INFORMATION, MEM_COMMIT,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, QueryWorkingSetEx, PROCESS_MEMORY_COUNTERS_EX,
        PSAPI_WORKING_SET_EX_INFORMATION,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
        if process.is_null() {
            return (0, 0);
        }
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(process, &mut counters as *mut _ as *mut _, counters.cb);
        let private_bytes = if ok == 0 {
            0
        } else {
            counters.PrivateUsage as u64
        };
        // Enumerasi region commit, query working set per halaman.
        const PAGE: usize = 4096;
        let mut private_ws: u64 = 0;
        let mut addr: usize = 0;
        loop {
            let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            let got = VirtualQueryEx(
                process,
                addr as *const _,
                &mut mbi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            );
            if got == 0 {
                break;
            }
            let base = mbi.BaseAddress as usize;
            let size = mbi.RegionSize;
            if mbi.State == MEM_COMMIT && size > 0 {
                let pages = size / PAGE;
                let mut done = 0usize;
                while done < pages {
                    let batch = (pages - done).min(1024);
                    let mut infos: Vec<PSAPI_WORKING_SET_EX_INFORMATION> =
                        vec![std::mem::zeroed(); batch];
                    for (i, info) in infos.iter_mut().enumerate() {
                        info.VirtualAddress = (base + (done + i) * PAGE) as *mut _;
                    }
                    let bytes =
                        (batch * std::mem::size_of::<PSAPI_WORKING_SET_EX_INFORMATION>()) as u32;
                    if QueryWorkingSetEx(process, infos.as_mut_ptr() as *mut _, bytes) != 0 {
                        for info in &infos {
                            let flags = info.VirtualAttributes.Flags;
                            // Bit0 Valid, bit15 Shared (ShareCount di bit 1..3).
                            if flags & 1 != 0 && flags & (1 << 15) == 0 {
                                private_ws += PAGE as u64;
                            }
                        }
                    }
                    done += batch;
                }
            }
            match base.checked_add(size) {
                Some(next) if next > addr => addr = next,
                _ => break,
            }
        }
        windows_sys::Win32::Foundation::CloseHandle(process);
        (private_ws, private_bytes)
    }
}

/// Daftar proses berjalan (nama exe saja, tanpa path/argumen).
#[cfg(windows)]
pub fn list_processes() -> Vec<ProcInfo> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot.is_null() || snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let name_len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                out.push(ProcInfo {
                    pid: entry.th32ProcessID,
                    parent_pid: entry.th32ParentProcessID,
                    exe_name: String::from_utf16_lossy(&entry.szExeFile[..name_len]),
                    private_ws_bytes: 0,
                    private_bytes: 0,
                });
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        windows_sys::Win32::Foundation::CloseHandle(snapshot);
    }
    out
}

#[cfg(not(windows))]
pub fn list_processes() -> Vec<ProcInfo> {
    Vec::new()
}

/// Isi private memory hanya untuk pohon proses host (dialog RAM),
/// bukan semua proses sistem — QueryWorkingSetEx per halaman mahal.
#[cfg(windows)]
pub fn fill_private_memory(processes: &mut [ProcInfo], own_pid: u32) {
    let tree = descendant_set(processes, own_pid);
    for p in processes.iter_mut().filter(|p| tree.contains(&p.pid)) {
        let (ws, pb) = private_memory(p.pid);
        p.private_ws_bytes = ws;
        p.private_bytes = pb;
    }
}

#[cfg(not(windows))]
pub fn fill_private_memory(_processes: &mut [ProcInfo], _own_pid: u32) {}

fn descendant_set(processes: &[ProcInfo], root: u32) -> std::collections::HashSet<u32> {
    let mut tree: std::collections::HashSet<u32> = std::collections::HashSet::from([root]);
    loop {
        let before = tree.len();
        for p in processes {
            if tree.contains(&p.parent_pid) {
                tree.insert(p.pid);
            }
        }
        if tree.len() == before {
            break;
        }
    }
    tree
}

/// Proses Antigravity/core ASING: language_server/Antigravity yang
/// bukan milik host ini (bukan pid kita, bukan core kita, bukan anak
/// core kita). Inilah yang bikin banner "This conversation is also
/// open in another app" bila datanya sama dengan profil aktif.
/// Logika murni supaya bisa di-unit-test tanpa Windows.
pub fn foreign_antigravity_processes(
    processes: &[ProcInfo],
    own_pid: u32,
    own_core_pid: Option<u32>,
) -> Vec<ProcInfo> {
    processes
        .iter()
        .filter(|p| {
            let name = p.exe_name.to_lowercase();
            let is_core = name.starts_with("language_server") && name.ends_with(".exe");
            let is_app = name == "antigravity.exe";
            if !is_core && !is_app {
                return false;
            }
            if p.pid == own_pid || Some(p.pid) == own_core_pid {
                return false;
            }
            // Anak core kita (sidecar) dan anak host bukan asing.
            if p.parent_pid == own_pid || Some(p.parent_pid) == own_core_pid {
                return false;
            }
            true
        })
        .cloned()
        .collect()
}

fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0).replace('.', ",")
}

/// Ringkasan RAM host + core + WebView2 untuk menu tray/devlog.
/// Klasifikasi dari pohon proses: host = pid kita, core = pid core
/// kita + keturunannya (sidecar), WebView2 = msedgewebview2.exe
/// keturunan host, sisanya keturunan host = lain-lain. Proses di
/// luar pohon host tidak dihitung (app resmi bukan beban kita).
/// Logika murni, bisa di-unit-test tanpa Windows.
pub fn ram_summary(processes: &[ProcInfo], own_pid: u32, core_pid: Option<u32>) -> String {
    use std::collections::HashSet;
    // Keturunan host (termasuk host sendiri).
    let tree = descendant_set(processes, own_pid);
    let core_tree = core_pid
        .map(|core| descendant_set(processes, core))
        .unwrap_or_default();
    let _ = HashSet::<u32>::new();
    let (mut host, mut core, mut webview, mut other) = (0u64, 0u64, 0u64, 0u64);
    let (mut webview_n, mut core_n) = (0usize, 0usize);
    for p in processes.iter().filter(|p| tree.contains(&p.pid)) {
        if p.pid == own_pid {
            host += p.private_ws_bytes;
        } else if core_tree.contains(&p.pid) {
            core += p.private_ws_bytes;
            core_n += 1;
        } else if p.exe_name.to_lowercase() == "msedgewebview2.exe" {
            webview += p.private_ws_bytes;
            webview_n += 1;
        } else {
            other += p.private_ws_bytes;
        }
    }
    let total = host + core + webview + other;
    let private_total: u64 = processes
        .iter()
        .filter(|p| tree.contains(&p.pid))
        .map(|p| p.private_bytes)
        .sum();
    let mut biggest: Vec<&ProcInfo> = processes
        .iter()
        .filter(|p| tree.contains(&p.pid) && p.private_ws_bytes > 0)
        .collect();
    biggest.sort_by_key(|p| std::cmp::Reverse(p.private_ws_bytes));
    biggest.truncate(5);
    let mut out = format!(
        "Host Rust (AgyHost.exe): {}\n\
         Core language_server + sidecar ({core_n} proses): {}\n\
         WebView2 ({webview_n} proses): {}",
        format_mb(host),
        format_mb(core),
        format_mb(webview)
    );
    if other > 0 {
        out.push_str(&format!("\nProses anak lain: {}", format_mb(other)));
    }
    out.push_str(&format!(
        "\nTotal private working set: {}\n\
         Total private bytes (commit): {}",
        format_mb(total),
        format_mb(private_total)
    ));
    if !biggest.is_empty() {
        out.push_str("\n\nProses terbesar (private working set):");
        for p in biggest {
            out.push_str(&format!(
                "\n- {} (pid {}): {}",
                p.exe_name,
                p.pid,
                format_mb(p.private_ws_bytes)
            ));
        }
    }
    out.push_str(
        "\n\nPrivate working set = kolom Memory Task Manager; halaman \
         shared tidak dihitung dobel, jadi total ini adil dibanding \
         total grup Antigravity resmi di kondisi yang sama. Working set \
         mentah bisa jauh lebih besar dan menyesatkan.",
    );
    out
}

/// Picker folder Windows asli (IFileOpenDialog FOS_PICKFOLDERS).
/// Folder kosong tetap valid sebagai project; host hanya mengembalikan
/// path, tidak membaca isi folder. multiple = multiSelections resmi.
#[cfg(windows)]
pub fn open_folder_dialog(multiple: bool) -> Vec<std::path::PathBuf> {
    use std::ffi::c_void;
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::UI::Shell::FileOpenDialog as CLSID_FILE_OPEN_DIALOG;

    // IID IFileOpenDialog / IShellItemArray / IShellItem.
    const IID_FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    const IID_SHELL_ITEM_ARRAY: GUID = GUID::from_u128(0xb63ea76d_1f85_456f_a19c_48159efa858b);
    const IID_SHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
    let _ = (IID_SHELL_ITEM_ARRAY, IID_SHELL_ITEM);
    const FOS_PICKFOLDERS: u32 = 0x0000_0020;
    const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
    const FOS_ALLOWMULTISELECT: u32 = 0x0000_0200;
    const FOS_PATHMUSTEXIST: u32 = 0x0000_0800;
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;

    type Vtbl = *const *const c_void;
    unsafe fn vcall<T>(obj: *mut c_void, index: usize) -> T {
        let vtbl = *(obj as *const Vtbl);
        std::mem::transmute_copy(&*vtbl.add(index))
    }
    unsafe fn release(obj: *mut c_void) {
        if !obj.is_null() {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 = vcall(obj, 2);
            f(obj);
        }
    }

    unsafe {
        let init_hr = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut dialog: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_FILE_OPEN_DIALOG,
            &mut dialog,
        );
        if hr < 0 || dialog.is_null() {
            if init_hr >= 0 {
                CoUninitialize();
            }
            return Vec::new();
        }
        // IFileDialog::SetOptions vtable 9, SetTitle 17;
        // IModalWindow::Show 3; IFileOpenDialog::GetResults 27.
        let set_options: unsafe extern "system" fn(*mut c_void, u32) -> i32 = vcall(dialog, 9);
        let mut options = FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        if multiple {
            options |= FOS_ALLOWMULTISELECT;
        }
        set_options(dialog, options);
        let title = wide(if multiple {
            "Open workspaces"
        } else {
            "Open workspace"
        });
        let set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> i32 =
            vcall(dialog, 17);
        set_title(dialog, title.as_ptr());
        let show: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 = vcall(dialog, 3);
        let mut paths = Vec::new();
        if show(dialog, std::ptr::null_mut()) >= 0 {
            let get_results: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                vcall(dialog, 27);
            let mut results: *mut c_void = std::ptr::null_mut();
            if get_results(dialog, &mut results) >= 0 && !results.is_null() {
                // IShellItemArray::GetCount 7, GetItemAt 8.
                let get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
                    vcall(results, 7);
                let mut count = 0u32;
                if get_count(results, &mut count) >= 0 {
                    let get_item: unsafe extern "system" fn(
                        *mut c_void,
                        u32,
                        *mut *mut c_void,
                    ) -> i32 = vcall(results, 8);
                    for i in 0..count {
                        let mut item: *mut c_void = std::ptr::null_mut();
                        if get_item(results, i, &mut item) >= 0 && !item.is_null() {
                            // IShellItem::GetDisplayName vtable 5.
                            let get_name: unsafe extern "system" fn(
                                *mut c_void,
                                u32,
                                *mut *mut u16,
                            )
                                -> i32 = vcall(item, 5);
                            let mut name: *mut u16 = std::ptr::null_mut();
                            if get_name(item, SIGDN_FILESYSPATH, &mut name) >= 0 && !name.is_null()
                            {
                                let mut len = 0usize;
                                while *name.add(len) != 0 {
                                    len += 1;
                                }
                                let path =
                                    String::from_utf16_lossy(std::slice::from_raw_parts(name, len));
                                if !path.is_empty() {
                                    paths.push(std::path::PathBuf::from(path));
                                }
                                CoTaskMemFree(name as *const c_void);
                            }
                            release(item);
                        }
                    }
                }
                release(results);
            }
        }
        release(dialog);
        if init_hr >= 0 {
            CoUninitialize();
        }
        paths
    }
}

#[cfg(not(windows))]
pub fn open_folder_dialog(_multiple: bool) -> Vec<std::path::PathBuf> {
    Vec::new()
}

/// Dialog simpan file Windows. None = user batal.
#[cfg(windows)]
pub fn save_file_dialog(default_name: &str, filter_label: &str) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_HIDEREADONLY, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut buffer = vec![0u16; 32768];
    let name_w = wide(default_name);
    let copy_len = name_w.len().min(buffer.len() - 1);
    buffer[..copy_len].copy_from_slice(&name_w[..copy_len]);
    let filter: Vec<u16> = format!("{filter_label}\0*.json\0Semua file\0*.*\0\0")
        .encode_utf16()
        .collect();
    let def_ext = wide("json");
    let title = wide("Export token Rustivity — file berisi kredensial");
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buffer.as_mut_ptr();
    ofn.nMaxFile = buffer.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &buffer[..len],
    )))
}

#[cfg(not(windows))]
pub fn save_file_dialog(_default_name: &str, _filter_label: &str) -> Option<std::path::PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_no_window_flag_value() {
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
        let _ = hidden_command("curl.exe");
    }

    fn proc(pid: u32, parent_pid: u32, exe_name: &str) -> ProcInfo {
        proc_mb(pid, parent_pid, exe_name, 0)
    }

    fn proc_mb(pid: u32, parent_pid: u32, exe_name: &str, mb: u64) -> ProcInfo {
        ProcInfo {
            pid,
            parent_pid,
            exe_name: exe_name.to_string(),
            private_ws_bytes: mb * 1_048_576,
            private_bytes: mb * 1_048_576,
        }
    }

    #[test]
    fn ram_summary_classifies_tree_only() {
        let processes = vec![
            proc_mb(100, 1, "AgyHost.exe", 4),
            proc_mb(200, 100, "language_server.exe", 192),
            proc_mb(201, 200, "sidecar.exe", 5),
            proc_mb(300, 100, "msedgewebview2.exe", 227),
            proc_mb(301, 300, "msedgewebview2.exe", 88),
            proc_mb(400, 1, "Antigravity.exe", 746), // di luar pohon: abaikan
            proc_mb(401, 400, "language_server.exe", 192),
        ];
        let summary = ram_summary(&processes, 100, Some(200));
        assert!(
            summary.contains("Host Rust (AgyHost.exe): 4,0 MB"),
            "{summary}"
        );
        assert!(summary.contains("197,0 MB"), "{summary}");
        assert!(
            summary.contains("WebView2 (2 proses): 315,0 MB"),
            "{summary}"
        );
        assert!(
            summary.contains("Total private working set: 516,0 MB"),
            "{summary}"
        );
        assert!(!summary.contains("746"), "{summary}");
        // Tanpa pid core diketahui: proses core jatuh ke anak lain,
        // total pohon host tetap sama.
        let summary = ram_summary(&processes, 100, None);
        assert!(summary.contains("Proses anak lain: 197,0 MB"), "{summary}");
        assert!(
            summary.contains("Total private working set: 516,0 MB"),
            "{summary}"
        );
    }

    #[test]
    fn foreign_detection_excludes_own_core_and_children() {
        let processes = vec![
            proc(100, 1, "AgyHost.exe"),
            proc(200, 100, "language_server.exe"), // core kita
            proc(201, 200, "language_server.exe"), // anak core kita
            proc(300, 1, "Antigravity.exe"),       // app resmi
            proc(301, 300, "language_server_windows_x64.exe"), // core resmi
            proc(400, 1, "chrome.exe"),
            proc(500, 1, "language_server.exe"), // core lain (CLI/IDE)
        ];
        let foreign = foreign_antigravity_processes(&processes, 100, Some(200));
        let pids: Vec<u32> = foreign.iter().map(|p| p.pid).collect();
        assert_eq!(pids, vec![300, 301, 500]);
    }

    #[test]
    fn foreign_detection_before_own_core_spawn() {
        let processes = vec![proc(100, 1, "AgyHost.exe"), proc(300, 1, "antigravity.EXE")];
        let foreign = foreign_antigravity_processes(&processes, 100, None);
        assert_eq!(foreign.len(), 1);
        assert_eq!(foreign[0].pid, 300);
        assert!(foreign_antigravity_processes(&[], 100, None).is_empty());
    }
}
