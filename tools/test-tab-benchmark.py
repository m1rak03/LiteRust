"""Exercise the actual PowerShell tab benchmark entry point with synthetic local executables.
Run on Linux with pwsh installed (LITERUST_PWSH can select a portable executable).
No browser performance results are generated.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

TOOL = Path(__file__).with_name("benchmark-tab-resources-windows.ps1").resolve()
PWSH = os.environ.get("LITERUST_PWSH") or shutil.which("pwsh")
COMPLETE = dict(private_bytes=1048576, working_set_bytes=2097152, process_count=2,
                memory_coverage=2, cpu_percent=1.5, cpu_coverage=2,
                partial_inventory=False)


class TabBenchmarkTests(unittest.TestCase):
    def setUp(self):
        if not PWSH:
            self.fail("pwsh is required for the benchmark entry-point regression")
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)

    def cli(self, baseline, candidate, *, repeats=1, compare_cache=False):
        for name, sample in (("baseline", baseline), ("candidate", candidate)):
            fixture = self.root / name
            fixture.write_text(
                "#!/usr/bin/env python3\n"
                "import json, os, pathlib\n"
                "assert os.environ['LITERUST_BENCHMARK_TABS'] == '1'\n"
                "pathlib.Path(os.environ['LITERUST_SESSION_TEST_ROOT'], 'tab-load.json').write_text("
                + repr(json.dumps(dict(version=name, runtime="fixture-runtime", tabs=1,
                                       live_tabs=1, sample=sample))) + ")\n",
                encoding="utf-8")
            fixture.chmod(0o755)
        script = self.root / "run.ps1"
        script.write_text(
            "param([string]$Tool, [string]$Baseline, [string]$Candidate)\n"
            "$ErrorActionPreference = 'Stop'\n"
            + "$rows = @(& $Tool -Baseline $Baseline -Candidate $Candidate -Tabs 1"
            + (f" -Repeats {repeats}" if repeats is not None else "")
            + (" -CompareHomeCache" if compare_cache else "")
            + ")\nConvertTo-Json -InputObject $rows -Compress -Depth 4\n",
            encoding="utf-8")
        return subprocess.run(
            [PWSH, "-NoProfile", "-NonInteractive", "-File", str(script), str(TOOL),
             str(self.root / "baseline"), str(self.root / "candidate")],
            capture_output=True, text=True, timeout=30, check=False)

    def rows(self, result):
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_missing_cpu_is_not_a_measured_zero(self):
        a, b = self.rows(self.cli(dict(COMPLETE, cpu_percent=None, cpu_coverage=0),
                                  dict(COMPLETE, cpu_percent=0)))
        self.assertIsNone(a["CpuPercent"])
        self.assertEqual(b["CpuPercent"], 0)

    def test_incomplete_measurements_are_not_complete_totals(self):
        a, b = self.rows(self.cli(dict(COMPLETE, memory_coverage=1, cpu_coverage=1),
                                  dict(COMPLETE, partial_inventory=True)))
        for row in (a, b):
            self.assertIsNone(row["PrivateMiB"])
            self.assertIsNone(row["SumWorkingSetMiB"])
            self.assertIsNone(row["CpuPercent"])
        self.assertEqual(a["MemorySampled"], 1)
        self.assertEqual(a["CpuSampled"], 1)

    def test_full_zero_memory_is_a_valid_measurement(self):
        a, _ = self.rows(self.cli(dict(COMPLETE, private_bytes=0, working_set_bytes=0),
                                  COMPLETE, compare_cache=True))
        self.assertEqual(a["PrivateMiB"], 0)
        self.assertEqual(a["SumWorkingSetMiB"], 0)

    def test_cache_comparison_still_rejects_partial_inventory(self):
        r = self.cli(dict(COMPLETE, memory_coverage=1), COMPLETE, compare_cache=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("Incomplete process inventory", r.stderr)

    def test_default_requires_three_independent_restarts_and_alternates(self):
        rows = self.rows(self.cli(COMPLETE, COMPLETE, repeats=None))
        self.assertEqual([(r["Run"], r["Role"]) for r in rows], [
            (1, "baseline"), (1, "candidate"), (2, "candidate"), (2, "baseline"),
            (3, "baseline"), (3, "candidate")
        ])


if __name__ == "__main__":
    unittest.main(verbosity=2)
