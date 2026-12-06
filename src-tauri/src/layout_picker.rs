//! Right-click popup window for choosing one of the 16 tile layouts for a taskbar button slot.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{Emitter, Manager, State};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config;
use crate::tiling::TilingMode;
use crate::AppState;

static PICKER_SLOT: Mutex<usize> = Mutex::new(0);
static PICKER_GEN: AtomicU64 = AtomicU64::new(0);
static PICKER_SHOWN: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize)]
pub struct LayoutPickerState {
    pub slot: usize,
    pub current_layout: String,
    pub layouts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TileLayoutsChangedPayload {
    pub slot: usize,
    pub layout: String,
    pub layouts: Vec<String>,
}

pub fn is_picker_shown() -> bool {
    PICKER_SHOWN.load(Ordering::SeqCst)
}

#[tauri::command]
pub fn get_layout_picker_state(state: State<AppState>) -> LayoutPickerState {
    let layouts = state.config.lock().unwrap().normalized_tile_layouts();
    let raw_slot = *PICKER_SLOT.lock().unwrap();
    let slot = if layouts.is_empty() {
        0
    } else {
        raw_slot.min(layouts.len() - 1)
    };
    let current_layout = layouts.get(slot).cloned().unwrap_or_default();
    LayoutPickerState {
        slot,
        current_layout,
        layouts,
    }
}

#[tauri::command]
pub fn hide_layout_picker(app: tauri::AppHandle) {
    PICKER_GEN.fetch_add(1, Ordering::SeqCst);
    PICKER_SHOWN.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("layout_picker") {
        let _ = w.hide();
    }
}

#[tauri::command]
pub fn select_tile_layout(
    app: tauri::AppHandle,
    state: State<AppState>,
    slot: usize,
    layout: String,
) -> Result<Vec<String>, String> {
    let canonical = TilingMode::from_layout_id(&layout)
        .ok_or_else(|| format!("unknown tile layout: {}", layout))?
        .as_str()
        .to_string();

    let layouts = {
        let mut cfg = state.config.lock().unwrap();
        let mut vec = cfg.normalized_tile_layouts();
        if slot >= vec.len() {
            return Err(format!("invalid tile button slot: {}", slot));
        }
        vec[slot] = canonical.clone();
        cfg.tile_layouts = vec;
        config::save_config(&cfg);
        cfg.tile_layouts.clone()
    };

    hide_layout_picker(app.clone());

    let _ = app.emit(
        "tile-layouts-changed",
        TileLayoutsChangedPayload {
            slot,
            layout: canonical,
            layouts: layouts.clone(),
        },
    );

    Ok(layouts)
}

/// Ask whether to change the slot's layout, add a new tile button, or cancel.
/// Returns "change", "add" or "cancel".
#[tauri::command]
pub async fn ask_layout_action() -> Result<String, String> {
    let res = tauri::async_runtime::spawn_blocking(|| {
        let msg: Vec<u16> = "レイアウトを変更しますか、それとも新しいtileボタンとして追加しますか？\n\n［はい］変更　／　［いいえ］追加　／　［キャンセル］中止"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let title: Vec<u16> = "タイルレイアウト"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            MessageBoxW(
                HWND(std::ptr::null_mut()),
                windows::core::PCWSTR(msg.as_ptr()),
                windows::core::PCWSTR(title.as_ptr()),
                MB_YESNOCANCEL | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND,
            )
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(if res == IDYES {
        "change"
    } else if res == IDNO {
        "add"
    } else {
        "cancel"
    }
    .to_string())
}

/// Append a new tile button with `layout`.
#[tauri::command]
pub fn add_tile_layout(
    app: tauri::AppHandle,
    state: State<AppState>,
    layout: String,
) -> Result<Vec<String>, String> {
    let canonical = TilingMode::from_layout_id(&layout)
        .ok_or_else(|| format!("unknown tile layout: {}", layout))?
        .as_str()
        .to_string();
    let (slot, layouts) = {
        let mut cfg = state.config.lock().unwrap();
        let mut vec = cfg.normalized_tile_layouts();
        vec.push(canonical.clone());
        cfg.tile_layouts = vec;
        config::save_config(&cfg);
        (cfg.tile_layouts.len() - 1, cfg.tile_layouts.clone())
    };
    hide_layout_picker(app.clone());
    let _ = app.emit(
        "tile-layouts-changed",
        TileLayoutsChangedPayload {
            slot,
            layout: String::new(),
            layouts: layouts.clone(),
        },
    );
    Ok(layouts)
}

/// Remove tile button `slot`. The last remaining button cannot be removed.
#[tauri::command]
pub fn delete_tile_layout(
    app: tauri::AppHandle,
    state: State<AppState>,
    slot: usize,
) -> Result<Vec<String>, String> {
    let layouts = {
        let mut cfg = state.config.lock().unwrap();
        let mut vec = cfg.normalized_tile_layouts();
        if vec.len() <= 1 {
            return Err("last tile button cannot be deleted".to_string());
        }
        if slot >= vec.len() {
            return Err(format!("invalid tile button slot: {}", slot));
        }
        vec.remove(slot);
        cfg.tile_layouts = vec;
        config::save_config(&cfg);
        cfg.tile_layouts.clone()
    };
    hide_layout_picker(app.clone());
    let _ = app.emit(
        "tile-layouts-changed",
        TileLayoutsChangedPayload {
            slot,
            layout: String::new(),
            layouts: layouts.clone(),
        },
    );
    Ok(layouts)
}

/// Show the layout picker popup for taskbar button `slot` (0..tile_layouts.len()).
/// `(x, y, w, h)` is the clicked button's rect in physical pixels; `pop_w`/`pop_h` the popup size in physical pixels.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn show_layout_picker(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    slot: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pop_w: i32,
    pop_h: i32,
) -> Result<(), String> {
    let slot_count = state.config.lock().unwrap().tile_layouts.len();
    if slot >= slot_count {
        return Err(format!("invalid tile button slot: {}", slot));
    }

    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    let main_hwnd = main.hwnd().map_err(|e| e.to_string())?;
    let mut mrect = RECT::default();
    unsafe {
        let _ = GetWindowRect(HWND(main_hwnd.0), &mut mrect);
    }

    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };

    // Prefer opening below the taskbar; flip above if it would overflow the bottom edge.
    let gap = 4;
    let below_top = mrect.bottom.max(y + h) + gap;
    let py = if below_top + pop_h <= screen_h {
        below_top
    } else {
        (mrect.top.min(y) - pop_h - gap).max(0)
    };
    let px = (x + w / 2 - pop_w / 2).min(screen_w - pop_w).max(0);

    *PICKER_SLOT.lock().unwrap() = slot;

    // Close menu window if it was open
    if let Some(state) = app.try_state::<AppState>() {
        *state.menu_shown.lock().unwrap() = false;
    }
    if let Some(menu) = app.get_webview_window("menu") {
        let _ = menu.hide();
    }

    let popup = if let Some(win) = app.get_webview_window("layout_picker") {
        let _ = win.set_size(tauri::PhysicalSize::new(pop_w, pop_h));
        win
    } else {
        let win = tauri::WebviewWindowBuilder::new(
            &app,
            "layout_picker",
            tauri::WebviewUrl::App("layout_picker.html".into()),
        )
        .title("tile_wm layout picker")
        .inner_size(pop_w as f64, pop_h as f64)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .focused(true)
        .visible(false)
        .build()
        .map_err(|e| format!("build layout_picker: {}", e))?;
        let _ = win.set_size(tauri::PhysicalSize::new(pop_w, pop_h));
        win
    };

    crate::app_bar::remove_window_border(&popup);
    popup
        .set_position(tauri::PhysicalPosition::new(px, py))
        .map_err(|e| e.to_string())?;
    let _ = popup.eval("window.__refresh && window.__refresh()");
    popup.show().map_err(|e| e.to_string())?;
    let _ = popup.set_focus();

    let gen = PICKER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    PICKER_SHOWN.store(true, Ordering::SeqCst);

    let popup_hwnd_raw: isize = popup.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let main_hwnd_raw: isize = main_hwnd.0 as isize;
    let app_clone = app.clone();

    std::thread::spawn(move || {
        // Give the window a brief moment to settle after show+focus
        std::thread::sleep(Duration::from_millis(300));

        loop {
            std::thread::sleep(Duration::from_millis(150));

            if PICKER_GEN.load(Ordering::SeqCst) != gen || !PICKER_SHOWN.load(Ordering::SeqCst) {
                return;
            }

            let fg_hwnd: isize = unsafe { GetForegroundWindow().0 as isize };
            if fg_hwnd == popup_hwnd_raw {
                continue;
            }
            if fg_hwnd == main_hwnd_raw {
                // Keep picker open if focus briefly stayed on taskbar right after right-click,
                // unless user explicitly clicked another taskbar element (which hides it).
                if let Some(win) = app_clone.get_webview_window("layout_picker") {
                    let _ = win.set_focus();
                }
                continue;
            }

            // Debounce before hiding when user clicks outside
            std::thread::sleep(Duration::from_millis(100));
            if PICKER_GEN.load(Ordering::SeqCst) != gen {
                return;
            }
            let fg_hwnd2: isize = unsafe { GetForegroundWindow().0 as isize };
            if fg_hwnd2 != popup_hwnd_raw && fg_hwnd2 != main_hwnd_raw {
                PICKER_SHOWN.store(false, Ordering::SeqCst);
                if let Some(win) = app_clone.get_webview_window("layout_picker") {
                    let _ = win.hide();
                }
                return;
            }
        }
    });

    Ok(())
}
