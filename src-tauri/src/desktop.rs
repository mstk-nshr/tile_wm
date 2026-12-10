use tauri::{Emitter, Manager};
use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Packaging::Appx::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Windows レジストリから現在の仮想デスクトップ番号（1-based）を取得する。
/// レジストリキー:
///   HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops
///   - CurrentVirtualDesktop : REG_SZ  (現在のデスクトップ GUID 文字列)
///   - VirtualDesktopIDs     : REG_BINARY (全デスクトップ GUID を連結したバイナリ)
pub fn get_current_desktop_number() -> Option<i32> {
    unsafe {
        let mut key = HKEY::default();
        let path = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &mut key).is_err() {
            return None;
        }

        // --- CurrentVirtualDesktop ---
        let mut value_type = REG_VALUE_TYPE::default();
        let mut buf_size: u32 = 0;
        if RegQueryValueExW(
            key,
            w!("CurrentVirtualDesktop"),
            None,
            Some(&mut value_type),
            None,
            Some(&mut buf_size),
        )
        .is_err()
        {
            let _ = RegCloseKey(key);
            return None;
        }

        let mut val_buf = vec![0u8; buf_size as usize];
        if RegQueryValueExW(
            key,
            w!("CurrentVirtualDesktop"),
            None,
            Some(&mut value_type),
            Some(val_buf.as_mut_ptr()),
            Some(&mut buf_size),
        )
        .is_err()
        {
            let _ = RegCloseKey(key);
            return None;
        }

        let cur_guid_bin = if value_type == REG_BINARY {
            if val_buf.len() != 16 {
                let _ = RegCloseKey(key);
                return None;
            }
            val_buf
        } else if value_type == REG_SZ {
            let u16_chars = val_buf
                .chunks_exact(2)
                .map(|chunk| u16::from_ne_bytes([chunk[0], chunk[1]]))
                .collect::<Vec<u16>>();
            let len = u16_chars
                .iter()
                .position(|&x| x == 0)
                .unwrap_or(u16_chars.len());
            let guid_str = String::from_utf16_lossy(&u16_chars[..len]);
            let bin = parse_guid_string(&guid_str);
            if bin.is_none() {
                let _ = RegCloseKey(key);
                return None;
            }
            bin.unwrap()
        } else {
            let _ = RegCloseKey(key);
            return None;
        };

        // --- VirtualDesktopIDs (REG_BINARY) ---
        let mut bin_size: u32 = 0;
        let mut value_type2 = REG_VALUE_TYPE::default();
        if RegQueryValueExW(
            key,
            w!("VirtualDesktopIDs"),
            None,
            Some(&mut value_type2),
            None,
            Some(&mut bin_size),
        )
        .is_err()
        {
            let _ = RegCloseKey(key);
            return None;
        }

        let mut bin_buf: Vec<u8> = vec![0u8; bin_size as usize];
        let mut value_type3 = REG_VALUE_TYPE::default();
        if RegQueryValueExW(
            key,
            w!("VirtualDesktopIDs"),
            None,
            Some(&mut value_type3),
            Some(bin_buf.as_mut_ptr()),
            Some(&mut bin_size),
        )
        .is_err()
        {
            let _ = RegCloseKey(key);
            return None;
        }
        let _ = RegCloseKey(key);

        // 16 バイトずつ走査してインデックスを探す
        for (i, chunk) in bin_buf.chunks(16).enumerate() {
            if chunk.len() == 16 && chunk == cur_guid_bin.as_slice() {
                return Some((i + 1) as i32); // 1-based
            }
        }

        None
    }
}

/// Windows レジストリから仮想デスクトップの総数（1-based の最大番号）を取得する。
/// VirtualDesktopIDs のバイナリから 16 バイトチャンク数を数える。
pub fn get_desktop_count() -> Option<i32> {
    unsafe {
        let mut key = HKEY::default();
        let path = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &mut key).is_err() {
            return None;
        }

        let mut bin_size: u32 = 0;
        let mut value_type = REG_VALUE_TYPE::default();
        if RegQueryValueExW(
            key,
            w!("VirtualDesktopIDs"),
            None,
            Some(&mut value_type),
            None,
            Some(&mut bin_size),
        )
        .is_err()
        {
            let _ = RegCloseKey(key);
            return None;
        }

        let _ = RegCloseKey(key);
        // 各デスクトップは 16 バイトの GUID
        Some((bin_size / 16) as i32)
    }
}

/// GUID 文字列 "{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}" を
/// 16 バイトのバイナリ GUID に変換する。
fn parse_guid_string(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    let s = s.strip_prefix('{').unwrap_or(s);
    let s = s.strip_suffix('}').unwrap_or(s);
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 5 {
        return None;
    }

    let data1 = u32::from_str_radix(parts[0], 16).ok()?;
    let data2 = u16::from_str_radix(parts[1], 16).ok()?;
    let data3 = u16::from_str_radix(parts[2], 16).ok()?;
    let data4 = hex_str_to_bytes(parts[3])?;
    let data5 = hex_str_to_bytes(parts[4])?;

    let mut bytes = Vec::with_capacity(16);
    // Data1 – little-endian
    bytes.extend_from_slice(&data1.to_le_bytes());
    // Data2 – little-endian
    bytes.extend_from_slice(&data2.to_le_bytes());
    // Data3 – little-endian
    bytes.extend_from_slice(&data3.to_le_bytes());
    // Data4 (2 bytes) – big-endian (in-order)
    bytes.extend_from_slice(&data4);
    // Data5 (6 bytes) – big-endian (in-order)
    bytes.extend_from_slice(&data5);

    Some(bytes)
}

fn hex_str_to_bytes(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        let b = u8::from_str_radix(&s[i..i + 2], 16).ok()?;
        bytes.push(b);
    }
    Some(bytes)
}

/// Poll the Windows registry for the current virtual desktop number.
/// When it changes (user pressed Ctrl+Win+Arrow or switched via Task View),
/// update AppState and emit a "desktop-changed" event to the frontend.
pub fn listen_desktop_switch(app_handle: tauri::AppHandle, initial_desktop: i32) {
    let mut last_desktop: i32 = initial_desktop;

    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));

        let current = match get_current_desktop_number() {
            Some(n) => n,
            None => continue,
        };

        if current != last_desktop {
            last_desktop = current;

            let state = app_handle.state::<super::AppState>();
            if let Ok(mut desktop) = state.current_desktop.lock() {
                *desktop = current;
            }
            crate::stack_bar::sync_stack_bar_for_desktop(&app_handle, current);
            crate::spacing_resize::sync_spacings_for_desktop(&app_handle, current);
            let _ = app_handle.emit("desktop-changed", current);
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub process_name: String,
    pub rect: (i32, i32, i32, i32),
    pub is_visible: bool,
    pub is_minimized: bool,
    pub is_cloaked: bool,
    pub is_topmost: bool,
}

pub fn get_visible_windows() -> Vec<WindowInfo> {
    let mut windows = Vec::new();

    unsafe {
        let _ = EnumWindows(
            Some(enum_window_callback),
            LPARAM(&mut windows as *mut Vec<WindowInfo> as isize),
        );
    }

    windows
}

unsafe fn is_excluded_window_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut buf);
    if len <= 0 {
        return false;
    }
    let class_name = String::from_utf16_lossy(&buf[..len as usize]);
    crate::window_group::EXCLUDED_WINDOW_CLASSES
        .iter()
        .any(|c| c.eq_ignore_ascii_case(&class_name))
}

unsafe extern "system" fn enum_window_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let windows = &mut *(lparam.0 as *mut Vec<WindowInfo>);

    if !IsWindowVisible(hwnd).as_bool() {
        return TRUE;
    }

    // Skip tool windows and excluded shell / detached CoreWindow classes
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
    if ex_style & (WS_EX_TOOLWINDOW.0 as i32) != 0 || is_excluded_window_class(hwnd) {
        return TRUE;
    }

    // Skip cloaked windows (Windows 11 virtual desktop ghosts,
    // background app windows that are visually hidden but still return IsWindowVisible=TRUE)
    let mut is_cloaked: BOOL = BOOL::default();
    let _ = DwmGetWindowAttribute(
        hwnd,
        windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
        &mut is_cloaked as *mut BOOL as *mut std::ffi::c_void,
        std::mem::size_of::<BOOL>() as u32,
    );
    if is_cloaked.as_bool() {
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

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let mut process_name = if pid > 0 {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if let Ok(proc) = handle {
            let mut buf = [0u16; 260];
            let mut size = buf.len() as u32;
            let _ = QueryFullProcessImageNameW(
                proc,
                PROCESS_NAME_FORMAT(0),
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            );
            let _ = CloseHandle(proc);
            let path = String::from_utf16_lossy(&buf[..size as usize]);
            std::path::Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    if process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        if let Some((real_name, _)) = resolve_uwp_window_process(hwnd, pid) {
            process_name = real_name;
        }
    }

    let mut rect = RECT::default();
    let _ = GetWindowRect(hwnd, &mut rect);
    let is_minimized = IsIconic(hwnd).as_bool();
    let is_topmost = (GetWindowLongW(hwnd, GWL_EXSTYLE) & (WS_EX_TOPMOST.0 as i32)) != 0;

    windows.push(WindowInfo {
        hwnd: hwnd.0 as isize,
        title,
        process_name,
        rect: (rect.left, rect.top, rect.right, rect.bottom),
        is_visible: true,
        is_minimized,
        is_cloaked: is_cloaked.as_bool(),
        is_topmost,
    });

    TRUE
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DesktopApp {
    pub hwnd: isize,
    pub process_name: String,
    #[serde(default)]
    pub process_path: String,
    pub icon_base64: Option<String>,
    /// True if the icon was obtained from a UWP package (AppxManifest Square*Logo).
    /// UWP logos typically contain generous padding, so the frontend may want
    /// to render them at a larger CSS size than non-UWP icons.
    pub is_uwp: bool,
    pub is_minimized: bool,
    pub is_topmost: bool,
}

fn base64_encode(data: &[u8]) -> String {
    const CHARSET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        match chunk.len() {
            3 => {
                let b = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
                result.push(CHARSET[((b >> 18) & 63) as usize] as char);
                result.push(CHARSET[((b >> 12) & 63) as usize] as char);
                result.push(CHARSET[((b >> 6) & 63) as usize] as char);
                result.push(CHARSET[(b & 63) as usize] as char);
            }
            2 => {
                let b = ((chunk[0] as u32) << 8) | (chunk[1] as u32);
                result.push(CHARSET[((b >> 10) & 63) as usize] as char);
                result.push(CHARSET[((b >> 4) & 63) as usize] as char);
                result.push(CHARSET[((b << 2) & 63) as usize] as char);
                result.push('=');
            }
            1 => {
                let b = chunk[0] as u32;
                result.push(CHARSET[((b >> 2) & 63) as usize] as char);
                result.push(CHARSET[((b << 4) & 63) as usize] as char);
                result.push('=');
                result.push('=');
            }
            _ => unreachable!(),
        }
    }
    result
}

fn hicon_to_bmp_base64(hicon: HICON) -> Option<String> {
    unsafe {
        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_err() {
            return None;
        }

        let mut res = None;
        let hdc = CreateCompatibleDC(None);
        if !hdc.is_invalid() {
            let mut bmp = BITMAP::default();
            if GetObjectW(
                icon_info.hbmColor,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bmp as *mut _ as *mut _),
            ) != 0
            {
                let width = bmp.bmWidth;
                let height = bmp.bmHeight;
                let mut bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width,
                        biHeight: -height, // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut buffer = vec![0u8; (width * height * 4) as usize];
                if GetDIBits(
                    hdc,
                    icon_info.hbmColor,
                    0,
                    height as u32,
                    Some(buffer.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                ) != 0
                {
                    let file_header_size = std::mem::size_of::<BITMAPFILEHEADER>();
                    let info_header_size = std::mem::size_of::<BITMAPINFOHEADER>();
                    let total_size = file_header_size + info_header_size + buffer.len();
                    let mut bmp_file = Vec::with_capacity(total_size);
                    let file_header = BITMAPFILEHEADER {
                        bfType: 0x4D42, // 'BM'
                        bfSize: total_size as u32,
                        bfReserved1: 0,
                        bfReserved2: 0,
                        bfOffBits: (file_header_size + info_header_size) as u32,
                    };
                    let file_header_bytes = std::slice::from_raw_parts(
                        &file_header as *const _ as *const u8,
                        file_header_size,
                    );
                    bmp_file.extend_from_slice(file_header_bytes);
                    let info_header_bytes = std::slice::from_raw_parts(
                        &bmi.bmiHeader as *const _ as *const u8,
                        info_header_size,
                    );
                    bmp_file.extend_from_slice(info_header_bytes);
                    bmp_file.extend_from_slice(&buffer);
                    res = Some(format!(
                        "data:image/bmp;base64,{}",
                        base64_encode(&bmp_file)
                    ));
                }
            }
            let _ = DeleteDC(hdc);
        }
        let _ = DeleteObject(icon_info.hbmColor);
        let _ = DeleteObject(icon_info.hbmMask);
        res
    }
}

fn get_process_icon(process_path: &str) -> Option<HICON> {
    let path_u16: Vec<u16> = process_path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        // まず SHGetImageList で SHIL_EXTRALARGE (48×48) を試みる
        // SHIL_EXTRALARGE = 2
        let img_list_result: windows::core::Result<windows::Win32::UI::Controls::IImageList> =
            windows::Win32::UI::Shell::SHGetImageList(2i32);
        if let Ok(iml) = img_list_result {
            let mut shfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR(path_u16.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut shfi as *mut _ as *mut _),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX,
            );
            if res != 0 {
                let icon_idx = shfi.iIcon;
                if let Ok(hicon) = iml.GetIcon(icon_idx, 0) {
                    if !hicon.is_invalid() {
                        return Some(hicon);
                    }
                }
            }
        }

        // フォールバック: SHGFI_LARGEICON (32×32)
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(path_u16.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi as *mut _ as *mut _),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res != 0 && !shfi.hIcon.is_invalid() {
            return Some(shfi.hIcon);
        }

        None
    }
}

pub fn get_app_icon_base64(path: &str) -> Option<String> {
    if let Some(hicon) = get_process_icon(path) {
        let b64 = hicon_to_bmp_base64(hicon);
        unsafe {
            let _ = DestroyIcon(hicon);
        }
        b64
    } else {
        None
    }
}

unsafe extern "system" fn enum_child_icon_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let found_icon = &mut *(lparam.0 as *mut Option<HICON>);

    let mut result: usize = 0;
    // まず ICON_BIG (32×32 以上) を試みる
    let res = SendMessageTimeoutW(
        hwnd,
        WM_GETICON,
        WPARAM(1), // ICON_BIG
        LPARAM(0),
        SMTO_ABORTIFHUNG,
        50,
        Some(&mut result),
    );
    if res.0 != 0 && result != 0 {
        *found_icon = Some(HICON(result as *mut std::ffi::c_void));
        return FALSE;
    }

    let res = SendMessageTimeoutW(
        hwnd,
        WM_GETICON,
        WPARAM(2), // ICON_SMALL2
        LPARAM(0),
        SMTO_ABORTIFHUNG,
        50,
        Some(&mut result),
    );
    if res.0 != 0 && result != 0 {
        *found_icon = Some(HICON(result as *mut std::ffi::c_void));
        return FALSE;
    }

    let res = SendMessageTimeoutW(
        hwnd,
        WM_GETICON,
        WPARAM(0), // ICON_SMALL
        LPARAM(0),
        SMTO_ABORTIFHUNG,
        50,
        Some(&mut result),
    );
    if res.0 != 0 && result != 0 {
        *found_icon = Some(HICON(result as *mut std::ffi::c_void));
        return FALSE;
    }

    let hicon = GetClassLongPtrW(hwnd, GCLP_HICON);
    if hicon != 0 {
        *found_icon = Some(HICON(hicon as *mut std::ffi::c_void));
        return FALSE;
    }

    let hicon = GetClassLongPtrW(hwnd, GCLP_HICONSM);
    if hicon != 0 {
        *found_icon = Some(HICON(hicon as *mut std::ffi::c_void));
        return FALSE;
    }

    TRUE
}

fn get_window_icon(hwnd: HWND) -> Option<HICON> {
    unsafe {
        let mut result: usize = 0;
        // まず ICON_BIG (32×32 以上) を試みる
        let res = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(1), // ICON_BIG
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            100,
            Some(&mut result),
        );
        if res.0 != 0 && result != 0 {
            return Some(HICON(result as *mut std::ffi::c_void));
        }

        let res = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(2), // ICON_SMALL2
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            100,
            Some(&mut result),
        );
        if res.0 != 0 && result != 0 {
            return Some(HICON(result as *mut std::ffi::c_void));
        }

        let res = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(0), // ICON_SMALL
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            100,
            Some(&mut result),
        );
        if res.0 != 0 && result != 0 {
            return Some(HICON(result as *mut std::ffi::c_void));
        }

        let hicon = GetClassLongPtrW(hwnd, GCLP_HICON);
        if hicon != 0 {
            return Some(HICON(hicon as *mut std::ffi::c_void));
        }

        let hicon = GetClassLongPtrW(hwnd, GCLP_HICONSM);
        if hicon != 0 {
            return Some(HICON(hicon as *mut std::ffi::c_void));
        }

        let mut found_icon: Option<HICON> = None;
        let _ = EnumChildWindows(
            hwnd,
            Some(enum_child_icon_callback),
            LPARAM(&mut found_icon as *mut Option<HICON> as isize),
        );
        if found_icon.is_some() {
            return found_icon;
        }
    }
    None
}

fn get_uwp_process_id(hwnd: HWND) -> Option<u32> {
    let mut frame_pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut frame_pid));
    }
    if frame_pid == 0 {
        return None;
    }

    struct Ctx {
        frame_pid: u32,
        real_pid: Option<u32>,
    }

    unsafe extern "system" fn child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 && pid != ctx.frame_pid {
            ctx.real_pid = Some(pid);
            return BOOL(0); // stop enumerating
        }
        BOOL(1)
    }

    let mut ctx = Ctx {
        frame_pid,
        real_pid: None,
    };
    unsafe {
        let _ = EnumChildWindows(hwnd, Some(child_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.real_pid
}

fn get_package_name_for_pid(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;

        let mut length = 0u32;
        let _ = GetPackageFullName(handle, &mut length, PWSTR::null());
        if length == 0 {
            let _ = CloseHandle(handle);
            return None;
        }

        let mut buffer = vec![0u16; length as usize];
        let result = GetPackageFullName(handle, &mut length, PWSTR::from_raw(buffer.as_mut_ptr()));
        let _ = CloseHandle(handle);

        if result.is_err() {
            return None;
        }

        let name_len = if length > 0 { (length - 1) as usize } else { 0 };
        Some(String::from_utf16_lossy(&buffer[..name_len]))
    }
}

fn get_package_install_path(full_name: &str) -> Option<std::path::PathBuf> {
    let wide: Vec<u16> = full_name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut length = 0u32;
        let _ =
            GetPackagePathByFullName(PCWSTR::from_raw(wide.as_ptr()), &mut length, PWSTR::null());
        if length == 0 {
            return None;
        }

        let mut buffer = vec![0u16; length as usize];
        let result = GetPackagePathByFullName(
            PCWSTR::from_raw(wide.as_ptr()),
            &mut length,
            PWSTR::from_raw(buffer.as_mut_ptr()),
        );
        if result.is_err() {
            return None;
        }

        let path_len = if length > 0 { (length - 1) as usize } else { 0 };
        let path_str = String::from_utf16_lossy(&buffer[..path_len]);
        Some(std::path::PathBuf::from(path_str))
    }
}

fn parse_logo_paths_from_manifest(manifest_path: &std::path::Path) -> Vec<String> {
    let content = std::fs::read_to_string(manifest_path).ok();
    let content = match content {
        Some(c) => c,
        None => return Vec::new(),
    };
    let mut paths = Vec::new();
    for attr in &[
        "Square44x44Logo",
        "Square150x150Logo",
        "Square310x310Logo",
        "Square71x71Logo",
    ] {
        let pattern = format!("{}=\"", attr);
        if let Some(start) = content.find(&pattern) {
            let value_start = start + pattern.len();
            if let Some(end) = content[value_start..].find('"') {
                paths.push(content[value_start..value_start + end].to_string());
            }
        }
    }
    paths
}

fn find_best_logo_file(
    package_dir: &std::path::Path,
    logo_relative: &str,
) -> Option<std::path::PathBuf> {
    let logo_path = package_dir.join(logo_relative.replace('/', "\\"));
    if logo_path.is_file() {
        return Some(logo_path);
    }

    let parent = logo_path.parent()?;
    let stem = logo_path.file_stem()?.to_str()?;
    let ext = logo_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png");

    if !parent.is_dir() {
        return None;
    }

    let mut candidates: Vec<(u32, std::path::PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with(stem) && name.ends_with(&format!(".{}", ext)) {
                if let Some(scale_str) = name
                    .strip_prefix(stem)
                    .and_then(|s| s.strip_suffix(&format!(".{}", ext)))
                {
                    let num_str = scale_str.trim_start_matches(|c: char| !c.is_ascii_digit());
                    if let Ok(scale) = num_str.parse::<u32>() {
                        candidates.push((scale, entry.path()));
                    } else {
                        candidates.push((0, entry.path()));
                    }
                }
            }
        }
    }

    candidates.sort_by(|a, b| match (a.0, b.0) {
        (0, 0) => std::cmp::Ordering::Equal,
        (0, _) => std::cmp::Ordering::Greater,
        (_, 0) => std::cmp::Ordering::Less,
        (x, y) => y.cmp(&x),
    });

    candidates.into_iter().next().map(|(_, path)| path)
}

fn get_package_install_path_by_family(package_family_name: &str) -> Option<std::path::PathBuf> {
    let family_wide: Vec<u16> = package_family_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let mut count = 0u32;
        let mut buf_len = 0u32;
        let _ = GetPackagesByPackageFamily(
            PCWSTR::from_raw(family_wide.as_ptr()),
            &mut count,
            None,
            &mut buf_len,
            PWSTR::null(),
        );
        if count == 0 || buf_len == 0 {
            return None;
        }

        let mut ptrs: Vec<PWSTR> = vec![PWSTR::null(); count as usize];
        let mut buf: Vec<u16> = vec![0u16; buf_len as usize];
        if GetPackagesByPackageFamily(
            PCWSTR::from_raw(family_wide.as_ptr()),
            &mut count,
            Some(ptrs.as_mut_ptr()),
            &mut buf_len,
            PWSTR::from_raw(buf.as_mut_ptr()),
        )
        .is_err()
        {
            return None;
        }

        for ptr in ptrs.iter().take(count as usize) {
            if !ptr.is_null() {
                if let Ok(full_name) = ptr.to_string() {
                    if let Some(install_path) = get_package_install_path(&full_name) {
                        if install_path.join("AppxManifest.xml").is_file() {
                            return Some(install_path);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Obtain the ApplicationUserModelId (AUMID) associated with `hwnd`.
///
/// Primary lookup reads `PKEY_AppUserModel_ID` from `SHGetPropertyStoreForWindow`,
/// which succeeds on `ApplicationFrameWindow` even while minimized (when Windows Shell
/// has detached `Windows.UI.Core.CoreWindow` from the frame). Falls back to reading
/// `GetApplicationUserModelId` from the hosted UWP child process if present.
pub(crate) fn get_window_aumid(hwnd: HWND) -> Option<String> {
    const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
        pid: 5,
    };

    unsafe {
        if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(hwnd) {
            if let Ok(pv) = store.GetValue(&PKEY_APPUSERMODEL_ID) {
                let aumid = pv.to_string().trim().to_string();
                if !aumid.is_empty() {
                    return Some(aumid);
                }
            }
        }

        if let Some(real_pid) = get_uwp_process_id(hwnd) {
            if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, real_pid) {
                let mut buf = [0u16; 256];
                let mut len = buf.len() as u32;
                let err = GetApplicationUserModelId(proc, &mut len, PWSTR(buf.as_mut_ptr()));
                let _ = CloseHandle(proc);
                if err == ERROR_SUCCESS && len > 0 {
                    let s = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)])
                        .trim_end_matches('\0')
                        .trim()
                        .to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
    }

    None
}

/// Parse an AUMID (`<PackageFamilyName>!<AppId>`) and resolve the hosted UWP
/// application's `(process_name, process_path, package_install_dir)`.
pub(crate) fn resolve_uwp_app_from_aumid(
    aumid: &str,
) -> Option<(String, String, std::path::PathBuf)> {
    let trimmed = aumid.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (family_name, app_id_opt) = match trimmed.split_once('!') {
        Some((fam, app_id)) => (fam.trim(), Some(app_id.trim())),
        None => (trimmed, None),
    };
    if family_name.is_empty() {
        return None;
    }

    let pkg_dir = get_package_install_path_by_family(family_name)?;
    let manifest_path = pkg_dir.join("AppxManifest.xml");
    if let Ok(xml) = std::fs::read_to_string(&manifest_path) {
        let entries = crate::commands::parse_manifest_applications(&xml);
        let matched = app_id_opt
            .and_then(|id| entries.iter().find(|e| e.id.eq_ignore_ascii_case(id)))
            .or_else(|| {
                if entries.len() == 1 {
                    entries.first()
                } else {
                    None
                }
            })
            .or_else(|| entries.first());

        if let Some(entry) = matched {
            let rel_exe = entry.executable.trim().replace('/', "\\");
            if !rel_exe.is_empty() {
                let full_path = pkg_dir.join(&rel_exe);
                let full_str = full_path.to_string_lossy().to_string();
                let exe_name = full_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| family_name.to_string());
                return Some((exe_name, full_str, pkg_dir));
            }
        }
    }

    Some((family_name.to_string(), String::new(), pkg_dir))
}

/// Resolve the real UWP `(process_name, process_path)` hosted by an `ApplicationFrameHost.exe`
/// window, working both when normal (via child `CoreWindow` PID) and when minimized
/// (via `PKEY_AppUserModel_ID` on the `ApplicationFrameWindow`).
pub(crate) fn resolve_uwp_window_process(
    hwnd: HWND,
    frame_host_pid: u32,
) -> Option<(String, String)> {
    if let Some(real_path) = get_real_uwp_process_path(hwnd, frame_host_pid) {
        let real_name = std::path::Path::new(&real_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !real_name.is_empty() && !real_name.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
            return Some((real_name, real_path));
        }
    }

    if let Some(aumid) = get_window_aumid(hwnd) {
        if let Some((exe_name, exe_path, _)) = resolve_uwp_app_from_aumid(&aumid) {
            return Some((exe_name, exe_path));
        }
    }

    None
}

fn get_uwp_package_dir_for_window(hwnd: HWND) -> Option<std::path::PathBuf> {
    let pid_opt = get_uwp_process_id(hwnd).or_else(|| {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid != 0 {
            Some(pid)
        } else {
            None
        }
    });

    if let Some(pid) = pid_opt {
        if let Some(package_name) = get_package_name_for_pid(pid) {
            if let Some(dir) = get_package_install_path(&package_name) {
                return Some(dir);
            }
        }
    }

    if let Some(aumid) = get_window_aumid(hwnd) {
        let family_name = aumid.split('!').next().unwrap_or("").trim();
        if !family_name.is_empty() {
            if let Some(dir) = get_package_install_path_by_family(family_name) {
                return Some(dir);
            }
        }
    }

    None
}

fn get_uwp_icon_base64(hwnd: HWND) -> Option<String> {
    let package_dir = get_uwp_package_dir_for_window(hwnd)?;
    let manifest_path = package_dir.join("AppxManifest.xml");
    let logo_paths = parse_logo_paths_from_manifest(&manifest_path);

    let mut best: Option<std::path::PathBuf> = None;
    let mut best_len = 0u64;
    for logo_relative in &logo_paths {
        if let Some(path) = find_best_logo_file(&package_dir, logo_relative) {
            if let Ok(meta) = std::fs::metadata(&path) {
                let len = meta.len();
                if len > best_len {
                    best_len = len;
                    best = Some(path);
                }
            }
        }
    }

    if let Some(logo_file) = best {
        if let Ok(png_bytes) = std::fs::read(&logo_file) {
            return Some(format!(
                "data:image/png;base64,{}",
                base64_encode(&png_bytes)
            ));
        }
    }
    None
}

unsafe extern "system" fn enum_child_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let target_pid = &mut *(lparam.0 as *mut u32);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid > 0 && pid != *target_pid {
        *target_pid = pid;
        return FALSE;
    }
    TRUE
}

fn get_real_uwp_process_path(hwnd: HWND, frame_host_pid: u32) -> Option<String> {
    unsafe {
        let mut real_pid = frame_host_pid;
        let _ = EnumChildWindows(
            hwnd,
            Some(enum_child_windows_callback),
            LPARAM(&mut real_pid as *mut u32 as isize),
        );

        if real_pid != frame_host_pid && real_pid > 0 {
            if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, real_pid) {
                let mut buf = [0u16; 260];
                let mut size = buf.len() as u32;
                let _ = QueryFullProcessImageNameW(
                    proc,
                    PROCESS_NAME_FORMAT(0),
                    PWSTR(buf.as_mut_ptr()),
                    &mut size,
                );
                let _ = CloseHandle(proc);
                return Some(String::from_utf16_lossy(&buf[..size as usize]));
            }
        }
    }
    None
}

unsafe extern "system" fn enum_all_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let windows = &mut *(lparam.0 as *mut Vec<(HWND, String, String, String)>);

    if !IsWindowVisible(hwnd).as_bool() {
        return TRUE;
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
    if ex_style & (WS_EX_TOOLWINDOW.0 as i32) != 0 || is_excluded_window_class(hwnd) {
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

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let mut process_path = String::new();
    let mut process_name = String::new();
    if pid > 0 {
        if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut buf = [0u16; 260];
            let mut size = buf.len() as u32;
            let _ = QueryFullProcessImageNameW(
                proc,
                PROCESS_NAME_FORMAT(0),
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            );
            let _ = CloseHandle(proc);
            process_path = String::from_utf16_lossy(&buf[..size as usize]);
            process_name = std::path::Path::new(&process_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();

            if process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
                if let Some((real_name, real_path)) = resolve_uwp_window_process(hwnd, pid) {
                    process_name = real_name;
                    process_path = real_path;
                }
            }
        }
    }

    windows.push((hwnd, title, process_name, process_path));
    TRUE
}

/// Pure predicate deciding whether a DWM-cloaked window should be skipped from the
/// per-desktop taskbar icon list.
/// - Minimized windows are always kept (even if cloaked on another desktop or UWP frame).
/// - App-cloaked windows (`DWM_CLOAKED_APP = 0x1`, e.g. pre-warmed background UWP frames)
///   are skipped when not minimized.
/// - Any cloaked, non-minimized window on the *current* desktop is invisible to the user
///   and skipped, whereas shell-cloaked (`DWM_CLOAKED_SHELL = 0x2`) windows on *other*
///   virtual desktops are kept because Windows cloaks inactive virtual desktops.
pub fn should_skip_cloaked_desktop_app(
    cloak_flags: u32,
    is_minimized: bool,
    on_current_desktop: bool,
) -> bool {
    if is_minimized || cloak_flags == 0 {
        return false;
    }
    if (cloak_flags & 0x1) != 0 {
        return true;
    }
    on_current_desktop
}

/// Returns true if a window should always be hidden from the per-desktop icon list.
/// User-configured `exclude_processes` and `exclude_titles` only apply to auto-tiling
/// and must not hide windows from the per-desktop taskbar icon list.
pub fn is_desktop_app_list_excluded(process_name: &str, title: &str) -> bool {
    process_name.eq_ignore_ascii_case("tile_wm.exe")
        || process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe")
        || title.contains("PopupHost")
}

pub fn get_all_desktops_apps() -> std::collections::HashMap<i32, Vec<DesktopApp>> {
    let mut map: std::collections::HashMap<i32, Vec<DesktopApp>> = std::collections::HashMap::new();
    let current_desktop = get_current_desktop_number();

    let mut windows: Vec<(HWND, String, String, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(enum_all_windows_callback),
            LPARAM(&mut windows as *mut Vec<(HWND, String, String, String)> as isize),
        );
    }

    for (hwnd, title, process_name, process_path) in windows {
        if is_desktop_app_list_excluded(&process_name, &title) {
            continue;
        }

        let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
        let mut cloak_flags: u32 = 0;
        unsafe {
            let _ = DwmGetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
                &mut cloak_flags as *mut u32 as *mut std::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }

        if let Ok(desktop) = winvd::get_desktop_by_window(hwnd) {
            if let Ok(desktop_idx) = desktop.get_index() {
                let desktop_num = (desktop_idx + 1) as i32;
                let on_current = current_desktop == Some(desktop_num);
                if should_skip_cloaked_desktop_app(cloak_flags, is_minimized, on_current) {
                    continue;
                }

                let apps = map.entry(desktop_num).or_default();
                if !apps.iter().any(|app| app.hwnd == hwnd.0 as isize) {
                    // 1. UWP公式PNGアイコンの取得を最優先で試みる
                    //    UWP ロゴは余白多めの PNG なので、フラグで JS 側に区別を伝える
                    let (uwp_b64_opt, is_uwp) = match get_uwp_icon_base64(hwnd) {
                        Some(b64) => (Some(b64), true),
                        None => (None, false),
                    };
                    let mut icon_base64 = uwp_b64_opt;

                    // 2. 失敗した場合は通常のウィンドウアイコンを試みる
                    if icon_base64.is_none() {
                        if let Some(hicon) = get_window_icon(hwnd) {
                            icon_base64 = hicon_to_bmp_base64(hicon);
                        }
                    }

                    // 3. それでもダメならプロセスの実行パスから
                    if icon_base64.is_none() && !process_path.is_empty() {
                        if let Some(hicon) = get_process_icon(&process_path) {
                            icon_base64 = hicon_to_bmp_base64(hicon);
                            unsafe {
                                let _ = DestroyIcon(hicon);
                            }
                        }
                    }

                    let is_topmost = unsafe {
                        (GetWindowLongW(hwnd, GWL_EXSTYLE) & (WS_EX_TOPMOST.0 as i32)) != 0
                    };

                    apps.push(DesktopApp {
                        hwnd: hwnd.0 as isize,
                        process_name: process_name.clone(),
                        process_path: process_path.clone(),
                        icon_base64,
                        is_uwp,
                        is_minimized,
                        is_topmost,
                    });
                }
            }
        }
    }
    map
}

/// Extract a data-URI icon for a single window HWND (UWP PNG, window HICON, or process exe icon).
pub fn get_hwnd_icon_base64(hwnd_raw: isize) -> Option<String> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    if let Some(b64) = get_uwp_icon_base64(hwnd) {
        return Some(b64);
    }
    if let Some(hicon) = get_window_icon(hwnd) {
        if let Some(b64) = hicon_to_bmp_base64(hicon) {
            return Some(b64);
        }
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid > 0 {
            if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut buf = [0u16; 260];
                let mut size = buf.len() as u32;
                let _ = QueryFullProcessImageNameW(
                    proc,
                    PROCESS_NAME_FORMAT(0),
                    PWSTR(buf.as_mut_ptr()),
                    &mut size,
                );
                let _ = CloseHandle(proc);
                let path = String::from_utf16_lossy(&buf[..size as usize]);
                if !path.is_empty() {
                    if let Some(hicon) = get_process_icon(&path) {
                        let b64 = hicon_to_bmp_base64(hicon);
                        let _ = DestroyIcon(hicon);
                        return b64;
                    }
                }
            }
        }
    }
    None
}

/// Extract an owned Win32 `HICON` (caller must destroy with `DestroyIcon`) for `hwnd_raw`.
pub fn get_hwnd_hicon_owned(hwnd_raw: isize) -> Option<isize> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        if let Some(hicon) = get_window_icon(hwnd) {
            if let Ok(copied) = CopyIcon(hicon) {
                if !copied.is_invalid() {
                    return Some(copied.0 as isize);
                }
            }
        }
        let mut pid = get_uwp_process_id(hwnd).unwrap_or(0);
        if pid == 0 {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid > 0 {
            if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut buf = [0u16; 260];
                let mut size = buf.len() as u32;
                let _ = QueryFullProcessImageNameW(
                    proc,
                    PROCESS_NAME_FORMAT(0),
                    PWSTR(buf.as_mut_ptr()),
                    &mut size,
                );
                let _ = CloseHandle(proc);
                let path = String::from_utf16_lossy(&buf[..size as usize]);
                if !path.is_empty() {
                    if let Some(hicon) = get_process_icon(&path) {
                        if !hicon.is_invalid() {
                            return Some(hicon.0 as isize);
                        }
                    }
                }
            }
        }
    }
    None
}

#[derive(serde::Serialize, Clone)]
pub struct ThumbnailData {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

/// 現在のプライマリディスプレイの画面キャプチャを、指定した幅に縮小してRGBAピクセルデータとして取得する。
pub fn capture_screen_thumbnail(target_width: i32) -> Result<ThumbnailData, String> {
    unsafe {
        let hwnd = HWND(std::ptr::null_mut());
        let hdc_screen = GetDC(hwnd);
        if hdc_screen.is_invalid() {
            return Err("Failed to get screen DC".to_string());
        }

        let width = GetSystemMetrics(SM_CXSCREEN);
        let height = GetSystemMetrics(SM_CYSCREEN);

        if width <= 0 || height <= 0 {
            ReleaseDC(hwnd, hdc_screen);
            return Err("Invalid screen metrics".to_string());
        }

        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_invalid() {
            ReleaseDC(hwnd, hdc_screen);
            return Err("Failed to create compatible DC".to_string());
        }

        let h_bitmap = CreateCompatibleBitmap(hdc_screen, width, height);
        if h_bitmap.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(hwnd, hdc_screen);
            return Err("Failed to create compatible bitmap".to_string());
        }

        let h_old = SelectObject(hdc_mem, h_bitmap);

        let success = BitBlt(hdc_mem, 0, 0, width, height, hdc_screen, 0, 0, SRCCOPY);

        if success.is_err() {
            SelectObject(hdc_mem, h_old);
            let _ = DeleteObject(h_bitmap);
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(hwnd, hdc_screen);
            return Err("BitBlt failed".to_string());
        }

        // ビットマップのピクセルデータを取得する (32bit BGRA)
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // 上から下のビットマップ
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0, // BI_RGB
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default(); 1],
        };

        let mut buf: Vec<u8> = vec![0; (width * height * 4) as usize];

        let lines = GetDIBits(
            hdc_screen,
            h_bitmap,
            0,
            height as u32,
            Some(buf.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        // クリーンアップ
        SelectObject(hdc_mem, h_old);
        let _ = DeleteObject(h_bitmap);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(hwnd, hdc_screen);

        if lines == 0 {
            return Err("GetDIBits failed".to_string());
        }

        // アスペクト比を維持して高さを決定する
        let target_height = (target_width * height) / width;

        // リサイズと BGRA -> RGBA 変換を同時に行う
        let mut dst_rgba = vec![0u8; (target_width * target_height * 4) as usize];
        for y in 0..target_height {
            let src_y = (y * height) / target_height;
            for x in 0..target_width {
                let src_x = (x * width) / target_width;
                let src_idx = ((src_y * width + src_x) * 4) as usize;
                let dst_idx = ((y * target_width + x) * 4) as usize;

                if src_idx + 3 < buf.len() {
                    // BGRA から RGBA へ変換
                    dst_rgba[dst_idx] = buf[src_idx + 2]; // R
                    dst_rgba[dst_idx + 1] = buf[src_idx + 1]; // G
                    dst_rgba[dst_idx + 2] = buf[src_idx]; // B
                    dst_rgba[dst_idx + 3] = buf[src_idx + 3]; // A
                }
            }
        }

        Ok(ThumbnailData {
            width: target_width,
            height: target_height,
            rgba: dst_rgba,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_app_list_only_excludes_internal_hosts_not_user_excludes() {
        assert!(is_desktop_app_list_excluded("tile_wm.exe", "tile_wm"));
        assert!(is_desktop_app_list_excluded("TILE_WM.EXE", "tile_wm"));
        assert!(is_desktop_app_list_excluded(
            "ApplicationFrameHost.exe",
            "Settings"
        ));
        assert!(is_desktop_app_list_excluded(
            "ShellExperienceHost.exe",
            "PopupHost"
        ));

        // Windows matching user exclude_processes / exclude_titles must still appear
        assert!(!is_desktop_app_list_excluded(
            "AutoHotkeyUX.exe",
            "My Script"
        ));
        assert!(!is_desktop_app_list_excluded(
            "explorer.exe",
            "foo.txt のプロパティ"
        ));
        assert!(!is_desktop_app_list_excluded("charmap.exe", "文字コード表"));
    }

    #[test]
    fn should_skip_cloaked_desktop_app_handles_minimized_prewarmed_and_other_desktops() {
        // Uncloaked normal window -> keep
        assert!(!should_skip_cloaked_desktop_app(0, false, true));
        assert!(!should_skip_cloaked_desktop_app(0, false, false));

        // Minimized windows (even if cloaked on current or other desktop) -> keep
        assert!(!should_skip_cloaked_desktop_app(0, true, true));
        assert!(!should_skip_cloaked_desktop_app(2, true, true));
        assert!(!should_skip_cloaked_desktop_app(2, true, false));
        assert!(!should_skip_cloaked_desktop_app(1, true, true));

        // App-cloaked (DWM_CLOAKED_APP = 1) non-minimized window (pre-warmed UWP) -> skip
        assert!(should_skip_cloaked_desktop_app(1, false, true));
        assert!(should_skip_cloaked_desktop_app(1, false, false));
        assert!(should_skip_cloaked_desktop_app(3, false, false));

        // Shell-cloaked (DWM_CLOAKED_SHELL = 2) non-minimized:
        // - on current desktop (hidden ghost) -> skip
        // - on other virtual desktop (normal window on inactive desktop) -> keep
        assert!(should_skip_cloaked_desktop_app(2, false, true));
        assert!(!should_skip_cloaked_desktop_app(2, false, false));
    }

    #[test]
    fn resolves_windows_settings_uwp_app_from_aumid() {
        let aumid =
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
        let Some((exe_name, exe_path, pkg_dir)) = resolve_uwp_app_from_aumid(aumid) else {
            return;
        };
        assert!(exe_name.eq_ignore_ascii_case("SystemSettings.exe"));
        assert!(exe_path
            .to_ascii_lowercase()
            .ends_with("systemsettings.exe"));
        assert!(pkg_dir.join("AppxManifest.xml").is_file());
    }

    #[test]
    #[ignore]
    fn live_windows_settings_minimize_and_restore_roundtrip() {
        // Find any currently open Windows Settings window via get_all_desktops_apps()
        let before = get_all_desktops_apps();
        let found = before.iter().find_map(|(&desk, apps)| {
            apps.iter()
                .find(|a| a.process_name.eq_ignore_ascii_case("SystemSettings.exe"))
                .cloned()
                .map(|a| (desk, a))
        });
        let Some((desk, app_before)) = found else {
            println!("SystemSettings.exe not currently open; skipping live check");
            return;
        };
        let hwnd = HWND(app_before.hwnd as *mut std::ffi::c_void);
        println!(
            "BEFORE: desk={} hwnd=0x{:X} name={} path={} is_uwp={} is_min={} icon_len={:?}",
            desk,
            app_before.hwnd,
            app_before.process_name,
            app_before.process_path,
            app_before.is_uwp,
            app_before.is_minimized,
            app_before.icon_base64.as_ref().map(|s| s.len())
        );

        // Ensure it starts restored & active so we test active->minimize->restore
        if unsafe { IsIconic(hwnd).as_bool() } {
            crate::commands::focus_window(app_before.hwnd);
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        unsafe {
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        }
        std::thread::sleep(std::time::Duration::from_millis(250));

        // 1. Click icon while active -> must minimize
        crate::commands::focus_window(app_before.hwnd);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(
            unsafe { IsIconic(hwnd).as_bool() },
            "Settings window should be minimized after clicking active icon"
        );

        // 2. Poll get_all_desktops_apps() while minimized -> must keep EXACT SAME ApplicationFrameWindow HWND!
        let during = get_all_desktops_apps();
        let minimized_entries: Vec<&DesktopApp> = during
            .values()
            .flat_map(|v| v.iter())
            .filter(|a| a.process_name.eq_ignore_ascii_case("SystemSettings.exe"))
            .collect();
        println!("DURING MINIMIZED: entries={}", minimized_entries.len());
        for e in &minimized_entries {
            println!(
                "  entry hwnd=0x{:X} is_min={} is_uwp={} icon_some={}",
                e.hwnd,
                e.is_minimized,
                e.is_uwp,
                e.icon_base64.is_some()
            );
        }
        assert_eq!(minimized_entries.len(), 1);
        assert_eq!(minimized_entries[0].hwnd, app_before.hwnd);
        assert!(minimized_entries[0].is_minimized);
        assert!(minimized_entries[0].is_uwp);
        assert!(minimized_entries[0].icon_base64.is_some());

        // 3. Click icon while minimized (using the HWND returned by get_all_desktops_apps()) -> must restore!
        crate::commands::focus_window(minimized_entries[0].hwnd);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(
            unsafe { !IsIconic(hwnd).as_bool() },
            "Settings window must be restored (non-iconic) after clicking minimized icon"
        );

        let after = get_all_desktops_apps();
        let restored_entry = after
            .values()
            .flat_map(|v| v.iter())
            .find(|a| a.hwnd == app_before.hwnd)
            .expect("Restored Settings window still in desktop apps");
        assert!(!restored_entry.is_minimized);
        println!(
            "AFTER RESTORE: hwnd=0x{:X} is_min={}",
            restored_entry.hwnd, restored_entry.is_minimized
        );
    }
}
