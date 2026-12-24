<#
.SYNOPSIS
  專用主機：登入後用 Edge 全螢幕顯示舞台。不需要系統管理員權限。
.DESCRIPTION
  已安裝桌面版的電腦不需要這個檔案：按 Ctrl+, 開啟桌面程式選項，開啟「登入時啟動」和「啟動後開啟舞台」即可。
  這個檔案適合只有瀏覽器、伺服器在另一台機器上的電腦。
  要鎖住整台電腦（按鍵無法離開），請用 Windows 專業版以上的「設定 → 帳戶 → 其他使用者 → 展台」，
  選擇 Microsoft Edge 並填入同一個網址。
.EXAMPLE
  ./kiosk.ps1                                      # 立即開啟
  ./kiosk.ps1 -Url http://192.168.1.10:7800/stage
  ./kiosk.ps1 -Install -Url http://192.168.1.10:7800/stage   # 登入時自動開啟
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
if (-not [Uri]::TryCreate($Url, 'Absolute', [ref]$parsed) -or $parsed.Scheme -notin 'http', 'https') { throw "網址不正確：$Url" }
$link = Join-Path ([Environment]::GetFolderPath('Startup')) 'karaoke-kiosk.lnk'
if ($Uninstall) { if (Test-Path $link) { Remove-Item $link -Confirm:$false }; '已移除自動開啟。'; return }

$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $edge) { throw '找不到 Microsoft Edge。' }
$edgeProfile = Join-Path $env:LOCALAPPDATA 'karaoke\kiosk'
$arguments = "--kiosk `"$($parsed.AbsoluteUri)`" --edge-kiosk-type=fullscreen --no-first-run --autoplay-policy=no-user-gesture-required --user-data-dir=`"$edgeProfile`""

if ($Install) {
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    $s.TargetPath = $edge; $s.Arguments = $arguments; $s.Save()
    "已設定登入時開啟 $Url。離開全螢幕請按 Alt+F4。"
    return
}
# 等伺服器回應，避免第一個畫面是錯誤頁
$info = "$($parsed.GetLeftPart('Authority'))/api/v1/info"
foreach ($i in 1..60) { try { Invoke-WebRequest $info -TimeoutSec 2 -UseBasicParsing | Out-Null; break } catch { Start-Sleep 1 } }
Start-Process $edge $arguments
