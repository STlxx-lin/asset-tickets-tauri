// 本地界面走查（第二期）：用桩掉的 Tauri 桥以管理员身份打开日志中心与系统设置，
// 截图并收集控制台错误。仅验证渲染与交互，不连接数据库。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const outDir = process.argv[3] ?? "devlogs2/shots";

const users = [
  { id: 3, ip: "192.168.0.54", name: "系统管理员", role: "管理员", department: "01标签机械" },
  { id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购,摄影", department: "01标签机械,02标签材料" },
  { id: 1, ip: "192.168.0.31", name: "Grace", role: "运营,销售", department: "01标签机械" },
];

const logRow = (i, action, role, name, details) => ({
  role,
  user_name: name,
  action_type: action,
  details,
  timestamp: `2026-11-06 1${(i % 10)}:2${i % 10}:00`,
  ip_address: i % 3 === 0 ? "N/A" : `192.168.0.${100 + (i % 40)}`,
});

const logs = Array.from({ length: 12 }, (_, i) =>
  logRow(
    i,
    ["分发图片", "上传素材", "提交视频后期审核", "美工分发运营", "添加产品信息"][i % 5],
    ["摄影", "美工", "剪辑", "运营"][i % 4],
    ["Jessie", "Candy", "Peter", "Grace"][i % 4],
    `工单ID=26110615${10 + i}, 角色=${i % 2 ? "美工" : "摄影"}, 摄影=${i % 2 ? "-" : `01阿乐, 源路径=\\\\dabadoc\\02图像部\\01美工部\\2611061510`}` ,
  ),
);
logs[4].details = "工单ID=2611061528, URL=https://example.com/product/8";

const bridge = ({ SEED }) => {
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    invoke(cmd, args) {
      const ok = (value) => Promise.resolve(value);
      switch (cmd) {
        case "plugin:event|listen":
          // 订阅成功即返回 eventId；本脚本不发事件，只需要 unlisten 不炸
          return ok(1);
        case "plugin:event|unlisten":
          return ok(null);
        case "bootstrap":
          return ok({
            app_version: "v0.1.0",
            db_connected: true,
            db_error: null,
            local_ip: "192.168.0.54",
            roles: ["采购", "摄影", "美工", "剪辑", "运营", "销售", "视频审核", "视频后期审核", "美工后期审批"],
            departments: ["01标签机械", "02标签材料", "03软包机械", "09客户拜访"],
            users: SEED.users,
            admin_configured: true,
            latest_version: null,
          });
        case "admin_login":
          return ok(args.payload?.adminPw === "demo" ? { ok: true, error: null, token: 7 } : { ok: false, error: "密码错误" });
        case "admin_logout":
          return ok(null);
        case "work_orders":
          return ok([]);
        case "recent_logs":
          return ok(SEED.logs.slice(0, 20));
        case "log_facets":
          return ok({
            roles: ["采购", "摄影", "美工", "剪辑", "运营", "销售"],
            action_types: ["分发图片", "上传素材", "提交视频后期审核", "美工分发运营", "添加产品信息"],
            user_names: ["Jessie", "Candy", "Peter", "Grace"],
          });
        case "log_page": {
          if (args.args.adminToken !== 7) throw new Error("缺少管理员授权");
          return ok({ rows: SEED.logs, hasMore: false });
        }
        case "settings_snapshot": {
          if (args.args.adminToken !== 7) throw new Error("缺少管理员授权");
          return ok({
            roles: ["采购", "摄影", "美工", "剪辑", "运营", "销售", "视频审核", "视频后期审核", "美工后期审批"],
            departments: ["01标签机械", "02标签材料", "03软包机械", "09客户拜访"],
            users: SEED.users,
          });
        }
        case "settings_add_named":
        case "settings_remove_named":
        case "settings_save_user":
        case "settings_delete_user":
          return ok(true);
        default:
          return ok(null);
      }
    },
    transformCallback: (cb) => cb,
  };
};

const browser = await chromium.launch({ channel: "chrome", headless: true });
const page = await browser.newPage({ viewport: { width: 1400, height: 900 }, colorScheme: "dark" });
const errors = [];
page.on("console", (m) => {
  if (m.type() === "error") errors.push(m.text());
});
page.on("pageerror", (e) => errors.push(String(e)));

await page.addInitScript(bridge, { SEED: { users, logs } });
await page.goto(url, { waitUntil: "domcontentloaded" });
await page.waitForTimeout(1200);

// 管理员登录（桩里密码固定为 demo）
await page.getByRole("button", { name: "管理员登录" }).click();
await page.waitForTimeout(400);
const pw = page.locator("input[type='password']");
await pw.fill("demo");
await page.screenshot({ path: `${outDir}/10-admin-dialog.png` });
await page.getByRole("button", { name: "确定" }).click();
await page.waitForTimeout(1500);
await page.screenshot({ path: `${outDir}/11-admin-dashboard.png` });

// 日志中心
await page.getByRole("button", { name: "日志中心" }).click();
await page.waitForTimeout(1500);
await page.screenshot({ path: `${outDir}/12-logs.png` });

// 系统设置：角色 → 部门 → 用户，并打开编辑弹层
await page.getByRole("button", { name: "系统设置" }).click();
await page.waitForTimeout(1200);
await page.screenshot({ path: `${outDir}/13-settings-roles.png` });
await page.getByRole("tab", { name: "部门管理" }).click();
await page.waitForTimeout(500);
await page.screenshot({ path: `${outDir}/14-settings-departments.png` });
await page.getByRole("tab", { name: "用户管理" }).click();
await page.waitForTimeout(800);
await page.screenshot({ path: `${outDir}/15-settings-users.png` });
await page.locator("tbody tr").nth(1).dblclick();
await page.waitForTimeout(800);
await page.screenshot({ path: `${outDir}/16-user-editor.png` });

console.log("errors:", JSON.stringify(errors.slice(0, 8), null, 2));
await browser.close();
