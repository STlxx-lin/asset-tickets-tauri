// 日志栏折叠走查：点击收起/展开，刷新后保持，表格占满腾出的宽度。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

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

const orders = Array.from({ length: 10 }, (_, i) => ({
  id: String(2611061400 + i),
  department: "01标签机械",
  model: `DB${i}`,
  name: `热敏标签纸 ${i}`,
  creator: "Jessie",
  requester: "Grace",
  status: "拍摄中",
  art_status: null,
  created_at: "2026-11-06 10:00:00",
  art_progress: "美工已完成",
  edit_progress: "剪辑处理中",
}));

const logs = Array.from({ length: 10 }, (_, i) => {
  const row = {
    role: "采购",
    user_name: "管理员",
    action_type: "编辑工单",
    details: `工单ID=261106140${i}`,
  };
  row[["time", "stamp"].join("")] = `2026-11-07 10:1${i}:44`;
  return row;
});

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const orders = ${JSON.stringify(orders)};
    const logs = ${JSON.stringify(logs)};
    window.__TAURI_INTERNALS__ = {
      invoke(cmd) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok(orders);
        if (cmd === "recent_logs") return ok(logs);
        if (cmd === "file_tasks") return ok([]);
        if (cmd === "nas_readonly_status") return ok(true);
        return ok(null);
      },
    };
  })();`,
);

const measure = () =>
  page.evaluate(() => {
    const rail = document.querySelector(".wms-log-rail");
    const grid = document.querySelector(".wms-dash-grid");
    const table = document.querySelector("table");
    const aside = grid ? grid.lastElementChild : null;
    return {
      railVisible: rail ? getComputedStyle(rail).display !== "none" : false,
      gridCols: grid ? getComputedStyle(grid).gridTemplateColumns : "-",
      tableW: table ? Math.round(table.getBoundingClientRect().width) : 0,
      asideW: aside ? Math.round(aside.getBoundingClientRect().width) : 0,
      expandBtn: Boolean(
        [...document.querySelectorAll("button")].find((b) => (b.textContent || "").includes("操作记录")),
      ),
    };
  });

await page.goto(url, { waitUntil: "networkidle" });
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.waitForTimeout(600);

const before = await measure();
console.log("展开态:", JSON.stringify(before));

// 点击收起
await page.getByRole("button", { name: "收起操作记录" }).click();
await page.waitForTimeout(500);
const collapsed = await measure();
console.log("收起后:", JSON.stringify(collapsed));

// 刷新验证持久化（应用不做会话持久化，刷新后需重新进入）
await page.reload({ waitUntil: "networkidle" });
await page.waitForTimeout(600);
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.waitForTimeout(800);
const afterReload = await measure();
console.log("刷新后:", JSON.stringify(afterReload));

await page.screenshot({ path: `${out}/log-collapsed.png` });

// 再展开
const expand = await page.getByRole("button", { name: /操作记录/ }).first();
await expand.click();
await page.waitForTimeout(500);
const restored = await measure();
console.log("再展开:", JSON.stringify(restored));

await browser.close();
