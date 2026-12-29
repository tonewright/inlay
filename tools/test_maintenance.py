# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Offline regression tests for the corpus, benchmark reports and GitHub release notes."""
from contextlib import redirect_stdout
from hashlib import sha256
from io import BytesIO, StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import call, patch
from urllib.error import HTTPError, URLError

import corpus
import edits
import release


def response(data, size=None):
    stream = BytesIO(data)
    stream.headers = {} if size is None else {"Content-Length": str(size)}
    return stream


def failed(status):
    return HTTPError("https://example.invalid", status, "unavailable", {}, None)


@patch("corpus.sleep")
@patch("corpus.urlopen")
class CorpusTests(unittest.TestCase):
    def setUp(self):
        scratch = corpus.HERE.parent / "target/scratch"
        scratch.mkdir(parents=True, exist_ok=True)
        folder = TemporaryDirectory(dir=scratch)
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "Box.glb"
        self.digest = sha256(b"sample").hexdigest()

    def test_retry_then_reuse_verified_cache(self, fetch, sleep):
        fetch.side_effect = [failed(503), URLError(TimeoutError()), response(b"sample")]
        corpus.ensure_sample(self.path, self.digest)
        corpus.ensure_sample(self.path, self.digest)
        self.assertEqual(fetch.call_count, 3)
        self.assertEqual(sleep.call_args_list, [call(1), call(2)])
        self.assertEqual(self.path.read_bytes(), b"sample")

    def test_truncated_transfer_is_retried(self, fetch, sleep):
        fetch.side_effect = [response(b"sam", 6), response(b"sample", 6)]
        corpus.ensure_sample(self.path, self.digest)
        sleep.assert_called_once_with(1)
        self.assertEqual(self.path.read_bytes(), b"sample")

    def test_retry_budget(self, fetch, sleep):
        fetch.side_effect = [failed(429) for _ in range(4)]
        with self.assertRaises(HTTPError):
            corpus.ensure_sample(self.path, self.digest)
        self.assertEqual(sleep.call_args_list, [call(1), call(2), call(4)])
        self.assertFalse(self.path.exists())

    def test_missing_resource_and_digest_error_are_final(self, fetch, sleep):
        self.path.write_bytes(b"old")
        fetch.side_effect = [failed(404), response(b"wrong", 5)]
        with self.assertRaises(HTTPError):
            corpus.ensure_sample(self.path, self.digest)
        with self.assertRaises(SystemExit):
            corpus.ensure_sample(self.path, self.digest)
        sleep.assert_not_called()
        self.assertEqual(self.path.read_bytes(), b"old")


class ReleaseTests(unittest.TestCase):
    def test_only_the_requested_section_with_revision_links(self):
        text = "## 1.0.0\n[Guide](docs/a.md)\n\n## 0.9.0\nOlder"
        result = release.notes("1.0.0", text, "org/lib", "abc")
        self.assertIn("[Guide](https://github.com/org/lib/blob/abc/docs/a.md)", result)
        self.assertNotIn("Older", result)
        for name in ("inlay-1.0.0.crate", "inlay-1.0.0-rustdoc.zip", "SHA256SUMS"):
            self.assertIn(name, result)

    def test_missing_empty_or_duplicate_notes_fail(self):
        for text in ["## 1.0.1\nNext", "## 1.0.0\n", "## 1.0.0\nA\n## 1.0.0\nB"]:
            with self.subTest(text=text), self.assertRaises(ValueError):
                release.notes("1.0.0", text, "org/lib", "abc")


class EditReportTests(unittest.TestCase):
    def test_reverse_launch_order_keeps_each_baseline_with_its_candidate(self):
        times = [{"parse": n} for n in (10, 15, 10, 20)]
        with patch("edits.measure", side_effect=times) as run:
            pairs = edits.paired(["old", "new"], 2)
        self.assertEqual(run.call_args_list, [call("old"), call("new"), call("new"), call("old")])
        output = StringIO()
        with redirect_stdout(output):
            edits.report(pairs)
        self.assertIn("| parse | 15.00 | 12.50 | +0.0% | -50.0 to +50.0% | 1/2 |", output.getvalue())

    def test_differing_case_lists_fail_before_reporting(self):
        with self.assertRaises(ValueError):
            edits.report([[{"edit": 1}, {"parse": 1}]])
