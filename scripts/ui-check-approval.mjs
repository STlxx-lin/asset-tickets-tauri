// 审批功能走查：待审卡、审核卡片、退回原因校验。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["视频审核"],
  departments: ["01标签机械"],
  users: [
    { id: 2, ip: "192.168.0.107", name: "审核员A", role: "视频审核", department: "01标签机械" },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const mkOrder = (id, status) => ({
  id,
  department: "01标签机械",
  model: `A${id.slice(-2)}`,
  name: `热敏标签纸 ${id}`,
  creator: "Jessie",
  requester: "Grace",
  status,
  art_status: null,
  created_at: "2026-11-06 10:00:00",
  art_progress: "美工已完成",
  edit_progress: "剪辑已完成",
});

const orders = [
  mkOrder("2611061401", "视频审核中"),
  mkOrder("2611061402", "视频审核中"),
  mkOrder("2611061403", "拍摄中"),
  mkOrder("2611061404", "审核通过"),
];

const stock = (label, path, videos = 0) => ({
  label,
  path,
  exists: true,
  image_count: 0,
  video_count: videos,
  other_count: 0,
});

const ctx = {
  order: { ...orders[0], edit_product_path: "" },
  role_context: {
    review: {
      enabled: true,
      gate_ok: true,
      gate_message: null,
      stock: stock("待审视频", "\\\\dabadoc\\02图像部\\02视频部\\01标签机械\\2611061401 源文件", 6),
    },
  },
  actions: [
    { key: "video_review_approve", label: "审核通过", enabled: true, reason: null, needs_files: false },
    { key: "video_review_reject", label: "退回重拍", enabled: true, reason: null, needs_files: true },
  ],
};

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 900 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const orders = ${JSON.stringify(orders)};
    const ctx = ${JSON.stringify(ctx)};
    window.__PROCESS_CALLS = [];
    window.__TAURI_INTERNALS__ = {
      invoke(cmd, args) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok(orders);
        if (cmd === "process_context") return ok(ctx);
        if (cmd === "work_order_detail")
          return ok({ order: orders[0], logs: [], art_progress: "美工已完成", edit_progress: "剪辑已完成" });
        if (cmd === "process_order") {
          window.__PROCESS_CALLS.push(args?.args);
          return ok({ new_status: "重新拍摄", new_art_status: null, notes: [] });
        }
        if (cmd === "review_media_files")
          return ok({
            dirs: ["/nas/02图像部/02视频部/01标签机械/2611061401/源文件"],
            files: [
              { rel_path: "C0498.MP4", full_path: "/nas/C0498.MP4", size: 4328875601, kind: "video" },
              { rel_path: "C0499.MP4", full_path: "/nas/C0499.MP4", size: 3422884167, kind: "video" },
              { rel_path: "cover.jpg", full_path: "/nas/cover.jpg", size: 204800, kind: "image" },
            ],
            truncated: false,
          });
        if (cmd === "recent_logs" || cmd === "file_tasks") return ok([]);
        if (cmd === "nas_readonly_status") return ok(false);
        return ok(null);
      },
    };
  })();`,
);
await page.goto(url, { waitUntil: "networkidle" });
await page.getByRole("button", { name: "确认进入" }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.waitForTimeout(800);

// 1. 待审卡
const pendingCard = await page.evaluate(() => {
  const main = document.querySelector("main");
  const text = main ? main.innerText : "";
  return { hasCard: text.includes("我的待审"), snippet: text.split("\n").slice(0, 20).join(" | ") };
});
console.log("PENDING_CARD =", pendingCard.hasCard);

// 2. 打开办理弹窗
await page.locator("tbody tr").first().click();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "办理" }).click();
await page.waitForTimeout(1000);

const dialog = await page.evaluate(() => {
  const d = document.querySelector('[role="dialog"]');
  const t = d ? d.innerText : "";
  return {
    hasReviewSection: t.includes("审核"),
    canReview: t.includes("可以审核"),
    stockShown: t.includes("待审视频"),
    hasReasonBox: t.includes("退回原因"),
    hasMediaList: t.includes("待审文件"),
    mediaFiles: (t.match(/\.MP4/g) || []).length,
  };
});
console.log("REVIEW_SECTION =", dialog.hasReviewSection, "| CAN_REVIEW =", dialog.canReview);
console.log("STOCK_SHOWN    =", dialog.stockShown, "| REASON_BOX =", dialog.hasReasonBox);
console.log("MEDIA_LIST     =", dialog.hasMediaList, "| FILES =", dialog.mediaFiles);

// 3. 不填原因直接点退回 —— 应被前端拦住
const btns = await page.evaluate(() => Array.from(document.querySelectorAll('[role="dialog"] button')).map(b => (b.textContent || '').trim()));
console.log("DIALOG_BUTTONS =", JSON.stringify(btns));
await page.locator('[role="dialog"] button', { hasText: '执行' }).nth(1).click();
await page.waitForTimeout(700);
const afterEmptyReject = await page.evaluate(() => ({
  calls: window.__PROCESS_CALLS.length,
  toast: document.body.innerText.includes("请填写退回原因"),
}));
console.log("EMPTY_REJECT calls =", afterEmptyReject.calls, "| toast =", afterEmptyReject.toast);

await page.screenshot({ path: `${out}/approval.png` });
await browser.close();
