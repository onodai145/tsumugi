#!/usr/bin/env bash
# usage: build-android.sh <NDK path> <feature> [target...]
set -euo pipefail
ndk=$1 feature=$2; shift 2
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
export ANDROID_NDK_ROOT=$ndk ANDROID_NDK_HOME=$ndk NDK_HOME=$ndk ANDROID_PLATFORM=android-26
cd "$(dirname "$0")"
for target in "$@"; do
  case $target in
    armv7-linux-androideabi) clang=armv7a-linux-androideabi26-clang ;;
    *) clang=${target}26-clang ;;
  esac
  u=${target//-/_}
  export "CC_$u=$bin/$clang" "CXX_$u=$bin/$clang++" "AR_$u=$bin/llvm-ar"
  export "CARGO_TARGET_${u^^}_LINKER=$bin/$clang"
  export "BINDGEN_EXTRA_CLANG_ARGS_$u=--sysroot=$ndk/toolchains/llvm/prebuilt/linux-x86_64/sysroot"
  if out=$(cargo build --release --features "$feature" --target "$target" 2>&1); then
    so=target/$target/release/plugin-engine-spike
    echo "OK   $feature $target NEEDED: $("$bin/llvm-readelf" -d "$so" | grep NEEDED | sed -E 's/.*\[(.*)\]/\1/' | tr '\n' ' ')"
  else
    echo "FAIL $feature $target"; echo "$out" | grep -E "^error|error:|warning: unused" -A6 | head -30
  fi
done
