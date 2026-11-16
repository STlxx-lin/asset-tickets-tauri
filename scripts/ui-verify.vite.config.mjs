// UI 回归专用 Vite 配置：只服务前端与离线夹具，不加载 .env、不启动任何后端。
// 入口是 scripts/ui-verify.html；端口由 scripts/ui-verify.mjs 通过 --port 传入。
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const root = fileURLToPath(new URL("../", import.meta.url));

export default defineConfig({
  root,
  envDir: false,
  envPrefix: [],
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": root } },
  cacheDir: fileURLToPath(new URL("../node_modules/.vite-ui-verify", import.meta.url)),
  server: {
    host: "127.0.0.1",
    port: 1421,
    strictPort: true,
    open: false,
    cors: false,
    proxy: {},
    fs: { strict: true, allow: [root] },
    watch: { ignored: ["**/src-tauri/**", "**/devlogs2/**", "**/.mimosa/**"] },
  },
});
