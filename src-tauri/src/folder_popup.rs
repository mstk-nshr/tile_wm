//! Hover popup window that lists the apps contained in an apps-bar folder.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{Emitter, Manager};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;

static FOLDER_INDEX: Mutex<Option<usize>> = Mutex::new(None);
static FOLDER_GEN: AtomicU64 = AtomicU64::new(0);

#[tauri::command]
pub fn get_folder_popup_index() -> Option<usize> {
    *FOLDER_INDEX.lock().unwrap()
}

#[tauri::command]
pub fn notify_apps_changed(app: tauri::AppHandle) {
    let _ = app.emit("apps-changed", ());
}

#[tauri::command]
pub fn hide_folder_popup(app: tauri::AppHandle) {
    FOLDER_GEN.fetch_add(1, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("folder") {
        let _ = w.hide();
    }
}

#[tauri::command]
pub fn resize_folder_popup(app: tauri::AppHandle, width: i32, height: i32) {
    if let Some(w) = app.get_webview_window("folder") {
        let _ = w.set_size(tauri::PhysicalSize::new(width, height));
    }
}

/// Show the popup for folder `index`. (x, y, w, h) is the folder button's
/// screen rect in physical pixels; pop_w/pop_h the popup size in physical pixels.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn show_folder_popup(
    app: tauri::AppHandle,
    index: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pop_w: i32,
    pop_h: i32,
) -> Result<(), String> {
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    let main_hwnd = main.hwnd().map_err(|e| e.to_string())?;
    let mut mrect = RECT::default();
    unsafe {
        let _ = GetWindowRect(HWND(main_hwnd.0), &mut mrect);
    }
    let top = mrect.bottom.max(y + h);
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let px = x.min(screen_w - pop_w).max(0);

    *FOLDER_INDEX.lock().unwrap() = Some(index);

    let popup = if let Some(win) = app.get_webview_window("folder") {
        let _ = win.set_size(tauri::PhysicalSize::new(pop_w, pop_h));
        let _ = win.eval("window.__refresh && window.__refresh()");
        win
    } else {
        let win = tauri::WebviewWindowBuilder::new(
            &app,
            "folder",
            tauri::WebviewUrl::App("folder.html".into()),
        )
        .title("tile_wm folder")
        .inner_size(pop_w as f64, pop_h as f64)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .focused(false)
        .visible(false)
        .build()
        .map_err(|e| format!("build folder popup: {}", e))?;
        crate::app_bar::remove_window_border(&win);
        let _ = win.set_size(tauri::PhysicalSize::new(pop_w, pop_h));
        win
    };

    popup
        .set_position(tauri::PhysicalPosition::new(px, top))
        .map_err(|e| e.to_string())?;
    popup.show().map_err(|e| e.to_string())?;

    let gen = FOLDER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let popup_hwnd: isize = popup.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let btn = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: top,
    };
    let app_clone = app.clone();
    std::thread::spawn(move || {
        let mut outside = 0;
        loop {
            std::thread::sleep(Duration::from_millis(100));
            if FOLDER_GEN.load(Ordering::SeqCst) != gen {
                break;
            }
            let (cx, cy, prect) = unsafe {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let mut r = RECT::default();
                let _ = GetWindowRect(HWND(popup_hwnd as *mut _), &mut r);
                (pt.x, pt.y, r)
            };
            let inside = |r: &RECT| cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom;
            if inside(&btn) || inside(&prect) {
                outside = 0;
            } else {
                outside += 1;
                if outside >= 3 {
                    if let Some(w) = app_clone.get_webview_window("folder") {
                        let _ = w.hide();
                    }
                    break;
                }
            }
        }
    });
    Ok(())
}
