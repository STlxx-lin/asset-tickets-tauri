// 补充检查：当前连的是生产库时，底部标签必须是红色「生产库」，弹窗默认停在生产库那一项，
// 且从生产库切回测试库不需要二次确认（确认只针对切到生产库）。
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://127.0.0.1:1421/scripts/ui-verify.html";
const out = process.argv[3] ?? "devlogs2/ui-verify";

const boot = {
  app_version: "v2.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购"],
  departments: ["01标签机械"],
  users: [{ id: 2, ip: "192.168.0.107", name: "Jessie", role: "采购", department: "01标签机械" }],
  admin_configured: true,
  latest_version: null,
  db_name: "mcs_by_takuya",
  db_host: "192.168.0.54",
  db_prod: true,
};

const targets = [
  {
    switch: "db2",
    name: "cs1",
    user: "cs1",
    label: "cs1（测试库）",
    prod: false,
    password_configured: true,
    active: false,
  },
  {
    switch: "db1",
    name: "mcs_by_takuya",
    user: "mcs_by_takuya",
    label: "mcs_by_takuya（生产库）",
    prod: true,
    password_configured: true,
    active: true,
  },
];

await mkdir(out, { recursive: true });

const browser = await chromium.launch({ channel: "msedge" });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.addInitScript(
    `(() => {
      const boot = ${JSON.stringify(boot)};
      const targets = ${JSON.stringify(targets)};
      window.__TAURI_INTERNALS__ = {
        invoke(cmd) {
          const ok = (v) => Promise.resolve(v);
          if (cmd === "bootstrap") return ok(boot);
          if (cmd === "db_targets") return ok(targets);
          return ok(null);
        },
      };
    })();`,
  );
  await page.goto(url, { waitUntil: "networkidle" });
  await page.waitForTimeout(900);

  // 1) 底部标记必须是「生产库」，且用的是警示色（不能和测试库一样是灰的）
  const badge = page.getByText(/^(测试库|生产库)$/).first();
  assert.equal(await badge.innerText(), "生产库", "当前是生产库时底部应标「生产库」");
  const style = await badge.evaluate((el) => ({
    className: el.className,
    color: getComputedStyle(el).color,
  }));
  assert.match(style.className, /text-error-primary/, `生产库标记应使用警示色，实际 ${style.className}`);

  // 2) 打开弹窗，默认选中应停在生产库那一项
  await page.getByRole("button", { name: "切换数据库" }).click();
  await page.waitForSelector('[role="radiogroup"]', { timeout: 10000 });
  await page.waitForTimeout(400);
  // React Aria 把选中态放在隐藏 input 上，label 只带 data-selected，这里直接读 input。
  const checked = await page.evaluate(() =>
    [...document.querySelectorAll('[role="radiogroup"] input[type="radio"]')].map((el) => el.checked),
  );
  assert.deepEqual(checked, [false, true], "弹窗默认选中应是当前生效的生产库");
  await page.screenshot({ path: `${out}/db-switch-prod-active.png` });

  // 3) 切回测试库不需要生产库确认，按钮直接可用
  await page.locator('[role="radiogroup"] label').nth(0).click();
  await page.waitForTimeout(300);
  assert.equal(
    await page.getByText(/正在切到生产库/).isVisible().catch(() => false),
    false,
    "目标不是生产库时不该出现生产库警告",
  );
  assert.equal(
    await page.getByRole("button", { name: "切换", exact: true }).isEnabled(),
    true,
    "从生产库切回测试库不需要二次确认",
  );
  await page.screenshot({ path: `${out}/db-switch-back-to-test.png` });

  console.log("db-prod-active: 警示标记 / 默认选中 / 切回测试库免确认 全部通过");
} finally {
  await browser.close();
}
