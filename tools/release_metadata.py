"""Describe LiteRust release assets and decide whether a push requests a new build.
Python 3.11+ standard library only. Does not publish or modify a checkout.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
NUM = r"(?:0|[1-9][0-9]*)"
PR = rf"(?:{NUM}|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
SEMVER = re.compile(rf"{NUM}\.{NUM}\.{NUM}(?:-{PR}(?:\.{PR})*)?(?:\+[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*)?")
SHA = re.compile(r"[0-9a-f]{40}")


def local_versions(lock, name):
    return [p.get("version") for p in lock["package"] if p.get("name") == name and "source" not in p]


def metadata(root):
    return metadata_from_toml((root / "Cargo.toml").read_text(encoding="utf-8"),
                              (root / "Cargo.lock").read_text(encoding="utf-8"))


def metadata_from_toml(manifest_text, lock_text):
    package = tomllib.loads(manifest_text)["package"]
    name, version = package["name"], package["version"]
    if name != "literust-browser" or not isinstance(version, str) or not SEMVER.fullmatch(version):
        raise ValueError("Expected literust-browser and a valid SemVer in [package]")
    lock = tomllib.loads(lock_text)
    local = local_versions(lock, name)
    if local != [version]:
        raise ValueError(f"Cargo.lock out of sync for {name}: {local!r} != {[version]!r}; refresh it with Cargo")
    return dict(version=version, tag=f"v{version}", notes=f"docs/releases/{version}.md",
                installer=f"LiteRust-{version}-Setup-x64.exe", source=f"{name}-{version}-source.zip",
                prerelease=str("-" in version.split("+", 1)[0]).lower())


def validate_notes(root, meta):
    path = root.resolve() / meta["notes"]
    if path.resolve() != path or not path.is_file() or not path.read_text(encoding="utf-8-sig").strip():
        raise ValueError(f"Missing, empty or symlinked release notes: {meta['notes']}")


def check_output_target(path):
    if path.is_symlink() or (path.exists() and not path.is_file()):
        raise ValueError(f"Expected a regular output file, not a link or directory: {path}")


def git(root, *args, check=True):
    return subprocess.run(["git", "-C", str(root), *args], check=check, capture_output=True,
                          text=True, encoding="utf-8")


def plan(root, meta, before=None):
    if before is not None:
        if not SHA.fullmatch(before) or before == "0" * 40:
            raise ValueError("Cannot compare push base; use workflow_dispatch on main")
        old = tomllib.loads(git(root, "show", f"{before}:Cargo.toml").stdout)["package"]["version"]
        change = git(root, "diff", "--quiet", before, "HEAD", "--", meta["notes"], check=False)
        if change.returncode not in (0, 1):
            raise ValueError("Could not compare release notes to the push base")
        old_lock = tomllib.loads(git(root, "show", f"{before}:Cargo.lock").stdout)
        if old == meta["version"] and local_versions(old_lock, "literust-browser") == [old] and change.returncode == 0:
            return False, "No change to the active version or its release notes"
    validate_notes(root, meta)
    # Fetch-depth: 0 in CI includes tags. Never move or replace published tags.
    found = git(root, "show-ref", "--verify", "--quiet", "refs/tags/" + meta["tag"], check=False)
    if found.returncode == 0:
        return False, f"{meta['tag']} already exists; no rebuild, upload or tag change"
    if found.returncode != 1:
        raise ValueError("Could not check the existing tag")
    return True, "New release requested"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--plan", action="store_true", help="read Git history and check existing tags")
    parser.add_argument("--notes-path", action="store_true", help="print the expected notes path before authoring notes")
    parser.add_argument("--before", help="base SHA of a push; omit for manual dispatch")
    parser.add_argument("--github-output", type=Path)
    args = parser.parse_args()
    if args.before and not args.plan:
        parser.error("--before requires --plan")
    data = metadata(args.root)
    if args.notes_path:
        if args.plan or args.github_output:
            parser.error("--notes-path is a standalone output mode")
        print(data["notes"])
        return
    if args.plan:
        requested, reason = plan(args.root, data, args.before)
        data["requested"] = str(requested).lower()
        print(reason, file=sys.stderr)
    else:
        validate_notes(args.root, data)
    if args.github_output:
        with args.github_output.open("a", encoding="utf-8", newline="\n") as out:
            for key, value in data.items():
                print(f"{key}={value}", file=out)
    print(json.dumps(data, ensure_ascii=True))


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(f"Release metadata error: {exc}")
