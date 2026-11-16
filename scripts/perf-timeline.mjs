// 诊断：记录每个 invoke 命令的发出与返回时刻，定位等待落在哪一段。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const DELAY_MS = Number(process.argv[3] ?? 0);

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });

const bridge = (delayMs) => {
  const orders = Array.from({ length: 971 }, (_, i) => ({
    id: String(2611060000 + i),
    department: "01标签机械",
    model: `A${i % 9}`,
    name: `测试产品${i}`,
    creator: "Jessie",
    requester: "Grace",
    status: "拍摄中",
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    art_progress: "美工进行中",
    edit_progress: "未开始",
    project_type: null,
    project_content: null,
    remarks: null,
  }));
  window.__TIMELINE = [];
  const stamp = (cmd, phase) => {
    window.__TIMELINE.push({ cmd, phase, t: Math.round(performance.now()) });
  };
  window.__TAURI_INTERNALS__ = {
    invoke(cmd) {
      stamp(cmd, "start");
      const finish = (v) =>
        new Promise((resolve) => {
          const give = () => {
            stamp(cmd, "end");
            resolve(v);
          };
          if (delayMs > 0) setTimeout(give, delayMs);
          else give();
        });
      if (cmd === "bootstrap") {
        return finish({
          app_version: "v0.1.0",
          db_connected: true,
          db_error: null,
          local_ip: "192.168.0.107",
          roles: ["采购"],
          departments: ["01标签机械"],
          users: [{ id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械" }],
          admin_configured: true,
          latest_version: null,
          db_name: "cs1",
          db_host: "192.168.0.54",
        });
      }
      if (cmd === "work_orders") return finish(orders);
      if (cmd === "recent_logs") return finish([]);
      if (cmd === "file_tasks") return finish([]);
      if (cmd === "nas_readonly_status") return finish(true);
      return finish(null);
    },
  };
};

await page.addInitScript(bridge, DELAY_MS);
await page.goto(url, { waitUntil: "networkidle" });
await page.evaluate(() => {
  window.__TIMELINE = [];
  window.__T0 = Math.round(performance.now());
});
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 30000 });
await page.waitForTimeout(800);

const timeline = await page.evaluate(() => window.__TIMELINE);
const t0 = await page.evaluate(() => window.__T0);
console.log("INJECTED_DELAY_MS:", DELAY_MS);
for (const item of timeline) {
  console.log(String(item.t - t0).padStart(6), "ms", item.cmd.padEnd(22), item.phase);
}
await browser.close();
