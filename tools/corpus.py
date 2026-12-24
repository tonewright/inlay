# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Fetch only the pinned GLB inputs for the optional interoperability tests."""
from hashlib import sha256
from pathlib import Path
from urllib.request import urlopen

REVISION = "6927e3f720516e33929f0361d564a2c075f4b3d2"
base = f"https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/{REVISION}/Models"
here = Path(__file__).resolve().parent
cache = here.parent / "target/corpus"
cache.mkdir(parents=True, exist_ok=True)
for record in (here / "corpus.sha256").read_text().splitlines():
    digest, filename = record.split()
    path = cache / filename
    if path.exists() and sha256(path.read_bytes()).hexdigest() == digest:
        continue
    with urlopen(f"{base}/{path.stem}/glTF-Binary/{filename}", timeout=60) as response:
        payload = response.read(1024 * 1024)
    if sha256(payload).hexdigest() != digest:
        raise SystemExit(f"Unexpected digest for {filename}")
    path.write_bytes(payload)
    print(filename)
