"""Asset names for the artifact-only navigation gate. Never plan a release or emit a tag."""
import argparse
import os
from pathlib import Path
import sys

from release_metadata import ROOT, check_output_target, metadata


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--github-output', type=Path, required=True)
    args = parser.parse_args()
    if (os.environ.get('GITHUB_REPOSITORY'), os.environ.get('GITHUB_REF')) != (
            'm1rak03/LiteRust', 'refs/heads/dot/0.22.0-navigation'):
        raise ValueError('Not the navigation candidate branch')
    data = metadata(args.root)  # Checks the package name, SemVer and exact Cargo.lock agreement.
    if data['version'] != '0.22.0':
        raise ValueError('Candidate version does not match navigation branch')
    check_output_target(args.github_output)
    with args.github_output.open('a', encoding='utf-8', newline='\n') as out:
        for key in ('version', 'installer', 'source'):
            print(f'{key}={data[key]}', file=out)


if __name__ == '__main__':
    try:
        main()
    except (OSError, KeyError, ValueError) as exc:
        sys.exit(f'Candidate metadata error: {exc}')
