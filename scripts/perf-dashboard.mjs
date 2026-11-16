// 性能诊断：用 971 行真实规模的数据测量首屏可见耗时。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const ROWS = Number(process.argv[3] ?? 971);

const browser = await chromium.launch({ channel: "msedge" });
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
await page.waitForSelector("tbody tr", { timeout: 30000 });
await page.waitForFunction(
  (n) => document.querySelectorAll("tbody tr").length >= Math.min(n, 1),
  1,
  { timeout: 30000 },
);
const firstRowMs = Date.now() - began;
await page.waitForTimeout(300);

const info = await page.evaluate(() => ({
  rowNodes: document.querySelectorAll("tbody tr").length,
  totalNodes: document.querySelectorAll("*").length,
}));

console.log("ROWS_INPUT:", ROWS);
console.log("TIME_TO_FIRST_ROW_MS:", firstRowMs);
console.log("ROW_NODES:", info.rowNodes);
console.log("TOTAL_NODES:", info.totalNodes);
await browser.close();
