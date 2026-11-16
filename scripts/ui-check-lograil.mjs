// 日志栏排版走查：长动作名是否被截断、是否重叠、滚动条是否压住内容。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const ACTIONS = [
  "美工后期审核通过",
  "美工后期审核驳回",
  "美工领取素材",
  "美工分发运营",
  "新建工单",
  "剪辑提交审核",
  "视频后期审核通过",
  "后期审批退回重拍",
];

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购"],
  departments: ["01标签机械"],
  users: [
    { id: 2, ip: "192.168.0.107", name: "管理员", role: "采购", department: "01标签机械" },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const logs = Array.from({ length: 60 }, (_, i) => ({
  role: "美工后期审核",
  user_name: "管理员",
  action_type: ACTIONS[i % ACTIONS.length],
  details: "工单ID=2611061318,角色=美工后期审核",
  timestamp:
    `2026-11-06 ${String(10 + (i % 12)).padStart(2, "0")}:${String(i % 60).padStart(2, "0")}:00`,
  ip_address: "192.168.0.107",
}));

const orders = Array.from({ length: 5 }, (_, i) => ({
  id: String(2611061400 + i),
  department: "01标签机械",
  model: `A${i}`,
  name: `热敏标签纸 ${i}`,
  creator: "管理员",
  requester: "Grace",
  status: "拍摄中",
  art_status: null,
  created_at: "2026-11-06 10:00:00",
  art_progress: "美工已完成",
  edit_progress: "剪辑进行中",
}));

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 860 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const logs = ${JSON.stringify(logs)};
    const orders = ${JSON.stringify(orders)};
    window.__RECENT_ARGS = null;
    window.__TAURI_INTERNALS__ = {
      invoke(cmd, args) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok(orders);
        if (cmd === "recent_logs") { window.__RECENT_ARGS = args; return ok(logs); }
        if (cmd === "file_tasks") return ok([]);
        if (cmd === "nas_readonly_status") return ok(true);
        return ok(null);
      },
    };
  })();`,
);
await page.goto(url, { waitUntil: "networkidle" });
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.waitForTimeout(800);

const info = await page.evaluate(() => {
  const rail = document.querySelector(".wms-log-rail");
  const scroller = rail ? rail.querySelector(".overflow-y-auto") : null;
  const items = Array.from(rail ? rail.querySelectorAll("li") : []);
  const clipped = items.filter((li) => {
    const span = li.querySelector("span.line-clamp-2");
    return span ? span.scrollHeight > span.clientHeight + 1 : false;
  }).length;
  // 重叠检测：相邻条目的动作名区域是否有交叠
  let overlaps = 0;
  const boxes = items
    .slice(0, 12)
    .map((li) => li.querySelector("span.line-clamp-2")?.getBoundingClientRect())
    .filter(Boolean);
  for (let i = 1; i < boxes.length; i += 1) {
    if (boxes[i].top < boxes[i - 1].bottom - 1) overlaps += 1;
  }
  const scrollbarGap = scroller
    ? Math.round(scroller.getBoundingClientRect().width - scroller.clientWidth)
    : -1;
  return {
    railW: rail ? Math.round(rail.getBoundingClientRect().width) : 0,
    itemCount: items.length,
    clipped,
    overlaps,
    scrollbarGap,
    recentArgs: window.__RECENT_ARGS,
    headerText: rail ? rail.querySelector("div")?.innerText?.replace(/\n/g, " ") : "",
  };
});

console.log("railWidth      =", info.railW);
console.log("items          =", info.itemCount);
console.log("clippedActions =", info.clipped);
console.log("overlaps       =", info.overlaps);
console.log("scrollbarGap   =", info.scrollbarGap);
console.log("header         =", info.headerText);
console.log("recentLogsArgs =", JSON.stringify(info.recentArgs));

await page.screenshot({ path: `${out}/log-rail.png` });
await browser.close();
