// 合并角色「后期审批」的办理弹窗：
//  1) 全局状态停在「后期重新剪辑」时，视频链应说明在等剪辑重新提交，
//     并同时显示美工 / 剪辑两条流水线各自的现状；
//  2) 剪辑重新提交后（全局状态未回写、仅日志为证），门禁必须放行，
//     剪辑状态显示「后期审核中」——不能因状态列旧而一直卡在不可审核。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://127.0.0.1:1421/scripts/ui-verify.html";
const out = process.argv[3] ?? "devlogs2/ui-verify";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["视频后期审核", "美工后期审批"],
  departments: ["05纸容器机械"],
  users: [
    {
      id: 2,
      ip: "192.168.0.107",
      name: "审批员A",
      role: "视频后期审核,美工后期审批",
      department: "05纸容器机械",
    },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const order = {
  id: "2610500837",
  department: "05纸容器机械",
  model: "DBDP-B136-90",
  name: "八工位单盘纸杯机（62口径）",
  creator: "Peter",
  requester: "Peter",
  status: "后期重新剪辑",
  art_status: "美工后期重新制作",
  created_at: "2026-11-05 00:42:46",
  art_progress: "美工重新制作",
  edit_progress: "重新剪辑",
};

const stock = (label, path, videos = 0) => ({
  label,
  path,
  exists: true,
  image_count: 0,
  video_count: videos,
  other_count: 0,
});

const artReview = {
  enabled: true,
  gate_ok: false,
  gate_message: "当前美工状态为【美工后期重新制作】，不在审批范围",
  transit_ops: stock("待审批-运营", "\\\\dabadoc\\02图像部\\01美工部\\待审批\\01运营"),
  transit_sales: stock("待审批-销售", "\\\\dabadoc\\02图像部\\01美工部\\待审批\\02销售"),
  target_ops: stock("运营目录", "\\\\dabadoc\\03素材中心\\01运营部"),
  target_sales: stock("销售目录", "\\\\dabadoc\\03素材中心\\02销售部"),
  approved_sides: [],
};

// 场景 1：已退回、等剪辑重新提交
const waiting = {
  order: { ...order, edit_product_path: "\\\\dabadoc\\02图像部\\02视频部\\05纸容器机械\\2610500837 成品" },
  role: "后期审批",
  role_context: {
    status: order.status,
    gate_ok: false,
    video_review: {
      enabled: true,
      gate_ok: false,
      gate_message: "剪辑已被退回，正在等待重新剪辑并重新提交，暂不可审核",
      review_dir: null,
      stock: null,
    },
    art_review: artReview,
  },
  actions: [
    { key: "video_post_approve", label: "视频审核通过", enabled: false, reason: null, needs_files: false },
    { key: "video_post_reject", label: "视频退回重剪", enabled: false, reason: null, needs_files: true },
    { key: "art_post_approve_ops", label: "美工运营侧通过", enabled: false, reason: null, needs_files: true },
    { key: "art_post_approve_sales", label: "美工销售侧通过", enabled: false, reason: null, needs_files: true },
    { key: "art_post_reject_ops", label: "美工运营侧退回", enabled: false, reason: null, needs_files: true },
    { key: "art_post_reject_sales", label: "美工销售侧退回", enabled: false, reason: null, needs_files: true },
  ],
  art_progress: "美工重新制作",
  edit_progress: "重新剪辑",
};

// 场景 2：剪辑已重新提交，全局状态仍是「后期重新剪辑」（外部系统尚未回写）
const resubmitted = {
  ...waiting,
  role_context: {
    ...waiting.role_context,
    gate_ok: true,
    video_review: {
      enabled: true,
      gate_ok: true,
      gate_message: null,
      review_dir: "\\\\dabadoc\\02图像部\\02视频部\\05纸容器机械\\2610500837 成品",
      stock: stock("视频待审核", "\\\\dabadoc\\02图像部\\02视频部", 3),
    },
  },
  actions: [
    { key: "video_post_approve", label: "视频审核通过", enabled: true, reason: null, needs_files: false },
    { key: "video_post_reject", label: "视频退回重剪", enabled: true, reason: null, needs_files: true },
    ...waiting.actions.slice(2),
  ],
  edit_progress: "后期审核中",
};

const browser = await chromium.launch({ channel: process.env.WMS_BROWSER_CHANNEL ?? "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 900 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const order = ${JSON.stringify(order)};
    const waiting = ${JSON.stringify(waiting)};
    const resubmitted = ${JSON.stringify(resubmitted)};
    window.__USE_RESUBMIT = false;
    window.__TAURI_INTERNALS__ = {
      invoke(cmd) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok([order]);
        if (cmd === "process_context") return ok(window.__USE_RESUBMIT ? resubmitted : waiting);
        if (cmd === "work_order_detail")
          return ok({ order, logs: [], art_progress: order.art_progress, edit_progress: order.edit_progress });
        if (cmd === "recent_logs" || cmd === "file_tasks") return ok([]);
        if (cmd === "review_media_files") return ok({ dirs: [], files: [], truncated: false });
        if (cmd === "nas_readonly_status") return ok(true);
        return ok(null);
      },
    };
  })();`,
);

const dialogText = () =>
  page.evaluate(() => {
    const dialog = document.querySelector('[role="dialog"]');
    return dialog ? dialog.innerText : "";
  });

await page.goto(url, { waitUntil: "domcontentloaded" });
// 双审批角色在登录页合并成单一「后期审批」，因此不出现角色单选组
await page.getByRole("button", { name: "确认进入", exact: true }).click();
await page.waitForSelector("tbody tr", { timeout: 15000 });
await page.locator("tbody tr").first().click();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "办理" }).click();
await page.waitForTimeout(1000);

// ---- 场景 1：等重新提交 ----
const first = await dialogText();
const results = {
  headerBoth: first.includes("美工 美工重新制作") && first.includes("剪辑 重新剪辑"),
  waitsForEdit: first.includes("等待重新剪辑"),
  pipelines: /美工 美工重新制作\s*·\s*剪辑 重新剪辑/.test(first),
  notReviewable: first.includes("不可审核"),
};
await page.screenshot({ path: `${out}/post-review-merged.png` });

// 切到美工环节：审核块换成美工链自己的原因，两线现状仍可见
await page.getByRole("tab", { name: "美工", exact: true }).click();
await page.waitForTimeout(500);
const artText = await dialogText();
results.artOwnReason = artText.includes("不在审批范围") && artText.includes("美工后期重新制作");

// ---- 场景 2：重新提交后必须放行 ----
// 关闭再打开弹窗即可让 process_context 重新取数（比点「刷新」稳，避开多按钮同名）
await page.evaluate(() => {
  window.__USE_RESUBMIT = true;
});
await page.keyboard.press("Escape");
await page.getByRole("dialog").waitFor({ state: "hidden" }).catch(() => {});
await page.getByRole("button", { name: "办理", exact: true }).click();
await page.waitForTimeout(1200);
const second = await dialogText();
results.resubmitReviewable = second.includes("可审核") && !second.includes("等待重新剪辑");
results.headerShowsReviewing = second.includes("剪辑 后期审核中");
results.approveEnabled = await page
  .getByRole("button", { name: "执行", exact: true })
  .first()
  .isEnabled();
await page.screenshot({ path: `${out}/post-review-resubmitted.png` });

for (const [key, value] of Object.entries(results)) console.log(`${key} =`, value);
await browser.close();

const failed = Object.entries(results).filter(([, value]) => !value).map(([key]) => key);
if (failed.length > 0) throw new Error(`断言失败：${failed.join(", ")}`);
