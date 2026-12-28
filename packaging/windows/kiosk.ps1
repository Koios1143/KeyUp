<#
.SYNOPSIS
  Dedicated machine: shows the stage full screen in Edge after sign-in. No administrator rights needed.
.DESCRIPTION
  A computer with the desktop app does not need this script: press Ctrl+, for the desktop options and
  turn on "Start at sign-in" and "Open the stage at start".
  Use it on a computer that has only a browser, with the server on another machine.
  To lock the whole computer, use Settings > Accounts > Other users > Kiosk in Windows Pro or higher,
  choose Microsoft Edge and enter the same address.
.EXAMPLE
  ./kiosk.ps1                                      # open now
  ./kiosk.ps1 -Url http://192.168.1.10:7800/stage
  ./kiosk.ps1 -Install -Url http://192.168.1.10:7800/stage   # open at every sign-in
  ./kiosk.ps1 -Uninstall
#>
[CmdletBinding(DefaultParameterSetName = 'Run')]
param(
    [string]$Url = 'http://localhost:7800/stage',
    [Parameter(ParameterSetName = 'Install')][switch]$Install,
    [Parameter(ParameterSetName = 'Uninstall')][switch]$Uninstall
)
$ErrorActionPreference = 'Stop'
$parsed = $null
if (-not [Uri]::TryCreate($Url, 'Absolute', [ref]$parsed) -or $parsed.Scheme -notin 'http', 'https') { throw "Invalid address: $Url" }
$link = Join-Path ([Environment]::GetFolderPath('Startup')) 'karaoke-kiosk.lnk'
if ($Uninstall) { if (Test-Path $link) { Remove-Item $link -Confirm:$false }; 'Removed.'; return }

$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $edge) { throw 'Microsoft Edge was not found.' }
$edgeProfile = Join-Path $env:LOCALAPPDATA 'karaoke\kiosk'
$arguments = "--kiosk `"$($parsed.AbsoluteUri)`" --edge-kiosk-type=fullscreen --no-first-run --autoplay-policy=no-user-gesture-required --user-data-dir=`"$edgeProfile`""

if ($Install) {
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    $s.TargetPath = $edge; $s.Arguments = $arguments; $s.Save()
    "$Url now opens at sign-in. Press Alt+F4 to leave full screen."
    return
}
# Wait for the server, so that the first screen is not an error page
$info = "$($parsed.GetLeftPart('Authority'))/api/v1/info"
foreach ($i in 1..60) { try { Invoke-WebRequest $info -TimeoutSec 2 -UseBasicParsing | Out-Null; break } catch { Start-Sleep 1 } }
Start-Process $edge $arguments
