<#
.SYNOPSIS
  開發用：同時啟動伺服器與 Vite，存檔後網頁立即更新。按 Ctrl+C 全部停止。
.EXAMPLE
  ./scripts/dev.ps1                 # 真實資料，放在 data/
  ./scripts/dev.ps1 -Demo           # 合成的示範歌曲
  ./scripts/dev.ps1 -Demo -Desktop  # 另外開啟桌面視窗，載入 Vite 的頁面
#>
[CmdletBinding()]
param([switch]$Demo, [switch]$Desktop, [int]$Port = 7800, [int]$WebPort = 5173, [int]$Jobs = 0)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$set = @{ KARAOKE_API = "http://127.0.0.1:$Port"; CARGO_INCREMENTAL = '0' }
if (-not $env:KARAOKE_DATA) { $set.KARAOKE_DATA = Join-Path $root 'data' }
if (-not $env:KARAOKE_MODELS) { $set.KARAOKE_MODELS = Join-Path $root 'models' }
if ($Jobs -gt 0) { $set.CARGO_BUILD_JOBS = "$Jobs" }
$saved = @{}
foreach ($k in $set.Keys) { $saved[$k] = [Environment]::GetEnvironmentVariable($k); Set-Item "env:$k" $set[$k] }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$running = @()

function Test-Port([int]$p) { $c = [Net.Sockets.TcpClient]::new(); try { $c.ConnectAsync('127.0.0.1', $p).Wait(300) } catch { $false } finally { $c.Dispose() } }
function Start-Part([string]$exe, [string[]]$arguments, [string]$dir) { Start-Process -FilePath $exe -ArgumentList $arguments -WorkingDirectory $dir -NoNewWindow -PassThru }
function Invoke-Cargo([string[]]$arguments) { & cargo @arguments; if ($LASTEXITCODE -ne 0) { throw "cargo $($arguments -join ' ') 失敗" } }

try {
    foreach ($p in $Port, $WebPort) { if (Test-Port $p) { throw "埠號 $p 已被占用，請用 -Port 或 -WebPort 指定其他埠號" } }
    if (-not (Test-Path (Join-Path $root 'web/node_modules'))) { Push-Location (Join-Path $root 'web'); try { & (Join-Path $PSScriptRoot 'pnpm.ps1') install; if ($LASTEXITCODE -ne 0) { throw 'pnpm install 失敗' } } finally { Pop-Location } }

    Invoke-Cargo @('build', '--manifest-path', (Join-Path $root 'Cargo.toml'), '-p', 'kara-server')
    $a = @('--port', "$Port", '--dev-proxy', "http://127.0.0.1:$WebPort")
    if ($Demo) { $a += '--demo' }
    $running += Start-Part (Join-Path $target 'debug/karaoke-server.exe') $a $root
    $running += Start-Part 'node' @('node_modules/vite/bin/vite.js', '--port', "$WebPort", '--strictPort') (Join-Path $root 'web')

    if ($Desktop) {
        # 不含伺服器的精簡版，直接接上面的 Vite。
        Invoke-Cargo @('build', '--manifest-path', (Join-Path $root 'apps/desktop/src-tauri/Cargo.toml'), '--no-default-features')
        $env:KARAOKE_DESKTOP_URL = "http://127.0.0.1:$WebPort"
        $running += Start-Part (Join-Path $target 'debug/karaoke.exe') @('--data-dir', "`"$(Join-Path $root '.cache/desktop-dev')`"") $root
        $env:KARAOKE_DESKTOP_URL = $null
    }
    Write-Host "`n網頁 http://127.0.0.1:$WebPort   API http://127.0.0.1:$Port/api/v1/docs   按 Ctrl+C 停止`n" -ForegroundColor Cyan
    while (-not ($running[0..1] | Where-Object HasExited)) { Start-Sleep -Milliseconds 500 }
    Write-Warning '伺服器或 Vite 已結束，一併停止其他部分。'
}
finally {
    # 只停止這裡啟動的程序和它們的子程序。
    foreach ($p in $running) { if (-not $p.HasExited) { & taskkill.exe /PID $p.Id /T /F *> $null } }
    # Set-Item 遇到 $null 會刪除變數，SetEnvironmentVariable 在 .NET 9 以後會留下空字串
    foreach ($k in $saved.Keys) { Set-Item "env:$k" $saved[$k] }
}
