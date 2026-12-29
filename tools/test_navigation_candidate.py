"""Offline candidate-contract checks. No installer, GitHub write or host profile."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
BRANCH = 'refs/heads/dot/0.22.0-navigation'
SCRIPT = ROOT / 'tools/navigation_candidate_metadata.py'


class NavigationCandidate(unittest.TestCase):
    def test_exact_draft_metadata_does_not_change_release_notes_policy(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)
            (root/'Cargo.toml').write_text('[package]\nname="literust-browser"\nversion="0.22.0"\n')
            lock = root/'Cargo.lock'
            lock.write_text('version=4\n[[package]]\nname="literust-browser"\nversion="0.22.0"\n')
            output = root/'output'
            def run(tool, ref):
                return subprocess.run([sys.executable, '-B', str(tool), '--root', str(root),
                    '--github-output', str(output)], capture_output=True, env={
                        **os.environ, 'GITHUB_REF':ref, 'GITHUB_REPOSITORY':'m1rak03/LiteRust'})
            proc = run(SCRIPT, BRANCH)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            fields = dict(l.split('=', 1) for l in output.read_text(encoding='utf-8').splitlines())
            self.assertEqual(fields, dict(version='0.22.0', installer='LiteRust-0.22.0-Setup-x64.exe',
                                       source='literust-browser-0.22.0-source.zip'))
            output.unlink()
            for tool, ref in [(ROOT/'tools/release_metadata.py', BRANCH), (SCRIPT,'refs/heads/main')]:
                self.assertNotEqual(run(tool, ref).returncode, 0)
                self.assertFalse(output.exists())
            lock.write_text('version=4\n[[package]]\nname="literust-browser"\nversion="0.21.0"\n')
            self.assertNotEqual(run(SCRIPT, BRANCH).returncode, 0)
            self.assertFalse(output.exists())

    def test_candidate_runs_only_after_all_three_exact_jobs(self):
        caller = (ROOT/'.github/workflows/windows-build.yml').read_text(encoding='utf-8')
        reusable = (ROOT/'.github/workflows/office-candidate-installer.yml').read_text(encoding='utf-8')
        nav = caller.split('\n  navigation-candidate-installer:\n')[-1]
        self.assertIn('\n  navigation-candidate-installer:\n', caller)
        for needle in ('needs: [windows, core, ui]', BRANCH, 'uses: ./.github/workflows/office-candidate-installer.yml', 'contents: read'):
            self.assertIn(needle, nav)
        self.assertNotIn('always()', nav)
        self.assertIn('  workflow_call:', reusable)
        self.assertNotIn('  workflow_dispatch:', reusable)
        self.assertNotIn('contents: write', reusable)
        self.assertIn('ref: ${{ github.sha }}', reusable)
        self.assertNotIn('gh release create', reusable)
        self.assertIn('tools/navigation_candidate_metadata.py', reusable)
        self.assertIn('test-history-cross-window-windows.cjs', reusable)
        self.assertIn('test-nav-workflows-windows.cjs', reusable)
        self.assertIn('test-history-tree-windows.cjs', reusable)

    def test_official_stable_inputs_and_real_visit_order(self):
        s = (ROOT/'tools/test-office-candidate-upgrade-windows.ps1').read_text(encoding='utf-8')
        for pin in ['334044893', 'b857af726781910e7885023fcefc264d85ec40aa23e49ff3f1d1327c52f9c10b',
                    '333816687', '7f68a57fe3d6fac866c1cb37c2a561079ac035e18319536b17c13bb05f9bda92',
                    '-OldBaselineContract modern', BRANCH]:
            self.assertIn(pin, s)
        gates = ['Wait-BrowserReady $oldApp', 'Invoke-VerifiedInstaller $installer',
                 "'--open-url'", '$savedHash =', 'Invoke-VerifiedInstaller $installer',
                 'Invoke-VerifiedInstaller $uninstaller', 'Assert-FixtureProfile']
        i = 0
        for gate in gates:
            i = s.index(gate, i) + len(gate)

if __name__ == '__main__':
    unittest.main()
