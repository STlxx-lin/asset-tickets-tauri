// UI 走查：用桩桥渲染登录页与仪表盘，输出截图供视觉核对。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const outDir = process.argv[3] ?? "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const bridge = () => {
  const orders = Array.from({ length: 40 }, (_, i) => ({
    id: String(2611061400 + i),
    department: ["01标签机械", "02标签材料", "03软包装"][i % 3],
    model: `A${i % 9}`,
    name: `热敏标签纸 ${100 + i}`,
    creator: ["Jessie", "Grace", "Tina"][i % 3],
    requester: i % 5 === 0 ? null : "Grace",
    status: ["拍摄中", "审核通过", "后期处理中"][i % 3],
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    art_progress: ["美工已完成", "美工设计中", "美工待领取"][i % 3],
    edit_progress: ["剪辑已完成", "剪辑处理中", "未开始"][i % 3],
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
          roles: ["采购", "运营"],
          departments: ["01标签机械", "02标签材料", "03软包装"],
          users: [
            {
              id: 2,
              ip: "192.168.0.107",
              name: "Jessie",
              role: "采购",
              department: "01标签机械,02标签材料,03软包装",
            },
          ],
          admin_configured: true,
          latest_version: null,
          db_name: "cs1",
          db_host: "192.168.0.54",
        });
      }
      if (cmd === "work_orders") return ok(orders);
      if (cmd === "recent_logs") {
        return ok(
          Array.from({ length: 12 }, (_, i) => ({
            role: "美工",
            user_name: ["Tina", "Jessie", "Grace"][i % 3],
            action_type: ["领取工单", "提交审核", "审核通过"][i % 3],
            details: `工单ID=261106140${i}`,
            time: `2026-11-06 10:${String(10 + i).padStart(2, "0")}:00`,
          })),
        );
      }
      if (cmd === "file_tasks") return ok([]);
      if (cmd === "nas_readonly_status") return ok(true);
      return ok(null);
    },
  };
};

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.addInitScript(bridge);
await page.goto(url, { waitUntil: "networkidle" });
await page.waitForTimeout(600);
await page.screenshot({ path: `${outDir}/ui-login.png` });

await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.waitForTimeout(1200);
await page.screenshot({ path: `${outDir}/ui-dashboard.png` });

await browser.close();
console.log("OK");
