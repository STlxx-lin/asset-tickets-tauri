// 管理员场景走查：11 个部门 + 8 个角色时，登录卡片是否溢窗、标签是否被撑宽。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const DEPTS = [
  "01标签机械",
  "02标签材料",
  "03软包装",
  "04塑料机械",
  "05纸容器机械",
  "06硬包机械",
  "07农用机械",
  "08包装机械",
  "09制药机械",
  "99客户访谈",
  "10塑料制品",
];

const boot = {
  app_version: "v0.1.0",
  db_connected: true,
  db_error: null,
  local_ip: "192.168.0.107",
  roles: ["采购", "摄影", "美工", "剪辑", "运营", "销售"],
  departments: DEPTS,
  users: [
    {
      id: 2,
      ip: "192.168.0.107",
      name: "管理员",
      role: "采购,摄影,美工,剪辑,运营,销售,视频后期审核,美工后期审批",
      department: DEPTS.join(","),
    },
  ],
  admin_configured: true,
  latest_version: null,
  db_name: "cs1",
  db_host: "192.168.0.54",
};

const browser = await chromium.launch({ channel: "msedge" });

for (const [w, h] of [
  [720, 560],
  [900, 700],
  [1280, 800],
  [1440, 900],
]) {
  const page = await browser.newPage({ viewport: { width: w, height: h } });
  await page.addInitScript(
    `(() => {
      const boot = ${JSON.stringify(boot)};
      window.__TAURI_INTERNALS__ = {
        invoke(cmd) {
          const ok = (v) => Promise.resolve(v);
          if (cmd === "bootstrap") return ok(boot);
          if (cmd === "recent_logs" || cmd === "file_tasks") return ok([]);
          if (cmd === "nas_readonly_status") return ok(true);
          return ok(null);
        },
      };
    })();`,
  );
  await page.goto(url, { waitUntil: "networkidle" });
  await page.waitForTimeout(1000);

  const info = await page.evaluate(() => {
    const brand = document.querySelector(".wms-login-brand");
    const card = brand ? brand.parentElement : document.querySelector("section")?.parentElement;
    const rect = card ? card.getBoundingClientRect() : null;
    const docEl = document.documentElement;
    const chips = Array.from(document.querySelectorAll("span.max-w-\\[132px\\]"));
    return {
      brand: brand ? getComputedStyle(brand).display : "-",
      cardW: rect ? Math.round(rect.width) : 0,
      cardH: rect ? Math.round(rect.height) : 0,
      left: rect ? Math.round(rect.left) : 0,
      right: rect ? Math.round(rect.right) : 0,
      viewW: window.innerWidth,
      viewH: window.innerHeight,
      hOverflow: docEl.scrollWidth - docEl.clientWidth,
      vOverflow: docEl.scrollHeight - docEl.clientHeight,
      chipW: chips.map((c) => Math.round(c.getBoundingClientRect().width)),
    };
  });

  console.log(
    `w=${String(w).padEnd(5)} h=${String(h).padEnd(4)} brand=${info.brand.padEnd(4)}`,
    `card=${info.cardW}x${info.cardH}`,
    `x=[${info.left},${info.right}]`,
    `hOverflow=${info.hOverflow}`,
    `vOverflow=${info.vOverflow}`,
    `chips=${JSON.stringify(info.chipW)}`,
  );
  await page.screenshot({ path: `${out}/admin-login-${w}.png` });
  await page.close();
}

await browser.close();
