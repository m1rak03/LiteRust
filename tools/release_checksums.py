"""Write SHA256SUMS.txt beside the verified installer, covering both release payloads."""
import argparse
import hashlib
import os
from pathlib import Path
import sys
import tempfile

from release_metadata import ROOT, check_output_target, metadata


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installer", type=Path)
    parser.add_argument("source_archive", type=Path)
    args = parser.parse_args()
    meta = metadata(ROOT)
    target = args.installer.with_name("SHA256SUMS.txt")
    check_output_target(target)
    entries = []
    for path, name in [(args.installer, meta["installer"]), (args.source_archive, meta["source"])]:
        if path.name != name or path.is_symlink() or not path.is_file():
            raise ValueError(f"Expected regular release payload {name}: {path}")
        with path.open("rb") as stream:
            if os.fstat(stream.fileno()).st_size == 0:
                raise ValueError(f"Empty release payload: {path}")
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        entries.append(f"{digest}  {name}\n")
    # Keep an earlier verified manifest intact until both hashes and both rows are ready.
    with tempfile.TemporaryDirectory(dir=target.parent) as temp:
        staged = Path(temp) / target.name
        staged.write_bytes("".join(entries).encode("ascii"))
        staged.replace(target)


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyError, ValueError) as exc:
        sys.exit(f"Release checksum error: {exc}")
