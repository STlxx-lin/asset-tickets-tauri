import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { installClientLogging } from "./lib/clientLog";
import "./styles/app.css";

// 固定深色主题：tailwind 的 dark 变体依赖 <html class="dark">，与 index.html 保持一致
document.documentElement.classList.add("dark");
document.documentElement.lang = "zh-CN";

// 窗口内的错误转发到 Rust 日志（终端里能看到）
installClientLogging();

const rootEl = document.getElementById("root");
if (!rootEl) throw new Error("缺少 #root 挂载节点");

createRoot(rootEl).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
