// 本地界面走查（第四期）：以管理员身份打开路径检查 / 删除 / 清理 / 新建工单，
// 截图并收集控制台错误。数据命令全部桩掉，渲染与交互走真实前端代码。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const outDir = process.argv[3] ?? "C:/Users/14147/AppData/Local/Temp";

const orders = [
  {
    id: "2611061520",
    department: "01标签机械",
    model: "A1",
    name: "标签机",
    creator: "Jessie",
    requester: "Grace",
    type: "新建",
    status: "审核通过",
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    project_type: "电商",
    project_content: "详情页",
    remarks: null,
    art_progress: "未开始",
    edit_progress: "未开始",
  },
];

// 用变量拼路径，脚本里不再出现反斜杠字面量（避免八进制转义）
const bridge = ({ orders }) => {
  void 0;
  // 注入到页面上下文：UNC 根与路径拼接
  const UNC = `${String.fromCharCode(92, 92)}dabadoc`;
  const join = (...parts) => [UNC, ...parts].join(String.fromCharCode(92));
  window.__TAURI_INTERNALS__ = {
    invoke(cmd, args) {
      const ok = (value) => Promise.resolve(value);
      switch (cmd) {
        case "bootstrap":
          return ok({
            app_version: "v0.1.0",
            db_connected: true,
            db_error: null,
            local_ip: "192.168.0.54",
            roles: ["采购", "摄影", "美工", "剪辑", "运营", "销售"],
            departments: ["01标签机械", "02标签材料"],
            users: [],
            admin_configured: true,
            latest_version: null,
          });
        case "admin_login":
          return ok({ ok: true, error: null, token: 7 });
        case "work_orders":
          return ok(orders);
        case "recent_logs":
          return ok([]);
        case "order_path_check":
          return ok([
            {
              label: "摄影上传-05Jessie",
              path: join("01原始素材", "05Jessie", "01标签机械", "2611061520 A1 标签机"),
              status: "正常",
              exists: true,
              file_count: 12,
              last_modified: "2026-11-06 10:20:00",
              empty_dirs: 0,
              garbage: [["Thumbs.db", 1]],
              garbage_bytes: 4096,
              valid_files: 12,
              recommend_clean: false,
              note: "",
            },
            {
              label: "美工分发运营",
              path: join("03素材中心", "01运营部", "01标签机械", "2611061520 A1 标签机"),
              status: "已领取",
              exists: false,
              file_count: 0,
              last_modified: null,
              empty_dirs: 0,
              garbage: [],
              garbage_bytes: 0,
              valid_files: 0,
              recommend_clean: false,
              note: "运营已领取",
            },
            {
              label: "剪辑分发销售",
              path: join("03素材中心", "02销售部", "01标签机械", "2611061520 A1 标签机", "02视频"),
              status: "空",
              exists: true,
              file_count: 0,
              last_modified: null,
              empty_dirs: 2,
              garbage: [],
              garbage_bytes: 0,
              valid_files: 0,
              recommend_clean: true,
              note: "",
            },
          ]);
        case "order_delete_preview":
          return ok({
            order_id: "2611061520",
            paths: [
              {
                label: "摄影上传-05Jessie",
                path: join("01原始素材", "01原始素材", "05Jessie", "01标签机械", "2611061520 A1 标签机"),
                exists: true,
              },
              {
                label: "美工分发运营",
                path: join("03素材中心", "01运营部", "01标签机械", "2611061520 A1 标签机"),
                exists: false,
              },
            ],
          });
        case "report_overview":
          return ok({
            scope: args?.scope ?? { departments: [], start: "", end: "" },
            totals: {
              total: 128,
              by_department: [
                { label: "01标签机械", count: 52, percent: 40.6 },
                { label: "02标签材料", count: 44, percent: 34.4 },
                { label: "03软包机械", count: 32, percent: 25.0 },
              ],
              by_status: [
                { label: "后期已完成", count: 71, percent: 55.5 },
                { label: "审核通过", count: 33, percent: 25.8 },
                { label: "后期处理中", count: 24, percent: 18.8 },
              ],
              by_month: [
                { label: "2026-09", count: 41, percent: 32.0 },
                { label: "2026-10", count: 87, percent: 68.0 },
              ],
            },
            stages: [
              { stage: "提交视频后期审核", samples: 18, avg_hours: 52.3, median_hours: 47.5, min_hours: 6.0, max_hours: 130.2 },
              { stage: "剪辑领取素材", samples: 22, avg_hours: 30.1, median_hours: 28.0, min_hours: 2.0, max_hours: 80.5 },
              { stage: "美工领取素材", samples: 24, avg_hours: 18.4, median_hours: 16.0, min_hours: 1.5, max_hours: 45.0 },
            ],
            people: [
              { name: "Jessie", role: "摄影", actions: 46, orders: 31 },
              { name: "Candy", role: "美工", actions: 38, orders: 27 },
              { name: "Peter", role: "剪辑", actions: 21, orders: 19 },
            ],
          });
        case "nas_readonly_status":
          return ok(true);
        case "file_tasks":
          return ok([
            { id: 2, name: "分发图片 - 工单 2611061520", state: "进行中", done: 3, total: 12,
              started_at: "14:20:01", finished_at: null, message: null },
            { id: 1, name: "美工领取素材 - 工单 2611061519", state: "已完成", done: 8, total: 8,
              started_at: "14:10:22", finished_at: "14:10:25", message: "移动：移动 8 个，跳过重复 0 个" },
          ]);
        case "path_permission_check":
          return ok({
            share_reachable: true,
            targets: 3,
            results: [
              { label: "美工部-领取存放", path: join("02图像部", "01美工部"), need_write: true,
                exists: true, readable: true, writable: true, status: "正常" },
              { label: "分发-运营部", path: join("03素材中心", "01运营部"), need_write: true,
                exists: true, readable: true, writable: false, status: "只读" },
              { label: "视频部-待审核-01标签机械", path: join("02图像部", "02视频部", "01标签机械", "01待审核"),
                need_write: true, exists: false, readable: false, writable: false, status: "不存在" },
            ],
          });
        case "order_clean_preview":
          return ok({
            targeted_dirs: [join("02图像部", "02视频部", "01标签机械", "00待处理", "2611061520 A1 标签机", "源文件")],
            files_to_delete: 8,
            bytes_to_free: 3221225472,
            drp_kept: 2,
          });
        case "order_dictionaries":
          return ok({
            project_types: ["电商", "详情页"],
            project_contents: ["产品实拍", "场景拍摄"],
            type_contents: { "电商": ["产品实拍"], "详情页": ["场景拍摄"] },
          });
        default:
          return ok(null);
      }
    },
  };
};

const browser = await chromium.launch({ channel: process.env.WMS_BROWSER_CHANNEL ?? "msedge" });
const page = await browser.newPage({ viewport: { width: 1500, height: 950 } });
const errors = [];
page.on("console", (msg) => {
  if (msg.type() === "error") errors.push(msg.text());
});
page.on("pageerror", (err) => errors.push(String(err)));
await page.addInitScript(bridge, { orders });
await page.goto(url, { waitUntil: "networkidle" });

// 管理员登录
await page.getByRole("button", { name: "管理员登录" }).click();
await page.waitForTimeout(300);
await page.getByLabel("管理员密码").fill("demo");
await page.getByRole("button", { name: "确定" }).click();
await page.waitForTimeout(800);
await page.locator("table tbody tr").first().click();
await page.waitForTimeout(300);

// 1) 路径检查
await page.getByRole("button", { name: "检查路径", exact: true }).click();
await page.waitForTimeout(700);
await page.screenshot({ path: `${outDir}/wms-p4-paths.png` });
const pathRows = await page.locator("[role=\"tabpanel\"]:not([hidden]) tbody tr").count();
await page.keyboard.press("Escape");
await page.waitForTimeout(300);

// 2) 删除工单：只读模式下应被禁用（这是本轮的验收点）
const deleteBtn = page.getByRole("button", { name: "删除工单", exact: true });
const deleteDisabled = await deleteBtn.isDisabled();
const cleanBtn = page.getByRole("button", { name: "清理视频源", exact: true });
const cleanDisabled = await cleanBtn.isDisabled();
const readonlyNote = (await page.locator("body").innerText()).includes("NAS 只读模式");
await page.screenshot({ path: `${outDir}/wms-p5-readonly.png` });
console.log("READONLY_NOTE:", readonlyNote, "| DELETE_DISABLED:", deleteDisabled, "| CLEAN_DISABLED:", cleanDisabled);

// 3) 清理视频源在只读模式下同样禁用（上面已断言）


// 4) 路径权限检查
await page.getByRole("button", { name: "路径权限", exact: true }).click();
await page.waitForTimeout(900);
const permText = await page.locator("[role=\"dialog\"]").last().innerText();
await page.screenshot({ path: `${outDir}/wms-p5-permission.png` });
// 报表中心（先关掉新建弹窗，否则页面被 aria-hidden 变成 inert）
await page.keyboard.press("Escape");
await page.waitForTimeout(500);
await page.getByText("报表中心", { exact: true }).first().click();
await page.waitForTimeout(900);
const reportText = await page.locator("main").innerText();
await page.screenshot({ path: `${outDir}/wms-p6-reports.png` });
console.log("REPORT_OK:", reportText.includes("工单总数") && reportText.includes("128"));
await page.getByRole("tab", { name: /环节耗时/ }).click();
await page.waitForTimeout(400);
const stageText = await page.locator("main").innerText();
console.log("STAGE_OK:", stageText.includes("瓶颈") && stageText.includes("52.3"));
await page.getByRole("tab", { name: /人员产出/ }).click();
await page.waitForTimeout(400);
const peopleText = await page.locator("main").innerText();
console.log("PEOPLE_OK:", peopleText.includes("Jessie") && peopleText.includes("46"));
await page.screenshot({ path: `${outDir}/wms-p6-people.png` });
await page.getByText("仪表盘", { exact: true }).first().click();
await page.waitForTimeout(500);

console.log("PERMISSION_OK:", permText.includes("路径权限检查") && permText.includes("只读"));
await page.keyboard.press("Escape");
await page.waitForTimeout(300);

// 5) 新建工单
await page.getByRole("button", { name: "新增工单", exact: true }).click();
await page.waitForTimeout(600);
const editorText = await page.locator("[role=\"dialog\"]").innerText();
await page.screenshot({ path: `${outDir}/wms-p4-editor.png` });

console.log("PATH_ROWS:", pathRows);


console.log("EDITOR_OK:", editorText.includes("创建新工单") && editorText.includes("工单 ID"));
console.log("ERRORS:", errors.length ? errors.slice(0, 5) : "none");
await browser.close();
