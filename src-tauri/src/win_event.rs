use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::Manager;
use windows::Win32::Foundation::{BOOL, FALSE, HWND, LPARAM, POINT, RECT, TRUE, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::commands;
use crate::desktop;
use crate::tiling;

/// Global AppHandle for the win-event thread.
static APP_HANDLE: OnceLock<Mutex<tauri::AppHandle>> = OnceLock::new();

/// Global AppHandle for the drag-and-drop WinEvent hook thread.
static DRAG_APP_HANDLE: OnceLock<Mutex<tauri::AppHandle>> = OnceLock::new();

const HT_CAPTION: usize = 2;
const HT_RESIZE_MIN: usize = 10; // HTLEFT
const HT_RESIZE_MAX: usize = 17; // HTBOTTOMRIGHT

#[derive(Debug, Clone)]
struct DragSession {
    hwnd: isize,
    start_rect: (i32, i32, i32, i32),
    start_cursor: (i32, i32),
    start_ht: Option<usize>,
    started_at: Instant,
}

static ACTIVE_DRAG: Mutex<Option<DragSession>> = Mutex::new(None);

/// Entry point: install the window-creation monitor.
/// Spawns a background thread that polls EnumWindows and automatically
/// applies tiling when windows are added or removed while a tiling mode
/// (2/3/4Win) is active.
pub fn listen_window_events(app_handle: tauri::AppHandle) {
    let _ = APP_HANDLE.set(Mutex::new(app_handle.clone()));

    std::thread::spawn(move || {
        run_poll_loop();
    });
}

fn run_poll_loop() {
    let mut known_hwnds: HashSet<isize> = HashSet::new();
    let mut last_desktop: Option<i32> = None;
    let mut pending_added: Vec<isize> = Vec::new();
    let mut last_change: Option<Instant> = None;
    let poll_interval = Duration::from_millis(500);
    // Wait this long after the last change before applying tiling
    // (debounce: avoids reacting to transient intermediate window states)
    let settle_time = Duration::from_millis(600);

    // Initial snapshot — don't tile existing windows on startup
    if let Some(guard) = APP_HANDLE.get() {
        let app_handle = guard.lock().unwrap().clone();
        let state = app_handle.state::<crate::AppState>();
        last_desktop = Some(*state.current_desktop.lock().unwrap());
        if let Some(current) = snapshot_hwnds(&state) {
            known_hwnds = current;
        }
    }

    loop {
        std::thread::sleep(poll_interval);

        let guard = match APP_HANDLE.get() {
            Some(g) => g.lock().unwrap(),
            None => continue,
        };
        let app_handle = guard.clone();
        drop(guard);

        // Check if we are in a tiling mode
        let state = app_handle.state::<crate::AppState>();
        let desktop = *state.current_desktop.lock().unwrap();
        let desktop_changed = last_desktop != Some(desktop);
        last_desktop = Some(desktop);

        let mode = state
            .tiling_modes
            .lock()
            .unwrap()
            .get(&desktop)
            .copied()
            .unwrap_or(tiling::TilingMode::Free);

        if mode == tiling::TilingMode::Free {
            // In Float mode, just keep the snapshot up to date
            if let Some(current) = snapshot_hwnds(&state) {
                known_hwnds = current;
            }
            pending_added.clear();
            last_change = None;
            continue;
        }

        // Take current snapshot
        let current = match snapshot_hwnds(&state) {
            Some(c) => c,
            None => continue,
        };

        if desktop_changed {
            // Switched to another virtual desktop: don't treat its existing windows as newly launched
            pending_added.clear();
        }

        // Detect changes
        let added: Vec<_> = current.difference(&known_hwnds).copied().collect();
        let removed: Vec<_> = known_hwnds.difference(&current).copied().collect();

        if !added.is_empty() || !removed.is_empty() {
            if !added.is_empty() {
                println!(
                    "[tile_wm] win_event: {} new window(s) detected, scheduling tile",
                    added.len()
                );
                if !desktop_changed {
                    for &h in &added {
                        if !pending_added.contains(&h) {
                            pending_added.push(h);
                        }
                    }
                }
            }
            if !removed.is_empty() {
                println!(
                    "[tile_wm] win_event: {} window(s) removed, scheduling tile",
                    removed.len()
                );
                pending_added.retain(|h| current.contains(h));
            }
            known_hwnds = current;
            last_change = Some(Instant::now());
        }

        // Apply tiling after the settle period (defer while user is dragging a window)
        if let Some(changed_at) = last_change {
            if changed_at.elapsed() >= settle_time && !is_drag_in_progress(&state) {
                let fg_hwnd = unsafe { GetForegroundWindow().0 as isize };
                let focus_target =
                    select_newly_added_target(&pending_added, &known_hwnds, fg_hwnd);
                println!(
                    "[tile_wm] win_event: applying tiling (mode={:?}, focus_target={:?})",
                    mode, focus_target
                );
                commands::apply_tiling_internal_with_focus(&app_handle, focus_target);
                pending_added.clear();
                last_change = None;
            }
        }
    }
}

/// Pure helper: choose which newly added window should be activated/focused when tiling settles.
/// Prefers the current foreground window if it is among the newly added windows, otherwise
/// picks the most recently added window that is still present.
pub fn select_newly_added_target(
    pending_added: &[isize],
    current_hwnds: &HashSet<isize>,
    foreground_hwnd: isize,
) -> Option<isize> {
    if pending_added.contains(&foreground_hwnd) && current_hwnds.contains(&foreground_hwnd) {
        return Some(foreground_hwnd);
    }
    pending_added
        .iter()
        .rev()
        .copied()
        .find(|h| current_hwnds.contains(h))
}

fn is_drag_in_progress(state: &crate::AppState) -> bool {
    if crate::spacing_resize::is_dragging() {
        return true;
    }
    if !state.is_dragging.load(Ordering::Relaxed) {
        return false;
    }
    if let Ok(mut guard) = ACTIVE_DRAG.lock() {
        if let Some(ref s) = *guard {
            if s.started_at.elapsed() > Duration::from_secs(30) {
                *guard = None;
                state.is_dragging.store(false, Ordering::Relaxed);
                return false;
            }
            return true;
        }
    }
    state.is_dragging.store(false, Ordering::Relaxed);
    false
}

/// Take a snapshot of all HWNDs that are eligible for tiling
/// (exact same filtering as apply_tiling_internal so transient popups /
/// topmost overlays / excluded windows do not trigger spurious re-tilings).
fn snapshot_hwnds(state: &crate::AppState) -> Option<HashSet<isize>> {
    let config = state.config.lock().unwrap().clone();
    let exclude_titles = config.effective_exclude_titles();
    let windows = desktop::get_visible_windows();
    let hwnds: HashSet<isize> = windows
        .into_iter()
        .filter(|w| commands::is_tileable_window(w, &config, &exclude_titles))
        .map(|w| w.hwnd)
        .collect();
    Some(hwnds)
}

/// Monitor foreground window maximize/restore events and adjust tile_wm's
/// z-order accordingly. When any window is maximized, tile_wm removes its
/// topmost style and places itself below the maximized window so it stays
/// hidden. When the maximized window is restored, tile_wm regains topmost.
pub fn listen_maximize_events(app_handle: tauri::AppHandle) {
    // Get tile_wm main window HWND
    let tile_hwnd = match app_handle.get_webview_window("main") {
        Some(w) => match w.hwnd() {
            Ok(h) => HWND(h.0),
            Err(_) => {
                eprintln!("[tile_wm] listen_maximize_events: failed to get main window HWND");
                return;
            }
        },
        None => {
            eprintln!("[tile_wm] listen_maximize_events: main window not found");
            return;
        }
    };

    // Get menu window HWND (optional, for exclusion)
    let menu_hwnd = app_handle
        .get_webview_window("menu")
        .and_then(|w| w.hwnd().ok())
        .map(|h| HWND(h.0));

    let mut was_lowered = false;
    // Track the HWND that caused the lowering so we can detect if it's still maximized/fullscreen
    let mut maximized_hwnd: Option<HWND> = None;
    let poll_interval = Duration::from_millis(300);

    println!("[tile_wm] listen_maximize_events: started");

    loop {
        std::thread::sleep(poll_interval);

        // Keep stack tab-bar titles in sync when app windows update their title text
        crate::stack_bar::refresh_stack_titles(&app_handle);

        let stack_bar_hwnd = app_handle
            .get_webview_window("stack_bar")
            .and_then(|w| w.hwnd().ok())
            .map(|h| HWND(h.0));

        unsafe {
            // Keep tile_wm windows above the Windows taskbar (which is also
            // topmost and re-raises itself when activated).
            if !was_lowered {
                keep_above_taskbar(tile_hwnd);
                if let Some(sb) = stack_bar_hwnd {
                    if IsWindowVisible(sb).as_bool() {
                        keep_above_taskbar(sb);
                    }
                }
            }

            let foreground = GetForegroundWindow();

            // Skip if invalid (no foreground window / desktop focused)
            if foreground.is_invalid() {
                // Desktop has focus: check if any window is still maximized/fullscreen
                if was_lowered && !any_maximized_window_exists(tile_hwnd, menu_hwnd, stack_bar_hwnd) {
                    restore_topmost(tile_hwnd, stack_bar_hwnd, &mut was_lowered, &mut maximized_hwnd);
                }
                continue;
            }

            // Skip tile_wm own windows (main window, menu, or stack_bar)
            if foreground == tile_hwnd
                || menu_hwnd == Some(foreground)
                || stack_bar_hwnd == Some(foreground)
            {
                continue;
            }

            // Keep stack tab-bar active highlight in sync if user switched via Alt+Tab/taskbar
            crate::stack_bar::notify_foreground_changed(&app_handle, foreground.0 as isize);

            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..WINDOWPLACEMENT::default()
            };

            let is_max_or_fs = if is_shell_window(foreground) {
                false
            } else if GetWindowPlacement(foreground, &mut placement).is_ok() {
                placement.showCmd == SW_SHOWMAXIMIZED.0 as u32 || is_window_fullscreen(foreground)
            } else {
                is_window_fullscreen(foreground)
            };

            if is_max_or_fs {
                // Foreground window is maximized or fullscreen — lower tile_wm & stack_bar
                if !was_lowered || maximized_hwnd != Some(foreground) {
                    was_lowered = true;
                    maximized_hwnd = Some(foreground);
                    lower_tile_wm(tile_hwnd, stack_bar_hwnd, foreground);
                }
            } else if was_lowered {
                // Foreground window is no longer maximized/fullscreen, but another
                // window might still be — scan all windows before restoring
                if !any_maximized_window_exists(tile_hwnd, menu_hwnd, stack_bar_hwnd) {
                    restore_topmost(tile_hwnd, stack_bar_hwnd, &mut was_lowered, &mut maximized_hwnd);
                }
            }
        }
    }
}

/// If a Windows taskbar window sits above `hwnd` in the z-order, re-assert HWND_TOPMOST.
unsafe fn keep_above_taskbar(hwnd: HWND) {
    let mut cur = GetWindow(hwnd, GW_HWNDPREV).unwrap_or_default();
    let mut guard = 0;
    while !cur.is_invalid() && guard < 512 {
        let mut buf = [0u16; 32];
        let n = GetClassNameW(cur, &mut buf) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        if class == "Shell_TrayWnd" || class == "Shell_SecondaryTrayWnd" {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            return;
        }
        cur = GetWindow(cur, GW_HWNDPREV).unwrap_or_default();
        guard += 1;
    }
}

/// Desktop / taskbar shell windows are never "maximized" apps even though they cover the monitor.
unsafe fn is_shell_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut buf) as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

/// Helper function to check if a window is fullscreen (occupies the entire monitor).
unsafe fn is_window_fullscreen(hwnd: HWND) -> bool {
    if is_shell_window(hwnd) {
        return false;
    }
    let mut rect = windows::Win32::Foundation::RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return false;
    }

    let monitor = windows::Win32::Graphics::Gdi::MonitorFromWindow(
        hwnd,
        windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
    );
    if monitor.is_invalid() {
        return false;
    }

    let mut monitor_info = windows::Win32::Graphics::Gdi::MONITORINFO {
        cbSize: std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32,
        ..Default::default()
    };

    if windows::Win32::Graphics::Gdi::GetMonitorInfoW(monitor, &mut monitor_info).as_bool() {
        rect.left <= monitor_info.rcMonitor.left
            && rect.top <= monitor_info.rcMonitor.top
            && rect.right >= monitor_info.rcMonitor.right
            && rect.bottom >= monitor_info.rcMonitor.bottom
    } else {
        false
    }
}

/// Remove tile_wm's topmost style and place it below the maximized window
/// in the z-order so the maximized window covers it.
unsafe fn lower_tile_wm(tile_hwnd: HWND, stack_bar_hwnd: Option<HWND>, maximized: HWND) {
    // Step 1: Remove WS_EX_TOPMOST style so the window behaves as a normal window
    let _ = SetWindowPos(
        tile_hwnd,
        HWND_NOTOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
    // Step 2: Place tile_wm directly below the maximized window in z-order
    let _ = SetWindowPos(
        tile_hwnd,
        maximized,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
    if let Some(sb) = stack_bar_hwnd {
        let _ = SetWindowPos(
            sb,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = SetWindowPos(
            sb,
            maximized,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    println!("[tile_wm] lowered behind maximized window");
}

/// Restore tile_wm to topmost position.
unsafe fn restore_topmost(
    tile_hwnd: HWND,
    stack_bar_hwnd: Option<HWND>,
    was_lowered: &mut bool,
    maximized_hwnd: &mut Option<HWND>,
) {
    let _ = SetWindowPos(
        tile_hwnd,
        HWND_TOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
    if let Some(sb) = stack_bar_hwnd {
        if IsWindowVisible(sb).as_bool() {
            let _ = SetWindowPos(
                sb,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    *was_lowered = false;
    *maximized_hwnd = None;
    println!("[tile_wm] restored to topmost");
}

/// Scan all visible top-level windows to check if any (other than tile_wm's
/// own windows) are currently maximized or fullscreen.
unsafe fn any_maximized_window_exists(
    tile_hwnd: HWND,
    menu_hwnd: Option<HWND>,
    stack_bar_hwnd: Option<HWND>,
) -> bool {
    struct Ctx {
        found: bool,
        tile_hwnd: HWND,
        menu_hwnd: Option<HWND>,
        stack_bar_hwnd: Option<HWND>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);

        // Skip tile_wm's own windows
        if hwnd == ctx.tile_hwnd {
            return TRUE;
        }
        if let Some(menu) = ctx.menu_hwnd {
            if hwnd == menu {
                return TRUE;
            }
        }
        if let Some(sb) = ctx.stack_bar_hwnd {
            if hwnd == sb {
                return TRUE;
            }
        }

        // Only consider visible windows
        if !IsWindowVisible(hwnd).as_bool() {
            return TRUE;
        }

        // Skip tool windows and cloaked windows (same filtering as get_visible_windows)
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        if ex_style & (WS_EX_TOOLWINDOW.0 as i32) != 0 {
            return TRUE;
        }

        let mut is_cloaked: BOOL = BOOL::default();
        let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
            &mut is_cloaked as *mut BOOL as *mut std::ffi::c_void,
            std::mem::size_of::<BOOL>() as u32,
        );
        if is_cloaked.as_bool() {
            return TRUE;
        }

        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..WINDOWPLACEMENT::default()
        };

        let is_max_or_fs = if GetWindowPlacement(hwnd, &mut placement).is_ok() {
            placement.showCmd == SW_SHOWMAXIMIZED.0 as u32 || is_window_fullscreen(hwnd)
        } else {
            is_window_fullscreen(hwnd)
        };

        if is_max_or_fs {
            ctx.found = true;
            return FALSE; // Stop enumerating
        }

        TRUE
    }

    let mut ctx = Ctx {
        found: false,
        tile_hwnd,
        menu_hwnd,
        stack_bar_hwnd,
    };

    let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
    ctx.found
}

// ─── Titlebar Drag-and-Drop Window Swap ─────────────────────────────────────

/// Install a WinEvent hook (`EVENT_SYSTEM_MOVESIZESTART` / `EVENT_SYSTEM_MOVESIZEEND`)
/// on a dedicated thread with a Win32 message loop.
/// Whenever the user drags a managed window's titlebar and drops it onto another
/// managed window (including regular ↔ stacked windows) while a non-float tiling mode
/// is active, the two windows swap positions.
pub fn listen_drag_swap_events(app_handle: tauri::AppHandle) {
    let _ = DRAG_APP_HANDLE.set(Mutex::new(app_handle));

    unsafe {
        let hook = SetWinEventHook(
            EVENT_SYSTEM_MOVESIZESTART,
            EVENT_SYSTEM_MOVESIZEEND,
            None,
            Some(drag_win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if hook.is_invalid() {
            eprintln!("[tile_wm] SetWinEventHook(MOVESIZE) FAILED");
            return;
        }
        println!("[tile_wm] SetWinEventHook(MOVESIZE) installed for drag-and-drop swap");

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }

        let _ = UnhookWinEvent(hook);
        println!("[tile_wm] SetWinEventHook(MOVESIZE) unhooked");
    }
}

unsafe extern "system" fn drag_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.is_invalid() {
        return;
    }

    let root = GetAncestor(hwnd, GA_ROOT);
    let hwnd = if !root.is_invalid() { root } else { hwnd };

    match event {
        EVENT_SYSTEM_MOVESIZESTART => handle_movesize_start(hwnd),
        EVENT_SYSTEM_MOVESIZEEND => handle_movesize_end(hwnd),
        _ => {}
    }
}

unsafe fn handle_movesize_start(hwnd: HWND) {
    let app_handle = match DRAG_APP_HANDLE.get() {
        Some(m) => m.lock().unwrap().clone(),
        None => return,
    };

    // Only active outside float-mode (TilingMode::Free)
    let state = app_handle.state::<crate::AppState>();
    let desktop = *state.current_desktop.lock().unwrap();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(tiling::TilingMode::Free);
    if mode == tiling::TilingMode::Free {
        return;
    }

    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return;
    }
    let mut pt = POINT::default();
    if GetCursorPos(&mut pt).is_err() {
        return;
    }

    // Query hit-test at the cursor to immediately reject border resize drags
    let lparam_val =
        (((pt.y as i16 as u16) as u32) << 16 | ((pt.x as i16 as u16) as u32)) as isize;
    let mut ht_raw: usize = 0;
    let res = SendMessageTimeoutW(
        hwnd,
        WM_NCHITTEST,
        WPARAM(0),
        LPARAM(lparam_val),
        SMTO_ABORTIFHUNG | SMTO_NORMAL,
        50,
        Some(&mut ht_raw as *mut usize),
    );
    let start_ht = if res.0 != 0 { Some(ht_raw) } else { None };
    if matches!(start_ht, Some(h) if (HT_RESIZE_MIN..=HT_RESIZE_MAX).contains(&h)) {
        return;
    }

    let session = DragSession {
        hwnd: hwnd.0 as isize,
        start_rect: (rect.left, rect.top, rect.right, rect.bottom),
        start_cursor: (pt.x, pt.y),
        start_ht,
        started_at: Instant::now(),
    };

    if let Ok(mut guard) = ACTIVE_DRAG.lock() {
        *guard = Some(session);
    }
    state.is_dragging.store(true, Ordering::Relaxed);
}

unsafe fn handle_movesize_end(hwnd: HWND) {
    let app_handle = match DRAG_APP_HANDLE.get() {
        Some(m) => m.lock().unwrap().clone(),
        None => return,
    };

    let hwnd_raw = hwnd.0 as isize;
    let session = {
        let mut guard = match ACTIVE_DRAG.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        match guard.as_ref() {
            Some(s) if s.hwnd == hwnd_raw => guard.take(),
            _ => None,
        }
    };

    let state = app_handle.state::<crate::AppState>();
    state.is_dragging.store(false, Ordering::Relaxed);

    let session = match session {
        Some(s) => s,
        None => return,
    };

    // Capture drop rect, cursor, and window state immediately on drop
    let mut end_rect = RECT::default();
    if GetWindowRect(hwnd, &mut end_rect).is_err() {
        return;
    }
    let mut end_pt = POINT::default();
    if GetCursorPos(&mut end_pt).is_err() {
        return;
    }
    let is_zoomed = IsZoomed(hwnd).as_bool();
    let is_iconic = IsIconic(hwnd).as_bool();

    let end_rect_tuple = (end_rect.left, end_rect.top, end_rect.right, end_rect.bottom);
    let end_cursor = (end_pt.x, end_pt.y);

    if !is_titlebar_drag_move(
        session.start_ht,
        session.start_rect,
        end_rect_tuple,
        session.start_cursor,
        end_cursor,
        is_zoomed,
        is_iconic,
    ) {
        return;
    }

    // Defer window enumeration and SetWindowPos off the WinEvent hook thread
    std::thread::spawn(move || {
        // Brief settle so the app finishes its own WM_EXITSIZEMOVE processing
        std::thread::sleep(Duration::from_millis(25));
        complete_drag_swap(&app_handle, hwnd_raw, end_cursor);
    });
}

fn complete_drag_swap(app: &tauri::AppHandle, source_hwnd: isize, drop_cursor: (i32, i32)) {
    let state = app.state::<crate::AppState>();
    let desktop = *state.current_desktop.lock().unwrap();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(tiling::TilingMode::Free);
    if mode == tiling::TilingMode::Free {
        return;
    }

    let src_win = HWND(source_hwnd as *mut std::ffi::c_void);
    let valid_src = unsafe {
        IsWindow(src_win).as_bool()
            && !IsIconic(src_win).as_bool()
            && !IsZoomed(src_win).as_bool()
    };
    if !valid_src {
        return;
    }

    let config = state.config.lock().unwrap().clone();
    let exclude_titles = config.effective_exclude_titles();
    let tileable: Vec<desktop::WindowInfo> = desktop::get_visible_windows()
        .into_iter()
        .filter(|w| commands::is_tileable_window(w, &config, &exclude_titles))
        .collect();

    // Dragged window must be a managed tileable window
    if !tileable.iter().any(|w| w.hwnd == source_hwnd) {
        return;
    }

    let stack_state = state.stack_states.lock().unwrap().get(&desktop).cloned();
    if let Some(target_hwnd) =
        resolve_drop_target(source_hwnd, drop_cursor, &tileable, stack_state.as_ref())
    {
        commands::swap_windows_internal(app, source_hwnd, target_hwnd);
    }
}

/// Pure helper: determine whether a completed MOVESIZE operation represents a titlebar
/// drag-move (as opposed to a border resize, simple click, or maximize/minimize).
pub fn is_titlebar_drag_move(
    start_ht: Option<usize>,
    start_rect: (i32, i32, i32, i32),
    end_rect: (i32, i32, i32, i32),
    start_cursor: (i32, i32),
    end_cursor: (i32, i32),
    is_zoomed: bool,
    is_iconic: bool,
) -> bool {
    if is_zoomed || is_iconic {
        return false;
    }
    if matches!(start_ht, Some(h) if (HT_RESIZE_MIN..=HT_RESIZE_MAX).contains(&h)) {
        return false;
    }

    let start_w = start_rect.2 - start_rect.0;
    let start_h = start_rect.3 - start_rect.1;
    let end_w = end_rect.2 - end_rect.0;
    let end_h = end_rect.3 - end_rect.1;

    let same_size = (end_w - start_w).abs() <= 2 && (end_h - start_h).abs() <= 2;
    if !same_size && start_ht != Some(HT_CAPTION) {
        return false;
    }

    let win_moved = (end_rect.0 - start_rect.0).abs() >= 4 || (end_rect.1 - start_rect.1).abs() >= 4;
    let cursor_moved =
        (end_cursor.0 - start_cursor.0).abs() >= 8 || (end_cursor.1 - start_cursor.1).abs() >= 8;

    // Require both the window and cursor to move so keyboard-only moves (Alt+Space -> M)
    // and stationary titlebar clicks are excluded, while fast mouse drags still register.
    win_moved && cursor_moved
}

fn rect_contains(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= rect.0 && x < rect.2 && y >= rect.1 && y < rect.3
}

fn xywh_contains(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    let (rx, ry, rw, rh) = rect;
    x >= rx && x < rx + rw && y >= ry && y < ry + rh
}

/// Pure helper: resolve which window should be swapped with `source_hwnd` given the
/// drop cursor coordinates, visible tileable windows in Z-order (front-to-back),
/// and the current desktop's stack state (if any).
pub fn resolve_drop_target(
    source_hwnd: isize,
    drop_cursor: (i32, i32),
    tileable_z_order: &[desktop::WindowInfo],
    stack_state: Option<&crate::stack_bar::StackState>,
) -> Option<isize> {
    let (cx, cy) = drop_cursor;

    let active_stack = stack_state.filter(|st| st.windows.len() >= 2);
    let stack_hwnds: HashSet<isize> = active_stack
        .map(|st| st.windows.iter().map(|w| w.hwnd).collect())
        .unwrap_or_default();

    let source_in_stack = stack_hwnds.contains(&source_hwnd);

    if source_in_stack {
        // Dragging a stacked window: only swap with a regular (non-stacked) window
        // so dropping back onto the main stack area never swaps with a hidden sibling.
        for w in tileable_z_order {
            if w.hwnd == source_hwnd || w.is_minimized || stack_hwnds.contains(&w.hwnd) {
                continue;
            }
            if rect_contains(w.rect, cx, cy) {
                return Some(w.hwnd);
            }
        }
        None
    } else {
        // Dropping onto the topmost stack tab-bar targets the active stacked window.
        if let Some(st) = active_stack {
            if xywh_contains(st.bar_rect, cx, cy) && st.active_hwnd != source_hwnd {
                return Some(st.active_hwnd);
            }
        }

        // Check visible tileable windows front-to-back.
        for w in tileable_z_order {
            if w.hwnd == source_hwnd || w.is_minimized {
                continue;
            }
            if rect_contains(w.rect, cx, cy) {
                if let Some(st) = active_stack {
                    if stack_hwnds.contains(&w.hwnd) {
                        return Some(st.active_hwnd);
                    }
                }
                return Some(w.hwnd);
            }
        }

        // Fallback: drop inside the main stack rect targets the active stacked window.
        if let Some(st) = active_stack {
            if xywh_contains(st.main_rect, cx, cy) && st.active_hwnd != source_hwnd {
                return Some(st.active_hwnd);
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack_bar::{StackState, StackWindowItem};

    fn make_win(hwnd: isize, rect: (i32, i32, i32, i32)) -> desktop::WindowInfo {
        desktop::WindowInfo {
            hwnd,
            title: format!("Win {}", hwnd),
            process_name: "app.exe".to_string(),
            rect,
            is_visible: true,
            is_minimized: false,
            is_cloaked: false,
            is_topmost: false,
        }
    }

    fn make_stack(hwnds: &[isize], active_hwnd: isize) -> StackState {
        StackState {
            desktop: 1,
            bar_rect: (10, 40, 945, 28),
            main_rect: (10, 68, 945, 1002),
            windows: hwnds
                .iter()
                .map(|&h| StackWindowItem {
                    hwnd: h,
                    title: format!("Win {}", h),
                    process_name: "app.exe".to_string(),
                    icon_base64: None,
                })
                .collect(),
            active_hwnd,
        }
    }

    #[test]
    fn drag_move_accepts_caption_and_custom_titlebar_and_rejects_resize() {
        // Standard titlebar drag (HTCAPTION)
        assert!(is_titlebar_drag_move(
            Some(HT_CAPTION),
            (0, 0, 800, 600),
            (400, 50, 1200, 650),
            (200, 15),
            (600, 65),
            false,
            false,
        ));

        // Custom titlebar drag returning HTCLIENT (1) with unchanged size
        assert!(is_titlebar_drag_move(
            Some(1),
            (0, 0, 800, 600),
            (400, 50, 1200, 650),
            (200, 15),
            (600, 65),
            false,
            false,
        ));

        // Border resize (HTRIGHT = 11) must be rejected
        assert!(!is_titlebar_drag_move(
            Some(11),
            (0, 0, 800, 600),
            (0, 0, 950, 600),
            (800, 300),
            (950, 300),
            false,
            false,
        ));

        // Custom border resize (HTCLIENT with size change) must be rejected
        assert!(!is_titlebar_drag_move(
            Some(1),
            (0, 0, 800, 600),
            (0, 0, 950, 600),
            (800, 300),
            (950, 300),
            false,
            false,
        ));

        // Click without moving must be rejected
        assert!(!is_titlebar_drag_move(
            Some(HT_CAPTION),
            (0, 0, 800, 600),
            (0, 0, 800, 600),
            (200, 15),
            (201, 15),
            false,
            false,
        ));

        // Maximized on drop must be rejected
        assert!(!is_titlebar_drag_move(
            Some(HT_CAPTION),
            (0, 0, 800, 600),
            (0, 0, 1920, 1080),
            (200, 15),
            (960, 0),
            true,
            false,
        ));

        // Keyboard-only move (window moved, cursor stationary) must be rejected
        assert!(!is_titlebar_drag_move(
            Some(HT_CAPTION),
            (0, 0, 800, 600),
            (200, 100, 1000, 700),
            (500, 500),
            (500, 500),
            false,
            false,
        ));
    }

    #[test]
    fn resolve_drop_regular_to_regular() {
        let windows = vec![
            make_win(1, (10, 40, 955, 1070)),
            make_win(2, (965, 40, 1910, 1070)),
        ];
        // Drag win 1 onto win 2
        assert_eq!(resolve_drop_target(1, (1200, 300), &windows, None), Some(2));
        // Drop onto gap between windows -> None
        assert_eq!(resolve_drop_target(1, (960, 300), &windows, None), None);
        // Drop onto self -> None
        assert_eq!(resolve_drop_target(1, (200, 300), &windows, None), None);
    }

    #[test]
    fn resolve_drop_regular_to_stack_and_stack_bar() {
        // Stack has [10, 30], active is 30; regular window is 20
        let stack = make_stack(&[10, 30], 30);
        let windows = vec![
            make_win(20, (50, 100, 995, 1130)), // dragged window moved over left side
            make_win(30, (10, 68, 955, 1070)),  // active stacked window
            make_win(10, (10, 68, 955, 1070)),  // hidden stacked window
        ];

        // Drop regular win 20 onto stacked win body -> targets active stacked window (30)
        assert_eq!(
            resolve_drop_target(20, (300, 400), &windows, Some(&stack)),
            Some(30)
        );
        // Drop regular win 20 onto stack tab-bar -> targets active stacked window (30)
        assert_eq!(
            resolve_drop_target(20, (300, 50), &windows, Some(&stack)),
            Some(30)
        );
    }

    #[test]
    fn resolve_drop_stack_to_regular_and_ignore_hidden_sibling() {
        // Stack has [10, 30], active is 30; regular window is 20
        let stack = make_stack(&[10, 30], 30);
        let windows = vec![
            make_win(30, (900, 100, 1845, 1102)), // dragged stack window
            make_win(20, (965, 40, 1910, 1070)),  // regular window on right
            make_win(10, (10, 68, 955, 1070)),    // sibling stacked window behind 30
        ];

        // Drop stacked win 30 onto regular win 20 -> swaps with 20
        assert_eq!(
            resolve_drop_target(30, (1300, 300), &windows, Some(&stack)),
            Some(20)
        );
        // Drop stacked win 30 back onto main stack area (where sibling 10 sits) -> None!
        assert_eq!(
            resolve_drop_target(30, (300, 400), &windows, Some(&stack)),
            None
        );
    }

    #[test]
    fn select_newly_added_target_prefers_foreground_else_latest_surviving() {
        let current: HashSet<isize> = [10, 20, 30, 40].into_iter().collect();

        // Single newly added window -> selected even if not currently foreground
        assert_eq!(select_newly_added_target(&[40], &current, 10), Some(40));

        // Multiple newly added windows, foreground is one of them -> prefers foreground (30)
        assert_eq!(select_newly_added_target(&[30, 40], &current, 30), Some(30));

        // Multiple newly added windows, foreground is an older window -> picks latest added (40)
        assert_eq!(select_newly_added_target(&[30, 40], &current, 10), Some(40));

        // Latest added window already closed (50 not in current) -> falls back to surviving (30)
        assert_eq!(select_newly_added_target(&[30, 50], &current, 10), Some(30));

        // No newly added windows -> None
        assert_eq!(select_newly_added_target(&[], &current, 10), None);
    }
}
