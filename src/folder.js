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

  for (const child of folder.children) {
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
      const cfg = await invoke("get_config");
      const f = cfg.apps[index];
      if (!f || !f.children) return;
      const i = f.children.findIndex((c) => c.path === child.path && JSON.stringify(c.args || []) === JSON.stringify(child.args || []));
      if (i < 0) return;
      f.children.splice(i, 1);
      if (f.children.length === 0) {
        cfg.apps.splice(index, 1);
      } else if (f.children.length === 1) {
        cfg.apps[index] = f.children[0]; // a single app no longer needs a folder
      }
      await invoke("update_config", { newConfig: cfg });
      await invoke("notify_apps_changed");
      await refresh();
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
