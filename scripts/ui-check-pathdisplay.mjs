// 素材目录卡片路径显示检查：同类目录应只显示有区分度的那一段。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const NAMES = ["01阿乐", "02栋哥", "03Peter", "04玉瑞"];
const ROOT = "\\\\dadbod\\01原始素材";
const TAIL = "01标签机械\\2611061318 DBRY-L8370S 机组柔印";

const stock = (label, path) => ({
  label,
  path,
  exists: false,
  image_count: 0,
  video_count: 0,
  other_count: 0,
});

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
  name: "机组柔印",
  creator: "Jessie",
  requester: "Grace",
  status: "拍摄中",
  art_status: null,
  created_at: "2026-11-06 10:00:00",
  art_progress: "美工已完成",
  edit_progress: "未开始",
};

const ctx = {
  order: { ...order, edit_product_path: "" },
  role_context: {
    photo: {
      photographers: NAMES,
      uploads: NAMES.map((n) => stock(n, `${ROOT}\\${n}\\${TAIL}`)),
      dist_image: stock("美工待领取-图片", `\\\\dadbod\\02美工待领取\\${TAIL}`),
      dist_video: stock("美工待领取-视频", `\\\\dadbod\\02美工待领取\\${TAIL}`),
      video_review_enabled: false,
    },
  },
  actions: [
    { key: "photo_upload", label: "上传素材", enabled: true, reason: null, needs_files: true },
  ],
};

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 900 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const order = ${JSON.stringify(order)};
    const ctx = ${JSON.stringify(ctx)};
    window.__TAURI_INTERNALS__ = {
      invoke(cmd) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok([order]);
        if (cmd === "process_context") return ok(ctx);
        if (cmd === "work_order_detail")
          return ok({ order, logs: [], art_progress: "美工已完成", edit_progress: "未开始" });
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
await page.locator("tbody tr").first().click();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "办理" }).click();
await page.waitForTimeout(1000);

const paths = await page.evaluate(() =>
  Array.from(document.querySelectorAll("[data-selectable]"))
    .map((el) => (el.textContent || "").trim())
    .slice(0, 6),
);
const titles = await page.evaluate(() =>
  Array.from(document.querySelectorAll("[data-selectable] span"))
    .map((el) => el.getAttribute("title"))
    .slice(0, 6),
);

console.log("SHOWN:");
for (const p of paths) console.log("  ", p);
console.log("TITLES:");
for (const t of titles) console.log("  ", t);

await page.screenshot({ path: `${out}/process-paths.png` });
await browser.close();
