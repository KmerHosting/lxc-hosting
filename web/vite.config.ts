import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath, URL } from "node:url";

// The Rust server (`lxc-hosting serve`) serves web/dist and the API on port 3050; the terminal
// gateway listens on 3051 behind /terminal-ws. `bun run dev` proxies both.
const api = process.env.API_URL || "http://127.0.0.1:3050";
const terminal = process.env.TERMINAL_URL || "ws://127.0.0.1:3051";

export default defineConfig({
  // NEXT_PUBLIC_DASH_URL (DEPLOY-TEST.md) is read at build time, with the names of the other apps.
  envPrefix: ["VITE_", "NEXT_PUBLIC_"],
  plugins: [tailwindcss(), solid()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  css: { preprocessorOptions: { scss: { loadPaths: ["node_modules", "src"], quietDeps: true, silenceDeprecations: ["import", "global-builtin", "color-functions"] } } },
  server: {
    port: 5173,
    proxy: {
      "/api": api,
      "/sitemap.xml": api,
      "/terminal-ws": { target: terminal, ws: true },
    },
  },
  build: { outDir: "dist", target: "es2022", sourcemap: false, chunkSizeWarningLimit: 1500 },
});
