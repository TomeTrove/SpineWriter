import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

import process from "node:process";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig({
  plugins: [svelte()],

  build: {
    // Keep the initial bundle small: CodeMirror and its language packs are
    // loaded via dynamic import() when a file is first opened.
    sourcemap: false,
  },

  // Tauri-specific dev settings
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
