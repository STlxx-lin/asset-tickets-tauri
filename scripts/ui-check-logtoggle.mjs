// 同一个页面跨越 1365/1366 断点，窄屏开关不得污染宽屏持久化偏好。
import { assert, run, enterUser, eventually, insideViewport } from "./ui-regression.mjs";

await run("ui-check-logtoggle", async ({ open, shot }) => {
  const page = await open({ width: 1400, height: 900 });
  await enterUser(page, "采购");
  const grid = page.locator(".wms-dash-grid");
  const rail = page.locator(".wms-log-rail");
  const expectState = async (shown, collapsed, stored) => {
    await eventually(async () => {
      assert.equal(await grid.getAttribute("data-log-shown"), String(shown));
      assert.equal(await grid.getAttribute("data-log-collapsed"), String(collapsed));
      assert.equal(await rail.isVisible(), shown, "必须检查真实侧栏可见性，而非仅检查状态属性");
      assert.equal(await page.evaluate(() => localStorage.getItem("wms.dashboard.logCollapsed")), stored, "窄屏操作不得更改宽屏偏好");
    }, "日志栏状态");
    if (shown) {
      await insideViewport(rail, page);
      assert.ok(await rail.locator("li").count() > 0, "可见侧栏必须有模拟日志");
      assert.equal(await page.getByRole("button", { name: "收起操作记录", exact: true }).getAttribute("aria-expanded"), "true");
    } else {
      const toggle = page.getByRole("button", { name: "操作记录", exact: true });
      await insideViewport(toggle, page);
      assert.equal(await toggle.getAttribute("aria-expanded"), "false");
    }
  };

  await expectState(true, false, null);
  await shot(page, "wide-default");
  await page.getByRole("button", { name: "收起操作记录", exact: true }).click();
  await expectState(false, true, "1");
  await shot(page, "wide-collapsed");
  await page.setViewportSize({ width: 1365, height: 800 });
  await expectState(false, true, "1");
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.getByRole("button", { name: "操作记录", exact: true }).click();
  await expectState(true, true, "1");
  assert.equal(await page.getByRole("button", { name: "收起记录", exact: true }).getAttribute("aria-expanded"), "true");
  await shot(page, "narrow-open-with-wide-collapsed");
  await page.setViewportSize({ width: 1366, height: 800 });
  await expectState(false, true, "1");
  await page.setViewportSize({ width: 1400, height: 900 });
  await expectState(false, true, "1");
  await shot(page, "wide-preference-preserved");

  // 反向偏好也验证：宽屏展开后，窄屏收放不能将其持久化为收起。
  await page.getByRole("button", { name: "操作记录", exact: true }).click();
  await expectState(true, false, "0");
  await page.setViewportSize({ width: 1100, height: 700 });
  await expectState(false, false, "0");
  await page.getByRole("button", { name: "操作记录", exact: true }).click();
  await expectState(true, false, "0");
  await shot(page, "1100-narrow-open");
  await page.getByRole("button", { name: "收起记录", exact: true }).click();
  await expectState(false, false, "0");
  await page.setViewportSize({ width: 1400, height: 900 });
  await expectState(true, false, "0");
  await shot(page, "wide-open-preference-preserved");
});
