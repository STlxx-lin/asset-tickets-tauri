import { fileURLToPath, URL } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Tauri 期望固定端口，失败即报错而不是静默换端口（否则 webview 连不上 dev server）
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./", import.meta.url)),
    },
  },
  // Tauri 相关环境变量只以 TAURI_ 前缀暴露给前端
  envPrefix: ["VITE_", "TAURI_ENV_"],
  clearScreen: false,
  server: {
    // 14200：避开 Windows winnat/Hyper-V 动态保留区间（本机 1420-1519 被划走，
    // 绑定 1420 报 EACCES）。与 src-tauri/tauri.conf.json 的 build.devUrl 保持一致。
    port: Number(process.env.VITE_PORT) || 14200,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    // .it-db 是本地真库集成测试的 MariaDB 缓存/数据目录（数百 MB），
    // 不忽略会让 chokidar 逐个 watch、并在 Windows 上撞 EBUSY 直接把 dev server 打挂。
    watch: { ignored: ["**/src-tauri/**", "**/.it-db/**"] },
  },
  build: {
    target: "chrome110",
    minify: "esbuild",
    sourcemap: false,
    rollupOptions: {
      output: {
        // 依赖包按来源分堆：react 运行时、react-aria/BoardUI 组件体系、motion 动画
        // 各自独立成 chunk，应用代码改动时这几个 vendor chunk 内容不变，
        // 也让浏览器并行拉取、单 chunk 体积回落到 500 kB 以下。
        manualChunks(id) {
          if (!id.includes("node_modules")) return undefined;
          // 统一成 posix 分隔符再取包名，不写死任何绝对路径
          const normalized = id.split("\\").join("/");
          const afterDeps = normalized.slice(normalized.lastIndexOf("node_modules/") + "node_modules/".length);
          const pkg = afterDeps.startsWith("@")
            ? afterDeps.split("/").slice(0, 2).join("/")
            : afterDeps.split("/")[0];

          if (pkg === "react" || pkg === "react-dom" || pkg === "scheduler") return "react-vendor";
          if (
            pkg === "react-aria" ||
            pkg === "react-stately" ||
            pkg === "react-aria-components" ||
            pkg.startsWith("@react-aria/") ||
            pkg.startsWith("@react-stately/") ||
            pkg.startsWith("@react-types/") ||
            pkg.startsWith("@internationalized/") ||
            pkg === "use-sync-external-store" ||
            pkg === "client-only"
          ) {
            return "boardui-vendor";
          }
          if (
            pkg === "motion" ||
            pkg === "framer-motion" ||
            pkg.startsWith("motion-dom") ||
            pkg.startsWith("motion-utils")
          ) {
            return "motion-vendor";
          }
          return undefined;
        },
      },
    },
  },
});
