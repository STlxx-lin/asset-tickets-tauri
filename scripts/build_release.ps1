#Requires -Version 5.1
<#
.SYNOPSIS
  Tauri 版一键发布构建：typecheck + cargo test + cargo clippy + tauri build。
.DESCRIPTION
  在 desktop\ 目录下依次执行：
    1. 确认 .env 不会被拷进安装包（白名单检查）
    2. npm ci（锁定依赖）
    3. npm run typecheck
    4. npm run build（Vite 前端）
    5. cargo test --lib（Rust 单元测试）
    6. cargo clippy -- -D warnings（静态检查）
    7. npm run tauri:build
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1
#>
[CmdletBinding()]
param(
  [switch]$SkipNpmCi,
  [switch]$SkipClippy
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot   # desktop/
Push-Location $root
try {
  Write-Host "==> [0/6] 检查 .env 是否会被打包" -ForegroundColor Cyan
  $envFiles = Get-ChildItem -Path $root -Filter ".env" -Recurse -File -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -notmatch "node_modules" }
  foreach ($f in $envFiles) {
    Write-Host "    发现 .env: $($f.FullName)" -ForegroundColor Yellow
    $rel = $f.FullName.Substring($root.Length)
    if ($rel -match "^[\\/]dist[\\/]" -or $rel -match "^[\\/]src-tauri[\\/]target[\\/]") {
      throw ".env 出现在构建输出目录 ($rel)，会进安装包！请先删除。"
    }
  }

  if (-not $SkipNpmCi) {
    Write-Host "==> [1/6] npm ci" -ForegroundColor Cyan
    npm ci
  }

  Write-Host "==> [2/6] TypeScript typecheck" -ForegroundColor Cyan
  npm run typecheck

  Write-Host "==> [3/6] 前端构建 (vite build)" -ForegroundColor Cyan
  npm run build

  Write-Host "==> [4/6] Rust 单元测试" -ForegroundColor Cyan
  Push-Location src-tauri
  try {
    & "$root\scripts\cargo90.cmd" test --lib
    if ($LASTEXITCODE -ne 0) { throw "cargo test 失败 ($LASTEXITCODE)" }
  } finally {
    Pop-Location
  }

  if (-not $SkipClippy) {
    Write-Host "==> [5/6] cargo clippy" -ForegroundColor Cyan
    Push-Location src-tauri
    try {
      & "$root\scripts\clippy90.cmd" --lib -- -D warnings
      if ($LASTEXITCODE -ne 0) { throw "cargo clippy 失败 ($LASTEXITCODE)" }
    } finally {
      Pop-Location
    }
  }

  Write-Host "==> [6/6] tauri build" -ForegroundColor Cyan
  npm run tauri:build

  Write-Host ""
  Write-Host "构建完成。产物位于 src-tauri\target\release\bundle\" -ForegroundColor Green
  Write-Host "提示：部署前请确认 .env 已由运维在目标机器上单独放置（不要拷进安装包）。" -ForegroundColor Green
} finally {
  Pop-Location
}
