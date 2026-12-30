mod app_bar;
mod commands;
mod config;
mod desktop;
mod folder_popup;
mod hotkey;
mod layout_picker;
mod spacing_resize;
mod stack_bar;
mod vdesk;
pub mod tiling;
mod win_event;
mod window_group;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use tauri::Manager;

pub struct AppState {
    pub config: Mutex<config::Config>,
    pub current_desktop: Mutex<i32>,
    pub tiling_modes: Mutex<HashMap<i32, tiling::TilingMode>>,
    /// Per-desktop ordered list of tiled window HWNDs (index 0 = main, 1..n = sub, n.. = stacked).
    pub window_orders: Mutex<HashMap<i32, Vec<isize>>>,
    /// Per-desktop active tile regions (including transient drag-resized boundaries).
    pub active_tiles: Mutex<HashMap<i32, tiling::ActiveTileLayout>>,
    /// True while the user is actively dragging a window's titlebar.
    pub is_dragging: AtomicBool,
    pub float_window_pos: Mutex<(i32, i32)>,
    pub desktop_thumbnails: Mutex<HashMap<i32, desktop::ThumbnailData>>,
    pub snap_states: Mutex<HashMap<isize, hotkey::SnapState>>,
    /// Set to true while the menu is intentionally shown.
    pub menu_shown: Mutex<bool>,
    /// Incremented each time show_menu_window is called.
    /// A monitor thread compares this against its birth generation
    /// to detect stale threads and exit.
    pub menu_generation: Mutex<u64>,
    /// True while a modal dialog spawned from the menu is open (pauses focus-loss auto-hide).
    pub menu_dialog_open: AtomicBool,
    /// True while an app-button deletion confirmation dialog is open (prevents re-entrancy).
    pub app_delete_dialog_open: AtomicBool,
    /// Per-desktop stacked window state for the main-window tab-bar.
    pub stack_states: Mutex<HashMap<i32, stack_bar::StackState>>,
    /// True once `set_window_size` has applied the DOM-measured main window size.
    /// Prevents `register_app_bar` from overwriting the measured width if WebView2
    /// completes layout before `setup()` reaches `register_app_bar`.
    pub main_window_sized: Mutex<bool>,
}

use windows::core::w;
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, ResetEvent, SetEvent, WaitForSingleObject, INFINITE,
};

struct SendHandle(isize);
unsafe impl Send for SendHandle {}

unsafe fn handle_single_instance() -> Result<(), windows::core::Error> {
    // Create or open a named event to signal termination
    let terminate_event = CreateEventW(None, true, false, w!("Local\\tile_wm_terminate_event"))?;

    // Create a named mutex to detect running instances
    let mutex = CreateMutexW(None, false, w!("Local\\tile_wm_singleton_mutex"))?;

    if GetLastError() == ERROR_ALREADY_EXISTS {
        println!(
            "[tile_wm] Another instance of tile_wm is already running. Signaling it to exit..."
        );
        SetEvent(terminate_event)?;

        // Wait up to 5 seconds for the other instance to exit and release the mutex
        let wait_res = WaitForSingleObject(mutex, 5000);
        if wait_res == WAIT_OBJECT_0 || wait_res == WAIT_ABANDONED {
            println!("[tile_wm] Successfully acquired singleton mutex. Old instance exited.");
        } else {
            println!(
                "[tile_wm] Warning: Wait timed out or failed ({:?}). Continuing anyway.",
                wait_res
            );
        }

        // Reset the event so we don't immediately terminate ourselves when we listen
        ResetEvent(terminate_event)?;
    }

    let terminate_event_send = SendHandle(terminate_event.0 as isize);
    // Spawn a listener thread to exit when the terminate event is signaled by a new instance
    std::thread::spawn(move || unsafe {
        let handle =
            windows::Win32::Foundation::HANDLE(terminate_event_send.0 as *mut std::ffi::c_void);
        let wait_res = WaitForSingleObject(handle, INFINITE);
        if wait_res == WAIT_OBJECT_0 {
            println!("[tile_wm] Another instance started. Exiting...");
            std::process::exit(0);
        }
    });

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    unsafe {
        if let Err(e) = handle_single_instance() {
            eprintln!("[tile_wm] Error initializing single instance: {:?}", e);
        }
    }

    let config = config::load_config();
    let float_pos = (config.window_x, config.window_y);

    // 起動時に実際の仮想デスクトップ番号を取得
    let initial_desktop = desktop::get_current_desktop_number().unwrap_or(1);
    let initial_desktop_for_thread = initial_desktop;

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            config: Mutex::new(config.clone()),
            current_desktop: Mutex::new(initial_desktop),
            tiling_modes: Mutex::new(HashMap::new()),
            window_orders: Mutex::new(HashMap::new()),
            active_tiles: Mutex::new(HashMap::new()),
            is_dragging: AtomicBool::new(false),
            float_window_pos: Mutex::new(float_pos),
            desktop_thumbnails: Mutex::new(HashMap::new()),
            snap_states: Mutex::new(HashMap::new()),
            menu_shown: Mutex::new(false),
            menu_generation: Mutex::new(0),
            menu_dialog_open: AtomicBool::new(false),
            app_delete_dialog_open: AtomicBool::new(false),
            stack_states: Mutex::new(HashMap::new()),
            main_window_sized: Mutex::new(false),
        })
        .setup(move |app| {
            let window = app.get_webview_window("main").unwrap();
            let desktop_count = desktop::get_desktop_count().unwrap_or(4);
            let state = app.state::<AppState>();
            app_bar::register_app_bar(
                &window,
                &state.main_window_sized,
                config.bar_height,
                desktop_count,
                config.window_x,
                config.window_y,
            )?;

            // Apply window_shadow setting to tile_wm's pre-created windows.
            // With shadow on, let DWM round the corners. With shadow off, DWM would
            // re-enable the shadow when rounding, so the main bar is rounded via CSS instead.
            for label in ["main", "menu", "stack_bar", "layout_picker"] {
                if let Some(w) = app.get_webview_window(label) {
                    let _ = w.set_shadow(config.window_shadow);
                    if config.window_shadow {
                        if let Ok(h) = w.hwnd() {
                            unsafe {
                                use windows::Win32::Foundation::HWND;
                                use windows::Win32::Graphics::Dwm::{
                                    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE,
                                };
                                let pref: i32 = 2; // DWMWCP_ROUND
                                let _ = DwmSetWindowAttribute(
                                    HWND(h.0),
                                    DWMWA_WINDOW_CORNER_PREFERENCE,
                                    &pref as *const _ as *const std::ffi::c_void,
                                    std::mem::size_of::<i32>() as u32,
                                );
                            }
                        }
                    }
                }
            }

            // Configure pre-created stack_bar window (borderless + WS_EX_TOOLWINDOW)
            stack_bar::init_stack_bar(app.handle());

            // Start desktop listener thread
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                desktop::listen_desktop_switch(app_handle, initial_desktop_for_thread);
            });

            // Start global hotkey hook thread (Ctrl+Alt+Win+F12/F11)
            let app_handle_hotkey = app.handle().clone();
            std::thread::spawn(move || {
                hotkey::install_hotkey_hook(app_handle_hotkey);
            });

            // Start window creation/destruction monitor
            // Automatically re-tiles when windows appear/disappear in tiling mode
            let app_handle_we = app.handle().clone();
            win_event::listen_window_events(app_handle_we);

            // Start foreground window maximize monitor
            // Lowers tile_wm behind maximized windows and restores topmost on restore
            let app_handle_max = app.handle().clone();
            std::thread::spawn(move || {
                win_event::listen_maximize_events(app_handle_max);
            });

            // Start titlebar drag-and-drop swap monitor (active in non-float tiling modes)
            let app_handle_drag = app.handle().clone();
            std::thread::spawn(move || {
                win_event::listen_drag_swap_events(app_handle_drag);
            });

            // Start inner-spacing drag-resize monitor (active in non-float tiling modes)
            let app_handle_spacing = app.handle().clone();
            std::thread::spawn(move || {
                spacing_resize::listen_spacing_drag_events(app_handle_spacing);
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::update_config,
            commands::get_desktop_apps,
            commands::focus_window,
            commands::activate_window,
            commands::close_window,
            commands::move_window_to_desktop,
            commands::get_desktops,
            commands::get_current_desktop,
            commands::switch_desktop,
            commands::get_tiling_mode,
            commands::set_tiling_mode,
            commands::cycle_tiling_layout,
            commands::apply_tiling,
            commands::get_window_list,
            commands::debug_window_list,
            commands::debug_print_windows,
            commands::toggle_devtools_size,
            commands::set_float_pos,
            commands::open_config_file,
            commands::open_help_url,
            commands::show_menu_window,
            commands::hide_menu_window,
            commands::resize_menu_window,
            window_group::get_window_groups,
            window_group::preview_window_group_capture,
            window_group::register_window_group,
            window_group::launch_window_group,
            window_group::confirm_delete_window_group,
            folder_popup::show_folder_popup,
            folder_popup::hide_folder_popup,
            folder_popup::resize_folder_popup,
            folder_popup::get_folder_popup_index,
            folder_popup::notify_apps_changed,
            layout_picker::show_layout_picker,
            layout_picker::hide_layout_picker,
            layout_picker::get_layout_picker_state,
            layout_picker::select_tile_layout,
            layout_picker::ask_layout_action,
            layout_picker::add_tile_layout,
            layout_picker::delete_tile_layout,
            commands::quit_app,
            commands::reload_app,
            commands::set_window_size,
            commands::toggle_flip_main,
            commands::capture_current_desktop,
            commands::get_desktop_thumbnail,
            commands::launch_app,
            commands::get_app_icon,
            commands::register_current_desktop_apps,
            commands::confirm_delete_app_button,
            stack_bar::get_stack_state,
            stack_bar::select_stack_window,
            stack_bar::close_stack_window,
            stack_bar::start_stack_tab_drag,
            stack_bar::finish_stack_tab_drag,
            stack_bar::cancel_stack_tab_drag,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
