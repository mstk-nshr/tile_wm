//! Floating tab-bar window positioned at the top edge of the main tiled window
//! when leftover windows are stacked underneath it.

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::tiling::TilingMode;
use crate::AppState;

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
pub fn update_stack_bar(
    app: &tauri::AppHandle,
    desktop: i32,
    stack_state: Option<StackState>,
) {
    let state = app.state::<AppState>();

    match stack_state {
        Some(st) if st.windows.len() >= 2 => {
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
    if let Some(win) = app.get_webview_window("stack_bar") {
        let _ = win.hide();
    }
}

/// Synchronize the stack tab-bar visibility and contents when switching virtual desktops.
pub fn sync_stack_bar_for_desktop(app: &tauri::AppHandle, desktop: i32) {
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
            &[(1, "Page A".to_string()), (2, "Editor - foo.rs".to_string())]
        ));

        // Empty / whitespace title -> ignored, preserves existing title
        assert!(!apply_title_updates(&mut items, &[(1, "   ".to_string())]));
        assert_eq!(items[0].title, "Page A");

        // Changed title -> updates and returns true
        assert!(apply_title_updates(
            &mut items,
            &[(1, "Page B - Browser".to_string()), (2, "Editor - foo.rs".to_string())]
        ));
        assert_eq!(items[0].title, "Page B - Browser");
        assert_eq!(items[1].title, "Editor - foo.rs");
    }
}
