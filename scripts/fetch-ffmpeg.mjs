#!/usr/bin/env node
// 构建前把 Windows ffmpeg 拉到 src-tauri/resources/ffmpeg/ffmpeg.exe。
//
// 为什么不在仓库里存这个文件：它 106 MB，公开仓库里既占 LFS 流量配额，
// 又让每次克隆都拖一个用不上的大件。改成构建时下载后，仓库只留 LICENSE.txt。
//
// 用法：
//   node scripts/fetch-ffmpeg.mjs
//   node scripts/fetch-ffmpeg.mjs --verify <ffmpeg.exe>   # 只校验已有文件，不下载
//
// 环境变量：
//   FFMPEG_URL      覆盖下载地址（国内镜像 / 内网 NAS 都可以，只要返回 zip）
//   FFMPEG_SHA256   期望的 ffmpeg.exe SHA-256；填了就严格校验，不符即失败
//
// 默认地址是 gyan.dev 的 essentials 构建（与原来打进安装包的是同一路构建）。
// 国内拉不动时把 FFMPEG_URL 指到自己的镜像即可，脚本本身不做任何镜像猜测。

import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { createReadStream, createWriteStream } from "node:fs";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

const DESKTOP = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const TARGET_DIR = path.join(DESKTOP, "src-tauri", "resources", "ffmpeg");
const TARGET = path.join(TARGET_DIR, "ffmpeg.exe");
const DEFAULT_URL = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const MIN_SIZE = 5 * 1024 * 1024;

const url = process.env.FFMPEG_URL?.trim() || DEFAULT_URL;
const expectedSha = process.env.FFMPEG_SHA256?.trim().toLowerCase() || null;

async function sha256Of(file) {
  const hash = createHash("sha256");
  await pipeline(createReadStream(file), hash);
  return hash.digest("hex");
}

async function alreadyThere() {
  try {
    const stat = await fs.stat(TARGET);
    if (stat.size < MIN_SIZE) return false;
    if (!expectedSha) return true;
    return (await sha256Of(TARGET)) === expectedSha;
  } catch {
    return false;
  }
}

async function download(target) {
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok || !res.body) {
    throw new Error(`下载失败：HTTP ${res.status} ${res.statusText}（${url}）`);
  }
  await pipeline(Readable.fromWeb(res.body), createWriteStream(target));
}

/** 解压 zip：Windows 用 PowerShell，其它平台用 unzip。 */
function extract(zip, dir) {
  const result =
    process.platform === "win32"
      ? spawnSync(
          "powershell",
          [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Expand-Archive -LiteralPath $env:WMS_ZIP -DestinationPath $env:WMS_DIR -Force",
          ],
          { env: { ...process.env, WMS_ZIP: zip, WMS_DIR: dir }, stdio: "inherit" },
        )
      : spawnSync("unzip", ["-o", "-q", zip, "-d", dir], { stdio: "inherit" });
  if (result.status !== 0) {
    throw new Error(`解压失败（退出码 ${result.status}）`);
  }
}

/** 在解压目录里找 bin/ffmpeg.exe。 */
async function findFfmpeg(dir) {
  const entries = await fs.readdir(dir, { withFileTypes: true });
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      const nested = await findFfmpeg(full);
      if (nested) return nested;
    } else if (entry.name.toLowerCase() === "ffmpeg.exe" && full.includes(`${path.sep}bin${path.sep}`)) {
      return full;
    }
  }
  return null;
}

/** 版本串在文件里的位置不固定（9.1 essentials 构建里在约 88 MiB 处），所以整文件流式扫。 */
const VERSION_MARKER = "ffmpeg version";

/**
 * 不执行二进制，只确认它是 Windows 可执行文件且带 ffmpeg 版本串（避免拉到一个 HTML 错误页）。
 *
 * 必须扫整个文件：版本串在 PE 的只读数据段里，位置随构建变化——只看文件头会把好文件判成坏的。
 */
async function looksLikeFfmpeg(file) {
  const handle = await fs.open(file, "r");
  try {
    const chunk = Buffer.alloc(1024 * 1024);
    let carry = "";
    let headerChecked = false;
    for (;;) {
      const { bytesRead } = await handle.read(chunk, 0, chunk.length, null);
      if (bytesRead === 0) return false;
      const buf = chunk.subarray(0, bytesRead);
      if (!headerChecked) {
        // PE 可执行文件以 "MZ" 开头；不是就说明下到了错误页
        if (buf.length < 2 || buf[0] !== 0x4d || buf[1] !== 0x5a) return false;
        headerChecked = true;
      }
      const hay = carry + buf.toString("latin1").toLowerCase();
      if (hay.includes(VERSION_MARKER)) return true;
      // 留一段重叠，避免标记正好被块边界切开
      carry = hay.slice(-(VERSION_MARKER.length - 1));
    }
  } finally {
    await handle.close();
  }
}

async function main() {
  // --verify <文件>：只校验已有文件，不下载。CI 之外想确认手头的 ffmpeg.exe 是不是对的时用。
  const verifyIndex = process.argv.indexOf("--verify");
  if (verifyIndex !== -1) {
    const file = process.argv[verifyIndex + 1];
    if (!file) throw new Error("用法：node scripts/fetch-ffmpeg.mjs --verify <ffmpeg.exe>");
    const ok = await looksLikeFfmpeg(path.resolve(file));
    console.log(`[ffmpeg] ${ok ? "通过" : "不通过"}：${file}`);
    if (!ok) process.exitCode = 1;
    return;
  }

  // 只有 Windows 打包会带 ffmpeg.exe（tauri.windows.conf.json 的 resources），macOS 走系统 ffmpeg。
  if (process.platform !== "win32") {
    console.log("[ffmpeg] 非 Windows 平台不需要 ffmpeg.exe，跳过");
    return;
  }
  if (await alreadyThere()) {
    console.log(`[ffmpeg] 已存在，跳过下载：${TARGET}`);
    return;
  }

  const work = await fs.mkdtemp(path.join(os.tmpdir(), "wms-ffmpeg-"));
  try {
    const zip = path.join(work, "ffmpeg.zip");
    console.log(`[ffmpeg] 下载 ${url}`);
    await download(zip);

    const unpacked = path.join(work, "unpacked");
    await fs.mkdir(unpacked, { recursive: true });
    extract(zip, unpacked);

    const found = await findFfmpeg(unpacked);
    if (!found) throw new Error("压缩包里没有 bin/ffmpeg.exe");
    if (!(await looksLikeFfmpeg(found))) throw new Error("下载到的文件不是 ffmpeg 可执行文件");

    await fs.mkdir(TARGET_DIR, { recursive: true });
    await fs.copyFile(found, TARGET);

    const stat = await fs.stat(TARGET);
    if (stat.size < MIN_SIZE) throw new Error(`ffmpeg.exe 体积异常（${stat.size} 字节）`);
    if (expectedSha) {
      const actual = await sha256Of(TARGET);
      if (actual !== expectedSha) {
        throw new Error(`SHA-256 不符：期望 ${expectedSha}，实际 ${actual}`);
      }
    }
    console.log(`[ffmpeg] 就绪：${TARGET}（${(stat.size / 1024 / 1024).toFixed(1)} MiB）`);
  } finally {
    await fs.rm(work, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(`[ffmpeg] ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
