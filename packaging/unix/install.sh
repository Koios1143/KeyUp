#!/usr/bin/env bash
# 安裝伺服器版。
#   Linux ：sudo ./install.sh            安裝成 systemd 服務，開機自動執行
#   macOS ：./install.sh                 安裝成目前使用者的登入項目
#   移除  ：[sudo] ./install.sh --uninstall   （不會刪除歌曲與設定）
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bin="$here/karaoke-server"
mode="${1:-install}"
say() { printf '%s\n' "$*"; }
die() { printf '%s\n' "$*" >&2; exit 1; }
case "$mode" in install | --uninstall) ;; *) die "用法：$0 [--uninstall]" ;; esac
[ "$mode" != install ] || [ -f "$bin" ] || die "找不到 $bin。請在解壓縮後的資料夾執行。"

linux() {
  [ "$(id -u)" = 0 ] || die "請用 sudo 執行。"
  command -v systemctl >/dev/null || die "這個系統沒有 systemd。可以直接執行 ./karaoke-server --headless。"
  if [ "$mode" = --uninstall ]; then
    systemctl disable --now karaoke 2>/dev/null || true
    rm -f /etc/systemd/system/karaoke.service /usr/local/bin/karaoke-server
    systemctl daemon-reload
    say "已移除。歌曲與設定保留在 /var/lib/karaoke。"
    return
  fi
  "$bin" --version >/dev/null || die "這個執行檔無法在此系統執行，請確認下載的是正確的處理器版本，並已安裝 libasound2。"
  getent group audio >/dev/null || groupadd --system audio
  id karaoke >/dev/null 2>&1 || useradd --system --home-dir /var/lib/karaoke --shell /usr/sbin/nologin karaoke
  systemctl stop karaoke 2>/dev/null || true
  install -m 0755 "$bin" /usr/local/bin/karaoke-server
  install -m 0644 "$here/karaoke.service" /etc/systemd/system/karaoke.service
  systemctl daemon-reload
  systemctl enable --now karaoke
  sleep 3
  say "已安裝。用同一個網路的裝置開啟："
  say "  http://$(hostname -I | awk '{print $1}'):7800"
  say "首次設定碼："
  journalctl -u karaoke -b --no-pager -o cat | grep '首次設定碼' | tail -1 || say "  journalctl -u karaoke 可以查到"
}

mac() {
  [ "$(id -u)" != 0 ] || die "macOS 請不要用 sudo。"
  plist="$HOME/Library/LaunchAgents/dev.karaoke.server.plist" dest="$HOME/.local/bin/karaoke-server" log="$HOME/Library/Logs/karaoke.log"
  if [ "$mode" = --uninstall ]; then
    launchctl bootout "gui/$(id -u)" "$plist" 2>/dev/null || true
    rm -f "$plist" "$dest"
    say "已移除。歌曲與設定保留在 ~/Library/Application Support/karaoke。"
    return
  fi
  mkdir -p "$(dirname "$dest")" "$(dirname "$plist")"
  launchctl bootout "gui/$(id -u)" "$plist" 2>/dev/null || true
  install -m 0755 "$bin" "$dest"
  cat > "$plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>dev.karaoke.server</string>
  <key>ProgramArguments</key><array><string>$dest</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>StandardOutPath</key><string>$log</string>
  <key>StandardErrorPath</key><string>$log</string>
</dict></plist>
P
  launchctl bootstrap "gui/$(id -u)" "$plist"
  say "已安裝。在這台電腦開啟 http://localhost:7800"
  say "macOS 如果詢問是否允許連入連線，要讓手機加入請選「允許」。"
}
case "$(uname -s)" in Linux) linux ;; Darwin) mac ;; *) die "Windows 請使用桌面版安裝檔。" ;; esac
