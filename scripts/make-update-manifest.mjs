#!/usr/bin/env node
// 用打包产物生成 Tauri 更新 manifest：latest.json（官方地址）+ latest.cn.json（国内镜像地址）。
//
// 为什么要两份：客户端按「镜像 → 官方」顺序试端点。镜像版 manifest 里安装包地址也带镜像前缀，
// 这样国内更新时 manifest 和安装包都不走 GitHub 直连；镜像挂了退到官方 manifest 仍然能更新。
//
// 用法：
//   node scripts/make-update-manifest.mjs --dir dist-artifacts --tag v2.2.0 --version 2.2.0
//
// 可选：
//   --notes "更新说明"        缺省用环境变量 RELEASE_NOTES，再缺省就写版本号
//   --repo owner/name         缺省取 package.json 的 repository
//   --mirror https://.../     缺省 https://gh-proxy.com/
//   --out dist-artifacts      缺省写回 --dir
//
// 约定：安装包与同名 .sig 必须成对出现，缺签名直接失败——
// 发布一个验不过签的 manifest 比不发布更糟（客户端会一直提示更新失败）。

import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const DESKTOP = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function arg(name, fallback = null) {
  const index = process.argv.indexOf(`--${name}`);
  if (index === -1 || index + 1 >= process.argv.length) return fallback;
  return process.argv[index + 1];
}

async function readJson(file) {
  return JSON.parse(await fs.readFile(file, "utf8"));
}

async function main() {
  const dir = path.resolve(arg("dir", "dist-artifacts"));
  const tag = arg("tag");
  const version = arg("version");
  if (!tag || !version) {
    throw new Error("必须给 --tag 与 --version");
  }

  const pkg = await readJson(path.join(DESKTOP, "package.json"));
  const repoUrl = arg("repo") ?? pkg.repository?.url ?? "";
  const repo = repoUrl.replace(/^git\+/, "").replace(/^https?:\/\/github\.com\//, "").replace(/\.git$/, "");
  if (!repo) throw new Error("无法确定仓库（--repo 或 package.json repository）");

  const mirror = arg("mirror", process.env.UPDATE_MIRROR ?? "https://gh-proxy.com/");
  const outDir = path.resolve(arg("out", dir));
  const notes = arg("notes", process.env.RELEASE_NOTES ?? `版本 ${version}`);

  // 递归找：upload-artifact 会保留目录结构（release/bundle/nsis/… 之类），
  // 只看顶层会漏掉全部产物。Release 资产是平的，所以 URL 用文件名而不是相对路径。
  const all = [];
  const walk = async (current) => {
    for (const entry of await fs.readdir(current, { withFileTypes: true })) {
      const full = path.join(current, entry.name);
      if (entry.isDirectory()) {
        await walk(full);
      } else {
        all.push(full);
      }
    }
  };
  await walk(dir);
  const byBaseName = new Map(all.map((file) => [path.basename(file), file]));

  /** 找一个产物及其签名；签名缺失就报错。 */
  async function pick(matcher, label) {
    const name = [...byBaseName.keys()].find((file) => matcher.test(file));
    if (!name) return null;
    const sigName = `${name}.sig`;
    const sigPath = byBaseName.get(sigName);
    if (!sigPath) {
      throw new Error(`${label} 缺少签名文件：${sigName}`);
    }
    const signature = (await fs.readFile(sigPath, "utf8")).trim();
    if (!signature) throw new Error(`${label} 的签名文件是空的：${sigName}`);
    return { name, signature };
  }

  const windows = await pick(/\.exe$/i, "Windows 安装包");
  const macos = await pick(/\.app\.tar\.gz$/i, "macOS 更新包");

  if (!windows && !macos) {
    throw new Error(`${dir} 里既没有 .exe 也没有 .app.tar.gz`);
  }

  const base = `https://github.com/${repo}/releases/download/${tag}/`;
  const platforms = {};
  if (windows) {
    platforms["windows-x86_64"] = { url: `${base}${windows.name}`, signature: windows.signature };
  }
  if (macos) {
    // 通用二进制同时覆盖两种架构：客户端按自己编译期的 target 查表，两把钥匙指向同一个包。
    platforms["darwin-x86_64"] = { url: `${base}${macos.name}`, signature: macos.signature };
    platforms["darwin-aarch64"] = { url: `${base}${macos.name}`, signature: macos.signature };
  }

  const manifest = {
    version,
    notes,
    pub_date: new Date().toISOString(),
    platforms,
  };
  const cnManifest = {
    ...manifest,
    platforms: Object.fromEntries(
      Object.entries(platforms).map(([key, value]) => [key, { ...value, url: `${mirror}${value.url}` }]),
    ),
  };

  await fs.mkdir(outDir, { recursive: true });
  await fs.writeFile(path.join(outDir, "latest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  await fs.writeFile(path.join(outDir, "latest.cn.json"), `${JSON.stringify(cnManifest, null, 2)}\n`);

  console.log(`[manifest] ${Object.keys(platforms).join(", ")}`);
  console.log(`[manifest] 官方: ${path.join(outDir, "latest.json")}`);
  console.log(`[manifest] 镜像: ${path.join(outDir, "latest.cn.json")}（前缀 ${mirror}）`);
}

main().catch((err) => {
  console.error(`[manifest] ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
