use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, RECT, RPC_E_CHANGED_MODE};
use windows::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily, PackageFamilyNameFromFullName,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
};
use windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Primary monitor work area (excludes the Windows taskbar): (x, y, w, h).
fn primary_work_area() -> (i32, i32, i32, i32) {
    let mut rc = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rc as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if ok && rc.right > rc.left && rc.bottom > rc.top {
        (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top)
    } else {
        unsafe {
            (
                0,
                0,
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
            )
        }
    }
}

use crate::config;
use crate::desktop;
use crate::tiling;
use crate::AppState;

const MENU_WIDTH: i32 = 240;
const MENU_HEIGHT: i32 = 340;
const MENU_OFFSET_X: i32 = 20; // メインウィンドウ左端からのオフセット（メニューボタンの位置に合わせる）
const MENU_OFFSET_Y: i32 = 4; // メインウィンドウ下端からのオフセット

fn default_stack_tab_active_accent_rgb() -> [u8; 3] {
    [128, 212, 178]
}

fn default_stack_tab_bg_rgba() -> [u8; 4] {
    [32, 32, 32, 128]
}

fn default_stack_tab_active_accent_position() -> String {
    "bottom".to_string()
}

#[derive(Serialize, Deserialize)]
pub struct ConfigResponse {
    pub bar_height: i32,
    pub split_ratio_x: i32,
    pub split_ratio_y: i32,
    pub exclude_titles: Vec<String>,
    pub exclude_processes: Vec<String>,
    pub window_x: i32,
    pub window_y: i32,
    pub window_bg_rgba: [u8; 4],
    pub button_fg_rgb: [u8; 3],
    pub button_bg_rgb: [u8; 3],
    pub button_highlight_fg_rgb: [u8; 3],
    pub button_highlight_bg_rgb: [u8; 3],
    pub flip_main: bool,
    pub min_window_height: i32,
    pub top_spacing: i32,
    pub bottom_spacing: i32,
    pub left_spacing: i32,
    pub right_spacing: i32,
    pub inner_spacing: i32,
    pub stack_enabled: bool,
    pub stack_bar_height: i32,
    pub stack_bar_bg_rgba: [u8; 4],
    pub stack_tab_fg_rgb: [u8; 3],
    #[serde(default = "default_stack_tab_bg_rgba")]
    pub stack_tab_bg_rgba: [u8; 4],
    pub stack_tab_active_fg_rgb: [u8; 3],
    pub stack_tab_active_bg_rgb: [u8; 3],
    #[serde(default = "default_stack_tab_active_accent_rgb")]
    pub stack_tab_active_accent_rgb: [u8; 3],
    #[serde(default = "default_stack_tab_active_accent_position")]
    pub stack_tab_active_accent_position: String,
    pub stack_tab_max_width: i32,
    pub stack_tab_font_size: i32,
    #[serde(default)]
    pub tile_layouts: Option<Vec<String>>,
    pub apps: Vec<config::AppConfig>,
}

#[tauri::command]
pub fn get_config(state: State<AppState>) -> ConfigResponse {
    let config = state.config.lock().unwrap();
    ConfigResponse {
        bar_height: config.bar_height,
        split_ratio_x: config.split_ratio_x,
        split_ratio_y: config.split_ratio_y,
        exclude_titles: config.exclude_titles.clone(),
        exclude_processes: config.exclude_processes.clone(),
        window_x: config.window_x,
        window_y: config.window_y,
        window_bg_rgba: config.window_bg_rgba,
        button_fg_rgb: config.button_fg_rgb,
        button_bg_rgb: config.button_bg_rgb,
        button_highlight_fg_rgb: config.button_highlight_fg_rgb,
        button_highlight_bg_rgb: config.button_highlight_bg_rgb,
        flip_main: config.flip_main,
        min_window_height: config.min_window_height,
        top_spacing: config.top_spacing,
        bottom_spacing: config.bottom_spacing,
        left_spacing: config.left_spacing,
        right_spacing: config.right_spacing,
        inner_spacing: config.inner_spacing,
        stack_enabled: config.stack_enabled,
        stack_bar_height: config.stack_bar_height,
        stack_bar_bg_rgba: config.stack_bar_bg_rgba,
        stack_tab_fg_rgb: config.stack_tab_fg_rgb,
        stack_tab_bg_rgba: config.stack_tab_bg_rgba,
        stack_tab_active_fg_rgb: config.stack_tab_active_fg_rgb,
        stack_tab_active_bg_rgb: config.stack_tab_active_bg_rgb,
        stack_tab_active_accent_rgb: config.stack_tab_active_accent_rgb,
        stack_tab_active_accent_position: config
            .normalized_stack_tab_active_accent_position()
            .to_string(),
        stack_tab_max_width: config.stack_tab_max_width,
        stack_tab_font_size: config.stack_tab_font_size,
        tile_layouts: Some(config.normalized_tile_layouts()),
        apps: config.apps.clone(),
    }
}

#[tauri::command]
pub fn update_config(state: State<AppState>, app: tauri::AppHandle, new_config: ConfigResponse) {
    let old_bar_height;
    let layout_params_changed;
    {
        let mut config = state.config.lock().unwrap();
        old_bar_height = config.bar_height;
        layout_params_changed = config.split_ratio_x != new_config.split_ratio_x
            || config.split_ratio_y != new_config.split_ratio_y
            || config.flip_main != new_config.flip_main
            || config.top_spacing != new_config.top_spacing
            || config.bottom_spacing != new_config.bottom_spacing
            || config.left_spacing != new_config.left_spacing
            || config.right_spacing != new_config.right_spacing
            || config.inner_spacing != new_config.inner_spacing;
        config.bar_height = new_config.bar_height;
        config.split_ratio_x = new_config.split_ratio_x;
        config.split_ratio_y = new_config.split_ratio_y;
        config.exclude_titles = new_config.exclude_titles;
        config.exclude_processes = new_config.exclude_processes;
        config.window_x = new_config.window_x;
        config.window_y = new_config.window_y;
        config.window_bg_rgba = new_config.window_bg_rgba;
        config.button_fg_rgb = new_config.button_fg_rgb;
        config.button_bg_rgb = new_config.button_bg_rgb;
        config.button_highlight_fg_rgb = new_config.button_highlight_fg_rgb;
        config.button_highlight_bg_rgb = new_config.button_highlight_bg_rgb;
        config.flip_main = new_config.flip_main;
        config.min_window_height = new_config.min_window_height;
        config.top_spacing = new_config.top_spacing;
        config.bottom_spacing = new_config.bottom_spacing;
        config.left_spacing = new_config.left_spacing;
        config.right_spacing = new_config.right_spacing;
        config.inner_spacing = new_config.inner_spacing;
        config.stack_enabled = new_config.stack_enabled;
        config.stack_bar_height = new_config.stack_bar_height;
        config.stack_bar_bg_rgba = new_config.stack_bar_bg_rgba;
        config.stack_tab_fg_rgb = new_config.stack_tab_fg_rgb;
        config.stack_tab_bg_rgba = new_config.stack_tab_bg_rgba;
        config.stack_tab_active_fg_rgb = new_config.stack_tab_active_fg_rgb;
        config.stack_tab_active_bg_rgb = new_config.stack_tab_active_bg_rgb;
        config.stack_tab_active_accent_rgb = new_config.stack_tab_active_accent_rgb;
        config.stack_tab_active_accent_position = new_config.stack_tab_active_accent_position;
        config.stack_tab_active_accent_position = config
            .normalized_stack_tab_active_accent_position()
            .to_string();
        config.stack_tab_max_width = new_config.stack_tab_max_width;
        config.stack_tab_font_size = new_config.stack_tab_font_size;
        if let Some(tile_layouts) = new_config.tile_layouts {
            config.tile_layouts = tile_layouts;
            config.tile_layouts = config.normalized_tile_layouts();
        }
        config.apps = new_config.apps;
        config::save_config(&config);
    }

    if layout_params_changed {
        state.active_tiles.lock().unwrap().clear();
        let desktop = *state.current_desktop.lock().unwrap();
        crate::spacing_resize::sync_spacings_for_desktop(&app, desktop);
    }

    if let Some(sb) = app.get_webview_window("stack_bar") {
        let _ = sb.emit("config-updated", ());
    }

    // Resize main window height when bar_height changes (preserve current width)
    if new_config.bar_height != old_bar_height {
        if let Some(window) = app.get_webview_window("main") {
            let scale_factor = window.scale_factor().unwrap_or(1.0);
            let physical_height = (new_config.bar_height as f64 * scale_factor).round() as i32;
            unsafe {
                use windows::Win32::Foundation::{HWND, RECT};
                use windows::Win32::UI::WindowsAndMessaging::*;
                let hwnd = match window.hwnd() {
                    Ok(h) => HWND(h.0),
                    Err(_) => return,
                };

                let mut rect_window = RECT::default();
                let mut rect_client = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect_window);
                let _ = GetClientRect(hwnd, &mut rect_client);

                let border_height =
                    (rect_window.bottom - rect_window.top) - (rect_client.bottom - rect_client.top);

                let adjusted_width = rect_window.right - rect_window.left;
                let adjusted_height = physical_height + border_height;

                let config = state.config.lock().unwrap();
                let x = config.window_x;
                let y = config.window_y;
                drop(config);

                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    adjusted_width,
                    adjusted_height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
}

#[tauri::command]
pub fn get_desktop_apps() -> std::collections::HashMap<i32, Vec<desktop::DesktopApp>> {
    desktop::get_all_desktops_apps()
}

#[tauri::command]
pub fn get_desktops() -> Vec<i32> {
    // レジストリから実際のデスクトップ数を取得し、失敗時はデフォルトの4を使用
    let count = crate::desktop::get_desktop_count().unwrap_or(4);
    (1..=count).collect()
}

#[tauri::command]
pub fn get_current_desktop(state: State<AppState>) -> i32 {
    *state.current_desktop.lock().unwrap()
}

#[tauri::command]
pub fn switch_desktop(number: i32, state: State<AppState>, app: tauri::AppHandle) -> bool {
    let current = *state.current_desktop.lock().unwrap();
    let diff = (number - current).abs();
    if diff == 0 {
        return true;
    }

    let desktops = match winvd::get_desktops() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[tile_wm] switch_desktop: failed to get desktops: {:?}", e);
            return false;
        }
    };

    let target_index = (number - 1) as usize;
    if target_index < desktops.len() {
        if let Err(e) = winvd::switch_desktop(desktops[target_index]) {
            eprintln!("[tile_wm] switch_desktop: failed to switch: {:?}", e);
            return false;
        }
    } else {
        eprintln!(
            "[tile_wm] switch_desktop: index {} out of bounds",
            target_index
        );
        return false;
    }

    *state.current_desktop.lock().unwrap() = number;
    crate::stack_bar::sync_stack_bar_for_desktop(&app, number);
    crate::spacing_resize::sync_spacings_for_desktop(&app, number);
    true
}

#[tauri::command]
pub fn get_tiling_mode(state: State<AppState>) -> String {
    let desktop = *state.current_desktop.lock().unwrap();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(tiling::TilingMode::Free);
    serde_json::to_string(&mode).unwrap_or_default()
}

#[tauri::command]
pub fn set_tiling_mode(state: State<AppState>, app: tauri::AppHandle, mode: String) {
    let new_mode: tiling::TilingMode =
        serde_json::from_str(&mode).unwrap_or(tiling::TilingMode::Free);
    let desktop = *state.current_desktop.lock().unwrap();
    state.tiling_modes.lock().unwrap().insert(desktop, new_mode);
    state.active_tiles.lock().unwrap().remove(&desktop);
    if new_mode == tiling::TilingMode::Free {
        state.window_orders.lock().unwrap().remove(&desktop);
        crate::stack_bar::update_stack_bar(&app, desktop, None);
        crate::spacing_resize::clear_spacings();
    } else {
        state.stack_states.lock().unwrap().remove(&desktop);
    }
}

/// Returns true if a window should be managed by the tiler.
pub fn is_tileable_window(
    w: &desktop::WindowInfo,
    config: &config::Config,
    exclude_titles: &[String],
) -> bool {
    !w.is_cloaked
        && !w.is_topmost
        && !w.process_name.eq_ignore_ascii_case("tile_wm.exe")
        && !config
            .exclude_processes
            .iter()
            .any(|p| w.process_name.contains(p))
        && !exclude_titles.iter().any(|t| w.title.contains(t))
        && (w.rect.3 - w.rect.1) >= config.min_window_height
}

/// Synchronize a persisted per-desktop window order against the currently visible tileable HWNDs.
/// - Removed/closed windows are pruned while preserving the relative order of remaining windows.
/// - Newly appeared windows are appended in ascending HWND order.
pub fn sync_window_order(order: &mut Vec<isize>, visible_hwnds: &[isize]) {
    let visible_set: std::collections::HashSet<isize> = visible_hwnds.iter().copied().collect();
    order.retain(|h| visible_set.contains(h));

    let existing_set: std::collections::HashSet<isize> = order.iter().copied().collect();
    let mut added: Vec<isize> = visible_hwnds
        .iter()
        .copied()
        .filter(|h| !existing_set.contains(h))
        .collect();
    added.sort_unstable();
    order.extend(added);
}

/// Swap two windows in `order` and return `Some(active_stack_override)` if the swap succeeded.
/// When a regular window and a stacked window swap places, `active_stack_override` is set to the
/// window that moved into the stack so it is brought to the front of the stack immediately.
pub fn compute_swap_plan(
    order: &mut [isize],
    source_hwnd: isize,
    target_hwnd: isize,
    tile_count: usize,
    stack_enabled: bool,
) -> Option<Option<isize>> {
    if source_hwnd == target_hwnd {
        return None;
    }
    let idx_src = order.iter().position(|&h| h == source_hwnd)?;
    let idx_dst = order.iter().position(|&h| h == target_hwnd)?;
    order.swap(idx_src, idx_dst);

    let has_stack = stack_enabled && order.len() > tile_count && tile_count > 0;
    let active_stack_override = if has_stack {
        let is_stack_slot = |idx: usize| idx == 0 || idx >= tile_count;
        // After swap: source_hwnd sits at idx_dst, target_hwnd sits at idx_src.
        let src_in_stack = is_stack_slot(idx_dst);
        let dst_in_stack = is_stack_slot(idx_src);
        if src_in_stack && !dst_in_stack {
            Some(source_hwnd)
        } else if dst_in_stack && !src_in_stack {
            Some(target_hwnd)
        } else {
            None
        }
    } else {
        None
    };

    Some(active_stack_override)
}

/// Cycle the window-to-tile assignment so the main region gets a different window.
/// The cycle wraps around based on how many windows are being tiled.
#[tauri::command]
pub fn cycle_tiling_layout(state: State<AppState>) {
    let desktop = *state.current_desktop.lock().unwrap();
    let config = state.config.lock().unwrap().clone();
    let exclude_titles = config.effective_exclude_titles();
    let visible_hwnds: Vec<isize> = desktop::get_visible_windows()
        .iter()
        .filter(|w| is_tileable_window(w, &config, &exclude_titles))
        .map(|w| w.hwnd)
        .collect();

    {
        let mut orders = state.window_orders.lock().unwrap();
        let order = orders.entry(desktop).or_default();
        sync_window_order(order, &visible_hwnds);
        if order.len() >= 2 {
            order.rotate_left(1);
        }
    }

    // Clear previous active stack selection so cycling rotates a new window to the top
    state.stack_states.lock().unwrap().remove(&desktop);
}

/// Swap two managed windows in the current desktop's tiling layout and re-apply tiling.
/// Supports regular↔regular, regular→stack, and stack→regular swaps. No-op in Float mode.
pub fn swap_windows_internal(
    app: &tauri::AppHandle,
    source_hwnd: isize,
    target_hwnd: isize,
) -> bool {
    if source_hwnd == target_hwnd {
        return false;
    }

    let state = app.state::<AppState>();
    let desktop = *state.current_desktop.lock().unwrap();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(tiling::TilingMode::Free);
    if mode == tiling::TilingMode::Free {
        return false;
    }

    let config = state.config.lock().unwrap().clone();
    let exclude_titles = config.effective_exclude_titles();
    let visible_hwnds: Vec<isize> = desktop::get_visible_windows()
        .iter()
        .filter(|w| is_tileable_window(w, &config, &exclude_titles))
        .map(|w| w.hwnd)
        .collect();

    if visible_hwnds.len() < 2 {
        return false;
    }

    let (work_x, work_y, work_w, work_h) = primary_work_area();
    let config_tiling = tiling::TilingConfig {
        monitor_x: work_x,
        monitor_y: work_y,
        monitor_w: work_w,
        monitor_h: work_h,
        split_ratio_x: config.split_ratio_x,
        split_ratio_y: config.split_ratio_y,
        flip_main: config.flip_main,
        top_spacing: config.top_spacing,
        bottom_spacing: config.bottom_spacing,
        left_spacing: config.left_spacing,
        right_spacing: config.right_spacing,
        inner_spacing: config.inner_spacing,
    };
    let tiles = tiling::calculate_tiles(mode, config_tiling, visible_hwnds.len());

    let active_stack_override = {
        let mut orders = state.window_orders.lock().unwrap();
        let order = orders.entry(desktop).or_default();
        sync_window_order(order, &visible_hwnds);
        match compute_swap_plan(
            order,
            source_hwnd,
            target_hwnd,
            tiles.len(),
            config.stack_enabled,
        ) {
            Some(override_hwnd) => override_hwnd,
            None => return false,
        }
    };

    println!(
        "[tile_wm] swap_windows: 0x{:X} <-> 0x{:X} (active_stack_override={:?})",
        source_hwnd, target_hwnd, active_stack_override
    );

    apply_tiling_internal_with_options(
        app,
        FocusBehavior::FocusTarget(source_hwnd),
        active_stack_override,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusBehavior {
    FocusDefault,
    FocusTarget(isize),
    PreserveFocus,
}

/// Apply a completed inner-spacing drag resize to the current desktop's tile layout
/// and reposition all affected tiled windows (including stack_bar / stacked windows)
/// without stealing foreground focus.
pub fn apply_spacing_resize(
    app: &tauri::AppHandle,
    expected_desktop: i32,
    expected_mode: tiling::TilingMode,
    divider: &tiling::SpacingDivider,
    delta: i32,
) -> bool {
    if delta == 0 {
        return false;
    }

    let state = app.state::<AppState>();
    let desktop = *state.current_desktop.lock().unwrap();
    if desktop != expected_desktop {
        return false;
    }
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(tiling::TilingMode::Free);
    if mode != expected_mode || mode == tiling::TilingMode::Free {
        return false;
    }

    let updated = {
        let mut active_map = state.active_tiles.lock().unwrap();
        match active_map.get_mut(&desktop) {
            Some(layout) if layout.mode == mode => {
                if tiling::apply_spacing_delta(&mut layout.tiles, divider, delta) {
                    layout.customized = true;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    };

    if !updated {
        return false;
    }

    println!(
        "[tile_wm] spacing_resize: desktop={}, mode={:?}, axis={:?}, delta={}",
        desktop, mode, divider.axis, delta
    );

    apply_tiling_internal_with_options(app, FocusBehavior::PreserveFocus, None)
}

/// Core tiling logic callable from both the command and background threads.
pub fn apply_tiling_internal(app: &tauri::AppHandle) -> bool {
    apply_tiling_internal_with_options(app, FocusBehavior::FocusDefault, None)
}

/// Core tiling logic that activates & focuses `target_hwnd` (e.g. a newly launched app).
/// If `target_hwnd` is placed in the main-window stack, it becomes the active (topmost)
/// stacked window instead of being tucked behind the previous main window.
pub fn apply_tiling_internal_with_focus(
    app: &tauri::AppHandle,
    target_hwnd: Option<isize>,
) -> bool {
    let focus = match target_hwnd {
        Some(h) => FocusBehavior::FocusTarget(h),
        None => FocusBehavior::FocusDefault,
    };
    apply_tiling_internal_with_options(app, focus, target_hwnd)
}

/// Pure helper: choose which window in the main-window stack should be active (topmost).
/// Priority: explicit override (if in stack) > previous active (if in stack) > main slot (first).
pub fn choose_active_stack_hwnd(
    stack_hwnds: &[isize],
    active_stack_override: Option<isize>,
    prev_active: Option<isize>,
) -> Option<isize> {
    if let Some(ov) = active_stack_override {
        if stack_hwnds.contains(&ov) {
            return Some(ov);
        }
    }
    if let Some(prev) = prev_active {
        if stack_hwnds.contains(&prev) {
            return Some(prev);
        }
    }
    stack_hwnds.first().copied()
}

/// Core tiling logic with optional focus and active-stack-window overrides.
fn apply_tiling_internal_with_options(
    app: &tauri::AppHandle,
    focus_behavior: FocusBehavior,
    active_stack_override: Option<isize>,
) -> bool {
    let state = app.state::<AppState>();
    let desktop = *state.current_desktop.lock().unwrap();
    let mode = state
        .tiling_modes
        .lock()
        .unwrap()
        .get(&desktop)
        .copied()
        .unwrap_or(tiling::TilingMode::Free);
    if mode == tiling::TilingMode::Free {
        state.active_tiles.lock().unwrap().remove(&desktop);
        crate::stack_bar::update_stack_bar(app, desktop, None);
        crate::spacing_resize::clear_spacings();
        return false;
    }
    let config = state.config.lock().unwrap().clone();

    // Get visible windows on current desktop
    let windows = desktop::get_visible_windows();

    // Filter excluded, cloaked, topmost, and too-short windows
    let exclude_titles = config.effective_exclude_titles();
    let filtered_map: std::collections::HashMap<isize, &desktop::WindowInfo> = windows
        .iter()
        .filter(|w| is_tileable_window(w, &config, &exclude_titles))
        .map(|w| (w.hwnd, w))
        .collect();

    let visible_hwnds: Vec<isize> = filtered_map.keys().copied().collect();
    let ordered_hwnds = {
        let mut orders = state.window_orders.lock().unwrap();
        let order = orders.entry(desktop).or_default();
        sync_window_order(order, &visible_hwnds);
        order.clone()
    };

    let ordered: Vec<&desktop::WindowInfo> = ordered_hwnds
        .iter()
        .filter_map(|h| filtered_map.get(h).copied())
        .collect();

    if ordered.is_empty() {
        state.active_tiles.lock().unwrap().remove(&desktop);
        crate::stack_bar::update_stack_bar(app, desktop, None);
        crate::spacing_resize::clear_spacings();
        return false;
    }

    // Get primary monitor work area
    let (work_x, work_y, work_w, work_h) = primary_work_area();

    let config_tiling = tiling::TilingConfig {
        monitor_x: work_x,
        monitor_y: work_y,
        monitor_w: work_w,
        monitor_h: work_h,
        split_ratio_x: config.split_ratio_x,
        split_ratio_y: config.split_ratio_y,
        flip_main: config.flip_main,
        top_spacing: config.top_spacing,
        bottom_spacing: config.bottom_spacing,
        left_spacing: config.left_spacing,
        right_spacing: config.right_spacing,
        inner_spacing: config.inner_spacing,
    };

    let base_tiles = tiling::calculate_tiles(mode, config_tiling, ordered.len());
    let (tiles, customized) = {
        let mut active_map = state.active_tiles.lock().unwrap();
        let (resolved_tiles, is_custom) = match active_map.get(&desktop) {
            Some(prev)
                if prev.customized && prev.mode == mode && prev.tiles.len() == base_tiles.len() =>
            {
                (prev.tiles.clone(), true)
            }
            _ => (base_tiles, false),
        };
        active_map.insert(
            desktop,
            tiling::ActiveTileLayout {
                mode,
                tiles: resolved_tiles.clone(),
                customized: is_custom,
            },
        );
        (resolved_tiles, is_custom)
    };
    let _ = customized;

    let n = tiles.len().min(ordered.len());
    let has_stack = config.stack_enabled && ordered.len() > tiles.len() && !tiles.is_empty();
    let preserve_z = focus_behavior == FocusBehavior::PreserveFocus;

    if has_stack {
        let scale = app
            .get_webview_window("main")
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0);
        let logical_bar_h = config.stack_bar_height.max(16);
        let tab_bar_h = (logical_bar_h as f64 * scale).round() as i32;

        let main_tile = &tiles[0];
        let bar_rect = (main_tile.x, main_tile.y, main_tile.width, tab_bar_h);
        let main_rect = (
            main_tile.x,
            main_tile.y + tab_bar_h,
            main_tile.width,
            (main_tile.height - tab_bar_h).max(100),
        );

        // 1. Position sub-tiled windows (tiles[1..n])
        for (i, tile) in tiles.iter().enumerate().take(n).skip(1) {
            let window_info = ordered[i];
            unsafe {
                let hwnd: HWND = std::mem::transmute(window_info.hwnd);
                if window_info.is_minimized {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let flags = if preserve_z {
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW
                } else {
                    SWP_NOACTIVATE | SWP_SHOWWINDOW
                };
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    tile.x,
                    tile.y,
                    tile.width,
                    tile.height,
                    flags,
                );
            }
        }

        // 2. Collect all windows belonging to the main stack (ordered[0] + leftovers ordered[n..])
        let main_info = ordered[0];

        let mut stack_windows_info = Vec::with_capacity(1 + (ordered.len() - n));
        stack_windows_info.push(main_info);
        for window_info in ordered.iter().skip(n) {
            stack_windows_info.push(*window_info);
        }

        // Choose active stacked window: explicit override (if in stack) > previous active > main_info
        let prev_active = state
            .stack_states
            .lock()
            .unwrap()
            .get(&desktop)
            .map(|s| s.active_hwnd);
        let stack_hwnds: Vec<isize> = stack_windows_info.iter().map(|w| w.hwnd).collect();
        let active_hwnd_raw =
            choose_active_stack_hwnd(&stack_hwnds, active_stack_override, prev_active)
                .unwrap_or(main_info.hwnd);
        let active_info = stack_windows_info
            .iter()
            .copied()
            .find(|w| w.hwnd == active_hwnd_raw)
            .unwrap_or(main_info);

        let active_hwnd: HWND = unsafe { std::mem::transmute(active_info.hwnd) };
        unsafe {
            if active_info.is_minimized {
                let _ = ShowWindow(active_hwnd, SW_RESTORE);
            }
            let flags = if preserve_z {
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW
            } else {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            };
            let _ = SetWindowPos(
                active_hwnd,
                HWND_TOP,
                main_rect.0,
                main_rect.1,
                main_rect.2,
                main_rect.3,
                flags,
            );
        }

        // 3. Position remaining stacked windows directly behind the active stack window
        let mut prev_hwnd = active_hwnd;
        for window_info in &stack_windows_info {
            if window_info.hwnd == active_info.hwnd {
                continue;
            }
            let hwnd: HWND = unsafe { std::mem::transmute(window_info.hwnd) };
            unsafe {
                if window_info.is_minimized {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetWindowPos(
                    hwnd,
                    prev_hwnd,
                    main_rect.0,
                    main_rect.1,
                    main_rect.2,
                    main_rect.3,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            prev_hwnd = hwnd;
        }

        let stack_items: Vec<crate::stack_bar::StackWindowItem> = stack_windows_info
            .iter()
            .map(|w| crate::stack_bar::StackWindowItem {
                hwnd: w.hwnd,
                title: w.title.clone(),
                process_name: w.process_name.clone(),
                icon_base64: desktop::get_hwnd_icon_base64(w.hwnd),
            })
            .collect();

        // 4. Show and update the stack tab-bar above main-window
        let stack_state = crate::stack_bar::StackState {
            desktop,
            bar_rect,
            main_rect,
            windows: stack_items,
            active_hwnd: active_info.hwnd,
        };
        crate::stack_bar::update_stack_bar(app, desktop, Some(stack_state));

        // 5. Focus override window (or active main-window) unless preserving focus or popup is open
        let menu_shown = *state.menu_shown.lock().unwrap();
        if !preserve_z && !menu_shown && !crate::layout_picker::is_picker_shown() {
            let focus_raw = match focus_behavior {
                FocusBehavior::FocusTarget(h) => h,
                FocusBehavior::FocusDefault => active_info.hwnd,
                FocusBehavior::PreserveFocus => unreachable!(),
            };
            unsafe {
                let focus_hwnd: HWND = std::mem::transmute(focus_raw);
                let _ = BringWindowToTop(focus_hwnd);
                let _ = SetForegroundWindow(focus_hwnd);
            }
        }
    } else {
        for (i, tile) in tiles.iter().enumerate().take(n) {
            let window_info = ordered[i];

            unsafe {
                let hwnd: HWND = std::mem::transmute(window_info.hwnd);

                if window_info.is_minimized {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }

                let flags = if preserve_z {
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW
                } else {
                    SWP_NOACTIVATE | SWP_SHOWWINDOW
                };
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    tile.x,
                    tile.y,
                    tile.width,
                    tile.height,
                    flags,
                );
            }
        }

        // Move focus to the override window (or first tiled window) so the user can
        // immediately interact with it, instead of keeping tile_wm as the active window.
        // Skip if preserving focus (spacing drag-resize) or if a popup is open.
        let menu_shown = *state.menu_shown.lock().unwrap();
        if n > 0 && !preserve_z && !menu_shown && !crate::layout_picker::is_picker_shown() {
            let focus_raw = match focus_behavior {
                FocusBehavior::FocusTarget(h) => h,
                FocusBehavior::FocusDefault => ordered[0].hwnd,
                FocusBehavior::PreserveFocus => unreachable!(),
            };
            unsafe {
                let focus_hwnd: HWND = std::mem::transmute(focus_raw);
                let _ = BringWindowToTop(focus_hwnd);
                let _ = SetForegroundWindow(focus_hwnd);
            }
        }

        crate::stack_bar::update_stack_bar(app, desktop, None);
    }

    crate::spacing_resize::sync_spacings_for_desktop(app, desktop);

    true
}

#[tauri::command]
pub async fn apply_tiling(app: tauri::AppHandle) -> bool {
    apply_tiling_internal(&app)
}

#[tauri::command]
pub fn get_window_list(state: State<AppState>) -> Vec<desktop::WindowInfo> {
    let config = state.config.lock().unwrap();
    let windows = desktop::get_visible_windows();
    let min_h = config.min_window_height;
    let exclude_titles = config.effective_exclude_titles();

    windows
        .into_iter()
        .filter(|w| {
            !w.is_cloaked
                && !config
                    .exclude_processes
                    .iter()
                    .any(|p| w.process_name.contains(p))
                && !exclude_titles.iter().any(|t| w.title.contains(t))
                && (w.rect.3 - w.rect.1) >= min_h
        })
        .collect()
}

/// Debug: print ALL visible windows (including cloaked) to the Rust stdout
/// (visible in the terminal running `cargo tauri dev` or the built executable).
#[tauri::command]
pub fn debug_print_windows() {
    let windows = desktop::get_visible_windows();
    let non_cloaked: Vec<_> = windows.iter().filter(|w| !w.is_cloaked).collect();

    println!();
    println!("═══════════════════════════════════════════════════════");
    println!(
        "[tile_wm DEBUG] EnumWindows detected {} windows",
        windows.len()
    );
    println!("  Non-cloaked (tiling targets): {}", non_cloaked.len());
    println!();
    println!(
        "  {:<3} {:<50} {:<20} {:<9} {:<10} HWND",
        "#", "Title", "Process", "Cloaked", "Minimized"
    );
    println!(
        "  {:-<3} {:-<50} {:-<20} {:-<9} {:-<10} {:-<10}",
        "", "", "", "", "", ""
    );
    for (i, w) in windows.iter().enumerate() {
        let cloaked = if w.is_cloaked { "CLOAKED" } else { "—" };
        let minimized = if w.is_minimized { "minimized" } else { "—" };
        let title = truncate_title(&w.title, 48);
        println!(
            "  {:<3} {:<50} {:<20} {:<9} {:<10} {}",
            i, title, w.process_name, cloaked, minimized, w.hwnd
        );
    }
    println!("═══════════════════════════════════════════════════════");
    println!();
}

/// Truncate a string at a UTF-8 char boundary so slicing never panics.
fn truncate_title(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    // Walk backward from max_bytes until we hit a char boundary
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// Debug: return ALL visible windows including cloaked ones, with cloaked status.
/// Useful to understand what windows EnumWindows detects on the current desktop.
#[tauri::command]
pub fn debug_window_list() -> Vec<desktop::WindowInfo> {
    desktop::get_visible_windows()
}

#[tauri::command]
pub fn set_float_pos(state: State<AppState>, x: i32, y: i32) {
    *state.float_window_pos.lock().unwrap() = (x, y);
    let mut config = state.config.lock().unwrap();
    config.window_x = x;
    config.window_y = y;
    config::save_config(&config);
}

#[tauri::command]
pub fn open_config_file() {
    let path = config::config_path();
    if let Err(e) = open::that(&path) {
        log::error!("Failed to open config file: {}", e);
    }
}

#[tauri::command]
pub fn open_help_url() {
    const HELP_URL: &str = "https://github.com/mstk-nshr/tile_wm/blob/main/README.md";
    if let Err(e) = open::that(HELP_URL) {
        log::error!("Failed to open help URL: {}", e);
    }
}

// ─── Menu Window Commands ──────────────────────────────────────────────────

/// Show the menu window positioned near the main taskbar's menu button.
/// If the menu window doesn't exist yet, it will be created lazily on first call.
#[tauri::command]
pub async fn show_menu_window(app: tauri::AppHandle) -> Result<(), String> {
    // Toggle: if the menu is already shown, close it instead
    if let Some(menu) = app.get_webview_window("menu") {
        let shown = app
            .try_state::<crate::AppState>()
            .map(|s| *s.menu_shown.lock().unwrap())
            .unwrap_or(false);
        if shown && menu.is_visible().unwrap_or(false) {
            return hide_menu_window(app);
        }
    }

    // Get main window rect to position the menu below/right of it
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;

    let main_hwnd = main.hwnd().map_err(|e| format!("hwnd: {}", e))?;

    let mut rect = RECT::default();
    let got_rect = unsafe { GetWindowRect(HWND(main_hwnd.0), &mut rect) };
    if got_rect.is_err() {
        return Err("GetWindowRect failed".into());
    }

    // Sync window_groups from disk so manual config.toml edits show up immediately
    if let Some(state) = app.try_state::<crate::AppState>() {
        crate::window_group::sync_window_groups_from_disk(&state);
    }

    let scale = main.scale_factor().unwrap_or(1.0);
    let phys_w = (MENU_WIDTH as f64 * scale).round() as i32;
    let phys_h = (MENU_HEIGHT as f64 * scale).round() as i32;

    // Position menu below the menu button (clamped within screen bounds)
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let menu_x = (rect.left + MENU_OFFSET_X).min(screen_w - phys_w).max(0);
    let below_y = rect.bottom + MENU_OFFSET_Y;
    let menu_y = if below_y + phys_h <= screen_h {
        below_y
    } else {
        (rect.top - phys_h - MENU_OFFSET_Y).max(0)
    };

    // Get or create the menu window
    let menu = if let Some(w) = app.get_webview_window("menu") {
        // Window already exists (created from tauri.conf.json) — resize it
        w.set_size(tauri::PhysicalSize::new(phys_w, phys_h))
            .map_err(|e| format!("set_size: {}", e))?;
        w
    } else {
        tauri::WebviewWindowBuilder::new(&app, "menu", tauri::WebviewUrl::App("menu.html".into()))
            .title("tile_wm menu")
            .inner_size(MENU_WIDTH as f64, MENU_HEIGHT as f64)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(true)
            .visible(false)
            .build()
            .map_err(|e| format!("build menu: {}", e))?
    };

    // Remove Windows 11 accent-color border
    crate::app_bar::remove_window_border(&menu);

    // Move to computed position
    menu.set_position(tauri::PhysicalPosition::new(menu_x, menu_y))
        .map_err(|e| format!("set_position: {}", e))?;

    // Show and focus
    menu.show().map_err(|e| format!("show: {}", e))?;
    menu.set_focus().map_err(|e| format!("set_focus: {}", e))?;

    // Refresh menu contents (sliders + window-groups list) and dynamically resize
    let _ = menu.eval("window.__refresh && window.__refresh()");

    // ─── Focus-loss monitor ─────────────────────────────────────────────
    // Increment generation (invalidates any stale monitor thread)
    let gen = {
        let state = app.state::<crate::AppState>();
        let mut g = state.menu_generation.lock().unwrap();
        *g += 1;
        *g
    };

    // Mark as intentionally shown
    {
        let state = app.state::<crate::AppState>();
        *state.menu_shown.lock().unwrap() = true;
    }

    // Get menu & main HWNDs for foreground comparison (cast to isize for thread-safety)
    let menu_hwnd_raw: isize = menu.hwnd().map_err(|e| format!("menu hwnd: {}", e))?.0 as isize;
    let main_hwnd_raw: isize = main_hwnd.0 as isize;

    // Spawn a background thread that checks the foreground window every 200ms.
    // - Foreground == menu           → has focus, do nothing
    // - Foreground == main (taskbar) → background process stole focus, re-focus menu
    // - Foreground == other window   → user clicked outside, close menu
    let app_clone = app.clone();
    std::thread::spawn(move || {
        use std::time::Duration;

        // Wait a short moment for the window to settle after show+focus
        std::thread::sleep(Duration::from_millis(400));

        loop {
            std::thread::sleep(Duration::from_millis(200));

            let state = app_clone.state::<crate::AppState>();

            // Exit if generation changed (new show happened = stale thread)
            if *state.menu_generation.lock().unwrap() != gen {
                return;
            }

            // Exit if intentionally hidden
            if !*state.menu_shown.lock().unwrap() {
                return;
            }

            // Pause focus-loss auto-close while a modal dialog from the menu is open
            if state
                .menu_dialog_open
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                continue;
            }

            // Check the foreground window
            let fg_hwnd: isize = unsafe { GetForegroundWindow().0 as isize };
            if fg_hwnd == menu_hwnd_raw {
                // Menu still has focus → nothing to do
                continue;
            }
            if fg_hwnd == main_hwnd_raw {
                // Background process focused the main taskbar → re-focus menu
                if let Some(win) = app_clone.get_webview_window("menu") {
                    let _ = win.set_focus();
                }
                continue;
            }
            // Foreground is some other window → debounce, then hide menu
            std::thread::sleep(Duration::from_millis(100));
            if state
                .menu_dialog_open
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                continue;
            }
            let fg_hwnd2: isize = unsafe { GetForegroundWindow().0 as isize };
            if fg_hwnd2 != menu_hwnd_raw && fg_hwnd2 != main_hwnd_raw {
                if let Some(s) = app_clone.try_state::<crate::AppState>() {
                    *s.menu_shown.lock().unwrap() = false;
                }
                if let Some(win) = app_clone.get_webview_window("menu") {
                    let _ = win.hide();
                }
                return;
            }
        }
    });

    Ok(())
}

/// Hide the menu window if it's currently shown.
#[tauri::command]
pub fn hide_menu_window(app: tauri::AppHandle) -> Result<(), String> {
    // Clear flag so any monitor thread exits
    if let Some(state) = app.try_state::<crate::AppState>() {
        *state.menu_shown.lock().unwrap() = false;
    }
    if let Some(menu) = app.get_webview_window("menu") {
        menu.hide().map_err(|e| format!("hide: {}", e))?;
    }
    Ok(())
}

/// Resize the menu window to fit its dynamic content (logical pixels), clamping within screen bounds.
#[tauri::command]
pub fn resize_menu_window(app: tauri::AppHandle, width: i32, height: i32) -> Result<(), String> {
    let menu = app
        .get_webview_window("menu")
        .ok_or_else(|| "menu window not found".to_string())?;
    let scale = menu.scale_factor().unwrap_or(1.0);
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };

    let max_phys_h = (screen_h - 48).max(200);
    let phys_w = ((width.max(MENU_WIDTH) as f64) * scale).round() as i32;
    let phys_h = (((height.max(120) as f64) * scale).round() as i32).min(max_phys_h);

    menu.set_size(tauri::PhysicalSize::new(phys_w, phys_h))
        .map_err(|e| format!("set_size: {}", e))?;

    // Reposition relative to main window so the resized menu never overflows off-screen
    if let Some(main) = app.get_webview_window("main") {
        if let Ok(main_hwnd) = main.hwnd() {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(HWND(main_hwnd.0), &mut rect) }.is_ok() {
                let menu_x = (rect.left + MENU_OFFSET_X).min(screen_w - phys_w).max(0);
                let below_y = rect.bottom + MENU_OFFSET_Y;
                let menu_y = if below_y + phys_h <= screen_h {
                    below_y
                } else {
                    (rect.top - phys_h - MENU_OFFSET_Y).max(0)
                };
                let _ = menu.set_position(tauri::PhysicalPosition::new(menu_x, menu_y));
            }
        }
    }

    Ok(())
}

/// Quit the entire application.
#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

/// Reload: launch a new instance of tile_wm and then exit this one.
/// The existing single-instance logic in lib.rs will signal this process
/// to terminate, but we also call app.exit(0) as a belt-and-suspenders
/// guarantee.
#[tauri::command]
pub fn reload_app(app: tauri::AppHandle) {
    // Obtain the path to the currently-running executable.
    if let Ok(exe) = std::env::current_exe() {
        // Spawn a new instance. Use DETACHED_PROCESS on Windows so the
        // child does not inherit our console / window station.
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x00000008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
            let _ = std::process::Command::new(&exe)
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
                .spawn();
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = std::process::Command::new(&exe).spawn();
        }
    }
    // Exit after a short delay so the new instance has time to acquire the
    // singleton mutex and signal us.  The WaitForSingleObject in lib.rs will
    // handle the termination, but app.exit() is the fallback.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        app.exit(0);
    });
}

pub(crate) struct SpawnedApp {
    pub child: Option<std::process::Child>,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ManifestAppEntry {
    pub(crate) id: String,
    pub(crate) executable: String,
    pub(crate) aliases: Vec<String>,
}

/// Expand Windows-style `%VAR%` environment variables in a path or directory string.
pub(crate) fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after_start[end + 1..];
        } else {
            out.push('%');
            rest = after_start;
            break;
        }
    }
    out.push_str(rest);
    out
}

fn default_launch_work_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| r"C:\Users\Default".to_string());
    PathBuf::from(home)
}

fn resolve_launch_work_dir(work_dir: Option<&str>) -> PathBuf {
    if let Some(dir) = work_dir {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            let expanded = expand_env_vars(trimmed);
            let p = PathBuf::from(&expanded);
            if p.is_dir() {
                return p;
            }
        }
    }
    default_launch_work_dir()
}

/// Detect whether `path` points to an executable inside a WindowsApps MSIX/AppX package
/// directory (e.g. `C:\Program Files\WindowsApps\<PackageFullName>\<RelExe>`),
/// returning `(package_root, package_full_name, rel_exe)`.
///
/// Paths inside `%LOCALAPPDATA%\Microsoft\WindowsApps` (AppExecutionAliases) return `None`
/// so they are executed directly.
fn parse_windowsapps_path(path: &str) -> Option<(PathBuf, String, String)> {
    let normalized = path.replace('/', "\\");
    let lower = normalized.to_ascii_lowercase();

    // AppExecutionAlias directory (`...\Microsoft\WindowsApps\...`) is directly executable.
    if lower.contains("\\microsoft\\windowsapps\\") {
        return None;
    }

    let marker = "\\windowsapps\\";
    let idx = lower.find(marker)?;
    let prefix_end = idx + marker.len();
    let after_marker = &normalized[prefix_end..];
    let sep = after_marker.find('\\')?;
    let package_full_name = &after_marker[..sep];
    let rel_exe = after_marker[sep + 1..].trim_start_matches('\\');

    if package_full_name.is_empty() || rel_exe.is_empty() {
        return None;
    }

    let package_root = PathBuf::from(&normalized[..prefix_end + sep]);
    Some((
        package_root,
        package_full_name.to_string(),
        rel_exe.to_string(),
    ))
}

fn derive_package_family_name_fallback(package_full_name: &str) -> Option<String> {
    // Format: <Name>_<Version>_<Arch>_<ResourceId>_<PublisherId>
    let parts: Vec<&str> = package_full_name.rsplitn(5, '_').collect();
    if parts.len() == 5 && !parts[4].is_empty() && !parts[0].is_empty() {
        Some(format!("{}_{}", parts[4], parts[0]))
    } else {
        None
    }
}

fn get_package_family_name(package_full_name: &str) -> Option<String> {
    let wide: Vec<u16> = package_full_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let mut length = 0u32;
        let _ = PackageFamilyNameFromFullName(
            PCWSTR::from_raw(wide.as_ptr()),
            &mut length,
            PWSTR::null(),
        );
        if length > 0 {
            let mut buffer = vec![0u16; length as usize];
            if PackageFamilyNameFromFullName(
                PCWSTR::from_raw(wide.as_ptr()),
                &mut length,
                PWSTR::from_raw(buffer.as_mut_ptr()),
            )
            .is_ok()
            {
                let len = (length as usize).saturating_sub(1);
                let pfn = String::from_utf16_lossy(&buffer[..len]);
                if !pfn.is_empty() {
                    return Some(pfn);
                }
            }
        }
    }
    derive_package_family_name_fallback(package_full_name)
}

fn get_package_install_path_by_full_name(full_name: &str) -> Option<PathBuf> {
    let wide: Vec<u16> = full_name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut length = 0u32;
        let _ =
            GetPackagePathByFullName(PCWSTR::from_raw(wide.as_ptr()), &mut length, PWSTR::null());
        if length == 0 {
            return None;
        }
        let mut buffer = vec![0u16; length as usize];
        if GetPackagePathByFullName(
            PCWSTR::from_raw(wide.as_ptr()),
            &mut length,
            PWSTR::from_raw(buffer.as_mut_ptr()),
        )
        .is_err()
        {
            return None;
        }
        let len = (length as usize).saturating_sub(1);
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
    }
}

fn resolve_current_package_root(
    original_root: &Path,
    package_family_name: &str,
) -> Option<PathBuf> {
    if original_root.join("AppxManifest.xml").is_file() {
        return Some(original_root.to_path_buf());
    }

    // If the app was updated to a newer version, look up the currently installed package by family name.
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
                    if let Some(install_path) = get_package_install_path_by_full_name(&full_name) {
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

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 4..].find("-->") {
            rest = &rest[start + 4 + end + 3..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn extract_xml_attr(tag: &str, attr_name: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let attr_bytes = attr_name.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'"' || ch == b'\'' {
            let quote = ch;
            i += 1;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            i += 1;
            continue;
        }
        if i > 0 && bytes[i - 1].is_ascii_whitespace() && bytes[i..].starts_with(attr_bytes) {
            let mut j = i + attr_bytes.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    let val_start = j + 1;
                    if let Some(rel_end) = tag[val_start..].find(quote as char) {
                        return Some(tag[val_start..val_start + rel_end].to_string());
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn find_tag_end(xml: &str, start: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn extract_execution_aliases(body: &str) -> Vec<String> {
    let mut aliases = Vec::new();
    let mut pos = 0usize;
    while let Some(rel_lt) = body[pos..].find('<') {
        let lt = pos + rel_lt;
        let Some(gt) = find_tag_end(body, lt + 1) else {
            break;
        };
        let tag = &body[lt..=gt];
        // Match `<ExecutionAlias ...>` or `<prefix:ExecutionAlias ...>`
        let tag_name = tag[1..]
            .split(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
            .next()
            .unwrap_or("");
        let local_name = tag_name.rsplit(':').next().unwrap_or(tag_name);
        if local_name.eq_ignore_ascii_case("ExecutionAlias") {
            if let Some(alias) = extract_xml_attr(tag, "Alias") {
                let trimmed = alias.trim();
                if !trimmed.is_empty()
                    && !aliases
                        .iter()
                        .any(|a: &String| a.eq_ignore_ascii_case(trimmed))
                {
                    aliases.push(trimmed.to_string());
                }
            }
        }
        pos = gt + 1;
    }
    aliases
}

pub(crate) fn parse_manifest_applications(xml: &str) -> Vec<ManifestAppEntry> {
    let cleaned = strip_xml_comments(xml);
    let mut entries = Vec::new();
    let mut pos = 0usize;

    while let Some(rel_idx) = cleaned[pos..].find("<Application") {
        let start = pos + rel_idx;
        let after = &cleaned[start + "<Application".len()..];
        let Some(next_char) = after.chars().next() else {
            break;
        };
        if !next_char.is_ascii_whitespace() && next_char != '>' && next_char != '/' {
            pos = start + "<Application".len();
            continue;
        }
        let Some(open_end) = find_tag_end(&cleaned, start + 1) else {
            break;
        };
        let open_tag = &cleaned[start..=open_end];
        let self_closing = cleaned[..open_end].trim_end().ends_with('/');
        let (body, next_pos) = if self_closing {
            ("", open_end + 1)
        } else if let Some(rel_close) = cleaned[open_end + 1..].find("</Application>") {
            let body_end = open_end + 1 + rel_close;
            (
                &cleaned[open_end + 1..body_end],
                body_end + "</Application>".len(),
            )
        } else {
            ("", open_end + 1)
        };

        if let Some(id) = extract_xml_attr(open_tag, "Id") {
            let executable = extract_xml_attr(open_tag, "Executable").unwrap_or_default();
            let aliases = extract_execution_aliases(body);
            entries.push(ManifestAppEntry {
                id,
                executable,
                aliases,
            });
        }

        pos = next_pos;
    }

    entries
}

fn match_manifest_application<'a>(
    entries: &'a [ManifestAppEntry],
    rel_exe: &str,
) -> Option<&'a ManifestAppEntry> {
    let target_norm = rel_exe.replace('/', "\\");
    let target_file = Path::new(&target_norm)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| target_norm.clone());

    entries
        .iter()
        .find(|e| {
            e.executable
                .replace('/', "\\")
                .eq_ignore_ascii_case(&target_norm)
        })
        .or_else(|| {
            entries.iter().find(|e| {
                Path::new(&e.executable.replace('/', "\\"))
                    .file_name()
                    .map(|s| s.to_string_lossy().eq_ignore_ascii_case(&target_file))
                    .unwrap_or(false)
            })
        })
        .or_else(|| {
            if entries.len() == 1 {
                entries.first()
            } else {
                None
            }
        })
}

fn find_existing_app_execution_alias(
    package_family_name: &str,
    aliases: &[String],
) -> Option<PathBuf> {
    let local_app_data = std::env::var("LOCALAPPDATA")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| default_launch_work_dir().join("AppData").join("Local"));
    let base_dir = local_app_data.join("Microsoft").join("WindowsApps");

    for alias in aliases {
        let family_alias = base_dir.join(package_family_name).join(alias);
        if std::fs::symlink_metadata(&family_alias).is_ok() {
            return Some(family_alias);
        }
        let global_alias = base_dir.join(alias);
        if std::fs::symlink_metadata(&global_alias).is_ok() {
            return Some(global_alias);
        }
    }
    None
}

fn format_windows_cmd_args(args: &[String]) -> String {
    let mut out = String::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let needs_quotes = arg.is_empty() || arg.chars().any(|c| c == ' ' || c == '\t' || c == '"');
        if !needs_quotes {
            out.push_str(arg);
            continue;
        }
        out.push('"');
        let mut backslashes = 0usize;
        for ch in arg.chars() {
            if ch == '\\' {
                backslashes += 1;
            } else if ch == '"' {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            } else {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                out.push(ch);
                backslashes = 0;
            }
        }
        for _ in 0..(backslashes * 2) {
            out.push('\\');
        }
        out.push('"');
    }
    out
}

fn activate_app_by_aumid(aumid: &str, args: &[String]) -> Result<u32, String> {
    let aumid_w: Vec<u16> = aumid.encode_utf16().chain(std::iter::once(0)).collect();
    let args_str = format_windows_cmd_args(args);
    let args_w: Option<Vec<u16>> = if args_str.is_empty() {
        None
    } else {
        Some(args_str.encode_utf16().chain(std::iter::once(0)).collect())
    };

    unsafe {
        let co_res = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = if co_res.is_ok() {
            true
        } else if co_res == RPC_E_CHANGED_MODE {
            false
        } else {
            return Err(format!("CoInitializeEx failed: {:?}", co_res));
        };

        let res = (|| -> Result<u32, String> {
            let mgr: IApplicationActivationManager =
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)
                    .map_err(|e| format!("CoCreateInstance(ApplicationActivationManager): {e}"))?;
            let args_pcwstr = match args_w {
                Some(ref w) => PCWSTR(w.as_ptr()),
                None => PCWSTR::null(),
            };
            let pid = mgr
                .ActivateApplication(PCWSTR(aumid_w.as_ptr()), args_pcwstr, AO_NONE)
                .map_err(|e| format!("ActivateApplication('{aumid}'): {e}"))?;
            Ok(pid)
        })();

        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

pub(crate) fn spawn_app_process(
    path: &str,
    args: &[String],
    work_dir: Option<&str>,
) -> Result<SpawnedApp, String> {
    let expanded_path = expand_env_vars(path.trim());
    if expanded_path.is_empty() {
        return Err("App path is empty".to_string());
    }
    let target_dir = resolve_launch_work_dir(work_dir);

    if let Some((orig_root, package_full_name, rel_exe)) = parse_windowsapps_path(&expanded_path) {
        if let Some(family_name) = get_package_family_name(&package_full_name) {
            if let Some(pkg_root) = resolve_current_package_root(&orig_root, &family_name) {
                let manifest_path = pkg_root.join("AppxManifest.xml");
                if let Ok(xml) = std::fs::read_to_string(&manifest_path) {
                    let entries = parse_manifest_applications(&xml);
                    if let Some(entry) = match_manifest_application(&entries, &rel_exe) {
                        if let Some(alias_path) =
                            find_existing_app_execution_alias(&family_name, &entry.aliases)
                        {
                            match std::process::Command::new(&alias_path)
                                .args(args)
                                .current_dir(&target_dir)
                                .spawn()
                            {
                                Ok(child) => {
                                    let pid = child.id();
                                    return Ok(SpawnedApp {
                                        child: Some(child),
                                        pid: Some(pid),
                                    });
                                }
                                Err(e) => {
                                    eprintln!(
                                        "[tile_wm] AppExecutionAlias spawn failed for '{}': {}, falling back to AUMID activation",
                                        alias_path.display(),
                                        e
                                    );
                                }
                            }
                        }

                        let aumid = format!("{}!{}", family_name, entry.id);
                        let pid = activate_app_by_aumid(&aumid, args)?;
                        return Ok(SpawnedApp {
                            child: None,
                            pid: Some(pid),
                        });
                    }
                }
            }
        }
    }

    let child = std::process::Command::new(&expanded_path)
        .args(args)
        .current_dir(&target_dir)
        .spawn()
        .map_err(|e| format!("Failed to launch app '{path}': {e}"))?;
    let pid = child.id();
    Ok(SpawnedApp {
        child: Some(child),
        pid: Some(pid),
    })
}

#[tauri::command]
pub fn launch_app(path: String, args: Vec<String>, work_dir: Option<String>) -> Result<(), String> {
    if let Err(e) = spawn_app_process(&path, &args, work_dir.as_deref()) {
        eprintln!("[tile_wm] launch_app failed: {}", e);
        return Err(e);
    }
    Ok(())
}

#[tauri::command]
pub fn get_app_icon(path: String) -> Option<String> {
    desktop::get_app_icon_base64(&path)
}

fn sync_apps_from_disk(state: &AppState) {
    let path = config::config_path();
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(disk_cfg) = toml::from_str::<config::Config>(&content) {
            let mut cfg = state.config.lock().unwrap();
            cfg.apps = disk_cfg.apps;
        }
    }
}

fn normalize_optional_work_dir(work_dir: Option<&str>) -> Option<String> {
    work_dir
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
}

fn app_identity_key(app: &config::AppConfig) -> (String, Vec<String>, Option<String>) {
    (
        app.path.to_ascii_lowercase(),
        app.args.clone(),
        normalize_optional_work_dir(app.work_dir.as_deref()),
    )
}

fn collect_app_keys(
    apps: &[config::AppConfig],
    seen: &mut HashSet<(String, Vec<String>, Option<String>)>,
) {
    for app in apps {
        if !app.children.is_empty() {
            collect_app_keys(&app.children, seen);
        } else if !app.path.trim().is_empty() {
            seen.insert(app_identity_key(app));
        }
    }
}

/// Pure predicate determining whether a window on the active desktop should be
/// registered as an app launch button.
#[allow(clippy::too_many_arguments)]
pub fn is_registrable_app_window_spec(
    is_minimized: bool,
    is_cloaked: bool,
    width: i32,
    height: i32,
    on_current_desktop: bool,
    class_name: &str,
    title: &str,
    process_name: &str,
    process_path: &str,
) -> bool {
    if !on_current_desktop {
        return false;
    }
    if is_cloaked && !is_minimized {
        return false;
    }
    if !is_minimized && (width <= 0 || height <= 0) {
        return false;
    }
    if title.trim().is_empty() || process_path.trim().is_empty() || process_name.trim().is_empty() {
        return false;
    }
    if desktop::is_desktop_app_list_excluded(process_name, title) {
        return false;
    }
    if crate::window_group::EXCLUDED_WINDOW_CLASSES
        .iter()
        .any(|c| c.eq_ignore_ascii_case(class_name))
    {
        return false;
    }
    true
}

/// Collect `path`, `args`, `work_dir` for all apps currently on `current_desktop`.
pub fn capture_current_desktop_apps(current_desktop: i32) -> Vec<config::AppConfig> {
    let raw_windows = crate::window_group::enumerate_visible_windows(true);
    let mut captured = Vec::new();

    for w in raw_windows {
        let hwnd = HWND(w.hwnd as *mut std::ffi::c_void);
        let on_current_desktop = match winvd::get_desktop_by_window(hwnd) {
            Ok(d) => d
                .get_index()
                .map(|idx| (idx + 1) as i32 == current_desktop)
                .unwrap_or(!w.is_cloaked),
            Err(_) => !w.is_cloaked,
        };

        let width = w.rect.2 - w.rect.0;
        let height = w.rect.3 - w.rect.1;

        if !is_registrable_app_window_spec(
            w.is_minimized,
            w.is_cloaked,
            width,
            height,
            on_current_desktop,
            &w.class_name,
            &w.title,
            &w.process_name,
            &w.process_path,
        ) {
            continue;
        }

        let (args, work_dir) = if w.process_name.eq_ignore_ascii_case("explorer.exe")
            && w.class_name.eq_ignore_ascii_case("CabinetWClass")
        {
            if let Some(folder) = crate::window_group::get_explorer_folder_path(hwnd) {
                (
                    vec![folder.clone()],
                    crate::window_group::normalize_work_dir(&folder),
                )
            } else {
                (Vec::new(), None)
            }
        } else {
            let params = crate::window_group::read_process_params(w.pid);
            let args = params
                .command_line
                .as_deref()
                .map(crate::window_group::parse_command_line_args)
                .unwrap_or_default();
            (args, params.work_dir)
        };

        captured.push(config::AppConfig {
            path: w.process_path,
            args,
            work_dir,
            children: Vec::new(),
        });
    }

    captured
}

/// Append newly discovered apps to `existing`, skipping any entry whose
/// `(path, args, work_dir)` already exists at top level or inside a folder.
pub fn merge_registered_apps(
    existing: &mut Vec<config::AppConfig>,
    discovered: Vec<config::AppConfig>,
) -> usize {
    let mut seen = HashSet::new();
    collect_app_keys(existing, &mut seen);

    let mut added = 0;
    for app in discovered {
        if app.path.trim().is_empty() {
            continue;
        }
        let key = app_identity_key(&app);
        if seen.insert(key) {
            existing.push(app);
            added += 1;
        }
    }
    added
}

/// Register `path`, `args`, `work_dir` of all apps on the current desktop into
/// `config.toml`'s `apps` key and notify the taskbar to refresh.
#[tauri::command]
pub fn register_current_desktop_apps(
    app: tauri::AppHandle,
    state: State<AppState>,
) -> Result<usize, String> {
    let current_desktop = *state.current_desktop.lock().unwrap();
    let discovered = capture_current_desktop_apps(current_desktop);

    sync_apps_from_disk(&state);

    let added = {
        let mut cfg = state.config.lock().unwrap();
        let count = merge_registered_apps(&mut cfg.apps, discovered);
        if count > 0 {
            config::save_config(&cfg);
        }
        count
    };

    if added > 0 {
        let _ = app.emit("apps-changed", ());
    }

    Ok(added)
}

/// Remove a top-level app/folder button or a child item inside a folder.
/// Unwraps single-child folders and removes empty folders.
pub fn remove_app_button(
    apps: &mut Vec<config::AppConfig>,
    index: usize,
    child_index: Option<usize>,
    path: &str,
    args: &[String],
    work_dir: Option<&str>,
) -> bool {
    let norm_wd = normalize_optional_work_dir(work_dir);
    let target_matches = |item: &config::AppConfig| {
        item.path.eq_ignore_ascii_case(path)
            && item.args == args
            && normalize_optional_work_dir(item.work_dir.as_deref()) == norm_wd
    };

    match child_index {
        None => {
            if let Some(item) = apps.get(index) {
                if item.children.is_empty() && target_matches(item) {
                    apps.remove(index);
                    return true;
                }
                if !item.children.is_empty() && path.is_empty() {
                    apps.remove(index);
                    return true;
                }
            }
            if !path.is_empty() {
                if let Some(pos) = apps
                    .iter()
                    .position(|a| a.children.is_empty() && target_matches(a))
                {
                    apps.remove(pos);
                    return true;
                }
            }
            false
        }
        Some(ci) => {
            if index >= apps.len() || apps[index].children.is_empty() {
                return false;
            }
            let folder = &mut apps[index];
            let pos = if folder.children.get(ci).is_some_and(target_matches) {
                Some(ci)
            } else {
                folder.children.iter().position(target_matches)
            };
            let Some(pos) = pos else {
                return false;
            };
            folder.children.remove(pos);
            if folder.children.is_empty() {
                apps.remove(index);
            } else if folder.children.len() == 1 {
                let remaining = folder.children.remove(0);
                apps[index] = remaining;
            }
            true
        }
    }
}

/// Show a native Windows OK/Cancel confirmation dialog box ("アプリ起動ボタン消去確認").
/// If the user chooses OK, remove the target app launch button from `config.toml` and
/// emit `apps-changed`.
#[tauri::command]
pub async fn confirm_delete_app_button(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    index: usize,
    child_index: Option<usize>,
    path: String,
    args: Vec<String>,
    work_dir: Option<String>,
) -> Result<bool, String> {
    if state.app_delete_dialog_open.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }

    let message = if path.is_empty() && child_index.is_none() {
        let cfg = state.config.lock().unwrap();
        cfg.apps
            .get(index)
            .filter(|a| !a.children.is_empty())
            .map(|a| {
                let names: Vec<String> = a
                    .children
                    .iter()
                    .map(|c| {
                        Path::new(&c.path)
                            .file_stem()
                            .or_else(|| Path::new(&c.path).file_name())
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| c.path.clone())
                    })
                    .collect();
                format!(
                    "このフォルダ（{}個のアプリ起動ボタン）を削除しますか？\n\n{}",
                    names.len(),
                    names.join(", ")
                )
            })
            .unwrap_or_else(|| "このアプリ起動ボタンを削除しますか？".to_string())
    } else {
        let display_name = Path::new(&path)
            .file_stem()
            .or_else(|| Path::new(&path).file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        let detail = if args.is_empty() {
            path.clone()
        } else {
            format!("{} {}", path, args.join(" "))
        };
        format!(
            "このアプリ起動ボタンを削除しますか？\n\n{}\n{}",
            display_name, detail
        )
    };
    let title = "アプリ起動ボタン消去確認".to_string();

    let confirmed = tauri::async_runtime::spawn_blocking(move || {
        let msg_w: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            MessageBoxW(
                HWND(std::ptr::null_mut()),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OKCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND,
            )
        };
        res == IDOK
    })
    .await
    .map_err(|e| {
        state.app_delete_dialog_open.store(false, Ordering::SeqCst);
        format!("dialog task failed: {}", e)
    })?;

    let mut deleted = false;
    if confirmed {
        sync_apps_from_disk(&state);
        let mut cfg = state.config.lock().unwrap();
        if remove_app_button(
            &mut cfg.apps,
            index,
            child_index,
            &path,
            &args,
            work_dir.as_deref(),
        ) {
            config::save_config(&cfg);
            deleted = true;
        }
    }

    state.app_delete_dialog_open.store(false, Ordering::SeqCst);

    if deleted {
        let _ = app.emit("apps-changed", ());
    }

    Ok(deleted)
}

/// Resize the main window to exactly fit the rendered taskbar content width.
/// Called from JS after DOM is fully laid out.
#[tauri::command]
pub fn set_window_size(
    app: tauri::AppHandle,
    state: State<AppState>,
    width: i32,
    height: i32,
) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;

    let scale_factor = window.scale_factor().unwrap_or(1.0);
    let physical_width = (width as f64 * scale_factor).round() as i32;
    let physical_height = (height as f64 * scale_factor).round() as i32;

    unsafe {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::*;
        let hwnd = match window.hwnd() {
            Ok(h) => HWND(h.0),
            Err(e) => return Err(format!("hwnd: {}", e)),
        };

        let mut rect_window = RECT::default();
        let mut rect_client = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect_window);
        let _ = GetClientRect(hwnd, &mut rect_client);

        let border_width =
            (rect_window.right - rect_window.left) - (rect_client.right - rect_client.left);
        let border_height =
            (rect_window.bottom - rect_window.top) - (rect_client.bottom - rect_client.top);

        let adjusted_width = physical_width + border_width;
        let adjusted_height = physical_height + border_height;

        let config = state.config.lock().unwrap();
        let x = config.window_x;
        let y = config.window_y;
        drop(config);

        let mut sized = state.main_window_sized.lock().unwrap();
        *sized = true;
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            adjusted_width,
            adjusted_height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    Ok(())
}

/// Toggle DevTools-friendly window size.
/// Normal = taskbar height; Debug = 800x600 so DevTools console is visible.
#[tauri::command]
pub fn toggle_devtools_size(app: tauri::AppHandle, state: State<AppState>) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;

    let cfg = state.config.lock().unwrap();
    let normal_h = cfg.bar_height;
    drop(cfg);

    let scale_factor = window.scale_factor().unwrap_or(1.0);
    let hwnd = match window.hwnd() {
        Ok(h) => HWND(h.0),
        Err(e) => return Err(format!("hwnd: {}", e)),
    };

    unsafe {
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let current_client_h = rect.bottom - rect.top;

        let normal_phys = (normal_h as f64 * scale_factor) as i32;
        let threshold = normal_phys * 2;

        if current_client_h > threshold {
            // Restore to normal (taskbar height only)
            let config = state.config.lock().unwrap();
            let x = config.window_x;
            let y = config.window_y;
            drop(config);

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                rect.right - rect.left,
                normal_phys,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else {
            // Expand to 800x600 for DevTools
            let debug_w = (800_f64 * scale_factor) as i32;
            let debug_h = (600_f64 * scale_factor) as i32;
            let config = state.config.lock().unwrap();
            let x = config.window_x;
            let y = config.window_y;
            drop(config);

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                debug_w,
                debug_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    Ok(())
}

/// Toggle the flip_main flag — reverses the main window position (left↔right)
/// in the tiling layout. The setting is persisted to config and all tiled windows
/// are immediately updated.
#[tauri::command]
pub fn toggle_flip_main(state: State<AppState>) -> bool {
    let flipped;
    {
        let mut config = state.config.lock().unwrap();
        config.flip_main = !config.flip_main;
        flipped = config.flip_main;
        config::save_config(&config);
    }
    flipped
}

#[tauri::command]
pub fn focus_window(hwnd: isize) {
    unsafe fn is_cloaked(h: HWND) -> bool {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWINDOWATTRIBUTE};
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            h,
            DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
            &mut cloaked as *mut u32 as *mut std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        cloaked != 0
    }

    unsafe fn is_application_frame_window(h: HWND) -> bool {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(h, &mut buf);
        if len <= 0 {
            return false;
        }
        String::from_utf16_lossy(&buf[..len as usize]) == "ApplicationFrameWindow"
    }

    unsafe fn is_excluded_shell_class(h: HWND) -> bool {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(h, &mut buf);
        if len <= 0 {
            return false;
        }
        let cls = String::from_utf16_lossy(&buf[..len as usize]);
        crate::window_group::EXCLUDED_WINDOW_CLASSES
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&cls))
    }

    /// Z-order list of normal, visible, non-minimized, non-cloaked, foreign app windows on the current desktop.
    unsafe fn candidates() -> Vec<HWND> {
        let own_pid = std::process::id();
        let mut out = Vec::new();
        let mut cur = GetTopWindow(None).unwrap_or_default();
        while !cur.0.is_null() {
            let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
            let mut pid = 0u32;
            GetWindowThreadProcessId(cur, Some(&mut pid));
            if IsWindowVisible(cur).as_bool()
                && !IsIconic(cur).as_bool()
                && !is_cloaked(cur)
                && ex & WS_EX_TOOLWINDOW.0 == 0
                && !is_excluded_shell_class(cur)
                && GetWindowTextLengthW(cur) > 0
                && pid != own_pid
                && winvd::is_window_on_current_desktop(cur).unwrap_or(false)
            {
                out.push(cur);
            }
            cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
        }
        out
    }

    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};

        let win_hwnd = HWND(hwnd as *mut std::ffi::c_void);
        if !IsWindow(win_hwnd).as_bool() {
            return;
        }

        // Determine the currently active window. When the taskbar itself holds
        // the foreground (it was just clicked), fall back to the Z-order top.
        let list = candidates();
        let fg = GetForegroundWindow();
        let active = if list.contains(&fg) {
            Some(fg)
        } else {
            list.first().copied()
        };
        if active == Some(win_hwnd) && !IsIconic(win_hwnd).as_bool() {
            // Already active → minimize (via SC_MINIMIZE so UWP frames transition cleanly) and activate the next window
            let _ = SendMessageTimeoutW(
                win_hwnd,
                WM_SYSCOMMAND,
                WPARAM(SC_MINIMIZE as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                500,
                None,
            );
            if !IsIconic(win_hwnd).as_bool() {
                let _ = ShowWindow(win_hwnd, SW_MINIMIZE);
            }
            if let Some(next) = list.iter().find(|w| **w != win_hwnd) {
                let _ = SetForegroundWindow(*next);
            }
            return;
        }

        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        let has_wp = GetWindowPlacement(win_hwnd, &mut wp).is_ok();
        let is_min =
            IsIconic(win_hwnd).as_bool() || (has_wp && wp.showCmd == SW_SHOWMINIMIZED.0 as u32);
        let on_current_desktop = winvd::is_window_on_current_desktop(win_hwnd).unwrap_or(true);

        if is_min || (on_current_desktop && is_cloaked(win_hwnd)) {
            if is_min {
                let _ = ShowWindow(win_hwnd, SW_RESTORE);
                if IsIconic(win_hwnd).as_bool() {
                    let _ = SendMessageTimeoutW(
                        win_hwnd,
                        WM_SYSCOMMAND,
                        WPARAM(SC_RESTORE as usize),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG,
                        500,
                        None,
                    );
                }
            }

            // If a UWP ApplicationFrameWindow is still iconic or cloaked on the current desktop
            // (e.g. its hosted process was suspended/terminated by PLM), activate via AUMID.
            if (IsIconic(win_hwnd).as_bool() || (on_current_desktop && is_cloaked(win_hwnd)))
                && is_application_frame_window(win_hwnd)
            {
                if let Some(aumid) = desktop::get_window_aumid(win_hwnd) {
                    let _ = activate_app_by_aumid(&aumid, &[]);
                }
            }
        }

        // Bring to top and foreground (attach thread input if another process holds foreground)
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        if fg_thread != 0 && fg_thread != me {
            let _ = AttachThreadInput(me, fg_thread, true);
            let _ = BringWindowToTop(win_hwnd);
            let _ = SetForegroundWindow(win_hwnd);
            let _ = AttachThreadInput(me, fg_thread, false);
        } else {
            let _ = BringWindowToTop(win_hwnd);
            let _ = SetForegroundWindow(win_hwnd);
        }
    }
}

/// Restore (if minimized) and bring the given window to the foreground **without**
/// toggling minimize. Used after moving a window to another desktop via drag & drop:
/// the moved window is usually the only/top window on the target desktop, so
/// `focus_window` would treat it as "already active" and minimize it instead.
#[tauri::command]
pub fn activate_window(hwnd: isize) {
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};

        let win_hwnd = HWND(hwnd as *mut std::ffi::c_void);
        if !IsWindow(win_hwnd).as_bool() {
            return;
        }

        // Restore from minimized state so the window is shown as a normal window.
        if IsIconic(win_hwnd).as_bool() {
            let _ = ShowWindow(win_hwnd, SW_RESTORE);
            if IsIconic(win_hwnd).as_bool() {
                let _ = SendMessageTimeoutW(
                    win_hwnd,
                    WM_SYSCOMMAND,
                    WPARAM(SC_RESTORE as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    500,
                    None,
                );
            }
        }

        // Bring to top and foreground (attach thread input if another process holds foreground)
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        if fg_thread != 0 && fg_thread != me {
            let _ = AttachThreadInput(me, fg_thread, true);
            let _ = BringWindowToTop(win_hwnd);
            let _ = SetForegroundWindow(win_hwnd);
            let _ = AttachThreadInput(me, fg_thread, false);
        } else {
            let _ = BringWindowToTop(win_hwnd);
            let _ = SetForegroundWindow(win_hwnd);
        }
    }
}

#[tauri::command]
pub fn close_window(hwnd: isize) {
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        let win_hwnd = HWND(hwnd as *mut std::ffi::c_void);
        let _ = PostMessageW(win_hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

#[tauri::command]
pub fn move_window_to_desktop(hwnd: isize, desktop_number: i32) -> Result<(), String> {
    let desktops = winvd::get_desktops().map_err(|e| format!("get_desktops: {:?}", e))?;
    let target_index = (desktop_number - 1) as usize;
    if target_index >= desktops.len() {
        return Err(format!("desktop_number {} out of bounds", desktop_number));
    }
    let desktop = &desktops[target_index];

    let win_hwnd = HWND(hwnd as *mut std::ffi::c_void);
    winvd::move_window_to_desktop(*desktop, &win_hwnd)
        .map_err(|e| format!("move_window_to_desktop failed: {:?}", e))?;
    Ok(())
}

#[tauri::command]
pub fn capture_current_desktop(state: State<AppState>) -> Result<(), String> {
    let current = *state.current_desktop.lock().unwrap();
    // 幅 240px でキャプチャする
    let thumbnail = desktop::capture_screen_thumbnail(240)?;

    let mut thumbnails = state.desktop_thumbnails.lock().unwrap();
    thumbnails.insert(current, thumbnail);
    Ok(())
}

#[tauri::command]
pub fn get_desktop_thumbnail(
    number: i32,
    state: State<AppState>,
) -> Option<desktop::ThumbnailData> {
    let thumbnails = state.desktop_thumbnails.lock().unwrap();
    thumbnails.get(&number).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_window_order_initializes_sorted_and_preserves_custom_order() {
        let mut order = Vec::new();
        sync_window_order(&mut order, &[30, 10, 20]);
        assert_eq!(order, vec![10, 20, 30]);

        // Swap 10 and 20
        order.swap(0, 1);
        assert_eq!(order, vec![20, 10, 30]);

        // Re-sync with same windows -> preserves swapped order
        sync_window_order(&mut order, &[30, 10, 20]);
        assert_eq!(order, vec![20, 10, 30]);

        // Close 10 and open 40, 5 -> removes 10 and appends new windows sorted
        sync_window_order(&mut order, &[40, 30, 5, 20]);
        assert_eq!(order, vec![20, 30, 5, 40]);
    }

    #[test]
    fn compute_swap_plan_regular_to_regular_no_stack() {
        // 3Win with 3 windows -> no stack
        let mut order = vec![10, 20, 30];
        let res = compute_swap_plan(&mut order, 10, 30, 3, true);
        assert_eq!(res, Some(None));
        assert_eq!(order, vec![30, 20, 10]);

        // Same window -> None
        assert_eq!(compute_swap_plan(&mut order, 20, 20, 3, true), None);
    }

    #[test]
    fn compute_swap_plan_regular_to_regular_with_stack() {
        // 3Win with 4 windows: stack = {10 (idx 0), 40 (idx 3)}, regular = {20 (idx 1), 30 (idx 2)}
        let mut order = vec![10, 20, 30, 40];
        let res = compute_swap_plan(&mut order, 20, 30, 3, true);
        assert_eq!(res, Some(None));
        assert_eq!(order, vec![10, 30, 20, 40]);
    }

    #[test]
    fn compute_swap_plan_regular_and_stack_leftover() {
        // 2Win with 3 windows: stack = {10 (idx 0), 30 (idx 2)}, regular = {20 (idx 1)}
        // Case 1: Drag regular 20 onto active stacked window 30 -> 20 enters stack & becomes active
        let mut order = vec![10, 20, 30];
        let res = compute_swap_plan(&mut order, 20, 30, 2, true);
        assert_eq!(res, Some(Some(20)));
        assert_eq!(order, vec![10, 30, 20]);

        // Case 2: Drag active stacked window 20 onto regular 30 -> 30 enters stack & becomes active
        let res2 = compute_swap_plan(&mut order, 20, 30, 2, true);
        assert_eq!(res2, Some(Some(30)));
        assert_eq!(order, vec![10, 20, 30]);

        // Case 3: Drag non-active stacked tab 40 onto regular 20 in 4-window stack [10, 20, 30, 40]
        // -> 40 moves to regular slot 1, 20 moves to leftover slot 3 & becomes active in stack
        let mut order4 = vec![10, 20, 30, 40];
        let res3 = compute_swap_plan(&mut order4, 40, 20, 2, true);
        assert_eq!(res3, Some(Some(20)));
        assert_eq!(order4, vec![10, 40, 30, 20]);
    }

    #[test]
    fn compute_swap_plan_regular_and_stack_main_slot() {
        // 2Win with 3 windows: stack = {10 (idx 0), 30 (idx 2)}, regular = {20 (idx 1)}
        // Case 1: Drag active stacked window 10 (idx 0) onto regular 20 (idx 1)
        // -> 20 moves to idx 0 (stack) and becomes active
        let mut order = vec![10, 20, 30];
        let res = compute_swap_plan(&mut order, 10, 20, 2, true);
        assert_eq!(res, Some(Some(20)));
        assert_eq!(order, vec![20, 10, 30]);

        // Case 2: Drag regular 10 (idx 1) onto active stacked window 20 (idx 0)
        // -> 10 moves to idx 0 (stack) and becomes active
        let res2 = compute_swap_plan(&mut order, 10, 20, 2, true);
        assert_eq!(res2, Some(Some(10)));
        assert_eq!(order, vec![10, 20, 30]);
    }

    #[test]
    fn choose_active_stack_hwnd_prioritizes_newly_added_override() {
        // Stack has main=10, older stacked=30, newly launched=40
        let stack = vec![10, 30, 40];

        // Newly launched window (40) is in stack -> becomes active over prev_active (30)
        assert_eq!(
            choose_active_stack_hwnd(&stack, Some(40), Some(30)),
            Some(40)
        );

        // Override is NOT in stack (e.g. landed in a sub-tile 20) -> preserves prev_active (30)
        assert_eq!(
            choose_active_stack_hwnd(&stack, Some(20), Some(30)),
            Some(30)
        );

        // No override -> preserves prev_active (30)
        assert_eq!(choose_active_stack_hwnd(&stack, None, Some(30)), Some(30));

        // Prev active closed -> falls back to main (10)
        assert_eq!(choose_active_stack_hwnd(&stack, None, Some(99)), Some(10));
    }

    #[test]
    fn registrable_app_window_spec_includes_minimized_on_current_desktop_and_excludes_others() {
        // Normal visible window on current desktop -> included
        assert!(is_registrable_app_window_spec(
            false,
            false,
            800,
            600,
            true,
            "Notepad",
            "Untitled",
            "notepad.exe",
            r"C:\Windows\notepad.exe"
        ));

        // Minimized window on current desktop -> included (even if cloaked UWP)
        assert!(is_registrable_app_window_spec(
            true,
            true,
            160,
            28,
            true,
            "ApplicationFrameWindow",
            "電卓",
            "CalculatorApp.exe",
            r"C:\Program Files\WindowsApps\CalculatorApp.exe"
        ));

        // Pre-warmed hidden cloaked window (not minimized) -> excluded
        assert!(!is_registrable_app_window_spec(
            false,
            true,
            800,
            600,
            true,
            "ApplicationFrameWindow",
            "設定",
            "SystemSettings.exe",
            r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe"
        ));

        // Window on another virtual desktop -> excluded
        assert!(!is_registrable_app_window_spec(
            false,
            true,
            800,
            600,
            false,
            "Notepad",
            "Other Desktop",
            "notepad.exe",
            r"C:\Windows\notepad.exe"
        ));

        // Shell / tile_wm windows -> excluded
        assert!(!is_registrable_app_window_spec(
            false,
            false,
            1920,
            1080,
            true,
            "Progman",
            "Program Manager",
            "explorer.exe",
            r"C:\Windows\explorer.exe"
        ));
        assert!(!is_registrable_app_window_spec(
            false,
            false,
            800,
            40,
            true,
            "Window",
            "tile_wm",
            "tile_wm.exe",
            r"H:\prj\tile_wm\tile_wm.exe"
        ));
    }

    #[test]
    fn merge_registered_apps_deduplicates_top_level_and_folder_children() {
        let mut existing = vec![
            config::AppConfig {
                path: r"C:\Windows\notepad.exe".into(),
                args: vec![],
                work_dir: Some(r"C:\Users\me".into()),
                children: vec![],
            },
            config::AppConfig {
                path: String::new(),
                args: vec![],
                work_dir: None,
                children: vec![config::AppConfig {
                    path: r"C:\Windows\System32\cmd.exe".into(),
                    args: vec!["/K".into()],
                    work_dir: Some(r"H:\prj".into()),
                    children: vec![],
                }],
            },
        ];

        let discovered = vec![
            // Duplicate of top-level (different case in path/work_dir) -> skipped
            config::AppConfig {
                path: r"c:\windows\notepad.exe".into(),
                args: vec![],
                work_dir: Some(r"c:\users\me".into()),
                children: vec![],
            },
            // Duplicate of folder child -> skipped
            config::AppConfig {
                path: r"C:\Windows\System32\cmd.exe".into(),
                args: vec!["/K".into()],
                work_dir: Some(r"H:\prj".into()),
                children: vec![],
            },
            // New explorer with folder arg -> added
            config::AppConfig {
                path: r"C:\Windows\explorer.exe".into(),
                args: vec![r"H:\prj\tile_wm".into()],
                work_dir: Some(r"H:\prj\tile_wm".into()),
                children: vec![],
            },
            // Duplicate within discovered batch -> added once
            config::AppConfig {
                path: r"C:\Windows\explorer.exe".into(),
                args: vec![r"H:\prj\tile_wm".into()],
                work_dir: Some(r"H:\prj\tile_wm".into()),
                children: vec![],
            },
        ];

        let added = merge_registered_apps(&mut existing, discovered);
        assert_eq!(added, 1);
        assert_eq!(existing.len(), 3);
        assert_eq!(existing[2].path, r"C:\Windows\explorer.exe");
        assert_eq!(existing[2].args, vec![r"H:\prj\tile_wm"]);
    }

    #[test]
    fn remove_app_button_removes_top_level_and_unwraps_folder() {
        let mut apps = vec![
            config::AppConfig {
                path: r"C:\a.exe".into(),
                args: vec![],
                work_dir: None,
                children: vec![],
            },
            config::AppConfig {
                path: String::new(),
                args: vec![],
                work_dir: None,
                children: vec![
                    config::AppConfig {
                        path: r"C:\b.exe".into(),
                        args: vec!["--one".into()],
                        work_dir: Some(r"C:\".into()),
                        children: vec![],
                    },
                    config::AppConfig {
                        path: r"C:\c.exe".into(),
                        args: vec![],
                        work_dir: None,
                        children: vec![],
                    },
                ],
            },
        ];

        // Remove child 0 from folder -> folder unwraps into single app C:\c.exe
        assert!(remove_app_button(
            &mut apps,
            1,
            Some(0),
            r"C:\b.exe",
            &["--one".to_string()],
            Some(r"C:\"),
        ));
        assert_eq!(apps.len(), 2);
        assert!(apps[1].children.is_empty());
        assert_eq!(apps[1].path, r"C:\c.exe");

        // Remove top-level app 0
        assert!(remove_app_button(
            &mut apps,
            0,
            None,
            r"C:\a.exe",
            &[],
            None
        ));
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].path, r"C:\c.exe");
    }

    #[test]
    fn expand_env_vars_substitutes_known_vars_and_preserves_unknown() {
        std::env::set_var("TILE_WM_TEST_VAR", r"C:\Custom\Dir");
        assert_eq!(
            expand_env_vars(r"%TILE_WM_TEST_VAR%\bin\app.exe"),
            r"C:\Custom\Dir\bin\app.exe"
        );
        assert_eq!(
            expand_env_vars(r"%TILE_WM_UNKNOWN_VAR_XYZ%\app.exe"),
            r"%TILE_WM_UNKNOWN_VAR_XYZ%\app.exe"
        );
        assert_eq!(
            expand_env_vars(r"C:\no\percent\path.exe"),
            r"C:\no\percent\path.exe"
        );
        assert_eq!(expand_env_vars(r"100%done"), r"100%done");
    }

    #[test]
    fn parse_windowsapps_path_recognizes_package_binaries_and_skips_aliases() {
        assert_eq!(
            parse_windowsapps_path(
                r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.25.3131.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe"
            ),
            Some((
                PathBuf::from(
                    r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.25.3131.0_x64__8wekyb3d8bbwe"
                ),
                "Microsoft.WindowsTerminal_1.25.3131.0_x64__8wekyb3d8bbwe".to_string(),
                "WindowsTerminal.exe".to_string(),
            ))
        );

        assert_eq!(
            parse_windowsapps_path(
                r"c:/program files/windowsapps/Microsoft.Paint_11.2609.441.0_x64__8wekyb3d8bbwe/PaintApp/mspaint.exe"
            ),
            Some((
                PathBuf::from(
                    r"c:\program files\windowsapps\Microsoft.Paint_11.2609.441.0_x64__8wekyb3d8bbwe"
                ),
                "Microsoft.Paint_11.2609.441.0_x64__8wekyb3d8bbwe".to_string(),
                r"PaintApp\mspaint.exe".to_string(),
            ))
        );

        // AppExecutionAlias paths in %LOCALAPPDATA%\Microsoft\WindowsApps must NOT be treated as package dirs
        assert_eq!(
            parse_windowsapps_path(r"C:\Users\masat\AppData\Local\Microsoft\WindowsApps\wt.exe"),
            None
        );
        assert_eq!(
            parse_windowsapps_path(
                r"C:\Users\masat\AppData\Local\Microsoft\WindowsApps\Microsoft.WindowsTerminal_8wekyb3d8bbwe\wt.exe"
            ),
            None
        );
        assert_eq!(parse_windowsapps_path(r"C:\Windows\explorer.exe"), None);
    }

    #[test]
    fn derive_package_family_name_handles_standard_and_underscored_names() {
        assert_eq!(
            derive_package_family_name_fallback(
                "Microsoft.WindowsTerminal_1.25.3131.0_x64__8wekyb3d8bbwe"
            ),
            Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe".to_string())
        );
        assert_eq!(
            derive_package_family_name_fallback("My_Custom_App_1.0.0.0_neutral_split_abc123def"),
            Some("My_Custom_App_abc123def".to_string())
        );
        assert_eq!(derive_package_family_name_fallback("not_a_package"), None);
    }

    #[test]
    fn parse_and_match_manifest_applications_extracts_id_and_aliases() {
        let wt_manifest = r#"<?xml version="1.0" encoding="utf-8"?>
<Package>
  <!-- <Application Id="Fake" Executable="Fake.exe" /> -->
  <Applications>
    <Application Id="App" Executable="WindowsTerminal.exe" EntryPoint="Windows.FullTrustApplication">
      <Extensions>
        <uap3:Extension Category="windows.appExecutionAlias" Executable="wt.exe">
          <uap3:AppExecutionAlias>
            <desktop:ExecutionAlias Alias="wt.exe" />
          </uap3:AppExecutionAlias>
        </uap3:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>"#;

        let entries = parse_manifest_applications(wt_manifest);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "App");
        assert_eq!(entries[0].executable, "WindowsTerminal.exe");
        assert_eq!(entries[0].aliases, vec!["wt.exe".to_string()]);

        let matched = match_manifest_application(&entries, "WindowsTerminal.exe").unwrap();
        assert_eq!(matched.id, "App");

        let multi_manifest = r#"<Applications>
  <Application Id="FirstApp" Executable="Sub\One.exe" />
  <Application Executable="Sub\Two.exe" Id="SecondApp">
    <Extensions>
      <uap5:Extension Category="windows.appExecutionAlias">
        <uap5:AppExecutionAlias>
          <desktop:ExecutionAlias Alias="two.exe"/>
          <desktop:ExecutionAlias Alias="TWO.EXE"/>
        </uap5:AppExecutionAlias>
      </uap5:Extension>
    </Extensions>
  </Application>
</Applications>"#;

        let multi_entries = parse_manifest_applications(multi_manifest);
        assert_eq!(multi_entries.len(), 2);
        let m2 = match_manifest_application(&multi_entries, r"Sub\Two.exe").unwrap();
        assert_eq!(m2.id, "SecondApp");
        assert_eq!(m2.aliases, vec!["two.exe".to_string()]);
    }

    #[test]
    fn format_windows_cmd_args_quotes_spaces_and_quotes() {
        assert_eq!(format_windows_cmd_args(&[]), "");
        assert_eq!(
            format_windows_cmd_args(&["-p".into(), "PowerShell 7".into(), r#"a"b"#.into()]),
            r#"-p "PowerShell 7" "a\"b""#
        );
    }

    #[test]
    fn resolves_installed_windows_terminal_alias_when_present() {
        let family = "Microsoft.WindowsTerminal_8wekyb3d8bbwe";
        let synthetic_old_root = Path::new(
            r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_0.0.0.0_x64__8wekyb3d8bbwe",
        );
        let Some(pkg_root) = resolve_current_package_root(synthetic_old_root, family) else {
            return; // Windows Terminal not installed on this machine
        };
        let manifest_path = pkg_root.join("AppxManifest.xml");
        let xml = std::fs::read_to_string(&manifest_path).expect("read AppxManifest.xml");
        let entries = parse_manifest_applications(&xml);
        let entry = match_manifest_application(&entries, "WindowsTerminal.exe")
            .expect("WindowsTerminal.exe entry in AppxManifest.xml");
        assert!(!entry.id.is_empty());
        assert!(entry
            .aliases
            .iter()
            .any(|a| a.eq_ignore_ascii_case("wt.exe")));
        let alias = find_existing_app_execution_alias(family, &entry.aliases)
            .expect("wt.exe AppExecutionAlias exists");
        assert!(alias
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with("wt.exe"));
    }
}
