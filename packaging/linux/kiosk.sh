#!/usr/bin/env bash
# 專用主機：開機後直接以全螢幕顯示舞台，沒有桌面環境。
# 需要 cage 與 Chromium：sudo apt install cage chromium
# 安裝：sudo ./kiosk.sh --install    移除：sudo ./kiosk.sh --uninstall
set -euo pipefail
url="${KARAOKE_KIOSK_URL:-http://localhost:7800/stage}"
unit=/etc/systemd/system/karaoke-kiosk.service
here="$(cd "$(dirname "$0")" && pwd)"
root() { [ "$(id -u)" = 0 ] || { echo "請用 sudo 執行。" >&2; exit 1; }; }

case "${1:-run}" in
  --install)
    root
    command -v cage >/dev/null || { echo "請先安裝 cage 與 chromium。" >&2; exit 1; }
    command -v chromium >/dev/null || command -v chromium-browser >/dev/null || { echo "請先安裝 cage 與 chromium。" >&2; exit 1; }
    id karaoke-kiosk >/dev/null 2>&1 || useradd --create-home --shell /bin/bash karaoke-kiosk
    for g in video audio input render; do getent group "$g" >/dev/null && usermod -aG "$g" karaoke-kiosk; done
    install -m 0755 "$here/kiosk.sh" /usr/local/bin/karaoke-kiosk
    install -m 0644 "$here/karaoke-kiosk.service" "$unit"
    systemctl daemon-reload
    systemctl enable karaoke-kiosk
    systemctl set-default graphical.target
    echo "已安裝，重新開機後生效。按 Ctrl+Alt+F2 可以切換到文字主控台。"
    ;;
  --uninstall)
    root
    systemctl disable --now karaoke-kiosk 2>/dev/null || true
    rm -f "$unit" /usr/local/bin/karaoke-kiosk
    systemctl daemon-reload
    echo "已移除。"
    ;;
  run)
    # 等伺服器回應，避免第一個畫面是錯誤頁
    origin="$(printf '%s' "$url" | sed 's|^\(https\{0,1\}://[^/]*\).*|\1|')"
    for _ in $(seq 60); do curl -fsS -o /dev/null --max-time 2 "$origin/api/v1/info" 2>/dev/null && break; sleep 1; done
    browser="$(command -v chromium || command -v chromium-browser)"
    exec cage -s -- "$browser" --kiosk --ozone-platform=wayland --no-first-run --noerrdialogs --disable-infobars \
      --disable-session-crashed-bubble --autoplay-policy=no-user-gesture-required --user-data-dir="$HOME/.config/karaoke-kiosk" "$url"
    ;;
  *) echo "用法：$0 [--install|--uninstall]" >&2; exit 2 ;;
esac
