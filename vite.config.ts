import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [
    react(),
    tailwindcss(),
  ],
  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // Pre-bundle sẵn các dep dùng trong page lazy-load. Nếu không, lần đầu mở
  // page đó Vite mới phát hiện dep mới -> optimize lại -> full reload webview.
  optimizeDeps: {
    include: [
      "react",
      "react-dom/client",
      "react-router-dom",
      "@tanstack/react-query",
      "zustand",
      "zustand/middleware",
      "axios",
      "clsx",
      "tailwind-merge",
      "lucide-react",
      "@tauri-apps/api/core",
      "@tauri-apps/api/event",
      "@tauri-apps/api/window",
      "@tauri-apps/plugin-autostart",
    ],
  },
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    // Transform sẵn module khởi động ngay khi Vite start, trước khi webview request.
    warmup: {
      clientFiles: ["./src/main.tsx", "./src/App.tsx"],
    },
    host: host || false,
    hmr: host
      ? {
        protocol: "ws",
        host,
        port: 1421,
      }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
