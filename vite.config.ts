import { defineConfig } from "vite";

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    rollupOptions: {
      input: {
        main: "index.html",
        menu: "menu.html",
        folder: "folder.html",
        stack_bar: "stack_bar.html",
        layout_picker: "layout_picker.html",
      },
    },
  },
});
