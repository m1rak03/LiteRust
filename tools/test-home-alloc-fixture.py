#!/usr/bin/env python3
"""Compare two owned renderer-instrumented runs without inferring physical RAM."""
import json
import sys
from pathlib import Path

KEYS = {(f"{lang}-{priv}-{count}", trial) for lang in ("ru", "en") for priv in ("true", "false") for count in (0, 7, 150) for trial in range(1, 5)}
FIELDS = {"key", "trial", "language", "private", "bookmarks", "html_bytes", "template_bytes", "allocs", "requested_bytes", "reallocs", "realloc_requested_bytes"}


def read_rows(path: Path):
    rows = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        row = json.loads(line)
        assert set(row) == FIELDS, "unexpected fixture fields"
        key = (row["key"], row["trial"])
        assert key in KEYS and key not in rows, "wrong/duplicate fixture identity"
        assert row["language"] in ("ru", "en") and type(row["private"]) is bool
        assert row["key"] == f'{row["language"]}-{str(row["private"]).lower()}-{row["bookmarks"]}'
        for name in FIELDS - {"key", "language", "private"}:
            assert type(row[name]) is int and row[name] >= 0, f"invalid {name}"
        rows[key] = row
    assert set(rows) == KEYS, "missing synthetic fixture"
    return rows


def verify(a_log: Path, a_root: Path, b_log: Path, b_root: Path):
    a, b = read_rows(a_log), read_rows(b_log)
    names = {k + ".html" for k, _ in KEYS}
    for d in (a_root, b_root):
        assert {p.name for p in d.iterdir()} == names, "unexpected snapshot directory"
    for name in sorted(names):
        assert (a_root/name).read_bytes() == (b_root/name).read_bytes(), f"Home HTML differs: {name}"
    for key in sorted(KEYS):
        x, y = a[key], b[key]
        assert {k: x[k] for k in FIELDS - {"allocs", "requested_bytes"}} == {k: y[k] for k in FIELDS - {"allocs", "requested_bytes"}}, f"other measurements or identity changed: {key}"
        assert x["template_bytes"] > 0 and x["html_bytes"] == (a_root/(key[0]+".html")).stat().st_size
        expected = (1, x["template_bytes"]) if x["language"] == "ru" else (0, 0)
        delta = (x["allocs"] - y["allocs"], x["requested_bytes"] - y["requested_bytes"])
        assert delta == expected, f"owned template allocation reduction not proven: {key}: {delta} != {expected}"
    print(f"PASS {len(KEYS)} paired renderer calls; {len(names)} byte-identical full HTML snapshots")
    print("RU avoids exactly one template allocation; EN and reallocations unchanged")
    print("Requested transient allocator bytes only; no WebView2, committed RAM or latency claim")


if __name__ == "__main__":
    if len(sys.argv) != 5:
        raise SystemExit("usage: test-home-alloc-fixture.py A.jsonl A-dir B.jsonl B-dir")
    verify(*(Path(p) for p in sys.argv[1:]))
