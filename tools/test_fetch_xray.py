"""Offline regression tests for the build-time Xray downloader, using synthetic ZIPs."""
import hashlib
import importlib.util
import io
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile


spec = importlib.util.spec_from_file_location("fetch_xray", Path(__file__).with_name("fetch-xray.py"))
fetch = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fetch)
EXE = b"fixture-xray-binary"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def bundle(*entries):
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w") as archive:
        for name, data in entries:
            archive.writestr(name, data)
    return output.getvalue()


class FetchXray(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.output = self.directory / "stage" / "xray.exe"
        self.output.parent.mkdir()
        self.output.write_bytes(b"previous verified build")

    def install(self, data, **overrides):
        # Only tests can substitute synthetic pins. The production CLI has no override.
        pins = dict(ARCHIVE_SIZE=len(data), ARCHIVE_SHA256=sha(data),
                    EXE_SIZE=len(EXE), EXE_SHA256=sha(EXE))
        pins.update(overrides)
        with patch.multiple(fetch, **pins):
            fetch.install_from_archive(io.BytesIO(data), self.output)

    def reject(self, data, error, **pins):
        with self.assertRaisesRegex((ValueError, zipfile.BadZipFile), error):
            self.install(data, **pins)
        self.assertEqual(self.output.read_bytes(), b"previous verified build")
        self.assertEqual(list(self.output.parent.iterdir()), [self.output])

    def test_only_exact_pinned_executable_materializes(self):
        data = bundle(("../escape", b"must never be extracted"), ("xray.exe", EXE))
        self.install(data)
        self.assertEqual(self.output.read_bytes(), EXE)
        self.assertFalse((self.directory / "escape").exists())
        self.assertEqual(list(self.output.parent.iterdir()), [self.output])

    def test_archive_hash_before_zip_parsing(self):
        self.reject(b"not even a ZIP", "archive SHA-256 mismatch", ARCHIVE_SHA256="0" * 64)

    def test_archive_bounds(self):
        data = bundle(("xray.exe", EXE))
        self.reject(data, "exceeds pinned size", ARCHIVE_SIZE=len(data) - 1)
        self.reject(data, "does not match pinned size", ARCHIVE_SIZE=len(data) + 1)

    def test_missing_corrupt_and_bad_crc(self):
        self.reject(bundle(("README", b"text")), "exactly one root")
        self.reject(b"not a zip", "not a zip file")
        self.reject(bundle(("xray.exe", EXE)).replace(EXE, b"Z" * len(EXE)), "CRC")

    def test_duplicates_and_path_aliases(self):
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            for alias in ("xray.exe", "XRAY.EXE", "inner/xray.exe", r"..\xray.exe"):
                with self.subTest(alias=alias):
                    self.reject(bundle(("xray.exe", EXE), (alias, EXE)), "exactly one root")
        self.reject(bundle(("folder/xray.exe", EXE)), "exactly one root")

    def test_wrong_executable_digest_or_size(self):
        self.reject(bundle(("xray.exe", EXE)), "xray.exe SHA-256 mismatch", EXE_SHA256="0" * 64)
        self.reject(bundle(("xray.exe", EXE * 2)), "unexpected xray.exe size")

    def test_executable_must_be_regular(self):
        link = zipfile.ZipInfo("xray.exe")
        link.create_system = 3
        link.external_attr = (stat.S_IFLNK | 0o777) << 16
        self.reject(bundle((link, EXE)), "file type")

    def test_output_directory_created(self):
        self.output = self.directory / "new" / "nested" / "xray.exe"
        self.install(bundle(("xray.exe", EXE)))
        self.assertEqual(self.output.read_bytes(), EXE)

    def test_reads_are_bounded_and_do_not_install_on_stream_error(self):
        class TruncatedStream:
            def read(self, size):
                if size > fetch.CHUNK:
                    raise AssertionError("unbounded read")
                raise OSError("connection interrupted")
        with self.assertRaisesRegex(OSError, "interrupted"):
            fetch.install_from_archive(TruncatedStream(), self.output)
        self.assertEqual(self.output.read_bytes(), b"previous verified build")

    def test_exact_cached_stage_is_offline(self):
        self.output.write_bytes(EXE)
        with patch.multiple(fetch, EXE_SIZE=len(EXE), EXE_SHA256=sha(EXE)), \
                patch.object(fetch, "build_opener", side_effect=AssertionError("unexpected download")):
            fetch.stage(self.output)
        self.assertEqual(self.output.read_bytes(), EXE)

    def test_stale_stage_is_not_a_fallback(self):
        invalid = b"X" * len(EXE)
        self.output.write_bytes(invalid)
        with patch.multiple(fetch, EXE_SIZE=len(EXE), EXE_SHA256=sha(EXE)), \
                patch.object(fetch, "build_opener", side_effect=OSError("network unavailable")), \
                self.assertRaisesRegex(OSError, "network unavailable"):
            fetch.stage(self.output)
        self.assertEqual(self.output.read_bytes(), invalid)

    def test_stale_stage_replaced_after_verified_download(self):
        data = bundle(("xray.exe", EXE))
        self.output.write_bytes(b"X" * len(EXE))
        with patch.multiple(fetch, ARCHIVE_SIZE=len(data), ARCHIVE_SHA256=sha(data),
                            EXE_SIZE=len(EXE), EXE_SHA256=sha(EXE)), \
                patch.object(fetch, "build_opener") as opener:
            opener.return_value.open.return_value = io.BytesIO(data)
            fetch.stage(self.output)
            request = opener.return_value.open.call_args.args[0]
            self.assertEqual(request.full_url, fetch.ARCHIVE_URL)
        self.assertEqual(self.output.read_bytes(), EXE)

    def test_refuses_vendored_binary_even_if_correct(self):
        self.output.write_bytes(EXE)
        with patch.multiple(fetch, EXE_SIZE=len(EXE), EXE_SHA256=sha(EXE), VENDOR_EXE=self.output), \
                self.assertRaisesRegex(ValueError, "vendor"):
            fetch.stage(self.output)
        self.assertEqual(self.output.read_bytes(), EXE)

    def test_only_github_https_redirects(self):
        for url in ("http://github.com/file", "https://github.com.attacker.invalid/file",
                    "https://github.com@attacker.invalid/file", "file:///tmp/file"):
            with self.subTest(url=url), self.assertRaisesRegex(ValueError, "unexpected redirect"):
                fetch.ReleaseRedirect().redirect_request(None, None, 302, "moved", {}, url)


if __name__ == "__main__":
    unittest.main()
