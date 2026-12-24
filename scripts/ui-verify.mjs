#!/usr/bin/env node
// 关键 UI 回归：起一个离线 Vite（scripts/ui-verify.vite.config.mjs），
// 依次跑 8 个检查脚本，结束后关掉 server。
//
//   node scripts/ui-verify.mjs               # 默认 1421 端口
//   WMS_UI_PORT=1422 node scripts/ui-verify.mjs
//
// 只操作假 Tauri 桥与假数据，不连数据库、不访问素材盘。
// 产物（截图 / 命令记录）落在 devlogs2/ui-verify。

import { spawn, spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DESKTOP = path.resolve(HERE, "..");
const PORT = Number(process.env.WMS_UI_PORT ?? "1421");
const BASE = `http://127.0.0.1:${PORT}/scripts/ui-verify.html`;
const OUT = path.join(DESKTOP, "devlogs2", "ui-verify");
const CONFIG = path.join(HERE, "ui-verify.vite.config.mjs");
const CHECKS = [
  "ui-check-interactions",
  "ui-check-logtoggle",
  "ui-check-widths",
  "ui-check-admin",
  "ui-check-process",
  "ui-check-post-review",
  "ui-check-db-switch",
  "ui-check-db-prod-active",
];

if (!Number.isInteger(PORT) || PORT < 1024 || PORT > 65535) {
  console.error(`WMS_UI_PORT 不是合法端口：${process.env.WMS_UI_PORT}`);
  process.exit(1);
}

const server = spawn(`npx vite --config "${CONFIG}" --port ${PORT} --strictPort`, {
  cwd: DESKTOP,
  shell: true,
  stdio: ["ignore", "pipe", "pipe"],
});
let serverLog = "";
let exited = false;
server.stdout.on("data", (chunk) => {
  serverLog += chunk;
});
server.stderr.on("data", (chunk) => {
  serverLog += chunk;
});
server.on("exit", () => {
  exited = true;
});

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function waitForServer(timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (exited) throw new Error(`dev server 提前退出：\n${serverLog.trim()}`);
    try {
      const response = await fetch(BASE);
      if (response.ok) return;
    } catch {
      // 还没起来，继续等
    }
    await sleep(250);
  }
  throw new Error(`等待 dev server 超时（${BASE}）：\n${serverLog.trim()}`);
}

function stopServer() {
  if (exited || !server.pid) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/pid", String(server.pid), "/T", "/F"], { stdio: "ignore" });
  } else {
    server.kill("SIGTERM");
  }
}

function runCheck(name) {
  const started = Date.now();
  const result = spawnSync(`node scripts/${name}.mjs "${BASE}" "${OUT}"`, {
    cwd: DESKTOP,
    shell: true,
    stdio: "inherit",
  });
  const seconds = ((Date.now() - started) / 1000).toFixed(1);
  if (result.status !== 0) {
    throw new Error(`${name} 失败（exit ${result.status}，${seconds}s）`);
  }
  console.log(`✅ ${name} — ${seconds}s`);
}

let failed = false;
try {
  console.log(`\n▶ 启动离线 UI dev server：${BASE}`);
  await waitForServer();
  console.log("  server ready");
  for (const name of CHECKS) runCheck(name);
} catch (error) {
  failed = true;
  console.error(`\n❌ UI 回归失败：${error.message}`);
  if (serverLog.trim()) console.error(`\n--- dev server 输出 ---\n${serverLog.trim()}`);
} finally {
  stopServer();
}

if (failed) process.exit(1);
console.log(`\n✅ 关键 UI 回归全部通过（${CHECKS.length} 个脚本，产物：${OUT}）`);
