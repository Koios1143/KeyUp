#!/usr/bin/env bash
# Dedicated machine: shows the stage full screen after boot, without a desktop environment.
# Needs cage and Chromium: sudo apt install cage chromium
# Install: sudo ./kiosk.sh --install    Remove: sudo ./kiosk.sh --uninstall
set -euo pipefail
url="${KARAOKE_KIOSK_URL:-http://localhost:7800/stage}"
unit=/etc/systemd/system/karaoke-kiosk.service
here="$(cd "$(dirname "$0")" && pwd)"
root() { [ "$(id -u)" = 0 ] || { echo "Run this with sudo." >&2; exit 1; }; }

case "${1:-run}" in
  --install)
    root
    command -v cage >/dev/null || { echo "Install cage and chromium first." >&2; exit 1; }
    command -v chromium >/dev/null || command -v chromium-browser >/dev/null || { echo "Install cage and chromium first." >&2; exit 1; }
    id karaoke-kiosk >/dev/null 2>&1 || useradd --create-home --shell /bin/bash karaoke-kiosk
    for g in video audio input render; do getent group "$g" >/dev/null && usermod -aG "$g" karaoke-kiosk; done
    install -m 0755 "$here/kiosk.sh" /usr/local/bin/karaoke-kiosk
    install -m 0644 "$here/karaoke-kiosk.service" "$unit"
    systemctl daemon-reload
    systemctl enable karaoke-kiosk
    systemctl set-default graphical.target
    echo "Installed. It starts after the next reboot. Ctrl+Alt+F2 switches to a text console."
    ;;
  --uninstall)
    root
    systemctl disable --now karaoke-kiosk 2>/dev/null || true
    rm -f "$unit" /usr/local/bin/karaoke-kiosk
    systemctl daemon-reload
    echo "Removed."
    ;;
  run)
    # Wait for the server, so that the first screen is not an error page
    origin="$(printf '%s' "$url" | sed 's|^\(https\{0,1\}://[^/]*\).*|\1|')"
    for _ in $(seq 60); do curl -fsS -o /dev/null --max-time 2 "$origin/api/v1/info" 2>/dev/null && break; sleep 1; done
    browser="$(command -v chromium || command -v chromium-browser)"
    exec cage -s -- "$browser" --kiosk --ozone-platform=wayland --no-first-run --noerrdialogs --disable-infobars \
      --disable-session-crashed-bubble --autoplay-policy=no-user-gesture-required --user-data-dir="$HOME/.config/karaoke-kiosk" "$url"
    ;;
  *) echo "Usage: $0 [--install|--uninstall]" >&2; exit 2 ;;
esac
