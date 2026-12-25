<#
.SYNOPSIS
  一次建置全部：wasm → 網頁 → 伺服器 → 桌面程式 → 安裝檔。成品在 dist/。
.EXAMPLE
  ./scripts/build.ps1
  ./scripts/build.ps1 -Skip wasm,desktop     # 只建網頁與伺服器
  ./scripts/build.ps1 -Jobs 3                # 限制同時編譯的數量，電腦還要做別的事時使用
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
    if ($LASTEXITCODE -ne 0) { throw "$exe $($arguments -join ' ') 失敗（$LASTEXITCODE）" }
}
function Assert-Tool([string]$name, [string]$hint) { if (-not (Get-Command $name -ErrorAction SilentlyContinue)) { throw "找不到 $name。$hint" } }

# ONNX Runtime、llama.cpp 與 PyTorch 需要 VC++ 執行階段。檔案取自這台電腦的 Visual Studio，Microsoft 允許原封不動放在程式旁邊。
function Get-VcRuntime([string]$arch) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (-not (Test-Path $vswhere)) { throw '找不到 Visual Studio。請安裝 Visual Studio 或 Build Tools，並選取「使用 C++ 的桌面開發」' }
    $found = & $vswhere -products * -prerelease -find "VC\Redist\MSVC\*\$arch\Microsoft.VC*.CRT\msvcp140.dll" | Sort-Object { [version](Get-Item $_).VersionInfo.FileVersionRaw } | Select-Object -Last 1
    if (-not $found) { throw "Visual Studio 裡沒有 $arch 的 VC\Redist" }
    $files = Get-ChildItem (Split-Path $found) -File | Where-Object Name -Match '^(msvcp140|vcruntime140)[_0-9a-z]*\.dll$'
    foreach ($n in 'msvcp140.dll', 'msvcp140_1.dll', 'vcruntime140.dll', 'vcruntime140_1.dll') { if ($n -notin $files.Name) { throw "$(Split-Path $found) 裡沒有 $n" } }
    foreach ($f in $files) {
        $sign = Get-AuthenticodeSignature $f.FullName
        if ($sign.Status -ne 'Valid' -or $sign.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { throw "$($f.FullName) 沒有有效的 Microsoft 簽章" }
        Write-Host "  $($f.Name)  $($f.VersionInfo.FileVersionRaw)  $((Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLower())"
    }
    $files
}

Assert-Tool cargo '請安裝 Rust：https://rustup.rs'
Assert-Tool node '請安裝 Node.js 22 以上：https://nodejs.org'
$pnpm = Join-Path $PSScriptRoot 'pnpm.ps1'

$saved = @{ CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR; CARGO_INCREMENTAL = $env:CARGO_INCREMENTAL; CARGO_BUILD_JOBS = $env:CARGO_BUILD_JOBS; CARGO_ENCODED_RUSTFLAGS = $env:CARGO_ENCODED_RUSTFLAGS }
$env:CARGO_TARGET_DIR = $target
$env:CARGO_INCREMENTAL = '0'
if ($Jobs -gt 0) { $env:CARGO_BUILD_JOBS = "$Jobs" }
# crt-static：把 VC++ 執行階段編進程式，沒裝 VC++ 可轉散發套件的電腦也能啟動。
# remap：錯誤訊息裡的原始碼路徑不帶出這台電腦的使用者名稱。build-wasm.ps1 另外設定自己的。
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$root=/karaoke", "--remap-path-prefix=$cargoHome=/cargo", "--remap-path-prefix=$(rustc --print sysroot)=/rust") -join [char]0x1f
Push-Location $root
try {
    $version = (Get-Content (Join-Path $root 'apps/desktop/src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json).version
    $arch = if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'arm64' } else { 'x64' }
    New-Item -ItemType Directory -Force $Out | Out-Null

    if ('wasm' -notin $Skip) { Step 'WebAssembly'; & (Join-Path $PSScriptRoot 'build-wasm.ps1') }

    if ('web' -notin $Skip) {
        Step '網頁'
        Push-Location (Join-Path $root 'web')
        try { Invoke-Tool $pnpm @('install', '--frozen-lockfile'); Invoke-Tool node @((Join-Path $PSScriptRoot 'licenses.mjs')); Invoke-Tool $pnpm @('build') } finally { Pop-Location }
    }
    else {
        $built = Get-Item (Join-Path $root 'web/dist/index.html') -ErrorAction SilentlyContinue
        $newer = if ($built) { @('web/src', 'web/public', 'web/index.html', 'web/package.json', 'web/pnpm-lock.yaml', 'web/vite.config.ts' | ForEach-Object { Join-Path $root $_ } | Where-Object { Test-Path $_ } | ForEach-Object { Get-ChildItem $_ -Recurse -File } | Where-Object LastWriteTimeUtc -GT $built.LastWriteTimeUtc) }
        if ($newer) { throw "web/dist 比原始碼舊（$($newer.Count) 個檔案，例如 $($newer[0].FullName)），請不要略過 web" }
    }
    # 伺服器會把 web/dist 包進執行檔，沒有的話只會顯示提示頁。
    if (-not (Test-Path (Join-Path $root 'web/dist/index.html'))) { throw 'web/dist 不存在，請不要略過 web' }

    if ('server' -notin $Skip -or 'desktop' -notin $Skip) { Step 'VC++ 執行階段'; $runtime = @(Get-VcRuntime $arch) }
    if ('server' -notin $Skip) {
        Step '伺服器'
        Invoke-Tool cargo @('build', '--release', '--locked', '-p', 'kara-server')
        $zip = Join-Path $Out "karaoke-server-$version-windows-$arch.zip"
        Compress-Archive -Force -DestinationPath $zip -Path (@($runtime.FullName) + @((Join-Path $target 'release/karaoke-server.exe'), (Join-Path $root 'docs/INSTALL.md'), (Join-Path $root 'docs/INSTALL.zh-TW.md'), (Join-Path $root 'packaging/windows/kiosk.ps1'), (Join-Path $root 'web/public/licenses.txt')))
    }

    if ('desktop' -notin $Skip) {
        Step '桌面程式與安裝檔'
        Push-Location (Join-Path $root 'apps/desktop')
        try {
            Invoke-Tool $pnpm @('install', '--frozen-lockfile')
            # 不加 --locked：桌面程式有自己的 Cargo.lock，伺服器新增相依時要能自動補上
            # 不寫在 tauri.conf.json：開發時沒有這些檔案，tauri-build 會失敗
            $resources = [ordered]@{}
            foreach ($f in $runtime) { $resources[$f.FullName.Replace('\', '/')] = $f.Name }
            $extra = Join-Path $target 'vc-runtime.conf.json'
            @{ bundle = @{ resources = $resources } } | ConvertTo-Json -Depth 5 | Set-Content $extra
            Invoke-Tool node @('node_modules/@tauri-apps/cli/tauri.js', 'build', '--bundles', 'nsis', '--ci', '--config', $extra)
        } finally { Pop-Location }
        # 安裝檔改用英文檔名，上傳到各種平台才不會變成亂碼。
        $setup = Get-ChildItem (Join-Path $target 'release/bundle/nsis') -Filter "*_${version}_*-setup.exe" | Sort-Object LastWriteTime | Select-Object -Last 1
        if (-not $setup) { throw '沒有產生安裝檔' }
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
        if ((Test-Path $path) -and [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($path)).IndexOf($HOME, [StringComparison]::OrdinalIgnoreCase) -ge 0) { Write-Warning "$exe 裡仍有 $HOME 開頭的路徑" }
    }
    $files = Get-ChildItem $Out -File | Where-Object { $_.Extension -in '.exe', '.zip' -and $_.Name -like "*$version*" }
    $files | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" } | Set-Content (Join-Path $Out 'SHA256SUMS.txt')
    Step "完成：$Out"
    $files | ForEach-Object { '{0,8:N1} MB  {1}' -f ($_.Length / 1MB), $_.Name }
}
finally {
    Pop-Location
    # Set-Item 遇到 $null 會刪除變數；[Environment]::SetEnvironmentVariable 在 .NET 9 以後會留下空字串，之後的 cargo 就會失敗
    foreach ($k in $saved.Keys) { Set-Item "env:$k" $saved[$k] }
}
