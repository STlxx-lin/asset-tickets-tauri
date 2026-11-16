// 多角色办理走查：确认标题栏能切换角色，切换后按新角色重新取上下文。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["摄影", "美工", "剪辑"],
  departments: ["01标签机械"],
  users: [
    {
      id: 2,
      ip: "192.168.0.107",
      name: "Tina",
      role: "摄影,美工,剪辑",
      department: "01标签机械",
    },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const order = {
  id: "2611061400",
  department: "01标签机械",
  model: "A0",
  name: "热敏标签纸",
  creator: "Jessie",
  requester: "Grace",
  status: "拍摄中",
  art_status: null,
  created_at: "2026-11-06 10:00:00",
  art_progress: "美工待领取",
  edit_progress: "未开始",
};

const stock = (label, path, images = 0, exists = true) => ({
  label,
  path,
  exists,
  image_count: images,
  video_count: 0,
  other_count: 0,
});

const contextFor = (role) => ({
  order: { ...order, edit_product_path: "" },
  role_context:
    role === "美工"
      ? {
          art: {
            product_dir: null,
            src_img: stock("待领取图片", "\\\\nas\\test", 12),
            dest_img: stock("美工成品", "\\\\nas\\art", 3),
            transit_ops: stock("转交运营", "\\\\nas\\ops"),
            transit_sales: stock("转交销售", "\\\\nas\\sales"),
            art_post_review_enabled: true,
            blocked_keywords: [],
          },
        }
      : role === "剪辑"
        ? {
            edit: {
              product_dir: null,
              src_video: stock("待剪辑视频", "\\\\nas\\video", 5),
              dest_video: stock("成品视频", "\\\\nas\\out"),
              transit: stock("转交", "\\\\nas\\t"),
              dist_ops: stock("分发运营", "\\\\nas\\o"),
              dist_sales: stock("分发销售", "\\\\nas\\s"),
            },
          }
        : {
            photo: {
              photographers: ["Tina", "Peter"],
              uploads: [stock("素材", "\\\\nas\\up", 8)],
              dist_image: stock("分图", "\\\\nas\\di"),
              dist_video: stock("分视频", "\\\\nas\\dv"),
              video_review_enabled: true,
            },
          },
  actions:
    role === "美工"
      ? [{ key: "art_claim", label: "领取素材", enabled: true, reason: null, needs_files: true }]
      : role === "剪辑"
        ? [{ key: "edit_claim", label: "领取素材", enabled: true, reason: null, needs_files: true }]
        : [{ key: "photo_upload", label: "上传素材", enabled: true, reason: null, needs_files: true }],
});

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 900 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const order = ${JSON.stringify(order)};
    const byRole = ${JSON.stringify({
      美工: contextFor("美工"),
      剪辑: contextFor("剪辑"),
      摄影: contextFor("摄影"),
    })};
    window.__ROLE_CALLS = [];
    window.__TAURI_INTERNALS__ = {
      invoke(cmd, args) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok([order]);
        if (cmd === "process_context") {
          window.__ROLE_CALLS.push(args?.args?.role ?? null);
          return ok(byRole[args?.args?.role] ?? byRole["摄影"]);
        }
        if (cmd === "work_order_detail")
          return ok({ order, logs: [], art_progress: "美工待领取", edit_progress: "未开始" });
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

// 普通多角色用户：办理身份在头像旁切换（弹窗内只给管理员提供切换入口）
await page.locator('[aria-label="切换当前角色"]').first().click();
await page.waitForTimeout(300);
await page.getByRole("option", { name: "美工" }).click();
await page.waitForTimeout(500);

await page.locator("tbody tr").first().click();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "办理" }).click();
await page.waitForTimeout(1200);

const info = await page.evaluate(() => {
  const dialog = document.querySelector('[role="dialog"]');
  const t = dialog ? dialog.innerText : "";
  return {
    title: t.split("\n")[0],
    hasArtSection: t.includes("美工成品"),
    hasSwitcher: t.includes("以角色办理"),
    calls: window.__ROLE_CALLS.slice(),
  };
});

console.log("title        =", info.title);
console.log("artPanel     =", info.hasArtSection);
console.log("inDialogRole =", info.hasSwitcher, "(普通用户应为 false)");
console.log("ctx calls    =", JSON.stringify(info.calls));

if (!info.hasArtSection) throw new Error("切换为美工后应显示「美工成品」区");
if (info.hasSwitcher) throw new Error("普通用户的办理弹窗不应出现角色切换");
if (!info.calls.includes("美工")) throw new Error("切换身份后应按美工重新取办理上下文");

await page.screenshot({ path: `${out}/process-roles.png` });
await browser.close();
