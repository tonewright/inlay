# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Fetch and verify the pinned GLB inputs for the interoperability tests."""
from hashlib import sha256
from http.client import IncompleteRead
from pathlib import Path
from time import sleep
from urllib.error import HTTPError, URLError
from urllib.request import urlopen

REVISION = "6927e3f720516e33929f0361d564a2c075f4b3d2"
BASE = f"https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/{REVISION}/Models"
HERE = Path(__file__).resolve().parent
RETRY_STATUS = {408, 429, 500, 502, 503, 504}
MAX_BYTES = 1024 * 1024


def fetch(url):
    for delay in (1, 2, 4, None):
        try:
            with urlopen(url, timeout=30) as response:
                size = response.headers.get("Content-Length")
                payload = response.read(MAX_BYTES + 1)
                if size is not None and len(payload) < int(size) <= MAX_BYTES:
                    raise IncompleteRead(payload, int(size) - len(payload))
                return payload
        except (HTTPError, URLError, TimeoutError, ConnectionError, IncompleteRead) as error:
            if isinstance(error, HTTPError):
                error.close()
                if error.code not in RETRY_STATUS:
                    raise
            elif isinstance(error, URLError) and not isinstance(error.reason, (ConnectionError, TimeoutError)):
                raise
            if delay is None:
                raise
            print(f"{error}. Retrying in {delay}s", flush=True)
            sleep(delay)


def ensure_sample(path, digest):
    if path.exists() and path.stat().st_size <= MAX_BYTES and sha256(path.read_bytes()).hexdigest() == digest:
        return
    payload = fetch(f"{BASE}/{path.stem}/glTF-Binary/{path.name}")
    if len(payload) > MAX_BYTES or sha256(payload).hexdigest() != digest:
        raise SystemExit(f"Unexpected size or digest for {path.name}")
    path.write_bytes(payload)
    print(path.name)


def main():
    cache = HERE.parent / "target/corpus"
    cache.mkdir(parents=True, exist_ok=True)
    for record in (HERE / "corpus.sha256").read_text().splitlines():
        digest, filename = record.split()
        ensure_sample(cache / filename, digest)


if __name__ == "__main__":
    main()
