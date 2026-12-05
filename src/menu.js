import { invoke } from "@tauri-apps/api/core";

const MENU_WIDTH = 240;

// ─── DOM refs ──────────────────────────────────────────────────────────────
const menuMainView = document.getElementById("menu-main-view");
const registerPanel = document.getElementById("register-group-panel");

const menuRegisterApps = document.getElementById("menu-register-apps");
const menuRegisterGroup = document.getElementById("menu-register-window-group");
const windowGroupsList = document.getElementById("window-groups-list");
const menuEditConfig = document.getElementById("menu-edit-config");
const menuHelp = document.getElementById("menu-help");
const closeBtn = document.getElementById("close-btn");
const menuReload = document.getElementById("menu-reload");
const menuQuit = document.getElementById("menu-quit");

const sliderSplitX = document.getElementById("slider-split-x");
const sliderSplitY = document.getElementById("slider-split-y");
const valSplitX = document.getElementById("val-split-x");
const valSplitY = document.getElementById("val-split-y");

const registerCloseBtn = document.getElementById("register-close-btn");
const capturePreview = document.getElementById("capture-preview");
const inputGroupName = document.getElementById("input-group-name");
const inputGroupShortcut = document.getElementById("input-group-shortcut");
const registerError = document.getElementById("register-error");
const btnCancelRegister = document.getElementById("btn-cancel-register");
const btnConfirmRegister = document.getElementById("btn-confirm-register");

// ─── State ─────────────────────────────────────────────────────────────────
let windowGroups = [];
let isRegisterMode = false;
let isConfirmingDelete = false;

async function closeMenu() {
  try {
    await invoke("hide_menu_window");
  } catch (e) {
    console.error("Hide failed:", e);
  }
}

function fitMenuHeight() {
  requestAnimationFrame(() => {
    const activeEl = isRegisterMode ? registerPanel : menuMainView;
    // Account for .dropdown padding (4px top + 4px bottom) + border (2px)
    const desiredHeight = Math.ceil(activeEl.offsetHeight + 12);
    invoke("resize_menu_window", {
      width: MENU_WIDTH,
      height: desiredHeight,
    }).catch((e) => console.error("resize_menu_window failed:", e));
  });
}

// ─── Window-Group List Rendering & Launch ──────────────────────────────────

function renderWindowGroups() {
  windowGroupsList.innerHTML = "";

  for (const group of windowGroups) {
    const item = document.createElement("div");
    item.className = "dropdown-item window-group-item";

    const winCount = Array.isArray(group.windows) ? group.windows.length : 0;
    const appNames = (group.windows || [])
      .map((w) => (w.path || "").split(/[/\\]/).pop() || w.path)
      .filter(Boolean);
    const baseTip =
      appNames.length > 0
        ? `${group.name} (${winCount}): ${appNames.join(", ")}`
        : `${group.name} (${winCount})`;
    item.title = `${baseTip}\n右クリックで削除`;

    const nameSpan = document.createElement("span");
    nameSpan.className = "group-name";
    nameSpan.textContent = group.name;
    item.appendChild(nameSpan);

    if (group.shortcut) {
      const kbd = document.createElement("kbd");
      kbd.className = "group-shortcut";
      kbd.textContent = group.shortcut.toUpperCase();
      item.appendChild(kbd);
    }

    item.addEventListener("click", () => {
      selectWindowGroup(group.name);
    });

    item.addEventListener("contextmenu", async (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (isConfirmingDelete) return;
      isConfirmingDelete = true;
      try {
        const deleted = await invoke("confirm_delete_window_group", {
          name: group.name,
        });
        if (deleted) {
          await refresh();
        }
      } catch (err) {
        console.error("confirm_delete_window_group failed:", err);
      } finally {
        isConfirmingDelete = false;
      }
    });

    windowGroupsList.appendChild(item);
  }
}

async function selectWindowGroup(name) {
  await closeMenu();
  try {
    await invoke("launch_window_group", { name });
  } catch (e) {
    console.error("launch_window_group failed:", e);
  }
}

// ─── Registration View ─────────────────────────────────────────────────────

function setRegisterError(msg) {
  if (msg) {
    registerError.textContent = msg;
    registerError.classList.remove("hidden");
  } else {
    registerError.textContent = "";
    registerError.classList.add("hidden");
  }
  fitMenuHeight();
}

async function openRegisterPanel() {
  isRegisterMode = true;
  menuMainView.classList.add("hidden");
  registerPanel.classList.remove("hidden");

  inputGroupName.value = "";
  inputGroupShortcut.value = "";
  setRegisterError("");
  capturePreview.textContent = "対象ウィンドウを検出中...";
  btnConfirmRegister.disabled = false;

  fitMenuHeight();
  inputGroupName.focus();

  try {
    const items = await invoke("preview_window_group_capture");
    capturePreview.innerHTML = "";
    if (!items || items.length === 0) {
      capturePreview.textContent =
        "対象ウィンドウがありません（高さ300px超・非最小化のみ対象）";
    } else {
      const header = document.createElement("div");
      header.textContent = `対象ウィンドウ: ${items.length}件`;
      capturePreview.appendChild(header);
      for (const w of items) {
        const line = document.createElement("div");
        line.className = "capture-preview-item";
        line.textContent = `• ${w.process_name} (${w.width}×${w.height})`;
        line.title = `${w.path} [${w.x}, ${w.y}, ${w.width}x${w.height}]`;
        capturePreview.appendChild(line);
      }
    }
  } catch (e) {
    console.error("preview_window_group_capture failed:", e);
    capturePreview.textContent = "ウィンドウ情報の取得に失敗しました";
  }

  fitMenuHeight();
}

function closeRegisterPanel() {
  isRegisterMode = false;
  registerPanel.classList.add("hidden");
  menuMainView.classList.remove("hidden");
  setRegisterError("");
  fitMenuHeight();
  window.focus();
}

async function submitRegisterGroup() {
  const name = inputGroupName.value.trim();
  const shortcut = inputGroupShortcut.value.trim().toUpperCase();

  if (!name) {
    setRegisterError("グループ名を入力してください");
    inputGroupName.focus();
    return;
  }
  if (shortcut && !/^[0-9A-Z]$/.test(shortcut)) {
    setRegisterError("ショートカットは 0-9 または A-Z の1文字で指定してください");
    inputGroupShortcut.focus();
    return;
  }

  btnConfirmRegister.disabled = true;
  setRegisterError("");

  try {
    await invoke("register_window_group", { name, shortcut });
    await refresh();
  } catch (e) {
    const msg = typeof e === "string" ? e : e?.message || String(e);
    setRegisterError(msg);
  } finally {
    btnConfirmRegister.disabled = false;
  }
}

inputGroupShortcut.addEventListener("input", () => {
  const cleaned = inputGroupShortcut.value
    .toUpperCase()
    .replace(/[^0-9A-Z]/g, "")
    .slice(0, 1);
  inputGroupShortcut.value = cleaned;
});

inputGroupName.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    submitRegisterGroup();
  }
});

inputGroupShortcut.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    submitRegisterGroup();
  }
});

menuRegisterApps.addEventListener("click", async () => {
  await closeMenu();
  try {
    await invoke("register_current_desktop_apps");
  } catch (e) {
    console.error("register_current_desktop_apps failed:", e);
  }
});

menuRegisterGroup.addEventListener("click", () => {
  openRegisterPanel();
});

registerCloseBtn.addEventListener("click", () => {
  closeRegisterPanel();
});

btnCancelRegister.addEventListener("click", () => {
  closeRegisterPanel();
});

btnConfirmRegister.addEventListener("click", () => {
  submitRegisterGroup();
});

// ─── Standard Menu Item Handlers ───────────────────────────────────────────

menuEditConfig.addEventListener("click", async () => {
  await closeMenu();
  try {
    await invoke("open_config_file");
  } catch (e) {
    console.error("open_config_file failed:", e);
  }
});

menuHelp.addEventListener("click", async () => {
  await closeMenu();
  try {
    await invoke("open_help_url");
  } catch (e) {
    console.error("open_help_url failed:", e);
  }
});

closeBtn.addEventListener("click", async () => {
  await closeMenu();
});

menuReload.addEventListener("click", async () => {
  await closeMenu();
  try {
    await invoke("reload_app");
  } catch (e) {
    console.error("reload_app failed:", e);
  }
});

menuQuit.addEventListener("click", async () => {
  await closeMenu();
  try {
    await invoke("quit_app");
  } catch (e) {
    console.error("quit_app failed:", e);
  }
});

async function updateSplitRatio(axis, value) {
  try {
    const currentConfig = await invoke("get_config");
    if (axis === "x") {
      currentConfig.split_ratio_x = parseInt(value, 10);
    } else {
      currentConfig.split_ratio_y = parseInt(value, 10);
    }
    await invoke("update_config", { newConfig: currentConfig });
  } catch (e) {
    console.error(`update_config failed for ${axis}:`, e);
  }
}

sliderSplitX.addEventListener("input", (e) => {
  const val = e.target.value;
  valSplitX.textContent = val;
  updateSplitRatio("x", val);
});

sliderSplitY.addEventListener("input", (e) => {
  const val = e.target.value;
  valSplitY.textContent = val;
  updateSplitRatio("y", val);
});

// ─── Refresh / Initialization ──────────────────────────────────────────────

async function refresh() {
  isRegisterMode = false;
  registerPanel.classList.add("hidden");
  menuMainView.classList.remove("hidden");
  registerError.classList.add("hidden");

  try {
    const config = await invoke("get_config");
    sliderSplitX.value = config.split_ratio_x;
    valSplitX.textContent = config.split_ratio_x;
    sliderSplitY.value = config.split_ratio_y;
    valSplitY.textContent = config.split_ratio_y;
  } catch (e) {
    console.error("get_config failed:", e);
  }

  try {
    windowGroups = (await invoke("get_window_groups")) || [];
  } catch (e) {
    console.error("get_window_groups failed:", e);
    windowGroups = [];
  }

  renderWindowGroups();
  fitMenuHeight();
  window.focus();
}

window.__refresh = refresh;
refresh();

// ─── Keyboard Shortcuts ────────────────────────────────────────────────────

window.addEventListener("keydown", async (e) => {
  if (isConfirmingDelete) {
    return;
  }

  if (e.key === "Escape") {
    e.preventDefault();
    if (isRegisterMode) {
      closeRegisterPanel();
    } else {
      await closeMenu();
    }
    return;
  }

  if (isRegisterMode) {
    return;
  }

  // Ignore shortcuts if focus is inside an input/textarea or modifiers are held
  const tag = document.activeElement?.tagName;
  if (tag === "INPUT" && document.activeElement.type !== "range") {
    return;
  }
  if (e.ctrlKey || e.altKey || e.metaKey) {
    return;
  }

  if (/^[0-9a-zA-Z]$/.test(e.key)) {
    const keyUpper = e.key.toUpperCase();
    const matched = windowGroups.find(
      (g) => g.shortcut && g.shortcut.toUpperCase() === keyUpper
    );
    if (matched) {
      e.preventDefault();
      await selectWindowGroup(matched.name);
    }
  }
});
