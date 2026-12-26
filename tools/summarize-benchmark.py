"""Aggregate Windows runs. Usage: python tools/summarize-benchmark.py run-1.csv run-2.csv"""
import csv
import math
import statistics
import sys
from collections import Counter, defaultdict


METRICS = ("PrivateMiB", "SumWorkingSetMiB", "CpuPercent")
KEY_FIELDS = ("Scenario", "Browser", "Repeat")
MIN_REPEATS = 3


def summarize(paths):
    runs = defaultdict(lambda: defaultdict(list))
    for path in paths:
        invalid = Counter()
        out_of_range = Counter()
        with open(path, encoding="utf-8-sig", newline="") as source:
            reader = csv.DictReader(source)
            missing = set(KEY_FIELDS) - set(reader.fieldnames or ())
            if missing:
                raise ValueError(f"{path}: missing required columns: {', '.join(sorted(missing))}")
            for row in reader:
                key = tuple((row[field] or "").strip() for field in KEY_FIELDS)
                if not all(key):
                    raise ValueError(f"{path}:{reader.line_num}: empty Scenario, Browser or Repeat")
                samples = runs[key]  # Keep a visible N/A row even if no metric was measured.
                for metric in METRICS:
                    raw = (row.get(metric) or "").strip()
                    if not raw or raw.upper() == "N/A":
                        continue
                    try:
                        value = float(raw)
                    except ValueError:
                        invalid[metric] += 1
                        continue
                    if not math.isfinite(value):
                        invalid[metric] += 1
                    elif value < 0 or (metric == "CpuPercent" and value > 100):
                        out_of_range[metric] += 1
                    else:
                        samples[metric].append(value)
        if invalid:
            counts = ", ".join(f"{m}={invalid[m]}" for m in METRICS if invalid[m])
            print(f"{path}: ignored non-numeric or non-finite samples: {counts}", file=sys.stderr)
        if out_of_range:
            counts = ", ".join(f"{m}={out_of_range[m]}" for m in METRICS if out_of_range[m])
            print(f"{path}: ignored out-of-range samples: {counts}", file=sys.stderr)

    scenarios = defaultdict(lambda: defaultdict(list))
    runs_seen = Counter()
    for (scenario, browser, _repeat), samples in runs.items():
        key = scenario, browser
        runs_seen[key] += 1
        medians = scenarios[key]
        for metric, values in samples.items():
            medians[metric].append(statistics.median(values))

    print("Scenario | Browser | Runs | median private MiB | median summed WS MiB | CPU % | Valid repeats | Status")
    for (scenario, browser), medians in sorted(scenarios.items()):
        counts = {m: len(medians[m]) for m in METRICS}
        values = [f"{statistics.median(medians[m]):.2f}" if counts[m] else "N/A" for m in METRICS]
        coverage = ", ".join(f"{m}={counts[m]}" for m in METRICS)
        insufficient = [m for m in METRICS if counts[m] < MIN_REPEATS]
        status = ("INSUFFICIENT REPEATS: " + ", ".join(insufficient) if insufficient
                  else f">={MIN_REPEATS} independent repeats for all metrics")
        print(" | ".join([scenario, browser, str(runs_seen[scenario, browser]), *values, coverage, status]))
    print("Runs counts distinct Repeat IDs per scenario/browser; valid repeats count IDs with a finite, in-range sample for that metric.")
    print("Use a new Repeat ID for every independent browser restart; samples with the same ID form one run.")
    print("Private bytes are committed memory; summed working sets double-count shared pages. Neither is unique RAM.")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("Pass real benchmark CSV files; no measurements are bundled.")
    try:
        summarize(sys.argv[1:])
    except (OSError, ValueError, csv.Error) as error:
        sys.exit(str(error))
