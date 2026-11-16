// 前端日志转发：把关键错误输出到 Rust 侧 stdout / 日志文件，便于排查窗口内的问题。
import { invoke } from "@tauri-apps/api/core";

const STORE_KEY = "__WMS_CLIENT_LOGS__";
const MAX_ENTRIES = 200;

type Entry = { ts: string; level: string; msg: string };

function push(level: string, args: unknown[]) {
  const text = args
    .map((a) => (a instanceof Error ? `${a.message}\n${a.stack}` : typeof a === "object" ? JSON.stringify(a) : String(a)))
    .join(" ");
  const entry: Entry = { ts: new Date().toISOString(), level, msg: text };
  const w = window as unknown as Record<string, Entry[]>;
  const list = w[STORE_KEY] ?? [];
  list.push(entry);
  w[STORE_KEY] = list.slice(-MAX_ENTRIES);
  // 同步写入 Rust 日志（失败时静默，避免日志本身引发异常）
  invoke("client_log", { level, message: text }).catch(() => {});
}

/** 安装全局日志钩子：window.onerror / unhandledrejection 与 console.error。 */
export function installClientLogging() {
  const original = console.error.bind(console);
  console.error = (...args: unknown[]) => {
    push("error", args);
    original(...args);
  };
  window.addEventListener("error", (e) => push("error", [e.message]));
  window.addEventListener("unhandledrejection", (e) => push("error", [e.reason]));
}

export function clientLogs(): Entry[] {
  const w = window as unknown as Record<string, Entry[]>;
  return w[STORE_KEY] ?? [];
}
