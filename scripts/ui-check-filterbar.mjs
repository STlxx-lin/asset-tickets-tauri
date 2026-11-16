// 校验筛选栏是否单行：检查各控件 top 值是否一致。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";

const bridge = () => {
  const orders = Array.from({ length: 8 }, (_, i) => ({
    id: String(2611061400 + i),
    department: "01标签机械",
    model: `A${i}`,
    name: `热敏标签纸 ${i}`,
    creator: "Jessie",
    requester: "Grace",
    status: "拍摄中",
    art_status: null,
    created_at: "2026-11-06 10:00:00",
    art_progress: "美工已完成",
    edit_progress: "剪辑进行中",
  }));
  window.__TAURI_INTERNALS__ = {
    invoke(cmd) {
      const ok = (v) => Promise.resolve(v);
      if (cmd === "bootstrap") {
        return ok({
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
        });
      }
      if (cmd === "work_orders") return ok(orders);
      if (cmd === "recent_logs") return ok([]);
      if (cmd === "file_tasks") return ok([]);
      if (cmd === "nas_readonly_status") return ok(true);
      return ok(null);
    },
  };
};

const browser = await chromium.launch({ channel: "msedge" });
for (const width of [1280, 1366, 1440, 1600, 1920]) {
  const page = await browser.newPage({ viewport: { width, height: 900 } });
  await page.addInitScript(bridge);
  await page.goto(url, { waitUntil: "networkidle" });
  await page.getByRole("button", { name: "确认进入" }).click();
  await page.waitForSelector("tbody tr", { timeout: 15000 });
  await page.waitForTimeout(500);

  const result = await page.evaluate(() => {
    // 筛选栏 = 包含「全部产线」下拉的那个圆角容器
    const node = Array.from(document.querySelectorAll("div")).find(
      (el) =>
        el.className.includes("rounded-xl") &&
        el.className.includes("flex-wrap") &&
        (el.textContent || "").includes("全部产线"),
    );
    const kids = node
      ? Array.from(node.children).filter((el) => el.getBoundingClientRect().width > 0)
      : [];
    // 同行判断：左边界相同即为同一列位置；行数 = 不同列位置里最小 top 的分组数
    const groups = new Map();
    for (const el of kids) {
      const r = el.getBoundingClientRect();
      const key = Math.round(r.left);
      const top = Math.round(r.top);
      if (!groups.has(key) || top < groups.get(key)) groups.set(key, top);
    }
    const rowTops = new Set(groups.values());
    const tops = rowTops;
    const scroller = document.querySelector("main table")?.parentElement;
    return {
      foundBar: Boolean(node),
      visibleKids: kids.length,
      distinctRows: tops.size,
      overflowX: scroller ? scroller.scrollWidth - scroller.clientWidth : -1,
    };
  });
  console.log(
    `width=${String(width).padEnd(5)}`,
    `| bar=${result.foundBar}`,
    `| filterRows=${result.distinctRows}`,
    `| overflowX=${result.overflowX}`,
  );
  await page.close();
}
await browser.close();
