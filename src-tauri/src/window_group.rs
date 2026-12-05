//! Window-group capture, persistence, and restore (launch + reposition).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use windows::core::{Interface, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, BOOL, FALSE, HANDLE, HLOCAL, HWND, LPARAM, RECT, TRUE,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Shell::{CommandLineToArgvW, IShellWindows, IWebBrowserApp, ShellWindows};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, MessageBoxW,
    SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOP, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION,
    MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_RESTORE,
    WS_EX_TOOLWINDOW,
};

use crate::config::{self, WindowGroupConfig, WindowGroupWindow};
use crate::tiling;
use crate::AppState;

/// Windows with height <= 300px are excluded from window-group capture.
pub const MIN_WINDOW_GROUP_HEIGHT: i32 = 300;

/// Shell / desktop background window classes that must never be captured.
pub(crate) const EXCLUDED_WINDOW_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Shell_InputSwitchTopLevelWindow",
    "Windows.UI.Core.CoreWindow",
];

// ─── Raw Win32 / NT FFI for reading remote process PEB ──────────────────────

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(
        process_handle: HANDLE,
        process_information_class: u32,
        process_information: *mut std::ffi::c_void,
        process_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn ReadProcessMemory(
        process_handle: HANDLE,
        base_address: *const std::ffi::c_void,
        buffer: *mut std::ffi::c_void,
        size: usize,
        number_of_bytes_read: *mut usize,
    ) -> BOOL;
}

const PROCESS_BASIC_INFORMATION_CLASS: u32 = 0;
const PROCESS_WOW64_INFORMATION_CLASS: u32 = 26;

#[repr(C)]
#[derive(Default)]
struct ProcessBasicInformation {
    exit_status: i32,
    _pad0: u32,
    peb_base_address: usize,
    affinity_mask: usize,
    base_priority: i32,
    _pad1: u32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UnicodeString64 {
    length: u16,
    maximum_length: u16,
    _pad: u32,
    buffer: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UnicodeString32 {
    length: u16,
    maximum_length: u16,
    buffer: u32,
}

unsafe fn read_remote_bytes(handle: HANDLE, addr: usize, dst: &mut [u8]) -> bool {
    if addr == 0 || dst.is_empty() {
        return false;
    }
    let mut read: usize = 0;
    ReadProcessMemory(
        handle,
        addr as *const std::ffi::c_void,
        dst.as_mut_ptr() as *mut std::ffi::c_void,
        dst.len(),
        &mut read,
    )
    .as_bool()
        && read == dst.len()
}

unsafe fn read_remote_value<T: Copy + Default>(handle: HANDLE, addr: usize) -> Option<T> {
    let mut val = T::default();
    let dst =
        std::slice::from_raw_parts_mut(&mut val as *mut T as *mut u8, std::mem::size_of::<T>());
    if read_remote_bytes(handle, addr, dst) {
        Some(val)
    } else {
        None
    }
}

unsafe fn read_remote_utf16(handle: HANDLE, addr: usize, byte_len: u16) -> Option<String> {
    let len = byte_len as usize;
    if addr == 0 || len == 0 || !len.is_multiple_of(2) || len > 65534 {
        return None;
    }
    let mut buf = vec![0u8; len];
    if !read_remote_bytes(handle, addr, &mut buf) {
        return None;
    }
    let u16s: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    Some(String::from_utf16_lossy(&u16s[..end]))
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProcessParams {
    pub command_line: Option<String>,
    pub work_dir: Option<String>,
}

/// Normalize a Windows directory path returned from PEB (which typically ends with `\`).
pub(crate) fn normalize_work_dir(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Keep drive roots like "C:\" intact; strip trailing backslash on subdirectories.
    let bytes = trimmed.as_bytes();
    let is_drive_root =
        bytes.len() == 3 && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/');
    if is_drive_root {
        Some(trimmed.to_string())
    } else {
        let stripped = trimmed.trim_end_matches(['\\', '/']);
        if stripped.is_empty() {
            Some(trimmed.to_string())
        } else {
            Some(stripped.to_string())
        }
    }
}

/// Read `CommandLine` and `CurrentDirectory` from a target process's PEB.
/// Supports both 64-bit native processes and 32-bit WOW64 processes.
pub fn read_process_params(pid: u32) -> ProcessParams {
    if pid == 0 {
        return ProcessParams::default();
    }

    unsafe {
        let handle = match OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid) {
            Ok(h) => h,
            Err(_) => return ProcessParams::default(),
        };

        let result = read_process_params_from_handle(handle);
        let _ = CloseHandle(handle);
        result
    }
}

unsafe fn read_process_params_from_handle(handle: HANDLE) -> ProcessParams {
    // Check if target is a 32-bit WOW64 process first
    let mut peb32_addr: usize = 0;
    let status32 = NtQueryInformationProcess(
        handle,
        PROCESS_WOW64_INFORMATION_CLASS,
        &mut peb32_addr as *mut usize as *mut std::ffi::c_void,
        std::mem::size_of::<usize>() as u32,
        std::ptr::null_mut(),
    );

    if status32 >= 0 && peb32_addr != 0 {
        // 32-bit PEB offsets:
        //   PEB32 + 0x10 -> ProcessParameters (u32)
        //   ProcessParameters32 + 0x24 -> CurrentDirectory.DosPath (UnicodeString32)
        //   ProcessParameters32 + 0x40 -> CommandLine (UnicodeString32)
        if let Some(params_ptr) = read_remote_value::<u32>(handle, peb32_addr + 0x10) {
            let params_addr = params_ptr as usize;
            if params_addr != 0 {
                let cwd = read_remote_value::<UnicodeString32>(handle, params_addr + 0x24)
                    .and_then(|u| read_remote_utf16(handle, u.buffer as usize, u.length))
                    .and_then(|s| normalize_work_dir(&s));
                let cmd = read_remote_value::<UnicodeString32>(handle, params_addr + 0x40)
                    .and_then(|u| read_remote_utf16(handle, u.buffer as usize, u.length));
                if cwd.is_some() || cmd.is_some() {
                    return ProcessParams {
                        command_line: cmd,
                        work_dir: cwd,
                    };
                }
            }
        }
    }

    // 64-bit native PEB offsets:
    //   PEB64 + 0x20 -> ProcessParameters (u64)
    //   ProcessParameters64 + 0x38 -> CurrentDirectory.DosPath (UnicodeString64)
    //   ProcessParameters64 + 0x70 -> CommandLine (UnicodeString64)
    let mut pbi = ProcessBasicInformation::default();
    let status64 = NtQueryInformationProcess(
        handle,
        PROCESS_BASIC_INFORMATION_CLASS,
        &mut pbi as *mut ProcessBasicInformation as *mut std::ffi::c_void,
        std::mem::size_of::<ProcessBasicInformation>() as u32,
        std::ptr::null_mut(),
    );

    if status64 < 0 || pbi.peb_base_address == 0 {
        return ProcessParams::default();
    }

    let params_ptr = match read_remote_value::<u64>(handle, pbi.peb_base_address + 0x20) {
        Some(p) if p != 0 => p as usize,
        _ => return ProcessParams::default(),
    };

    let cwd = read_remote_value::<UnicodeString64>(handle, params_ptr + 0x38)
        .and_then(|u| read_remote_utf16(handle, u.buffer as usize, u.length))
        .and_then(|s| normalize_work_dir(&s));
    let cmd = read_remote_value::<UnicodeString64>(handle, params_ptr + 0x70)
        .and_then(|u| read_remote_utf16(handle, u.buffer as usize, u.length));

    ProcessParams {
        command_line: cmd,
        work_dir: cwd,
    }
}

/// Split a Windows command line string into launch arguments, stripping `argv[0]` (the executable).
pub fn parse_command_line_args(command_line: &str) -> Vec<String> {
    let trimmed = command_line.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let wide: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut argc: i32 = 0;
        let argv = CommandLineToArgvW(PCWSTR(wide.as_ptr()), &mut argc);
        if argv.is_null() {
            return Vec::new();
        }
        let mut args = Vec::new();
        if argc > 1 {
            let slice = std::slice::from_raw_parts(argv, argc as usize);
            for arg_ptr in slice.iter().skip(1) {
                if let Ok(s) = arg_ptr.to_string() {
                    args.push(s);
                }
            }
        }
        let _ = LocalFree(HLOCAL(argv as *mut std::ffi::c_void));
        args
    }
}

// ─── Explorer Folder Path Resolution via IShellWindows ──────────────────────

/// Decode a `file:///` URL (from `IWebBrowserApp::LocationURL`) into a local Windows path.
pub fn file_url_to_windows_path(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("file:///")
        .or_else(|| url.strip_prefix("FILE:///"))?;
    if rest.is_empty() {
        return None;
    }
    let decoded_bytes = percent_decode(rest)?;
    let decoded = String::from_utf8(decoded_bytes).ok()?;
    let win_path = decoded.replace('/', "\\");
    if win_path.is_empty() {
        None
    } else {
        Some(win_path)
    }
}

fn percent_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

/// Look up the folder path of a File Explorer (`CabinetWClass`) window via COM `IShellWindows`.
pub(crate) fn get_explorer_folder_path(target_hwnd: HWND) -> Option<String> {
    unsafe {
        let co_res = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = co_res.is_ok();

        let found = (|| -> Option<String> {
            let shell_windows: IShellWindows =
                CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
            let count = shell_windows.Count().ok()?;
            for i in 0..count {
                let idx = VARIANT::from(i);
                let disp = match shell_windows.Item(&idx) {
                    Ok(d) => d,
                    Err(_) => continue,
                };
                let wb: IWebBrowserApp = match disp.cast() {
                    Ok(w) => w,
                    Err(_) => continue,
                };
                let hwnd_val = match wb.HWND() {
                    Ok(h) => h.0,
                    Err(_) => continue,
                };
                if hwnd_val == target_hwnd.0 as isize {
                    if let Ok(url) = wb.LocationURL() {
                        let url_str = url.to_string();
                        if let Some(path) = file_url_to_windows_path(&url_str) {
                            return Some(path);
                        }
                    }
                }
            }
            None
        })();

        if should_uninit {
            CoUninitialize();
        }
        found
    }
}

// ─── Shortcut Validation ────────────────────────────────────────────────────

/// Validate and normalize a window-group shortcut key (`0-9`, `A-Z`, or empty).
pub fn normalize_shortcut(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let mut chars = trimmed.chars();
    let first = chars.next().unwrap();
    if chars.next().is_some() || !first.is_ascii_alphanumeric() {
        return Err("ショートカットキーは 0-9 または A-Z の1文字で指定してください".into());
    }
    Ok(first.to_ascii_uppercase().to_string())
}

// ─── Window Enumeration & Capture ───────────────────────────────────────────

fn get_process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            proc,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(proc);
        if res.is_ok() && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

fn resolve_real_pid(hwnd: HWND, pid: u32, process_name: &str) -> u32 {
    if !process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        return pid;
    }

    struct Ctx {
        frame_pid: u32,
        real_pid: Option<u32>,
    }

    unsafe extern "system" fn child_proc(child: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let mut child_pid = 0u32;
        GetWindowThreadProcessId(child, Some(&mut child_pid));
        if child_pid != 0 && child_pid != ctx.frame_pid {
            ctx.real_pid = Some(child_pid);
            return FALSE;
        }
        TRUE
    }

    let mut ctx = Ctx {
        frame_pid: pid,
        real_pid: None,
    };
    unsafe {
        let _ = EnumChildWindows(hwnd, Some(child_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.real_pid.unwrap_or(pid)
}

fn get_window_class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: BOOL = BOOL::default();
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
            &mut cloaked as *mut BOOL as *mut std::ffi::c_void,
            std::mem::size_of::<BOOL>() as u32,
        );
        cloaked.as_bool()
    }
}

fn exe_file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Pure eligibility predicate for window-group capture (easy to unit test).
pub fn is_capturable_window_spec(
    height: i32,
    is_minimized: bool,
    is_cloaked: bool,
    class_name: &str,
    title: &str,
    process_name: &str,
    process_path: &str,
    exclude_processes: &[String],
    exclude_titles: &[String],
) -> bool {
    if is_minimized || is_cloaked {
        return false;
    }
    if height <= MIN_WINDOW_GROUP_HEIGHT {
        return false;
    }
    if title.is_empty() || process_path.is_empty() || process_name.is_empty() {
        return false;
    }
    if process_name.eq_ignore_ascii_case("tile_wm.exe")
        || process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe")
    {
        return false;
    }
    if EXCLUDED_WINDOW_CLASSES
        .iter()
        .any(|c| c.eq_ignore_ascii_case(class_name))
    {
        return false;
    }
    if exclude_processes
        .iter()
        .any(|p| !p.is_empty() && process_name.contains(p))
    {
        return false;
    }
    if exclude_titles
        .iter()
        .any(|t| !t.is_empty() && title.contains(t))
    {
        return false;
    }
    true
}

#[derive(Debug, Clone)]
pub(crate) struct RawVisibleWindow {
    pub(crate) hwnd: isize,
    pub(crate) pid: u32,
    pub(crate) title: String,
    pub(crate) class_name: String,
    pub(crate) process_path: String,
    pub(crate) process_name: String,
    pub(crate) rect: (i32, i32, i32, i32),
    pub(crate) is_minimized: bool,
    pub(crate) is_cloaked: bool,
}

pub(crate) fn enumerate_visible_windows(include_cloaked: bool) -> Vec<RawVisibleWindow> {
    struct EnumCtx {
        windows: Vec<RawVisibleWindow>,
        include_cloaked: bool,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut EnumCtx);

        if !IsWindowVisible(hwnd).as_bool() {
            return TRUE;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        if ex_style & (WS_EX_TOOLWINDOW.0 as i32) != 0 {
            return TRUE;
        }
        let cloaked = is_window_cloaked(hwnd);
        if cloaked && !ctx.include_cloaked {
            return TRUE;
        }

        let mut title_buf = [0u16; 512];
        let len = GetWindowTextW(hwnd, &mut title_buf);
        let title = String::from_utf16_lossy(&title_buf[..len as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return TRUE;
        }

        let class_name = get_window_class_name(hwnd);
        let is_minimized = IsIconic(hwnd).as_bool();

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return TRUE;
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return TRUE;
        }

        let mut process_path = get_process_image_path(pid).unwrap_or_default();
        let mut process_name = exe_file_name(&process_path);

        let real_pid = resolve_real_pid(hwnd, pid, &process_name);
        if real_pid != pid {
            if let Some(real_path) = get_process_image_path(real_pid) {
                process_path = real_path;
                process_name = exe_file_name(&process_path);
            }
        }

        ctx.windows.push(RawVisibleWindow {
            hwnd: hwnd.0 as isize,
            pid: real_pid,
            title,
            class_name,
            process_path,
            process_name,
            rect: (rect.left, rect.top, rect.right, rect.bottom),
            is_minimized,
            is_cloaked: cloaked,
        });

        TRUE
    }

    let mut ctx = EnumCtx {
        windows: Vec::new(),
        include_cloaked,
    };

    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut EnumCtx as isize));
    }

    ctx.windows
}

fn enumerate_current_desktop_windows() -> Vec<RawVisibleWindow> {
    enumerate_visible_windows(false)
}

/// Capture all eligible windows currently displayed on the active virtual desktop.
pub fn capture_current_desktop_windows(cfg: &config::Config) -> Vec<WindowGroupWindow> {
    let exclude_titles = cfg.effective_exclude_titles();
    let raw_windows = enumerate_current_desktop_windows();

    let mut captured = Vec::new();
    for w in raw_windows {
        let width = w.rect.2 - w.rect.0;
        let height = w.rect.3 - w.rect.1;

        if !is_capturable_window_spec(
            height,
            w.is_minimized,
            w.is_cloaked,
            &w.class_name,
            &w.title,
            &w.process_name,
            &w.process_path,
            &cfg.exclude_processes,
            &exclude_titles,
        ) {
            continue;
        }

        let (args, work_dir) = if w.process_name.eq_ignore_ascii_case("explorer.exe")
            && w.class_name.eq_ignore_ascii_case("CabinetWClass")
        {
            if let Some(folder) = get_explorer_folder_path(HWND(w.hwnd as *mut std::ffi::c_void)) {
                (vec![folder.clone()], normalize_work_dir(&folder))
            } else {
                (Vec::new(), None)
            }
        } else {
            let params = read_process_params(w.pid);
            let args = params
                .command_line
                .as_deref()
                .map(parse_command_line_args)
                .unwrap_or_default();
            (args, params.work_dir)
        };

        captured.push(WindowGroupWindow {
            path: w.process_path,
            args,
            work_dir,
            x: w.rect.0,
            y: w.rect.1,
            width,
            height,
        });
    }

    captured
}

// ─── Disk Sync Helper ───────────────────────────────────────────────────────

/// Refresh `window_groups` from `config.toml` if the on-disk TOML is valid,
/// so manual edits to `config.toml` appear immediately in the menu.
pub fn sync_window_groups_from_disk(state: &AppState) {
    let path = config::config_path();
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(disk_cfg) = toml::from_str::<config::Config>(&content) {
            let mut cfg = state.config.lock().unwrap();
            cfg.window_groups = disk_cfg.window_groups;
        }
    }
}

// ─── Launch & Reposition ────────────────────────────────────────────────────

struct PendingWindow {
    target: WindowGroupWindow,
    exe_name: String,
    spawned_pid: Option<u32>,
    child: Option<Child>,
    spawned_at: Instant,
    exited_at: Option<Instant>,
    claimed_hwnd: Option<isize>,
    reposition_passes: u32,
    last_positioned: Option<Instant>,
}

fn default_work_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| r"C:\Users\Default".to_string());
    PathBuf::from(home)
}

fn reposition_window(hwnd_raw: isize, target: &WindowGroupWindow) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetWindowPos(
            hwnd,
            HWND_TOP,
            target.x,
            target.y,
            target.width,
            target.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

fn rect_matches_target(hwnd_raw: isize, target: &WindowGroupWindow) -> bool {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        if !IsWindow(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        (rect.left - target.x).abs() <= 4
            && (rect.top - target.y).abs() <= 4
            && (w - target.width).abs() <= 4
            && (h - target.height).abs() <= 4
    }
}

fn launch_and_reposition_worker(windows: Vec<WindowGroupWindow>) {
    if windows.is_empty() {
        return;
    }

    // Snapshot currently visible non-minimized windows on this desktop before spawning anything.
    let pre_existing: HashSet<isize> = enumerate_current_desktop_windows()
        .into_iter()
        .filter(|w| !w.is_minimized)
        .map(|w| w.hwnd)
        .collect();

    let mut pending: Vec<PendingWindow> = Vec::with_capacity(windows.len());
    let mut seen_exes: HashSet<String> = HashSet::new();

    // Reverse iteration so Z-order is roughly restored (back-to-front).
    for target in windows.into_iter().rev() {
        let exe_name = exe_file_name(&target.path);
        let exe_lower = exe_name.to_ascii_lowercase();
        if !exe_lower.is_empty() && !seen_exes.insert(exe_lower) {
            // Brief stagger when launching multiple windows of the same app
            std::thread::sleep(Duration::from_millis(250));
        }

        let mut cmd = Command::new(&target.path);
        cmd.args(&target.args);
        let dir = match target.work_dir {
            Some(ref d) if !d.trim().is_empty() && Path::new(d).is_dir() => PathBuf::from(d),
            _ => default_work_dir(),
        };
        cmd.current_dir(dir);

        match cmd.spawn() {
            Ok(child) => {
                let pid = child.id();
                println!(
                    "[tile_wm] window_group: launched '{}' (pid={}) target=({}, {}, {}x{})",
                    target.path, pid, target.x, target.y, target.width, target.height
                );
                pending.push(PendingWindow {
                    target,
                    exe_name,
                    spawned_pid: Some(pid),
                    child: Some(child),
                    spawned_at: Instant::now(),
                    exited_at: None,
                    claimed_hwnd: None,
                    reposition_passes: 0,
                    last_positioned: None,
                });
            }
            Err(e) => {
                eprintln!(
                    "[tile_wm] window_group: failed to launch '{}': {}",
                    target.path, e
                );
            }
        }
    }

    if pending.is_empty() {
        return;
    }

    let mut claimed_hwnds: HashSet<isize> = HashSet::new();
    let deadline = Instant::now() + Duration::from_secs(15);

    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));

        // Update exit status for unclaimed launcher processes
        for entry in &mut pending {
            if entry.claimed_hwnd.is_none() && entry.exited_at.is_none() {
                if let Some(ref mut child) = entry.child {
                    if let Ok(Some(_)) = child.try_wait() {
                        entry.exited_at = Some(Instant::now());
                    }
                }
            }
        }

        let current_windows = enumerate_current_desktop_windows();

        // Filter to plausible newly appeared windows on the current desktop
        let new_candidates: Vec<&RawVisibleWindow> = current_windows
            .iter()
            .filter(|w| {
                !w.is_minimized
                    && !pre_existing.contains(&w.hwnd)
                    && !claimed_hwnds.contains(&w.hwnd)
                    && !w.process_name.eq_ignore_ascii_case("tile_wm.exe")
                    && !EXCLUDED_WINDOW_CLASSES
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&w.class_name))
                    && (w.rect.2 - w.rect.0) > 100
                    && (w.rect.3 - w.rect.1) > 100
            })
            .collect();

        // Priority 1: Exact PID match against newly appeared windows
        for cand in &new_candidates {
            if claimed_hwnds.contains(&cand.hwnd) {
                continue;
            }
            if let Some(entry) = pending
                .iter_mut()
                .find(|p| p.claimed_hwnd.is_none() && p.spawned_pid == Some(cand.pid))
            {
                entry.claimed_hwnd = Some(cand.hwnd);
                claimed_hwnds.insert(cand.hwnd);
                reposition_window(cand.hwnd, &entry.target);
                entry.reposition_passes = 1;
                entry.last_positioned = Some(Instant::now());
            }
        }

        // Priority 2: Executable name match against remaining newly appeared windows
        for cand in &new_candidates {
            if claimed_hwnds.contains(&cand.hwnd) {
                continue;
            }
            if let Some(entry) = pending.iter_mut().find(|p| {
                p.claimed_hwnd.is_none()
                    && !p.exe_name.is_empty()
                    && p.exe_name.eq_ignore_ascii_case(&cand.process_name)
            }) {
                entry.claimed_hwnd = Some(cand.hwnd);
                claimed_hwnds.insert(cand.hwnd);
                reposition_window(cand.hwnd, &entry.target);
                entry.reposition_passes = 1;
                entry.last_positioned = Some(Instant::now());
            }
        }

        // Priority 3: Fallback for single-instance apps already open on this desktop
        // whose spawned launcher exited without creating a new window.
        for entry in &mut pending {
            if entry.claimed_hwnd.is_some() || entry.exe_name.is_empty() {
                continue;
            }
            let exited_long_enough = entry
                .exited_at
                .map(|t| t.elapsed() >= Duration::from_millis(1500))
                .unwrap_or(false);
            if !exited_long_enough {
                continue;
            }
            if let Some(cand) = current_windows.iter().find(|w| {
                !w.is_minimized
                    && !claimed_hwnds.contains(&w.hwnd)
                    && w.process_name.eq_ignore_ascii_case(&entry.exe_name)
                    && !EXCLUDED_WINDOW_CLASSES
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&w.class_name))
            }) {
                entry.claimed_hwnd = Some(cand.hwnd);
                claimed_hwnds.insert(cand.hwnd);
                reposition_window(cand.hwnd, &entry.target);
                entry.reposition_passes = 1;
                entry.last_positioned = Some(Instant::now());
            }
        }

        // Reinforcement passes: re-apply bounds if the app overwrote its geometry during startup
        for entry in &mut pending {
            if let (Some(hwnd), Some(last_pos)) = (entry.claimed_hwnd, entry.last_positioned) {
                if entry.reposition_passes < 3 && last_pos.elapsed() >= Duration::from_millis(450) {
                    if !rect_matches_target(hwnd, &entry.target) {
                        reposition_window(hwnd, &entry.target);
                    }
                    entry.reposition_passes += 1;
                    entry.last_positioned = Some(Instant::now());
                }
            }
        }

        // Exit early once every entry has been claimed and reinforced
        let all_done = pending.iter().all(|p| {
            p.claimed_hwnd.is_some() && p.reposition_passes >= 3
                || p.spawned_at.elapsed() > Duration::from_secs(14)
        });
        if all_done {
            break;
        }
    }
}

// ─── Tauri Commands ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct PreviewWindowItem {
    pub process_name: String,
    pub path: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Preview the windows that would be captured on the current desktop.
#[tauri::command]
pub fn preview_window_group_capture(state: State<AppState>) -> Vec<PreviewWindowItem> {
    let cfg = state.config.lock().unwrap().clone();
    capture_current_desktop_windows(&cfg)
        .into_iter()
        .map(|w| PreviewWindowItem {
            process_name: exe_file_name(&w.path),
            path: w.path,
            x: w.x,
            y: w.y,
            width: w.width,
            height: w.height,
        })
        .collect()
}

/// Return all registered window-groups (synced with config.toml on disk).
#[tauri::command]
pub fn get_window_groups(state: State<AppState>) -> Vec<WindowGroupConfig> {
    sync_window_groups_from_disk(&state);
    state.config.lock().unwrap().window_groups.clone()
}

/// Capture all eligible windows on the current desktop and save them as a window-group
/// in `config.toml`.
#[tauri::command]
pub fn register_window_group(
    state: State<AppState>,
    name: String,
    shortcut: String,
) -> Result<WindowGroupConfig, String> {
    let trimmed_name = name.trim().to_string();
    if trimmed_name.is_empty() {
        return Err("グループ名を入力してください".into());
    }

    let normalized_shortcut = normalize_shortcut(&shortcut)?;

    sync_window_groups_from_disk(&state);
    let cfg_snapshot = state.config.lock().unwrap().clone();

    // Check duplicate shortcut against other groups
    if !normalized_shortcut.is_empty() {
        if let Some(conflict) = cfg_snapshot.window_groups.iter().find(|g| {
            g.name != trimmed_name && g.shortcut.eq_ignore_ascii_case(&normalized_shortcut)
        }) {
            return Err(format!(
                "ショートカット '{}' は既に '{}' で使用されています",
                normalized_shortcut, conflict.name
            ));
        }
    }

    let windows = capture_current_desktop_windows(&cfg_snapshot);
    if windows.is_empty() {
        return Err(
            "登録対象のウィンドウが見つかりませんでした（高さ300px超・非最小化のウィンドウが対象）"
                .into(),
        );
    }

    let new_group = WindowGroupConfig {
        name: trimmed_name.clone(),
        shortcut: normalized_shortcut,
        windows,
    };

    {
        let mut cfg = state.config.lock().unwrap();
        if let Some(existing) = cfg
            .window_groups
            .iter_mut()
            .find(|g| g.name == trimmed_name)
        {
            *existing = new_group.clone();
        } else {
            cfg.window_groups.push(new_group.clone());
        }
        config::save_config(&cfg);
    }

    Ok(new_group)
}

/// Launch all apps in the named window-group and reposition their windows to the saved bounds.
#[tauri::command]
pub fn launch_window_group(
    app: tauri::AppHandle,
    state: State<AppState>,
    name: String,
) -> Result<(), String> {
    sync_window_groups_from_disk(&state);

    let group = {
        let cfg = state.config.lock().unwrap();
        cfg.window_groups
            .iter()
            .find(|g| g.name == name)
            .cloned()
            .ok_or_else(|| format!("window-group '{}' が見つかりません", name))?
    };

    // Switch current desktop to Free (Float) mode so auto-tiling won't override saved positions
    let desktop = *state.current_desktop.lock().unwrap();
    {
        let mut modes = state.tiling_modes.lock().unwrap();
        let prev = modes
            .get(&desktop)
            .copied()
            .unwrap_or(tiling::TilingMode::Free);
        if prev != tiling::TilingMode::Free {
            modes.insert(desktop, tiling::TilingMode::Free);
            drop(modes);
            state.window_orders.lock().unwrap().remove(&desktop);
            state.stack_states.lock().unwrap().remove(&desktop);
            crate::stack_bar::update_stack_bar(&app, desktop, None);
            let _ = app.emit("tiling-mode-changed", "free");
        }
    }

    std::thread::spawn(move || {
        launch_and_reposition_worker(group.windows);
    });

    Ok(())
}

/// Remove a window-group by exact name. Returns true if an entry was removed.
pub fn remove_window_group_by_name(groups: &mut Vec<WindowGroupConfig>, name: &str) -> bool {
    let before = groups.len();
    groups.retain(|g| g.name != name);
    groups.len() != before
}

/// Show a native Windows YES/NO confirmation dialog box ("この項目を削除しますか？").
/// If the user chooses YES, delete the named window-group from `config.toml` and return `Ok(true)`.
#[tauri::command]
pub async fn confirm_delete_window_group(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Result<bool, String> {
    // Prevent re-entrant confirmation dialogs and pause menu focus-loss auto-hide
    if state.menu_dialog_open.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }

    let message = format!("この項目を削除しますか？\n\n{}", name);
    let title = "window-group削除".to_string();

    let confirmed = tauri::async_runtime::spawn_blocking(move || {
        let msg_w: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            MessageBoxW(
                HWND(std::ptr::null_mut()),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND,
            )
        };
        res == IDYES
    })
    .await
    .map_err(|e| {
        state.menu_dialog_open.store(false, Ordering::SeqCst);
        format!("dialog task failed: {}", e)
    })?;

    let mut deleted = false;
    if confirmed {
        sync_window_groups_from_disk(&state);
        let mut cfg = state.config.lock().unwrap();
        if remove_window_group_by_name(&mut cfg.window_groups, &name) {
            config::save_config(&cfg);
            deleted = true;
        }
    }

    // Restore focus to menu before resuming the focus-loss monitor
    if let Some(menu) = app.get_webview_window("menu") {
        let _ = menu.set_focus();
    }
    std::thread::sleep(Duration::from_millis(50));
    state.menu_dialog_open.store(false, Ordering::SeqCst);

    Ok(deleted)
}

// ─── Unit Tests ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_validation_accepts_alphanumeric_and_uppercases() {
        assert_eq!(normalize_shortcut("a").unwrap(), "A");
        assert_eq!(normalize_shortcut("Z").unwrap(), "Z");
        assert_eq!(normalize_shortcut(" 0 ").unwrap(), "0");
        assert_eq!(normalize_shortcut("9").unwrap(), "9");
        assert_eq!(normalize_shortcut("").unwrap(), "");
        assert_eq!(normalize_shortcut("   ").unwrap(), "");
        assert!(normalize_shortcut("ab").is_err());
        assert!(normalize_shortcut("-").is_err());
        assert!(normalize_shortcut("あ").is_err());
    }

    #[test]
    fn capturable_window_filter_enforces_height_and_minimized_rules() {
        let excl_proc = vec!["AutoHotkeyUX.exe".to_string()];
        let excl_title = vec!["PopupHost".to_string()];

        // Height 300px -> excluded ("300px以下は対象外")
        assert!(!is_capturable_window_spec(
            300,
            false,
            false,
            "Notepad",
            "Untitled",
            "notepad.exe",
            r"C:\Windows\notepad.exe",
            &excl_proc,
            &excl_title
        ));

        // Height 301px -> included
        assert!(is_capturable_window_spec(
            301,
            false,
            false,
            "Notepad",
            "Untitled",
            "notepad.exe",
            r"C:\Windows\notepad.exe",
            &excl_proc,
            &excl_title
        ));

        // Minimized -> excluded ("最小化されているwindowは対象外")
        assert!(!is_capturable_window_spec(
            800,
            true,
            false,
            "Notepad",
            "Untitled",
            "notepad.exe",
            r"C:\Windows\notepad.exe",
            &excl_proc,
            &excl_title
        ));

        // Cloaked (other desktop) -> excluded
        assert!(!is_capturable_window_spec(
            800,
            false,
            true,
            "Notepad",
            "Untitled",
            "notepad.exe",
            r"C:\Windows\notepad.exe",
            &excl_proc,
            &excl_title
        ));

        // Desktop wallpaper Progman -> excluded
        assert!(!is_capturable_window_spec(
            1080,
            false,
            false,
            "Progman",
            "Program Manager",
            "explorer.exe",
            r"C:\Windows\explorer.exe",
            &excl_proc,
            &excl_title
        ));

        // tile_wm itself -> excluded
        assert!(!is_capturable_window_spec(
            800,
            false,
            false,
            "Window",
            "tile_wm",
            "tile_wm.exe",
            r"H:\prj\tile_wm\tile_wm.exe",
            &excl_proc,
            &excl_title
        ));
    }

    #[test]
    fn parse_command_line_strips_argv0_and_preserves_quoted_args() {
        let args = parse_command_line_args(
            r#""C:\Program Files\App\app.exe" --workspace "H:\my dir\file.txt" -v"#,
        );
        assert_eq!(args, vec!["--workspace", r"H:\my dir\file.txt", "-v"]);
        assert!(parse_command_line_args(r#""C:\Windows\notepad.exe""#).is_empty());
        assert!(parse_command_line_args("").is_empty());
    }

    #[test]
    fn file_url_converts_to_windows_path_with_utf8_percent_decoding() {
        assert_eq!(
            file_url_to_windows_path("file:///H:/prj/tile_wm").as_deref(),
            Some(r"H:\prj\tile_wm")
        );
        assert_eq!(
            file_url_to_windows_path("file:///C:/My%20Docs/%E3%83%86%E3%82%B9%E3%83%88").as_deref(),
            Some(r"C:\My Docs\テスト")
        );
        assert_eq!(file_url_to_windows_path("https://example.com"), None);
    }

    #[test]
    fn read_peb_of_current_and_child_process() {
        // 1. Verify reading our own process PEB returns our current working directory
        let self_params = read_process_params(std::process::id());
        let expected_cwd = std::env::current_dir().expect("current_dir");
        assert_eq!(
            self_params
                .work_dir
                .as_deref()
                .map(|s| s.to_ascii_lowercase()),
            Some(
                expected_cwd
                    .to_string_lossy()
                    .trim_end_matches('\\')
                    .to_ascii_lowercase()
            )
        );
        assert!(self_params.command_line.is_some());

        // 2. Spawn a child cmd.exe with known args & working directory, inspect its PEB
        let temp_dir = std::env::temp_dir();
        let expected_temp = normalize_work_dir(&temp_dir.to_string_lossy()).unwrap();
        let mut child = Command::new("cmd.exe")
            .args(["/K", "rem", "window_group_test_marker"])
            .current_dir(&temp_dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn cmd.exe");

        // Give Windows a brief moment to initialize PEB if needed
        std::thread::sleep(Duration::from_millis(100));
        let child_params = read_process_params(child.id());
        let _ = child.kill();
        let _ = child.wait();

        assert_eq!(
            child_params
                .work_dir
                .as_deref()
                .map(|s| s.to_ascii_lowercase()),
            Some(expected_temp.to_ascii_lowercase())
        );
        let parsed_args = child_params
            .command_line
            .as_deref()
            .map(parse_command_line_args)
            .unwrap_or_default();
        assert_eq!(parsed_args, vec!["/K", "rem", "window_group_test_marker"]);
    }

    #[test]
    fn remove_window_group_by_name_removes_only_matching_entry() {
        let mut groups = vec![
            WindowGroupConfig {
                name: "Dev".into(),
                shortcut: "1".into(),
                windows: vec![],
            },
            WindowGroupConfig {
                name: "Docs".into(),
                shortcut: "2".into(),
                windows: vec![],
            },
        ];

        assert!(!remove_window_group_by_name(&mut groups, "Missing"));
        assert_eq!(groups.len(), 2);

        assert!(remove_window_group_by_name(&mut groups, "Dev"));
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "Docs");

        assert!(remove_window_group_by_name(&mut groups, "Docs"));
        assert!(groups.is_empty());
    }
}
