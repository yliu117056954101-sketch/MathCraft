# MathCraft 构建脚本（WPS 文字版）：engine + wasm + service + addon → installer
# 用法：在 PowerShell 里运行  .\tools\build-wps.ps1
#   可用环境变量 CARGO_BIN 指定 cargo.exe；可用 -Version / -OutVersion 改版本号（默认读 wps/installer/Cargo.toml）
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Cargo = if ($env:CARGO_BIN) { $env:CARGO_BIN } elseif (Test-Path "E:\_tools\rust\cargo\bin\cargo.exe") { "E:\_tools\rust\cargo\bin\cargo.exe" } else { "cargo" }
if (-not $env:CARGO_HOME -and (Test-Path "E:\_tools\rust\cargo")) { $env:CARGO_HOME = "E:\_tools\rust\cargo" }
if (-not $env:RUSTUP_HOME -and (Test-Path "E:\_tools\rust\rustup")) { $env:RUSTUP_HOME = "E:\_tools\rust\rustup" }

$Version = "1.2.0"
$m = Select-String -Path "wps\installer\Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"'
if ($m) { $Version = $m.Matches[0].Groups[1].Value }

Write-Host "[1/5] 构建 eqx-wasm（wasm32-unknown-unknown）..."
& $Cargo build --release --offline -p eqx-wasm --target wasm32-unknown-unknown
if ($LASTEXITCODE -ne 0) { throw "eqx-wasm 构建失败" }
Copy-Item "target\wasm32-unknown-unknown\release\eqx_wasm.wasm" "wps\addon\wasm\eqx_wasm.wasm" -Force

Write-Host "[2/5] 构建 mathcraft-service ..."
& $Cargo build --release --offline -p mathcraft-service
if ($LASTEXITCODE -ne 0) { throw "mathcraft-service 构建失败" }
New-Item -ItemType Directory -Force "wps\installer\payload" | Out-Null
Copy-Item "target\release\mathcraft-service.exe" "wps\installer\payload\mathcraft-service.exe" -Force

Write-Host "[3/5] 同步 addon → installer\payload\addon ..."
Remove-Item "wps\installer\payload\addon" -Recurse -Force -ErrorAction SilentlyContinue
Copy-Item "wps\addon" "wps\installer\payload\addon" -Recurse

Write-Host "[4/5] 构建 mathcraft-cli（无窗口 .docx 写入器）..."
& $Cargo build --release --offline -p mathcraft-cli
if ($LASTEXITCODE -ne 0) { throw "mathcraft-cli 构建失败" }
Copy-Item "target\release\mathcraft-cli.exe" "wps\installer\payload\mathcraft-cli.exe" -Force

Write-Host "[5/5] 构建 mathcraft-installer ..."
& $Cargo build --release --offline -p mathcraft-installer
if ($LASTEXITCODE -ne 0) { throw "mathcraft-installer 构建失败" }
$out = Join-Path $Root "release\MathCraft-$Version"
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item "target\release\MathCraft-Setup.exe" (Join-Path $out "MathCraft-Setup-$Version.exe") -Force

Write-Host ""
Write-Host "完成：$(Join-Path $out "MathCraft-Setup-$Version.exe")"
Write-Host "离线包：用 Compress-Archive 打包 release\MathCraft-$Version 目录即可"
Write-Host "安装：退出 WPS 后运行该 exe（--silent 静默）；卸载加 --uninstall"
