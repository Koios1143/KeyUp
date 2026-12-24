# 執行可用的 pnpm（11 以上）。PATH 上的捷徑可能失效或版本太舊，這時改用 npx 取得，不改動系統上的安裝。
$ErrorActionPreference = 'Stop'
$found = $null
Push-Location ([IO.Path]::GetTempPath())   # 舊版 pnpm 在專案裡連 --version 都會失敗
try {
    foreach ($c in Get-Command pnpm -All -CommandType Application -ErrorAction SilentlyContinue | Where-Object { $_.Extension -in '.exe', '.cmd', '' -and ($IsLinux -or $IsMacOS -or $_.Extension) }) {
        $v = try { & $c.Source --version 2>$null | Select-Object -First 1 } catch { $null }
        if ("$v" -match '^(\d+)\.' -and [int]$Matches[1] -ge 11) { $found = $c.Source; break }
    }
} finally { Pop-Location }
if ($found) { & $found @args; exit $LASTEXITCODE }
Write-Host 'PATH 上沒有可用的 pnpm 11 以上，改用 npx pnpm@12'
if (-not $env:npm_config_cache) { $env:npm_config_cache = Join-Path (Split-Path -Parent $PSScriptRoot) '.cache/npm' }
& npx --yes pnpm@12 @args
exit $LASTEXITCODE
