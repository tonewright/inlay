# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Build and test the Cargo package. Optionally stage verified GitHub release assets."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
from shutil import copyfile
import subprocess
import tarfile
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile

root = Path(__file__).resolve().parents[1]


def cargo(*args):
    subprocess.run(["cargo", *args], cwd=root, check=True)


def stage_assets(target, unpacked, crate):
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    vcs = json.loads((unpacked / ".cargo_vcs_info.json").read_text(encoding="utf-8"))
    if vcs["git"].get("dirty") or vcs["git"]["sha1"] != revision:
        raise SystemExit("Packaged source must match the checkout revision")

    destination = target / "release-assets"
    docs_name = f"{crate.stem}-rustdoc.zip"
    expected = {crate.name, docs_name, "SHA256SUMS"}
    if destination.exists() and any(p.name not in expected for p in destination.iterdir()):
        raise SystemExit(f"Unexpected files in {destination}. Use a clean target directory.")

    scratch = target / "scratch"
    scratch.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=scratch) as work:
        build = Path(work)
        subprocess.run(["cargo", "doc", "--locked", "--no-deps", "--all-features", "--lib",
                        "--manifest-path", str(unpacked / "Cargo.toml"), "--target-dir", str(build)],
                       cwd=root, env=dict(os.environ, RUSTDOCFLAGS="-D warnings"), check=True)
        doc = build / "doc"
        if not (doc / "inlay/index.html").is_file():
            raise SystemExit("Missing Rustdoc entry point")
        with ZipFile(build / docs_name, "w", ZIP_DEFLATED) as archive:
            for page in sorted(doc.rglob("*")):
                if page.is_file() and page.name != ".lock":
                    archive.write(page, page.relative_to(doc).as_posix())
            archive.write(unpacked / "LICENSE", "LICENSE")
            archive.writestr("REVISION", revision + "\n")

        with ZipFile(build / docs_name) as archive:
            if archive.testzip() is not None:
                raise SystemExit("Corrupt Rustdoc archive")

        copyfile(crate, build / crate.name)
        checksums = "".join(f"{sha256((build / name).read_bytes()).hexdigest()} *{name}\n"
                            for name in (crate.name, docs_name))
        (build / "SHA256SUMS").write_text(checksums, encoding="ascii", newline="\n")
        destination.mkdir(exist_ok=True)
        for name in (crate.name, docs_name, "SHA256SUMS"):
            (build / name).replace(destination / name)
    print(f"Verified release assets in {destination}", flush=True)


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--assets", action="store_true", help="also stage the package, offline docs and checksums")
args = parser.parse_args()
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"], cwd=root))
package, = meta["packages"]
if package["publish"] != []:
    raise SystemExit("Registry publishing must stay disabled")
cargo("package", "--locked")
prefix = f'{package["name"]}-{package["version"]}'
directory = Path(meta["target_directory"]) / "package"
unpacked = directory / prefix
crate = directory / f"{prefix}.crate"
with tarfile.open(crate, "r:gz") as archive:
    paths = {Path(m.name).relative_to(prefix).as_posix() for m in archive if m.isfile()}
for name in paths:
    if name in {".cargo_vcs_info.json", "Cargo.toml", "Cargo.toml.orig", "Cargo.lock", "LICENSE",
                "README.md", "CHANGELOG.md"}:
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

if args.assets:
    stage_assets(directory.parent, unpacked, crate)
