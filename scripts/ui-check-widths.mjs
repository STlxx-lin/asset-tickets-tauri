// 三个验收尺寸：窗口不横溢出、表格内部可横滚、名称正文至少 180px。
import { assert, run, enterUser, eventually, fixture, insideViewport } from "./ui-regression.mjs";

const measure = (table) => {
  const rect = (el) => {
    const { x, y, width, height, right, bottom } = el.getBoundingClientRect();
    return { x, y, width, height, right, bottom };
  };
  let scroller = table.parentElement;
  while (scroller && !/auto|scroll/.test(getComputedStyle(scroller).overflowX)) scroller = scroller.parentElement;
  if (!scroller) throw new Error("工单表缺少内部横向滚动容器");
  const headers = [...table.querySelectorAll("thead th")];
  const nameIndex = headers.findIndex((cell) => cell.textContent.trim() === "名称");
  if (nameIndex < 0) throw new Error("工单表缺少名称列");
  const rows = [...table.querySelectorAll("[data-work-order-id]")];
  const names = rows.map((row) => {
    const cell = row.cells[nameIndex];
    const css = getComputedStyle(cell);
    return { id: row.dataset.workOrderId, text: cell.textContent,
      bodyWidth: cell.getBoundingClientRect().width - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight)
        - parseFloat(css.borderLeftWidth) - parseFloat(css.borderRightWidth) };
  });
  return { windowWidth: innerWidth, documentWidth: document.documentElement.scrollWidth,
    bodyWidth: document.body.scrollWidth, windowScrollX: scrollX, table: rect(table), scroller: rect(scroller),
    scrollLeft: scroller.scrollLeft, scrollWidth: scroller.scrollWidth, clientWidth: scroller.clientWidth,
    headers: headers.map((cell) => cell.textContent.trim()), lastHeader: rect(headers.at(-1)), names };
};

await run("ui-check-widths", async ({ open, shot }) => {
  for (const [width, height] of [[1100, 700], [1280, 800], [1400, 900]]) {
    const page = await open({ width, height });
    await enterUser(page, "采购");
    const table = page.locator('table[aria-label="工单列表"]');
    const state = await fixture(page);
    assert.deepEqual((await page.locator("[data-work-order-id]").evaluateAll((rows) => rows.map((row) => row.dataset.workOrderId))).sort(), [...state.visibleIds].sort(), "默认本月必须包含当月样本并排除上月/未来样本");
    const searchGroup = page.getByRole("group", { name: "搜索与分类筛选", exact: true });
    const datesGroup = page.getByRole("group", { name: "日期与筛选操作", exact: true });
    const searchBox = await insideViewport(searchGroup, page);
    const datesBox = await insideViewport(datesGroup, page);
    assert.ok(searchBox.x + searchBox.width <= datesBox.x + 1 || searchBox.y + searchBox.height <= datesBox.y + 1, "两组筛选控件应顺序排列或有序换行，不得重叠");
    // fieldset 的第一个孩子是 sr-only 的 <legend>（宽 1px），量的是给搜索框预留的那一格
    const searchWidth = await searchGroup.evaluate((group) => {
      const cell = [...group.children].find((el) => el.tagName !== "LEGEND");
      return cell.getBoundingClientRect().width;
    });
    assert.ok(searchWidth >= 131 && searchWidth <= 221, `搜索框预算应为 132–220px，实际 ${searchWidth}`);
    for (const label of ["搜索", "重置", "刷新"]) await insideViewport(datesGroup.getByRole("button", { name: label, exact: true }), page);

    const before = await table.evaluate(measure);
    assert.ok(before.documentWidth <= width + 1 && before.bodyWidth <= width + 1, `窗口横向溢出：${JSON.stringify(before)}`);
    assert.equal(before.windowScrollX, 0);
    assert.ok(before.table.width >= 999, "表格最小宽度应为 1000px");
    assert.ok(before.scrollWidth > before.clientWidth + 1, "三目标尺寸均应保留表格内部横滚，而非挤压业务列");
    assert.deepEqual(before.headers, ["ID", "产线", "型号", "名称", "发起人", "需求人", "美工进度", "剪辑进度"], "不得隐藏业务列");
    assert.equal(before.names.length, 20, "必须实际测量全部样本，不能空跑");
    assert.ok(before.names.every((name) => name.bodyWidth >= 180), `名称正文不足 180px：${JSON.stringify(before.names)}`);
    assert.ok(before.scroller.x >= 0 && before.scroller.right <= width + 1 && before.scroller.height > 50, "表格内部滚动区域应在窗口内");
    await shot(page, `${width}x${height}-left`);

    // 真正的鼠标横向滚轮，不通过修改 CSS 或 scrollLeft 伪造可滚动性。
    await page.mouse.move(before.scroller.x + before.scroller.width / 2, before.scroller.y + Math.min(before.scroller.height / 2, 80));
    await page.mouse.wheel(before.scrollWidth * 2, 0);
    await eventually(async () => {
      const after = await table.evaluate(measure);
      assert.ok(after.scrollLeft > 0, "内部表格必须实际发生横滚");
      assert.ok(after.lastHeader.right <= after.scroller.right + 1, "横滚后末列必须可达");
      assert.equal(after.windowScrollX, 0, "横滚只能发生在表格内部");
      assert.ok(after.documentWidth <= width + 1 && after.bodyWidth <= width + 1);
    }, `${width} 表格内部横滚`);
    await shot(page, `${width}x${height}-right`);
    console.log(`${width}x${height}: 名称正文最小 ${Math.min(...before.names.map((name) => name.bodyWidth))}px`);
  }
});
