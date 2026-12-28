# Runs a usable pnpm (11 or newer). The one on PATH may be broken or too old; then npx fetches it without touching the installed one.
$ErrorActionPreference = 'Stop'
$found = $null
Push-Location ([IO.Path]::GetTempPath())   # Older pnpm fails inside the project, even for --version
try {
    foreach ($c in Get-Command pnpm -All -CommandType Application -ErrorAction SilentlyContinue | Where-Object { $_.Extension -in '.exe', '.cmd', '' -and ($IsLinux -or $IsMacOS -or $_.Extension) }) {
        $v = try { & $c.Source --version 2>$null | Select-Object -First 1 } catch { $null }
        if ("$v" -match '^(\d+)\.' -and [int]$Matches[1] -ge 11) { $found = $c.Source; break }
    }
} finally { Pop-Location }
if ($found) { & $found @args; exit $LASTEXITCODE }
Write-Host 'No pnpm 11 or newer on PATH, using npx pnpm@12'
if (-not $env:npm_config_cache) { $env:npm_config_cache = Join-Path (Split-Path -Parent $PSScriptRoot) '.cache/npm' }
& npx --yes pnpm@12 @args
exit $LASTEXITCODE
