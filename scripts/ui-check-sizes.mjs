// 表单尺寸走查：新建工单弹窗里各控件高度、字体、圆角是否一致。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购"],
  departments: ["01标签机械"],
  users: [
    { id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械" },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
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
    const orders = ${JSON.stringify(orders)};
    const dict = { project_types: ["标签机", "美工"], project_contents: ["单个包装", "展示海报"] };
    window.__TAURI_INTERNALS__ = {
      invoke(cmd) {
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

const report = await page.evaluate(() => {
  const dialog = document.querySelector('[role="dialog"]') ?? document.body;
  const FIELDS = [
    "工单 ID",
    "产线 / 部门",
    "型号",
    "名称",
    "发起人",
    "需求人",
    "项目类型",
    "项目内容",
  ];
  const controls = [];

  // 按 label 文字找到字段容器，再取其中带背景/边框的那层
  const labels = Array.from(dialog.querySelectorAll("label"));
  for (const label of labels) {
    const text = (label.textContent || "").trim();
    if (!FIELDS.includes(text)) continue;
    // TextField 容器（react-aria 生成 <div data-...>），向上找到含输入控件的最近块
    let holder = label.parentElement;
    for (let i = 0; i < 4 && holder; i += 1) {
      if (holder.querySelector('input, button, [role="combobox"], textarea')) break;
      holder = holder.parentElement;
    }
    if (!holder) continue;
    // 优先取真正的控件本体：输入框外框 / 下拉触发器按钮 / 文本域
    const isSelect = text === "产线 / 部门" || text === "项目类型" || text === "项目内容";
    let target = null;
    if (isSelect) {
      target = holder.querySelector("button");
    } else {
      // Input：<input> 只有文字行高；外框是父级里的 field 容器（高 32、带背景）
      const input = holder.querySelector("input, textarea");
      let node = input ? input.parentElement : null;
      let picked = null;
      for (let steps = 0; steps < 4 && node; steps += 1) {
        const r = node.getBoundingClientRect();
        const cs2 = getComputedStyle(node);
        const hasBg = cs2.backgroundColor !== "rgba(0, 0, 0, 0)";
        if (r.height >= 24 && r.height < 80 && hasBg) {
          picked = node;
          break;
        }
        node = node.parentElement;
      }
      target = picked ?? input;
    }
    if (!target) {
      target = holder.querySelector("input, [role='combobox'], textarea") ?? holder;
    }
    const box = target.getBoundingClientRect();
    const cs = getComputedStyle(target);
    const labelBox = label.getBoundingClientRect();
    controls.push({
      label: text,
      h: Math.round(box.height),
      top: Math.round(box.top),
      labelFont: getComputedStyle(label).fontSize,
      labelTop: Math.round(labelBox.top),
      radius: cs.borderRadius,
      border: cs.borderTopWidth,
    });
  }
  return controls;
});

console.log(
  "FIELD".padEnd(12),
  "H".padStart(4),
  "TOP".padStart(5),
  "LFONT".padStart(7),
  "RADIUS".padStart(8),
);
for (const c of report) {
  console.log(
    c.label.padEnd(12),
    String(c.h).padStart(4),
    String(c.top).padStart(5),
    c.labelFont.padStart(7),
    c.radius.padStart(8),
  );
}
const heights = [...new Set(report.map((c) => c.h))];
const fonts = [...new Set(report.map((c) => c.labelFont))];
console.log("distinctHeights =", JSON.stringify(heights));
console.log("distinctLabelFonts =", JSON.stringify(fonts));

await page.screenshot({ path: "C:/Users/14147/AppData/Local/Temp/wms-cs1/editor-sizes.png" });
await browser.close();
