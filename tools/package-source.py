"""Build a source ZIP from a clean Git checkout without network access (Python 3.11+)."""
import argparse
import hashlib
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tempfile
import zipfile

from release_metadata import ROOT, check_output_target, git, metadata_from_toml

SKIP = {'target', '.git', 'node_modules', 'audit-logs', '__pycache__', 'release-source', 'legacy'}


def pack(root, output):
    output = output.resolve()
    if output == root or root in output.parents:
        raise ValueError('Output directory must be outside the source tree')
    if Path(git(root, 'rev-parse', '--show-toplevel').stdout.strip()).resolve() != root:
        raise ValueError('A source checkout at its Git root is required')
    commit = git(root, 'rev-parse', '--verify', 'HEAD^{commit}').stdout.strip()
    if (git(root, 'diff', '--quiet', '--cached', commit, '--', check=False).returncode
            or git(root, 'diff', '--quiet', '--', check=False).returncode):
        raise ValueError('Commit tracked changes before building a release source archive')
    meta = metadata_from_toml(git(root, 'show', commit + ':Cargo.toml').stdout,
                              git(root, 'show', commit + ':Cargo.lock').stdout)
    archive = output / meta['source']
    checksum = archive.with_suffix('.zip.sha256')
    output.mkdir(parents=True, exist_ok=True)
    for target in (archive, checksum):
        check_output_target(target)
    # Use immutable Git objects, not local build products, mtimes or autocrlf conversions.
    command = ['git', '-C', str(root)]
    entries = subprocess.check_output(command + ['ls-tree', '-r', '-z', commit]).split(b'\0')
    with tempfile.TemporaryDirectory(dir=output) as temp:
        staged = Path(temp) / archive.name
        # Reject case collisions in the included Git tree before publishing a
        # ZIP: Windows extraction cannot represent two paths that differ only
        # in case, even if a Linux checkout and the ZIP CRC check accept both.
        windows_paths = {}
        with zipfile.ZipFile(staged, 'w') as z:
            for entry in filter(None, entries):
                header, raw_path = entry.split(b'\t', 1)
                mode, kind, oid = header.split()
                path = PurePosixPath(raw_path.decode('utf-8'))
                if (kind != b'blob' or mode not in (b'100644', b'100755')
                        or path.as_posix().casefold() == 'vendor/xray/xray.exe'
                        or SKIP.intersection(path.parts) or path.suffix in {'.pyc', '.pending', '.log'}):
                    continue
                for part in (*reversed(path.parents), path):
                    if part == PurePosixPath('.'):
                        continue
                    spelling = part.as_posix()
                    previous = windows_paths.setdefault(spelling.casefold(), spelling)
                    if previous != spelling:
                        raise ValueError(f'Cannot archive case-colliding source paths: {previous!r}, {spelling!r}')
                info = zipfile.ZipInfo('literust-browser/' + path.as_posix())  # fixed ZIP epoch
                info.create_system = 3  # same Unix permissions when writing on Windows
                info.external_attr = int(mode, 8) << 16
                blob = subprocess.check_output(command + ['cat-file', 'blob', oid.decode('ascii')])
                z.writestr(info, blob, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)
        with zipfile.ZipFile(staged) as z:
            broken = z.testzip()
            if broken:
                raise ValueError(f'Archive verification failed: {broken}')
        with staged.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        staged_sum = Path(temp) / checksum.name
        staged_sum.write_bytes(f'{digest}  {archive.name}\n'.encode('ascii'))
        # Keep the old archive untouched until its checksum can be installed.
        # On an ordinary replace failure only the small sidecar needs rollback.
        previous_sum = Path(temp) / 'previous.sha256'
        if checksum.exists():
            shutil.copy2(checksum, previous_sum)
        staged_sum.replace(checksum)
        try:
            staged.replace(archive)
        except OSError:
            if previous_sum.exists():
                previous_sum.replace(checksum)
            else:
                checksum.unlink()
            raise
    print(archive)
    print(f'{archive.stat().st_size} bytes; SHA-256 {digest}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output-dir', type=Path, default=ROOT.parent / 'output')
    args = parser.parse_args()
    try:
        pack(ROOT, args.output_dir)
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(f'Source packaging error: {exc}')
