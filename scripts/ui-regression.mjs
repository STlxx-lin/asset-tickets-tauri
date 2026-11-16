// new：四个既有回归入口的最小运行支持；只连接验证者已启动的本地 Vite。
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { resolve, join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { chromium } from "playwright";
import { installUiFixture } from "./ui-fixture.mjs";
export { assert };

export async function eventually(check, message, timeout = 10000) {
  const deadline = performance.now() + timeout;
  let last;
  do {
    try { return await check(); } catch (error) { last = error; }
    await new Promise((resolve) => setTimeout(resolve, 60));
  } while (performance.now() < deadline);
  throw new Error(`${message}: ${last?.message}`, { cause: last });
}
export const visible = async (locator) => {
  await locator.waitFor({ state: "visible" });
  assert.equal(await locator.count(), 1, "定位必须唯一");
};
export const gone = (locator) => locator.waitFor({ state: "hidden" });
export const fixture = (page) => page.evaluate(() => window.__WMS_UI_FIXTURE__.snapshot());
export const callsOf = async (page, cmd) => (await fixture(page)).calls.filter((call) => call.cmd === cmd);
export async function countRows(page, count) {
  await eventually(async () => assert.equal(await page.locator("[data-work-order-id]").count(), count), `工单行数应为 ${count}`);
}
export async function enterUser(page, role, count = 20) {
  if (role) await page.getByRole("radio", { name: role, exact: true }).check();
  await page.getByRole("button", { name: "确认进入", exact: true }).click();
  await visible(page.getByRole("button", { name: "仪表盘", exact: true }));
  await countRows(page, count);
}
export async function enterAdmin(page, count = 20) {
  await page.getByRole("button", { name: "管理员登录", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "管理员登录", exact: true });
  await dialog.getByLabel("管理员密码", { exact: true }).fill("demo");
  await dialog.getByRole("button", { name: "确定", exact: true }).click();
  await gone(dialog);
  await visible(page.getByRole("button", { name: "系统设置", exact: true }));
  await countRows(page, count);
}
// React Aria 将当前值放在触发器名称前面，字段标签在末尾。
export function selectTrigger(scope, label) {
  const escaped = label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return scope.getByRole("button", { name: new RegExp(`(?:^|\\s)${escaped}$`) });
}
export async function selectOption(page, scope, label, option) {
  await selectTrigger(scope, label).click();
  await page.getByRole("option", { name: option, exact: true }).click();
}
export async function frames(page) {
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
}
export async function insideViewport(locator, page) {
  const box = await locator.boundingBox();
  const viewport = page.viewportSize();
  assert.ok(box && box.width > 0 && box.height > 0, "目标必须有可见几何盒");
  assert.ok(box.x >= -1 && box.y >= -1 && box.x + box.width <= viewport.width + 1 && box.y + box.height <= viewport.height + 1,
    `目标超出窗口：${JSON.stringify({ box, viewport })}`);
  return box;
}

export async function run(name, check) {
  const { values, positionals } = parseArgs({ allowPositionals: true, options: {
    "base-url": { type: "string" }, "out-dir": { type: "string" }, channel: { type: "string" },
    headed: { type: "boolean", default: false }, help: { type: "boolean", short: "h" },
  } });
  if (values.help) {
    console.log(`用法：node desktop/scripts/${name}.mjs [baseURL] [产物目录] [--base-url URL] [--out-dir DIR] [--channel msedge|chrome|chromium] [--headed]\n只操作模拟数据，不启动服务器；错误退出码 1；默认固定模拟时钟 2030-06-15。`);
    return;
  }
  assert.ok(positionals.length <= 2, "仅接受 baseURL 和产物目录两个位置参数");
  const baseURL = new URL(values["base-url"] || positionals[0] || "http://127.0.0.1:1420/.mimosa/session-ui-20261108/index.html");
  assert.ok(["http:", "https:"].includes(baseURL.protocol) && ["localhost", "127.0.0.1", "[::1]"].includes(baseURL.hostname), "baseURL 必须为本地回环 HTTP(S) 地址");
  const outDir = resolve(values["out-dir"] || positionals[1] || fileURLToPath(new URL("../.mimosa/session-ui-20261108/artifacts", import.meta.url)));
  await mkdir(outDir, { recursive: true });
  let browser;
  const pages = [];
  const shot = async (page, label) => {
    await frames(page);
    await page.screenshot({ path: join(outDir, `${name}-${label}.png`), fullPage: false });
  };
  try {
    browser = await chromium.launch({ channel: values.channel === "chromium" ? undefined : values.channel || "msedge", headless: !values.headed });
    const open = async (viewport = { width: 1400, height: 900 }, options = {}) => {
      const context = await browser.newContext({ viewport, colorScheme: "dark", locale: "zh-CN", timezoneId: "Asia/Shanghai", reducedMotion: "reduce", serviceWorkers: "block" });
      const network = [];
      await context.route("**/*", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const local = url.origin === baseURL.origin;
        const staticPath = url.pathname === baseURL.pathname || url.pathname === "/" || url.pathname === "/index.html"
          || /^\/(?:src|components|styles|utils|hooks|scripts|node_modules|assets|brand)\//.test(url.pathname)
          || url.pathname.startsWith("/@") || url.pathname.startsWith("/.mimosa/session-ui-20261108/");
        if (local && staticPath && request.method() === "GET") return route.continue();
        network.push(`${request.method()} ${request.url()}`);
        return route.abort("blockedbyclient");
      });
      const page = await context.newPage();
      const errors = [];
      const consoles = [];
      page.on("pageerror", (error) => errors.push(String(error)));
      page.on("console", (message) => { if (message.type() === "error") consoles.push(message.text()); });
      page.setDefaultTimeout(10000);
      page.setDefaultNavigationTimeout(30000);
      pages.push({ page, errors, consoles, network });
      await page.addInitScript(installUiFixture, options);
      await page.goto(baseURL.href, { waitUntil: "domcontentloaded" });
      await visible(page.getByRole("button", { name: "管理员登录", exact: true }));
      assert.equal(await page.evaluate(() => window.__WMS_UI_FIXTURE__.simulated), true, "必须先注入离线假桥");
      return page;
    };
    await check({ open, shot });
    for (const { page, errors, consoles, network } of pages) {
      const state = await fixture(page);
      assert.deepEqual(errors, [], "页面未处理异常");
      assert.deepEqual(network, [], "出现非静态网络请求（已阻断）");
      assert.deepEqual(state.blocked, [], "页面尝试真实访问（已阻断）");
      assert.deepEqual(state.calls.filter((call) => call.unexpected), [], "出现未实现的假桥命令");
      const allowed = state.calls.filter((call) => call.cmd === "settings_save_user" && call.status === "rejected" && call.error.startsWith("[UI_FIXTURE] 模拟保存失败"));
      const expectedConsole = allowed.map((call) => `[invoke settings_save_user] ${call.error}`);
      assert.deepEqual([...consoles].sort(), expectedConsole.sort(), "控制台错误必须与预设模拟拒绝逐一对应");
      assert.deepEqual(state.calls.filter((call) => call.status === "rejected" && !allowed.some((item) => item.id === call.id)), [], "非预期命令失败");
      assert.deepEqual(state.pendingSaves, [], "不得遗留悬挂的模拟保存");
      await writeFile(join(outDir, `${name}-commands-${pages.findIndex((item) => item.page === page)}.json`), JSON.stringify({ state, errors, consoles, network }, null, 2));
      console.log(`${name}: ${state.calls.length} 次内存命令，0 次真实业务访问`);
    }
    console.log(`${name}: 所有断言完成；截图目录 ${outDir}`);
  } catch (error) {
    for (let i = 0; i < pages.length; i++) {
      await shot(pages[i].page, `failure-${i}`).catch(() => {});
      const { page, errors, consoles, network } = pages[i];
      const state = await fixture(page).catch(() => null);
      await writeFile(join(outDir, `${name}-failure-${i}.json`), JSON.stringify({ state, errors, consoles, network }, null, 2)).catch(() => {});
      console.error("失败时命令记录：", JSON.stringify(state));
    }
    console.error(error);
    process.exitCode = 1;
  } finally {
    await browser?.close();
  }
}
