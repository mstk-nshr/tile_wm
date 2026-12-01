import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const tabBar = document.getElementById("tab-bar");

async function applyTheme() {
  try {
    const config = await invoke("get_config");
    if (!config) return;

    const barBg = config.stack_bar_bg_rgba || config.window_bg_rgba;
    if (barBg) {
      const [r, g, b, a] = barBg;
      tabBar.style.setProperty("--bar-bg", `rgba(${r}, ${g}, ${b}, ${a / 255})`);
    }
    const fgRgb = config.stack_tab_fg_rgb || config.button_fg_rgb;
    if (fgRgb) {
      tabBar.style.setProperty("--button-fg-rgb", fgRgb.join(", "));
    }
    const bgRgb = config.stack_tab_bg_rgb || config.button_bg_rgb;
    if (bgRgb) {
      tabBar.style.setProperty("--button-bg-rgb", bgRgb.join(", "));
    }
    const activeFg = config.stack_tab_active_fg_rgb || config.button_highlight_fg_rgb;
    const activeBg = config.stack_tab_active_bg_rgb || config.button_highlight_bg_rgb;
    if (activeFg && activeBg) {
      const sameColor =
        activeFg[0] === activeBg[0] &&
        activeFg[1] === activeBg[1] &&
        activeFg[2] === activeBg[2];

      if (sameColor) {
        tabBar.style.setProperty("--tab-active-bg", "rgba(255, 255, 255, 0.18)");
        tabBar.style.setProperty("--tab-hover-bg", "rgba(255, 255, 255, 0.10)");
        tabBar.style.setProperty("--tab-active-fg", `rgb(${activeFg.join(", ")})`);
        tabBar.style.setProperty("--tab-accent", `rgb(${activeFg.join(", ")})`);
      } else {
        tabBar.style.setProperty("--tab-active-bg", `rgb(${activeBg.join(", ")})`);
        tabBar.style.setProperty("--tab-hover-bg", `rgba(${activeBg.join(", ")}, 0.65)`);
        tabBar.style.setProperty("--tab-active-fg", `rgb(${activeFg.join(", ")})`);
        tabBar.style.setProperty("--tab-accent", `rgb(${activeFg.join(", ")})`);
      }
    }
    if (config.stack_tab_max_width) {
      tabBar.style.setProperty("--tab-max-width", `${config.stack_tab_max_width}px`);
    }
    if (config.stack_tab_font_size) {
      tabBar.style.setProperty("--tab-font-size", `${config.stack_tab_font_size}px`);
    }
  } catch (e) {
    console.error("stack_bar: failed to load config:", e);
  }
}

function renderTabs(stackState) {
  if (!stackState || !Array.isArray(stackState.windows) || stackState.windows.length === 0) {
    tabBar.innerHTML = "";
    return;
  }

  // If the set & order of tab HWNDs is unchanged, update text/tooltip/active state in-place
  // to preserve hover state, scroll position, and in-progress clicks.
  const existingBtns = tabBar.children;
  const sameOrder =
    existingBtns.length === stackState.windows.length &&
    stackState.windows.every(
      (win, idx) => Number(existingBtns[idx].dataset.hwnd) === win.hwnd
    );

  if (sameOrder) {
    stackState.windows.forEach((win, idx) => {
      const btn = existingBtns[idx];
      btn.classList.toggle("active", win.hwnd === stackState.active_hwnd);
      const procLabel = win.process_name
        ? win.process_name.replace(/\.exe$/i, "")
        : "";
      btn.title = procLabel ? `${win.title} (${procLabel})` : win.title;
      const titleSpan = btn.querySelector(".stack-tab-title");
      if (titleSpan) {
        titleSpan.textContent = win.title || procLabel || "Window";
      }
    });
    return;
  }

  const prevScrollLeft = tabBar.scrollLeft;
  tabBar.innerHTML = "";

  for (const win of stackState.windows) {
    const btn = document.createElement("button");
    btn.className = "stack-tab";
    btn.dataset.hwnd = String(win.hwnd);
    if (win.hwnd === stackState.active_hwnd) {
      btn.classList.add("active");
    }

    const procLabel = win.process_name
      ? win.process_name.replace(/\.exe$/i, "")
      : "";
    btn.title = procLabel ? `${win.title} (${procLabel})` : win.title;

    if (win.icon_base64) {
      const img = document.createElement("img");
      img.className = "stack-tab-icon";
      img.src = win.icon_base64;
      img.draggable = false;
      btn.appendChild(img);
    }

    const titleSpan = document.createElement("span");
    titleSpan.className = "stack-tab-title";
    titleSpan.textContent = win.title || procLabel || "Window";
    btn.appendChild(titleSpan);

    btn.addEventListener("click", async () => {
      try {
        await invoke("select_stack_window", { hwnd: win.hwnd });
      } catch (e) {
        console.error("select_stack_window failed:", e);
      }
    });

    // Middle-click closes the stacked window
    btn.addEventListener("auxclick", async (e) => {
      if (e.button !== 1) return;
      e.preventDefault();
      e.stopPropagation();
      try {
        await invoke("close_stack_window", { hwnd: win.hwnd });
      } catch (err) {
        console.error("close_stack_window failed:", err);
      }
    });
    btn.addEventListener("mousedown", (e) => {
      if (e.button === 1) e.preventDefault();
    });

    tabBar.appendChild(btn);
  }
  tabBar.scrollLeft = prevScrollLeft;
}

// Allow horizontal scrolling with mouse wheel when there are many tabs
tabBar.addEventListener(
  "wheel",
  (e) => {
    if (e.deltaY !== 0) {
      tabBar.scrollLeft += e.deltaY;
      e.preventDefault();
    }
  },
  { passive: false }
);

async function init() {
  await applyTheme();

  try {
    const state = await invoke("get_stack_state");
    renderTabs(state);
  } catch (e) {
    console.error("get_stack_state failed:", e);
  }

  await listen("stack-updated", (event) => {
    renderTabs(event.payload);
  });

  await listen("config-updated", () => {
    applyTheme();
  });
}

init();
