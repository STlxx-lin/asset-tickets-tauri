// 布局诊断：量筛选栏各控件宽度、表格列宽与名称列可用空间。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";

const bridge = () => {
  const orders = Array.from({ length: 20 }, (_, i) => ({
    id: String(2611061400 + i),
    department: ["01标签机械", "02标签材料", "03软包装"][i % 3],
    model: `A${i % 9}`,
    name: `热敏标签纸 ${100 + i}`,
    creator: ["Jessie", "Grace", "Tina"][i % 3],
    requester: i % 5 === 0 ? null : "Grace",
    status: "拍摄中",
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    art_progress: "美工已完成",
    edit_progress: "剪辑进行中",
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
      if (cmd === "recent_logs") return ok([]);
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
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.waitForTimeout(800);

const report = await page.evaluate(() => {
  const bar = document.querySelector("main > div > div");
  const kids = bar ? Array.from(bar.children) : [];
  const rows = [];
  for (const el of kids) {
    const r = el.getBoundingClientRect();
    rows.push({
      text: (el.textContent || "").trim().slice(0, 22),
      w: Math.round(r.width),
      x: Math.round(r.left),
      y: Math.round(r.top),
    });
  }
  const th = Array.from(document.querySelectorAll("thead th")).map((el) => {
    const r = el.getBoundingClientRect();
    return { label: (el.textContent || "").trim(), w: Math.round(r.width) };
  });
  const firstTds = Array.from(document.querySelectorAll("tbody tr:first-child td")).map((el) => {
    const r = el.getBoundingClientRect();
    return {
      text: (el.textContent || "").trim().slice(0, 16),
      w: Math.round(r.width),
      scrollW: el.scrollWidth,
      clipped: el.scrollWidth > el.clientWidth + 1,
    };
  });
  return { bar: rows, th, firstTds };
});

console.log("FILTER BAR CHILDREN:");
for (const r of report.bar) {
  console.log(`  x=${String(r.x).padStart(5)}`, `w=${String(r.w).padStart(4)}`, `y=${r.y}`, "|", r.text);
}
console.log("TABLE COLUMNS:");
for (const c of report.th) console.log(`  ${c.label.padEnd(12)} w=${c.w}`);
console.log("FIRST ROW CELLS:");
for (const c of report.firstTds) {
  console.log(`  ${c.text.padEnd(18)} w=${String(c.w).padStart(4)} scrollW=${c.scrollW}${c.clipped ? "  CLIPPED" : ""}`);
}
await browser.close();
