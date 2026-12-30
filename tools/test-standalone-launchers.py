"""Run both extraction suites plus an argv/cache smoke of the production launcher.

Uses self-authored inert fixtures, never vendor executables or a real installer.
Requires rustc in PATH. Uses the real native main on Windows; a host-only main
calls the unchanged run() on Unix, where Windows GUI error handling is unavailable.
"""
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile
import time
import unittest
from unittest import mock

PACK = Path(__file__).resolve().parents[1] / 'packaging'
_WINDOWS_FIXTURE_RETRY = os.name == 'nt'


def cleanup_owned_fixture(temp):
    # The production launcher deliberately spawns an independent process. Its
    # inert recorder can publish args.bin just before Windows releases the
    # extracted executable image. Retry only this owned TemporaryDirectory's
    # transient Windows access/sharing/lock failures for at most five seconds
    # of waits; all other failures (including persistent locks) remain errors.
    for attempt in range(51):
        try:
            temp.cleanup()
            return
        except PermissionError as error:
            if (not _WINDOWS_FIXTURE_RETRY or getattr(error, 'winerror', None) not in (5, 32, 33)
                    or attempt == 50):
                raise
            time.sleep(.1)


class StandaloneLaunchers(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(cleanup_owned_fixture, temp)
        self.root = Path(temp.name)
        self.pack = self.root / 'packaging'
        shutil.copytree(PACK, self.pack, ignore=shutil.ignore_patterns('*.exe', '*.dll'))
        license_dir = self.root / 'vendor' / 'xray'
        license_dir.mkdir(parents=True)
        for name in ('LICENSE', 'SOURCE.txt'):
            shutil.copyfile(PACK.parent / 'vendor/xray' / name, license_dir / name)
        self.payload = self.root / 'fake-browser'
        self.payload.write_bytes(b'#!/bin/sh\nprintf "%s\\0" "$@" > "$LR_TEST_ARGS"\n')
        self.record = self.root / 'args.bin'
        self.version = '2.3.4-alpha.9+pack.1'
        self.env = dict(os.environ, LITERUST_LAUNCHER_VERSION=self.version,
                        LITERUST_BROWSER_PAYLOAD=str(self.payload), LITERUST_LOADER_PAYLOAD=str(self.payload),
                        LITERUST_XRAY_PAYLOAD=str(self.payload), LITERUST_RUNTIME_INSTALLER=str(self.payload),
                        LOCALAPPDATA=str(self.root / 'Local Data'), LR_TEST_ARGS=str(self.record))

    def compile(self, source, *args):
        exe = self.root / ('fixture.exe' if os.name == 'nt' else 'fixture')
        subprocess.run(['rustc', '--edition=2021', *args, self.pack / source, '-o', exe],
                       env=self.env, check=True)
        return exe

    def suite(self, source):
        exe = self.compile(source, '--test')
        subprocess.run([exe], env=self.env, check=True)

    def test_launcher_suite(self):
        self.suite('launcher.rs')

    def test_bundled_suite(self):
        self.suite('bundled-runtime.rs')

    def test_actual_launcher_run_forwards_exact_arguments_in_current_version_cache(self):
        if os.name == 'nt':
            recorder = self.root / 'recorder.rs'
            recorder.write_text("""
fn main() {
    let mut bytes = Vec::new();
    for arg in std::env::args().skip(1) { bytes.extend_from_slice(arg.as_bytes()); bytes.push(0); }
    std::fs::write(std::env::var_os("LR_TEST_ARGS").unwrap(), bytes).unwrap();
}
""")
            self.payload = self.root / 'fake-browser.exe'
            subprocess.run(['rustc', recorder, '-o', self.payload], check=True)
            self.env['LITERUST_BROWSER_PAYLOAD'] = str(self.payload)
        else:
            with (self.pack / 'launcher.rs').open('a') as f:
                f.write('\nfn main() { run().unwrap() }\n')
        exe = self.compile('launcher.rs')
        folder = Path(self.env['LOCALAPPDATA']) / 'LiteRust' / 'app' / (self.version + '-x64')
        if os.name != 'nt':
            # Production creates PE files on Windows. The Unix shim needs an
            # executable mode; do not change production extraction semantics.
            folder.mkdir(parents=True)
            child = folder / 'literust-browser.exe'
            shutil.copyfile(self.payload, child)
            child.chmod(child.stat().st_mode | stat.S_IXUSR)
        args = ['--private', '', 'путь с пробелами', 'https://example.invalid/?a=1&b=2',
                'say "hi"', 'ends-with-backslash\\']
        result = subprocess.run([exe, *args], env=self.env, cwd=self.root, timeout=15)
        self.assertEqual(result.returncode, 0, [x.name for x in folder.parent.iterdir()])
        deadline = time.monotonic() + 5
        expected = b''.join(x.encode('utf-8') + b'\0' for x in args)
        while time.monotonic() < deadline:
            if self.record.is_file() and self.record.read_bytes() == expected:
                break
            time.sleep(.02)
        self.assertEqual(self.record.read_bytes(), expected)
        self.assertEqual((folder / 'WebView2Loader.dll').read_bytes(), Path(self.env['LITERUST_LOADER_PAYLOAD']).read_bytes())
        self.assertEqual([x.name for x in folder.parent.iterdir()], [folder.name])


class OwnedFixtureCleanup(unittest.TestCase):
    @staticmethod
    def locked(code):
        error = PermissionError(f'synthetic WinError {code}')
        error.winerror = code
        return error

    def exercise(self, errors, windows=True):
        class Probe(StandaloneLaunchers):
            def runTest(self):
                pass  # Exercise the real fixture's registered cleanup, no launcher.

        # A real outer temp directory owns this isolated test tree. Only its
        # inner lifecycle probe's cleanup operation is substituted; never
        # enumerate or close a real process.
        with tempfile.TemporaryDirectory() as root:
            owned = mock.Mock()
            owned.name = root
            owned.cleanup.side_effect = errors
            with mock.patch.object(tempfile, 'TemporaryDirectory', return_value=owned), \
                 mock.patch(__name__ + '._WINDOWS_FIXTURE_RETRY', new=windows, create=True), \
                 mock.patch.object(time, 'sleep') as sleep:
                result = unittest.TestResult()
                Probe().run(result)
            return result, owned.cleanup.call_count, sleep.call_args_list

    def test_transient_windows_lock_retries_owned_fixture(self):
        result, calls, delays = self.exercise([self.locked(5), self.locked(32), self.locked(33), None])
        self.assertTrue(result.wasSuccessful(), result.errors)
        self.assertEqual(calls, 4)
        self.assertEqual(delays, [mock.call(.1)] * 3)

    def test_persistent_windows_lock_remains_a_cleanup_failure(self):
        result, calls, delays = self.exercise(self.locked(5))
        self.assertFalse(result.wasSuccessful())
        self.assertEqual(len(result.errors), 1)
        self.assertIn('synthetic WinError 5', result.errors[0][1])
        self.assertEqual(calls, 51)
        self.assertEqual(delays, [mock.call(.1)] * 50)

    def test_other_errors_are_not_retried_or_suppressed(self):
        for error in [self.locked(1314), PermissionError('no Windows code'), OSError('unrelated I/O')]:
            with self.subTest(error=error):
                result, calls, delays = self.exercise(error)
                self.assertFalse(result.wasSuccessful())
                self.assertEqual(len(result.errors), 1)
                self.assertIn(str(error), result.errors[0][1])
                self.assertEqual(calls, 1)
                self.assertEqual(delays, [])

    def test_non_windows_permission_error_is_not_retried(self):
        result, calls, delays = self.exercise(self.locked(5), windows=False)
        self.assertFalse(result.wasSuccessful())
        self.assertEqual(len(result.errors), 1)
        self.assertEqual(calls, 1)
        self.assertEqual(delays, [])

    def test_successful_cleanup_needs_no_delay(self):
        result, calls, delays = self.exercise([None])
        self.assertTrue(result.wasSuccessful(), result.errors)
        self.assertEqual(calls, 1)
        self.assertEqual(delays, [])


if __name__ == '__main__':
    unittest.main(verbosity=2)
