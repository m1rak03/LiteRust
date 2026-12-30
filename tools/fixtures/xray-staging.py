"""Inert stand-in copied to an isolated fixture's tools/fetch-xray.py; never executes/downloads Xray."""
from pathlib import Path
import sys


def main():
    root = Path(__file__).resolve().parents[1]
    # Fixture callers must explicitly stage these marker bytes at this location.
    if len(sys.argv) != 3 or sys.argv[1] != '--output':
        return 1
    path = Path(sys.argv[2]).resolve()
    return 0 if (path == root / 'target/release/xray.exe'
                 and path.read_bytes() == b'inert Xray fixture') else 1


if __name__ == '__main__':
    sys.exit(main())
