"""Verify a local PDF emitted by the Office acceptance fixture; never prints it."""
import json
import math
from pathlib import Path
import sys
import unicodedata

from pypdf import PdfReader


def normalized(value):
    return " ".join(unicodedata.normalize("NFC", value).split())


def verify(filename):
    fixture = json.loads(Path(__file__).with_name("office-acceptance.fixture.json").read_text(encoding="utf-8"))
    size = filename.stat().st_size
    if not 0 < size <= 16 * 1024 * 1024:
        raise ValueError("Unexpected fixture file size")
    with filename.open("rb") as handle:
        pdf = PdfReader(handle, strict=True)
        if len(pdf.pages) != 1:
            raise ValueError("Expected exactly one fixture page")
        page = pdf.pages[0]
        if page.rotation % 360 != 0:
            raise ValueError("Expected an unrotated portrait fixture")
        for box in (page.mediabox, page.cropbox):
            dimensions = float(box.width), float(box.height)
            if not all(math.isfinite(x) and abs(x - mm * 72 / 25.4) <= 2
                       for x, mm in zip(dimensions, (210, 297))):
                raise ValueError("Expected visible portrait A4 page boxes")
        content = normalized(page.extract_text() or "")
        position = 0
        for expected in (fixture["title"], *fixture["paragraphs"]):
            expected = normalized(expected)
            index = content.find(expected, position)
            if index < 0:
                raise ValueError("Missing or misordered fixture text: " + expected)
            position = index + len(expected)
        for key in ("foreign", "otherWindow", "stale"):
            if normalized(fixture[key]) in content:
                raise ValueError("Rejected unexpected fixture marker: " + key)
    print("PASS portrait A4, one page, ordered Cyrillic title and both paragraphs; no foreign or stale marker")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: python tools/verify-office-acceptance-pdf.py path/to/office-fixture.pdf")
    verify(Path(sys.argv[1]))
