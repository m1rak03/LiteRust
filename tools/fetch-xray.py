"""Stage LiteRust's pinned Windows x64 Xray executable at build time (no runtime download)."""
import argparse
import hashlib
import http.client
from pathlib import Path
import stat
import sys
import tempfile
from urllib.parse import urlsplit
from urllib.request import build_opener, HTTPRedirectHandler, Request
import zipfile
import zlib


VERSION = "v26.11.9"
ARCHIVE_URL = f"https://github.com/XTLS/Xray-core/releases/download/{VERSION}/Xray-windows-64.zip"
# Pins belong to this build, not to a checksum file downloaded alongside the asset.
ARCHIVE_SHA256 = "1262522266337b824f07beb8e1375786b437683b3890105469088f8e17e0a69d"
ARCHIVE_SIZE = 16_697_596
EXE_SHA256 = "1ca7a2cf61ba2c5d20b21a80d405b57933939751081cb289f07bd8ddf7cc3185"
EXE_SIZE = 34_864_640
CHUNK = 256 * 1024
VENDOR_EXE = Path(__file__).resolve().parents[1] / "vendor" / "xray" / "xray.exe"


class ReleaseRedirect(HTTPRedirectHandler):
    """Only allow GitHub's HTTPS release-asset transport; never downgrade."""
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        url = urlsplit(newurl)
        if url.scheme != "https" or url.netloc.lower() not in {
            "github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com",
        }:
            raise ValueError("unexpected redirect for Xray release asset")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


class IntegrityError(ValueError):
    pass


def copy_verified(source, dest, size, digest, label):
    total = 0
    sha = hashlib.sha256()
    while True:
        data = source.read(min(CHUNK, size - total + 1))
        if not data:
            break
        total += len(data)
        if total > size:
            raise IntegrityError(f"{label} exceeds pinned size")
        sha.update(data)
        if dest is not None:
            dest.write(data)
    if total != size:
        raise IntegrityError(f"{label} does not match pinned size")
    if sha.hexdigest() != digest:
        raise IntegrityError(f"{label} SHA-256 mismatch")


def check_output(output):
    if output.resolve() == VENDOR_EXE.resolve():
        raise ValueError("use a build staging path, not the repository's vendor executable")
    if output.is_symlink() or (output.exists() and not output.is_file()):
        raise ValueError("Xray output must be a regular file")


def install_from_archive(source, output):
    check_output(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    # Never parse unverified ZIP bytes or expose a partially verified destination.
    with tempfile.TemporaryFile() as archive:
        copy_verified(source, archive, ARCHIVE_SIZE, ARCHIVE_SHA256, "Xray archive")
        archive.seek(0)
        with zipfile.ZipFile(archive) as bundle:
            matches = [
                i for i in bundle.infolist()
                if i.filename.replace("\\", "/").rstrip("/").rsplit("/", 1)[-1].casefold() == "xray.exe"
            ]
            if len(matches) != 1 or matches[0].orig_filename != "xray.exe":
                raise ValueError("expected exactly one root xray.exe")
            info = matches[0]
            kind = stat.S_IFMT(info.external_attr >> 16)
            if (info.file_size != EXE_SIZE or info.flag_bits & 1 or info.external_attr & 0x10
                    or (info.create_system == 3 and kind not in (0, stat.S_IFREG))):
                raise ValueError("unexpected xray.exe size or file type")
            # Ignore all other members. Do not construct any path from an archive name.
            with tempfile.TemporaryDirectory(dir=output.parent) as temp:
                staged = Path(temp) / "verified.exe"
                with bundle.open(info) as entry, staged.open("xb") as dest:
                    copy_verified(entry, dest, EXE_SIZE, EXE_SHA256, "xray.exe")
                staged.replace(output)


def stage(output):
    check_output(output)
    # Repeated packaging checks may reuse only verified bytes at the requested staging path.
    if output.is_file() and output.stat().st_size == EXE_SIZE:
        try:
            with output.open("rb") as cache:
                copy_verified(cache, None, EXE_SIZE, EXE_SHA256, "staged xray.exe")
            return
        except IntegrityError:
            pass  # A stale/corrupt staging file is not a fallback if the fetch fails.
    request = Request(ARCHIVE_URL, headers={"Accept-Encoding": "identity", "User-Agent": "LiteRust-build"})
    with build_opener(ReleaseRedirect()).open(request, timeout=45) as response:
        install_from_archive(response, output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True, help="build staging path for xray.exe")
    output = parser.parse_args().output
    stage(output)
    print(f"Verified Xray {VERSION} Windows x64: {output} (SHA-256 {EXE_SHA256})")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, EOFError, RuntimeError, http.client.HTTPException,
            zipfile.BadZipFile, zlib.error) as exc:
        sys.exit(f"Could not stage verified Xray: {exc}")
