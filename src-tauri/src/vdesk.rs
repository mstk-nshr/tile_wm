//! Virtual desktop abstraction that works on Windows 11 21H2 as well as newer builds.
//!
//! `winvd` relies on undocumented COM interfaces whose vtables differ per Windows build
//! (0.0.49 targets 24H2+). When it fails (or panics) we fall back to:
//!   * registry (VirtualDesktopIDs / CurrentVirtualDesktop) for desktop list / current desktop
//!   * documented `IVirtualDesktopManager` for window -> desktop lookup
//!   * Ctrl+Win+Left/Right key injection for switching desktops

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU8, Ordering};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

/// 0 = not yet detected, 1 = winvd usable, 2 = unsupported OS (e.g. Windows 11 21H2).
static WINVD_STATE: AtomicU8 = AtomicU8::new(0);

/// Windows build number from HKLM\...\CurrentVersion\CurrentBuildNumber.
fn windows_build() -> Option<u32> {
    unsafe {
        let mut key = HKEY::default();
        let path: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\0"
            .encode_utf16()
            .collect();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr()), 0, KEY_READ, &mut key).is_err()
        {
            return None;
        }
        let name: Vec<u16> = "CurrentBuildNumber\0".encode_utf16().collect();
        let mut buf = [0u16; 32];
        let mut size = (buf.len() * 2) as u32;
        let mut vt = REG_VALUE_TYPE::default();
        let r = RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut vt),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        if r.is_err() {
            return None;
        }
        let len = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().parse().ok()
    }
}

/// winvd 0.0.49 supports Windows 11 22H2 (22621) and newer; 21H2 (22000) is unsupported.
fn winvd_supported() -> bool {
    match WINVD_STATE.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            let ok = windows_build().map(|b| b >= 22621).unwrap_or(true);
            WINVD_STATE.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
            ok
        }
    }
}

/// Run a winvd call; None if the OS is unsupported or the call errored/panicked
/// (per-call only: a single failure does not disable winvd).
fn try_winvd<T>(f: impl FnOnce() -> Result<T, String>) -> Option<T> {
    if !winvd_supported() {
        return None;
    }
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => Some(v),
        Ok(Err(e)) => {
            eprintln!("[tile_wm] winvd failed: {}", e);
            None
        }
        Err(_) => {
            eprintln!("[tile_wm] winvd panicked");
            None
        }
    }
}

// ───────────────────────── registry ─────────────────────────

fn read_reg_value(subkey: &str, name: &str) -> Option<Vec<u8>> {
    unsafe {
        let mut path: Vec<u16> = subkey.encode_utf16().collect();
        path.push(0);
        let mut vname: Vec<u16> = name.encode_utf16().collect();
        vname.push(0);
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return None;
        }
        let mut vt = REG_VALUE_TYPE::default();
        let mut size: u32 = 0;
        if RegQueryValueExW(key, PCWSTR(vname.as_ptr()), None, Some(&mut vt), None, Some(&mut size))
            .is_err()
        {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let r = RegQueryValueExW(
            key,
            PCWSTR(vname.as_ptr()),
            None,
            Some(&mut vt),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        if r.is_err() {
            return None;
        }
        buf.truncate(size as usize);
        if vt == REG_SZ {
            let u16s: Vec<u16> = buf
                .chunks_exact(2)
                .map(|c| u16::from_ne_bytes([c[0], c[1]]))
                .collect();
            let len = u16s.iter().position(|&x| x == 0).unwrap_or(u16s.len());
            let s = String::from_utf16_lossy(&u16s[..len]);
            return crate::desktop::parse_guid_string(&s);
        }
        Some(buf)
    }
}

/// Read a VirtualDesktops value. Newer builds keep it directly under `VirtualDesktops`,
/// Windows 11 21H2 keeps it under `SessionInfo\<session>\VirtualDesktops`.
fn read_vd_value(name: &str) -> Option<Vec<u8>> {
    const BASE: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer";
    if let Some(v) = read_reg_value(&format!("{}\\VirtualDesktops", BASE), name) {
        return Some(v);
    }
    let mut sid: u32 = 0;
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut sid);
    }
    read_reg_value(&format!("{}\\SessionInfo\\{}\\VirtualDesktops", BASE, sid), name)
}

pub fn desktop_ids() -> Vec<[u8; 16]> {
    read_vd_value("VirtualDesktopIDs")
        .map(|b| {
            b.chunks_exact(16)
                .map(|c| {
                    let mut a = [0u8; 16];
                    a.copy_from_slice(c);
                    a
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 1-based current desktop number from the registry.
pub fn registry_current_number() -> Option<i32> {
    let cur = read_vd_value("CurrentVirtualDesktop")?;
    if cur.len() != 16 {
        return None;
    }
    desktop_ids()
        .iter()
        .position(|id| id.as_slice() == cur.as_slice())
        .map(|i| (i + 1) as i32)
}

pub fn registry_desktop_count() -> Option<i32> {
    let n = desktop_ids().len();
    if n == 0 {
        None
    } else {
        Some(n as i32)
    }
}

fn guid_from_bytes(b: &[u8; 16]) -> GUID {
    GUID {
        data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        data2: u16::from_le_bytes([b[4], b[5]]),
        data3: u16::from_le_bytes([b[6], b[7]]),
        data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]],
    }
}

fn guid_to_bytes(g: &GUID) -> [u8; 16] {
    let mut o = [0u8; 16];
    o[0..4].copy_from_slice(&g.data1.to_le_bytes());
    o[4..6].copy_from_slice(&g.data2.to_le_bytes());
    o[6..8].copy_from_slice(&g.data3.to_le_bytes());
    o[8..16].copy_from_slice(&g.data4);
    o
}

// ───────────────────────── IVirtualDesktopManager ─────────────────────────

fn manager() -> Option<IVirtualDesktopManager> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok()
    }
}

// ───────────────────────── public API (0-based indices) ─────────────────────────

/// Index (0-based) of the desktop that owns `hwnd`.
pub fn window_desktop_index(hwnd: HWND) -> Option<usize> {
    if let Some(i) = try_winvd(|| {
        let d = winvd::get_desktop_by_window(hwnd).map_err(|e| format!("{:?}", e))?;
        d.get_index().map_err(|e| format!("{:?}", e))
    }) {
        return Some(i as usize);
    }
    let id = unsafe { manager()?.GetWindowDesktopId(hwnd).ok()? };
    let bytes = guid_to_bytes(&id);
    desktop_ids().iter().position(|d| *d == bytes)
}

/// Whether `hwnd` is on the current desktop (None if unknown).
pub fn is_window_on_current(hwnd: HWND) -> Option<bool> {
    if let Some(b) = try_winvd(|| {
        winvd::is_window_on_current_desktop(hwnd).map_err(|e| format!("{:?}", e))
    }) {
        return Some(b);
    }
    unsafe {
        manager()?
            .IsWindowOnCurrentVirtualDesktop(hwnd)
            .ok()
            .map(|b| b.as_bool())
    }
}

/// 0-based current desktop index and desktop count.
pub fn current_and_count() -> Option<(usize, usize)> {
    if let Some(v) = try_winvd(|| {
        let ds = winvd::get_desktops().map_err(|e| format!("{:?}", e))?;
        let cur = winvd::get_current_desktop().map_err(|e| format!("{:?}", e))?;
        let idx = ds.iter().position(|d| *d == cur).ok_or("current not found")?;
        Ok((idx, ds.len()))
    }) {
        return Some(v);
    }
    let cur = registry_current_number()? as usize - 1;
    Some((cur, desktop_ids().len()))
}

fn press(vk: VIRTUAL_KEY, up: bool, extended: bool) {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    unsafe { keybd_event(vk.0 as u8, 0, flags, 0) };
}

/// Switch to desktop `target` (0-based).
pub fn switch_to(target: usize) -> Result<(), String> {
    if try_winvd(|| {
        let ds = winvd::get_desktops().map_err(|e| format!("{:?}", e))?;
        let d = ds.get(target).ok_or("index out of bounds")?;
        winvd::switch_desktop(*d).map_err(|e| format!("{:?}", e))
    })
    .is_some()
    {
        return Ok(());
    }
    let (cur, count) = registry_current_number()
        .map(|c| (c as usize - 1, desktop_ids().len()))
        .ok_or("cannot determine current desktop")?;
    if target >= count {
        return Err(format!("index {} out of bounds", target));
    }
    if target == cur {
        return Ok(());
    }
    let (vk, steps) = if target > cur {
        (VK_RIGHT, target - cur)
    } else {
        (VK_LEFT, cur - target)
    };
    for _ in 0..steps {
        press(VK_LWIN, false, false);
        press(VK_CONTROL, false, false);
        press(vk, false, true);
        press(vk, true, true);
        press(VK_CONTROL, true, false);
        press(VK_LWIN, true, false);
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    Ok(())
}

/// Move `hwnd` to desktop `target` (0-based).
pub fn move_window_to(hwnd: HWND, target: usize) -> Result<(), String> {
    if try_winvd(|| {
        let ds = winvd::get_desktops().map_err(|e| format!("{:?}", e))?;
        let d = ds.get(target).ok_or("index out of bounds")?;
        winvd::move_window_to_desktop(*d, &hwnd).map_err(|e| format!("{:?}", e))
    })
    .is_some()
    {
        return Ok(());
    }
    let ids = desktop_ids();
    let id = ids.get(target).ok_or("index out of bounds")?;
    // Documented API: only works for windows owned by this process on pre-24H2 builds.
    unsafe {
        manager()
            .ok_or("IVirtualDesktopManager unavailable")?
            .MoveWindowToDesktop(hwnd, &guid_from_bytes(id))
            .map_err(|e| format!("MoveWindowToDesktop: {:?}", e))
    }
}
