#!/usr/bin/env node
// 一键质量门：把 OPTIMIZATION.md §六 的验证矩阵缩成一条命令。
//
// 存在意义：本仓库不是 git repo，没有 CI，所有门禁以前靠人记着挨个跑，
// 漏一项就等于没验证。这里把 8 项串起来，任何一步非零即整体失败 ——
// 将来 `git init` 之后，CI 只需要调 `npm run verify` 这一行。
//
//   node scripts/verify.mjs            # 全量（不含真库、perf、UI 回归）
//   node scripts/verify.mjs --fast     # 跳过 build / cargo test（只跑静态检查）
//   node scripts/verify.mjs --with-db  # 追加真库集成测试（起临时 MariaDB）
//   node scripts/verify.mjs --with-perf# 追加 UI 性能守卫（需先起 dev server）
//   node scripts/verify.mjs --with-ui  # 追加关键 UI 回归（自带离线 dev server）
//
// 每一步都打印耗时与结论，最后给一张汇总表。

import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DESKTOP = path.resolve(HERE, "..");
const SRC_TAURI = path.join(DESKTOP, "src-tauri");

const args = new Set(process.argv.slice(2));
const FAST = args.has("--fast");
const WITH_DB = args.has("--with-db");
const WITH_PERF = args.has("--with-perf");
const WITH_UI = args.has("--with-ui");

const results = [];

// Windows 上 .cmd/.exe 必须经 shell 才能 spawn（直接 spawn 抛 EINVAL），
// 而 desktop 路径含 `+`，命令串里要自己加引号。
function run(label, command, { cwd = DESKTOP, env = process.env, optional = false } = {}) {
  process.stdout.write(`\n▶ ${label}\n  $ ${command}\n`);
  const started = Date.now();
  const r = spawnSync(command, { cwd, env, stdio: "inherit", shell: true });
  const ms = Date.now() - started;
  const ok = r.status === 0;
  results.push({ label, ok, ms, optional, skipped: false });
  process.stdout.write(`  ${ok ? "✅" : "❌"} ${label} — ${(ms / 1000).toFixed(1)}s\n`);
  return ok;
}

function skip(label, why) {
  results.push({ label, ok: true, ms: 0, optional: true, skipped: true, why });
  process.stdout.write(`\n⏭ ${label} —— 跳过：${why}\n`);
}

// Rust 必须走仓库内的 1.90 包装脚本：本机 PATH 上的 1.88 会盖住 rustup 里的 1.90，
// 而 tauri 2 要 1.90+ 才能编。
const CARGO = `"${path.join(DESKTOP, "scripts", "cargo90.cmd")}"`;
const IT_DB_ENV = {
  ...process.env,
  DB_SWITCH: "db1",
  DB_HOST: "127.0.0.1",
  DB_PORT: "3316",
  DB1_PASSWORD: "it-app-pw",
  ADMIN_PASSWORD: "it-admin-pw",
  WMS_DB_IT: "1",
};

process.stdout.write(`\n===== 质量门开始（${FAST ? "快速模式" : "全量模式"}）=====\n`);

run("前端类型检查", "npx tsc --noEmit");
run("前端静态检查（Biome）", "npx biome lint --max-diagnostics=50");
if (FAST) {
  skip("前端构建", "--fast");
} else {
  run("前端构建", "npx vite build");
}
run("Rust 编译（全 target）", `${CARGO} check --all-targets`, { cwd: SRC_TAURI });
// clippy 走 cargo90.cmd（cargo.exe + clippy 子命令）。不要用 clippy90.cmd 之外的
// cargo-clippy.exe 直调形式：那个二进制不透传 `-- -W ...`，会退化成裸 cargo check
// 并假报 0 warning。
run("Rust clippy pedantic", `${CARGO} clippy --all-targets -- -D clippy::pedantic`, { cwd: SRC_TAURI });

if (FAST) {
  skip("Rust 测试", "--fast");
} else if (WITH_DB) {
  // 带真库时由 it-db 那一步统一跑完整 cargo test（覆盖面相同），不重复两遍。
  skip("Rust 全 target 测试", "交给下面的真库测试一并跑");
} else {
  // 默认不连真库：*_it 自行 skip，这里验证的是「编译通过 + 单元测试绿 + 优雅跳过」。
  run("Rust 全 target 测试", `${CARGO} test --all-targets -- --test-threads=1`, { cwd: SRC_TAURI });
}

if (WITH_DB) {
  // 起临时 MariaDB（127.0.0.1:3316，数据目录 desktop/.it-db），跑完自动关掉。
  run("真库集成测试", "node scripts/it-db.mjs", { env: IT_DB_ENV });
} else {
  skip("真库集成测试", "加 --with-db 启用，会起一个临时 MariaDB，不碰真实库");
}

if (WITH_PERF) {
  run(
    "UI 性能守卫",
    "node scripts/perf-guard.mjs",
    // PERF_BROWSER=bundle 用 playwright 自带 chromium，换机器也能跑
    { env: { ...process.env, PERF_BROWSER: process.env.PERF_BROWSER ?? "bundle" } },
  );
} else {
  skip("UI 性能守卫", "加 --with-perf 启用，需先 npx vite 起 dev server");
}

if (WITH_UI) {
  if (FAST) {
    skip("关键 UI 回归", "--fast");
  } else {
    // 自带离线 dev server（scripts/ui-verify.vite.config.mjs），不需要手动起服务
    run("关键 UI 回归（离线 8 脚本）", "node scripts/ui-verify.mjs");
  }
} else {
  skip("关键 UI 回归", "加 --with-ui 启用（离线 dev server + 8 个脚本）");
}

// ---- 汇总 ----
const failed = results.filter((r) => !r.ok);
const total = results.filter((r) => !r.skipped).length;
process.stdout.write("\n===== 汇总 =====\n");
for (const r of results) {
  const mark = r.skipped ? "⏭" : r.ok ? "✅" : "❌";
  const tail = r.skipped ? `跳过：${r.why}` : `${(r.ms / 1000).toFixed(1)}s`;
  process.stdout.write(`  ${mark} ${r.label} — ${tail}\n`);
}

if (failed.length > 0) {
  process.stdout.write(`\n❌ ${failed.length}/${total} 项失败\n`);
  process.exitCode = 1;
} else {
  process.stdout.write(`\n✅ ${total} 项全部通过\n`);
}
