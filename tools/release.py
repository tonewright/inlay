# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Render GitHub release notes for the package at HEAD. No remote writes."""
import json
from pathlib import Path
import re
import subprocess
import sys


def notes(version, changelog, repository, sha):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Expected a stable version without a v prefix")
    sections = re.split(r"^## (.+)$", changelog, flags=re.MULTILINE)
    bodies = [body.strip() for name, body in zip(sections[1::2], sections[2::2]) if name == version]
    if len(bodies) != 1 or not bodies[0]:
        raise ValueError(f"Expected exactly one nonempty changelog entry for {version}")
    base = f"https://github.com/{repository}/blob/{sha}/"
    body = re.sub(r"\]\((?=(?:docs|examples)/)", f"]({base}", bodies[0])
    return (f"{body}\n\n"
            f"[Installation]({base}README.md#install) · [Validation]({base}docs/VALIDATION.md) · "
            f"[License]({base}LICENSE)\n\n"
            f"Git revision `{sha}`. Download `inlay-{version}.crate` for the tested source package "
            f"or `inlay-{version}-rustdoc.zip` for the offline API reference. "
            "Open `inlay/index.html` after extraction. Verify both downloads with `SHA256SUMS`.")


def render(version=None):
    raw = subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"])
    package, = json.loads(raw)["packages"]
    if package["publish"] != []:
        raise ValueError("Cargo publishing must stay disabled")
    if version is not None and version != package["version"]:
        raise ValueError("Version differs from Cargo.toml")
    sha = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    return notes(package["version"], Path("CHANGELOG.md").read_text(encoding="utf-8"),
                 package["repository"].removeprefix("https://github.com/"), sha)


if __name__ == "__main__":
    print(render(*sys.argv[1:]))
