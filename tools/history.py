# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Compare this working tree to the consumer baselines without adding library dependencies."""
import argparse
import io
import os
import zipfile
import statistics
from pathlib import Path
import shutil
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
baselines = {
    "0.12": "330f14a77d6b1afff0405f419dbed238ffb3af9f",
    "0.11": "76eb03ea307b6ff77ed3daee456661ffcf11498d",
    "0.10": "18ebf9b81237df3d9b956f06615363d3c4f0f4fb",
    "0.9": "05f46b83b795e43fb2304b04c23da5db86e9c835",
    "0.8": "b55320047f39bf8844a760d6f5078b73ea56d224",
    "0.6": "9a1f0a881d5a6bddeff3d2c4b1ebcb3cf5d8f5f6",
    "0.7": "b103b10edfb7d1c92b6aadd5dbd58f7958fa5f59",
}
args = argparse.ArgumentParser(description=__doc__)
args.add_argument("--runs", type=int, default=3)
args.add_argument("--baseline", choices=baselines)
args.add_argument("--report", type=Path, help="write paired medians and heap changes for one baseline")
options = args.parse_args()
runs = options.runs
if options.baseline:
    baselines = {options.baseline: baselines[options.baseline]}
if options.report and not options.baseline:
    args.error("--report requires --baseline")
if runs < 1:
    args.error("runs must be positive")


def git(*command):
    return subprocess.check_output(["git", *command], cwd=root)


def measure(project, *flags, swap=False):
    env = os.environ.copy()
    if swap:
        env["INLAY_SWAP_BUFFERS"] = "1"
    else:
        env.pop("INLAY_SWAP_BUFFERS", None)
    data = subprocess.check_output(["cargo", "run", "--release", "--offline", "--target-dir", str(target), *flags],
                                   cwd=project, text=True, env=env)
    print(data, end="", flush=True)
    return data.splitlines()


def micros(value):
    return f"{value:.4f}" if value < 1 else f"{value:.2f}"


def report(samples, heap):
    timings = {}
    memory = {}
    for run in samples:
        for line in run:
            if " vertices," in line:
                case = line
            if " us " in line:
                name, a, _, b, _, _ = line.rsplit(None, 5)
                timings.setdefault((case, name.strip()), []).append((float(a), float(b)))
    for line in heap:
        if " vertices," in line:
            case = line
        if line.startswith("heap|"):
            _, name, *numbers = line.split("|")
            memory[case, name] = list(map(int, numbers))
    with options.report.open("w", encoding="utf-8") as out:
        print(f"## Inlay vs {options.baseline}, {runs} runs", file=out)
        print("Positive time changes are slower. Heap columns show current minus baseline.\n", file=out)
        print("| Fixture | Operation | Current µs | Prior µs | Median change | Slower runs | Allocations | Peak bytes |", file=out)
        print("|---|---|---:|---:|---:|---:|---:|---:|", file=out)
        for (case, name), pairs in timings.items():
            a, b = map(statistics.median, zip(*pairs))
            ratios = [(x/y-1)*100 for x,y in pairs if y]
            delta = f"{statistics.median(ratios):+.1f}%" if len(ratios)==runs else "n/a"
            slower = sum(x>y for x,y in pairs)
            alloc, peak = memory.get((case,name), ("—", "—"))
            print(f"| {case} | {name} | {micros(a)} | {micros(b)} | {delta} | {slower}/{runs} | {alloc} | {peak} |", file=out)


target = root / "target/history"
target.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(dir=target) as scratch:
    work = Path(scratch)
    for version, rev in baselines.items():
        old = work / version
        archive = git("archive", "--format=zip", rev, "src", "benches", "Cargo.toml")
        with zipfile.ZipFile(io.BytesIO(archive)) as files:
            files.extractall(old)
        project = work / f"compare-{version}"
        (project / "src").mkdir(parents=True)
        shutil.copy(root / "Cargo.lock", project)
        shutil.copy(root / "benches/fixtures/parts.rs", project / "src/parts.rs")
        shutil.copy(root / "tools/history.rs", project / "src/main.rs")
        shutil.copy(root / "benches/fixtures/mod.rs", project / "src/fixtures.rs")
        (project / "Cargo.toml").write_text(f"""
[workspace]
[package]
name = "history"
version = "0.0.0"
edition = "2024"
publish = false
[features]
recent = []
default = { '["recent"]' if version in ("0.10","0.11","0.12") else '[]' }
[dependencies]
inlay = {{path = "../../../..", default-features = false}}
oldinlay = {{package = "inlay", path = "../{version}", default-features = false}}
serde_json = "1"
allocation-counter = {{version = "0.8", optional = true}}
""", encoding="utf-8")
        samples = []
        for run in range(1, runs + 1):
            print(f"baseline {version} {rev} run {run}", flush=True)
            samples.append(measure(project, swap=run % 2 == 0))
        if options.report:
            report(samples, measure(project, "--features", "allocation-counter"))
