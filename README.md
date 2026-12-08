# 🪟 tile_wm

<img src="sample_taskbar.png" alt="tile_wm taskbar screenshot" width="700"/>

**tile_wm** is a custom top taskbar application for Windows 11.  
It provides intuitive virtual desktop switching and automatic window tiling with a simple UI.

Built with [Tauri v2](https://v2.tauri.app/) (Rust + Web frontend), it is lightweight and high-performance.

---

## Table of Contents

- [Main Features](#main-features)
  - [🖥️ Virtual Desktop Management](#️-virtual-desktop-management)
  - [📐 Window Tiling](#-window-tiling)
  - [🔄 Layout Cycle / Customization](#-layout-cycle--customization)
  - [📌 Float Mode](#-float-mode)
  - [🎯 Window Drag & Drop (Moving Between Virtual Desktops)](#-window-drag-drop-moving-between-virtual-desktops)
  - [⌨️ Hotkeys](#️-hotkeys)
  - [📋 Popup Menu](#-popup-menu)
  - [⚙️ Configuration File](#️-configuration-file)
- [Requirements](#requirements)
- [Build and Run](#build-and-run)
  - [Development Mode](#development-mode)
  - [Production Build](#production-build)
- [Configuration](#configuration)
  - [Configuration Items List](#configuration-items-list)
  - [Configuration Example](#configuration-example)
- [Project Structure](#project-structure)
- [Used Technologies](#used-technologies)
- [License](#license)

---

## Main Features

### 🖥️ Virtual Desktop Management

- Switch virtual desktops with a single click using buttons on the taskbar
- Follows real-time switching via Windows standard `Ctrl+Win+←/→`
- Monitors the registry (`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops`) to accurately obtain the current desktop number
- Each virtual desktop maintains its own independent tiling mode

### 📐 Window Tiling

Automatically arranges windows on the active virtual desktop according to the selected layout.

The taskbar provides a **Float** button (<img src="public/icons/float.png" width="20" alt="float"/> no tiling / free placement) and **customizable tiling buttons** whose count and initial layouts are configured by `tile_layouts` in `config.toml` (defaults to 3 buttons: `lr_left`, `lr_split_r_main_l`, `grid4_tl`). Adding or removing entries in `tile_layouts` changes the number of tiling buttons displayed on the taskbar (an empty array `[]` shows only the Float button; empty strings `""` are automatically filled with fallback layouts).

Right-clicking any tiling button opens a **4×4 layout picker popup** where you can choose from **16 preset layouts**. After you pick a layout, a dialog asks whether to **change** the clicked button's layout (Yes), **add** a new tiling button with that layout (No), or cancel. Changing immediately updates the button icon and its tiling behavior; adding appends a new button. Either way the result is persisted to `config.toml` (`tile_layouts`).

Middle-clicking (mouse wheel button) a tiling button **deletes** it (the last remaining tiling button cannot be deleted).

| Icon | Layout ID | Layout (Main Window Position) |
|------|-----------|-------------------------------|
| <img src="public/icons/layout_tb_top.png" width="24" alt="tb_top"/> | `tb_top` | Top/bottom 2-split (top main) |
| <img src="public/icons/layout_tb_bottom.png" width="24" alt="tb_bottom"/> | `tb_bottom` | Top/bottom 2-split (bottom main) |
| <img src="public/icons/layout_lr_left.png" width="24" alt="lr_left"/> | `lr_left` | Left/right 2-split (left main) |
| <img src="public/icons/layout_lr_right.png" width="24" alt="lr_right"/> | `lr_right` | Left/right 2-split (right main) |
| <img src="public/icons/layout_lr_split_l_main_r.png" width="24" alt="lr_split_l_main_r"/> | `lr_split_l_main_r` | Left/right 2-split, left split top/bottom (right main) |
| <img src="public/icons/layout_lr_split_r_main_l.png" width="24" alt="lr_split_r_main_l"/> | `lr_split_r_main_l` | Left/right 2-split, right split top/bottom (left main) |
| <img src="public/icons/layout_tb_split_t_main_b.png" width="24" alt="tb_split_t_main_b"/> | `tb_split_t_main_b` | Top/bottom 2-split, top split left/right (bottom main) |
| <img src="public/icons/layout_tb_split_b_main_t.png" width="24" alt="tb_split_b_main_t"/> | `tb_split_b_main_t` | Top/bottom 2-split, bottom split left/right (top main) |
| <img src="public/icons/layout_grid4_tl.png" width="24" alt="grid4_tl"/> | `grid4_tl` | 2×2 grid (top-left main) |
| <img src="public/icons/layout_grid4_tr.png" width="24" alt="grid4_tr"/> | `grid4_tr` | 2×2 grid (top-right main) |
| <img src="public/icons/layout_col3_split_r.png" width="24" alt="col3_split_r"/> | `col3_split_r` | 3 columns, right split top/bottom (center main) |
| <img src="public/icons/layout_col3_split_c.png" width="24" alt="col3_split_c"/> | `col3_split_c` | 3 columns, center split top/bottom (center-top main) |
| <img src="public/icons/layout_col3_split_l.png" width="24" alt="col3_split_l"/> | `col3_split_l` | 3 columns, left split top/bottom (center main) |
| <img src="public/icons/layout_col3_split_cr.png" width="24" alt="col3_split_cr"/> | `col3_split_cr` | 3 columns, center & right split top/bottom (center-top main) |
| <img src="public/icons/layout_col3_split_cl.png" width="24" alt="col3_split_cl"/> | `col3_split_cl` | 3 columns, center & left split top/bottom (center-top main) |
| <img src="public/icons/layout_col3_split_lr.png" width="24" alt="col3_split_lr"/> | `col3_split_lr` | 3 columns, left & right split top/bottom (center main) |

- Sub-windows are automatically arranged relative to the main window (in 3-column layouts, `split_ratio_x` sets the center column width and the left/right columns split the remainder equally)
- Automatically detects window increases/decreases and re-applies tiling (with debounce processing)
- Possible to set window titles and process names to exclude from tiling

### 🔄 Layout Cycle / Customization

- **Cycle**: Clicking the currently active tiling button again rotates windows across slots so the next window moves into the main area
- **Customize Button**: Right-clicking any tiling button lets you pick any of the 16 layouts and choose to change that button or add a new one; middle-clicking a tiling button deletes it (the last one is protected). If a changed button is currently active, the new layout is applied immediately to the current desktop. You can also change the number of buttons by adding/removing entries in `tile_layouts` in `config.toml`

### 🎯 Window Drag & Drop (Moving Between Virtual Desktops)

- Dragging an application icon on the taskbar to another desktop button moves that window to the destination virtual desktop
- Automatically switches to the destination desktop and focuses the moved window

### 🚀 App Launcher Bar (apps-bar)

- Drag an application icon from the desktop icon bar and drop it onto the apps-bar area to add a launcher button for that app (saved to `config.toml` as an `[[apps]]` entry; duplicates are ignored)
- The executable path is registered, with its folder as the working directory (`work_dir`); arguments are not carried over (edit `config.toml` to add them)
- Middle-click (mouse wheel button) a launcher button to remove it from the apps-bar
- **Folders**: Drag an apps-bar icon and drop it onto another apps-bar icon to merge them into a folder. Dropping an icon onto a folder icon adds that app to the folder
  - The folder icon is a Android-home-screen-style composite of up to 4 of its app icons (2×2)
  - Hover over a folder icon to show a popup with all apps in the folder; click an app icon to launch it, middle-click it to remove it from the folder
  - When a folder is left with a single app it reverts to a normal launcher button; an empty folder is deleted
  - Folders are saved in `config.toml` as an `[[apps]]` entry with nested `[[apps.children]]` entries

### ⌨️ Hotkeys

Using a low-level keyboard hook (`WH_KEYBOARD_LL`), the following hotkeys are provided application-wide:

| Hotkey | Function |
|--------|----------|
| `Ctrl + Alt + Win + F12` | Move foreground window to the right desktop |
| `Ctrl + Alt + Win + F11` | Move foreground window to the left desktop |
| `Ctrl + Alt + Win + F` | Fit active window to empty screen space |
| `Win + ←` | Snap window to left half / top-left / bottom-left |
| `Win + →` | Snap window to right half / top-right / bottom-right |
| `Win + ↑` | Snap window upward (Top-Left/Top-Right) or maximize to work area |
| `Win + ↓` | Snap window downward (Bottom-Left/Bottom-Right), restore, or minimize |

- **Virtual Desktop Window Move (`Ctrl+Alt+Win+F11/F12`)**: Moves the window to the adjacent virtual desktop, automatically switches to that desktop, and restores focus to the moved window.
- **Empty Space Fit (`Ctrl+Alt+Win+F`)**: Calculates the boundary of available empty space on the current monitor based on visible windows and spacing settings, and resizes/moves the active window to fit.
- **Window Snapping (`Win + Arrow Keys`)**: Overrides default Windows snapping to respect configured taskbar and screen margins/spacings (`top_spacing`, `inner_spacing`, `split_ratio_x`, etc.) and `flip_main` orientation.

### 📋 Popup Menu

Clicking the menu button (⋮) at the left end of the taskbar displays a context menu:

- **🚀 Add App Button** - Add apprication launch buttons of all apps in the current desktop
- **📦 Register Window-Group** — Capture all non-minimized windows taller than 300px on the current desktop (executable path, position, size, working directory, and command-line arguments) and save them to `config.toml` with a group name and shortcut key (`0-9`, `A-Z`)
- **Saved window-groups** — Displays saved group names and shortcuts in the menu; clicking an item or pressing its shortcut key while the menu is open launches all saved apps and restores their remembered positions and sizes (right-click to delete with confirmation dialog)
- **📝 Edit config.toml** — Open the configuration file in the default editor
- **❓ Help** — Show version information and a brief usage guide
- **🔄 Reload** — Reload the application
- **Exit** — Exit the application

The menu automatically closes when the `Escape` key is pressed or focus is lost.

### 📌 Floatting Taskbar

- Dragging the background area of taskbar - such as left space of the menu button (⋮) - moves the taskbar to any position on the screen
- Float position is automatically saved to the configuration file and restored on next startup

### ⚙️ Configuration File

- Automatically generated at `%LOCALAPPDATA%\tile_wm\config.toml`
- Appearance (colors, size), tiling parameters, spacing, etc. can be set in TOML format
- Configuration changes can be made by directly editing the file from the menu or via the app's settings UI for immediate reflection

---

## Requirements

| Item | Version / Requirement |
|------|-----------------------|
| **OS** | Windows 11 |
| **Rust** | 2021 Edition or later ([rustup](https://rustup.rs/) for installation) |
| **Node.js** | 18 or later ([Node.js](https://nodejs.org/)) |
| **npm** | 9 or later |

---

## Build and Run

### Development Mode

```bash
# Clone the repository
git clone https://github.com/yourusername/tile_wm.git
cd tile_wm

# Install frontend dependencies
npm install

# Start development server (hot-reload Tauri desktop app)
npm run tauri dev
```

### Production Build

```bash
# Build frontend and compile Rust binary
npm run tauri build
```

The executable is generated at `src-tauri/target/release/tile_wm.exe`.

> **Note**: On first build, Tauri system dependencies may need to be installed. See the [Tauri v2 Prerequisites Guide](https://v2.tauri.app/start/prerequisites/) for details.

---

## Configuration

The configuration file is automatically generated at `%LOCALAPPDATA%\tile_wm\config.toml` on first launch.  
It can also be opened directly via the menu's **📝 Edit config.toml**.

### Configuration Items List

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `bar_height` | integer | `40` | Taskbar height (pixels) |
| `split_ratio_x` | integer | `50` | Horizontal split ratio (%) |
| `split_ratio_y` | integer | `50` | Vertical split ratio (%) |
| `exclude_titles` | string array | `[]` | List of window title substrings to exclude from tiling |
| `exclude_processes` | string array | `["tile_wm.exe"]` | List of process names to exclude from tiling |
| `window_x` | integer | `12` | Taskbar window X coordinate (float position) |
| `window_y` | integer | `7` | Taskbar window Y coordinate (float position) |
| `window_bg_rgba` | integer array | `[32, 32, 32, 255]` | Taskbar background color (RGBA) |
| `button_fg_rgb` | integer array | `[136, 136, 136]` | Button text color (RGB) |
| `button_bg_rgb` | integer array | `[32, 32, 32]` | Button background color (RGB) |
| `button_highlight_fg_rgb` | integer array | `[255, 255, 255]` | Button hover text color (RGB) |
| `button_highlight_bg_rgb` | integer array | `[53, 155, 234]` | Button hover background color (RGB) |
| `flip_main` | boolean | `false` | Flip left/right orientation for `Win + Arrow` snapping |
| `window_shadow` | boolean | `false` | Draw the OS drop shadow around tile_wm's own windows |
| `tile_layouts` | string array | `["lr_left", "lr_split_r_main_l", "grid4_tl"]` | Layout IDs assigned to the taskbar tiling buttons; the array length determines how many tiling buttons are shown (see layout table above; `[]` shows Float only) |
| `min_window_height` | integer | `220` | Minimum window height for tiling (pixels) |
| `top_spacing` | integer | `55` | Top screen margin (taskbar height) |
| `bottom_spacing` | integer | `10` | Bottom screen margin |
| `left_spacing` | integer | `10` | Left screen margin |
| `right_spacing` | integer | `10` | Right screen margin |
| `inner_spacing` | integer | `10` | Inner spacing between windows when tiling |
| `window_groups` | object array | `[]` | Saved window groups (`name`, `shortcut`, `windows`), where each window entry stores `path`, `args`, `work_dir`, `x`, `y`, `width`, `height` |

> **Supplementary**: Keys in the configuration file should be written in snake_case.

### Configuration Example

```toml
bar_height = 36
split_ratio_x = 60
split_ratio_y = 50
exclude_titles = ["Calculator", "Settings"]
exclude_processes = ["tile_wm.exe"]
window_x = 200
window_y = 50
window_bg_rgba = [48, 48, 48, 255]
button_fg_rgb = [180, 180, 180]
button_bg_rgb = [48, 48, 48]
button_highlight_fg_rgb = [255, 255, 255]
button_highlight_bg_rgb = [64, 120, 242]
flip_main = false
tile_layouts = ["lr_left", "lr_split_r_main_l", "grid4_tl"]
min_window_height = 220
top_spacing = 40
bottom_spacing = 10
left_spacing = 10
right_spacing = 10
inner_spacing = 6

[[apps]]
path = 'C:\Windows\explorer.exe'
args = []

[[apps]]
path = '%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe'
args = []
```

---

## Project Structure

```
tile_wm/
├── index.html                  # Main window (taskbar) HTML
├── menu.html                   # Popup menu HTML
├── layout_picker.html          # Right-click layout picker popup HTML
├── package.json                # Frontend dependencies
├── vite.config.ts              # Vite build configuration
├── specification.md            # Design specification
├── sample_taskbar.png          # Screenshot
├── public/
│   └── icons/                  # Tiling mode icons
│       ├── float.png
│       └── layout_*.png        # 16 preset layout icons
├── src/                        # Frontend (JavaScript / CSS)
│   ├── main.js                 # Main window logic
│   ├── layouts.js              # 16 layout definitions & metadata
│   ├── layout_picker.js        # Right-click layout picker logic
│   ├── layout_picker.css       # Right-click layout picker styles
│   ├── menu.js                 # Popup menu logic
│   ├── styles.css              # Taskbar styles
│   └── menu.css                # Menu styles
└── src-tauri/                  # Rust backend
    ├── Cargo.toml              # Rust dependencies
    ├── tauri.conf.json         # Tauri configuration
    ├── icons/                  # App icons
    └── src/
        ├── main.rs             # Entry point
        ├── lib.rs              # App initialization & module management
        ├── config.rs           # Configuration file read/write
        ├── app_bar.rs          # Windows AppBar registration & window placement
        ├── desktop.rs          # Virtual desktop management (registry / COM / winvd)
        ├── tiling.rs           # Tiling layout calculation engine (16 layouts)
        ├── commands.rs         # Tauri IPC commands (frontend ↔ backend)
        ├── layout_picker.rs    # Right-click layout picker popup window
        ├── folder_popup.rs     # apps-bar folder hover popup window
        ├── hotkey.rs           # Global hotkeys (WH_KEYBOARD_LL)
        └── win_event.rs        # Window increase/decrease detection & automatic tiling
```

---

## Used Technologies

| Category | Technology |
|----------|------------|
| **Frontend** | [Vite](https://vitejs.dev/) + Vanilla JS + CSS |
| **Desktop Framework** | [Tauri v2](https://v2.tauri.app/) |
| **Backend** | [Rust](https://www.rust-lang.org/) 2021 Edition |
| **Windows API** | [windows-rs](https://github.com/microsoft/windows-rs) 0.58 |
| **Serialization** | [serde](https://serde.rs/) / [toml](https://github.com/toml-rs/toml) |
| **Virtual Desktop API** | [winvd](https://crates.io/crates/winvd) 0.0.49 |
| **Logging** | [log](https://crates.io/crates/log) |

---

## License

[MIT](./LICENSE)

---

> **tile_wm** — Making desktop management on Windows 11 more comfortable.