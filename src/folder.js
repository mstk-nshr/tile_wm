import { invoke } from "@tauri-apps/api/core";

const grid = document.getElementById("grid");
const PAD = 6, GAP = 2, BORDER = 2, MAX_COLS = 4;

function popupSize(n, cell) {
  const cols = Math.min(Math.max(n, 1), MAX_COLS);
  const rows = Math.ceil(Math.max(n, 1) / MAX_COLS);
  const dpr = window.devicePixelRatio || 1;
  return {
    cols,
    width: Math.round((cols * cell + (cols - 1) * GAP + 2 * PAD + BORDER) * dpr),
    height: Math.round((rows * cell + (rows - 1) * GAP + 2 * PAD + BORDER) * dpr),
  };
}

async function refresh() {
  const index = await invoke("get_folder_popup_index");
  const config = await invoke("get_config");
  const folder = index == null ? null : config.apps[index];
  if (!folder || !folder.children || folder.children.length === 0) {
    await invoke("hide_folder_popup");
    return;
  }
  const cell = config.bar_height - 2;
  const { cols, width, height } = popupSize(folder.children.length, cell);
  grid.style.setProperty("--cols", cols);
  grid.style.setProperty("--cell", `${cell}px`);
  grid.innerHTML = "";
  await invoke("resize_folder_popup", { width, height });

  for (let childIndex = 0; childIndex < folder.children.length; childIndex++) {
    const child = folder.children[childIndex];
    const fileName = child.path.split(/[/\\]/).pop() || child.path;
    const title = fileName.replace(/\.exe$/i, "");
    const el = document.createElement("div");
    el.className = "item";
    el.title = title;
    el.addEventListener("mousedown", (e) => { if (e.button === 1) e.preventDefault(); });
    el.addEventListener("click", async () => {
      try {
        await invoke("launch_app", {
          path: child.path,
          args: child.args || [],
          workDir: child.work_dir || null,
        });
      } catch (err) {
        console.error("launch_app failed:", err);
      }
      await invoke("hide_folder_popup");
    });
    el.addEventListener("auxclick", async (e) => {
      if (e.button !== 1) return;
      e.preventDefault();
      e.stopPropagation();
      await invoke("hide_folder_popup").catch(() => { });
      try {
        await invoke("confirm_delete_app_button", {
          index,
          childIndex,
          path: child.path,
          args: child.args || [],
          workDir: child.work_dir || null,
        });
      } catch (err) {
        console.error("confirm_delete_app_button failed:", err);
      }
    });
    grid.appendChild(el);
    try {
      const icon = await invoke("get_app_icon", { path: child.path });
      if (icon) {
        const img = document.createElement("img");
        img.src = icon;
        el.appendChild(img);
      } else {
        el.innerHTML = `<span>${title.charAt(0).toUpperCase() || "A"}</span>`;
      }
    } catch {
      el.innerHTML = `<span>${title.charAt(0).toUpperCase() || "A"}</span>`;
    }
  }
}

window.__refresh = refresh;
refresh();
