import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const tabBar = document.getElementById("tab-bar");

async function applyTheme() {
  try {
    const config = await invoke("get_config");
    if (!config) return;

    if (config.window_bg_rgba) {
      const [r, g, b, a] = config.window_bg_rgba;
      tabBar.style.setProperty("--bar-bg", `rgba(${r}, ${g}, ${b}, ${a / 255})`);
    }
    if (config.button_fg_rgb) {
      tabBar.style.setProperty("--button-fg-rgb", config.button_fg_rgb.join(", "));
    }
    if (config.button_bg_rgb) {
      tabBar.style.setProperty("--button-bg-rgb", config.button_bg_rgb.join(", "));
    }
    if (config.button_highlight_fg_rgb && config.button_highlight_bg_rgb) {
      const fg = config.button_highlight_fg_rgb;
      const bg = config.button_highlight_bg_rgb;
      const sameColor = fg[0] === bg[0] && fg[1] === bg[1] && fg[2] === bg[2];

      if (sameColor) {
        tabBar.style.setProperty("--tab-active-bg", "rgba(255, 255, 255, 0.18)");
        tabBar.style.setProperty("--tab-hover-bg", "rgba(255, 255, 255, 0.10)");
        tabBar.style.setProperty("--tab-active-fg", `rgb(${fg.join(", ")})`);
        tabBar.style.setProperty("--tab-accent", `rgb(${fg.join(", ")})`);
      } else {
        tabBar.style.setProperty("--tab-active-bg", `rgb(${bg.join(", ")})`);
        tabBar.style.setProperty("--tab-hover-bg", `rgba(${bg.join(", ")}, 0.65)`);
        tabBar.style.setProperty("--tab-active-fg", `rgb(${fg.join(", ")})`);
        tabBar.style.setProperty("--tab-accent", `rgb(${fg.join(", ")})`);
      }
    }
  } catch (e) {
    console.error("stack_bar: failed to load config:", e);
  }
}

function renderTabs(stackState) {
  tabBar.innerHTML = "";
  if (!stackState || !Array.isArray(stackState.windows) || stackState.windows.length === 0) {
    return;
  }

  for (const win of stackState.windows) {
    const btn = document.createElement("button");
    btn.className = "stack-tab";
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
