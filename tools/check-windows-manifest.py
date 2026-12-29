"""Verify the actual embedded RT_MANIFEST (resource 1); never modify an EXE."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

COMPAT = '{urn:schemas-microsoft-com:compatibility.v1}'
UAC = '{urn:schemas-microsoft-com:asm.v3}'
EXPECTED = sorted(('{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}',
                   '{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}'))


def verify_manifest(payload):
    root = ET.fromstring(payload)
    ids = sorted(e.attrib.get('Id', '').lower()
                 for e in root.findall(f'{COMPAT}compatibility/{COMPAT}application/{COMPAT}supportedOS'))
    if ids != EXPECTED:
        raise ValueError('Incorrect embedded Windows compatibility declaration')
    levels = root.findall(f'{UAC}trustInfo/{UAC}security/{UAC}requestedPrivileges/{UAC}requestedExecutionLevel')
    if len(levels) != 1 or levels[0].attrib != {'level': 'asInvoker', 'uiAccess': 'false'}:
        raise ValueError('Missing or changed ordinary linker-generated UAC declaration')


def sdk_mt():
    # GitHub-hosted Windows with installed SDK; do not use a download or PATH
    # search for an identically named unrelated program.
    root = Path(os.environ['ProgramFiles(x86)']) / 'Windows Kits' / '10' / 'bin'
    tools = [(tuple(map(int, p.parent.parent.name.split('.'))), p)
             for p in root.glob('*/x64/mt.exe')
             if re.fullmatch(r'\d+\.\d+\.\d+\.\d+', p.parent.parent.name) and p.is_file()]
    if not tools:
        raise ValueError('Installed x64 Windows SDK manifest tool missing')
    return max(tools)[1]


def check(exe):
    if sys.platform != 'win32':
        raise ValueError('Actual executable verification requires Windows SDK')
    exe = Path(exe).resolve(strict=True)
    if not exe.is_file() or exe.suffix.lower() != '.exe':
        raise ValueError('Expected an existing EXE')
    with tempfile.TemporaryDirectory(prefix='literust-manifest-') as temp:
        output = Path(temp) / 'embedded.xml'
        subprocess.run([str(sdk_mt()), '-nologo', f'-inputresource:{exe};#1',
                        f'-out:{output}'], check=True, capture_output=True)
        verify_manifest(output.read_bytes())
    print('Verified embedded RT_MANIFEST #1: Windows 8/10 compatibility and asInvoker/uiAccess=false')


if __name__ == '__main__':
    try:
        if len(sys.argv) != 2:
            raise ValueError('Expected one executable path')
        check(sys.argv[1])
    except (ValueError, ET.ParseError, OSError, KeyError, subprocess.CalledProcessError):
        sys.exit('Embedded compatibility/UAC manifest verification failed')
