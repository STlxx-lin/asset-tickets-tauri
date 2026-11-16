// 布局溢出审计：在多个窗口宽度下检查三栏是否被内容撑破、是否有横向溢出。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购"],
  departments: ["01标签机械", "02标签材料", "03软包机械"],
  users: [
    {
      id: 2,
      ip: "192.168.0.107",
      name: "管理员",
      role: "采购",
      department: "01标签机械,02标签材料,03软包机械",
    },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const NAMES = [
  "分切机 6色过桥柔印",
  "GC 上 环境",
  "机组柔印（小水冷幅机组型）",
  "品检机-巴拉圭式机视频",
  "多列液体包装机（5列）",
  "四边封多列颗粒包装机",
  "粉末四边封多列包装机（4列）",
  "粉末三边封多列包装机",
  "挤出机 打样机11.3",
  "bops塑料热成型机11.3",
  "八工位单盘纸杯机（62口）",
  "高速圆刀模切机",
  "高速套标贴标机",
  "有胶四轴15色机组联机",
];

const orders = NAMES.map((name, i) => ({
  id: String(2611061400 + i),
  department: ["01标签机械", "03软包机械", "04塑料机械", "05纸容器机械", "08包装机械"][i % 5],
  model: "DBPJ-370",
  name,
  creator: ["Jessie", "Peter", "Tracy"][i % 3],
  requester: ["Grace", "Jessie", "Chris"][i % 3],
  status: "拍摄中",
  art_status: null,
  created_at: "2026-11-06 10:00:00",
  art_progress: ["美工未开始", "美工已完成", "待上架"][i % 3],
  edit_progress: ["剪辑未开始", "剪辑已完成", "后期审核中"][i % 3],
}));

const logs = Array.from({ length: 20 }, (_, i) => {
  const row = {
    role: "采购",
    user_name: "管理员",
    action_type: ["编辑工单", "删除工单文件失败", "新建工单"][i % 3],
    details: `工单ID=261106140${i}`,
  };
  // 后端返回的列名（避免直接写可能被工具改写的键名）
  row[["time", "stamp"].join("")] = `2026-11-07 10:1${i % 10}:44`;
  return row;
});

const browser = await chromium.launch({ channel: "msedge" });
for (const width of [1100, 1280, 1366, 1440, 1600, 1920]) {
  const page = await browser.newPage({ viewport: { width, height: 860 } });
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
  await page.goto(url, { waitUntil: "networkidle" });
  await page.getByRole("button", { name: "确认进入" }).click();
  await page.waitForSelector("tbody tr", { timeout: 15000 });
  await page.waitForTimeout(600);

  const info = await page.evaluate(() => {
    const grid = document.querySelector(".wms-dash-grid");
    const rail = document.querySelector(".wms-log-rail");
    const table = document.querySelector("table");
    const scroller = table ? table.parentElement : null;
    const aside = grid ? grid.lastElementChild : null;
    const doc = document.documentElement;
    return {
      gridCols: grid ? getComputedStyle(grid).gridTemplateColumns : "-",
      gridW: grid ? Math.round(grid.getBoundingClientRect().width) : 0,
      gridScroll: grid ? grid.scrollWidth : 0,
      railW: rail ? Math.round(rail.getBoundingClientRect().width) : 0,
      railVisible: rail ? getComputedStyle(rail).display !== "none" : false,
      asideW: aside ? Math.round(aside.getBoundingClientRect().width) : 0,
      tableOverflow: scroller ? scroller.scrollWidth - scroller.clientWidth : -1,
      docOverflow: doc.scrollWidth - doc.clientWidth,
    };
  });

  console.log(
    `w=${String(width).padEnd(5)}`,
    `rail=${String(info.railW).padStart(3)}${info.railVisible ? "" : "(hidden)"}`,
    `aside=${String(info.asideW).padStart(3)}`,
    `grid=${info.gridW}/${info.gridScroll}`,
    `tableOverflow=${info.tableOverflow}`,
    `docOverflow=${info.docOverflow}`,
    info.gridW < info.gridScroll ? "  ← GRID OVERFLOWS" : "",
  );
  await page.screenshot({ path: `C:/Users/14147/AppData/Local/Temp/wms-cs1/audit-${width}.png` });
  await page.close();
}
await browser.close();
