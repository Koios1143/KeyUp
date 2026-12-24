#!/usr/bin/env bash
# Builds kara-wasm into web/src/stage/engine/wasm. Tools go to .cache/tools.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
command -v cygpath >/dev/null && root="$(cygpath -m "$root")"
cd "$root"
out="web/src/stage/engine/wasm"
target="${CARGO_TARGET_DIR:-$root/target}"
export CARGO_INCREMENTAL=0
# Stripping here would hide the enabled features from wasm-bindgen, which strips names itself.
export CARGO_PROFILE_RELEASE_STRIP=none
# The remaps keep the user name in local paths out of the published file.
flags="$(printf '%s\037' -C target-feature=+simd128 "--remap-path-prefix=$root=/karaoke" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" "--remap-path-prefix=$(rustc --print sysroot)=/rust")"

if command -v rustup >/dev/null && ! rustup target list --installed | grep -qx wasm32-unknown-unknown; then
  rustup target add wasm32-unknown-unknown
fi
CARGO_ENCODED_RUSTFLAGS="${flags%?}" cargo build -p kara-wasm --release --locked --target wasm32-unknown-unknown

# The command line tool must match the library exactly.
version="$(cargo metadata --locked --format-version 1 --filter-platform wasm32-unknown-unknown | sed -n 's/.*"name":"wasm-bindgen","version":"\([^"]*\)".*/\1/p')"
[ -n "$version" ] || { echo "wasm-bindgen version not found" >&2; exit 1; }
tool="$root/.cache/tools/wasm-bindgen-$version"
if ! "$tool/bin/wasm-bindgen" --version 2>/dev/null | grep -qF " $version"; then
  cargo install wasm-bindgen-cli --version "$version" --locked --root "$tool"
fi

mkdir -p "$out"
"$tool/bin/wasm-bindgen" "$target/wasm32-unknown-unknown/release/kara_wasm.wasm" --target web --out-dir "$out" --out-name kara --remove-name-section --remove-producers-section
cp crates/kara-wasm/js/text-codec.js "$out/text-codec.js"
{ echo "import './text-codec.js';"; cat "$out/kara.js"; } > "$out/kara.js.tmp"
mv "$out/kara.js.tmp" "$out/kara.js"
echo "$out/kara_bg.wasm: $(wc -c < "$out/kara_bg.wasm") bytes"
if command -v node >/dev/null; then node crates/kara-wasm/tests/smoke.mjs; fi
