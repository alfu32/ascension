# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Tests of the Store submission helper: python3 -m unittest discover -s scripts/release -p 'test_*.py' -v"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import msstore  # noqa: E402


class MsstoreTests(unittest.TestCase):
    def test_package_names_and_version(self):
        names = msstore.package_files("0.211.0")
        self.assertEqual(names["x64"], "ascension-0.211.0-windows-x64.msix")
        self.assertEqual(names["arm64"], "ascension-0.211.0-windows-arm64.msix")
        self.assertEqual(msstore.msix.package_version("0.211.0"), "1.211.0.0")

    def test_pending_plan(self):
        self.assertEqual(msstore.plan_pending(None), "none")
        for state in ("PendingCommit", "CommitFailed", "CertificationFailed"):
            self.assertEqual(msstore.plan_pending(state), "replace")
        for state in ("CommitStarted", "PreProcessing", "Certification", "PendingPublication",
                      "Publishing", "Release"):
            self.assertEqual(msstore.plan_pending(state), "skip")

    def test_release_notes(self):
        body = ("Fixes and a new launcher.\n\n![shot](https://x/y.png)\n- See [the docs](https://z)\n\n"
                "Ascension — Rise of Man 0.211.0.\n\n- Linux: stuff\n")
        self.assertEqual(msstore.release_notes(body), "Fixes and a new launcher.\n\n- See the docs")
        self.assertEqual(msstore.release_notes("Ascension — Rise of Man 0.211.0.\n\n- Linux"), "")
        self.assertLessEqual(len(msstore.release_notes("x" * 5000)), msstore.NOTES_LIMIT)

    def test_edit_submission(self):
        created = {"applicationPackages": [{"fileName": "old.msix", "fileStatus": "Uploaded"}],
                   "listings": {"en-us": {"baseListing": {"title": "A", "releaseNotes": "old"}}}}
        edited = msstore.edit_submission(created, ["a.msix", "b.msix"], "new")
        self.assertEqual([p["fileStatus"] for p in edited["applicationPackages"]],
                         ["PendingDelete", "PendingUpload", "PendingUpload"])
        self.assertEqual(edited["listings"]["en-us"]["baseListing"],
                         {"title": "A", "releaseNotes": "new"})
        self.assertEqual(created["listings"]["en-us"]["baseListing"]["releaseNotes"], "old")
        kept = msstore.edit_submission(created, ["a.msix"], "")
        self.assertEqual(kept["listings"]["en-us"]["baseListing"]["releaseNotes"], "old")


    def test_release_notes_drop_tables_rules_and_bold(self):
        body = ("## What's new\n\n- **Coffee**: a button.\n\n| | |\n| --- | --- |\n"
                "| ![a](x.png) | ![b](y.png) |\n\n---\n\nAscension \u2014 Rise of Man 1.2.3.\n- downloads\n")
        self.assertEqual(msstore.release_notes(body), "What's new\n\n- Coffee: a button.")


if __name__ == "__main__":
    unittest.main()
