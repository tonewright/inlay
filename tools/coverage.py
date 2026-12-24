# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure production Rust line coverage with the toolchain's LLVM tools."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def output(*args):
    return subprocess.check_output(args, text=True).strip()


root = Path(__file__).resolve().parents[1]
os.chdir(root)
host = next(line.split()[1] for line in output("rustc", "-vV").splitlines() if line.startswith("host:"))
bindir = Path(output("rustc", "--print", "sysroot")) / "lib/rustlib" / host / "bin"


def llvm(name):
    exe = shutil.which(name, path=str(bindir)) or shutil.which(name)
    if not exe:
        raise SystemExit("Install LLVM tools with rustup component add llvm-tools-preview")
    return exe


target = root / "target/coverage"
target.mkdir(parents=True, exist_ok=True)
os.environ.update(CARGO_TARGET_DIR=str(target), RUSTFLAGS="-C instrument-coverage")
with tempfile.TemporaryDirectory(dir=target) as run:
    os.environ["LLVM_PROFILE_FILE"] = str(Path(run) / "%p-%m.profraw")
    log = output("cargo", "test", "--locked", "-p", "inlay", "--lib", "--tests", "--message-format=json")
    objects = []
    for line in log.splitlines():
        if line.startswith("{"):
            item = json.loads(line)
            if item["reason"] == "compiler-artifact" and item["profile"]["test"] and item["executable"]:
                if objects:
                    objects.append("-object")
                objects.append(item["executable"])
    profile = target / "tests.profdata"
    subprocess.run([llvm("llvm-profdata"), "merge", "-sparse", *Path(run).glob("*.profraw"),
                    "-o", profile], check=True)

files = sorted(p for p in (root / "src").glob("*.rs") if not p.name.endswith("_tests.rs"))
args = [*objects, "-instr-profile=" + str(profile), *files]
print(output(llvm("llvm-cov"), "report", *args))
report = json.loads(output(llvm("llvm-cov"), "export", "-summary-only", *args))["data"][0]
(target / "summary.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
lines = {Path(f["filename"]).name: f["summary"]["lines"]["percent"] for f in report["files"]}
lines["total"] = report["totals"]["lines"]["percent"]
for key, floor in {"bin.rs": 95, "total": 88}.items():
    if lines[key] < floor:
        raise SystemExit(f"{key} line coverage {lines[key]:.2f}% is below {floor}%")
