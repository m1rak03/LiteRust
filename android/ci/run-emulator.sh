#!/usr/bin/env bash
# For the disposable, dedicated GitHub runner/AVD only. Never run "am force-stop"
# or install a test build against an unauthenticated developer/personal device.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && -n ${RUNNER_TEMP:-} && ${ANDROID_SERIAL:-} == emulator-5554 ]]
sdk=${ANDROID_HOME:?}
root=$(cd "$(dirname "$0")/../.." && pwd)
logs=${ANDROID_ALPHA_LOGS:?}
mkdir -p "$logs"
apk="$root/android/app/build/outputs/apk/debug/app-debug.apk"
testapk="$root/android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk"
pkg=com.literust.browser
runner="$pkg.test/androidx.test.runner.AndroidJUnitRunner"
adb="$sdk/platform-tools/adb"
emulator="$sdk/emulator/emulator"
avdmanager="$sdk/cmdline-tools/latest/bin/avdmanager"
cmd() { "$adb" -s "$ANDROID_SERIAL" "$@"; }
[[ -s "$apk" && -s "$testapk" && -r /dev/kvm && -w /dev/kvm ]]
"$emulator" -accel-check
export ANDROID_AVD_HOME
ANDROID_AVD_HOME=$(mktemp -d "$RUNNER_TEMP/literust-avd.XXXXXXXX")
avd="literust_alpha_ci"
# The name is in a new private ANDROID_AVD_HOME: no existing AVD is reused.
"$avdmanager" create avd --name "$avd" --package 'system-images;android-35;google_apis;x86_64' --device pixel_6 <<<no
if "$adb" devices | grep -q '^emulator-5554[[:space:]]'; then
    echo "An emulator already owns the requested serial" >&2; exit 1
fi
"$emulator" -avd "$avd" -port 5554 -no-window -noaudio -no-boot-anim -no-snapshot \
    -accel on -gpu swiftshader_indirect -cores 2 -memory 2304 -camera-back none -camera-front none \
    >"$logs/emulator.txt" 2>&1 &
emu_pid=$!
# Kill only our child, never user devices or arbitrary running emulators.
trap 'kill "$emu_pid" 2>/dev/null || true; wait "$emu_pid" 2>/dev/null || true' EXIT
timeout 180 "$adb" -s "$ANDROID_SERIAL" wait-for-device
deadline=$((SECONDS+300))
until [[ "$(cmd shell getprop sys.boot_completed | tr -d '\r')" == 1 ]]; do
    kill -0 "$emu_pid"
    (( SECONDS < deadline )) || { echo 'Emulator boot deadline exceeded' >&2; exit 1; }
    sleep 2
done
[[ "$(cmd emu avd name | head -n1 | tr -d '\r')" == "$avd" ]]
[[ "$(cmd shell getprop ro.build.version.sdk | tr -d '\r')" == 35 ]]
[[ "$(cmd shell getprop ro.product.cpu.abi | tr -d '\r')" == x86_64 ]]
cmd shell wm dismiss-keyguard
cmd shell settings put global window_animation_scale 0
cmd shell settings put global transition_animation_scale 0
cmd shell settings put global animator_duration_scale 0
# Only loopback is needed by the owned WebView tests. No public test endpoint.
cmd shell cmd connectivity airplane-mode enable
cmd shell svc wifi disable
cmd shell svc data disable
[[ "$(cmd shell settings get global airplane_mode_on | tr -d '\r')" == 1 ]]
cmd shell dumpsys webviewupdate > "$logs/webview-provider.txt"
grep -E 'Current WebView package .*\([^,]+, [^)]+' "$logs/webview-provider.txt"
if cmd shell pm list packages | tr -d '\r' | grep -Fx "package:$pkg" >/dev/null; then
    echo 'Expected a clean emulator; refusing to touch an existing app' >&2; exit 1
fi
cmd install -t "$apk"
cmd install -t "$testapk"
verify_installed() {
    local id=$1 input=$2 path
    path=$(cmd shell pm path "$id" | tr -d '\r')
    [[ "$path" == package:/data/app/*/base.apk && "$path" != *$'\n'* ]]
    cmd pull "${path#package:}" "$RUNNER_TEMP/$id-installed.apk"
    cmp --silent "$input" "$RUNNER_TEMP/$id-installed.apk"
}
verify_installed "$pkg" "$apk"
verify_installed "$pkg.test" "$testapk"
sha=$(sha256sum "$apk" | cut -d' ' -f1)
test_sha=$(sha256sum "$testapk" | cut -d' ' -f1)
cmd shell pm list instrumentation | tr -d '\r' | grep -Fx "instrumentation:$runner (target=$pkg)"
phase() {
    local name=$1 classes=$2
    timeout 420 "$adb" -s "$ANDROID_SERIAL" shell am instrument -w -r \
        -e literustDisposable 1 -e class "$classes" "$runner" | tr -d '\r' | tee "$logs/$name.txt"
    python3 "$root/android/ci/verify-instrumentation.py" "$name" "$logs/$name.txt" | tee "$logs/$name-pass.txt"
}
phase warm "$pkg.BrowserStoreTest,$pkg.BrowserAcceptanceTest"
cmd shell am force-stop "$pkg"
[[ "$(cmd get-state)" == device && -z "$(cmd shell pidof "$pkg" || true)" ]]
phase cold "$pkg.BrowserColdStartTest"
{
    echo "commit=$GITHUB_SHA"
    echo "workflow_run=$GITHUB_RUN_ID attempt=$GITHUB_RUN_ATTEMPT"
    echo "package=$pkg version=0.23.0-android.alpha.1 versionCode=230001"
    echo "test build, disposable CI debug signature (not production signing)"
    echo "apk_sha256=$sha installed_base_apk_sha256=$sha"
    echo "test_apk_sha256=$test_sha installed_test_base_apk_sha256=$test_sha"
    echo 'compileSdk=35 targetSdk=35 minSdk=24 buildTools=35.0.0 ndk=27.0.12077973'
    echo 'AGP=8.9.2 Kotlin=2.1.20'
    grep '^Gradle ' "$logs/gradle-version.txt"
    rustc -Vv
    cargo -V
    java -version 2>&1
    javac -version
    for component in platforms/android-35 platform-tools build-tools/35.0.0 ndk/27.0.12077973 emulator system-images/android-35/google_apis/x86_64; do
        revision=$(sed -nE 's/^Pkg\.Revision[[:space:]]*=[[:space:]]*(.*)/\1/p' "$sdk/$component/source.properties")
        [[ -n "$revision" ]]
        echo "sdk_component=$component actual_revision=$revision"
    done
    grep '^PASS: .*native core' "$logs/apk-check.txt"
    echo 'apk_abis=arm64-v8a,x86_64; instrumented ABI=x86_64 (arm64 device not tested)'
    echo "emulator_sdk=$(cmd shell getprop ro.build.version.sdk)"
    echo "emulator_fingerprint=$(cmd shell getprop ro.build.fingerprint)"
    grep 'Current WebView package' "$logs/webview-provider.txt"
    echo 'guest airplane mode ON; tests use loopback; no VPN included'
    cat "$logs/warm-pass.txt" "$logs/cold-pass.txt"
} | tee "$logs/provenance.txt"
