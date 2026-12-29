"""Portable admission tests. Never launch a diagnostic executable."""
import importlib.util
from pathlib import Path
import unittest

MODULE = Path(__file__).with_name("host-input-build-only.py")
spec = importlib.util.spec_from_file_location("admission", MODULE)
admission = importlib.util.module_from_spec(spec)
spec.loader.exec_module(admission)

class GateTests(unittest.TestCase):
    def setUp(self):
        self.env = {
            "GITHUB_ACTIONS": "true", "RUNNER_ENVIRONMENT": "github-hosted",
            "RUNNER_OS": "Windows", "RUNNER_ARCH": "X64",
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REF": "refs/heads/diagnostic/host-input-build-c98",
            "GITHUB_REPOSITORY": "m1rak03/LiteRust",
            "LITERUST_BUILD_MODE": "build-only",
        }
    def test_context_requires_exact_diagnostic_branch_and_repo(self):
        self.assertTrue(admission.admit_context(self.env, "win32"))
        self.assertFalse(admission.admit_context(self.env, "linux"))
        for key, bad in {
            "RUNNER_ENVIRONMENT": "self-hosted", "RUNNER_ARCH": "ARM64",
            "GITHUB_EVENT_NAME": "pull_request", "GITHUB_REF": "refs/heads/main",
            "GITHUB_REPOSITORY": "someone/other",
            "LITERUST_BUILD_MODE": "release",
        }.items():
            self.assertFalse(admission.admit_context({**self.env,key:bad},"win32"),key)
        self.assertFalse(admission.admit_context({**self.env,
            "GITHUB_REF":"refs/tags/diagnostic/host-input-build-c98"},"win32"))
    def test_exact_diff_rejects_product_and_other_workflow(self):
        good={("A",p) for p in admission.ADDITIONS}|{("M",p) for p in admission.GUARDS}
        self.assertTrue(admission.admit_diff(good))
        self.assertFalse(admission.admit_diff(good|{("M","src/main.rs")}))
        self.assertFalse(admission.admit_diff(good-{("M",admission.GUARDS[0])}))
        self.assertFalse(admission.admit_diff(good|{("A","tools/extra.py")}))
        self.assertFalse(admission.admit_diff(good|{("A",".github/workflows/extra.yml")}))
        self.assertFalse(admission.admit_diff(good-{("A","examples/host_input/fixed.rs")}))
    def test_exact_reviewed_seven_file_dpi_snapshot(self):
        # Independent digest inventory from the reviewed Fixed+DPI artifacts.
        reviewed = {
            "examples/heading_wheel_host_input.rs": "f5c0de41665914998ff02f1da791163e5e9eb83e9d3ece70e84a8eeae3f3b1c0",
            "examples/host_input/dpi_gate.rs": "7aade0204f9b4adb9a7c6771666318bf733ec54c2d5531e8499d8d9d5660f065",
            "examples/host_input/fixed.rs": "09aade34868a0dd953d289a8984caa4b2787fddc8be005e1e2ff8a29fbac4b3e",
            "examples/host_input/gate.rs": "bf77f4b9e53f14e4b9a2a24e8b9ee143bb754ccb005c4dd42ae51581d1295de2",
            "examples/host_input/native.rs": "d49304622ae4ed7f4fff0253e9112cc8a3b8456de2abd814c23977050cb3511f",
            "examples/host_input/run-owned-fixture.ps1": "39c634c26acc8425bdf82a81dcdf5c336d99608b09e363f190c8972b19bb771a",
            "examples/host_input/verify-prepared-runtime.ps1": "df9945d830b65500e224952f85e71a44ad8da633768686ab821c12b26b125c3e",
        }
        root = MODULE.parent.parent
        for path, digest in reviewed.items():
            self.assertEqual(admission.file_sha(root/path), digest, path)
        changes = {("A", p) for p in reviewed} | {
            ("A", admission.WORKFLOW),
            ("A", "tools/host-input-build-only.py"),
            ("A", "tools/test-host-input-build-only.py"),
        } | {("M", p) for p in admission.GUARDS}
        self.assertEqual(admission.FIXTURE, reviewed)
        self.assertTrue(admission.admit_diff(changes))
        self.assertFalse(admission.admit_diff(changes - {("A", "examples/host_input/dpi_gate.rs")}))
        self.assertFalse(admission.admit_diff(changes | {("A", "examples/host_input/extra.rs")}))

    def test_pe_architecture_requires_real_header_not_filename(self):
        pe=bytearray(128); pe[:2]=b"MZ";pe[60:64]=(64).to_bytes(4,"little")
        pe[64:68]=b"PE\0\0";pe[68:70]=(0x8664).to_bytes(2,"little")
        self.assertTrue(admission.amd64_pe(bytes(pe)))
        self.assertFalse(admission.amd64_pe(b"fake.exe"))
        pe[68:70]=(0x14c).to_bytes(2,"little")
        self.assertFalse(admission.amd64_pe(bytes(pe)))

if __name__ == "__main__":
    unittest.main()
