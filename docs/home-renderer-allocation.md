# Owned Home template allocation fixture

Russian localization returns the input byte-for-byte; the renderer can retain
the newly assembled owned template instead of copying it. English still uses
the existing translation function. No caching or additional retained data is
introduced.

The optional `home_alloc_fixture` example measures allocations requested by
the actual Rust Home renderer in isolation, without starting a browser,
reading a profile, or fetching pages. It uses 12 synthetic cases (RU/EN,
private/normal, 0/7/150 bookmarks), 4 measured calls each, after warm-up.

To compare two exact source revisions, copy the identical
`examples/home_alloc_fixture.rs` file into each isolated checkout and use
different empty build targets and non-existing output directories. Example
from each checkout, with a matching locked toolchain:

```
CARGO_TARGET_DIR=/tmp/literust-home-A cargo run --locked --no-default-features --example home_alloc_fixture -- /tmp/literust-home-a-html > /tmp/literust-home-a.jsonl
# From the candidate checkout, use a different build target and output path.
CARGO_TARGET_DIR=/tmp/literust-home-B cargo run --locked --no-default-features --example home_alloc_fixture -- /tmp/literust-home-b-html > /tmp/literust-home-b.jsonl
python3 -B tools/test-home-alloc-fixture.py /tmp/literust-home-a.jsonl /tmp/literust-home-a-html /tmp/literust-home-b.jsonl /tmp/literust-home-b-html
```

This validator specifically requires exactly one fewer allocation of the
assembled template length on every RU case, unchanged EN and reallocations,
and byte-identical full output for all cases. Comparing the unfixed renderer
to itself must fail. Do not use this specific validator as a generic speed
score; future changes to the allocation path may need their own test.

Requested transient bytes and allocation calls are not process private commit,
working set, physical RAM, native WebView2 usage or latency. The fixture does
not imply a broader browser performance improvement.
