import { invoke } from "@tauri-apps/api/core";
import { TILE_LAYOUTS, getLayoutMeta } from "./layouts.js";

const grid = document.getElementById("layout-grid");
const caption = document.getElementById("layout-caption");

let currentSlot = 0;
let currentLayout = "";

function setCaption(text) {
  caption.textContent = text || "";
}

async function refresh() {
  try {
    const state = await invoke("get_layout_picker_state");
    currentSlot = state.slot;
    currentLayout = state.current_layout;
  } catch (e) {
    console.error("get_layout_picker_state failed:", e);
    return;
  }

  grid.innerHTML = "";
  const activeMeta = getLayoutMeta(currentLayout);
  setCaption(activeMeta.label);

  for (const layout of TILE_LAYOUTS) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "layout-item";
    if (layout.id === currentLayout) {
      btn.classList.add("active");
    }
    btn.title = layout.label;

    const img = document.createElement("img");
    img.src = layout.icon;
    img.alt = layout.label;
    img.draggable = false;
    btn.appendChild(img);

    btn.addEventListener("mouseenter", () => setCaption(layout.label));
    btn.addEventListener("mouseleave", () => setCaption(activeMeta.label));
    btn.addEventListener("click", async () => {
      try {
        const action = await invoke("ask_layout_action");
        if (action === "change") {
          await invoke("select_tile_layout", {
            slot: currentSlot,
            layout: layout.id,
          });
        } else if (action === "add") {
          await invoke("add_tile_layout", { layout: layout.id });
        }
      } catch (e) {
        console.error("select_tile_layout failed:", e);
      }
    });

    grid.appendChild(btn);
  }
}

document.addEventListener("contextmenu", (e) => e.preventDefault());

window.addEventListener("keydown", async (e) => {
  if (e.key === "Escape") {
    try {
      await invoke("hide_layout_picker");
    } catch (err) {
      console.error("hide_layout_picker failed:", err);
    }
  }
});

window.__refresh = refresh;
refresh();
