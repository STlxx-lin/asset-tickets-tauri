#!/usr/bin/env node
// 版本号四处必须一致，否则自动打包会打出「看起来是 A 版本、实际按 B 版本更新」的包。
//
// 四处：
//   package.json                      version            （CI 改产物文件名用）
//   src-tauri/tauri.conf.json         version            （更新检查按它比版本）
//   src-tauri/Cargo.toml  [package]   version            （二进制与安装包版本）
//   src-tauri/src/config.rs           APP_VERSION = "v…" （启动页与版本闸门显示）
//
// 用法：node scripts/check-version.mjs   （不一致时退出码 1）

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const DESKTOP = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function readJson(rel) {
  return JSON.parse(fs.readFileSync(path.join(DESKTOP, rel), "utf8"));
}

/** 只取 [package] 段里的 version：依赖表里也有 version，不能拿错。 */
function cargoVersion() {
  const text = fs.readFileSync(path.join(DESKTOP, "src-tauri/Cargo.toml"), "utf8");
  let inPackage = false;
  for (const line of text.split(/\r?\n/)) {
    const header = /^\s*\[([^\]]+)\]\s*$/.exec(line);
    if (header) {
      inPackage = header[1].trim() === "package";
      continue;
    }
    if (!inPackage) continue;
    const found = /^\s*version\s*=\s*"([^"]+)"/.exec(line);
    if (found) return found[1];
  }
  throw new Error("src-tauri/Cargo.toml 的 [package] 段里没有 version");
}

/** APP_VERSION 写成 "v2.2.0"，比对时去掉前导 v。 */
function appVersion() {
  const text = fs.readFileSync(path.join(DESKTOP, "src-tauri/src/config.rs"), "utf8");
  const found = /pub const APP_VERSION:\s*&str\s*=\s*"v?([^"]+)"/.exec(text);
  if (!found) throw new Error("src-tauri/src/config.rs 里找不到 APP_VERSION");
  return found[1];
}

const versions = [
  ["package.json", readJson("package.json").version],
  ["src-tauri/tauri.conf.json", readJson("src-tauri/tauri.conf.json").version],
  ["src-tauri/Cargo.toml [package]", cargoVersion()],
  ["src-tauri/src/config.rs APP_VERSION", appVersion()],
];

for (const [where, version] of versions) {
  console.log(`[version] ${where} = ${version}`);
}

const distinct = [...new Set(versions.map(([, version]) => version))];
if (distinct.length > 1) {
  console.error(
    `[version] 四处版本号不一致：${distinct.join(" / ")}。` +
      "发布新版本时四个文件要一起改（见 src-tauri/src/config.rs 的 APP_VERSION 注释）。",
  );
  process.exit(1);
}
console.log(`[version] 一致：${distinct[0]}`);
