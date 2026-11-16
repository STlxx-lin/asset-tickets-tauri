// 性能回归闸门：用 971 行真实规模数据测量首屏与 DOM 规模，超阈值即失败。
// 用法：node scripts/perf-guard.mjs [url] [rows]
// 阈值来自虚拟滚动改造后的实测值，留了余量；不达标时退出码 1。
import { chromium } from "playwright";

const url = process.argv[2] ?? process.env.PERF_URL ?? "http://localhost:1420/";
const ROWS = Number(process.argv[3] ?? process.env.PERF_ROWS ?? 971);

// 浏览器来源可配：默认先用本机已装的 Edge（Windows 上最省事），
// 换机器/CI 时设 PERF_BROWSER=chromium 用 playwright 自带 bundle，
// 或设 PERF_BROWSER=chrome / chrome-beta / msedge 指定 channel。
// 若首选 channel 启动失败（未安装），自动回退到 playwright 自带 chromium。
const channel = process.env.PERF_BROWSER?.trim() ?? "";

async function launch() {
  if (!channel) return chromium.launch({ channel: "msedge" });
  if (channel === "chromium" || channel === "bundle") return chromium.launch();
  return chromium.launch({ channel });
}

const firstLine = (err) => (err instanceof Error ? err.message.split("\n")[0] : String(err));

// 启动失败是环境问题、不是性能回归：用退出码 2 与阈值失败（1）区分，
// 并在 stderr 给出可直接照做的修法，避免 CI 把「没装浏览器」误判成「变慢了」。
function bailUnavailable(reason) {
  console.error("[perf-guard] 浏览器不可用，本次闸门未执行（退出码 2，非性能回归）");
  console.error(`  原因: ${reason}`);
  console.error("  可选修法：");
  console.error("    1) 装 playwright 自带 chromium：npx playwright install chromium，然后 PERF_BROWSER=bundle");
  console.error("    2) 指定本机已装的浏览器：PERF_BROWSER=chrome 或 PERF_BROWSER=msedge");
  console.error("    3) 保持默认（msedge）并确认 Edge 已安装");
  process.exit(2);
}

async function launchWithFallback() {
  try {
    return await launch();
  } catch (err) {
    const primary = firstLine(err);
    if (channel === "chromium" || channel === "bundle") bailUnavailable(primary);
    try {
      console.warn(`[perf-guard] PERF_BROWSER=${channel || "msedge"} 启动失败，回退到 playwright 自带 chromium`);
      return await chromium.launch();
    } catch (fallbackErr) {
      bailUnavailable(`${primary} / 回退亦失败: ${firstLine(fallbackErr)}`);
    }
  }
}

const browser = await launchWithFallback();
const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });

const bridge = (rowCount) => {
  const departments = ["01标签机械"];
  const orders = Array.from({ length: rowCount }, (_, i) => ({
    id: String(2611060000 + i),
    department: "01标签机械",
    model: `A${i % 9}`,
    name: `测试产品${i}`,
    creator: "Jessie",
    requester: i % 5 === 0 ? null : "Grace",
    status: "拍摄中",
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    art_progress: i % 3 === 0 ? "美工已完成" : "美工进行中",
    edit_progress: i % 4 === 0 ? "剪辑已完成" : "未开始",
    project_type: null,
    project_content: null,
    remarks: null,
  }));
  window.__TAURI_INTERNALS__ = {
    invoke(cmd) {
      const ok = (v) => Promise.resolve(v);
      if (cmd === "bootstrap") {
        return ok({
          app_version: "v0.1.0",
          db_connected: true,
          db_error: null,
          local_ip: "192.168.0.107",
          roles: ["采购"],
          departments,
          users: [{ id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械" }],
          admin_configured: true,
          latest_version: null,
          db_name: "cs1",
          db_host: "192.168.0.54",
        });
      }
      if (cmd === "work_orders") return ok(orders);
      if (cmd === "recent_logs") return ok([]);
      if (cmd === "file_tasks") return ok([]);
      if (cmd === "nas_readonly_status") return ok(true);
      return ok(null);
    },
  };
};

await page.addInitScript(bridge, ROWS);
await page.goto(url, { waitUntil: "networkidle" });
await page.getByRole("button", { name: "确认进入" }).click();

const began = Date.now();
const WATCH_TIMEOUT_MS = Number(process.env.PERF_TIMEOUT_MS ?? 30000);
await page.waitForSelector("tbody tr", { timeout: WATCH_TIMEOUT_MS });
await page.waitForFunction(
  (n) => document.querySelectorAll("tbody tr").length >= Math.min(n, 1),
  1,
  { timeout: WATCH_TIMEOUT_MS },
);
const firstRowMs = Date.now() - began;
await page.waitForTimeout(300);

const info = await page.evaluate(() => ({
  rowNodes: document.querySelectorAll("tbody tr").length,
  totalNodes: document.querySelectorAll("*").length,
}));

// 阈值可用环境变量覆盖（CI 上给宽松/严格档），默认值来自虚拟滚动改造后的实测。
const MAX_TOTAL_NODES = Number(process.env.PERF_MAX_TOTAL_NODES ?? 3000); // 改造前 18666，改造后约 770
const MAX_ROW_NODES = Number(process.env.PERF_MAX_ROW_NODES ?? 120);      // 只渲染可视区 + 预渲染
const MAX_FIRST_ROW_MS = Number(process.env.PERF_MAX_FIRST_ROW_MS ?? 3000); // 首行出现时间

const failures = [];
if (info.totalNodes > MAX_TOTAL_NODES) {
  failures.push(`DOM 节点过多: ${info.totalNodes} > ${MAX_TOTAL_NODES}`);
}
if (info.rowNodes > MAX_ROW_NODES) {
  failures.push(`渲染行数过多: ${info.rowNodes} > ${MAX_ROW_NODES}（虚拟滚动未生效）`);
}
if (firstRowMs > MAX_FIRST_ROW_MS) {
  failures.push(`首行渲染过慢: ${firstRowMs}ms > ${MAX_FIRST_ROW_MS}ms`);
}

console.log("ROWS_INPUT:", ROWS);
console.log("TIME_TO_FIRST_ROW_MS:", firstRowMs);
console.log("ROW_NODES:", info.rowNodes);
console.log("TOTAL_NODES:", info.totalNodes);

if (failures.length) {
  console.error("性能闸门未通过:");
  for (const f of failures) console.error(`  - ${f}`);
  await browser.close();
  process.exit(1);
}
console.log("性能闸门通过");
await browser.close();
