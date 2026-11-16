// 登录页分支走查：多角色选择 / 未识别 IP / 管理员弹窗。
import { chromium } from "playwright";

const url = process.argv[2] ?? "http://localhost:1420/";
const out = "C:/Users/14147/AppData/Local/Temp/wms-cs1";

const bridgeSource = (known) => {
  const bootstrap = known
    ? {
        app_version: "v0.1.0",
        db_connected: true,
        db_error: null,
        local_ip: "192.168.0.107",
        roles: ["采购", "摄影", "美工", "剪辑", "运营", "销售", "视频后期审核", "美工后期审批"],
        departments: ["01标签机械", "02标签材料", "03软包装"],
        users: [
          {
            id: 2,
            ip: "192.168.0.107",
            name: "Jessie",
            role: "采购,摄影,美工,剪辑,运营,销售,视频后期审核,美工后期审批",
            department: "01标签机械,02标签材料,03软包装",
          },
        ],
        admin_configured: true,
        latest_version: null,
        db_name: "cs1",
        db_host: "192.168.0.54",
      }
    : {
        app_version: "v0.1.0",
        db_connected: false,
        db_error: "数据库未连接",
        local_ip: "10.0.0.88",
        roles: [],
        departments: [],
        users: [],
        admin_configured: true,
        latest_version: null,
        db_name: "cs1",
        db_host: "192.168.0.54",
      };
  return `(() => {
    const boot = ${JSON.stringify(bootstrap)};
    window.__TAURI_INTERNALS__ = {
      invoke(cmd) {
        const ok = (v) => Promise.resolve(v);
        if (cmd === "bootstrap") return ok(boot);
        if (cmd === "admin_login") return ok({ ok: true, error: null, token: 1 });
        if (cmd === "recent_logs" || cmd === "file_tasks") return ok([]);
        if (cmd === "nas_readonly_status") return ok(true);
        return ok(null);
      },
    };
  })();`;
};

const browser = await chromium.launch({ channel: "msedge" });

for (const [name, known] of [
  ["roles", true],
  ["unknown", false],
]) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.addInitScript(bridgeSource(known));
  await page.goto(url, { waitUntil: "networkidle" });
  await page.waitForTimeout(1200);

  const info = await page.evaluate(() => {
    const card = document.querySelector(".wms-login-brand")?.parentElement;
    const radios = document.querySelectorAll('[role="radio"]').length;
    const brand = document.querySelector(".wms-login-brand");
    return {
      cardHeight: card ? Math.round(card.getBoundingClientRect().height) : 0,
      brandVisible: brand ? getComputedStyle(brand).display !== "none" : false,
      radios,
      overflowing: card ? card.getBoundingClientRect().height > window.innerHeight - 40 : false,
    };
  });
  console.log(name, JSON.stringify(info));
  await page.screenshot({ path: `${out}/login-${name}.png` });
  await page.close();
}

await browser.close();
