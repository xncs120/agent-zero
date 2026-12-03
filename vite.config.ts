import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";

// @ts-expect-error process comes from Node
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1430,
    strictPort: true,
    host: host || false,
    watch: { ignored: ["**/src-tauri/**", "**/target/**", "**/crates/**", "**/plugins/**"] },
  },
  // Android System WebView updates on its own, but keep some room for older ones.
  build: { target: "chrome110" },
});
