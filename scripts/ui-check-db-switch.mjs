// 切换数据库弹窗走查：库序与标签（测试库在前、生产库在后）、生产库二次确认、
// 底部当前库标记（生产/测试），以及切换成功后按钮与提示的状态。
//
// 桩掉 Tauri 桥，只走前端：不连库、不碰素材盘。断言失败直接抛错（退出码 1），
// 由 scripts/ui-verify.mjs 汇总成整体失败。
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://127.0.0.1:1421/scripts/ui-verify.html";
const out = process.argv[3] ?? "devlogs2/ui-verify";

const boot = (prod, active) => ({
  app_version: "v2.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购"],
  departments: ["01标签机械"],
  users: [{ id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械" }],
  admin_configured: true,
  latest_version: null,
  db_name: active,
  db_host: "192.168.0.54",
  db_prod: prod,
});

const targets = [
  {
    switch: "db2",
    name: "cs1",
    user: "cs1",
    label: "cs1（测试库）",
    prod: false,
    password_configured: true,
    active: true,
  },
  {
    switch: "db1",
    name: "mcs_by_takuya",
    user: "mcs_by_takuya",
    label: "mcs_by_takuya（生产库）",
    prod: true,
    password_configured: true,
    active: false,
  },
];

await mkdir(out, { recursive: true });

const browser = await chromium.launch({ channel: "msedge" });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.addInitScript(
    `(() => {
      const boot = ${JSON.stringify(boot(false, "cs1"))};
      const targets = ${JSON.stringify(targets)};
      window.__TAURI_INTERNALS__ = {
        invoke(cmd) {
          const ok = (v) => Promise.resolve(v);
          if (cmd === "bootstrap") return ok(boot);
          if (cmd === "db_targets") return ok(targets);
          if (cmd === "db_switch") return ok({ ok: true, message: "已切换到 mcs_by_takuya@192.168.0.54", db_name: "mcs_by_takuya", db_host: "192.168.0.54" });
          return ok(null);
        },
      };
    })();`,
  );
  await page.goto(url, { waitUntil: "networkidle" });
  await page.waitForTimeout(800);

  // 1) 底部库标记：当前是 cs1，必须标「测试库」
  const footBadge = page.getByText(/^(测试库|生产库)$/).first();
  assert.equal(await footBadge.innerText(), "测试库", "当前是测试库时底部应标「测试库」");

  // 2) 打开弹窗，读标签顺序：测试库在前、生产库在后
  await page.getByRole("button", { name: "切换数据库" }).click();
  await page.waitForSelector('[role="radiogroup"]', { timeout: 10000 });
  await page.waitForTimeout(400);

  const labels = await page.locator('[role="radiogroup"] label').allInnerTexts();
  assert.equal(labels.length, 2, "应列出两个可选库");
  assert.match(labels[0] ?? "", /测试库/, "第一个应是测试库（默认库）");
  assert.match(labels[1] ?? "", /生产库/, "第二个应是生产库");
  await page.screenshot({ path: `${out}/db-switch-open.png` });

  // 3) 默认停在当前库 → 按钮文案「当前已是该库」且禁用
  const sameBtn = page.getByRole("button", { name: "当前已是该库" });
  assert.equal(await sameBtn.isDisabled(), true, "默认选中当前库时切换按钮必须禁用");

  // 4) 选生产库 → 出现确认提示，切换按钮先禁用
  await page.locator('[role="radiogroup"] label').nth(1).click();
  await page.waitForTimeout(300);
  assert.equal(await page.getByText(/正在切到生产库/).isVisible(), true, "选生产库应出现数据警告");
  const guarded = page.getByRole("button", { name: "请先勾选确认" });
  assert.equal(await guarded.isDisabled(), true, "未勾选确认前切换按钮必须禁用");
  await page.screenshot({ path: `${out}/db-switch-prod-warning.png` });

  // 5) 勾选确认 → 按钮放开
  await page.getByText("我确认要操作生产库数据").click();
  await page.waitForTimeout(250);
  const armed = page.getByRole("button", { name: "切换", exact: true });
  assert.equal(await armed.isEnabled(), true, "勾选确认后切换按钮应可用");
  await page.screenshot({ path: `${out}/db-switch-prod-confirmed.png` });

  // 6) 点切换 → 走 db_switch，弹窗关闭并提示重新加载
  await armed.click();
  // 成功后会提示「…，正在重新加载…」并在 600ms 后自动刷新，所以要在刷新前取样。
  await page.waitForTimeout(200);
  assert.equal(await page.locator('[role="radiogroup"]').count(), 0, "切换成功后弹窗应关闭");
  assert.equal(
    await page.getByText(/已切换到 mcs_by_takuya/).isVisible(),
    true,
    "切换成功后应提示切到了哪个库",
  );
  await page.screenshot({ path: `${out}/db-switch-switched.png` });

  console.log("db-switch: 库序 / 生产库确认 / 切换反馈 全部通过");
} finally {
  await browser.close();
}
