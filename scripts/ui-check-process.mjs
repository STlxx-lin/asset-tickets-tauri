// 办理弹窗走查：动作列表是否渲染、可用/禁用是否标注清楚。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["摄影"],
  departments: ["01标签机械"],
  users: [
    { id: 2, ip: "192.168.0.107", name: "Jessie", role: "摄影", department: "01标签机械" },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const order = {
  id: "2611061318",
  department: "01标签机械",
  model: "DBRY-L8370S",
  name: "机组柔印（小水冷幅机组型）",
  creator: "Jessie",
  requester: "Grace",
  status: "拍摄中",
  art_status: "美工已完成",
  created_at: "2026-11-06 10:00:00",
  art_progress: "美工已完成",
  edit_progress: "未开始",
};

const PHOTOGRAPHERS = ["01阿乐", "02栋哥", "03Peter", "04玉瑞", "05Jessie", "06Candy", "07项领", "08Arin"];

const stock = (label, path, images = 0, exists = true) => ({
  label,
  path,
  exists,
  image_count: images,
  video_count: 0,
  other_count: 0,
});

const base = "\\\\dadbod\\01原始素材\\01阿乐\\01标签机械\\2611061318 DBRY-L8370S 机组柔印（小水冷幅机组型）";

const ctx = {
  order: { ...order, edit_product_path: "" },
  role_context: {
    photo: {
      photographers: PHOTOGRAPHERS,
      uploads: PHOTOGRAPHERS.map((name) => stock(name, base, 0, false)),
      dist_image: stock("美工待领取-图片", "\\\\dadbod\\02美工待领取\\01标签机械\\图片\\2611061318", 0, false),
      dist_video: stock("美工待领取-视频", "\\\\dadbod\\02美工待领取\\02视频\\2611061318", 0, false),
      video_review_enabled: false,
    },
  },
  actions: [
    { key: "photo_upload", label: "上传素材", enabled: true, reason: null, needs_files: true },
    { key: "photo_distribute_image", label: "分发图片", enabled: true, reason: null, needs_files: true },
    { key: "photo_distribute_video", label: "分发视频", enabled: true, reason: null, needs_files: true },
  ],
};

const logs = [
  {
    role: "美工后期审批",
    user_name: "Jessie",
    action_type: "美工后期审批通过",
    details:
      "工单ID=2611061318,角色=美工后期审批,分发侧=运营,源路径=X:/01美工部/01标签机械/03高端机型/3.1.10 高端机组式柔版印刷机/3.1.10 机组柔印小水冷幅 DBRY-L8370S/3338 DBRY-L8370S 机组柔印小水冷幅",
    timestamp: "2026-11-06 06:36:07",
  },
  {
    role: "美工",
    user_name: "Tina",
    action_type: "美工分发运营",
    details: "工单ID=2611061318,角色=美工,源路径=X:/01美工部/01标签机械/03高端机型",
    timestamp: "2026-11-06 05:23:57",
  },
];

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 900 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const order = ${JSON.stringify(order)};
    const ctx = ${JSON.stringify(ctx)};
    const logs = ${JSON.stringify(logs)};
    window.__TAURI_INTERNALS__ = {
      invoke(cmd) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok([order]);
        if (cmd === "process_context") return ok(ctx);
        if (cmd === "work_order_detail")
          return ok({ order, logs, art_progress: "美工已完成", edit_progress: "未开始" });
        if (cmd === "recent_logs" || cmd === "file_tasks") return ok([]);
        if (cmd === "nas_readonly_status") return ok(true);
        if (cmd === "order_dictionaries") return ok({ project_types: [], project_contents: [] });
        return ok(null);
      },
    };
  })();`,
);
await page.goto(url, { waitUntil: "networkidle" });
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
// 办理需要先选中一行
await page.locator("tbody tr").first().click();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "办理" }).click();
await page.waitForTimeout(1200);

const info = await page.evaluate(() => {
  const dialog = document.querySelector('[role="dialog"]');
  const text = dialog ? dialog.innerText : "";
  const rows = dialog ? Array.from(dialog.querySelectorAll("li")) : [];
  // 路径是否仍被截断：检查显示文本是否以 … 结尾（我们的短路径就是这种形态）
  const pathNodes = dialog ? Array.from(dialog.querySelectorAll("[data-selectable]")) : [];
  return {
    hasSection: text.includes("可执行动作"),
    rows: rows
      .map((li) => (li.textContent || "").replace(/\s+/g, " ").trim())
      .filter((t) => t.includes("执行")),
    hasWarning: text.includes("当前没有可执行的动作"),
    pathCount: pathNodes.length,
    samplePath: pathNodes[0] ? (pathNodes[0].textContent || "").trim() : "",
    logLines: text.includes("美工后期审批通过"),
  };
});

console.log("hasActionSection =", info.hasSection);
console.log("actionRows       =", info.rows.length);
for (const r of info.rows) console.log("   ·", r);
console.log("pathNodes        =", info.pathCount);
console.log("samplePath       =", info.samplePath);
console.log("logRendered      =", info.logLines);

await page.screenshot({ path: `${out}/process-dialog.png` });
await browser.close();
