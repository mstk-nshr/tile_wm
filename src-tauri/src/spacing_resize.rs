//! Interactive drag-resize of inner-spacing gaps between tiled windows.
//!
//! When a non-Free tiling mode is active on the current desktop:
//! - Pressing the left mouse button inside an inner-spacing rectangle starts a drag session
//!   (consuming the click so it does not pass through to the desktop).
//! - A lightweight native Win32 layered overlay window highlights the exact spacing rectangle
//!   and follows the cursor horizontally (vertical spacing) or vertically (horizontal spacing),
//!   clamped to valid minimum tile bounds.
//! - Releasing the left mouse button hides the overlay and resizes all window edges bordering
//!   that spacing (including the stack tab-bar and stacked windows if the main tile changed).
//! - Pressing Esc or right-clicking cancels the drag cleanly without resizing.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::Manager;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, FrameRect, GetMonitorInfoW,
    InvalidateRect, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::commands;
use crate::tiling::{self, SpacingAxis, SpacingDivider, TileRegion, TilingMode, MIN_TILE_WIDTH};
use crate::AppState;

const HC_ACTION: i32 = 0;
const WM_APP_SHOW_OR_MOVE_OVERLAY: u32 = WM_APP + 1;
const WM_APP_HIDE_OVERLAY: u32 = WM_APP + 2;
const OVERLAY_ALPHA: u8 = 200;
const MAX_Z_ORDER_WALK: usize = 256;
const DRAG_SAFETY_TIMEOUT: Duration = Duration::from_secs(30);

static APP_HANDLE: OnceLock<Mutex<tauri::AppHandle>> = OnceLock::new();
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
static HAS_ACTIVE_SPACINGS: AtomicBool = AtomicBool::new(false);
static IS_SPACING_DRAGGING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone)]
struct CachedDivider {
    divider: SpacingDivider,
    min_delta: i32,
    max_delta: i32,
    adjacent_hwnds: Vec<isize>,
}

#[derive(Debug, Clone, Default)]
struct SpacingSnapshot {
    desktop: i32,
    mode: Option<TilingMode>,
    dividers: Vec<CachedDivider>,
    accent_rgb: [u8; 3],
}

#[derive(Debug, Clone)]
struct ActiveSpacingDrag {
    desktop: i32,
    mode: TilingMode,
    divider: SpacingDivider,
    min_delta: i32,
    max_delta: i32,
    start_cursor: (i32, i32),
    current_delta: i32,
    started_at: Instant,
}

#[derive(Debug, Clone)]
struct OverlayVisualState {
    rect: TileRegion,
    axis: SpacingAxis,
    accent_rgb: [u8; 3],
    needs_repaint: bool,
}

static CACHED_SPACINGS: Mutex<SpacingSnapshot> = Mutex::new(SpacingSnapshot {
    desktop: 0,
    mode: None,
    dividers: Vec::new(),
    accent_rgb: [53, 155, 234],
});

static ACTIVE_DRAG: Mutex<Option<ActiveSpacingDrag>> = Mutex::new(None);

static OVERLAY_STATE: Mutex<OverlayVisualState> = Mutex::new(OverlayVisualState {
    rect: TileRegion {
        x: 0,
        y: 0,
        width: 10,
        height: 10,
    },
    axis: SpacingAxis::Vertical,
    accent_rgb: [53, 155, 234],
    needs_repaint: true,
});

/// Returns true while a spacing drag session is actively in progress.
pub fn is_dragging() -> bool {
    if !IS_SPACING_DRAGGING.load(Ordering::Relaxed) {
        return false;
    }
    if let Ok(mut guard) = ACTIVE_DRAG.lock() {
        if let Some(ref drag) = *guard {
            if drag.started_at.elapsed() > DRAG_SAFETY_TIMEOUT {
                *guard = None;
                IS_SPACING_DRAGGING.store(false, Ordering::Relaxed);
                post_hide_overlay();
                return false;
            }
            return true;
        }
    }
    IS_SPACING_DRAGGING.store(false, Ordering::Relaxed);
    false
}

/// Cancel an active spacing drag (e.g. via Esc key or desktop switch).
/// Returns `true` if a drag was active and cancelled.
pub fn cancel_active_drag() -> bool {
    if !IS_SPACING_DRAGGING.load(Ordering::Relaxed) {
        return false;
    }
    let had_drag = if let Ok(mut guard) = ACTIVE_DRAG.lock() {
        guard.take().is_some()
    } else {
        false
    };
    IS_SPACING_DRAGGING.store(false, Ordering::Relaxed);
    if had_drag {
        post_hide_overlay();
    }
    had_drag
}

/// Clear all cached spacing dividers (e.g. when entering Float mode) and cancel any active drag.
pub fn clear_spacings() {
    HAS_ACTIVE_SPACINGS.store(false, Ordering::Relaxed);
    cancel_active_drag();
    if let Ok(mut snap) = CACHED_SPACINGS.lock() {
        snap.mode = None;
        snap.dividers.clear();
    }
}

/// Recompute the cached spacing dividers for `desktop` from `AppState`.
pub fn sync_spacings_for_desktop(app: &tauri::AppHandle, desktop: i32) {
    // Cancel any in-progress drag if desktop/layout is changing
    if IS_SPACING_DRAGGING.load(Ordering::Relaxed) {
        let should_cancel = ACTIVE_DRAG
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|d| d.desktop != desktop))
            .unwrap_or(true);
        if should_cancel {
            cancel_active_drag();
        }
    }

    let state = app.state::<AppState>();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(TilingMode::Free);

    if mode == TilingMode::Free {
        clear_spacings();
        return;
    }

    let active_layout = state.active_tiles.lock().unwrap().get(&desktop).cloned();
    let Some(layout) = active_layout else {
        clear_spacings();
        return;
    };
    if layout.mode != mode || layout.tiles.len() < 2 {
        clear_spacings();
        return;
    }

    let config = state.config.lock().unwrap().clone();
    if config.inner_spacing <= 0 {
        clear_spacings();
        return;
    }

    let ordered_hwnds = state
        .window_orders
        .lock()
        .unwrap()
        .get(&desktop)
        .cloned()
        .unwrap_or_default();

    let has_stack = state
        .stack_states
        .lock()
        .unwrap()
        .get(&desktop)
        .map(|s| s.windows.len() >= 2)
        .unwrap_or(false);

    let tab_bar_h = if has_stack {
        let scale = app
            .get_webview_window("main")
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0);
        ((config.stack_bar_height.max(16) as f64) * scale).round() as i32
    } else {
        0
    };

    let min_tile_h = config.min_window_height.max(120);
    let main_min_tile_h = if has_stack {
        min_tile_h + tab_bar_h
    } else {
        min_tile_h
    };

    let raw_dividers = tiling::compute_spacings(mode, &layout.tiles, config.inner_spacing);
    if raw_dividers.is_empty() {
        clear_spacings();
        return;
    }

    let tile_count = layout.tiles.len();
    let mut cached = Vec::with_capacity(raw_dividers.len());
    for div in raw_dividers {
        let (min_delta, max_delta) = tiling::compute_divider_drag_bounds(
            &layout.tiles,
            &div,
            MIN_TILE_WIDTH,
            min_tile_h,
            main_min_tile_h,
        );

        // Collect all HWNDs occupying tiles bordering this divider.
        let mut adjacent_hwnds = Vec::new();
        for &slot_idx in div.before_indices.iter().chain(div.after_indices.iter()) {
            if let Some(&h) = ordered_hwnds.get(slot_idx) {
                adjacent_hwnds.push(h);
            }
            if slot_idx == 0 && has_stack && ordered_hwnds.len() > tile_count {
                adjacent_hwnds.extend_from_slice(&ordered_hwnds[tile_count..]);
            }
        }

        cached.push(CachedDivider {
            divider: div,
            min_delta,
            max_delta,
            adjacent_hwnds,
        });
    }

    let accent_rgb = config.stack_tab_active_bg_rgb;
    if let Ok(mut snap) = CACHED_SPACINGS.lock() {
        snap.desktop = desktop;
        snap.mode = Some(mode);
        snap.dividers = cached;
        snap.accent_rgb = accent_rgb;
    }
    HAS_ACTIVE_SPACINGS.store(true, Ordering::Relaxed);
}

/// Entry point: spawn on a dedicated thread to host the Win32 spacing overlay window
/// and the `WH_MOUSE_LL` low-level mouse hook.
pub fn listen_spacing_drag_events(app_handle: tauri::AppHandle) {
    let _ = APP_HANDLE.set(Mutex::new(app_handle));

    unsafe {
        let overlay = match create_overlay_window() {
            Some(h) => h,
            None => {
                eprintln!("[tile_wm] spacing_resize: failed to create overlay window");
                return;
            }
        };
        OVERLAY_HWND.store(overlay.0 as isize, Ordering::SeqCst);
        crate::stack_bar::init_drop_overlay();

        let hook =
            match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), HINSTANCE::default(), 0) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("[tile_wm] SetWindowsHookExW(WH_MOUSE_LL) FAILED: {:?}", e);
                    crate::stack_bar::destroy_drop_overlay();
                    let _ = DestroyWindow(overlay);
                    OVERLAY_HWND.store(0, Ordering::SeqCst);
                    return;
                }
            };
        println!("[tile_wm] WH_MOUSE_LL installed for inner-spacing drag-resize");

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }

        let _ = UnhookWindowsHookEx(hook);
        crate::stack_bar::destroy_drop_overlay();
        let _ = DestroyWindow(overlay);
        OVERLAY_HWND.store(0, Ordering::SeqCst);
        println!("[tile_wm] WH_MOUSE_LL unhooked");
    }
}

fn post_show_or_move_overlay() {
    let raw = OVERLAY_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut std::ffi::c_void),
                WM_APP_SHOW_OR_MOVE_OVERLAY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn post_hide_overlay() {
    let raw = OVERLAY_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut std::ffi::c_void),
                WM_APP_HIDE_OVERLAY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Pure helper: compute the translated overlay rectangle for `divider` shifted by `delta`.
pub fn shifted_divider_rect(divider: &SpacingDivider, delta: i32) -> TileRegion {
    let mut r = divider.rect.clone();
    match divider.axis {
        SpacingAxis::Vertical => r.x += delta,
        SpacingAxis::Horizontal => r.y += delta,
    }
    r
}

/// Pure helper: find which divider (if any) contains `(x, y)`.
/// If two perpendicular dividers intersect at `(x, y)` (e.g. center of Grid4),
/// prefer the one whose centerline is closer to `(x, y)` (ties go to Vertical).
pub fn find_hit_divider_index(dividers: &[SpacingDivider], x: i32, y: i32) -> Option<usize> {
    let mut best: Option<(usize, i32, bool)> = None;
    for (idx, div) in dividers.iter().enumerate() {
        let r = &div.rect;
        if x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height {
            // 2x distance from divider centerline (avoids integer division rounding)
            let dist2 = match div.axis {
                SpacingAxis::Vertical => ((x * 2) - (r.x * 2 + r.width)).abs(),
                SpacingAxis::Horizontal => ((y * 2) - (r.y * 2 + r.height)).abs(),
            };
            let is_vertical = div.axis == SpacingAxis::Vertical;
            let replace = match best {
                None => true,
                Some((_, best_dist2, best_vert)) => {
                    dist2 < best_dist2 || (dist2 == best_dist2 && is_vertical && !best_vert)
                }
            };
            if replace {
                best = Some((idx, dist2, is_vertical));
            }
        }
    }
    best.map(|(idx, _, _)| idx)
}

unsafe extern "system" fn mouse_hook_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code != HC_ACTION || l_param.0 == 0 {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let msg = w_param.0 as u32;
    let info = *(l_param.0 as *const MSLLHOOKSTRUCT);
    let pt = info.pt;

    // Fast path when actively dragging a stack_bar tab
    if crate::stack_bar::is_tab_dragging() {
        let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let up_msg = if swapped { WM_RBUTTONUP } else { WM_LBUTTONUP };
        let cancel_msg = if swapped {
            WM_LBUTTONDOWN
        } else {
            WM_RBUTTONDOWN
        };
        if msg == WM_MOUSEMOVE {
            crate::stack_bar::handle_tab_drag_move(pt);
            return CallNextHookEx(None, n_code, w_param, l_param);
        } else if msg == up_msg {
            crate::stack_bar::handle_tab_drag_drop(pt);
            return CallNextHookEx(None, n_code, w_param, l_param);
        } else if msg == cancel_msg {
            crate::stack_bar::cancel_tab_drag();
            return LRESULT(1);
        }
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    // Fast path when actively dragging a spacing divider
    if IS_SPACING_DRAGGING.load(Ordering::Relaxed) {
        match msg {
            WM_MOUSEMOVE => {
                handle_drag_move(pt);
                // Always pass WM_MOUSEMOVE through so the OS cursor moves normally
                return CallNextHookEx(None, n_code, w_param, l_param);
            }
            WM_LBUTTONUP => {
                handle_drag_drop(pt);
                return LRESULT(1);
            }
            WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                cancel_active_drag();
                return LRESULT(1);
            }
            _ => return CallNextHookEx(None, n_code, w_param, l_param),
        }
    }

    // Idle fast path: only inspect WM_LBUTTONDOWN when active spacings exist
    if msg == WM_LBUTTONDOWN && HAS_ACTIVE_SPACINGS.load(Ordering::Relaxed) {
        if try_start_spacing_drag(pt) {
            return LRESULT(1);
        }
    }

    CallNextHookEx(None, n_code, w_param, l_param)
}

unsafe fn try_start_spacing_drag(pt: POINT) -> bool {
    // Do not intercept if a layout picker, menu, tab drag, or titlebar drag is active
    if crate::layout_picker::is_picker_shown() || crate::stack_bar::is_tab_dragging() {
        return false;
    }
    if let Some(app_mutex) = APP_HANDLE.get() {
        if let Ok(app_guard) = app_mutex.try_lock() {
            let state = app_guard.state::<AppState>();
            if state.is_dragging.load(Ordering::Relaxed) {
                return false;
            }
            if state.menu_shown.try_lock().map(|m| *m).unwrap_or(false) {
                return false;
            }
        }
    }

    // Hit-test against cached dividers (fast, lock held only briefly)
    let hit = {
        let snap = match CACHED_SPACINGS.try_lock() {
            Ok(s) => s,
            Err(_) => return false,
        };
        let Some(mode) = snap.mode else {
            return false;
        };
        let raw_divs: Vec<SpacingDivider> =
            snap.dividers.iter().map(|c| c.divider.clone()).collect();
        let Some(idx) = find_hit_divider_index(&raw_divs, pt.x, pt.y) else {
            return false;
        };
        let cached = snap.dividers[idx].clone();
        (snap.desktop, mode, cached, snap.accent_rgb)
    };

    let (desktop, mode, cached, accent_rgb) = hit;

    // Verify no popup, maximized window, taskbar, or floating foreground window covers this point
    if !is_point_clear_for_spacing_drag(pt, &cached.adjacent_hwnds) {
        return false;
    }

    // Cannot move if min/max bounds collapse to 0
    if cached.min_delta == 0 && cached.max_delta == 0 {
        return false;
    }

    let initial_rect = cached.divider.rect.clone();
    let axis = cached.divider.axis;

    if let Ok(mut drag_guard) = ACTIVE_DRAG.lock() {
        *drag_guard = Some(ActiveSpacingDrag {
            desktop,
            mode,
            divider: cached.divider,
            min_delta: cached.min_delta,
            max_delta: cached.max_delta,
            start_cursor: (pt.x, pt.y),
            current_delta: 0,
            started_at: Instant::now(),
        });
    } else {
        return false;
    }

    if let Ok(mut vis) = OVERLAY_STATE.lock() {
        vis.rect = initial_rect;
        vis.axis = axis;
        vis.accent_rgb = accent_rgb;
        vis.needs_repaint = true;
    }

    IS_SPACING_DRAGGING.store(true, Ordering::Relaxed);
    post_show_or_move_overlay();
    true
}

fn handle_drag_move(pt: POINT) {
    let updated = {
        let mut drag_guard = match ACTIVE_DRAG.try_lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some(ref mut drag) = *drag_guard else {
            IS_SPACING_DRAGGING.store(false, Ordering::Relaxed);
            return;
        };
        let raw_delta = match drag.divider.axis {
            SpacingAxis::Vertical => pt.x - drag.start_cursor.0,
            SpacingAxis::Horizontal => pt.y - drag.start_cursor.1,
        };
        let clamped = raw_delta.clamp(drag.min_delta, drag.max_delta);
        if clamped == drag.current_delta {
            return;
        }
        drag.current_delta = clamped;
        shifted_divider_rect(&drag.divider, clamped)
    };

    if let Ok(mut vis) = OVERLAY_STATE.try_lock() {
        vis.rect = updated;
    }
    post_show_or_move_overlay();
}

fn handle_drag_drop(pt: POINT) {
    let completed = {
        let mut drag_guard = match ACTIVE_DRAG.lock() {
            Ok(g) => g,
            Err(_) => {
                IS_SPACING_DRAGGING.store(false, Ordering::Relaxed);
                post_hide_overlay();
                return;
            }
        };
        drag_guard.take()
    };

    IS_SPACING_DRAGGING.store(false, Ordering::Relaxed);
    post_hide_overlay();

    let Some(drag) = completed else {
        return;
    };

    let raw_delta = match drag.divider.axis {
        SpacingAxis::Vertical => pt.x - drag.start_cursor.0,
        SpacingAxis::Horizontal => pt.y - drag.start_cursor.1,
    };
    let final_delta = raw_delta.clamp(drag.min_delta, drag.max_delta);
    if final_delta == 0 {
        return;
    }

    let app_handle = match APP_HANDLE.get() {
        Some(m) => match m.lock() {
            Ok(g) => g.clone(),
            Err(_) => return,
        },
        None => return,
    };

    // Perform window resizing off the low-level mouse hook thread
    std::thread::spawn(move || {
        commands::apply_spacing_resize(
            &app_handle,
            drag.desktop,
            drag.mode,
            &drag.divider,
            final_delta,
        );
    });
}

/// Verify that clicking at `pt` hits the unobstructed spacing gap (desktop or background window
/// behind the tiled windows), rather than a menu, dialog, maximized window, taskbar, or
/// foreground floating window sitting on top of the gap.
unsafe fn is_point_clear_for_spacing_drag(pt: POINT, adjacent_hwnds: &[isize]) -> bool {
    let win_at_pt = WindowFromPoint(pt);
    if win_at_pt.is_invalid() {
        return true;
    }

    let root = GetAncestor(win_at_pt, GA_ROOT);
    let root = if !root.is_invalid() { root } else { win_at_pt };

    // Never intercept clicks on tile_wm's own windows (taskbar, menu, stack_bar, popups)
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(root, Some(&mut pid));
    if pid == std::process::id() {
        return false;
    }

    // Desktop shell windows are always clear
    if is_desktop_shell_window(root) {
        return true;
    }

    // Never intercept clicks on maximized or fullscreen windows
    if IsZoomed(root).as_bool() || is_window_fullscreen(root) {
        return false;
    }

    // Never intercept clicks on topmost windows (taskbar, menus, tooltips, PiP, etc.)
    let ex_style = GetWindowLongW(root, GWL_EXSTYLE);
    if (ex_style & (WS_EX_TOPMOST.0 as i32)) != 0 {
        return false;
    }

    // Never intercept clicks on owned dialogs or popup windows (context menus, modals)
    if let Ok(owner) = GetWindow(root, GW_OWNER) {
        if !owner.is_invalid() {
            return false;
        }
    }
    let style = GetWindowLongW(root, GWL_STYLE);
    if (style & (WS_POPUP.0 as i32)) != 0 {
        return false;
    }

    // If `root` itself is one of the adjacent tiled windows (e.g. it overflowed into the gap),
    // do not steal clicks from its client area / scrollbar.
    let root_raw = root.0 as isize;
    if adjacent_hwnds.contains(&root_raw) {
        return false;
    }

    // Otherwise, allow only if `root` is strictly BEHIND at least one adjacent tiled window
    // in Z-order (e.g. an unstacked leftover window peeking through the gap).
    let mut cur = root;
    for _ in 0..MAX_Z_ORDER_WALK {
        match GetWindow(cur, GW_HWNDPREV) {
            Ok(prev) if !prev.is_invalid() => {
                if adjacent_hwnds.contains(&(prev.0 as isize)) {
                    return true;
                }
                cur = prev;
            }
            _ => break,
        }
    }

    false
}

unsafe fn is_desktop_shell_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf);
    if len <= 0 {
        return false;
    }
    let class_name = String::from_utf16_lossy(&buf[..len as usize]);
    matches!(
        class_name.as_str(),
        "Progman" | "WorkerW" | "SHELLDLL_DefView" | "SysListView32"
    )
}

unsafe fn is_window_fullscreen(hwnd: HWND) -> bool {
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return false;
    }
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if monitor.is_invalid() {
        return false;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut info).as_bool() {
        rect.left <= info.rcMonitor.left
            && rect.top <= info.rcMonitor.top
            && rect.right >= info.rcMonitor.right
            && rect.bottom >= info.rcMonitor.bottom
    } else {
        false
    }
}

// ─── Native Win32 Layered Overlay Window ────────────────────────────────────

unsafe fn create_overlay_window() -> Option<HWND> {
    let class_name = w!("tile_wm_spacing_overlay");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(overlay_wnd_proc),
        hInstance: HINSTANCE::default(),
        lpszClassName: class_name,
        ..Default::default()
    };
    // Ignore ERROR_CLASS_ALREADY_EXISTS if called more than once
    let _ = RegisterClassExW(&wc);

    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        class_name,
        w!(""),
        WS_POPUP,
        0,
        0,
        10,
        10,
        None,
        None,
        HINSTANCE::default(),
        None,
    )
    .ok()?;

    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), OVERLAY_ALPHA, LWA_ALPHA);

    // Disable Windows 11 rounded corners and 1px accent border so the spacing bar is pixel-exact
    let no_round: u32 = 1; // DWMWCP_DONOTROUND
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWINDOWATTRIBUTE(33), // DWMWA_WINDOW_CORNER_PREFERENCE
        &no_round as *const _ as *const std::ffi::c_void,
        std::mem::size_of::<u32>() as u32,
    );
    let border_none: u32 = 0xFFFFFFFE; // DWMWA_COLOR_NONE
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWINDOWATTRIBUTE(34), // DWMWA_BORDER_COLOR
        &border_none as *const _ as *const std::ffi::c_void,
        std::mem::size_of::<u32>() as u32,
    );

    Some(hwnd)
}

fn rgb_to_colorref(rgb: [u8; 3]) -> COLORREF {
    COLORREF((rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16))
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_SHOW_OR_MOVE_OVERLAY => {
            let (rect, repaint) = if let Ok(mut vis) = OVERLAY_STATE.lock() {
                let r = vis.rect.clone();
                let rp = vis.needs_repaint;
                vis.needs_repaint = false;
                (r, rp)
            } else {
                return LRESULT(0);
            };
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                rect.x,
                rect.y,
                rect.width.max(1),
                rect.height.max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            if repaint {
                let _ = InvalidateRect(hwnd, None, true);
            }
            LRESULT(0)
        }
        WM_APP_HIDE_OVERLAY => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let axis = OVERLAY_STATE
                .lock()
                .map(|v| v.axis)
                .unwrap_or(SpacingAxis::Vertical);
            let cursor_id = match axis {
                SpacingAxis::Vertical => IDC_SIZEWE,
                SpacingAxis::Horizontal => IDC_SIZENS,
            };
            if let Ok(cursor) = LoadCursorW(None, cursor_id) {
                SetCursor(cursor);
            }
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let accent = OVERLAY_STATE
                    .lock()
                    .map(|v| v.accent_rgb)
                    .unwrap_or([53, 155, 234]);
                let fill_brush = CreateSolidBrush(rgb_to_colorref(accent));
                let border_brush = CreateSolidBrush(rgb_to_colorref([255, 255, 255]));
                let _ = FillRect(hdc, &rc, fill_brush);
                let _ = FrameRect(hdc, &rc, border_brush);
                let _ = DeleteObject(fill_brush);
                let _ = DeleteObject(border_brush);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_div(axis: SpacingAxis, x: i32, y: i32, w: i32, h: i32) -> SpacingDivider {
        SpacingDivider {
            axis,
            rect: TileRegion {
                x,
                y,
                width: w,
                height: h,
            },
            before_indices: vec![0],
            after_indices: vec![1],
        }
    }

    #[test]
    fn shifted_divider_rect_moves_only_along_drag_axis() {
        let v = make_div(SpacingAxis::Vertical, 955, 40, 10, 1030);
        assert_eq!(
            shifted_divider_rect(&v, 45),
            TileRegion {
                x: 1000,
                y: 40,
                width: 10,
                height: 1030
            }
        );

        let h = make_div(SpacingAxis::Horizontal, 10, 550, 1900, 10);
        assert_eq!(
            shifted_divider_rect(&h, -30),
            TileRegion {
                x: 10,
                y: 520,
                width: 1900,
                height: 10
            }
        );
    }

    #[test]
    fn find_hit_divider_detects_exact_bounds_and_resolves_grid_intersection() {
        let divs = vec![
            make_div(SpacingAxis::Vertical, 955, 40, 10, 1030),
            make_div(SpacingAxis::Horizontal, 10, 550, 1900, 10),
        ];

        // Strictly inside vertical gap
        assert_eq!(find_hit_divider_index(&divs, 955, 200), Some(0));
        assert_eq!(find_hit_divider_index(&divs, 964, 200), Some(0));
        // Outside vertical gap (half-open right edge)
        assert_eq!(find_hit_divider_index(&divs, 954, 200), None);
        assert_eq!(find_hit_divider_index(&divs, 965, 200), None);

        // Strictly inside horizontal gap
        assert_eq!(find_hit_divider_index(&divs, 300, 550), Some(1));
        assert_eq!(find_hit_divider_index(&divs, 300, 559), Some(1));
        assert_eq!(find_hit_divider_index(&divs, 300, 560), None);

        // Inside Grid4 center intersection (955..965, 550..560):
        // Closer to vertical centerline (960) than horizontal centerline (555)
        assert_eq!(find_hit_divider_index(&divs, 960, 551), Some(0));
        // Closer to horizontal centerline (555) than vertical centerline (960)
        assert_eq!(find_hit_divider_index(&divs, 956, 555), Some(1));
        // Exact center tie -> prefers Vertical
        assert_eq!(find_hit_divider_index(&divs, 960, 555), Some(0));
    }
}
