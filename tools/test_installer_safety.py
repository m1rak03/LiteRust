"""NSIS fixture: python tools/test_installer_safety.py [--windows].

Builds the production setup script with inert payloads. --windows also runs the
compiled installer/uninstaller with only a temporary registry subtree and folders.
No administrator account, real browser/profile, network, or WebView2 is used.
"""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = (ROOT / 'packaging/setup.nsi').read_text(encoding='utf-8-sig')
NATIVE = '--windows' in sys.argv
if NATIVE:
    sys.argv.remove('--windows')
    if os.name != 'nt':
        raise SystemExit('--windows requires a Windows runner')

NSIS = shutil.which('makensis') or (os.path.join(os.environ.get('ProgramFiles(x86)', ''), 'NSIS', 'makensis.exe') if os.name == 'nt' else None)


class InstallerFixture(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not NSIS or not Path(NSIS).exists():
            if NATIVE:
                raise RuntimeError('makensis required')
            raise unittest.SkipTest('makensis not installed')
        temp = tempfile.TemporaryDirectory(prefix='LiteRust Setup QA ')
        cls.addClassCleanup(temp.cleanup)
        cls.root = Path(temp.name)
        cls.package = cls.root / 'packaging'
        cls.package.mkdir()
        cls.key = 'Software\\LiteRust-Test-' + uuid.uuid4().hex
        # Both safety rewrites are test-only. Never invoke a setup that writes to
        # the user's registered application, profile, Start menu or Desktop.
        conf = SCRIPT.replace('HKCU "Software\\', 'HKCU "' + cls.key + '\\')
        state = str(cls.root).replace('$', '$$') if os.name == 'nt' else r'C:\Synthetic Fixture'
        for var, folder in (('$DESKTOP', 'desktop'), ('$SMPROGRAMS', 'menu'), ('$LOCALAPPDATA', 'local')):
            conf = conf.replace(var, state + '\\' + folder)
            (cls.root / folder).mkdir()
        for line in conf.splitlines():
            if re.search(r'\b(?:HKCU|HKLM|HKCR|HKU|HKCC)\b', line) and 'HKCU "' + cls.key + '\\' not in line:
                raise ValueError('unsandboxed registry operation: ' + line)
        (cls.package / 'setup.nsi').write_text(conf, encoding='utf-8-sig')
        shutil.copyfile(ROOT / 'packaging/literust.ico', cls.package / 'literust.ico')
        (cls.root / 'tools').mkdir()
        shutil.copyfile(ROOT / 'tools/fixtures/xray-staging.py', cls.root / 'tools/fetch-xray.py')
        (cls.root / 'target/release').mkdir(parents=True)
        (cls.root / 'target/release/xray.exe').write_bytes(b'inert Xray fixture')
        for f in ('packaging/WebView2Loader.dll', 'packaging/system-vpn.ps1', 'vendor/xray/SOURCE.txt',
                  'vendor/xray/LICENSE', 'vendor/sing-box/sing-box.exe', 'vendor/sing-box/libcronet.dll',
                  'vendor/sing-box/LICENSE', 'vendor/sing-box/COPYING', 'vendor/sing-box/SOURCE.txt'):
            dest = cls.root / f
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(('inert fixture ' + f).encode())
        def exe(path, body):
            path = cls.root / path
            path.parent.mkdir(parents=True, exist_ok=True)
            script = path.with_suffix('.nsi')
            script.write_text('Unicode true\nRequestExecutionLevel user\nSilentInstall silent\n'
                              f'Name "fixture"\nOutFile "{path.name}"\nSection\n{body}\nSectionEnd\n',
                              encoding='utf-8-sig')
            cls.compile(script)
        # Controlled close refusal, failed dependency, and successful repair.
        exe('packaging/close-browser.exe',
            f'IfFileExists "{state}\\refuse-close" 0 +2\nSetErrorLevel 77')
        exe('target/release/literust-browser.exe',
            f'IfFileExists "$EXEDIR\\WebView2Loader.dll" 0 bad\n'
            f'IfFileExists "{state}\\runtime.ready" ok bad\nbad:\nSetErrorLevel 1\nok:')
        exe('runtime-installer.exe',
            f'IfFileExists "{state}\\allow-repair" 0 failed\nFileOpen $0 "{state}\\runtime.ready" w\n'
            f'FileClose $0\nGoto done\nfailed:\nSetErrorLevel 42\ndone:')
        cls.pp = cls.compile(cls.package / 'setup.nsi', 'DLITERUST_VERSION=QA', 'PPO')
        cls.compile(cls.package / 'setup.nsi', 'DLITERUST_VERSION=QA')
        cls.setup = cls.package / 'LiteRust-QA-Setup-x64.exe'
        if cls.setup.read_bytes()[:2] != b'MZ':
            raise ValueError('makensis did not produce the fixture installer')

    @classmethod
    def compile(cls, script, *opts):
        switch = '/' if os.name == 'nt' else '-'
        output = subprocess.check_output([NSIS, switch + 'V2', *(switch + o for o in opts), script.name],
                                         cwd=script.parent, timeout=60)
        # Windows Unicode makensis can emit UTF-16 to a redirected stream.
        enc = 'utf-16' if output.startswith((b'\xff\xfe', b'\xfe\xff')) else (
            'utf-16-le' if b'\x00' in output[:16] else 'utf-8-sig')
        return output.decode(enc, errors='replace').replace('\r\n', '\n')

    def test_refuses_unverified_xray_at_packaging_time(self):
        path = self.root / 'target/release/xray.exe'
        original = path.read_bytes()
        try:
            path.write_bytes(b'not the approved fixture')
            with self.assertRaises(subprocess.CalledProcessError):
                self.compile(self.package / 'setup.nsi', 'DLITERUST_VERSION=unverified')
            self.assertFalse((self.package / 'LiteRust-unverified-Setup-x64.exe').exists())
        finally:
            path.write_bytes(original)

    def test_dependency_can_fail_before_replacing_installed_files(self):
        install = self.pp.split('Section "LiteRust"', 1)[1].split('SectionEnd', 1)[0]
        self.assertIn('--check-runtime', install)
        self.assertLess(install.rindex('--check-runtime'), install.index('SetOutPath "$INSTDIR"'),
                        'final dependency probe must precede writing the destination')

    def test_uninstaller_checks_shutdown_before_deleting(self):
        uninstall = self.pp.split('Section "Uninstall"', 1)[1].split('SectionEnd', 1)[0]
        self.assertIn('close-browser.exe', uninstall, 'uninstall never checks for open files')
        self.assertLess(uninstall.index('nsExec::ExecToStack'), uninstall.index('Delete '))

    def test_stale_uninstaller_checks_registration_owner(self):
        uninstall = self.pp.split('Section "Uninstall"', 1)[1].split('SectionEnd', 1)[0]
        self.assertRegex(uninstall, r'ReadRegStr [^\n]*"InstallDir"',
                         'uninstall removes shared state without checking its owner')

    def test_locked_payload_keeps_uninstaller_available_for_retry(self):
        uninstall = self.pp.split('Section "Uninstall"', 1)[1].split('SectionEnd', 1)[0]
        self.assertRegex(uninstall, r'Delete "\$INSTDIR\\xray\.exe"\s+IfFileExists "\$INSTDIR\\xray\.exe"',
                         'uninstall ignores an undeletable payload and removes its repair entry')

    @unittest.skipUnless(NATIVE, 'native Windows behavior: pass --windows')
    def test_install_upgrade_and_uninstall_failures_in_isolated_windows_state(self):
        import winreg
        # makensis uses its default x86 Unicode target; read its registry view.
        view = winreg.KEY_WOW64_32KEY
        def cleanup(path):
            try:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_READ | view) as h:
                    children = [winreg.EnumKey(h, n) for n in range(winreg.QueryInfoKey(h)[0])]
            except FileNotFoundError:
                return
            for child in children:
                cleanup(path + '\\' + child)
            winreg.DeleteKeyEx(winreg.HKEY_CURRENT_USER, path, view, 0)
        self.addCleanup(cleanup, self.key)
        def run(exe, last, expected):
            # /D= and _?= must be the final UNQUOTED argument, including spaces.
            cmd = subprocess.list2cmdline([str(exe), '/S']) + ' ' + last
            self.assertEqual(subprocess.run(cmd, timeout=60).returncode, expected, last)
        def registration():
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, self.key + '\\LiteRust', 0,
                                winreg.KEY_READ | view) as h:
                return Path(winreg.QueryValueEx(h, 'InstallDir')[0])

        old, active = self.root / 'old path', self.root / 'new path'
        old.mkdir()
        prior = old / 'literust-browser.exe'
        prior.write_bytes(b'old working installation sentinel')
        profile = self.root / 'local/LiteRustBrowser/Profiles/QA/important.json'
        profile.parent.mkdir(parents=True)
        profile.write_bytes(b'private fixture marker')
        run(self.setup, '/D=' + str(old), 1)
        self.assertEqual(prior.read_bytes(), b'old working installation sentinel')
        self.assertFalse((old / 'xray.exe').exists())
        # CreateProcess errors do not define ExecWait's output variable. A
        # broken probe or runtime executable must not make setup report success.
        for broken in ('target/release/literust-browser.exe', 'runtime-installer.exe'):
            path = self.root / broken
            original = path.read_bytes()
            try:
                path.write_bytes(b'not an executable')
                self.compile(self.package / 'setup.nsi', 'DLITERUST_VERSION=broken')
                run(self.package / 'LiteRust-broken-Setup-x64.exe', '/D=' + str(old), 1)
                self.assertEqual(prior.read_bytes(), b'old working installation sentinel')
            finally:
                path.write_bytes(original)
        (self.root / 'allow-repair').touch()
        run(self.setup, '/D=' + str(old), 0)
        self.assertEqual(registration(), old)
        run(self.setup, '/D=' + str(active), 0)
        self.assertEqual(registration(), active)
        self.assertEqual((active / 'xray.exe').read_bytes(), b'inert Xray fixture')
        self.assertEqual((active / 'XRAY-SOURCE.txt').read_bytes(), b'inert fixture vendor/xray/SOURCE.txt')

        # A copied uninstaller + _?= waits for its real exit status, unlike
        # waiting on the NSIS bootstrap process that spawns a temp executable.
        u = self.root / 'copied-uninstaller.exe'
        shutil.copyfile(active / 'Uninstall.exe', u)
        refused = self.root / 'refuse-close'
        refused.touch()
        run(u, '_?=' + str(active), 1)
        self.assertTrue((active / 'literust-browser.exe').is_file())
        self.assertEqual(registration(), active)
        refused.unlink()
        # Ordinary Windows file opens do not share deletion; emulate a busy
        # sidecar after successful browser shutdown, not a second browser.
        with (active / 'xray.exe').open('rb'):
            run(u, '_?=' + str(active), 1)
            self.assertTrue((active / 'Uninstall.exe').is_file())
            self.assertEqual(registration(), active)
        # Retrying the identical uninstaller after release must succeed.
        run(u, '_?=' + str(active), 0)
        self.assertFalse((active / 'xray.exe').exists())
        with self.assertRaises(FileNotFoundError):
            registration()
        run(self.setup, '/D=' + str(active), 0)
        shutil.copyfile(old / 'Uninstall.exe', u)
        run(u, '_?=' + str(old), 0)
        self.assertFalse(prior.exists())
        self.assertEqual(registration(), active)
        for link in ('desktop/LiteRust.lnk', 'menu/LiteRust/LiteRust.lnk'):
            self.assertTrue((self.root / link).is_file())
        self.assertTrue((active / 'literust-browser.exe').is_file())
        run(u, '_?=' + str(active), 0)
        with self.assertRaises(FileNotFoundError):
            registration()
        self.assertFalse((active / 'literust-browser.exe').exists())
        self.assertEqual(profile.read_bytes(), b'private fixture marker')


if __name__ == '__main__':
    unittest.main(verbosity=2)
