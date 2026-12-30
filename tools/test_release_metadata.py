"""Offline release tests. Temporary Git histories never touch the actual checkout."""
import hashlib
import json
import os
import runpy
import shutil
import zipfile
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

from release_metadata import ROOT, metadata, plan, validate_notes


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        (self.root / "docs/releases").mkdir(parents=True)
        self.version = "0.18.0-alpha.10"
        self.write_version(self.version)
        self.notes(self.version)
        self.git("init", "--quiet")
        self.base = self.commit()

    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "core.autocrlf=false", "-c", "user.name=Release Test", "-c", "user.email=test@example.invalid",
             "-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false", "-c", "core.hooksPath=" + str(self.root / ".no-hooks"),
             "-C", str(self.root), *args], text=True, encoding="utf-8").strip()

    def commit(self):
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", "fixture")
        return self.git("rev-parse", "HEAD")

    def notes(self, version, body="Release notes"):
        (self.root / f"docs/releases/{version}.md").write_text(body, encoding="utf-8")

    def write_version(self, version, lock_version=None):
        value = json.dumps(version)
        (self.root / "Cargo.toml").write_text(
            '[package]\nname="literust-browser"\nversion=' + value + "\n", encoding="utf-8")
        (self.root / "Cargo.lock").write_text(
            'version=4\n[[package]]\nname="literust-browser"\nversion='
            + json.dumps(version if lock_version is None else lock_version) + "\n", encoding="utf-8")

    def test_names_for_current_and_future_versions(self):
        for version in [self.version, "0.18.0-alpha.11", "1.0.0-rc.1+build.27", "1.0.0"]:
            with self.subTest(version=version):
                self.write_version(version)
                m = metadata(self.root)
                self.assertEqual(m, {"version": version, "tag": "v" + version,
                    "notes": f"docs/releases/{version}.md", "installer": f"LiteRust-{version}-Setup-x64.exe",
                    "source": f"literust-browser-{version}-source.zip",
                    "prerelease": str(version in [self.version, "0.18.0-alpha.11", "1.0.0-rc.1+build.27"]).lower()})

    def test_stable_and_prerelease_modes(self):
        for version, expected in {
            "0.19.0": "false", "0.19.0+build-with-hyphens": "false",
            "0.19.0-alpha.1": "true", "0.19.0-beta.2": "true",
            "0.19.0-rc.3+build.4": "true", "0.19.0-7": "true"
        }.items():
            with self.subTest(version=version):
                self.write_version(version)
                self.assertEqual(metadata(self.root)["prerelease"], expected)

    def test_office_candidate_requires_linux_tab_benchmark_gate(self):
        # The synthetic baseline/candidate are executable POSIX Python scripts,
        # not PE binaries. The exact Ubuntu Core job is a mandatory predecessor
        # of the Windows installer job, so executing the same fixture there is
        # both redundant and invalid.
        caller = (ROOT / ".github/workflows/windows-build.yml").read_text(encoding="utf-8")
        installer = (ROOT / ".github/workflows/office-candidate-installer.yml").read_text(encoding="utf-8")
        core = caller.split("\n  core:\n", 1)[1].split("\n  ui:\n", 1)[0]
        candidate = caller.split("\n  office-candidate-installer:\n", 1)[1]
        self.assertIn("runs-on: ubuntu-latest", core)
        self.assertIn("python3 -B tools/test-tab-benchmark.py", core)
        self.assertIn("needs: [windows, core, ui]", candidate)
        self.assertNotIn("'test-tab-benchmark.py'", installer,
                         "POSIX fixture must not execute in Windows packaging")

    def test_office_candidate_initializes_rust_before_compiled_fixtures(self):
        installer = (ROOT / ".github/workflows/office-candidate-installer.yml").read_text(encoding="utf-8")
        self.assertLess(installer.index("uses: dtolnay/rust-toolchain@"),
                        installer.index("name: Standard source and metadata fixtures"),
                        "Standalone launcher fixtures require the selected compiler")

    def test_office_candidate_resolves_exact_x64_loader(self):
        installer = (ROOT / ".github/workflows/office-candidate-installer.yml").read_text(encoding="utf-8")
        self.assertIn("Join-Path $env:CARGO_HOME 'registry/src'", installer)
        self.assertIn("webview2-com-sys-0.39.1/x64/WebView2Loader.dll", installer)
        self.assertIn("$loaders.Count -ne 1", installer)
        self.assertIn("86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5", installer)
        self.assertNotIn("FullName -match 'webview2-com-sys-", installer,
                         "Do not select the native dependency using a path separator regex")

    def test_office_candidate_uses_modern_benchmark_baseline_contract(self):
        script = (ROOT / "tools/test-office-candidate-upgrade-windows.ps1").read_text(encoding="utf-8")
        self.assertIn("$stableVersion = '0.20.0'", script)
        invocation = next(line for line in script.splitlines() if "benchmark-release-windows.ps1" in line)
        self.assertIn("-OldBaselineContract modern", invocation,
                      "0.20.0 private log and caption are modern, unlike 0.16 baseline")

    def test_release_publish_arguments_are_separated(self):
        workflow = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        self.assertIn("prerelease: ${{ steps.meta.outputs.prerelease }}", workflow)
        self.assertIn("RELEASE_PRERELEASE: ${{ needs.plan.outputs.prerelease }}", workflow)
        self.assertIn("if ($env:RELEASE_PRERELEASE -ceq 'true') {", workflow)
        self.assertIn("$releaseMode = @('--prerelease')", workflow)
        self.assertIn("elseif ($env:RELEASE_PRERELEASE -ceq 'false') {", workflow)
        self.assertIn("$releaseMode = @('--latest')", workflow)
        self.assertIn("Unknown release mode; refusing to publish", workflow)
        publish = [line for line in workflow.splitlines() if "gh release create " in line]
        self.assertEqual(len(publish), 1)
        self.assertIn("@releaseMode", publish[0])
        self.assertNotIn("--prerelease", publish[0])
        self.assertIn('git ls-remote --exit-code origin "refs/tags/$env:RELEASE_TAG"', workflow)
        self.assertNotIn("gh release edit ", workflow)

    def test_release_build_and_write_token_have_separate_runners(self):
        text = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        self.assertIn("\n  publish:\n", text, "verified build and publisher must be separate jobs")
        build, publish = text.split("\n  publish:\n", 1)
        self.assertNotIn("contents: write", build)
        self.assertIn("contents: read", build)
        self.assertIn("cargo test --locked", build)
        self.assertIn("tools/test-stable-upgrade-windows.ps1", build)
        self.assertIn("artifact-id: ${{ steps.candidate.outputs.artifact-id }}", build)
        self.assertIn("needs: [plan, build]", publish)
        self.assertIn("artifact-ids: ${{ needs.build.outputs.artifact-id }}", publish)
        self.assertIn("contents: write", publish)
        self.assertIn("persist-credentials: false", publish)
        self.assertIn("gh release create ", publish)
        self.assertNotIn("Start-Process", publish)
        self.assertNotIn("cargo build", publish)
        self.assertNotIn("if: always()", publish)
        self.assertIn("Verified build manifest does not match the transferred files", publish)

    def test_pinned_stable22_upgrade_cycle_preserves_previous_gates(self):
        workflow = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        script = (ROOT / "tools/test-stable-upgrade-windows.ps1").read_text(encoding="utf-8")
        previous = workflow.index("name: Verify upgrade from immediately preceding alpha.9")
        stable = workflow.index("name: Verify upgrade from pinned navigation stable in five-alpha cycle")
        self.assertLess(previous, stable)
        self.assertLess(stable, workflow.index("name: Stage only the successful release candidate"))
        step = workflow[stable:workflow.index("name: Preserve installer under test")]
        for n in range(1, 6):
            self.assertIn(f"endsWith(needs.plan.outputs.version, '.{n}')", step)
        self.assertIn("startsWith(needs.plan.outputs.version, '0.22.1-alpha.')", step)
        self.assertIn("needs.plan.outputs.version == '0.22.1'", step)
        self.assertIn(r"^0\.22\.1(-alpha\.[1-5])?$", script)
        self.assertIn("needs.plan.outputs.version", step)
        self.assertIn("-ExpectedVersion $env:LITERUST_VERSION -Stable22", step)
        self.assertNotIn("continue-on-error", step)
        self.assertIn("github-hosted", script)
        self.assertIn("refs/heads/main", script)
        self.assertIn("literust-release.yml@refs/heads/main", script)
        self.assertIn("if ($Stable22) { 'alpha.9-fixture' }", script)
        self.assertIn("334494054", script)
        self.assertIn("f7bd6460dc9b65a7ca6ab53e50f87df843d62e6683f259dbf6b84149d6aee22f", script)
        for var in ("TESTED_INSTALLER_SHA256", "TESTED_BROWSER_SHA256"):
            self.assertLess(script.index(var), script.index("[IO.Directory]::Move"))
        self.assertLess(script.index("Stable installer SHA256 does not match"), script.index("Invoke-VerifiedInstaller $stableInstaller"))
        self.assertIn("startup='new_tab'", script)
        self.assertIn("0.22.0 task identity, revision, or checklist was lost", script)
        self.assertGreaterEqual(script.count("Assert-FixtureProfile"), 4)
        self.assertIn("Reinstallation altered the closed browser profile", script)
        self.assertIn("Uninstall did not gracefully close", script)

    def test_pinned_stable221_upgrade_cycle_preserves_prior_gates(self):
        workflow = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        script = (ROOT / "tools/test-stable-upgrade-windows.ps1").read_text(encoding="utf-8")
        previous = workflow.index("name: Verify upgrade from pinned navigation stable in five-alpha cycle")
        stable = workflow.index("name: Verify upgrade from pinned VPN hotfix stable in five-alpha cycle")
        end = workflow.index("name: Preserve installer under test")
        self.assertLess(previous, stable)
        self.assertLess(stable, end)
        step = workflow[stable:end]
        for n in range(1, 6):
            self.assertIn(f"endsWith(needs.plan.outputs.version, '.{n}')", step)
        self.assertIn("startsWith(needs.plan.outputs.version, '0.22.2-alpha.')", step)
        self.assertIn("needs.plan.outputs.version == '0.22.2'", step)
        self.assertIn(r"^0\.22\.2(-alpha\.[1-5])?$", script)
        self.assertIn("-ExpectedVersion $env:LITERUST_VERSION -Stable221", step)
        self.assertNotIn("continue-on-error", step)
        self.assertIn("$pinnedNavigation = $Stable22 -or $Stable221", script)
        self.assertIn("334492955", script)
        self.assertIn("0.22.1 encrypted VPN vault changed during upgrade lifecycle", script)
        self.assertIn("$vaultFixture = @{enabled=$false; system_scope=$false", script)
        self.assertIn("$vpnFixtureHash = (Get-FileHash -LiteralPath $vpnFile -Algorithm SHA256).Hash", script)
        self.assertIn("9c9d52bec1aa5899acee5905bb4a06e53a10c5ae4f628b0d00870398d2dde254", script)
        self.assertIn("if ($Stable221 -and ($Alpha9 -or $Stable22 -or", script)
        self.assertIn("elseif ($Stable221) { 'alpha.9-fixture' }", script)
        self.assertLess(script.index("0.22.1 installer size does not match"), script.index("Invoke-VerifiedInstaller $stableInstaller"))

    def test_native_release_gate_before_packaging_and_sealing(self):
        workflow = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        candidate = (ROOT / ".github/workflows/office-candidate-installer.yml").read_text(encoding="utf-8")
        build = workflow.split("\n  build:\n", 1)[1].split("\n  publish:\n", 1)[0]
        packaged = build.split("      - name: Extract sources and build", 1)[1].split("makensis.exe", 1)[0]
        self.assertIn("$nativeExe = (Resolve-Path target/release/literust-browser.exe).Path", packaged)
        self.assertIn('node "tools/$test" $nativeExe', packaged)
        self.assertIn('if ($LASTEXITCODE -ne 0) { throw "Packaged native release gate failed: $test" }', packaged)
        for test in ("test-office-windows.cjs", "test-office-browser-windows.cjs",
                     "test-office-pdf-reader-windows.cjs", "test-history-tree-windows.cjs",
                     "test-history-cross-window-windows.cjs", "test-nav-workflows-windows.cjs",
                     "test-snapshot-windows.cjs", "test-queues-windows.cjs",
                     "test-office-dialog-cancel-windows.cjs"):
            self.assertIn(test, candidate)
            self.assertIn(test, packaged)
            self.assertTrue((ROOT / "tools" / test).is_file())
        for mode in ("files", "print"):
            self.assertIn(f"node tools/test-office-dialog-cancel-windows.cjs $nativeExe {mode}", packaged)
        self.assertIn("python -m pip install pypdf==6.21.4", packaged)
        # Exact build bytes must survive tests and packaging; installer bytes
        # must survive the existing upgrade tests and be checked before transfer.
        self.assertLess(packaged.index("$browserHash ="), packaged.index('node "tools/$test"'))
        self.assertIn("Native tests changed the built executable", packaged)
        self.assertIn('"TESTED_INSTALLER_SHA256=$installerHash" >> $env:GITHUB_ENV', build)
        self.assertIn('"TESTED_BROWSER_SHA256=$browserHash" >> $env:GITHUB_ENV', build)
        seal = build.split("      - name: Stage only the successful release candidate", 1)[1]
        for name in ("TESTED_INSTALLER_SHA256", "TESTED_BROWSER_SHA256"):
            self.assertIn(name, seal.split("python -B tools/release_checksums.py", 1)[0])
        self.assertLess(seal.index("Verified installer or executable changed before sealing"),
                        seal.index("python -B tools/release_checksums.py"))

    @unittest.skipUnless(shutil.which("pwsh"), "PowerShell 7 required")
    def test_publisher_checks_payloads_without_executing_or_publishing_them(self):
        import textwrap
        workflow = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        publish = textwrap.dedent(workflow.split("      - name: Publish verified release\n", 1)[1]
                                  .split("        run: |\n", 1)[1])
        # Replace only external side effects; byte verification and both Python
        # programs below are the real ones from the actual publication step.
        wrapper = ('''$ErrorActionPreference = 'Stop'
function git {
  if ($args[0] -ne 'ls-remote') { throw 'Unexpected git command' }
  $global:LASTEXITCODE = 2
}
function gh {
  if ($args[0] -ne 'release' -or $args[1] -ne 'create') { throw 'Unexpected gh command' }
  'intercepted' | Set-Content -LiteralPath $env:PUBLISH_MARKER
  $global:LASTEXITCODE = 0
}
''' + publish)
        for script in ["release_metadata.py", "release_checksums.py", "package-source.py"]:
            (self.root / "tools").mkdir(exist_ok=True)
            shutil.copyfile(ROOT / "tools" / script, self.root / "tools" / script)
        self.commit()
        run = Path(self.temp.name).parent
        extra = tempfile.TemporaryDirectory(dir=run)
        self.addCleanup(extra.cleanup)
        runner = Path(extra.name)
        stage = runner / "literust-candidate"
        stage.mkdir()
        meta = metadata(self.root)
        subprocess.run([sys.executable, "-B", str(self.root / "tools/package-source.py"),
                        "--output-dir", str(stage)], check=True, capture_output=True)
        (self.root / "packaging").mkdir()
        exe, src = stage / meta["installer"], stage / meta["source"]
        exe.write_bytes(b"harmless inert fixture")
        good_exe, good_src = exe.read_bytes(), src.read_bytes()
        def seal():
            subprocess.run([sys.executable, "-B", str(self.root / "tools/release_checksums.py"),
                            str(exe), str(src)], check=True, capture_output=True)
        seal()
        script = runner / "publish-test.ps1"
        script.write_text(wrapper, encoding="utf-8")
        marker = runner / "called"
        env = dict(os.environ, RUNNER_TEMP=str(runner), INSTALLER_NAME=exe.name,
                   SOURCE_ARCHIVE=src.name, LITERUST_VERSION=self.version, RELEASE_TAG=meta["tag"],
                   RELEASE_PRERELEASE="true", RELEASE_NOTES=meta["notes"], PUBLISH_MARKER=str(marker),
                   GITHUB_RUN_ID="123", GITHUB_RUN_ATTEMPT="1", GITHUB_SHA="a" * 40, CANDIDATE_ARTIFACT_ID="987")
        env["VERIFIED_MANIFEST_SHA256"] = hashlib.sha256((stage / "SHA256SUMS.txt").read_bytes()).hexdigest()
        for case in ("unchanged", "changed exe", "changed exe and manifest", "changed source",
                     "independently changed source", "wrong run attempt"):
            with self.subTest(case=case):
                marker.unlink(missing_ok=True)
                exe.write_bytes(good_exe)
                src.write_bytes(good_src)
                seal()
                env["VERIFIED_RUN_IDENTITY"] = "123/1/" + "a" * 40
                if case == "wrong run attempt":
                    env["VERIFIED_RUN_IDENTITY"] = "123/2/" + "a" * 40
                if case in ("changed exe", "changed exe and manifest"):
                    exe.write_bytes(b"changed inert bytes")
                    if case == "changed exe and manifest":
                        seal()
                elif case in ("changed source", "independently changed source"):
                    src.write_bytes(b"changed source bytes")
                    if case == "independently changed source":
                        src.with_suffix(".zip.sha256").write_text(
                            f"{hashlib.sha256(src.read_bytes()).hexdigest()}  {src.name}\n", encoding="ascii")
                        seal()
                result = subprocess.run(["pwsh", "-NoLogo", "-NoProfile", "-File", str(script)],
                                        cwd=self.root, env=env, capture_output=True, text=True, timeout=60)
                self.assertEqual(result.returncode == 0, case == "unchanged", result.stderr[-1200:])
                self.assertEqual(marker.exists(), case == "unchanged")

    def test_external_workflow_actions_are_pinned_to_full_commits(self):
        import re
        violations = []
        for workflow in sorted((ROOT / ".github/workflows").glob("*.y*ml")):
            for line_no, line in enumerate(workflow.read_text(encoding="utf-8").splitlines(), 1):
                match = re.match(r"^\s*(?:-\s*)?uses:\s*([^\s#]+)", line)
                if match and not match[1].startswith("./"):
                    if not re.fullmatch(r"[\w.-]+/[\w./-]+@[0-9a-f]{40}", match[1]):
                        violations.append(f"{workflow.name}:{line_no} {match[1]}")
        self.assertEqual([], violations, "pin external action implementations to an upstream commit")

    def test_published_checksum_manifest_covers_both_uploaded_files(self):
        workflow = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        publish = workflow.split("      - name: Publish verified release", 1)[1]
        checksum = "python -B tools/release_checksums.py $exe $zip"
        self.assertIn(checksum, publish, "checksum BOTH exact files sent to GitHub Releases")
        self.assertLess(publish.index(checksum), publish.index("gh release create "))
        self.assertIn("packaging/SHA256SUMS.txt $zip", publish)
        self.assertNotIn("Set-Content packaging/SHA256SUMS.txt", workflow)
        build = self.root / "install dir"
        source = self.root / "source dir"
        build.mkdir()
        source.mkdir()
        names = metadata(ROOT)
        exe = build / names["installer"]
        archive = source / names["source"]
        exe.write_bytes(b"abc")
        archive.write_bytes(b"test")
        command = [sys.executable, "-B", str(ROOT / "tools/release_checksums.py"), str(exe), str(archive)]
        subprocess.run(command, check=True, capture_output=True)
        manifest = build / "SHA256SUMS.txt"
        expected = (f"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  {exe.name}\n"
                    f"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08  {archive.name}\n")
        self.assertEqual(manifest.read_bytes(), expected.encode("ascii"))
        archive.unlink()
        self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
        self.assertEqual(manifest.read_bytes(), expected.encode("ascii"))

    def source_fixture(self):
        tools = self.root / "tools"
        tools.mkdir()
        for name in ("package-source.py", "release_metadata.py"):
            shutil.copyfile(ROOT / "tools" / name, tools / name)
        self.commit()
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        return Path(temp.name)

    def package(self, output):
        return subprocess.run([sys.executable, "-B", str(self.root / "tools/package-source.py"),
                               "--output-dir", str(output)], capture_output=True, text=True)

    def test_archive_has_exact_tracked_payload_and_reproducible_digest(self):
        out = self.source_fixture()
        name = metadata(self.root)["source"]
        treefile = self.root / "readme.txt"
        treefile.write_bytes(b"from git\n")
        history = self.root / "release-source"
        history.mkdir()
        (history / "old.zip").write_bytes(b"previous source distribution")
        xray_dir = self.root / "vendor/xray"
        xray_dir.mkdir(parents=True)
        (xray_dir / "xray.exe").write_bytes(b"historical payload, not source")
        (xray_dir / "LICENSE").write_bytes(b"license")
        (xray_dir / "SOURCE.txt").write_bytes(b"provenance")
        self.commit()
        historical_blob = self.git("rev-parse", "HEAD:release-source/old.zip")
        shutil.copyfile(ROOT / ".gitignore", self.root / ".gitignore")
        new_zip = history / "future.zip"
        new_zip.write_bytes(b"local generated archive")
        self.assertEqual(self.git("check-ignore", "release-source/future.zip"), "release-source/future.zip")
        self.commit()
        self.assertEqual(self.git("ls-files", "release-source"), "release-source/old.zip")
        (self.root / "local-settings.json").write_bytes(b"local only")
        (self.root / "packaging").mkdir()
        (self.root / "packaging/LiteRust-previous-Setup-x64.exe").write_bytes(b"old installer")
        def read_archive():
            proc = self.package(out)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            archive = out / name
            with zipfile.ZipFile(archive) as z:
                self.assertIsNone(z.testzip())
                self.assertEqual(set(z.namelist()), {"literust-browser/" + p for p in
                    ["Cargo.toml", "Cargo.lock", "docs/releases/" + self.version + ".md",
                     "tools/package-source.py", "tools/release_metadata.py", "readme.txt",
                     "vendor/xray/LICENSE", "vendor/xray/SOURCE.txt", ".gitignore"]})
                self.assertEqual(z.read("literust-browser/readme.txt"), b"from git\n")
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            self.assertEqual((out / (name + ".sha256")).read_bytes(), f"{digest}  {name}\n".encode())
            return digest
        first = read_archive()
        os.utime(treefile, (946684800, 946684800))
        self.assertEqual(read_archive(), first)
        self.assertEqual(self.git("rev-parse", "HEAD:release-source/old.zip"), historical_blob)
        self.assertEqual((history / "old.zip").read_bytes(), b"previous source distribution")
        self.assertEqual(new_zip.read_bytes(), b"local generated archive")

    @unittest.skipIf(os.name == "nt", "fixture requires case-sensitive checkout")
    def test_case_colliding_source_paths_cannot_replace_verified_archive(self):
        out = self.source_fixture()
        archive = out / metadata(self.root)["source"]
        checksum = archive.with_suffix(".zip.sha256")
        self.assertEqual(self.package(out).returncode, 0)
        verified = archive.read_bytes(), checksum.read_bytes()
        # Git can hold differently cased directory/file names on a case-sensitive
        # filesystem, but the Windows release ZIP must extract without collision.
        (self.root / "Assets").mkdir()
        (self.root / "assets").mkdir()
        (self.root / "Assets/readme.txt").write_bytes(b"first")
        (self.root / "assets/README.txt").write_bytes(b"second")
        self.commit()
        result = self.package(out)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("case-colliding source paths", result.stderr)
        self.assertEqual((archive.read_bytes(), checksum.read_bytes()), verified)

    def test_archive_ignores_checkout_timestamps(self):
        out = self.source_fixture()
        name = metadata(self.root)["source"]
        self.assertEqual(self.package(out).returncode, 0)
        first = hashlib.sha256((out / name).read_bytes()).digest()
        os.utime(self.root / "Cargo.toml", (946684800, 946684800))
        self.assertEqual(self.package(out).returncode, 0)
        self.assertEqual(hashlib.sha256((out / name).read_bytes()).digest(), first)

    def test_bad_checksum_target_preserves_previous_archive(self):
        out = self.source_fixture()
        name = metadata(self.root)["source"]
        archive = out / name
        archive.write_bytes(b"previous archive")
        (out / (name + ".sha256")).mkdir()
        self.assertNotEqual(self.package(out).returncode, 0)
        self.assertEqual(archive.read_bytes(), b"previous archive")

    def test_failed_output_replacement_preserves_previous_source_pair(self):
        out = self.source_fixture()
        # The caller path need not be canonical (Windows TEMP can use an alias).
        out = out / ".." / out.name
        archive = out / metadata(self.root)["source"]
        checksum = archive.with_suffix(".zip.sha256")
        self.assertEqual(self.package(out).returncode, 0)
        prior = {archive: archive.read_bytes(), checksum: checksum.read_bytes()}
        self.notes(self.version, "Updated description")
        self.commit()  # same version, different content
        pack = runpy.run_path(str(self.root / "tools/package-source.py"))["pack"]
        replace = Path.replace

        for failed in (checksum, archive):
            for existing in (True, False):
                with self.subTest(failed=failed.name, existing=existing):
                    for path, content in prior.items():
                        if existing:
                            path.write_bytes(content)
                        else:
                            path.unlink(missing_ok=True)

                    injected = []
                    failed_target = failed.resolve()

                    def replace_unless_locked(src, dest):
                        # pack() resolves its output directory before replacement.
                        if Path(dest).resolve() == failed_target:
                            injected.append(failed_target)
                            raise PermissionError("fixture output in use")
                        return replace(src, dest)

                    with mock.patch.object(Path, "replace", replace_unless_locked):
                        with self.assertRaisesRegex(PermissionError, "fixture output in use"):
                            pack(self.root.resolve(), out)
                    self.assertEqual(injected, [failed_target])
                    self.assertEqual(set(out.iterdir()), set(prior) if existing else set())
                    if existing:
                        for path, content in prior.items():
                            self.assertEqual(path.read_bytes(), content, path.name)

    @unittest.skipUnless(os.name == "nt", "Windows file-sharing semantics required")
    def test_source_cli_preserves_pair_while_windows_reader_holds_either_file(self):
        out = self.source_fixture()
        archive = out / metadata(self.root)["source"]
        checksum = archive.with_suffix(".zip.sha256")
        self.assertEqual(self.package(out).returncode, 0)
        old_zip, old_sum = archive.read_bytes(), checksum.read_bytes()
        self.notes(self.version, "Updated description")
        self.commit()

        for locked in (checksum, archive):
            with self.subTest(locked=locked.name):
                with locked.open("rb"):
                    proc = self.package(out)
                self.assertNotEqual(proc.returncode, 0)
                self.assertEqual(archive.read_bytes(), old_zip)
                self.assertEqual(checksum.read_bytes(), old_sum)
        proc = self.package(out)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertNotEqual(archive.read_bytes(), old_zip)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        self.assertEqual(checksum.read_bytes(), f"{digest}  {archive.name}\n".encode("ascii"))

    def test_dirty_tracked_tree_never_replaces_previously_verified_archive(self):
        out = self.source_fixture()
        archive = out / metadata(self.root)["source"]
        self.assertEqual(self.package(out).returncode, 0)
        verified = archive.read_bytes()
        (self.root / "Cargo.toml").write_text((self.root / "Cargo.toml").read_text() + "# dirty\n")
        self.assertNotEqual(self.package(out).returncode, 0)
        self.assertEqual(archive.read_bytes(), verified)

    def test_staged_changes_are_rejected_even_when_worktree_matches_head(self):
        out = self.source_fixture()
        tracked = self.root / "Cargo.toml"
        original = tracked.read_bytes()
        tracked.write_bytes(original + b"# staged only\n")
        self.git("add", "Cargo.toml")
        tracked.write_bytes(original)
        self.assertNotEqual(self.package(out).returncode, 0)
        self.assertEqual(list(out.iterdir()), [])

    def test_output_must_be_outside_checkout(self):
        self.source_fixture()
        self.assertNotEqual(self.package(self.root / "out").returncode, 0)
        self.assertFalse((self.root / "out").exists())

    def symlink_or_skip(self, link, target, is_dir=False):
        try:
            link.symlink_to(target, target_is_directory=is_dir)
        except (NotImplementedError, OSError):
            self.skipTest("symlink creation unavailable")

    def test_existing_linked_archive_is_not_followed(self):
        out = self.source_fixture()
        name = metadata(self.root)["source"]
        source = self.root / "Cargo.toml"
        before = source.read_bytes()
        self.symlink_or_skip(out / name, source)
        self.assertNotEqual(self.package(out).returncode, 0)
        self.assertEqual(source.read_bytes(), before)

    def test_checksum_rejects_wrong_payload_without_replacing_manifest(self):
        active = metadata(ROOT)
        exe = self.root / active["installer"]
        other = self.root / "wrong-source.zip"
        exe.write_bytes(b"installer")
        other.write_bytes(b"old source")
        manifest = self.root / "SHA256SUMS.txt"
        manifest.write_bytes(b"verified")
        command = [sys.executable, "-B", str(ROOT / "tools/release_checksums.py")]
        for files in [(exe, other), (exe, exe), (manifest, other)]:
            with self.subTest(files=files):
                self.assertNotEqual(subprocess.run(command + list(map(str, files)), capture_output=True).returncode, 0)
                self.assertEqual(manifest.read_bytes(), b"verified")

    def test_empty_payload_cannot_replace_verified_manifest(self):
        active = metadata(ROOT)
        exe = self.root / active["installer"]
        source = self.root / active["source"]
        manifest = self.root / "SHA256SUMS.txt"
        command = [sys.executable, "-B", str(ROOT / "tools/release_checksums.py"), str(exe), str(source)]
        for empty in (exe, source):
            with self.subTest(empty=empty.name):
                exe.write_bytes(b"installer")
                source.write_bytes(b"source")
                manifest.write_bytes(b"previous verified manifest")
                empty.write_bytes(b"")
                result = subprocess.run(command, capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(manifest.read_bytes(), b"previous verified manifest")
                manifest.unlink()
                result = subprocess.run(command, capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(manifest.exists())

    def test_linked_manifest_destination_is_not_followed(self):
        active = metadata(ROOT)
        exe = self.root / active["installer"]
        source = self.root / active["source"]
        exe.write_bytes(b"installer")
        source.write_bytes(b"source")
        self.symlink_or_skip(self.root / "SHA256SUMS.txt", exe)
        proc = subprocess.run([sys.executable, "-B", str(ROOT / "tools/release_checksums.py"),
                               str(exe), str(source)], capture_output=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertEqual(exe.read_bytes(), b"installer")

    def test_release_notes_parent_must_not_be_a_link(self):
        meta = metadata(self.root)
        current = self.root / "docs/releases"
        moved = self.root / "other-notes"
        current.rename(moved)
        self.symlink_or_skip(current, moved, is_dir=True)
        with self.assertRaises(ValueError):
            validate_notes(self.root, meta)

    def test_reject_unsafe_and_invalid_versions(self):
        for value in ["../alpha", "1.2", "v1.2.3", "1.2.3\nBAD=x", "1.2.3;exit",
                      "01.2.3", "1.2.3-rc.01", "1.2.3-α", "1.2.3+build.", "1.2.3-"]:
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.write_version(value)
                metadata(self.root)

    def test_mismatch_and_duplicate_local_lock_entries(self):
        self.write_version(self.version, "0.18.0-alpha.9")
        with self.assertRaisesRegex(ValueError, "out of sync"):
            metadata(self.root)
        self.write_version(self.version)
        lock = self.root / "Cargo.lock"
        with lock.open("a", encoding="utf-8") as f:
            f.write('[[package]]\nname="literust-browser"\nversion="0.1.0"\nsource="registry+fixture"\n')
        self.assertEqual(metadata(self.root)["version"], self.version)
        with lock.open("a", encoding="utf-8") as f:
            f.write('[[package]]\nname="literust-browser"\nversion="0.1.0"\n')
        with self.assertRaisesRegex(ValueError, "out of sync"):
            metadata(self.root)

    def test_missing_and_empty_notes_fail(self):
        m = metadata(self.root)
        (self.root / m["notes"]).unlink()
        with self.assertRaises(ValueError):
            validate_notes(self.root, m)
        self.notes(self.version, "   \n")
        with self.assertRaises(ValueError):
            plan(self.root, m)

    def test_manual_untagged_then_rerun_after_tag(self):
        m = metadata(self.root)
        self.assertTrue(plan(self.root, m)[0])
        self.git("tag", m["tag"])
        self.assertFalse(plan(self.root, m)[0])
        self.assertFalse(plan(self.root, m)[0])

    def test_push_of_new_version(self):
        self.git("tag", "v" + self.version)
        self.write_version("0.18.0-alpha.11")
        self.notes("0.18.0-alpha.11")
        self.commit()
        self.assertTrue(plan(self.root, metadata(self.root), self.base)[0])

    def test_historical_notes_and_non_version_manifest_edits_are_ignored(self):
        self.notes("0.18.0-alpha.9", "Historical correction")
        with (self.root / "Cargo.toml").open("a", encoding="utf-8") as f:
            f.write('description="fixture"\n')
        self.commit()
        self.assertFalse(plan(self.root, metadata(self.root), self.base)[0])

    def test_lock_only_recovery_requests_build(self):
        new = "0.18.0-alpha.11"
        self.write_version(new, self.version)
        self.notes(new)
        broken = self.commit()
        self.write_version(new)
        self.commit()
        self.assertTrue(plan(self.root, metadata(self.root), broken)[0])

    def test_dependency_only_lock_change_does_not_request_build(self):
        with (self.root / "Cargo.lock").open("a", encoding="utf-8") as f:
            f.write('[[package]]\nname="dep"\nversion="1.0.0"\n')
        self.commit()
        self.assertFalse(plan(self.root, metadata(self.root), self.base)[0])

    def test_active_notes_change_requests_build(self):
        self.notes(self.version, "Updated description")
        self.commit()
        self.assertTrue(plan(self.root, metadata(self.root), self.base)[0])

    def test_unavailable_push_base_fails_closed(self):
        for base in ["--help", "0" * 40, "1" * 40]:
            with self.subTest(base=base), self.assertRaises((ValueError, subprocess.CalledProcessError)):
                plan(self.root, metadata(self.root), base)

    def test_cli_derives_path_before_notes_are_authored(self):
        (self.root / metadata(self.root)["notes"]).unlink()
        out = subprocess.check_output([sys.executable, "-B", str(ROOT / "tools/release_metadata.py"),
            "--root", str(self.root), "--notes-path"], text=True).strip()
        self.assertEqual(out, f"docs/releases/{self.version}.md")

    def test_cli_writes_github_outputs(self):
        out = self.root / "outputs.txt"
        process = subprocess.run([sys.executable, "-B", str(ROOT / "tools/release_metadata.py"),
            "--root", str(self.root), "--plan", "--github-output", str(out)], check=True,
            text=True, capture_output=True)
        env = dict(row.split("=", 1) for row in out.read_text(encoding="utf-8").splitlines())
        self.assertEqual(env, json.loads(process.stdout))
        self.assertEqual(env["requested"], "true")
        self.assertEqual(env["prerelease"], "true")

    def test_current_consumers_use_resolved_names(self):
        m = metadata(ROOT)
        workflow = (ROOT / ".github/workflows/literust-release.yml").read_text(encoding="utf-8")
        installer = (ROOT / "packaging/setup.nsi").read_text(encoding="utf-8-sig")
        benchmark = (ROOT / "tools/benchmark-release-windows.ps1").read_text(encoding="utf-8")
        # Fixed historical upgrade policy explicitly selects the tested
        # 0.22.1 cycle, independently from artifact/version name resolution.
        # Exempt only the single exact selector, never other workflow lines.
        upgrade_selector = "        if: needs.plan.outputs.version == '0.22.1' || (startsWith(needs.plan.outputs.version, '0.22.1-alpha.') && (endsWith(needs.plan.outputs.version, '.1') || endsWith(needs.plan.outputs.version, '.2') || endsWith(needs.plan.outputs.version, '.3') || endsWith(needs.plan.outputs.version, '.4') || endsWith(needs.plan.outputs.version, '.5')))"
        self.assertEqual(workflow.count(upgrade_selector), 1)
        hotfix_selector = upgrade_selector.replace("0.22.1", "0.22.2")
        self.assertEqual(workflow.count(hotfix_selector), 1)
        self.assertNotIn(m["version"], workflow.replace(upgrade_selector, "", 1).replace(hotfix_selector, "", 1) + installer + benchmark)
        for token in ["$env:INSTALLER_NAME", "$env:SOURCE_ARCHIVE", "$env:RELEASE_NOTES",
                      "$env:LITERUST_VERSION", "--prerelease", "cargo test --locked",
                      "test-downloads-windows.cjs", "test-sessions-windows.ps1", "makensis.exe"]:
            self.assertIn(token, workflow)
        self.assertIn('OutFile "LiteRust-${LITERUST_VERSION}-Setup-x64.exe"', installer)
        self.assertIn('"DisplayVersion" "${LITERUST_VERSION}"', installer)
        self.assertIn("$NewVersion", benchmark)


if __name__ == "__main__":
    unittest.main()
