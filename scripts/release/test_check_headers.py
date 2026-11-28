# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Tests of the copyright notice check: python3 -m unittest discover -s scripts/release -p 'test_*.py' -v"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_headers  # noqa: E402
from check_headers import NOTICE  # noqa: E402


class PlacementTests(unittest.TestCase):
    def fixed(self, path, text):
        label, style = check_headers.kind(path)
        out = check_headers.with_notice(text, label, style)
        self.assertTrue(check_headers.has_notice(out, label, style), out)
        self.assertEqual(check_headers.with_notice(out, label, style), out, "fix is idempotent")
        return out

    def test_rust_notice_goes_above_the_module_doc(self):
        out = self.fixed("app/crates/x/src/lib.rs", "//! The crate.\n\nfn f() {}\n")
        self.assertEqual(out, f"// {NOTICE}\n//! The crate.\n\nfn f() {{}}\n")

    def test_shebang_and_encoding_lines_stay_first(self):
        out = self.fixed("tool.py", "#!/usr/bin/env python3\n# -*- coding: utf-8 -*-\n\"\"\"Doc.\"\"\"\n")
        self.assertEqual(out.splitlines()[:3],
                         ["#!/usr/bin/env python3", "# -*- coding: utf-8 -*-", f"# {NOTICE}"])
        out = self.fixed("run.sh", "#!/bin/sh\nset -eu\n")
        self.assertEqual(out, f"#!/bin/sh\n# {NOTICE}\nset -eu\n")
        out = self.fixed("packaging/linux/AppRun", "#!/bin/sh\nexec x\n")
        self.assertEqual(out.splitlines()[1], f"# {NOTICE}")

    def test_glsl_version_line_stays_first(self):
        out = self.fixed("app/assets/shaders/a.fs", "#version 330\nvoid main() {}\n")
        self.assertEqual(out, f"#version 330\n// {NOTICE}\nvoid main() {{}}\n")
        out = self.fixed("app/assets/shaders/n.glsl", "float f();\n")
        self.assertEqual(out, f"// {NOTICE}\nfloat f();\n")

    def test_markup_goes_after_the_doctype_or_declaration(self):
        out = self.fixed("site/templates/page.html", "<!doctype html>\n<html>\n")
        self.assertEqual(out, f"<!doctype html>\n<!-- {NOTICE} -->\n<html>\n")
        out = self.fixed("a.xml", '<?xml version="1.0"?>\n<a/>\n')
        self.assertEqual(out.splitlines()[1], f"<!-- {NOTICE} -->")
        out = self.fixed("app/assets/hud/icons/x.svg", "<svg/>\n")
        self.assertEqual(out, f"<!-- {NOTICE} -->\n<svg/>\n")

    def test_other_styles(self):
        self.assertEqual(self.fixed("a.sql", "SELECT 1;\n"), f"-- {NOTICE}\nSELECT 1;\n")
        self.assertEqual(self.fixed("a.css", "a {}\n"), f"/* {NOTICE} */\na {{}}\n")
        self.assertEqual(self.fixed("a.toml", "[x]\n"), f"# {NOTICE}\n[x]\n")
        self.assertEqual(self.fixed("a.yml", "name: x\n"), f"# {NOTICE}\nname: x\n")
        self.assertEqual(self.fixed("a.js", ""), f"// {NOTICE}\n")

    def test_a_misplaced_notice_is_moved(self):
        text = f"#!/bin/sh\nset -eu\n# {NOTICE}\n"
        self.assertFalse(check_headers.has_notice(text, "shell", "hash"))
        self.assertEqual(self.fixed("a.sh", text), f"#!/bin/sh\n# {NOTICE}\nset -eu\n")

    def test_windows_line_endings_are_kept(self):
        self.assertEqual(self.fixed("a.ps1", "Write-Host x\r\n"), f"# {NOTICE}\r\nWrite-Host x\r\n")

    def test_which_files_are_checked(self):
        kind = check_headers.kind
        for path in ("app/crates/rom-sim/build.rs", "app/db/models/shared/x.sql", "app/Cargo.toml",
                     ".github/workflows/ci.yml", "site/static/site.js", "app/assets/launcher/chrome/a.svg"):
            self.assertIsNotNone(kind(path), path)
        for path in ("app/vendor/xattr/src/lib.rs", "app/vendor/gpui-component/Cargo.toml",
                     "LICENSE", "LICENSE-MIT", "app/Cargo.lock", "README.md", "app/x.json",
                     "app/target/debug/build/out.rs", "site/dist/page.html", "packaging/ascension.svg",
                     "packaging/microsoft-store-kit/documentation/privacy.html", "a.png", "a.ogg"):
            self.assertIsNone(kind(path), path)


class ScanTests(unittest.TestCase):
    def test_check_reports_and_fix_repairs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "src").mkdir()
            (root / "src/a.rs").write_text("//! A.\n")
            (root / "src/b.rs").write_text(f"// {NOTICE}\n//! B.\n")
            (root / "notes.md").write_text("# Notes\n")
            counts, missing = check_headers.scan(root)
            self.assertEqual(counts, {"Rust": 2})
            self.assertEqual(missing, ["src/a.rs"])
            check_headers.scan(root, fix=True)
            self.assertEqual(check_headers.scan(root)[1], [])
            self.assertEqual((root / "notes.md").read_text(), "# Notes\n")


if __name__ == "__main__":
    unittest.main()
