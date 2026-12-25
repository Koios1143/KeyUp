#!/usr/bin/env bash
# 一次建置全部：wasm → 網頁 → 伺服器 → 桌面程式 → 安裝檔。成品在 dist/。
# 用法：scripts/build.sh [--skip wasm,web,server,desktop] [--jobs N] [--out 資料夾] [--no-bundle]
# --no-bundle：只編譯桌面程式，不製作安裝檔。packaging/arch 使用
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
skip="" out="$root/dist" bundle=1
while [ $# -gt 0 ]; do
  case "$1" in
    --skip) skip=",$2,"; shift 2 ;;
    --jobs) export CARGO_BUILD_JOBS="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --no-bundle) bundle=; shift ;;
    *) echo "不認得的參數：$1" >&2; exit 2 ;;
  esac
done
case "$(uname -s)" in
  Linux) os=linux; bundles=deb,appimage ;;
  Darwin) os=macos; bundles=app,dmg ;;
  *) echo "Windows 請用 scripts/build.ps1" >&2; exit 2 ;;
esac
case "$(uname -m)" in x86_64 | amd64) arch=x64 ;; arm64 | aarch64) arch=arm64 ;; *) arch="$(uname -m)" ;; esac
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}" CARGO_INCREMENTAL=0
want() { case "$skip" in *",$1,"*) return 1 ;; esac; }
step() { printf '\n[%ss] %s\n' "$SECONDS" "$1"; }
need() { command -v "$1" >/dev/null || { echo "找不到 $1。$2" >&2; exit 1; }; }
need cargo "請安裝 Rust：https://rustup.rs"
need node "請安裝 Node.js 22 以上：https://nodejs.org"
need pnpm "執行 npm install -g pnpm"

cd "$root"
# 錯誤訊息裡的原始碼路徑不帶出這台電腦的使用者名稱。build-wasm.sh 另外設定自己的
flags="$(printf '%s\037' "--remap-path-prefix=$root=/karaoke" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" "--remap-path-prefix=$(rustc --print sysroot)=/rust")"
export CARGO_ENCODED_RUSTFLAGS="${flags%?}"
version="$(sed -n 's/.*"version": "\([^"]*\)".*/\1/p' apps/desktop/src-tauri/tauri.conf.json | head -1)"
mkdir -p "$out"

if want wasm; then step "WebAssembly"; bash scripts/build-wasm.sh; fi
if want web; then step "網頁"; (cd web && pnpm install --frozen-lockfile && node ../scripts/licenses.mjs && pnpm build); fi
# 伺服器會把 web/dist 包進執行檔，沒有的話只會顯示提示頁。
[ -f web/dist/index.html ] || { echo "web/dist 不存在，請不要略過 web" >&2; exit 1; }

if want server; then
  step "伺服器"
  cargo build --release --locked -p kara-server
  stage="$CARGO_TARGET_DIR/server-package/karaoke-server"
  rm -rf "$stage"; mkdir -p "$stage"
  cp "$CARGO_TARGET_DIR/release/karaoke-server" docs/INSTALL.md docs/INSTALL.zh-TW.md web/public/licenses.txt "$stage/"
  cp packaging/unix/install.sh "$stage/"
  if [ "$os" = linux ]; then cp packaging/linux/karaoke.service packaging/linux/kiosk.sh packaging/linux/karaoke-kiosk.service "$stage/"; fi
  tar -czf "$out/karaoke-server-$version-$os-$arch.tar.gz" -C "$(dirname "$stage")" karaoke-server
fi

if want desktop && [ -z "$bundle" ]; then
  step "桌面程式"
  (cd apps/desktop && pnpm install --frozen-lockfile && pnpm tauri build --no-bundle --ci)
elif want desktop; then
  step "桌面程式與安裝檔"
  (cd apps/desktop && pnpm install --frozen-lockfile && pnpm tauri build --bundles "$bundles" --ci)
  # 安裝檔改用英文檔名，上傳到各種平台才不會變成亂碼。
  find "$CARGO_TARGET_DIR/release/bundle" -type f \( -name "*_${version}_*.deb" -o -name "*_${version}_*.AppImage" -o -name "*_${version}_*.dmg" \) | while read -r f; do
    cp "$f" "$out/karaoke-$version-$os-$arch.${f##*.}"
  done
  # 自動更新用的檔案：macOS 更新時換掉整個 .app，不使用磁碟映像。
  if [ "$os" = macos ]; then tar -czf "$out/karaoke-$version-$os-$arch.app.tar.gz" -C "$CARGO_TARGET_DIR/release/bundle/macos" KeyUp.app; fi
fi

[ -n "$bundle" ] || exit 0
cd "$out"
sum="sha256sum"; command -v sha256sum >/dev/null || sum="shasum -a 256"
find . -maxdepth 1 -type f -name "*$version*" | sed 's|^\./||' | sort | while read -r f; do $sum "$f"; done > SHA256SUMS.txt
step "完成：$out"
ls -lh "$out"
