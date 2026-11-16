// 视频源扫描页走查：表格、统计卡、筛选是否正常渲染。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["管理员"],
  departments: ["01标签机械", "02标签材料"],
  users: [],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const report = {
  root: "\\\\dabadoc\\02视频部",
  items: [
    {
      department: "01标签机械",
      order_folder: "2611061318 DBRY-L8370S 机组柔印",
      path: "\\\\dabadoc\\02视频部\\01标签机械\\2611061318 DBRY-L8370S 机组柔印",
      non_drp_count: 42,
      drp_count: 3,
      size_bytes: 5368709120,
      has_raw_backup: false,
      raw_photographer: "",
      raw_backup_path: "",
      raw_file_count: 0,
      raw_status: "01原始素材无对应文件夹",
    },
    {
      department: "02标签材料",
      order_folder: "2611060900 DBDL-70 多列液体包装机",
      path: "\\\\dabadoc\\02视频部\\02标签材料\\2611060900 DBDL-70 多列液体包装机",
      non_drp_count: 120,
      drp_count: 5,
      size_bytes: 12884901888,
      has_raw_backup: true,
      raw_backup_path: "\\\\dabadoc\\01原始素材\\01阿乐\\02标签材料\\2611060900 DBDL-70",
    },
    {
      department: "01标签机械",
      order_folder: "2611060859 DBDF-120 封边机",
      path: "\\\\dabadoc\\02视频部\\01标签机械\\2611060859 DBDF-120 封边机",
      non_drp_count: 8,
      drp_count: 1,
      size_bytes: 78643200,
      has_raw_backup: false,
      raw_photographer: "",
      raw_backup_path: "",
      raw_file_count: 0,
      raw_status: "01原始素材无对应文件夹",
    },
  ],
  no_backup_count: 2,
  total_files: 170,
  total_bytes: 18358581248,
  skipped: [],
};

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 900 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const report = ${JSON.stringify(report)};
    window.__EXPORT_CALLS = [];
    window.__TAURI_INTERNALS__ = {
      invoke(cmd, args) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "admin_login") return ok({ ok: true, error: null, token: 7 });
        if (cmd === "video_scan_sources") return ok(report);
        if (cmd === "video_scan_export") {
          window.__EXPORT_CALLS.push(args?.args);
          return ok({ path: "C:/exports/x.csv", rows: report.items.length });
        }
        if (cmd === "work_orders") return ok([]);
        if (cmd === "recent_logs" || cmd === "file_tasks") return ok([]);
        if (cmd === "nas_readonly_status") return ok(true);
        return ok(null);
      },
    };
  })();`,
);
await page.goto(url, { waitUntil: "networkidle" });

// 管理员登录
await page.getByRole("button", { name: "管理员登录" }).click();
await page.waitForTimeout(400);
await page.locator('input[type="password"]').first().fill("test");
await page.getByRole("button", { name: /登录|确定/ }).last().click();
await page.waitForTimeout(1200);

// 进入视频源扫描
await page.getByRole("button", { name: "视频源扫描" }).click();
await page.waitForTimeout(1200);

const info = await page.evaluate(() => {
  const main = document.querySelector("main");
  const text = main ? main.innerText : "";
  const rows = main ? main.querySelectorAll("tbody tr") : [];
  return {
    hasTitle: text.includes("视频源扫描"),
    rowCount: rows.length,
    showsNoBackup: text.includes("无备份"),
    showsArchived: text.includes("已归档"),
    hasMetrics: text.includes("扫描到目录") && text.includes("可释放空间"),
    cells: Array.from(rows[0]?.querySelectorAll("td") ?? []).map((td) => (td.textContent || "").trim()),
  };
});

console.log("hasTitle     =", info.hasTitle);
console.log("rowCount     =", info.rowCount);
console.log("showsNoBackup=", info.showsNoBackup);
console.log("showsArchived=", info.showsArchived);
console.log("hasMetrics   =", info.hasMetrics);
console.log("firstRow     =", JSON.stringify(info.cells));

// 仅显示无备份
await page.getByText("仅显示无备份").click();
await page.waitForTimeout(600);
const filtered = await page.evaluate(
  () => document.querySelectorAll("main tbody tr").length,
);
console.log("onlyNoBackup =", filtered);

await page.screenshot({ path: `${out}/video-scan.png` });
await browser.close();
