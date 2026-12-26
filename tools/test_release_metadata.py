"""Offline release tests. Temporary Git histories never touch the actual checkout."""
import hashlib
import json
import os
import shutil
import zipfile
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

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
        self.commit()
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
                     "tools/package-source.py", "tools/release_metadata.py", "readme.txt"]})
                self.assertEqual(z.read("literust-browser/readme.txt"), b"from git\n")
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            self.assertEqual((out / (name + ".sha256")).read_bytes(), f"{digest}  {name}\n".encode())
            return digest
        first = read_archive()
        os.utime(treefile, (946684800, 946684800))
        self.assertEqual(read_archive(), first)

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
        self.assertNotIn(m["version"], workflow + installer + benchmark)
        for token in ["$env:INSTALLER_NAME", "$env:SOURCE_ARCHIVE", "$env:RELEASE_NOTES",
                      "$env:LITERUST_VERSION", "--prerelease", "cargo test --locked",
                      "test-downloads-windows.cjs", "test-sessions-windows.ps1", "makensis.exe"]:
            self.assertIn(token, workflow)
        self.assertIn('OutFile "LiteRust-${LITERUST_VERSION}-Setup-x64.exe"', installer)
        self.assertIn('"DisplayVersion" "${LITERUST_VERSION}"', installer)
        self.assertIn("$NewVersion", benchmark)


if __name__ == "__main__":
    unittest.main()
