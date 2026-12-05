import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const tabBar = document.getElementById("tab-bar");

const DRAG_THRESHOLD_PX = 6;
let dragState = null;
let suppressClickHwnd = null;

function clearTabDragVisuals() {
  document.body.classList.remove("tab-dragging");
  for (const el of tabBar.querySelectorAll(".stack-tab.dragging")) {
    el.classList.remove("dragging");
  }
}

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
    const bgRgba =
      config.stack_tab_bg_rgba ||
      (config.button_bg_rgb ? [...config.button_bg_rgb, 255] : null);
    if (bgRgba) {
      const [r, g, b, a = 255] = bgRgba;
      tabBar.style.setProperty("--tab-bg", `rgba(${r}, ${g}, ${b}, ${a / 255})`);
    }
    const activeFg = config.stack_tab_active_fg_rgb || config.button_highlight_fg_rgb;
    const activeBg = config.stack_tab_active_bg_rgb || config.button_highlight_bg_rgb;
    const activeAccent = config.stack_tab_active_accent_rgb || [128, 212, 178];
    tabBar.style.setProperty("--tab-accent", `rgb(${activeAccent.join(", ")})`);
    const accentPos =
      typeof config.stack_tab_active_accent_position === "string" &&
        config.stack_tab_active_accent_position.trim().toLowerCase() === "top"
        ? "top"
        : "bottom";
    tabBar.dataset.accentPosition = accentPos;
    if (activeFg && activeBg) {
      const sameColor =
        activeFg[0] === activeBg[0] &&
        activeFg[1] === activeBg[1] &&
        activeFg[2] === activeBg[2];

      if (sameColor) {
        tabBar.style.setProperty("--tab-active-bg", "rgba(255, 255, 255, 0.18)");
        tabBar.style.setProperty("--tab-hover-bg", "rgba(255, 255, 255, 0.10)");
        tabBar.style.setProperty("--tab-active-fg", `rgb(${activeFg.join(", ")})`);
      } else {
        tabBar.style.setProperty("--tab-active-bg", `rgb(${activeBg.join(", ")})`);
        tabBar.style.setProperty("--tab-hover-bg", `rgba(${activeBg.join(", ")}, 0.65)`);
        tabBar.style.setProperty("--tab-active-fg", `rgb(${activeFg.join(", ")})`);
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

  if (dragState && dragState.started) {
    clearTabDragVisuals();
    dragState = null;
    invoke("cancel_stack_tab_drag").catch(() => { });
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

    btn.addEventListener("click", async (e) => {
      if (suppressClickHwnd === win.hwnd) {
        suppressClickHwnd = null;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      try {
        await invoke("select_stack_window", { hwnd: win.hwnd });
      } catch (e) {
        console.error("select_stack_window failed:", e);
      }
    });

    btn.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      dragState = {
        hwnd: win.hwnd,
        btn,
        pointerId: e.pointerId,
        startX: e.clientX,
        startY: e.clientY,
        started: false,
        cancelled: false,
      };
      try {
        btn.setPointerCapture(e.pointerId);
      } catch (_) {
        // Ignore if pointer capture is unavailable
      }
    });

    btn.addEventListener("pointermove", (e) => {
      if (!dragState || dragState.pointerId !== e.pointerId || dragState.hwnd !== win.hwnd) {
        return;
      }
      if (!dragState.started) {
        const dx = e.clientX - dragState.startX;
        const dy = e.clientY - dragState.startY;
        if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
        dragState.started = true;
        suppressClickHwnd = win.hwnd;
        btn.classList.add("dragging");
        document.body.classList.add("tab-dragging");
        const rect = btn.getBoundingClientRect();
        const scale = window.devicePixelRatio || 1;
        const tabWidth = Math.max(1, Math.round(rect.width * scale));
        const tabHeight = Math.max(1, Math.round(rect.height * scale));
        const grabOffsetX = Math.round(
          Math.min(Math.max(dragState.startX - rect.left, 0), rect.width) * scale
        );
        const grabOffsetY = Math.round(
          Math.min(Math.max(dragState.startY - rect.top, 0), rect.height) * scale
        );
        invoke("start_stack_tab_drag", {
          hwnd: win.hwnd,
          tabWidth,
          tabHeight,
          grabOffsetX,
          grabOffsetY,
          scale,
        }).catch((err) => {
          console.error("start_stack_tab_drag failed:", err);
        });
      }
    });

    const endPointerDrag = (e, isCancel) => {
      if (!dragState || dragState.pointerId !== e.pointerId || dragState.hwnd !== win.hwnd) {
        return;
      }
      const { started, cancelled } = dragState;
      dragState = null;
      try {
        if (btn.hasPointerCapture(e.pointerId)) {
          btn.releasePointerCapture(e.pointerId);
        }
      } catch (_) {
        // Ignore
      }
      clearTabDragVisuals();

      if (started) {
        suppressClickHwnd = win.hwnd;
        setTimeout(() => {
          if (suppressClickHwnd === win.hwnd) {
            suppressClickHwnd = null;
          }
        }, 120);
        if (!cancelled) {
          const cmd = isCancel ? "cancel_stack_tab_drag" : "finish_stack_tab_drag";
          const args = isCancel ? undefined : { hwnd: win.hwnd };
          invoke(cmd, args).catch(() => { });
        }
      }
    };

    btn.addEventListener("pointerup", (e) => endPointerDrag(e, false));
    btn.addEventListener("pointercancel", (e) => endPointerDrag(e, true));
    btn.addEventListener("lostpointercapture", (e) => {
      if (!dragState || dragState.pointerId !== e.pointerId || dragState.hwnd !== win.hwnd) {
        return;
      }
      const { started, cancelled } = dragState;
      dragState = null;
      clearTabDragVisuals();
      if (started && !cancelled) {
        invoke("cancel_stack_tab_drag").catch(() => { });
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

  await listen("stack-tab-drag-end", () => {
    clearTabDragVisuals();
    if (dragState && dragState.started) {
      dragState.cancelled = true;
      suppressClickHwnd = dragState.hwnd;
    }
  });
}

init();
