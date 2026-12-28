# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Compare this working tree to the consumer baselines without adding library dependencies."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
baselines = {
    "0.10": "18ebf9b81237df3d9b956f06615363d3c4f0f4fb",
    "0.9": "05f46b83b795e43fb2304b04c23da5db86e9c835",
    "0.8": "b55320047f39bf8844a760d6f5078b73ea56d224",
    "0.6": "9a1f0a881d5a6bddeff3d2c4b1ebcb3cf5d8f5f6",
    "0.7": "b103b10edfb7d1c92b6aadd5dbd58f7958fa5f59",
}
args = argparse.ArgumentParser(description=__doc__)
args.add_argument("--runs", type=int, default=3)
args.add_argument("--baseline", choices=baselines)
options = args.parse_args()
runs = options.runs
if options.baseline:
    baselines = {options.baseline: baselines[options.baseline]}
if runs < 1:
    args.error("runs must be positive")


def git(*command):
    return subprocess.check_output(["git", *command], cwd=root)


target = root / "target/history"
target.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(dir=target) as scratch:
    work = Path(scratch)
    for version, rev in baselines.items():
        old = work / version
        for path in git("ls-tree", "-r", "--name-only", rev, "src", "benches", "Cargo.toml").decode().splitlines():
            dest = old / path
            dest.parent.mkdir(exist_ok=True, parents=True)
            dest.write_bytes(git("show", f"{rev}:{path}"))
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
[dependencies]
inlay = {{path = "../../../..", default-features = false}}
oldinlay = {{package = "inlay", path = "../{version}", default-features = false}}
serde_json = "1"
""", encoding="utf-8")
        for run in range(1, runs + 1):
            print(f"baseline {version} {rev} run {run}", flush=True)
            subprocess.run(["cargo", "run", "--release", "--offline", "--target-dir", str(target)],
                           cwd=project, check=True)
