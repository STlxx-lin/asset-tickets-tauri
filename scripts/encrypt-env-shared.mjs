#!/usr/bin/env node
// 把明文 .env 加密成「内网分发」格式：WMSENC2:<base64(nonce || ciphertext || tag)>
// 设备侧零操作：应用内置同一把密钥，拉到就自动解密。
//
// 与 src-tauri/src/secret.rs 的 WMSENC2 完全一致：
//   - AES-256-GCM，密钥 = 下面 SHARED_KEY_HEX（必须与 Rust 里的常量一致）
//   - 每次加密用新的 12 字节随机 nonce，格式 nonce || 密文 || tag(16)
//
// 安全边界：密钥写在公开仓库里，所以它防的是抓包、代理日志、缓存、误传这类被动泄密，
// 拿到安装包或仓库的人能解出来。要更强请改用口令派生密钥。
//
// 用法：
//   node scripts/encrypt-env-shared.mjs --source .env --dest .env.shared
//   （--dest 省略时写 stdout，方便直接重定向到服务器上的文件）

import { createCipheriv, randomBytes } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

/** 必须与 src-tauri/src/secret.rs 的 SHARED_KEY_HEX 一致（32 字节 hex）。 */
const SHARED_KEY_HEX = "15b180f7a63d9ea22ef82e257f30fef00bb95d9bba0188a2fcf45d63272a06ac";
const MARKER = "WMSENC2:";
const NONCE_LEN = 12;

function arg(name, fallback = null) {
  const index = process.argv.indexOf(`--${name}`);
  if (index === -1 || index + 1 >= process.argv.length) return fallback;
  return process.argv[index + 1];
}

const source = arg("source");
if (!source) {
  console.error("用法：node scripts/encrypt-env-shared.mjs --source <明文 .env> [--dest <输出文件>]");
  process.exit(1);
}

const key = Buffer.from(SHARED_KEY_HEX, "hex");
if (key.length !== 32) {
  console.error(`密钥必须是 32 字节（64 位 hex），当前 ${key.length} 字节`);
  process.exit(1);
}

const plain = readFileSync(source);
const nonce = randomBytes(NONCE_LEN);
const cipher = createCipheriv("aes-256-gcm", key, nonce);
const ciphertext = Buffer.concat([cipher.update(plain), cipher.final()]);
const tag = cipher.getAuthTag();

// nonce || ciphertext || tag —— 与 Rust 端 open_in_place 的切分一致
const blob = Buffer.concat([nonce, ciphertext, tag]);
const out = `${MARKER}${blob.toString("base64")}`;

const dest = arg("dest");
if (dest) {
  writeFileSync(dest, out, "utf8");
  console.error(`[encrypt] 已生成 ${dest}（原文 ${plain.length} 字节 → 密文 ${out.length} 字节）`);
} else {
  process.stdout.write(out);
}
