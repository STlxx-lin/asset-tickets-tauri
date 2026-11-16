// 验证启动页底部的 DB 标签读取 bootstrap 返回的库名与主机（不再写死）。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });

const bridge = () => {
  window.__TAURI_INTERNALS__ = {
    invoke(cmd) {
      const ok = (v) => Promise.resolve(v);
      if (cmd === "bootstrap") {
        return ok({
          app_version: "v0.1.0",
          db_connected: true,
          db_error: null,
          local_ip: "192.168.0.107",
          roles: ["采购", "摄影"],
          departments: ["01标签机械"],
          users: [{ id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械" }],
          admin_configured: true,
          latest_version: null,
          db_name: "cs1",
          db_host: "192.168.0.54",
        });
      }
      return ok(null);
    },
  };
};

await page.addInitScript(bridge);
await page.goto(url, { waitUntil: "networkidle" });
await page.waitForTimeout(1500);

const label = await page.getByText(/^DB:/).innerText().catch(() => "(not found)");
console.log("DB_LABEL:", JSON.stringify(label));
console.log("SHOWS_CS1:", label.includes("cs1"));
await page.screenshot({ path: "C:/Users/14147/AppData/Local/Temp/wms-cs1/login.png" });
await browser.close();
