#!/usr/bin/env bash
set -euo pipefail
android=$(cd "$(dirname "$0")/.." && pwd)
out=${1:?pass generated jniLibs directory}
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?set ANDROID_HOME to the Android SDK}}
ndk="$sdk/ndk/27.0.12077973"
grep -Eq '^Pkg\.Revision[[:space:]]*=[[:space:]]*27\.0\.12077973[[:space:]]*$' "$ndk/source.properties"
tool="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
[[ -x "$tool/llvm-ar" && -x "$tool/llvm-readelf" ]] || { echo 'Build requires Linux x86_64 and the pinned NDK.' >&2; exit 1; }
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$android/build/cargo-target}"
mkdir -p "$CARGO_TARGET_DIR"
CARGO_TARGET_DIR=$(cd "$CARGO_TARGET_DIR" && pwd)
for pair in aarch64-linux-android:arm64-v8a x86_64-linux-android:x86_64; do
    target=${pair%:*}
    abi=${pair#*:}
    lower=${target//-/_}
    upper=${lower^^}
    cc="$tool/${target}24-clang"
    [[ -x "$cc" ]]
    env "CC_$lower=$cc" "AR_$lower=$tool/llvm-ar" \
        "CARGO_TARGET_${upper}_LINKER=$cc" \
        "CARGO_TARGET_${upper}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384" \
        cargo build --locked --release --manifest-path "$android/native/Cargo.toml" --target "$target"
    lib="$CARGO_TARGET_DIR/$target/release/libliterust_android_core.so"
    [[ -s "$lib" ]]
    case "$abi" in
        arm64-v8a) machine=AArch64 ;;
        x86_64) machine='Advanced Micro Devices X86-64' ;;
    esac
    "$tool/llvm-readelf" -h "$lib" | grep -F "Machine:" | grep -F "$machine" >/dev/null
    install -Dm644 "$lib" "$out/$abi/libliterust_android_core.so"
done
