//! Floating tab-bar window positioned at the top edge of the main tiled window
//! when leftover windows are stacked underneath it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    FrameRect, InvalidateRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_SEMIBOLD, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::commands;
use crate::desktop;
use crate::tiling::TilingMode;
use crate::AppState;

const WM_APP_SHOW_DROP_OVERLAY: u32 = WM_APP + 11;
const WM_APP_HIDE_DROP_OVERLAY: u32 = WM_APP + 12;
const WM_APP_SHOW_OR_MOVE_DRAG_GHOST: u32 = WM_APP + 13;
const WM_APP_HIDE_DRAG_GHOST: u32 = WM_APP + 14;
const DROP_OVERLAY_ALPHA: u8 = 85;
const DRAG_GHOST_ALPHA: u8 = 225;
const TAB_DRAG_SAFETY_TIMEOUT: Duration = Duration::from_secs(30);

static TAB_DRAG_APP_HANDLE: OnceLock<Mutex<tauri::AppHandle>> = OnceLock::new();
static DROP_OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
static DRAG_GHOST_HWND: AtomicIsize = AtomicIsize::new(0);
static IS_TAB_DRAGGING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabDropCandidate {
    pub hwnd: isize,
    pub rect: (i32, i32, i32, i32),
}

#[derive(Debug, Clone)]
struct ActiveTabDrag {
    desktop: i32,
    source_hwnd: isize,
    candidates: Vec<TabDropCandidate>,
    excluded_rects: Vec<(i32, i32, i32, i32)>,
    accent_rgb: [u8; 3],
    hovered_target: Option<isize>,
    ghost_size: (i32, i32),
    ghost_grab_offset: (i32, i32),
    ghost_pos: Option<(i32, i32)>,
    started_at: Instant,
}

#[derive(Debug, Clone)]
struct DropOverlayVisual {
    rect: (i32, i32, i32, i32),
    accent_rgb: [u8; 3],
}

#[derive(Debug, Clone)]
struct DragGhostVisual {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    title: String,
    hicon: isize,
    bg_rgb: [u8; 3],
    fg_rgb: [u8; 3],
    accent_rgb: [u8; 3],
    accent_on_top: bool,
    font_size: i32,
    scale: f64,
    needs_repaint: bool,
}

static ACTIVE_TAB_DRAG: Mutex<Option<ActiveTabDrag>> = Mutex::new(None);

static DROP_OVERLAY_VISUAL: Mutex<DropOverlayVisual> = Mutex::new(DropOverlayVisual {
    rect: (0, 0, 100, 100),
    accent_rgb: [53, 155, 234],
});

static DRAG_GHOST_VISUAL: Mutex<DragGhostVisual> = Mutex::new(DragGhostVisual {
    x: 0,
    y: 0,
    width: 160,
    height: 28,
    title: String::new(),
    hicon: 0,
    bg_rgb: [53, 155, 234],
    fg_rgb: [255, 255, 255],
    accent_rgb: [128, 212, 178],
    accent_on_top: false,
    font_size: 12,
    scale: 1.0,
    needs_repaint: true,
});

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackWindowItem {
    pub hwnd: isize,
    pub title: String,
    pub process_name: String,
    pub icon_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackState {
    pub desktop: i32,
    /// Physical pixels (x, y, width, height) of the tab-bar window.
    pub bar_rect: (i32, i32, i32, i32),
    /// Physical pixels (x, y, width, height) of the main-window & stacked windows below the tab-bar.
    pub main_rect: (i32, i32, i32, i32),
    /// All windows in the main stack (active main-window + leftover stacked windows).
    pub windows: Vec<StackWindowItem>,
    /// Currently active (topmost in the stack) window HWND.
    pub active_hwnd: isize,
}

/// Initialize the pre-created stack_bar window on app startup.
/// Keep Tauri/tao's native GWL_STYLE, GWL_EXSTYLE, and DWM sheet-of-glass composition
/// completely untouched (identical to the "main" taskbar window) so translucent
/// backgrounds remain transparent even after clicking/activating the window.
/// Only sets Windows 11's DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE to suppress the 1px border.
pub fn init_stack_bar(app: &tauri::AppHandle) {
    let _ = TAB_DRAG_APP_HANDLE.set(Mutex::new(app.clone()));
    if let Some(win) = app.get_webview_window("stack_bar") {
        if let Ok(hwnd_raw) = win.hwnd() {
            let hwnd = HWND(hwnd_raw.0);
            unsafe {
                let border_none: u32 = 0xFFFFFFFE; // DWMWA_COLOR_NONE
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(34), // DWMWA_BORDER_COLOR
                    &border_none as *const _ as *const std::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );
                let no_round: u32 = 1; // DWMWCP_DONOTROUND
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(33), // DWMWA_WINDOW_CORNER_PREFERENCE
                    &no_round as *const _ as *const std::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
    }
}

/// Position and show the stack_bar window in physical pixels without stealing focus,
/// using the exact same SetWindowPos flow as the "main" taskbar window.
fn position_and_show(win: &tauri::WebviewWindow, bar_rect: (i32, i32, i32, i32)) {
    let (x, y, w, h) = bar_rect;
    let _ = win.show();

    if let Ok(hwnd_raw) = win.hwnd() {
        let hwnd = HWND(hwnd_raw.0);
        unsafe {
            let mut rect_window = RECT::default();
            let mut rect_client = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rect_window);
            let _ = GetClientRect(hwnd, &mut rect_client);

            let border_w =
                (rect_window.right - rect_window.left) - (rect_client.right - rect_client.left);
            let border_h =
                (rect_window.bottom - rect_window.top) - (rect_client.bottom - rect_client.top);

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w.max(100) + border_w,
                h.max(20) + border_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

/// Update (show/reposition/emit) or clear/hide the stack tab-bar for the given desktop.
pub fn update_stack_bar(app: &tauri::AppHandle, desktop: i32, stack_state: Option<StackState>) {
    let state = app.state::<AppState>();

    match stack_state {
        Some(st) if st.windows.len() >= 2 => {
            // Cancel an active tab drag if its source window left the stack
            if IS_TAB_DRAGGING.load(Ordering::Relaxed) {
                let still_in_stack = ACTIVE_TAB_DRAG
                    .lock()
                    .ok()
                    .and_then(|g| {
                        g.as_ref().map(|d| {
                            d.desktop == desktop
                                && st.windows.iter().any(|w| w.hwnd == d.source_hwnd)
                        })
                    })
                    .unwrap_or(false);
                if !still_in_stack {
                    cancel_tab_drag();
                }
            }

            let bar_rect = st.bar_rect;
            {
                let mut stacks = state.stack_states.lock().unwrap();
                stacks.insert(desktop, st.clone());
            }

            if let Some(win) = app.get_webview_window("stack_bar") {
                position_and_show(&win, bar_rect);
                let _ = win.emit("stack-updated", &st);
            }
        }
        _ => {
            {
                let mut stacks = state.stack_states.lock().unwrap();
                stacks.remove(&desktop);
            }
            hide_stack_bar(app);
        }
    }
}

/// Hide the stack tab-bar window if it exists.
pub fn hide_stack_bar(app: &tauri::AppHandle) {
    cancel_tab_drag();
    if let Some(win) = app.get_webview_window("stack_bar") {
        let _ = win.hide();
    }
}

/// Synchronize the stack tab-bar visibility and contents when switching virtual desktops.
pub fn sync_stack_bar_for_desktop(app: &tauri::AppHandle, desktop: i32) {
    cancel_tab_drag();
    let state = app.state::<AppState>();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(TilingMode::Free);

    if mode == TilingMode::Free {
        hide_stack_bar(app);
        return;
    }

    let hwnds: Vec<isize> = {
        let stacks = state.stack_states.lock().unwrap();
        match stacks.get(&desktop) {
            Some(st) if st.windows.len() >= 2 => st.windows.iter().map(|w| w.hwnd).collect(),
            _ => Vec::new(),
        }
    };
    let latest: Vec<(isize, String)> = hwnds
        .into_iter()
        .filter_map(|h| fetch_window_title(h).map(|t| (h, t)))
        .collect();

    let stack_opt = {
        let mut stacks = state.stack_states.lock().unwrap();
        if let Some(st) = stacks.get_mut(&desktop) {
            if !latest.is_empty() {
                apply_title_updates(&mut st.windows, &latest);
            }
            Some(st.clone())
        } else {
            None
        }
    };
    match stack_opt {
        Some(st) if st.windows.len() >= 2 => {
            if let Some(win) = app.get_webview_window("stack_bar") {
                // Hide before re-showing so Windows 11 places the window on the newly active virtual desktop
                let _ = win.hide();
                position_and_show(&win, st.bar_rect);
                let _ = win.emit("stack-updated", &st);
            }
        }
        _ => {
            hide_stack_bar(app);
        }
    }
}

/// Notify the tab-bar when another stacked window becomes foreground (e.g. via Alt+Tab or taskbar).
pub fn notify_foreground_changed(app: &tauri::AppHandle, fg_hwnd: isize) {
    let state = app.state::<AppState>();
    let desktop = *state.current_desktop.lock().unwrap();

    let updated = {
        let mut stacks = state.stack_states.lock().unwrap();
        if let Some(st) = stacks.get_mut(&desktop) {
            if st.active_hwnd != fg_hwnd && st.windows.iter().any(|w| w.hwnd == fg_hwnd) {
                st.active_hwnd = fg_hwnd;
                Some(st.clone())
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(st) = updated {
        if let Some(win) = app.get_webview_window("stack_bar") {
            let _ = win.emit("stack-updated", &st);
        }
    }
}

/// Read the current title bar text of an external window via `GetWindowTextW`.
/// Returns `None` if the window is no longer valid or its title is empty/whitespace.
fn fetch_window_title(hwnd_raw: isize) -> Option<String> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len <= 0 {
            return None;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            None
        } else {
            Some(title)
        }
    }
}

/// Apply updated window titles to `items`. Returns `true` if any item's title changed.
fn apply_title_updates(items: &mut [StackWindowItem], latest_titles: &[(isize, String)]) -> bool {
    let mut changed = false;
    for item in items.iter_mut() {
        if let Some((_, new_title)) = latest_titles.iter().find(|(h, _)| *h == item.hwnd) {
            let trimmed = new_title.trim();
            if !trimmed.is_empty() && item.title != trimmed {
                item.title = trimmed.to_string();
                changed = true;
            }
        }
    }
    changed
}

/// Poll the live window titles of all stacked windows on the current desktop and
/// emit `stack-updated` to the tab-bar only when at least one title has changed.
pub fn refresh_stack_titles(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let desktop = *state.current_desktop.lock().unwrap();

    // Snapshot HWNDs while holding the lock briefly, then query Win32 outside the lock
    let hwnds: Vec<isize> = {
        let stacks = state.stack_states.lock().unwrap();
        match stacks.get(&desktop) {
            Some(st) if st.windows.len() >= 2 => st.windows.iter().map(|w| w.hwnd).collect(),
            _ => return,
        }
    };

    let latest: Vec<(isize, String)> = hwnds
        .into_iter()
        .filter_map(|h| fetch_window_title(h).map(|t| (h, t)))
        .collect();
    if latest.is_empty() {
        return;
    }

    let updated = {
        let mut stacks = state.stack_states.lock().unwrap();
        if let Some(st) = stacks.get_mut(&desktop) {
            if apply_title_updates(&mut st.windows, &latest) {
                Some(st.clone())
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(st) = updated {
        if let Some(win) = app.get_webview_window("stack_bar") {
            let _ = win.emit("stack-updated", &st);
        }
    }
}

#[tauri::command]
pub fn get_stack_state(state: State<AppState>) -> Option<StackState> {
    let desktop = *state.current_desktop.lock().unwrap();
    state.stack_states.lock().unwrap().get(&desktop).cloned()
}

#[tauri::command]
pub fn select_stack_window(
    app: tauri::AppHandle,
    state: State<AppState>,
    hwnd: isize,
) -> Result<(), String> {
    let target = HWND(hwnd as *mut std::ffi::c_void);
    let is_valid = unsafe { IsWindow(target).as_bool() };
    if !is_valid {
        // Window was closed; re-tile to clean up stack
        crate::commands::apply_tiling_internal(&app);
        return Ok(());
    }

    let desktop = *state.current_desktop.lock().unwrap();
    let updated_state = {
        let mut stacks = state.stack_states.lock().unwrap();
        let st = match stacks.get_mut(&desktop) {
            Some(s) => s,
            None => return Ok(()),
        };
        st.active_hwnd = hwnd;
        st.clone()
    };

    let (mx, my, mw, mh) = updated_state.main_rect;

    unsafe {
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        // Bring the selected window to the top of the main-window stack
        let _ = SetWindowPos(target, HWND_TOP, mx, my, mw, mh, SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(target);

        // Keep other stacked windows tucked right behind the newly selected window
        for item in &updated_state.windows {
            if item.hwnd == hwnd {
                continue;
            }
            let other = HWND(item.hwnd as *mut std::ffi::c_void);
            if IsWindow(other).as_bool() && !IsIconic(other).as_bool() {
                let _ = SetWindowPos(
                    other,
                    target,
                    mx,
                    my,
                    mw,
                    mh,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    if let Some(win) = app.get_webview_window("stack_bar") {
        let _ = win.emit("stack-updated", &updated_state);
    }

    Ok(())
}

#[tauri::command]
pub fn close_stack_window(hwnd: isize) {
    unsafe {
        let win_hwnd = HWND(hwnd as *mut std::ffi::c_void);
        let _ = PostMessageW(win_hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

// ─── Tab Drag-and-Drop Swap ─────────────────────────────────────────────────

fn rect_contains(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= rect.0 && x < rect.2 && y >= rect.1 && y < rect.3
}

/// Pure helper: find the frontmost non-stacked candidate window under `(x, y)`
/// unless `(x, y)` falls inside an excluded UI rectangle (e.g. `stack_bar` or `tile_wm` taskbar).
pub fn find_tab_drop_candidate<'a>(
    candidates: &'a [TabDropCandidate],
    excluded_rects: &[(i32, i32, i32, i32)],
    x: i32,
    y: i32,
) -> Option<&'a TabDropCandidate> {
    if excluded_rects.iter().any(|&r| rect_contains(r, x, y)) {
        return None;
    }
    candidates.iter().find(|c| rect_contains(c.rect, x, y))
}

/// Pure helper: compute physical `(width, height)` and `(grab_offset_x, grab_offset_y)`
/// for the floating tab ghost, falling back to estimates from `bar_rect` when not provided.
pub fn compute_tab_ghost_geometry(
    bar_rect: (i32, i32, i32, i32),
    tab_count: usize,
    max_tab_width_px: i32,
    tab_width: Option<i32>,
    tab_height: Option<i32>,
    grab_offset_x: Option<i32>,
    grab_offset_y: Option<i32>,
) -> ((i32, i32), (i32, i32)) {
    let (_, _, bar_w, bar_h) = bar_rect;
    let count = tab_count.max(1) as i32;
    let fallback_w = (bar_w / count).clamp(72, max_tab_width_px.max(72));
    let fallback_h = bar_h.max(20);

    let width = tab_width.filter(|&w| w > 0).unwrap_or(fallback_w);
    let height = tab_height.filter(|&h| h > 0).unwrap_or(fallback_h);

    let ox = grab_offset_x
        .map(|x| x.clamp(0, width))
        .unwrap_or(width / 2);
    let oy = grab_offset_y
        .map(|y| y.clamp(0, height))
        .unwrap_or(height / 2);

    ((width, height), (ox, oy))
}

/// Pure helper: compute top-left `(x, y)` of the floating tab ghost for cursor `(cx, cy)`.
pub fn compute_tab_ghost_origin(cx: i32, cy: i32, grab_offset: (i32, i32)) -> (i32, i32) {
    (cx - grab_offset.0, cy - grab_offset.1)
}

fn resolve_tab_ghost_colors(config: &crate::config::Config) -> ([u8; 3], [u8; 3], [u8; 3]) {
    let active_fg = config.stack_tab_active_fg_rgb;
    let active_bg = config.stack_tab_active_bg_rgb;
    let accent = config.stack_tab_active_accent_rgb;
    if active_fg == active_bg {
        let [r, g, b, _] = config.stack_tab_bg_rgba;
        ([r, g, b], active_fg, accent)
    } else {
        (active_bg, active_fg, accent)
    }
}

fn resolve_tab_accent_on_top(config: &crate::config::Config) -> bool {
    config.normalized_stack_tab_active_accent_position() == "top"
}

/// Pure helper: compute `(accent_rect, (content_top, content_bottom))` for the floating tab ghost.
fn compute_drag_ghost_rects(
    rc: (i32, i32, i32, i32),
    line_h: i32,
    accent_on_top: bool,
) -> ((i32, i32, i32, i32), (i32, i32)) {
    let (left, top, right, bottom) = rc;
    let clamped_h = line_h.max(0).min((bottom - top).max(0));
    if accent_on_top {
        let accent_bottom = top + clamped_h;
        ((left, top, right, accent_bottom), (accent_bottom, bottom))
    } else {
        let accent_top = bottom - clamped_h;
        ((left, accent_top, right, bottom), (top, accent_top))
    }
}

fn clear_drag_ghost_icon() {
    if let Ok(mut vis) = DRAG_GHOST_VISUAL.lock() {
        let old = std::mem::replace(&mut vis.hicon, 0);
        if old != 0 {
            unsafe {
                let _ = DestroyIcon(HICON(old as *mut std::ffi::c_void));
            }
        }
    }
}

/// Returns true while a stack tab drag session is actively in progress.
pub fn is_tab_dragging() -> bool {
    if !IS_TAB_DRAGGING.load(Ordering::Relaxed) {
        return false;
    }
    if let Ok(mut guard) = ACTIVE_TAB_DRAG.lock() {
        if let Some(ref drag) = *guard {
            if drag.started_at.elapsed() > TAB_DRAG_SAFETY_TIMEOUT {
                *guard = None;
                IS_TAB_DRAGGING.store(false, Ordering::Relaxed);
                post_hide_drop_overlay();
                post_hide_drag_ghost();
                clear_drag_ghost_icon();
                emit_tab_drag_end();
                return false;
            }
            return true;
        }
    }
    IS_TAB_DRAGGING.store(false, Ordering::Relaxed);
    false
}

/// Cancel an active tab drag (e.g. via Esc key, right-click, or desktop switch).
pub fn cancel_tab_drag() -> bool {
    if !IS_TAB_DRAGGING.load(Ordering::Relaxed) {
        return false;
    }
    let had_drag = if let Ok(mut guard) = ACTIVE_TAB_DRAG.lock() {
        guard.take().is_some()
    } else {
        false
    };
    IS_TAB_DRAGGING.store(false, Ordering::Relaxed);
    if had_drag {
        post_hide_drop_overlay();
        post_hide_drag_ghost();
        clear_drag_ghost_icon();
        emit_tab_drag_end();
    }
    had_drag
}

/// Update drop target highlight overlay and floating tab ghost while dragging a tab across the screen.
pub fn handle_tab_drag_move(pt: POINT) {
    let (ghost_move, drop_action) = {
        let mut guard = match ACTIVE_TAB_DRAG.try_lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some(ref mut drag) = *guard else {
            IS_TAB_DRAGGING.store(false, Ordering::Relaxed);
            return;
        };

        let next_origin = compute_tab_ghost_origin(pt.x, pt.y, drag.ghost_grab_offset);
        let ghost_move = if drag.ghost_pos != Some(next_origin) {
            drag.ghost_pos = Some(next_origin);
            Some((
                next_origin.0,
                next_origin.1,
                drag.ghost_size.0,
                drag.ghost_size.1,
            ))
        } else {
            None
        };

        let next_cand =
            find_tab_drop_candidate(&drag.candidates, &drag.excluded_rects, pt.x, pt.y).cloned();
        let next_hwnd = next_cand.as_ref().map(|c| c.hwnd);
        let drop_action = if next_hwnd != drag.hovered_target {
            drag.hovered_target = next_hwnd;
            Some(next_cand.map(|c| (c.rect, drag.accent_rgb)))
        } else {
            None
        };

        (ghost_move, drop_action)
    };

    if let Some(action) = drop_action {
        match action {
            Some((rect, accent_rgb)) => {
                if let Ok(mut vis) = DROP_OVERLAY_VISUAL.try_lock() {
                    vis.rect = rect;
                    vis.accent_rgb = accent_rgb;
                }
                post_show_drop_overlay();
            }
            None => {
                post_hide_drop_overlay();
            }
        }
    }

    if let Some((gx, gy, gw, gh)) = ghost_move {
        if let Ok(mut vis) = DRAG_GHOST_VISUAL.try_lock() {
            vis.x = gx;
            vis.y = gy;
            vis.width = gw;
            vis.height = gh;
        }
        post_show_or_move_drag_ghost();
    }
}

/// Complete a tab drag when `WM_LBUTTONUP` is observed by the global mouse hook.
pub fn handle_tab_drag_drop(pt: POINT) {
    let completed = {
        let mut guard = match ACTIVE_TAB_DRAG.lock() {
            Ok(g) => g,
            Err(_) => {
                IS_TAB_DRAGGING.store(false, Ordering::Relaxed);
                post_hide_drop_overlay();
                post_hide_drag_ghost();
                clear_drag_ghost_icon();
                emit_tab_drag_end();
                return;
            }
        };
        guard.take()
    };

    IS_TAB_DRAGGING.store(false, Ordering::Relaxed);
    post_hide_drop_overlay();
    post_hide_drag_ghost();
    clear_drag_ghost_icon();
    emit_tab_drag_end();

    let Some(drag) = completed else {
        return;
    };

    let Some(app_handle) = get_app_handle() else {
        return;
    };

    std::thread::spawn(move || {
        complete_tab_drop(&app_handle, drag.source_hwnd, (pt.x, pt.y));
    });
}

fn get_app_handle() -> Option<tauri::AppHandle> {
    TAB_DRAG_APP_HANDLE
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
}

fn emit_tab_drag_end() {
    if let Some(app) = get_app_handle() {
        if let Some(win) = app.get_webview_window("stack_bar") {
            let _ = win.emit("stack-tab-drag-end", ());
        }
    }
}

fn is_primary_mouse_button_down() -> bool {
    unsafe {
        let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let vk = if swapped { VK_RBUTTON } else { VK_LBUTTON };
        (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
    }
}

fn collect_excluded_ui_rects(app: &tauri::AppHandle) -> Vec<(i32, i32, i32, i32)> {
    let mut rects = Vec::new();
    for (_, win) in app.webview_windows() {
        if let Ok(hwnd_raw) = win.hwnd() {
            let hwnd = HWND(hwnd_raw.0);
            unsafe {
                if IsWindowVisible(hwnd).as_bool() {
                    let mut r = RECT::default();
                    if GetWindowRect(hwnd, &mut r).is_ok() {
                        rects.push((r.left, r.top, r.right, r.bottom));
                    }
                }
            }
        }
    }
    rects
}

fn is_cursor_blocked_by_ui_or_topmost(pt: POINT) -> bool {
    unsafe {
        let win_at_pt = WindowFromPoint(pt);
        if win_at_pt.is_invalid() {
            return false;
        }
        let root = GetAncestor(win_at_pt, GA_ROOT);
        let root = if !root.is_invalid() { root } else { win_at_pt };

        // Never drop through tile_wm's own UI windows (stack_bar, main taskbar, menu, etc.)
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(root, Some(&mut pid));
        if pid == std::process::id() {
            return true;
        }

        // Never drop onto topmost overlays (Windows taskbar, Start menu, notifications)
        let ex_style = GetWindowLongW(root, GWL_EXSTYLE);
        if (ex_style & (WS_EX_TOPMOST.0 as i32)) != 0 {
            return true;
        }

        // Never swap a tiled window hidden behind a maximized window
        if IsZoomed(root).as_bool() {
            return true;
        }

        false
    }
}

fn complete_tab_drop(app: &tauri::AppHandle, source_hwnd: isize, drop_cursor: (i32, i32)) {
    let state = app.state::<AppState>();
    let desktop = *state.current_desktop.lock().unwrap();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(TilingMode::Free);
    if mode == TilingMode::Free {
        return;
    }

    let stack_state = state.stack_states.lock().unwrap().get(&desktop).cloned();
    let Some(ref st) = stack_state else {
        return;
    };
    if st.windows.len() < 2 || !st.windows.iter().any(|w| w.hwnd == source_hwnd) {
        return;
    }

    if is_cursor_blocked_by_ui_or_topmost(POINT {
        x: drop_cursor.0,
        y: drop_cursor.1,
    }) {
        return;
    }

    let config = state.config.lock().unwrap().clone();
    let exclude_titles = config.effective_exclude_titles();
    let tileable: Vec<desktop::WindowInfo> = desktop::get_visible_windows()
        .into_iter()
        .filter(|w| commands::is_tileable_window(w, &config, &exclude_titles))
        .collect();

    if !tileable.iter().any(|w| w.hwnd == source_hwnd) {
        return;
    }

    if let Some(target_hwnd) =
        crate::win_event::resolve_drop_target(source_hwnd, drop_cursor, &tileable, Some(st))
    {
        commands::swap_windows_internal(app, source_hwnd, target_hwnd);
    }
}

#[tauri::command]
pub fn start_stack_tab_drag(
    app: tauri::AppHandle,
    state: State<AppState>,
    hwnd: isize,
    tab_width: Option<i32>,
    tab_height: Option<i32>,
    grab_offset_x: Option<i32>,
    grab_offset_y: Option<i32>,
    scale: Option<f64>,
) -> Result<(), String> {
    let _ = TAB_DRAG_APP_HANDLE.set(Mutex::new(app.clone()));
    cancel_tab_drag();

    let desktop = *state.current_desktop.lock().unwrap();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(TilingMode::Free);
    if mode == TilingMode::Free {
        return Ok(());
    }

    let stack_state = state.stack_states.lock().unwrap().get(&desktop).cloned();
    let Some(st) = stack_state else {
        return Ok(());
    };
    if st.windows.len() < 2 || !st.windows.iter().any(|w| w.hwnd == hwnd) {
        return Ok(());
    }

    // Handle ultra-fast drag-and-release before IPC arrived
    if !is_primary_mouse_button_down() {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        emit_tab_drag_end();
        let app_clone = app.clone();
        std::thread::spawn(move || {
            complete_tab_drop(&app_clone, hwnd, (pt.x, pt.y));
        });
        return Ok(());
    }

    let stack_hwnds: HashSet<isize> = st.windows.iter().map(|w| w.hwnd).collect();
    let config = state.config.lock().unwrap().clone();
    let exclude_titles = config.effective_exclude_titles();
    let candidates: Vec<TabDropCandidate> = desktop::get_visible_windows()
        .into_iter()
        .filter(|w| {
            !w.is_minimized
                && !stack_hwnds.contains(&w.hwnd)
                && commands::is_tileable_window(w, &config, &exclude_titles)
        })
        .map(|w| TabDropCandidate {
            hwnd: w.hwnd,
            rect: w.rect,
        })
        .collect();

    let excluded_rects = collect_excluded_ui_rects(&app);

    let effective_scale = scale
        .filter(|&s| s.is_finite() && s > 0.0)
        .or_else(|| {
            app.get_webview_window("stack_bar")
                .and_then(|w| w.scale_factor().ok())
                .filter(|&s| s > 0.0)
        })
        .unwrap_or(1.0);
    let max_tab_width_px =
        (config.stack_tab_max_width.max(72) as f64 * effective_scale).round() as i32;
    let (ghost_size, ghost_grab_offset) = compute_tab_ghost_geometry(
        st.bar_rect,
        st.windows.len(),
        max_tab_width_px,
        tab_width,
        tab_height,
        grab_offset_x,
        grab_offset_y,
    );

    let tab_title = st
        .windows
        .iter()
        .find(|w| w.hwnd == hwnd)
        .map(|w| {
            let trimmed = w.title.trim();
            if !trimmed.is_empty() {
                trimmed.to_string()
            } else {
                let proc_label = w
                    .process_name
                    .trim_end_matches(".exe")
                    .trim_end_matches(".EXE");
                if !proc_label.is_empty() {
                    proc_label.to_string()
                } else {
                    "Window".to_string()
                }
            }
        })
        .unwrap_or_else(|| "Window".to_string());

    let hicon = desktop::get_hwnd_hicon_owned(hwnd).unwrap_or(0);
    let (bg_rgb, fg_rgb, accent_rgb) = resolve_tab_ghost_colors(&config);
    let accent_on_top = resolve_tab_accent_on_top(&config);

    if let Ok(mut vis) = DRAG_GHOST_VISUAL.lock() {
        let prev_icon = std::mem::replace(&mut vis.hicon, hicon);
        if prev_icon != 0 {
            unsafe {
                let _ = DestroyIcon(HICON(prev_icon as *mut std::ffi::c_void));
            }
        }
        vis.width = ghost_size.0;
        vis.height = ghost_size.1;
        vis.title = tab_title;
        vis.bg_rgb = bg_rgb;
        vis.fg_rgb = fg_rgb;
        vis.accent_rgb = accent_rgb;
        vis.accent_on_top = accent_on_top;
        vis.font_size = config.stack_tab_font_size.max(8);
        vis.scale = effective_scale;
        vis.needs_repaint = true;
    } else if hicon != 0 {
        unsafe {
            let _ = DestroyIcon(HICON(hicon as *mut std::ffi::c_void));
        }
    }

    if let Ok(mut guard) = ACTIVE_TAB_DRAG.lock() {
        *guard = Some(ActiveTabDrag {
            desktop,
            source_hwnd: hwnd,
            candidates,
            excluded_rects,
            accent_rgb: config.stack_tab_active_bg_rgb,
            hovered_target: None,
            ghost_size,
            ghost_grab_offset,
            ghost_pos: None,
            started_at: Instant::now(),
        });
    } else {
        clear_drag_ghost_icon();
        return Ok(());
    }

    IS_TAB_DRAGGING.store(true, Ordering::Relaxed);

    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    handle_tab_drag_move(pt);

    Ok(())
}

#[tauri::command]
pub fn finish_stack_tab_drag(app: tauri::AppHandle, hwnd: isize) {
    if !IS_TAB_DRAGGING.load(Ordering::Relaxed) {
        return;
    }
    let completed = {
        let mut guard = match ACTIVE_TAB_DRAG.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        match guard.as_ref() {
            Some(d) if d.source_hwnd == hwnd => guard.take(),
            _ => None,
        }
    };
    let Some(drag) = completed else {
        return;
    };

    IS_TAB_DRAGGING.store(false, Ordering::Relaxed);
    post_hide_drop_overlay();
    post_hide_drag_ghost();
    clear_drag_ghost_icon();
    emit_tab_drag_end();

    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    std::thread::spawn(move || {
        complete_tab_drop(&app, drag.source_hwnd, (pt.x, pt.y));
    });
}

#[tauri::command]
pub fn cancel_stack_tab_drag() {
    cancel_tab_drag();
}

// ─── Native Win32 Drop-Target Highlight & Tab Drag Ghost Overlays ───────────

unsafe fn configure_overlay_dwm(hwnd: HWND) {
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
}

/// Create the click-through layered overlay windows on the `spacing_resize` message-loop thread.
pub unsafe fn init_drop_overlay() {
    let class_name = w!("tile_wm_tab_drop_overlay");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(drop_overlay_wnd_proc),
        hInstance: HINSTANCE::default(),
        lpszClassName: class_name,
        ..Default::default()
    };
    let _ = RegisterClassExW(&wc);

    if let Ok(hwnd) = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
        class_name,
        w!(""),
        WS_POPUP,
        0,
        0,
        100,
        100,
        None,
        None,
        HINSTANCE::default(),
        None,
    ) {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), DROP_OVERLAY_ALPHA, LWA_ALPHA);
        configure_overlay_dwm(hwnd);
        DROP_OVERLAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    }

    let ghost_class = w!("tile_wm_tab_drag_ghost");
    let ghost_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(drag_ghost_wnd_proc),
        hInstance: HINSTANCE::default(),
        lpszClassName: ghost_class,
        ..Default::default()
    };
    let _ = RegisterClassExW(&ghost_wc);

    if let Ok(ghost_hwnd) = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
        ghost_class,
        w!(""),
        WS_POPUP,
        0,
        0,
        160,
        28,
        None,
        None,
        HINSTANCE::default(),
        None,
    ) {
        let _ = SetLayeredWindowAttributes(ghost_hwnd, COLORREF(0), DRAG_GHOST_ALPHA, LWA_ALPHA);
        configure_overlay_dwm(ghost_hwnd);
        DRAG_GHOST_HWND.store(ghost_hwnd.0 as isize, Ordering::SeqCst);
    }
}

/// Destroy the drop-target and drag-ghost overlay windows on message-loop exit.
pub unsafe fn destroy_drop_overlay() {
    let raw = DROP_OVERLAY_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        let _ = DestroyWindow(HWND(raw as *mut std::ffi::c_void));
    }
    let ghost_raw = DRAG_GHOST_HWND.swap(0, Ordering::SeqCst);
    if ghost_raw != 0 {
        let _ = DestroyWindow(HWND(ghost_raw as *mut std::ffi::c_void));
    }
    clear_drag_ghost_icon();
}

fn post_show_drop_overlay() {
    let raw = DROP_OVERLAY_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut std::ffi::c_void),
                WM_APP_SHOW_DROP_OVERLAY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn post_hide_drop_overlay() {
    let raw = DROP_OVERLAY_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut std::ffi::c_void),
                WM_APP_HIDE_DROP_OVERLAY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn post_show_or_move_drag_ghost() {
    let raw = DRAG_GHOST_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut std::ffi::c_void),
                WM_APP_SHOW_OR_MOVE_DRAG_GHOST,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn post_hide_drag_ghost() {
    let raw = DRAG_GHOST_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut std::ffi::c_void),
                WM_APP_HIDE_DRAG_GHOST,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn rgb_to_colorref(rgb: [u8; 3]) -> COLORREF {
    COLORREF((rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16))
}

unsafe extern "system" fn drop_overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_SHOW_DROP_OVERLAY => {
            let rect = match DROP_OVERLAY_VISUAL.lock() {
                Ok(v) => v.rect,
                Err(_) => return LRESULT(0),
            };
            let w = (rect.2 - rect.0).max(1);
            let h = (rect.3 - rect.1).max(1);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                rect.0,
                rect.1,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(hwnd, None, true);

            // Keep the floating tab ghost above the drop-target highlight overlay
            let ghost_raw = DRAG_GHOST_HWND.load(Ordering::Relaxed);
            if ghost_raw != 0 {
                let ghost = HWND(ghost_raw as *mut std::ffi::c_void);
                if IsWindowVisible(ghost).as_bool() {
                    let _ = SetWindowPos(
                        ghost,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            LRESULT(0)
        }
        WM_APP_HIDE_DROP_OVERLAY => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let accent = DROP_OVERLAY_VISUAL
                    .lock()
                    .map(|v| v.accent_rgb)
                    .unwrap_or([53, 155, 234]);
                let fill_brush = CreateSolidBrush(rgb_to_colorref(accent));
                let _ = FillRect(hdc, &rc, fill_brush);
                let _ = DeleteObject(fill_brush);

                let border_brush = CreateSolidBrush(rgb_to_colorref([255, 255, 255]));
                for inset in 0..3 {
                    let frame_rc = RECT {
                        left: rc.left + inset,
                        top: rc.top + inset,
                        right: rc.right - inset,
                        bottom: rc.bottom - inset,
                    };
                    let _ = FrameRect(hdc, &frame_rc, border_brush);
                }
                let _ = DeleteObject(border_brush);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

unsafe extern "system" fn drag_ghost_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_SHOW_OR_MOVE_DRAG_GHOST => {
            let (x, y, w, h, repaint) = match DRAG_GHOST_VISUAL.lock() {
                Ok(mut v) => {
                    let rp = v.needs_repaint;
                    v.needs_repaint = false;
                    (v.x, v.y, v.width.max(1), v.height.max(1), rp)
                }
                Err(_) => return LRESULT(0),
            };
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            if repaint {
                let _ = InvalidateRect(hwnd, None, true);
            }
            LRESULT(0)
        }
        WM_APP_HIDE_DRAG_GHOST => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                if let Ok(vis) = DRAG_GHOST_VISUAL.lock() {
                    let scale = vis.scale.max(0.5);
                    let bg_brush = CreateSolidBrush(rgb_to_colorref(vis.bg_rgb));
                    let _ = FillRect(hdc, &rc, bg_brush);
                    let _ = DeleteObject(bg_brush);

                    let border_rgb = [
                        ((vis.bg_rgb[0] as u16 + vis.fg_rgb[0] as u16) / 2) as u8,
                        ((vis.bg_rgb[1] as u16 + vis.fg_rgb[1] as u16) / 2) as u8,
                        ((vis.bg_rgb[2] as u16 + vis.fg_rgb[2] as u16) / 2) as u8,
                    ];
                    let border_brush = CreateSolidBrush(rgb_to_colorref(border_rgb));
                    let _ = FrameRect(hdc, &rc, border_brush);
                    let _ = DeleteObject(border_brush);

                    let line_h = (4.0 * scale).round().max(3.0) as i32;
                    let (accent_tuple, (content_top, content_bottom)) = compute_drag_ghost_rects(
                        (rc.left, rc.top, rc.right, rc.bottom),
                        line_h,
                        vis.accent_on_top,
                    );
                    let accent_rc = RECT {
                        left: accent_tuple.0,
                        top: accent_tuple.1,
                        right: accent_tuple.2,
                        bottom: accent_tuple.3,
                    };
                    let accent_brush = CreateSolidBrush(rgb_to_colorref(vis.accent_rgb));
                    let _ = FillRect(hdc, &accent_rc, accent_brush);
                    let _ = DeleteObject(accent_brush);

                    let pad_x = (8.0 * scale).round().max(4.0) as i32;
                    let gap = (6.0 * scale).round().max(3.0) as i32;
                    let icon_sz = (14.0 * scale).round().max(12.0) as i32;
                    let content_left = rc.left + pad_x;
                    let content_right = (rc.right - pad_x).max(content_left);

                    let mut text_left = content_left;
                    if vis.hicon != 0 && content_right - content_left >= icon_sz {
                        let icon_y =
                            content_top + ((content_bottom - content_top - icon_sz) / 2).max(0);
                        let _ = DrawIconEx(
                            hdc,
                            content_left,
                            icon_y,
                            HICON(vis.hicon as *mut std::ffi::c_void),
                            icon_sz,
                            icon_sz,
                            0,
                            None,
                            DI_NORMAL,
                        );
                        text_left = (content_left + icon_sz + gap).min(content_right);
                    }

                    if !vis.title.is_empty() && content_right > text_left {
                        let _ = SetBkMode(hdc, TRANSPARENT);
                        let _ = SetTextColor(hdc, rgb_to_colorref(vis.fg_rgb));
                        let font_h =
                            -((vis.font_size.max(8) as f64 * scale).round().max(10.0) as i32);
                        let hfont = CreateFontW(
                            font_h,
                            0,
                            0,
                            0,
                            FW_SEMIBOLD.0 as i32,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET.0 as u32,
                            OUT_DEFAULT_PRECIS.0 as u32,
                            CLIP_DEFAULT_PRECIS.0 as u32,
                            CLEARTYPE_QUALITY.0 as u32,
                            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                            w!("Segoe UI"),
                        );
                        let old_font = SelectObject(hdc, hfont);
                        let mut text_rc = RECT {
                            left: text_left,
                            top: content_top,
                            right: content_right,
                            bottom: content_bottom,
                        };
                        let mut wide: Vec<u16> = vis.title.encode_utf16().collect();
                        let _ = DrawTextW(
                            hdc,
                            &mut wide,
                            &mut text_rc,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                        );
                        let _ = SelectObject(hdc, old_font);
                        let _ = DeleteObject(hfont);
                    }
                }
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

    fn make_item(hwnd: isize, title: &str) -> StackWindowItem {
        StackWindowItem {
            hwnd,
            title: title.to_string(),
            process_name: "app.exe".to_string(),
            icon_base64: None,
        }
    }

    #[test]
    fn apply_title_updates_detects_changes_and_ignores_empty_or_unchanged() {
        let mut items = vec![make_item(1, "Page A"), make_item(2, "Editor - foo.rs")];

        // Unchanged titles -> returns false
        assert!(!apply_title_updates(
            &mut items,
            &[
                (1, "Page A".to_string()),
                (2, "Editor - foo.rs".to_string())
            ]
        ));

        // Empty / whitespace title -> ignored, preserves existing title
        assert!(!apply_title_updates(&mut items, &[(1, "   ".to_string())]));
        assert_eq!(items[0].title, "Page A");

        // Changed title -> updates and returns true
        assert!(apply_title_updates(
            &mut items,
            &[
                (1, "Page B - Browser".to_string()),
                (2, "Editor - foo.rs".to_string())
            ]
        ));
        assert_eq!(items[0].title, "Page B - Browser");
        assert_eq!(items[1].title, "Editor - foo.rs");
    }

    #[test]
    fn find_tab_drop_candidate_matches_frontmost_non_stacked_and_skips_excluded() {
        let candidates = vec![
            TabDropCandidate {
                hwnd: 20,
                rect: (965, 40, 1910, 550),
            },
            TabDropCandidate {
                hwnd: 30,
                rect: (965, 560, 1910, 1070),
            },
        ];
        let excluded = vec![
            (10, 40, 955, 68),    // stack_bar
            (1000, 40, 1400, 80), // main taskbar overlapping top of candidate 20
        ];

        // Inside candidate 20 -> returns 20
        assert_eq!(
            find_tab_drop_candidate(&candidates, &excluded, 1500, 200).map(|c| c.hwnd),
            Some(20)
        );
        // Inside candidate 30 -> returns 30
        assert_eq!(
            find_tab_drop_candidate(&candidates, &excluded, 1200, 700).map(|c| c.hwnd),
            Some(30)
        );
        // Inside main stack area (not in candidates) -> None
        assert_eq!(
            find_tab_drop_candidate(&candidates, &excluded, 400, 300),
            None
        );
        // Over tile_wm taskbar overlapping candidate 20 -> None
        assert_eq!(
            find_tab_drop_candidate(&candidates, &excluded, 1100, 60),
            None
        );
        // Over gap between candidates -> None
        assert_eq!(
            find_tab_drop_candidate(&candidates, &excluded, 1200, 555),
            None
        );
    }

    #[test]
    fn compute_tab_ghost_geometry_uses_measured_tab_size_and_clamps_grab_offset() {
        let bar_rect = (10, 40, 945, 28);

        // Uses exact tab dimensions & grab offset when provided
        assert_eq!(
            compute_tab_ghost_geometry(bar_rect, 3, 240, Some(180), Some(28), Some(42), Some(14)),
            ((180, 28), (42, 14))
        );

        // Clamps out-of-bounds grab offset inside the tab
        assert_eq!(
            compute_tab_ghost_geometry(bar_rect, 3, 240, Some(180), Some(28), Some(500), Some(-4)),
            ((180, 28), (180, 0))
        );

        // Falls back to estimated tab width / height and centered grab offset when omitted
        assert_eq!(
            compute_tab_ghost_geometry(bar_rect, 2, 240, None, None, None, None),
            ((240, 28), (120, 14))
        );
        assert_eq!(
            compute_tab_ghost_geometry(bar_rect, 10, 240, None, None, None, None),
            ((94, 28), (47, 14))
        );

        // Ghost origin tracks cursor minus grab offset
        assert_eq!(compute_tab_ghost_origin(600, 300, (42, 14)), (558, 286));
    }

    #[test]
    fn resolve_tab_ghost_colors_uses_separate_active_accent() {
        let mut cfg = crate::config::Config::default();
        assert_eq!(cfg.stack_tab_active_accent_rgb, [128, 212, 178]);
        assert_eq!(
            resolve_tab_ghost_colors(&cfg),
            ([32, 32, 32], [255, 255, 255], [128, 212, 178])
        );

        // When active fg == active bg, fallback bg is stack_tab_bg_rgba RGB while preserving accent
        cfg.stack_tab_bg_rgba = [44, 55, 66, 0];
        cfg.stack_tab_active_bg_rgb = cfg.stack_tab_active_fg_rgb;
        cfg.stack_tab_active_accent_rgb = [10, 20, 30];
        assert_eq!(
            resolve_tab_ghost_colors(&cfg),
            ([44, 55, 66], [255, 255, 255], [10, 20, 30])
        );
    }

    #[test]
    fn resolve_tab_accent_position_and_ghost_rects_default_to_bottom() {
        let mut cfg = crate::config::Config::default();
        assert!(!resolve_tab_accent_on_top(&cfg));
        assert_eq!(
            compute_drag_ghost_rects((0, 0, 180, 28), 4, false),
            ((0, 24, 180, 28), (0, 24))
        );

        cfg.stack_tab_active_accent_position = "top".to_string();
        assert!(resolve_tab_accent_on_top(&cfg));
        assert_eq!(
            compute_drag_ghost_rects((0, 0, 180, 28), 4, true),
            ((0, 0, 180, 4), (4, 28))
        );
    }
}
