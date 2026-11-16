// 真实行点击/右键 + 合成极限坐标；几何断言量真实外层，不替换业务 CSS。
import { assert, run, enterUser, enterAdmin, visible, gone, eventually, fixture, callsOf, insideViewport, frames } from "./ui-regression.mjs";

const rowById = (page, id) => page.locator(`[data-work-order-id="${id}"]`);
const menuOf = (page) => page.getByRole("menu", { name: "工单操作", exact: true });
const expectSelected = (page, id) => eventually(async () => {
  const selected = page.locator('[data-work-order-id][aria-selected="true"]');
  assert.equal(await selected.count(), 1, "仅选中一个工单");
  assert.equal(await selected.getAttribute("data-work-order-id"), id, "必须选中当前事件所在行");
}, "行选中");

async function edgeMenus(page, row, shot, prefix) {
  const { width, height } = page.viewportSize();
  // 表格行并不位于窗口四角；合成事件仅检验极限定位，前后另有真实鼠标右键。
  for (const [edge, clientX, clientY] of [["tl", 2, 2], ["tr", width - 2, 2], ["bl", 2, height - 2], ["br", width - 2, height - 2]]) {
    await row.dispatchEvent("contextmenu", { button: 2, clientX, clientY });
    await visible(menuOf(page));
    await eventually(() => insideViewport(page.locator("[data-context-menu]"), page), `${edge} 菜单边界避让`);
    await shot(page, `${prefix}-menu-${edge}`);
    await page.keyboard.press("Escape");
    await gone(menuOf(page));
  }
}

async function physicalDisabledClick(locator, page) {
  await visible(locator);
  assert.equal(await locator.isDisabled(), true, "写盘入口应 disabled/aria-disabled");
  await locator.scrollIntoViewIfNeeded();
  const box = await locator.boundingBox();
  assert.ok(box);
  // 使用真实鼠标，避免 Playwright 对 disabled 元素自动等待，也不绕过禁用状态。
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await frames(page);
}

await run("ui-check-interactions", async ({ open, shot }) => {
  for (const [width, height] of [[1100, 700], [1280, 800], [1400, 900]]) {
    const page = await open({ width, height });
    await enterUser(page, "采购");
    const state = await fixture(page);
    const [id, nextId] = state.visibleIds;
    const row = rowById(page, id);
    await row.locator("td").first().click();
    await expectSelected(page, id);
    assert.equal(await page.getByRole("dialog").count(), 0, "单击不能打开详情");
    await row.locator("td").first().dblclick();
    const drawer = page.getByRole("dialog", { name: "工单详情", exact: true });
    await visible(drawer);
    await eventually(async () => assert.ok((await drawer.innerText()).includes(state.orders.find((order) => order.id === id).name)), "详情应展示当前选中工单");
    const panel = drawer.locator("..");
    const initial = await eventually(async () => {
      const box = await insideViewport(panel, page);
      assert.ok(Math.abs(box.width - 400) <= 1, `默认抽屉外层应为 400px：${box.width}`);
      return box;
    }, "默认抽屉宽度");
    await shot(page, `${width}-drawer-400`);
    await drawer.getByRole("button", { name: "加宽", exact: true }).click();
    await eventually(async () => {
      const wide = await insideViewport(panel, page);
      assert.ok(Math.abs(wide.width - 600) <= 1 && wide.width - initial.width >= 199, `加宽后的真实外层应为 600px：${wide.width}`);
    }, "抽屉加宽");
    await shot(page, `${width}-drawer-600`);
    await drawer.getByRole("button", { name: "收起宽度", exact: true }).click();
    await eventually(async () => assert.ok(Math.abs((await panel.boundingBox()).width - 400) <= 1), "抽屉恢复宽度");
    await page.keyboard.press("Escape");
    await gone(drawer);

    await rowById(page, nextId).locator("td").first().click({ button: "right" });
    await visible(menuOf(page));
    await expectSelected(page, nextId);
    // 采购只建单、不参与办理链（PROCESS_ORDER_ROLES 不含采购），菜单因此不得出现「办理此工单」。
    for (const name of ["查看工单详情", "复制工单ID", "复制产品全称"]) await visible(menuOf(page).getByRole("menuitem", { name, exact: true }));
    assert.equal(await menuOf(page).getByRole("menuitem", { name: "办理此工单", exact: true }).count(), 0, "采购不得出现办理入口");
    assert.ok(await page.getByRole("button", { name: "创建新工单", exact: true }).isVisible(), "采购应能建单");
    await menuOf(page).getByRole("menuitem", { name: "查看工单详情", exact: true }).click();
    await visible(drawer);
    await eventually(async () => assert.equal((await callsOf(page, "work_order_detail")).at(-1).args.orderId, nextId), "右键详情必须使用新选中 ID");
    // 美工与剪辑是两条独立流水线，详情里必须分开展示各自状态，不能只给一个全局状态
    await eventually(async () => {
      const text = await drawer.innerText();
      assert.ok(text.includes("美工状态"), "详情缺少「美工状态」字段");
      assert.ok(text.includes("剪辑状态"), "详情缺少「剪辑状态」字段");
      assert.ok(text.includes("美工已完成") && text.includes("剪辑进行中"), "两条流水线的状态值都应展示");
    }, "详情分开展示美工 / 剪辑状态");
    await page.keyboard.press("Escape");
    await gone(drawer);
    await row.locator("td").first().click({ button: "right" });
    await visible(menuOf(page));
    await page.getByRole("group", { name: "搜索与分类筛选", exact: true }).getByLabel("搜索工单", { exact: true }).click();
    await gone(menuOf(page));
    await edgeMenus(page, row, shot, String(width));
    await page.locator('table[aria-label="工单列表"] thead th').first().click({ button: "right" });
    await frames(page);
    assert.equal(await menuOf(page).count(), 0, "表头右键不得沿用旧工单打开菜单");
    await row.focus();
    await page.keyboard.press("Shift+F10");
    await visible(menuOf(page));
    await page.keyboard.press("Escape");
    await gone(menuOf(page));
  }

  const admin = await open({ width: 1100, height: 700 }, { readonly: true });
  await enterAdmin(admin);
  const before = await fixture(admin);
  const id = before.visibleIds[0];
  const row = rowById(admin, id);
  await row.locator("td").first().click();
  for (const [toolbarName, menuName] of [["编辑", "编辑此工单"], ["删除工单", "删除工单"], ["清理视频源", "清理视频源"]]) {
    const toolbar = admin.getByRole("button", { name: toolbarName, exact: true });
    await physicalDisabledClick(toolbar, admin);
    const reason = await toolbar.getAttribute("title");
    assert.match(reason, /NAS 只读模式/);
    await row.locator("td").first().click({ button: "right" });
    const item = menuOf(admin).getByRole("menuitem", { name: menuName, exact: true });
    await visible(item);
    assert.ok((await item.innerText()).includes(reason), "工具栏与菜单须提供相同只读原因");
    await physicalDisabledClick(item, admin);
    await admin.keyboard.press("Escape");
    await gone(menuOf(admin));
    assert.equal(await admin.getByRole("dialog").count(), 0, "禁用动作不得打开写盘弹窗");
  }
  await edgeMenus(admin, row, shot, "admin-readonly-1100");
  for (const source of ["toolbar", "menu"]) {
    const count = (await callsOf(admin, "order_path_check")).length;
    if (source === "toolbar") await admin.getByRole("button", { name: "检查路径", exact: true }).click();
    else {
      await row.locator("td").first().click({ button: "right" });
      await menuOf(admin).getByRole("menuitem", { name: "路径与文件检查", exact: true }).click();
    }
    const dialog = admin.getByRole("dialog", { name: `路径检查 · ${id}`, exact: true });
    await visible(dialog);
    await visible(dialog.getByText("模拟只读路径", { exact: true }));
    await eventually(async () => assert.ok((await callsOf(admin, "order_path_check")).length > count), "路径检查必须真的发送模拟只读命令");
    await physicalDisabledClick(dialog.getByRole("button", { name: "删除", exact: true }), admin);
    await shot(admin, `readonly-paths-${source}`);
    await admin.keyboard.press("Escape");
    await gone(dialog);
  }
  const after = await fixture(admin);
  const readCommands = new Set(["bootstrap", "client_log", "version_gate", "admin_login", "work_orders", "recent_logs", "file_tasks", "nas_readonly_status", "order_path_check"]);
  assert.deepEqual(after.calls.filter((call) => !readCommands.has(call.cmd)), [], "只读场景不得发送写命令或写操作预览命令");
  assert.deepEqual(after.orders, before.orders, "只读操作不得改变模拟工单数据");

  // 只读场景必须用真能办理的角色：采购只建单、不参与办理链（后端 process_context 直接拒绝），
  // 摄影才是真实办理角色，且它的三个动作全部 needs_files，正好验证只读策略把动作挡住。
  const user = await open({ width: 1100, height: 700 }, { readonly: true, roles: ["摄影"] });
  await enterUser(user); // 只有「摄影」一个角色，登录页不显示角色单选组
  await rowById(user, (await fixture(user)).visibleIds[0]).locator("td").first().click({ button: "right" });
  await menuOf(user).getByRole("menuitem", { name: "办理此工单", exact: true }).click();
  const process = user.getByRole("dialog", { name: /^办理工单/ });
  await visible(process);
  await eventually(async () => assert.equal(await process.getByRole("button", { name: "执行", exact: true }).count(), 3), "摄影动作完整加载");
  for (const action of ["上传素材", "分发图片", "分发视频"]) {
    await physicalDisabledClick(process.locator("li").filter({ hasText: action }).getByRole("button", { name: "执行", exact: true }), user);
  }
  assert.deepEqual(await callsOf(user, "process_order"), [], "NAS 只读摄影动作不得发送办理写命令");
  await shot(user, "readonly-process-disabled");
  await process.getByRole("button", { name: "关闭", exact: true }).click();
  await gone(process);
});
