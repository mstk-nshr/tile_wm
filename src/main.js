import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { DEFAULT_TILE_LAYOUTS, getLayoutMeta } from "./layouts.js";

// ─── State ─────────────────────────────────────────────────────────────────
let currentDesktop = 1;
let currentMode = "free";
let config = null;
let uwpIconSize = 40; // updated by loadConfig()

// ─── DOM refs ─────────────────────────────────────────────────────────────
const taskbar = document.getElementById("taskbar");
const desktopSection = document.getElementById("desktop-section");
const tilingSection = document.getElementById("tiling-section");
const menuBtn = document.getElementById("menu-btn");
const floatWindow = document.getElementById("float-window");
const floatHeader = document.getElementById("float-header");
const floatDesktopBtns = document.getElementById("float-desktop-btns");
const floatTilingBtnsContainer = document.getElementById("float-tiling-btns");
let tilingBtns = [];
let floatTilingBtns = [];
let desktopBtns = [];
let floatDskBtns = [];

// ─── Init ─────────────────────────────────────────────────────────────────
async function init() {
  let desktopList = [];
  try {
    desktopList = await invoke("get_desktops");
  } catch (e) {
    console.error("Failed to get desktops:", e);
    desktopList = [1, 2, 3, 4]; // fallback
  }

  // Dynamically create desktop buttons
  createDesktopButtons(desktopList);
  setupGlobalDragAndDrop();

  try {
    await loadConfig();
  } catch (e) {
    console.error("Config load failed (non-fatal):", e);
    renderTilingButtons();
  }
  if (tilingBtns.length === 0) {
    renderTilingButtons();
  }
  try {
    await loadDesktopState();
  } catch (e) {
    console.error(e);
  }
  try {
    await loadTilingState();
  } catch (e) {
    console.error(e);
  }

  // Desktop switching
  desktopBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const num = parseInt(btn.dataset.desktop);
      switchDesktop(num);
    });
  });
  floatDskBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const num = parseInt(btn.dataset.desktop);
      switchDesktop(num);
    });
  });

  // Clicking elsewhere on the taskbar closes the layout picker
  document.addEventListener("click", () => {
    invoke("hide_layout_picker").catch(() => { });
  });

  // Menu — opens a separate popup window via Rust
  menuBtn.addEventListener("click", async (e) => {
    e.stopPropagation();
    invoke("hide_layout_picker").catch(() => { });
    try {
      await invoke("show_menu_window");
    } catch (err) {
      console.error("show_menu_window failed:", err);
    }
  });

  // Middle-click (mouse wheel button) on menu button → quit the app
  menuBtn.addEventListener("auxclick", async (e) => {
    if (e.button === 1) {
      e.preventDefault();
      e.stopPropagation();
      try {
        await invoke("quit_app");
      } catch (err) {
        console.error("quit_app on auxclick failed:", err);
      }
    }
  });

  // Float window drag
  setupFloatWindowDrag();

  // Listen for desktop changes from system (Ctrl+Win+Arrow)
  try {
    await listen("desktop-changed", (event) => {
      updateDesktopUI(event.payload);
      loadTilingState();
      updateDesktopIcons();
    });
  } catch (e) {
    console.error("Event listen failed:", e);
  }

  // Listen for fit-error events from Rust (Ctrl+Win+Alt+F)
  try {
    await listen("fit-error", (event) => {
      showSystemMessage(event.payload);
    });
  } catch (e) {
    console.error("fit-error listen failed:", e);
  }

  try {
    await listen("apps-changed", async () => {
      try { config = await invoke("get_config"); } catch (e) { return; }
      await renderAppsSection();
    });
  } catch (e) {
    console.error("apps-changed listen failed:", e);
  }

  try {
    await listen("tile-layouts-changed", async (event) => {
      const { slot, layout, layouts } = event.payload || {};
      const slotBtn = document.querySelector(`.tiling-btn[data-slot="${slot}"]`);
      const wasActive = !!(slotBtn && slotBtn.classList.contains("active"));
      if (config && Array.isArray(layouts)) {
        config.tile_layouts = layouts;
      }
      updateTilingIcons();
      if (wasActive && layout) {
        await setTilingMode(layout);
      }
    });
  } catch (e) {
    console.error("tile-layouts-changed listen failed:", e);
  }

  try {
    await listen("tiling-mode-changed", (event) => {
      if (typeof event.payload === "string") {
        currentMode = event.payload;
        updateTilingUI(currentMode);
      }
    });
  } catch (e) {
    console.error("tiling-mode-changed listen failed:", e);
  }

  updateDesktopIcons();
  setInterval(updateDesktopIcons, 2000);

  setupThumbnailHover();

  // Measure rendered content width and resize window to fit exactly
  requestAnimationFrame(() => {
    // Double rAF ensures layout is complete before measuring
    requestAnimationFrame(() => fitWindowToContent());
  });
}

function setupThumbnailHover() {
  let currentHoveredBtn = null;

  document.addEventListener("mouseover", async (e) => {
    const btn = e.target.closest(".desktop-btn, .float-desktop-btn");
    if (!btn) return;
    if (currentHoveredBtn === btn) return;

    currentHoveredBtn = btn;
    const num = parseInt(btn.dataset.desktop, 10);
    if (isNaN(num)) return;

    // 現在のデスクトップ（ホバー開始時点）のスクリーンショットをキャプチャ
    try {
      await invoke("capture_current_desktop");
    } catch (err) {
      console.error("Failed to capture screen:", err);
    }

    // 対象のデスクトップのサムネイルを取得して表示
    try {
      const thumb = await invoke("get_desktop_thumbnail", { number: num });
      const canvasEl = btn.querySelector(".desktop-thumbnail-canvas");

      if (!thumb || !canvasEl || currentHoveredBtn !== btn) {
        if (canvasEl) canvasEl.classList.add("hidden");
        return;
      }

      canvasEl.width = thumb.width;
      canvasEl.height = thumb.height;
      const ctx = canvasEl.getContext("2d");
      const clamped = new Uint8ClampedArray(thumb.rgba);
      const imgData = new ImageData(clamped, thumb.width, thumb.height);
      ctx.putImageData(imgData, 0, 0);

      canvasEl.classList.remove("hidden");
    } catch (err) {
      console.error("Failed to get thumbnail:", err);
    }
  });

  document.addEventListener("mouseout", (e) => {
    const btn = e.target.closest(".desktop-btn, .float-desktop-btn");
    if (!btn) return;
    if (e.relatedTarget && btn.contains(e.relatedTarget)) return;

    currentHoveredBtn = null;
    const canvasEl = btn.querySelector(".desktop-thumbnail-canvas");
    if (canvasEl) {
      canvasEl.classList.add("hidden");
    }
  });

  document.addEventListener("click", () => {
    currentHoveredBtn = null;
    document.querySelectorAll(".desktop-thumbnail-canvas").forEach(canvas => {
      canvas.classList.add("hidden");
    });
  });
}

// ─── Config ───────────────────────────────────────────────────────────────
async function loadConfig() {
  try {
    config = await invoke("get_config");
    if (config && config.bar_height) {
      taskbar.style.height = `${config.bar_height}px`;
      // Adjust button & icon size relative to bar_height (1px margin each side)
      const btnSize = config.bar_height - 2;
      const iconSize = Math.round(btnSize * 0.64);
      // UWP icons (square AppxManifest logos) have generous transparent padding,
      // so they can be drawn almost edge-to-edge inside the button.
      // Non-UWP icons already fill the source image, so we keep a small inner margin.
      uwpIconSize = btnSize - 3;              // button border − 3px (inner margin)
      const desktopIconSize = btnSize - 6;     // small inner margin

      // Calculate screen aspect ratio
      const screenWidth = window.screen.width || 1920;
      const screenHeight = window.screen.height || 1080;
      const aspect = screenWidth / screenHeight;

      taskbar.style.setProperty('--bar-height', `${config.bar_height}px`);
      taskbar.style.setProperty('--btn-size', `${btnSize}px`);
      taskbar.style.setProperty('--icon-size', `${iconSize}px`);
      taskbar.style.setProperty('--uwp-icon-size', `${uwpIconSize}px`);
      taskbar.style.setProperty('--desktop-icon-size', `${desktopIconSize}px`);
      taskbar.style.setProperty('--screen-aspect', `${aspect}`);
    }
    if (config && config.window_bg_rgba) {
      const [r, g, b, a] = config.window_bg_rgba;
      taskbar.style.background = `rgba(${r}, ${g}, ${b}, ${a / 255})`;
    }
    if (config && config.button_fg_rgb) {
      taskbar.style.setProperty('--button-fg-rgb', config.button_fg_rgb.join(', '));
    }
    if (config && config.button_bg_rgb) {
      taskbar.style.setProperty('--button-bg-rgb', config.button_bg_rgb.join(', '));
    }
    if (config && config.button_highlight_fg_rgb) {
      taskbar.style.setProperty('--button-highlight-fg-rgb', config.button_highlight_fg_rgb.join(', '));
    }
    if (config && config.button_highlight_bg_rgb) {
      taskbar.style.setProperty('--button-highlight-bg-rgb', config.button_highlight_bg_rgb.join(', '));
    }
    renderTilingButtons();
    await renderAppsSection();
  } catch (e) {
    console.error("Failed to load config:", e);
  }
}

let renderAppsGen = 0;

async function renderAppsSection() {
  const myGen = ++renderAppsGen;
  const appsSection = document.getElementById("apps-section");
  if (!appsSection) return;
  appsSection.innerHTML = "";

  const apps = config?.apps || [];
  if (apps.length === 0) {
    const prevSep = appsSection.previousElementSibling;
    if (prevSep && prevSep.classList.contains("separator")) {
      prevSep.style.display = "none";
    }
    appsSection.style.display = "none";
    requestAnimationFrame(() => fitWindowToContent(true));
    return;
  }

  const prevSep = appsSection.previousElementSibling;
  if (prevSep && prevSep.classList.contains("separator")) {
    prevSep.style.display = "";
  }
  appsSection.style.display = "flex";

  for (let appIndex = 0; appIndex < apps.length; appIndex++) {
    if (myGen !== renderAppsGen) return;
    const app = apps[appIndex];
    const isFolder = Array.isArray(app.children) && app.children.length > 0;
    const btn = document.createElement("button");
    btn.className = isFolder ? "app-btn folder-btn" : "app-btn";
    btn.draggable = true;

    const baseName = (p) => (p.split(/[/\\]/).pop() || p).replace(/\.exe$/i, "");
    const title = isFolder ? app.children.map((c) => baseName(c.path)).join(", ") : baseName(app.path);
    btn.title = isFolder
      ? title
      : `${title}${app.args && app.args.length > 0 ? " " + app.args.join(" ") : ""}`;

    const iconSpan = document.createElement("span");
    iconSpan.className = "icon";
    btn.appendChild(iconSpan);

    // ── Drag & drop between apps-bar icons (merge into folder) ──
    btn.addEventListener("dragstart", (e) => {
      draggingBarApp = app;
      draggingAppPath = "";
      e.dataTransfer.setData("text", "app-bar");
      e.dataTransfer.effectAllowed = "move";
      btn.classList.add("dragging");
    });
    btn.addEventListener("dragend", () => {
      draggingBarApp = null;
      btn.classList.remove("dragging");
      document.querySelectorAll(".app-btn.drop-target").forEach((el) => el.classList.remove("drop-target"));
    });
    const canDrop = () => draggingBarApp && draggingBarApp !== app;
    btn.addEventListener("dragenter", () => { if (canDrop()) btn.classList.add("drop-target"); });
    btn.addEventListener("dragover", () => { if (canDrop()) btn.classList.add("drop-target"); });
    btn.addEventListener("dragleave", (e) => {
      if (!btn.contains(e.relatedTarget)) btn.classList.remove("drop-target");
    });
    btn.addEventListener("drop", async (e) => {
      if (!canDrop()) return;
      e.preventDefault();
      e.stopPropagation();
      btn.classList.remove("drop-target");
      const dragged = draggingBarApp;
      draggingBarApp = null;
      await mergeApps(dragged, app);
    });

    if (isFolder) {
      // Hover → popup with all apps in the folder
      let hoverTimer = null;
      btn.addEventListener("mouseenter", () => {
        if (draggingBarApp) return;
        clearTimeout(hoverTimer);
        hoverTimer = setTimeout(() => showFolderPopup(btn, app), 150);
      });
      btn.addEventListener("mouseleave", () => clearTimeout(hoverTimer));

      // Middle-click shows confirmation dialog and removes this folder if OK
      btn.addEventListener("auxclick", async (e) => {
        if (e.button !== 1) return;
        e.preventDefault();
        e.stopPropagation();
        await invoke("hide_folder_popup").catch(() => { });
        try {
          const deleted = await invoke("confirm_delete_app_button", {
            index: appIndex,
            childIndex: null,
            path: "",
            args: [],
            workDir: null,
          });
          if (deleted) {
            config = await invoke("get_config");
            await renderAppsSection();
          }
        } catch (err) {
          console.error("confirm_delete_app_button failed:", err);
        }
      });
    } else {
      btn.addEventListener("click", async () => {
        try {
          await invoke("launch_app", {
            path: app.path,
            args: app.args || [],
            workDir: app.work_dir || null,
          });
        } catch (err) {
          console.error("launch_app failed:", err);
        }
      });

      // Middle-click shows confirmation dialog and removes this app from the apps bar if OK
      btn.addEventListener("auxclick", async (e) => {
        if (e.button !== 1) return;
        e.preventDefault();
        e.stopPropagation();
        try {
          const deleted = await invoke("confirm_delete_app_button", {
            index: appIndex,
            childIndex: null,
            path: app.path,
            args: app.args || [],
            workDir: app.work_dir || null,
          });
          if (deleted) {
            config = await invoke("get_config");
            await renderAppsSection();
          }
        } catch (err) {
          console.error("confirm_delete_app_button failed:", err);
        }
      });
    }
    // Prevent middle-click autoscroll
    btn.addEventListener("mousedown", (e) => {
      if (e.button === 1) e.preventDefault();
    });

    appsSection.appendChild(btn);

    // Fetch app icon(s) asynchronously
    if (isFolder) {
      const grid = document.createElement("span");
      grid.className = "folder-grid";
      iconSpan.appendChild(grid);
      for (const child of app.children.slice(0, 4)) {
        const cell = document.createElement("span");
        cell.className = "folder-cell";
        grid.appendChild(cell);
        const src = await getAppIcon(child.path);
        if (myGen !== renderAppsGen) return;
        if (src) {
          const img = document.createElement("img");
          img.src = src;
          img.draggable = false;
          cell.appendChild(img);
        }
      }
    } else {
      const src = await getAppIcon(app.path);
      if (myGen !== renderAppsGen) return;
      if (src) {
        const img = document.createElement("img");
        img.src = src;
        img.alt = title;
        img.draggable = false;
        iconSpan.appendChild(img);
      } else {
        iconSpan.textContent = title.charAt(0).toUpperCase() || "A";
      }
    }
  }

  if (myGen === renderAppsGen) {
    requestAnimationFrame(() => fitWindowToContent(true));
  }
}

function getTileLayouts() {
  if (config && Array.isArray(config.tile_layouts)) {
    return config.tile_layouts;
  }
  return DEFAULT_TILE_LAYOUTS;
}

function attachTilingButtonEvents(btn) {
  btn.addEventListener("click", async () => {
    invoke("hide_layout_picker").catch(() => { });
    const mode = btn.dataset.mode;
    if (mode === currentMode) {
      try {
        await invoke("cycle_tiling_layout");
        await invoke("apply_tiling");
      } catch (e) {
        console.error("Cycle layout failed:", e);
      }
    } else {
      await setTilingMode(mode);
    }
  });

  if (btn.dataset.slot !== undefined) {
    btn.addEventListener("mousedown", (e) => {
      if (e.button === 1) e.preventDefault();
    });
    btn.addEventListener("auxclick", async (e) => {
      if (e.button !== 1) return;
      e.preventDefault();
      e.stopPropagation();
      if (getTileLayouts().length <= 1) return;
      const slot = parseInt(btn.dataset.slot, 10);
      if (isNaN(slot)) return;
      try {
        await invoke("delete_tile_layout", { slot });
      } catch (err) {
        console.error("delete_tile_layout failed:", err);
      }
    });
    btn.addEventListener("contextmenu", async (e) => {
      e.preventDefault();
      e.stopPropagation();
      const slot = parseInt(btn.dataset.slot, 10);
      if (isNaN(slot)) return;
      await openLayoutPicker(btn, slot);
    });
  }
}

function renderTilingButtons() {
  const layouts = getTileLayouts();

  if (tilingSection) {
    tilingSection.innerHTML = "";

    const freeBtn = document.createElement("button");
    freeBtn.id = "tiling-free";
    freeBtn.className = "tiling-btn";
    freeBtn.dataset.mode = "free";
    freeBtn.title = "Float mode";
    freeBtn.innerHTML = `<span class="icon"><img src="/icons/float.png" alt="Float" /></span>`;
    attachTilingButtonEvents(freeBtn);
    tilingSection.appendChild(freeBtn);

    layouts.forEach((layoutId, slot) => {
      const meta = getLayoutMeta(layoutId);
      const btn = document.createElement("button");
      btn.id = `tiling-slot-${slot}`;
      btn.className = "tiling-btn";
      btn.dataset.slot = String(slot);
      btn.dataset.mode = meta.id;
      btn.title = `${meta.label}（右クリックで変更）`;

      const iconSpan = document.createElement("span");
      iconSpan.className = "icon";
      const img = document.createElement("img");
      img.src = meta.icon;
      img.alt = meta.label;
      img.draggable = false;
      iconSpan.appendChild(img);
      btn.appendChild(iconSpan);

      attachTilingButtonEvents(btn);
      tilingSection.appendChild(btn);
    });

    tilingBtns = Array.from(tilingSection.querySelectorAll(".tiling-btn"));
  }

  if (floatTilingBtnsContainer) {
    floatTilingBtnsContainer.innerHTML = "";

    const freeBtn = document.createElement("button");
    freeBtn.className = "float-tiling-btn";
    freeBtn.dataset.mode = "free";
    freeBtn.textContent = "Free";
    attachTilingButtonEvents(freeBtn);
    floatTilingBtnsContainer.appendChild(freeBtn);

    layouts.forEach((layoutId, slot) => {
      const meta = getLayoutMeta(layoutId);
      const btn = document.createElement("button");
      btn.className = "float-tiling-btn";
      btn.dataset.slot = String(slot);
      btn.dataset.mode = meta.id;
      btn.title = `${meta.label}（右クリックで変更）`;
      btn.textContent = `Tile ${slot + 1}`;
      attachTilingButtonEvents(btn);
      floatTilingBtnsContainer.appendChild(btn);
    });

    floatTilingBtns = Array.from(floatTilingBtnsContainer.querySelectorAll(".float-tiling-btn"));
  }

  updateTilingUI(currentMode);
  requestAnimationFrame(() => fitWindowToContent(true));
}

function updateTilingIcons() {
  const layouts = getTileLayouts();
  const existingSlots = tilingSection
    ? tilingSection.querySelectorAll(".tiling-btn[data-slot]").length
    : -1;
  if (existingSlots !== layouts.length) {
    renderTilingButtons();
    return;
  }

  layouts.forEach((layoutId, slot) => {
    const meta = getLayoutMeta(layoutId);
    const btn = tilingSection?.querySelector(`.tiling-btn[data-slot="${slot}"]`);
    if (btn) {
      btn.dataset.mode = meta.id;
      btn.title = `${meta.label}（右クリックで変更）`;
      const img = btn.querySelector(".icon img");
      if (img) {
        img.src = meta.icon;
        img.alt = meta.label;
      }
    }
    const floatBtn = floatTilingBtnsContainer?.querySelector(`.float-tiling-btn[data-slot="${slot}"]`);
    if (floatBtn) {
      floatBtn.dataset.mode = meta.id;
      floatBtn.title = `${meta.label}（右クリックで変更）`;
    }
  });
  updateTilingUI(currentMode);
}

const LAYOUT_PICKER_WIDTH = 224;
const LAYOUT_PICKER_HEIGHT = 228;

async function openLayoutPicker(btn, slot) {
  const r = btn.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const pos = await getCurrentWindow().outerPosition();
  try {
    await invoke("show_layout_picker", {
      slot,
      x: Math.round(pos.x + r.left * dpr),
      y: Math.round(pos.y + r.top * dpr),
      w: Math.round(r.width * dpr),
      h: Math.round(r.height * dpr),
      popW: Math.round(LAYOUT_PICKER_WIDTH * dpr),
      popH: Math.round(LAYOUT_PICKER_HEIGHT * dpr),
    });
  } catch (err) {
    console.error("show_layout_picker failed:", err);
  }
}

let draggingAppPath = "";

async function addAppToAppsBar(path) {
  if (!path || !config) return;
  const apps = config.apps || (config.apps = []);
  const norm = (s) => s.toLowerCase();
  if (apps.some((a) => norm(a.path) === norm(path))) return;
  // Working directory: the executable's parent folder
  const work_dir = path.replace(/[\\/][^\\/]*$/, "");
  apps.push(work_dir && work_dir !== path ? { path, args: [], work_dir } : { path, args: [] });
  try {
    await invoke("update_config", { newConfig: config });
  } catch (err) {
    console.error("update_config failed:", err);
  }
  await renderAppsSection();
}

let globalDnDInitialized = false;
function setupGlobalDragAndDrop() {
  if (globalDnDInitialized) return;
  globalDnDInitialized = true;

  document.addEventListener("dragover", (e) => {
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = "move";
    }
  });

  document.addEventListener("dragenter", (e) => {
    e.preventDefault();
    document.getElementById("apps-section")?.classList.toggle(
      "drag-hover", !!e.target.closest("#apps-section"));
    document.querySelectorAll(".desktop-item-container, .float-desktop-btn").forEach(el => {
      el.classList.remove("drag-hover");
    });

    const container = e.target.closest(".desktop-item-container");
    if (container) {
      container.classList.add("drag-hover");
    } else {
      const floatBtn = e.target.closest(".float-desktop-btn");
      if (floatBtn) {
        floatBtn.classList.add("drag-hover");
      }
    }
  });

  document.addEventListener("dragleave", (e) => {
    const container = e.target.closest(".desktop-item-container");
    const floatBtn = e.target.closest(".float-desktop-btn");
    if (container && !container.contains(e.relatedTarget)) {
      container.classList.remove("drag-hover");
    }
    if (floatBtn && !floatBtn.contains(e.relatedTarget)) {
      floatBtn.classList.remove("drag-hover");
    }
  });

  document.addEventListener("dragend", () => {
    document.getElementById("apps-section")?.classList.remove("drag-hover");
    document.querySelectorAll(".desktop-item-container, .float-desktop-btn").forEach(el => {
      el.classList.remove("drag-hover");
    });
    taskbar.classList.remove("dragging-active");
  });

  document.addEventListener("drop", async (e) => {
    e.preventDefault();
    document.querySelectorAll(".desktop-item-container, .float-desktop-btn").forEach(el => {
      el.classList.remove("drag-hover");
    });
    taskbar.classList.remove("dragging-active");

    const hwndStr = e.dataTransfer.getData("text");
    const hwnd = parseInt(hwndStr, 10);

    const appsSec = document.getElementById("apps-section");
    if (appsSec) appsSec.classList.remove("drag-hover");
    if (e.target.closest("#apps-section")) {
      const path = draggingAppPath;
      draggingAppPath = "";
      await addAppToAppsBar(path);
      return;
    }

    const container = e.target.closest(".desktop-item-container");
    const floatBtn = e.target.closest(".float-desktop-btn");

    let targetDesktop = null;
    if (container) {
      targetDesktop = parseInt(container.dataset.desktop, 10);
    } else if (floatBtn) {
      targetDesktop = parseInt(floatBtn.dataset.desktop, 10);
    }

    if (!isNaN(hwnd) && targetDesktop !== null && !isNaN(targetDesktop)) {
      try {
        await invoke("move_window_to_desktop", { hwnd, desktopNumber: targetDesktop });
        await switchDesktop(targetDesktop);
        // Restore/activate without toggling minimize: the moved window is usually the
        // only/top window on the target desktop, so focus_window would minimize it.
        await invoke("activate_window", { hwnd });
      } catch (err) {
        console.error("Failed to drag-and-drop move window:", err);
      }
    }
  });
}

// ─── Apps-bar folders ──────────────────────────────────────────────────────
let draggingBarApp = null;
const appIconCache = new Map();

async function getAppIcon(path) {
  if (appIconCache.has(path)) return appIconCache.get(path);
  try {
    const b64 = await invoke("get_app_icon", { path });
    if (b64) appIconCache.set(path, b64);
    return b64 || null;
  } catch (e) {
    return null;
  }
}

async function saveApps() {
  try {
    await invoke("update_config", { newConfig: config });
  } catch (err) {
    console.error("update_config failed:", err);
  }
  await renderAppsSection();
}

// Drop `dragged` onto `target`: create a folder from two apps, or add to an existing folder.
async function mergeApps(dragged, target) {
  const apps = config?.apps;
  if (!apps) return;
  const di = apps.indexOf(dragged);
  const ti = apps.indexOf(target);
  if (di < 0 || ti < 0 || di === ti) return;
  const flat = (a) => (Array.isArray(a.children) && a.children.length > 0 ? a.children : [a]);
  if (Array.isArray(target.children) && target.children.length > 0) {
    target.children.push(...flat(dragged));
  } else {
    apps[ti] = { path: "", args: [], children: [target, ...flat(dragged)] };
  }
  apps.splice(di, 1);
  await saveApps();
}

async function showFolderPopup(btn, folder) {
  const index = config.apps.indexOf(folder);
  if (index < 0) return;
  const r = btn.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const pos = await getCurrentWindow().outerPosition();
  const cell = config.bar_height - 2;
  const n = folder.children.length;
  const cols = Math.min(n, 4);
  const rows = Math.ceil(n / 4);
  try {
    await invoke("show_folder_popup", {
      index,
      x: Math.round(pos.x + r.left * dpr),
      y: Math.round(pos.y + r.top * dpr),
      w: Math.round(r.width * dpr),
      h: Math.round(r.height * dpr),
      popW: Math.round((cols * cell + (cols - 1) * 2 + 12 + 2) * dpr),
      popH: Math.round((rows * cell + (rows - 1) * 2 + 12 + 2) * dpr),
    });
  } catch (err) {
    console.error("show_folder_popup failed:", err);
  }
}
// ─── Desktop ──────────────────────────────────────────────────────────────
function createDesktopButtons(desktopList) {
  desktopSection.innerHTML = "";
  floatDesktopBtns.innerHTML = "";

  desktopBtns = [];
  floatDskBtns = [];

  desktopList.forEach((num, index) => {
    // Insert separator before each desktop group after the first
    if (index > 0) {
      const sep = document.createElement("div");
      sep.className = "separator";
      desktopSection.appendChild(sep);
    }

    const container = document.createElement("div");
    container.className = "desktop-item-container";
    container.dataset.desktop = num;

    const btn = document.createElement("div");
    btn.className = "desktop-btn";
    btn.dataset.desktop = num;

    const label = document.createElement("span");
    label.className = "desktop-num-label";
    label.textContent = num;
    btn.appendChild(label);

    const canvas = document.createElement("canvas");
    canvas.className = "desktop-thumbnail-canvas hidden";
    btn.appendChild(canvas);

    container.appendChild(btn);
    desktopBtns.push(btn);

    const iconsDiv = document.createElement("div");
    iconsDiv.className = "desktop-icons";
    iconsDiv.id = `desktop-icons-${num}`;
    container.appendChild(iconsDiv);

    desktopSection.appendChild(container);

    const fbtn = document.createElement("div");
    fbtn.className = "float-desktop-btn";
    fbtn.dataset.desktop = num;

    const flabel = document.createElement("span");
    flabel.className = "desktop-num-label";
    flabel.textContent = num;
    fbtn.appendChild(flabel);

    const fcanvas = document.createElement("canvas");
    fcanvas.className = "desktop-thumbnail-canvas hidden";
    fbtn.appendChild(fcanvas);

    floatDesktopBtns.appendChild(fbtn);
    floatDskBtns.push(fbtn);
  });
}

// ─── Desktop Icons ────────────────────────────────────────────────────────
/**
 * UWP Square*Logo PNGs carry generous transparent padding around the artwork.
 * Detect the bounding box of non-transparent pixels and rescale the artwork
 * to fill the target size so the icon visually matches non-UWP icons.
 */
function cropAndResizeImage(dataUrl, targetSize) {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const c = document.createElement("canvas");
        c.width = img.width;
        c.height = img.height;
        const ctx = c.getContext("2d");
        ctx.drawImage(img, 0, 0);
        const data = ctx.getImageData(0, 0, c.width, c.height);
        const px = data.data;
        let minX = c.width, minY = c.height, maxX = -1, maxY = -1;
        for (let y = 0; y < c.height; y++) {
          for (let x = 0; x < c.width; x++) {
            const a = px[(y * c.width + x) * 4 + 3];
            if (a > 8) {
              if (x < minX) minX = x;
              if (x > maxX) maxX = x;
              if (y < minY) minY = y;
              if (y > maxY) maxY = y;
            }
          }
        }
        if (maxX < 0) {
          resolve(dataUrl); // fully transparent — keep original
          return;
        }
        const cropW = maxX - minX + 1;
        const cropH = maxY - minY + 1;
        const out = document.createElement("canvas");
        out.width = targetSize;
        out.height = targetSize;
        const octx = out.getContext("2d");
        octx.imageSmoothingEnabled = true;
        octx.imageSmoothingQuality = "high";
        octx.drawImage(c, minX, minY, cropW, cropH, 0, 0, targetSize, targetSize);
        resolve(out.toDataURL("image/png"));
      } catch (e) {
        // CORS-tainted canvas, etc. — fall back to the original
        resolve(dataUrl);
      }
    };
    img.onerror = () => resolve(dataUrl);
    img.src = dataUrl;
  });
}

// Cache of the last rendered app list, used as a key for diff detection.
let _lastAppsKey = "";
let desktopAppOrders = {};
function _appsFingerprint(desktopApps) {
  // Signature: per-desktop list of hwnd+process_name+minimized, plus
  // currentDesktop so that desktop switches and minimize/restore changes
  // force a DOM rebuild and thus the grayscale filter gets updated.
  const parts = [`cd=${currentDesktop}`];
  for (const numStr of Object.keys(desktopApps).sort()) {
    const apps = desktopApps[numStr];
    const sig = apps
      .map((a) => `${a.hwnd}:${a.process_name}:${a.is_minimized ? "m" : "a"}`)
      .join(",");
    parts.push(`${numStr}=[${sig}]`);
  }
  return parts.join("|");
}

async function updateDesktopIcons() {
  try {
    const desktopApps = await invoke("get_desktop_apps");

    // Maintain stable icon order even when active window changes.
    for (const [numStr, apps] of Object.entries(desktopApps)) {
      if (!desktopAppOrders[numStr]) {
        desktopAppOrders[numStr] = [];
      }
      const currentHwnds = apps.map((app) => app.hwnd);

      // Remove apps that are no longer present on this desktop
      desktopAppOrders[numStr] = desktopAppOrders[numStr].filter((hwnd) =>
        currentHwnds.includes(hwnd)
      );

      // Append newly discovered apps to the end
      currentHwnds.forEach((hwnd) => {
        if (!desktopAppOrders[numStr].includes(hwnd)) {
          desktopAppOrders[numStr].push(hwnd);
        }
      });

      // Sort the apps based on the stable order
      apps.sort((a, b) => {
        return desktopAppOrders[numStr].indexOf(a.hwnd) - desktopAppOrders[numStr].indexOf(b.hwnd);
      });
    }

    // Diff against the previous poll: if nothing changed, do absolutely
    // nothing — no DOM rebuild, no Canvas re-encode, no SetWindowPos.
    // This eliminates the 2-second flicker that occurred because the
    // previous implementation rebuilt the entire icon tree on every tick.
    const fp = _appsFingerprint(desktopApps);
    if (fp === _lastAppsKey) return;
    _lastAppsKey = fp;

    // First, clear icons for all desktops (handles the case where ALL apps
    // on a desktop are gone and the Rust backend returns an empty HashMap,
    // i.e. the desktop key no longer exists in the response).
    for (const btn of desktopBtns) {
      const num = btn.dataset.desktop;
      const iconsDiv = document.getElementById(`desktop-icons-${num}`);
      if (iconsDiv) {
        iconsDiv.innerHTML = "";
      }
    }

    // Then re-populate icons for desktops that have apps
    for (const [numStr, apps] of Object.entries(desktopApps)) {
      const iconsDiv = document.getElementById(`desktop-icons-${numStr}`);
      if (iconsDiv) {
        for (const app of apps) {
          if (app.icon_base64) {
            const btn = document.createElement("div");
            btn.className = "desktop-app-btn";
            btn.title = app.process_name.toLowerCase().endsWith(".exe")
              ? app.process_name.slice(0, -4)
              : app.process_name;
            btn.draggable = true;
            btn.addEventListener("dragstart", (e) => {
              btn.classList.add("dragging");
              taskbar.classList.add("dragging-active");
              e.dataTransfer.setData("text", app.hwnd.toString());
              draggingAppPath = app.process_path || "";
              e.dataTransfer.effectAllowed = "move";
            });
            btn.addEventListener("dragend", () => {
              btn.classList.remove("dragging");
              taskbar.classList.remove("dragging-active");
            });
            btn.addEventListener("click", async (e) => {
              e.stopPropagation();
              await invoke("focus_window", { hwnd: app.hwnd });
              setTimeout(updateDesktopIcons, 150);
            });
            btn.addEventListener("auxclick", (e) => {
              if (e.button === 1) {
                e.stopPropagation();
                e.preventDefault();
                invoke("close_window", { hwnd: app.hwnd });
              }
            });

            const img = document.createElement("img");
            img.draggable = false;
            // UWP icons get their own class so CSS can size them larger
            // (UWP logos have transparent padding around the artwork).
            img.className = app.is_uwp ? "uwp-app-icon" : "desktop-app-icon";
            // For UWP icons: strip the transparent padding and rescale the
            // artwork to fill the box (button border − 1px).
            img.src = app.is_uwp
              ? await cropAndResizeImage(app.icon_base64, uwpIconSize)
              : app.icon_base64;
            // Grayscale: other desktops, minimized windows, or topmost windows on the current desktop
            const desktopNum = parseInt(numStr, 10);
            if (desktopNum !== currentDesktop || app.is_minimized || app.is_topmost) {
              img.style.filter = "grayscale(1)";
              img.style.opacity = "0.6";
            }
            btn.appendChild(img);

            iconsDiv.appendChild(btn);
          }
        }
      }
    }
    fitWindowToContent();
  } catch (e) {
    console.error("Failed to update desktop icons:", e);
  }
}

async function loadDesktopState() {
  try {
    const current = await invoke("get_current_desktop");
    updateDesktopUI(current);
  } catch (e) {
    console.error("Failed to load current desktop state:", e);
    updateDesktopUI(1);
  }
}

async function switchDesktop(num) {
  try {
    await invoke("switch_desktop", { number: num });
    currentDesktop = num;
    updateDesktopUI(num);
    loadTilingState();
  } catch (e) {
    console.error("Failed to switch desktop:", e);
  }
}

function updateDesktopUI(num) {
  currentDesktop = num;
  desktopBtns.forEach((btn) => {
    btn.classList.toggle("active", parseInt(btn.dataset.desktop) === num);
  });
  floatDskBtns.forEach((btn) => {
    btn.classList.toggle("active", parseInt(btn.dataset.desktop) === num);
  });
}

// ─── Tiling ────────────────────────────────────────────────────────────────
async function loadTilingState() {
  try {
    const modeJson = await invoke("get_tiling_mode");
    const mode = JSON.parse(modeJson);
    updateTilingUI(mode);
  } catch (e) {
    console.error(e);
  }
}

async function setTilingMode(mode) {
  try {
    await invoke("set_tiling_mode", { mode: JSON.stringify(mode) });
    currentMode = mode;
    updateTilingUI(mode);
    // Apply tiling automatically
    try {
      await invoke("apply_tiling");
    } catch (e2) {
      console.error("Tiling apply failed:", e2);
    }
  } catch (e) {
    console.error("Failed to set tiling mode:", e);
  }
}

function updateTilingUI(mode) {
  currentMode = mode;
  tilingBtns.forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.mode === mode);
  });
  floatTilingBtns.forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.mode === mode);
  });
}

// ─── Float Window Drag ────────────────────────────────────────────────────
function setupFloatWindowDrag() {
  let isDragging = false;
  let startX, startY, startLeft, startTop;

  floatHeader.addEventListener("mousedown", (e) => {
    isDragging = true;
    const rect = floatWindow.getBoundingClientRect();
    startX = e.clientX;
    startY = e.clientY;
    startLeft = rect.left;
    startTop = rect.top;
    floatHeader.style.cursor = "grabbing";
  });

  document.addEventListener("mousemove", (e) => {
    if (!isDragging) return;
    const dx = e.clientX - startX;
    const dy = e.clientY - startY;
    floatWindow.style.left = startLeft + dx + "px";
    floatWindow.style.top = startTop + dy + "px";
  });

  document.addEventListener("mouseup", () => {
    if (isDragging) {
      isDragging = false;
      floatHeader.style.cursor = "grab";
      const rect = floatWindow.getBoundingClientRect();
      invoke("set_float_pos", { x: rect.left, y: rect.top });
    }
  });
}

// ─── Window Size ──────────────────────────────────────────────────────────

/// Measure the actual rendered width of the taskbar and resize the window
/// to fit exactly, eliminating any gaps on the sides.
///
/// Debounced + hysteretic: rapid calls are coalesced into a single
/// SetWindowPos, and small reflow churn (sub-pixel/icon-loading) is ignored
/// unless the difference exceeds `HYST_PX`. This prevents both the visible
/// flicker of repeated resizes and the transient WebView2 "WindowNotFound"
/// COM errors that occur when hwnd() is queried while a prior SetWindowPos
/// is still being processed.
const HYST_PX = 8;
let _fitTimer = null;
let _pendingForce = false;
let _lastFitWidth = -1;
let _lastFitHeight = -1;
function fitWindowToContent(force = false) {
  if (force) _pendingForce = true;
  if (_fitTimer !== null) clearTimeout(_fitTimer);
  _fitTimer = setTimeout(async () => {
    _fitTimer = null;
    const isForced = _pendingForce;
    _pendingForce = false;
    const contentWidth = Math.ceil(
      Math.max(taskbar.scrollWidth, taskbar.getBoundingClientRect().width)
    );
    const height = config?.bar_height ?? 40;
    const outOfSync = Math.abs(contentWidth - window.innerWidth) >= HYST_PX;
    if (!isForced && !outOfSync && _lastFitWidth >= 0 &&
      Math.abs(contentWidth - _lastFitWidth) < HYST_PX &&
      height === _lastFitHeight) {
      return; // no visible change; skip SetWindowPos
    }
    _lastFitWidth = contentWidth;
    _lastFitHeight = height;
    try {
      await invoke("set_window_size", { width: contentWidth, height: height });
    } catch (e) {
      // Suppress "Com_objects … WindowNotFound" noise; the next debounced
      // call will re-measure and resize if the value actually changed.
      console.debug("set_window_size:", e);
    }
  }, 150);
}

// ─── Taskbar Drag → Save Position ─────────────────────────────────────────
let moveDebounceTimer = null;
async function setupTaskbarMoveListener() {
  try {
    const window = getCurrentWindow();
    await window.onMoved((event) => {
      const pos = event.payload;
      if (moveDebounceTimer) clearTimeout(moveDebounceTimer);
      moveDebounceTimer = setTimeout(() => {
        invoke("set_float_pos", { x: pos.x, y: pos.y }).catch(() => { });
      }, 300);
    });
  } catch (e) {
    console.error("Failed to setup move listener:", e);
  }
}

// ─── Start ────────────────────────────────────────────────────────────────

// Inject CSS for system messages (screen bottom-right toast)
(function injectSystemMessageStyles() {
  const style = document.createElement("style");
  style.textContent = `
    .sys-msg {
      position: fixed;
      bottom: 16px;
      right: 16px;
      z-index: 99999;
      padding: 8px 14px;
      border-radius: 6px;
      background: rgba(30, 30, 30, 0.92);
      color: #f87171;
      font-family: 'Segoe UI', sans-serif;
      font-size: 12px;
      font-weight: 500;
      box-shadow: 0 4px 16px rgba(0,0,0,0.5);
      border: 1px solid rgba(248,113,113,0.4);
      backdrop-filter: blur(8px);
      pointer-events: none;
      opacity: 0;
      transform: translateY(6px);
      transition: opacity 0.2s ease, transform 0.2s ease;
    }
    .sys-msg.visible {
      opacity: 1;
      transform: translateY(0);
    }
  `;
  document.head.appendChild(style);
})();

/// 画面右下にシステムメッセージ（トースト）を表示する。
/// 3秒後にフェードアウトして自動消去。
function showSystemMessage(msg) {
  // 既存のメッセージがあれば即消去
  document.querySelectorAll(".sys-msg").forEach(el => el.remove());

  const el = document.createElement("div");
  el.className = "sys-msg";
  el.textContent = msg;
  document.body.appendChild(el);

  // フェードイン
  requestAnimationFrame(() => {
    requestAnimationFrame(() => el.classList.add("visible"));
  });

  // 3秒後にフェードアウト → 削除
  const timer = setTimeout(() => {
    el.classList.remove("visible");
    el.addEventListener("transitionend", () => el.remove(), { once: true });
  }, 3000);

  // クリックで即消去
  el.style.pointerEvents = "auto";
  el.addEventListener("click", () => {
    clearTimeout(timer);
    el.classList.remove("visible");
    el.addEventListener("transitionend", () => el.remove(), { once: true });
  });
}

document.addEventListener("DOMContentLoaded", () => {
  init();
  setupTaskbarMoveListener();
});

// Close menu window when Escape is pressed on the main window
window.addEventListener("keydown", async (e) => {
  if (e.key === "Escape") {
    try {
      await invoke("hide_menu_window");
      await invoke("hide_layout_picker");
    } catch (err) {
      console.error("Failed to hide popup windows via ESC:", err);
    }
  }
  // F12: print window diagnostic list to Rust stdout
  // (visible in the terminal running this app)
  if (e.key === "F12") {
    e.preventDefault();
    try {
      await invoke("debug_print_windows");
    } catch (err) {
      console.error("debug_print_windows failed:", err);
    }
  }
  // Ctrl+D: dump detected windows to console (requires DevTools open)
  if (e.ctrlKey && e.key === "d") {
    e.preventDefault();
    await debugDumpWindows();
  }
});

/// Debug helper: print ALL detected windows (including cloaked) to the browser console.
/// Press Ctrl+D (with DevTools open) to see the list.
async function debugDumpWindows() {
  try {
    const allWindows = await invoke("debug_window_list");
    console.log("═══════════════════════════════════════════");
    console.log("ALL windows detected by EnumWindows:", allWindows.length);
    console.table(
      allWindows.map((w, i) => ({
        "#": i,
        hwnd: w.hwnd,
        title: w.title?.substring(0, 60),
        process: w.process_name,
        cloaked: w.is_cloaked,
        minimized: w.is_minimized,
      }))
    );
    const tiledWindows = allWindows.filter((w) => !w.is_cloaked);
    console.log("Windows used for tiling (non-cloaked):", tiledWindows.length);
    console.table(
      tiledWindows.map((w, i) => ({
        "#": i,
        title: w.title?.substring(0, 60),
        process: w.process_name,
      }))
    );
    console.log("═══════════════════════════════════════════");
  } catch (e) {
    console.error("debugDumpWindows failed:", e);
  }
}
