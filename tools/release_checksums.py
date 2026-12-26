"""Write SHA256SUMS.txt beside the verified installer, covering both release payloads."""
import argparse
import hashlib
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installer", type=Path)
    parser.add_argument("source_archive", type=Path)
    args = parser.parse_args()
    entries = []
    for path in (args.installer, args.source_archive):
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        entries.append(f"{digest}  {path.name}\n")
    # Read both payloads before writing; never emit an installer-only manifest.
    args.installer.with_name("SHA256SUMS.txt").write_text("".join(entries), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
