<#
.SYNOPSIS
  Builds everything: wasm, web app, server, desktop app, installer. The results are in dist/.
.EXAMPLE
  ./scripts/build.ps1
  ./scripts/build.ps1 -Skip wasm,desktop     # only the web app and the server
  ./scripts/build.ps1 -Jobs 3                # fewer parallel jobs, to keep the computer usable
#>
[CmdletBinding()]
param(
    [ValidateSet('wasm', 'web', 'server', 'desktop')][string[]]$Skip = @(),
    [int]$Jobs = 0,
    [string]$Out
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Out) { $Out = Join-Path $root 'dist' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$timer = [Diagnostics.Stopwatch]::StartNew()

function Step([string]$name) { Write-Host "`n[$([int]$timer.Elapsed.TotalSeconds)s] $name" -ForegroundColor Cyan }
function Invoke-Tool([string]$exe, [string[]]$arguments) {
    & $exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "$exe $($arguments -join ' ') failed ($LASTEXITCODE)" }
}
function Assert-Tool([string]$name, [string]$hint) { if (-not (Get-Command $name -ErrorAction SilentlyContinue)) { throw "$name was not found. $hint" } }

# ONNX Runtime, llama.cpp and PyTorch need the VC++ runtime. The files come from Visual Studio on
# this computer; Microsoft allows placing them unchanged next to the program.
function Get-VcRuntime([string]$arch) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (-not (Test-Path $vswhere)) { throw 'Visual Studio was not found. Install Visual Studio or the Build Tools with "Desktop development with C++"' }
    $found = & $vswhere -products * -prerelease -find "VC\Redist\MSVC\*\$arch\Microsoft.VC*.CRT\msvcp140.dll" | Sort-Object { [version](Get-Item $_).VersionInfo.FileVersionRaw } | Select-Object -Last 1
    if (-not $found) { throw "Visual Studio has no VC\Redist for $arch" }
    $files = Get-ChildItem (Split-Path $found) -File | Where-Object Name -Match '^(msvcp140|vcruntime140)[_0-9a-z]*\.dll$'
    foreach ($n in 'msvcp140.dll', 'msvcp140_1.dll', 'vcruntime140.dll', 'vcruntime140_1.dll') { if ($n -notin $files.Name) { throw "$n is missing in $(Split-Path $found)" } }
    foreach ($f in $files) {
        $sign = Get-AuthenticodeSignature $f.FullName
        if ($sign.Status -ne 'Valid' -or $sign.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { throw "$($f.FullName) has no valid Microsoft signature" }
        Write-Host "  $($f.Name)  $($f.VersionInfo.FileVersionRaw)  $((Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLower())"
    }
    $files
}

Assert-Tool cargo 'Install Rust: https://rustup.rs'
Assert-Tool node 'Install Node.js 22 or newer: https://nodejs.org'
$pnpm = Join-Path $PSScriptRoot 'pnpm.ps1'

$saved = @{ CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR; CARGO_INCREMENTAL = $env:CARGO_INCREMENTAL; CARGO_BUILD_JOBS = $env:CARGO_BUILD_JOBS; CARGO_ENCODED_RUSTFLAGS = $env:CARGO_ENCODED_RUSTFLAGS }
$env:CARGO_TARGET_DIR = $target
$env:CARGO_INCREMENTAL = '0'
if ($Jobs -gt 0) { $env:CARGO_BUILD_JOBS = "$Jobs" }
# crt-static: links the VC++ runtime into the program, so it starts on computers without the VC++
# redistributable.
# remap: keeps the user name of this computer out of the source paths in error messages.
# build-wasm.ps1 sets its own.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$root=/karaoke", "--remap-path-prefix=$cargoHome=/cargo", "--remap-path-prefix=$(rustc --print sysroot)=/rust") -join [char]0x1f
Push-Location $root
try {
    $version = (Get-Content (Join-Path $root 'apps/desktop/src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json).version
    $arch = if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'arm64' } else { 'x64' }
    New-Item -ItemType Directory -Force $Out | Out-Null

    if ('wasm' -notin $Skip) { Step 'WebAssembly'; & (Join-Path $PSScriptRoot 'build-wasm.ps1') }

    if ('web' -notin $Skip) {
        Step 'Web app'
        Push-Location (Join-Path $root 'web')
        try { Invoke-Tool $pnpm @('install', '--frozen-lockfile'); Invoke-Tool node @((Join-Path $PSScriptRoot 'licenses.mjs')); Invoke-Tool $pnpm @('build') } finally { Pop-Location }
    }
    else {
        $built = Get-Item (Join-Path $root 'web/dist/index.html') -ErrorAction SilentlyContinue
        $newer = if ($built) { @('web/src', 'web/public', 'web/index.html', 'web/package.json', 'web/pnpm-lock.yaml', 'web/vite.config.ts' | ForEach-Object { Join-Path $root $_ } | Where-Object { Test-Path $_ } | ForEach-Object { Get-ChildItem $_ -Recurse -File } | Where-Object LastWriteTimeUtc -GT $built.LastWriteTimeUtc) }
        if ($newer) { throw "web/dist is older than the source ($($newer.Count) files, for example $($newer[0].FullName)). Do not skip web" }
    }
    # The server packs web/dist into the executable; without it, only a notice page is shown.
    if (-not (Test-Path (Join-Path $root 'web/dist/index.html'))) { throw 'web/dist does not exist. Do not skip web' }

    if ('server' -notin $Skip -or 'desktop' -notin $Skip) { Step 'VC++ runtime'; $runtime = @(Get-VcRuntime $arch) }
    if ('server' -notin $Skip) {
        Step 'Server'
        Invoke-Tool cargo @('build', '--release', '--locked', '-p', 'kara-server')
        $zip = Join-Path $Out "karaoke-server-$version-windows-$arch.zip"
        Compress-Archive -Force -DestinationPath $zip -Path (@($runtime.FullName) + @((Join-Path $target 'release/karaoke-server.exe'), (Join-Path $root 'docs/INSTALL.md'), (Join-Path $root 'docs/INSTALL.zh-TW.md'), (Join-Path $root 'packaging/windows/kiosk.ps1'), (Join-Path $root 'web/public/licenses.txt')))
    }

    if ('desktop' -notin $Skip) {
        Step 'Desktop app and installer'
        Push-Location (Join-Path $root 'apps/desktop')
        try {
            Invoke-Tool $pnpm @('install', '--frozen-lockfile')
            # No --locked: the desktop app has its own Cargo.lock, which must be able to pick up new
            # server dependencies automatically
            # Not written in tauri.conf.json: these files are absent during development and
            # tauri-build would fail
            $resources = [ordered]@{}
            foreach ($f in $runtime) { $resources[$f.FullName.Replace('\', '/')] = $f.Name }
            $extra = Join-Path $target 'vc-runtime.conf.json'
            @{ bundle = @{ resources = $resources } } | ConvertTo-Json -Depth 5 | Set-Content $extra
            Invoke-Tool node @('node_modules/@tauri-apps/cli/tauri.js', 'build', '--bundles', 'nsis', '--ci', '--config', $extra)
        } finally { Pop-Location }
        # Give the installer an English filename, so uploading it to various platforms does not
        # garble it.
        $setup = Get-ChildItem (Join-Path $target 'release/bundle/nsis') -Filter "*_${version}_*-setup.exe" | Sort-Object LastWriteTime | Select-Object -Last 1
        if (-not $setup) { throw 'No installer was made' }
        Copy-Item $setup.FullName (Join-Path $Out "karaoke-$version-windows-$arch-setup.exe") -Force

        $stage = Join-Path $target 'portable/karaoke'
        if (Test-Path $stage) { Remove-Item $stage -Recurse -Force -Confirm:$false }
        New-Item -ItemType Directory -Force $stage | Out-Null
        Copy-Item (Join-Path $target 'release/karaoke.exe') $stage
        Copy-Item $runtime.FullName $stage
        Copy-Item (Join-Path $root 'packaging/windows/portable') (Join-Path $stage 'portable')
        Copy-Item (Join-Path $root 'web/public/licenses.txt') (Join-Path $stage 'THIRD-PARTY-LICENSES.txt')
        Compress-Archive -Force -Path $stage -DestinationPath (Join-Path $Out "karaoke-$version-windows-$arch-portable.zip")
    }

    foreach ($exe in 'karaoke-server.exe', 'karaoke.exe') {
        $path = Join-Path $target "release/$exe"
        if ((Test-Path $path) -and [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($path)).IndexOf($HOME, [StringComparison]::OrdinalIgnoreCase) -ge 0) { Write-Warning "$exe still contains paths that start with $HOME" }
    }
    $files = Get-ChildItem $Out -File | Where-Object { $_.Extension -in '.exe', '.zip' -and $_.Name -like "*$version*" }
    $files | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" } | Set-Content (Join-Path $Out 'SHA256SUMS.txt')
    Step "Done: $Out"
    $files | ForEach-Object { '{0,8:N1} MB  {1}' -f ($_.Length / 1MB), $_.Name }
}
finally {
    Pop-Location
    # Set-Item deletes the variable when given $null; [Environment]::SetEnvironmentVariable leaves
    # an empty string on .NET 9 and later, which would make later cargo runs fail
    foreach ($k in $saved.Keys) { Set-Item "env:$k" $saved[$k] }
}
