#!/usr/bin/env bash
# Installs the server.
#   Linux:  sudo ./install.sh                a systemd service that starts with the computer
#   macOS:  ./install.sh                     a login item of the current user
#   Remove: [sudo] ./install.sh --uninstall  (songs and settings are kept)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bin="$here/karaoke-server"
mode="${1:-install}"
say() { printf '%s\n' "$*"; }
die() { printf '%s\n' "$*" >&2; exit 1; }
case "$mode" in install | --uninstall) ;; *) die "Usage: $0 [--uninstall]" ;; esac
[ "$mode" != install ] || [ -f "$bin" ] || die "Cannot find $bin. Run this script in the folder you extracted."

linux() {
  [ "$(id -u)" = 0 ] || die "Run this with sudo."
  command -v systemctl >/dev/null || die "This system has no systemd. You can run ./karaoke-server --headless directly."
  if [ "$mode" = --uninstall ]; then
    systemctl disable --now karaoke 2>/dev/null || true
    rm -f /etc/systemd/system/karaoke.service /usr/local/bin/karaoke-server
    systemctl daemon-reload
    say "Removed. Songs and settings are kept in /var/lib/karaoke."
    return
  fi
  "$bin" --version >/dev/null || die "This program cannot run here. Check that you downloaded the build for your processor and that libasound2 is installed."
  getent group audio >/dev/null || groupadd --system audio
  id karaoke >/dev/null 2>&1 || useradd --system --home-dir /var/lib/karaoke --shell /usr/sbin/nologin karaoke
  systemctl stop karaoke 2>/dev/null || true
  install -m 0755 "$bin" /usr/local/bin/karaoke-server
  install -m 0644 "$here/karaoke.service" /etc/systemd/system/karaoke.service
  systemctl daemon-reload
  systemctl enable --now karaoke
  sleep 3
  say "Installed. On a device in the same network, open:"
  say "  http://$(hostname -I | awk '{print $1}'):7800"
  say "Setup code:"
  journalctl -u karaoke -b --no-pager -o cat | grep 'Setup code' | tail -1 || say "  see journalctl -u karaoke"
}

mac() {
  [ "$(id -u)" != 0 ] || die "Do not use sudo on macOS."
  plist="$HOME/Library/LaunchAgents/dev.karaoke.server.plist" dest="$HOME/.local/bin/karaoke-server" log="$HOME/Library/Logs/karaoke.log"
  if [ "$mode" = --uninstall ]; then
    launchctl bootout "gui/$(id -u)" "$plist" 2>/dev/null || true
    rm -f "$plist" "$dest"
    say "Removed. Songs and settings are kept in ~/Library/Application Support/karaoke."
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
  say "Installed. On this computer, open http://localhost:7800"
  say "If macOS asks about incoming connections, choose Allow so that phones can join."
}
case "$(uname -s)" in Linux) linux ;; Darwin) mac ;; *) die "On Windows, use the installer of the desktop app." ;; esac
