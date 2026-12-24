# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Build the private archive, audit its contents, and run tests in Cargo's unpacked copy."""
import json
from pathlib import Path
import re
import subprocess
import tarfile

root = Path(__file__).resolve().parents[1]


def cargo(*args):
    subprocess.run(["cargo", *args], cwd=root, check=True)


meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"], cwd=root))
package, = meta["packages"]
if package["publish"] != []:
    raise SystemExit("Registry publishing must stay disabled")
cargo("package", "--locked")
prefix = f'{package["name"]}-{package["version"]}'
directory = Path(meta["target_directory"]) / "package"
unpacked = directory / prefix
with tarfile.open(directory / f"{prefix}.crate", "r:gz") as archive:
    paths = {Path(m.name).relative_to(prefix).as_posix() for m in archive if m.isfile()}
for name in paths:
    if name in {".cargo_vcs_info.json", "Cargo.toml", "Cargo.toml.orig", "Cargo.lock", "LICENSE",
                "README.md", "CHANGELOG.md", "tools/corpus.sha256", "tools/corpus.py", "tools/blender.py"}:
        continue
    if not re.fullmatch(r"(?:(?:src|examples|benches|tests)/[\w/]+\.rs|docs/[\w-]+\.md)", name):
        raise SystemExit(f"Unexpected package entry {name}")
for name in paths:
    if not name.endswith(".md"):
        continue
    doc = unpacked / name
    for target in re.findall(r"\]\(([^)]+)\)", doc.read_text(encoding="utf-8")):
        if target.startswith(("https://", "#")):
            continue
        path = (doc.parent / target.split("#")[0]).resolve().relative_to(unpacked.resolve())
        if path.as_posix() not in paths:
            raise SystemExit(f"Broken link in {name} to {target}")
print(f"Verified package contents and local links in {len(paths)} files", flush=True)
for features in [[], ["--no-default-features"]]:
    cargo("test", "--locked", "--quiet", "--manifest-path", str(unpacked / "Cargo.toml"), *features)
