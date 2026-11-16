// 新建工单弹窗走查：项目类型 / 项目内容是否为下拉选择且选项来自字典。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购"],
  departments: ["01标签机械", "02标签材料"],
  users: [
    { id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械,02标签材料" },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const dict = {
  project_types: ["标签机", "美工", "美工外包厂"],
  project_contents: ["单个包装", "智能贴纸工艺服", "标签机", "海绵加水印", "展示海报"],
};

const orders = [
  {
    id: "2611061400",
    department: "01标签机械",
    model: "A0",
    name: "测试",
    creator: "Jessie",
    requester: "Grace",
    status: "拍摄中",
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    art_progress: "美工已完成",
    edit_progress: "剪辑进行中",
  },
];

const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1424, height: 860 } });
await page.addInitScript(
  `(() => {
    const boot = ${JSON.stringify(boot)};
    const dict = ${JSON.stringify(dict)};
    const orders = ${JSON.stringify(orders)};
    window.__TAURI_INTERNALS__ = {
      invoke(cmd, args) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "work_orders") return ok(orders);
        if (cmd === "order_dictionaries") return ok(dict);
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

await page.getByRole("button", { name: /创建新工单/ }).click();
await page.waitForTimeout(900);

// 项目类型下拉是否可选
const typeTrigger = page.getByLabel("项目类型").or(page.locator('[aria-label="项目类型"]')).first();
const hasTypeTrigger = await typeTrigger.count();
let typeOptions = [];
if (hasTypeTrigger) {
  await typeTrigger.click();
  await page.waitForTimeout(500);
  typeOptions = await page.locator('[role="option"]').allInnerTexts();
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
}

const contentTrigger = page.locator('[aria-label="项目内容"]').first();
let contentOptions = [];
if (await contentTrigger.count()) {
  await contentTrigger.click();
  await page.waitForTimeout(500);
  contentOptions = await page.locator('[role="option"]').allInnerTexts();
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
}

// 是否还残留自由文本输入框（旧实现是 <Input placeholder="选填">）
const strayInputs = await page.evaluate(() => {
  const dialog = document.querySelector('[role="dialog"]') ?? document.body;
  return Array.from(dialog.querySelectorAll("input")).filter(
    (el) => el.value === "" && el.placeholder === "选填",
  ).length;
});

console.log("typeTriggerFound =", hasTypeTrigger);
console.log("typeOptions      =", JSON.stringify(typeOptions));
console.log("contentOptions   =", JSON.stringify(contentOptions));
console.log("strayTextInputs  =", strayInputs);

await page.screenshot({ path: `${out}/order-editor.png` });
await browser.close();
