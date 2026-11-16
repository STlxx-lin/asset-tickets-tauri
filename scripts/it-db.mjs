#!/usr/bin/env node
// 真库集成测试：起一个一次性的本地 MariaDB，跑完 5 个 *_it 测试再关掉。
//
// 为什么要有这个脚本：`tests/*_it.rs` 默认跳过，需要 WMS_DB_IT=1 + 一个带真实
// 表结构的 MySQL。以前只能靠开发机上的内网库，导致「红转绿」永远验证不了。
// 这里把「真库」变成一条命令能复现的东西：
//
//   1. 首次运行下载便携版 MariaDB（~90 MB，缓存到 .it-db/cache，只下一次）；
//   2. 建一个临时 datadir（.it-db/data），用随机空闲端口起服务；
//   3. 建库 → 跑 migrations/000..004 → 灌 it-seed.sql（最小夹具）；
//   4. 以 WMS_DB_IT=1 跑 `cargo test --all-targets`（cargo 走仓库内 1.90 包装脚本）；
//   5. 结束时停掉服务（数据目录保留，下次直接复用）。
//
// 全程只碰 127.0.0.1 上的临时实例，不读 .env 里的真实地址，也不写任何真实库。
//
// 加 `--accept` 跑验收工单（tests/accept_it.rs）：把 WMS_VOLUMES 指向 desktop/.accept-vol，
// 让「建单 → 改名迁移 → 路径检查 → 清理视频源 → 删除工单」整条破坏性链路
// 落在临时目录里，真实共享盘一个字节都不碰。
//   node scripts/it-db.mjs --accept

import { spawn, spawnSync } from "node:child_process";
import { createConnection } from "node:net";
import fs from "node:fs";
import fsp from "node:fs/promises";
import https from "node:https";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DESKTOP = path.resolve(HERE, "..");
const SRC_TAURI = path.join(DESKTOP, "src-tauri");
const MIGRATIONS = path.resolve(DESKTOP, "..", "migrations");

const MARIA_VER = process.env.IT_MARIA_VER || "11.4.5";
const MARIA_DIR = `mariadb-${MARIA_VER}-winx64`;
const ROOT_PW = "it-root-pw";
const APP_PW = "it-app-pw";
const DB_NAME = "mcs_by_takuya";
const PORT = Number(process.env.IT_DB_PORT || 3316);

const WORK = path.join(DESKTOP, ".it-db");
const CACHE = path.join(WORK, "cache");
const ZIP = path.join(CACHE, `${MARIA_DIR}.zip`);
const DIST = path.join(WORK, MARIA_DIR);
const DATADIR = path.join(WORK, "data");
const ACCEPT_VOL = path.join(DESKTOP, ".accept-vol");

const BIN = {
  install: path.join(DIST, "bin", "mariadb-install-db.exe"),
  server: path.join(DIST, "bin", "mariadbd.exe"),
  client: path.join(DIST, "bin", "mariadb.exe"),
};

let child = null;

function log(msg) {
  process.stdout.write(`${msg}\n`);
}

function fail(msg) {
  process.stderr.write(`\n[it-db] ${msg}\n`);
  process.exitCode = 1;
}

function download(url, file) {
  log(`[it-db] 下载 ${url}`);
  return new Promise((resolve, reject) => {
    https
      .get(url, (res) => {
        if (res.statusCode === 301 || res.statusCode === 302) {
          download(res.headers.location, file).then(resolve, reject);
          return;
        }
        if (res.statusCode !== 200) {
          reject(new Error(`HTTP ${res.statusCode}`));
          return;
        }
        const tmp = `${file}.part`;
        const out = fs.createWriteStream(tmp);
        res.pipe(out);
        out.on("finish", () => {
          out.close(() => {
            fs.renameSync(tmp, file);
            resolve();
          });
        });
        out.on("error", reject);
      })
      .on("error", reject);
  });
}

async function ensureBinaries() {
  if (fs.existsSync(BIN.server)) {
    log(`[it-db] 复用已解压的 ${MARIA_DIR}`);
    return;
  }
  await fsp.mkdir(CACHE, { recursive: true });
  if (!fs.existsSync(ZIP)) {
    const url =
      process.env.IT_MARIA_ZIP ||
      `https://archive.mariadb.org/${MARIA_DIR}/winx64-packages/${MARIA_DIR}.zip`;
    await download(url, ZIP);
  }
  log(`[it-db] 解压 ${path.basename(ZIP)}`);
  // Windows 10+ 自带 bsdtar，能直接解 zip；失败则退回 PowerShell。
  const tar = spawnSync("tar.exe", ["-xf", ZIP, "-C", WORK], { stdio: "inherit" });
  if (tar.status !== 0) {
    spawnSync(
      "powershell.exe",
      ["-NoProfile", "-Command", `Expand-Archive -Force -LiteralPath '${ZIP}' -DestinationPath '${WORK}'`],
      { stdio: "inherit" },
    );
  }
  if (!fs.existsSync(BIN.server)) throw new Error(`解压后找不到 ${BIN.server}`);
}

function initDatadir() {
  if (fs.existsSync(path.join(DATADIR, "mysql")) ) {
    log("[it-db] 复用已初始化的 datadir");
    return;
  }
  log("[it-db] 初始化 datadir");
  const r = spawnSync(
    BIN.install,
    ["--datadir", DATADIR, "--password", ROOT_PW, "--port", String(PORT)],
    { stdio: "inherit" },
  );
  if (r.status !== 0) throw new Error("mariadb-install-db 失败");
}

function portOpen(port, timeoutMs = 800) {
  return new Promise((resolve) => {
    const socket = createConnection({ host: "127.0.0.1", port });
    const done = (ok) => {
      socket.destroy();
      resolve(ok);
    };
    socket.setTimeout(timeoutMs, () => done(false));
    socket.once("connect", () => done(true));
    socket.once("error", () => done(false));
  });
}

async function waitForServer(seconds = 120) {
  const deadline = Date.now() + seconds * 1000;
  while (Date.now() < deadline) {
    if (await portOpen(PORT)) return;
    await new Promise((r) => setTimeout(r, 500));
  }
  throw new Error(`MariaDB 在 ${seconds}s 内没有监听 ${PORT}`);
}

async function startServer() {
  log(`[it-db] 启动 MariaDB :${PORT}`);
  child = spawn(
    BIN.server,
    [
      `--datadir=${DATADIR}`,
      `--port=${PORT}`,
      "--bind-address=127.0.0.1",
      "--console",
      "--skip-name-resolve",
    ],
    { stdio: ["ignore", "pipe", "pipe"] },
  );
  child.stdout.on("data", () => {});
  child.stderr.on("data", () => {});
  child.on("exit", (code) => {
    if (code !== 0 && code !== null) log(`[it-db] mariadbd 退出码 ${code}`);
  });
  await waitForServer();
}

function sql(sqlText, { db = null, user = "root", pw = ROOT_PW, quiet = true } = {}) {
  const args = [];
  if (db) args.push(db);
  args.push("-u", user, `-p${pw}`, "-P", String(PORT), "-h", "127.0.0.1", "--skip-ssl", "-e", sqlText);
  const r = spawnSync(BIN.client, args, { encoding: "utf8" });
  if (r.status !== 0) {
    throw new Error(`SQL 失败: ${sqlText.slice(0, 80)}\n${r.stderr || r.stdout}`);
  }
  if (!quiet && r.stdout) log(r.stdout.trim());
  return r.stdout;
}

function sqlFile(file) {
  if (!fs.existsSync(file)) throw new Error(`缺少文件 ${file}`);
  const args = ["-u", "root", `-p${ROOT_PW}`, "-P", String(PORT), "-h", "127.0.0.1", "--skip-ssl", DB_NAME];
  const text = fs.readFileSync(file, "utf8");
  const r = spawnSync(BIN.client, args, { input: text, encoding: "utf8" });
  if (r.status !== 0) {
    throw new Error(`执行 ${path.basename(file)} 失败\n${r.stderr || r.stdout}`);
  }
  log(`[it-db] 已执行 ${path.basename(file)}`);
}

async function stopServer() {
  if (!child) return;
  log("[it-db] 停止 MariaDB");
  const pid = child.pid;
  child = null;
  spawnSync("taskkill.exe", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    if (!(await portOpen(PORT))) return;
    await new Promise((r) => setTimeout(r, 300));
  }
}

function runTests({ accept = false } = {}) {
  const target = accept
    ? "cargo test --test accept_it -- --test-threads=1 --nocapture"
    : "cargo test --all-targets -- --test-threads=1";
  log(`[it-db] 跑 ${target}（WMS_DB_IT=1）`);
  // cargo 必须走仓库内的 1.90 包装脚本：本机 PATH 上的 1.88 会盖住 rustup。
  const wrapper = path.join(DESKTOP, "scripts", "cargo90.cmd");
  const env = {
    ...process.env,
    DB_SWITCH: "db1",
    DB_HOST: "127.0.0.1",
    DB_PORT: String(PORT),
    DB1_PASSWORD: APP_PW,
    ADMIN_PASSWORD: "it-admin-pw",
    WMS_DB_IT: "1",
  };
  // 验收工单只在临时盘根上跑；没给 --accept 就绝不设置 WMS_VOLUMES，
  // 免得有人误以为默认就在临时目录里。
  if (accept) {
    env.WMS_VOLUMES = ACCEPT_VOL;
    // 双保险：accept_it 只在 WMS_ACCEPT=1 时才真跑，普通 --with-db 不会误入。
    env.WMS_ACCEPT = "1";
    // 只读策略（nas_policy）在命令层拦写盘，admin_order 这一层不检查它；
    // 这里仍然显式置 0，避免将来把验收测试往命令层挪时被默认只读悄悄拦掉。
    env.WMS_NAS_READONLY = "0";
  }
  // Node 在 Windows 上不能直接 spawn .cmd（EINVAL），必须交给 shell。
  // 路径里有 `+`（pyproj+Tauri2），所以要自己加引号。
  const r = spawnSync(`"${wrapper}" ${target.slice("cargo ".length)}`, {
    cwd: SRC_TAURI,
    env,
    stdio: "inherit",
    shell: true,
  });
  return r.status ?? 1;
}

async function main({ accept = false } = {}) {
  if (accept) {
    // 每次验收都从干净的临时盘根开始，避免上一轮的残留让断言假通过。
    await fsp.rm(ACCEPT_VOL, { recursive: true, force: true });
    await fsp.mkdir(ACCEPT_VOL, { recursive: true });
    log(`[it-db] 验收盘根 ${ACCEPT_VOL}`);
  }
  await ensureBinaries();
  initDatadir();
  await startServer();

  sql(`DROP DATABASE IF EXISTS ${DB_NAME}; CREATE DATABASE ${DB_NAME} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;`);
  sql(
    `CREATE USER IF NOT EXISTS '${DB_NAME}'@'%' IDENTIFIED BY '${APP_PW}';` +
      `GRANT ALL PRIVILEGES ON ${DB_NAME}.* TO '${DB_NAME}'@'%'; FLUSH PRIVILEGES;`,
  );
  log("[it-db] 建库与账号完成");

  for (const name of ["000_baseline_schema.sql", "001_audit_log.sql", "002_status_history_and_version_lock.sql", "003_status_history_trigger.sql", "004_edit_product_path_field.sql"]) {
    // 001 在桌面端 migrations 下，其余在根 migrations 下。
    const candidates = [path.join(MIGRATIONS, name), path.join(SRC_TAURI, "migrations", name)];
    const file = candidates.find((c) => fs.existsSync(c));
    if (!file) continue;
    if (name === "003_status_history_trigger.sql") {
      // 这个文件和 002 里的触发器完全重复，而且没有 DELIMITER 包裹（只能在
      // Navicat 那种能整段提交的客户端里手动跑）。002 已经建好
      // trg_wo_status_history，临时库跳过它即可。
      log("[it-db] 跳过 003（002 已建同名触发器）");
      continue;
    }
    if (name === "002_status_history_and_version_lock.sql") {
      // 基线 dump 是生产库更早的快照，没有 logs.order_id；而 002 直接在
      // (order_id, timestamp) 上建索引。生产库里这列早就在了（应用自己写过），
      // 所以临时库要补上，否则 002 会报 "Key column 'order_id' doesn't exist"。
      sql(
        `SET @n := (SELECT COUNT(*) FROM INFORMATION_SCHEMA.COLUMNS ` +
          `WHERE TABLE_SCHEMA='${DB_NAME}' AND TABLE_NAME='mcs_by_takuya_logs' AND COLUMN_NAME='order_id');` +
          `SET @s := IF(@n > 0, 'SELECT 1', ` +
          `'ALTER TABLE mcs_by_takuya_logs ADD COLUMN order_id VARCHAR(20) NULL DEFAULT NULL AFTER id');` +
          `PREPARE st FROM @s; EXECUTE st; DEALLOCATE PREPARE st;`,
        { db: DB_NAME },
      );
      log("[it-db] 补齐 logs.order_id（基线快照缺列）");
    }
    sqlFile(file);
  }
  sqlFile(path.join(HERE, "it-seed.sql"));

  const code = runTests({ accept });
  if (code === 0) {
    log(accept ? "\n[it-db] 验收工单全部通过 ✅" : "\n[it-db] 集成测试全部通过 ✅");
  }
  return code;
}

process.on("SIGINT", async () => {
  await stopServer();
  process.exit(130);
});

const ACCEPT_FLAG = process.argv.includes("--accept");

main({ accept: ACCEPT_FLAG })
  .then(async (code) => {
    await stopServer();
    process.exitCode = code;
  })
  .catch(async (err) => {
    fail(err.message);
    await stopServer();
    process.exitCode = 1;
  });
