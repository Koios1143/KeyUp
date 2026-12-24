# Builds kara-wasm into web/src/stage/engine/wasm. Tools go to .cache/tools.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$out = Join-Path $root 'web/src/stage/engine/wasm'

function Invoke-Tool([string]$exe, [string[]]$arguments) {
    & $exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "$exe failed with exit code $LASTEXITCODE" }
}

# Stripping here would hide the enabled features from wasm-bindgen, which strips names itself.
$settings = @{
    CARGO_INCREMENTAL = '0'
    CARGO_PROFILE_RELEASE_STRIP = 'none'
    CARGO_ENCODED_RUSTFLAGS = $null
}
$saved = @{}
foreach ($name in $settings.Keys) {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name)
    Set-Item "env:$name" $settings[$name]
}
Push-Location $root
try {
    if ((Get-Command rustup -ErrorAction SilentlyContinue) -and ((rustup target list --installed) -notcontains 'wasm32-unknown-unknown')) {
        Invoke-Tool rustup @('target', 'add', 'wasm32-unknown-unknown')
    }
    # The remaps keep the user name in local paths out of the published file. Only this build gets the flags, not cargo install below.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+simd128', "--remap-path-prefix=$root=/karaoke", "--remap-path-prefix=$cargoHome=/cargo", "--remap-path-prefix=$(rustc --print sysroot)=/rust") -join [char]0x1f
    Invoke-Tool cargo @('build', '-p', 'kara-wasm', '--release', '--locked', '--target', 'wasm32-unknown-unknown')
    $env:CARGO_ENCODED_RUSTFLAGS = $null

    # The command line tool must match the library exactly.
    $metadata = (Invoke-Tool cargo @('metadata', '--locked', '--format-version', '1', '--filter-platform', 'wasm32-unknown-unknown')) -join ''
    if ($metadata -notmatch '"name":"wasm-bindgen","version":"([^"]+)"') { throw 'wasm-bindgen version not found' }
    $version = $Matches[1]
    $tool = Join-Path $root ".cache/tools/wasm-bindgen-$version"
    $suffix = if ($IsLinux -or $IsMacOS) { '' } else { '.exe' }
    $bindgen = Join-Path $tool "bin/wasm-bindgen$suffix"
    if (-not (Test-Path $bindgen)) {
        Invoke-Tool cargo @('install', 'wasm-bindgen-cli', '--version', $version, '--locked', '--root', $tool)
    }

    New-Item -ItemType Directory -Force $out | Out-Null
    Invoke-Tool $bindgen @("$target/wasm32-unknown-unknown/release/kara_wasm.wasm", '--target', 'web', '--out-dir', $out, '--out-name', 'kara', '--remove-name-section', '--remove-producers-section')
    Copy-Item 'crates/kara-wasm/js/text-codec.js' (Join-Path $out 'text-codec.js') -Force
    $glue = Join-Path $out 'kara.js'
    $text = "import './text-codec.js';`n" + [IO.File]::ReadAllText($glue)
    [IO.File]::WriteAllText($glue, $text, [Text.UTF8Encoding]::new($false))
    Write-Host "$out/kara_bg.wasm: $((Get-Item (Join-Path $out 'kara_bg.wasm')).Length) bytes"
    if (Get-Command node -ErrorAction SilentlyContinue) { Invoke-Tool node @('crates/kara-wasm/tests/smoke.mjs') }
}
finally {
    Pop-Location
    # Set-Item removes the variable for $null; SetEnvironmentVariable leaves an empty string on .NET 9 and later, which breaks cargo.
    foreach ($name in $saved.Keys) { Set-Item "env:$name" $saved[$name] }
}
