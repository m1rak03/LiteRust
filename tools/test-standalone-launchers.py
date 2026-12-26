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

PACK = Path(__file__).resolve().parents[1] / 'packaging'


class StandaloneLaunchers(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.pack = self.root / 'packaging'
        shutil.copytree(PACK, self.pack, ignore=shutil.ignore_patterns('*.exe', '*.dll'))
        license_dir = self.root / 'vendor' / 'xray'
        license_dir.mkdir(parents=True)
        shutil.copyfile(PACK.parent / 'vendor/xray/LICENSE', license_dir / 'LICENSE')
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


if __name__ == '__main__':
    unittest.main(verbosity=2)
