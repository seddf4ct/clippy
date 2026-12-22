import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";

// Two entry points: the library/editor window and the overlay pill window.
export default defineConfig(({ command }) => ({
  plugins: [react()],
  clearScreen: false,
  // Sample clips for previewing the UI in a plain browser; never bundled.
  publicDir: command === "serve" ? "dev-mock" : false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/target/**"] } },
  build: {
    target: "es2022",
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        overlay: resolve(__dirname, "overlay.html"),
      },
    },
  },
}));
