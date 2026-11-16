// 弹窗按钮区走向：确认是横排右对齐，而不是纵向堆叠。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购"],
  departments: ["01标签机械"],
  users: [
    { id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械" },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const orders = [
  {
    id: "2611061400",
    department: "01标签机械",
    model: "A0",
    name: "测试",
    creator: "Jessie",
    requester: "Grace",
    status: "拍摄中",
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    art_progress: "美工已完成",
    edit_progress: "剪辑进行中",
  },
];

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 860 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const orders = ${JSON.stringify(orders)};
    window.__TAURI_INTERNALS__ = {
      invoke(cmd) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok(orders);
        if (cmd === "order_dictionaries")
          return ok({ project_types: ["标签机"], project_contents: ["单个包装"] });
        if (cmd === "recent_logs" || cmd === "file_tasks") return ok([]);
        if (cmd === "nas_readonly_status") return ok(true);
        return ok(null);
      },
    };
  })();`,
);
await page.goto(url, { waitUntil: "networkidle" });
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.getByRole("button", { name: /创建新工单/ }).click();
await page.waitForTimeout(900);

const footer = await page.evaluate(() => {
  const dialog = document.querySelector('[role="dialog"]');
  if (!dialog) return null;
  const footerEl = [...dialog.children].find((c) => c.className.includes("wms-modal-footer"));
  if (!footerEl) return { found: false };
  const cs = getComputedStyle(footerEl);
  const buttons = Array.from(footerEl.querySelectorAll("button")).map((b) => {
    const r = b.getBoundingClientRect();
    return { text: (b.textContent || "").trim(), x: Math.round(r.left), y: Math.round(r.top), h: Math.round(r.height) };
  });
  return {
    found: true,
    direction: cs.flexDirection,
    justify: cs.justifyContent,
    borderTop: cs.borderTopWidth,
    footerH: Math.round(footerEl.getBoundingClientRect().height),
    buttons,
  };
});

console.log(JSON.stringify(footer, null, 1));
await page.screenshot({ path: "C:/Users/14147/AppData/Local/Temp/wms-cs1/editor-final.png" });
await browser.close();
