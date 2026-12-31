#!/usr/bin/env python3
"""Inspect the actual signed APK, not just Gradle declarations. No external deps."""
import hashlib
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import zipfile

PACKAGE = "com.literust.browser"
VERSION = "0.23.0-android.alpha.1"


def check(condition, message):
    if not condition:
        raise ValueError(message)


def verify(path, build_tools):
    path = path.resolve(strict=True)
    subprocess.run([build_tools / "apksigner", "verify", "--verbose", "--print-certs", path], check=True)
    subprocess.run([build_tools / "zipalign", "-c", "-P", "16", "4", path], check=True)
    badging = subprocess.check_output([build_tools / "aapt", "dump", "badging", path], text=True)
    package_line = next(line for line in badging.splitlines() if line.startswith("package: "))
    for field, value in (("name", PACKAGE), ("versionCode", "230001"), ("versionName", VERSION)):
        check(re.search(rf"(?:^| ){field}='{re.escape(value)}'(?: |$)", package_line), f"unexpected {field}")
    check("sdkVersion:'24'" in badging and "targetSdkVersion:'35'" in badging, "unexpected SDK")
    check(f"launchable-activity: name='{PACKAGE}.MainActivity'" in badging, "unexpected launcher")
    permissions = re.findall(r"^uses-permission(?:-sdk-\d+)?: name='([^']+)'", badging, re.M)
    check(permissions == ["android.permission.INTERNET"], "unexpected requested permissions")
    machines = {"arm64-v8a": 183, "x86_64": 62}
    expected = {f"lib/{abi}/libliterust_android_core.so" for abi in machines}
    with zipfile.ZipFile(path) as apk:
        names = apk.namelist()
        check(len(set(names)) == len(names) and apk.testzip() is None, "damaged APK or duplicate member")
        check({n for n in names if n.startswith("lib/")} == expected, "unexpected/missing packaged native libraries")
        for abi, machine in machines.items():
            entry = apk.getinfo(f"lib/{abi}/libliterust_android_core.so")
            check(entry.compress_type == zipfile.ZIP_STORED, "native lib must be uncompressed and mmap-able")
            elf = apk.read(entry)
            check(elf[:6] == b"\x7fELF\x02\x01", "not a little-endian 64-bit ELF")
            kind, arch = struct.unpack_from("<HH", elf, 16)
            check(kind == 3 and arch == machine, f"wrong native library architecture: {abi}")
            phoff = struct.unpack_from("<Q", elf, 32)[0]
            phsize, phnum = struct.unpack_from("<HH", elf, 54)
            check(phsize >= 56 and phnum > 0 and phoff + phsize * phnum <= len(elf), "invalid program headers")
            load_align = [struct.unpack_from("<Q", elf, o + 48)[0] for o in
                          (phoff + phsize * i for i in range(phnum)) if struct.unpack_from("<I", elf, o)[0] == 1]
            check(load_align and min(load_align) >= 16384, f"non-16KiB aligned native load segment: {abi}")
            staged = (Path(__file__).resolve().parents[1] / "app/build/generated/literust/jniLibs"
                      / abi / "libliterust_android_core.so")
            check(staged.read_bytes() == elf, f"packaged native bytes differ from Cargo output: {abi}")
            readelf = build_tools.parent.parent / "ndk/27.0.12077973/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf"
            syms = subprocess.check_output([readelf, "--dyn-syms", "--wide", staged], text=True)
            required = {"Java_com_literust_browser_NativeNavigation_" + method for method in ("isSafeWebUrl", "resolve")}
            exposed = set(re.findall(r"\bFUNC\s+GLOBAL\s+DEFAULT\s+\d+\s+(Java_\w+)$", syms, re.M))
            check(exposed == required, f"wrong exported JNI entry points: {abi}")
            dynamic = subprocess.check_output([readelf, "-d", staged], text=True)
            needed = set(re.findall(r"\(NEEDED\).*?\[([^\]]+)\]", dynamic))
            check(needed == {"libc.so", "libdl.so"}, f"unexpected native runtime dependencies: {abi}: {needed}")
            print(f"PASS: {abi} native core ({len(elf)} bytes), ELF machine {machine}, 16KiB aligned; "
                  f"two JNI exports, NEEDED={','.join(sorted(needed))}, SHA256={hashlib.sha256(elf).hexdigest()}")
    print(f"PASS: {PACKAGE} {VERSION}, SDK 24/35, INTERNET only, APK SHA-256 {hashlib.sha256(path.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    sdk = os.environ.get("ANDROID_HOME") or os.environ["ANDROID_SDK_ROOT"]
    verify(Path(sys.argv[1]), Path(sdk) / "build-tools/35.0.0")
