#!/usr/bin/env bash
# Builds everything: wasm, web app, server, desktop app, installers. The results are in dist/.
# Usage: scripts/build.sh [--skip wasm,web,server,desktop] [--jobs N] [--out FOLDER] [--no-bundle]
# --no-bundle compiles the desktop app without installers. Used by packaging/arch.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
skip="" out="$root/dist" bundle=1
while [ $# -gt 0 ]; do
  case "$1" in
    --skip) skip=",$2,"; shift 2 ;;
    --jobs) export CARGO_BUILD_JOBS="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --no-bundle) bundle=; shift ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$(uname -s)" in
  Linux) os=linux; bundles=deb,appimage ;;
  Darwin) os=macos; bundles=app,dmg ;;
  *) echo "On Windows, use scripts/build.ps1" >&2; exit 2 ;;
esac
case "$(uname -m)" in x86_64 | amd64) arch=x64 ;; arm64 | aarch64) arch=arm64 ;; *) arch="$(uname -m)" ;; esac
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}" CARGO_INCREMENTAL=0
want() { case "$skip" in *",$1,"*) return 1 ;; esac; }
step() { printf '\n[%ss] %s\n' "$SECONDS" "$1"; }
need() { command -v "$1" >/dev/null || { echo "$1 was not found. $2" >&2; exit 1; }; }
need cargo "Install Rust: https://rustup.rs"
need node "Install Node.js 22 or newer: https://nodejs.org"
need pnpm "Run npm install -g pnpm"

cd "$root"
# Keep this computer's username out of source paths in error messages. build-wasm.sh sets its own
flags="$(printf '%s\037' "--remap-path-prefix=$root=/karaoke" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" "--remap-path-prefix=$(rustc --print sysroot)=/rust")"
export CARGO_ENCODED_RUSTFLAGS="${flags%?}"
version="$(sed -n 's/.*"version": "\([^"]*\)".*/\1/p' apps/desktop/src-tauri/tauri.conf.json | head -1)"
mkdir -p "$out"

if want wasm; then step "WebAssembly"; bash scripts/build-wasm.sh; fi
if want web; then step "Web app"; (cd web && pnpm install --frozen-lockfile && node ../scripts/licenses.mjs && pnpm build); fi
# The server packs web/dist into the executable; without it, only a notice page is shown.
[ -f web/dist/index.html ] || { echo "web/dist does not exist. Do not skip web" >&2; exit 1; }

if want server; then
  step "Server"
  cargo build --release --locked -p kara-server
  stage="$CARGO_TARGET_DIR/server-package/karaoke-server"
  rm -rf "$stage"; mkdir -p "$stage"
  cp "$CARGO_TARGET_DIR/release/karaoke-server" docs/INSTALL.md docs/INSTALL.zh-TW.md web/public/licenses.txt "$stage/"
  cp packaging/unix/install.sh "$stage/"
  if [ "$os" = linux ]; then cp packaging/linux/karaoke.service packaging/linux/kiosk.sh packaging/linux/karaoke-kiosk.service "$stage/"; fi
  tar -czf "$out/karaoke-server-$version-$os-$arch.tar.gz" -C "$(dirname "$stage")" karaoke-server
fi

if want desktop && [ -z "$bundle" ]; then
  step "Desktop app"
  (cd apps/desktop && pnpm install --frozen-lockfile && pnpm tauri build --no-bundle --ci)
elif want desktop; then
  step "Desktop app and installers"
  (cd apps/desktop && pnpm install --frozen-lockfile && pnpm tauri build --bundles "$bundles" --ci)
  # Give the installer an English filename, so uploading it to various platforms does not garble it.
  find "$CARGO_TARGET_DIR/release/bundle" -type f \( -name "*_${version}_*.deb" -o -name "*_${version}_*.AppImage" -o -name "*_${version}_*.dmg" \) | while read -r f; do
    cp "$f" "$out/karaoke-$version-$os-$arch.${f##*.}"
  done
  # The file for automatic updates: a macOS update replaces the whole .app and does not use a disk
  # image.
  if [ "$os" = macos ]; then tar -czf "$out/karaoke-$version-$os-$arch.app.tar.gz" -C "$CARGO_TARGET_DIR/release/bundle/macos" KeyUp.app; fi
fi

[ -n "$bundle" ] || exit 0
cd "$out"
sum="sha256sum"; command -v sha256sum >/dev/null || sum="shasum -a 256"
find . -maxdepth 1 -type f -name "*$version*" | sed 's|^\./||' | sort | while read -r f; do $sum "$f"; done > SHA256SUMS.txt
step "Done: $out"
ls -lh "$out"
