import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { resolve } from "node:path";

// In a plain browser (no Tauri) the UI talks to `findly serve` through this proxy.
// The proxy injects the dev token so it never ships in the bundle.
const devToken = process.env.FINDLY_DEV_TOKEN ?? "";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": resolve(__dirname, "src") } },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:7357",
        changeOrigin: false,
        headers: { "X-Findly-Token": devToken },
      },
    },
  },
  build: {
    target: "es2022",
    rollupOptions: {
      input: { main: resolve(__dirname, "index.html"), quick: resolve(__dirname, "quick.html") },
    },
  },
});
