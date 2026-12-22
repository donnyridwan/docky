import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/target/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: "safari16",
    sourcemap: false,
    // Empat jendela: panel (index.html), Pengaturan (settings.html), popover Tambah app
    // (picker.html), dan riwayat clipboard (clipboard.html).
    rollupOptions: {
      input: {
        panel: resolve(__dirname, "index.html"),
        settings: resolve(__dirname, "settings.html"),
        picker: resolve(__dirname, "picker.html"),
        clipboard: resolve(__dirname, "clipboard.html"),
      },
    },
  },
});
