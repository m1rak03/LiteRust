"""Synthetic CLI regressions for aggregation. These are not browser performance data."""
import csv
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


TOOL = Path(__file__).with_name("summarize-benchmark.py")
FIELDS = ("Scenario", "Browser", "Repeat", "PrivateMiB", "SumWorkingSetMiB", "CpuPercent")


class BenchmarkSummaryTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write_csv(self, name, rows):
        path = self.root / name
        with path.open("w", newline="", encoding="utf-8-sig") as out:
            writer = csv.writer(out)
            writer.writerow(FIELDS)
            writer.writerows(rows)
        return path

    def cli(self, *files):
        return subprocess.run([sys.executable, "-B", str(TOOL), *map(str, files)],
                              capture_output=True, text=True, check=False)

    def test_run_medians_have_equal_weight(self):
        rows = []
        # The pooled private median is 4.5, while the independent run medians are 3, 20, 90.
        for repeat, samples in ((1, [1, 2, 3, 4, 5]), (2, [10, 30]), (3, [90])):
            rows.extend(("test", "LiteRust", repeat, x, x * 2, 0) for x in samples)
        result = self.cli(self.write_csv("medians.csv", rows))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("test | LiteRust | 3 | 20.00 | 40.00 | 0.00 | "
                      "PrivateMiB=3, SumWorkingSetMiB=3, CpuPercent=3 | "
                      ">=3 independent repeats for all metrics", result.stdout)

    def test_metric_coverage_and_real_zero(self):
        rows = [("test", "LiteRust", 1, 10, 20, "0"),
                ("test", "LiteRust", 2, 11, 22, ""),
                ("test", "LiteRust", 3, 12, "N/A", " ")]
        result = self.cli(self.write_csv("partial.csv", rows))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("test | LiteRust | 3 | 11.00 | 21.00 | 0.00 | "
                      "PrivateMiB=3, SumWorkingSetMiB=2, CpuPercent=1 | "
                      "INSUFFICIENT REPEATS: SumWorkingSetMiB, CpuPercent", result.stdout)
        self.assertEqual(result.stderr, "")

    def test_invalid_samples_not_counted_and_all_missing_row_is_visible(self):
        rows = [("test", "LiteRust", 1, "NaN", "inf", "-Infinity"),
                ("test", "LiteRust", 2, 7, "bad value", "N/A"),
                ("test", "Chrome", 1, "", "", "")]
        result = self.cli(self.write_csv("invalid.csv", rows))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("test | LiteRust | 2 | 7.00 | N/A | N/A | "
                      "PrivateMiB=1, SumWorkingSetMiB=0, CpuPercent=0", result.stdout)
        self.assertIn("test | Chrome | 1 | N/A | N/A | N/A | "
                      "PrivateMiB=0, SumWorkingSetMiB=0, CpuPercent=0", result.stdout)
        self.assertIn("ignored non-numeric or non-finite samples: "
                      "PrivateMiB=1, SumWorkingSetMiB=2, CpuPercent=1", result.stderr)

    def test_finite_but_impossible_values_do_not_count_as_measurements(self):
        rows = [("test", "LiteRust", 1, -8, -16, -0.5),
                ("test", "LiteRust", 2, 0, 0, 0),
                ("test", "LiteRust", 3, 10, 20, 100),
                ("test", "LiteRust", 4, 12, 22, 100.1)]
        result = self.cli(self.write_csv("ranges.csv", rows))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("test | LiteRust | 4 | 10.00 | 20.00 | 50.00 | "
                      "PrivateMiB=3, SumWorkingSetMiB=3, CpuPercent=2 | "
                      "INSUFFICIENT REPEATS: CpuPercent", result.stdout)
        self.assertIn("ignored out-of-range samples: "
                      "PrivateMiB=1, SumWorkingSetMiB=1, CpuPercent=2", result.stderr)

    def test_split_files_do_not_inflate_repeat_count(self):
        part_a = self.write_csv("a.csv", [("test", "LiteRust", 1, 2, "", "")])
        part_b = self.write_csv("b.csv", [("test", "LiteRust", 1, 6, 8, 2)])
        result = self.cli(part_a, part_b)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("test | LiteRust | 1 | 4.00 | 8.00 | 2.00 | "
                      "PrivateMiB=1, SumWorkingSetMiB=1, CpuPercent=1", result.stdout)

    def test_blank_repeat_cannot_be_counted_as_a_run(self):
        result = self.cli(self.write_csv("no-repeat.csv", [("test", "LiteRust", "", 0, 0, 0)]))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("empty Scenario, Browser or Repeat", result.stderr)
        self.assertNotIn("Traceback", result.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
