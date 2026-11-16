// 本地诊断：用无头浏览器 + 真实 Tauri 桥无法做到（Rust 命令需要 IPC），
// 因此这里只验证前端首次加载是否会发出 work_orders —— 用一个会记录调用的桩桥。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
const logs = [];
page.on("console", (msg) => logs.push(`${msg.type()}: ${msg.text()}`));

const bridge = () => {
  window.__TAURI_INTERNALS__ = {
    invoke(cmd, _args) {
      window.__CALLS = window.__CALLS || [];
      window.__CALLS.push(cmd);
      const ok = (v) => Promise.resolve(v);
      switch (cmd) {
        case "bootstrap":
          return ok({
            app_version: "v0.1.0",
            db_connected: true,
            db_error: null,
            local_ip: "192.168.0.107",
            roles: ["采购", "摄影", "美工", "剪辑", "运营", "销售"],
            departments: ["01标签机械", "02标签材料"],
            users: [{ id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械,02标签材料" }],
            admin_configured: true,
            latest_version: null,
          });
        case "work_orders":
          return ok([
            {
              id: "2611061520",
              department: "01标签机械",
              model: "A1",
              name: "标签机",
              creator: "Jessie",
              requester: "Grace",
              status: "审核通过",
              art_status: null,
              created_at: "2026-11-06 10:00:00",
              art_progress: "未开始",
              edit_progress: "未开始",
            },
          ]);
        case "recent_logs":
          return ok([]);
        case "file_tasks":
          // 回归：任务接口返回异常结构时，仪表盘不能被一起带崩
          return Promise.resolve({ unexpected: true });
        case "nas_readonly_status":
          return ok(true);
        default:
          return ok(null);
      }
    },
  };
};

await page.addInitScript(bridge);
await page.goto(url, { waitUntil: "networkidle" });
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForTimeout(2500);

const called = await page.evaluate(() => window.__CALLS || []);
const body = await page.locator("main").innerText().catch(() => "");
console.log("CALLS:", called.join(", "));
console.log("HAS_ORDER_WITH_BAD_TASKS:", body.includes("2611061520"));
console.log("STILL_LOADING:", body.includes("正在加载工单"));
const warnings = logs.filter((each) => each.includes("TaskPanel") || each.includes("is not a function") || each.includes("undefined"));
console.log("WARN/ERR:", warnings.slice(0, 5));
await browser.close();
