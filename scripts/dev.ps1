<#
.SYNOPSIS
  For development: runs the server and Vite together, with hot reload. Ctrl+C stops everything.
.EXAMPLE
  ./scripts/dev.ps1                 # real data, in data/
  ./scripts/dev.ps1 -Demo           # synthetic demo songs
  ./scripts/dev.ps1 -Demo -Desktop  # also open the desktop window on the Vite page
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
function Invoke-Cargo([string[]]$arguments) { & cargo @arguments; if ($LASTEXITCODE -ne 0) { throw "cargo $($arguments -join ' ') failed" } }

try {
    foreach ($p in $Port, $WebPort) { if (Test-Port $p) { throw "Port $p is in use. Choose another one with -Port or -WebPort" } }
    if (-not (Test-Path (Join-Path $root 'web/node_modules'))) { Push-Location (Join-Path $root 'web'); try { & (Join-Path $PSScriptRoot 'pnpm.ps1') install; if ($LASTEXITCODE -ne 0) { throw 'pnpm install failed' } } finally { Pop-Location } }

    Invoke-Cargo @('build', '--manifest-path', (Join-Path $root 'Cargo.toml'), '-p', 'kara-server')
    $a = @('--port', "$Port", '--dev-proxy', "http://127.0.0.1:$WebPort")
    if ($Demo) { $a += '--demo' }
    $running += Start-Part (Join-Path $target 'debug/karaoke-server.exe') $a $root
    $running += Start-Part 'node' @('node_modules/vite/bin/vite.js', '--port', "$WebPort", '--strictPort') (Join-Path $root 'web')

    if ($Desktop) {
        # A reduced build without the server that connects to Vite.
        Invoke-Cargo @('build', '--manifest-path', (Join-Path $root 'apps/desktop/src-tauri/Cargo.toml'), '--no-default-features')
        $env:KARAOKE_DESKTOP_URL = "http://127.0.0.1:$WebPort"
        $running += Start-Part (Join-Path $target 'debug/karaoke.exe') @('--data-dir', "`"$(Join-Path $root '.cache/desktop-dev')`"") $root
        $env:KARAOKE_DESKTOP_URL = $null
    }
    Write-Host "`nWeb http://127.0.0.1:$WebPort   API http://127.0.0.1:$Port/api/v1/docs   Ctrl+C stops`n" -ForegroundColor Cyan
    while (-not ($running[0..1] | Where-Object HasExited)) { Start-Sleep -Milliseconds 500 }
    Write-Warning 'The server or Vite has ended, stopping the rest.'
}
finally {
    # Stop only the processes started here, and their children.
    foreach ($p in $running) { if (-not $p.HasExited) { & taskkill.exe /PID $p.Id /T /F *> $null } }
    # Set-Item with $null removes the variable; SetEnvironmentVariable leaves an empty string since .NET 9
    foreach ($k in $saved.Keys) { Set-Item "env:$k" $saved[$k] }
}
