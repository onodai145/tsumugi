#!/usr/bin/env bash
# プラグインのゲスト(wasm、Issue #559)をビルドして src-tauri/plugin-guest/dist/guest.wasm に置く。
# 設計: docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md
#
# ゲストの C(QuickJS)は wasi-sdk 24.0 の clang でビルドする。`rquickjs-sys` は、環境変数 WASI_SDK が
# 無いと wasi-sdk を GitHub から curl で取得して検証せずに使うので、ここで版と SHA-256 を固定して
# 取得・検証し、WASI_SDK に渡す。ハッシュは公式の配布元から自分で取得して計算した値(公式のチェックサムは見当たらない)。
# Windows は、自分で入れた wasi-sdk 24.0 を WASI_SDK に渡す(ハッシュは未固定)。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
guest="$root/src-tauri/plugin-guest"
sdk_version="24.0"
sdk_tag="wasi-sdk-24"

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

if [ ! -d "$(rustc --print target-libdir --target wasm32-wasip1 2>/dev/null)" ]; then
  echo "rustup target add wasm32-wasip1 を実行してください" >&2
  exit 1
fi

if [ -z "${WASI_SDK:-}" ]; then
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) sdk_name=x86_64-linux sdk_sha=c6c38aab56e5de88adf6c1ebc9c3ae8da72f88ec2b656fb024eda8d4167a0bc5 ;;
    Linux-aarch64) sdk_name=arm64-linux sdk_sha=ae6c1417ea161e54bc54c0a168976af57a0c6e53078857886057a71a0d928646 ;;
    Darwin-x86_64) sdk_name=x86_64-macos sdk_sha=4bfc274ae8b68c771dd93e32ad4bd695336ca46b585beb3b1260e5602dbc11a2 ;;
    Darwin-arm64) sdk_name=arm64-macos sdk_sha=aeae999396d5f5caa5ce419f52e83c35869d5fd21d40af80acba2c80f51b0b3a ;;
    *)
      echo "この環境では、wasi-sdk $sdk_version を自分で入れて、環境変数 WASI_SDK に指定してください" >&2
      exit 1
      ;;
  esac
  cache="$guest/target/wasi-sdk-$sdk_version"
  # 展開が終わった印(.verified)がなければ、取得し直す(途中で止まった展開を、再利用しない)。
  if [ ! -f "$cache/.verified" ]; then
    mkdir -p "$guest/target"
    archive="$guest/target/wasi-sdk-$sdk_version-$sdk_name.tar.gz"
    curl --fail --silent --show-error --location -o "$archive" \
      "https://github.com/WebAssembly/wasi-sdk/releases/download/$sdk_tag/wasi-sdk-$sdk_version-$sdk_name.tar.gz"
    echo "$sdk_sha  $archive" | sha256 -c - || { rm -f "$archive"; echo "wasi-sdk のハッシュが一致しません" >&2; exit 1; }
    rm -rf "$cache" "$cache.tmp"
    mkdir -p "$cache.tmp"
    tar -xzf "$archive" --strip-components 1 -C "$cache.tmp"
    touch "$cache.tmp/.verified"
    mv "$cache.tmp" "$cache"
  fi
  export WASI_SDK="$cache"
fi

export CARGO_TARGET_DIR="$guest/target/cargo"
# 利用者の RUSTFLAGS を、wasm のゲストに渡さない。x86 向けの指定(makepkg.conf の -Ctarget-cpu=native など)は、
# 大量の警告や、リンクの失敗の原因になる。空の CARGO_ENCODED_RUSTFLAGS は、RUSTFLAGS や Cargo の設定の
# rustflags より優先される。
export CARGO_ENCODED_RUSTFLAGS=""
cargo build --release --locked --manifest-path "$guest/Cargo.toml" --target wasm32-wasip1
mkdir -p "$guest/dist"
cp "$CARGO_TARGET_DIR/wasm32-wasip1/release/tsumugi_plugin_guest.wasm" "$guest/dist/guest.wasm"
sha256 "$guest/dist/guest.wasm"
