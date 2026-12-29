# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Compare parsing and position edits in two independent release executables."""
import argparse
import filecmp
import io
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BASE = "76eb03ea307b6ff77ed3daee456661ffcf11498d"  # 0.11.0


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def build(stage, revision):
    files = git("archive", "--format=zip", revision, "Cargo.toml", "Cargo.lock", "src", "benches")
    with zipfile.ZipFile(io.BytesIO(files)) as archive:
        archive.extractall(stage)
    shutil.copytree(ROOT / "benches/fixtures", stage / "benches/fixtures", dirs_exist_ok=True)
    (stage / "examples").mkdir()
    shutil.copy(ROOT / "tools/edits.rs", stage / "examples/edits.rs")
    # Independent caches prevent Cargo from reusing a same-version build after extraction.
    target = stage / "target"
    subprocess.run(["cargo", "build", "--release", "--locked", "--no-default-features",
                    "--example", "edits", "--target-dir", str(target)], cwd=stage, check=True)
    return target / "release/examples" / ("edits.exe" if os.name == "nt" else "edits")


def measure(program):
    data = subprocess.check_output([program], text=True)
    return {name: float(t) for name, t in (line.split("\t") for line in data.splitlines())}


def paired(programs, runs):
    samples = []
    for i in range(runs):
        order = -1 if i % 2 else 1
        pair = [measure(program) for program in programs[::order]]
        samples.append(pair[::order])
    return samples


def report(samples):
    names = samples[0][0].keys()
    if not names or any(run.keys() != names for pair in samples for run in pair):
        raise ValueError("the two executables must report the same cases")
    print("| Case | Baseline µs | Candidate µs | Change | Range | Slower |")
    print("| --- | ---: | ---: | ---: | ---: | ---: |")
    for name in names:
        a, b = zip(*[(x[name], y[name]) for x, y in samples])
        ratios = [100 * (y / x - 1) for x, y in zip(a, b)]
        print(f"| {name} | {statistics.median(a):.2f} | {statistics.median(b):.2f} "
              f"| {statistics.median(ratios):+.1f}% | {min(ratios):+.1f} to {max(ratios):+.1f}% "
              f"| {sum(r > 0 for r in ratios)}/{len(ratios)} |")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", default=BASE)
    parser.add_argument("--candidate", default="HEAD")
    parser.add_argument("--runs", type=int, default=6)
    args = parser.parse_args()
    if args.runs < 2 or args.runs % 2:
        parser.error("use an even number of runs, at least two")
    scratch = ROOT / "target/scratch"
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch) as temp:
        work = Path(temp)
        programs = []
        for label, rev in [("baseline", args.baseline), ("candidate", args.candidate)]:
            sha = git("rev-parse", "--verify", "--end-of-options", rev + "^{commit}").decode().strip()
            exe = build(work / label, sha)
            programs.append(exe)
            print(f"{label} {sha}, {exe.stat().st_size} bytes")
        if hasattr(os, "sched_getaffinity"):
            cpu = min(os.sched_getaffinity(0))
            os.sched_setaffinity(0, {cpu})
            print(f"Logical CPU {cpu}, load averages before timing {os.getloadavg()}")
        original, revised = work / "original", work / "revised"
        for program, path in zip(programs, [original, revised]):
            subprocess.run([program, path], check=True)
        if not filecmp.cmp(original, revised, shallow=False):
            raise ValueError("input or output GLB bytes differ between revisions")
        print(f"Verified {original.stat().st_size} bytes across both builds. Positive changes are slower.\n")
        report(paired(programs, args.runs))
        if hasattr(os, "getloadavg"):
            print(f"\nLoad averages after timing {os.getloadavg()}")


if __name__ == "__main__":
    main()
