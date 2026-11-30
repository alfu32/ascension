# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Snap Store kit checks: python3 -m unittest discover -s packaging/snapstore/source -p 'test_*.py'

Standard library only; rebuilding the kit needs Pillow and cairosvg."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

import build_listing as kit

sys.path.insert(0, str(kit.REPO / 'scripts/release'))
import snap  # noqa: E402


class ListingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = kit.listing()

    def test_text_within_the_store_limits(self):
        kit.check_text(self.data)
        self.assertLessEqual(len(self.data['summary']), 78)

    def test_upload_folder_within_the_store_limits(self):
        sizes = kit.check_upload(kit.UPLOAD, self.data)
        self.assertEqual(len(sizes), len(self.data['screenshots']))
        self.assertEqual(kit.png_size(kit.UPLOAD / kit.BANNER), kit.BANNER_SIZE)

    def test_listing_md_is_current(self):
        sizes = kit.check_upload(kit.UPLOAD, self.data)
        self.assertEqual((kit.BASE / 'listing.md').read_text(encoding='utf-8'), kit.markdown(self.data, sizes))

    def test_the_snap_carries_the_listing_text(self):
        self.assertEqual(snap.LISTING, self.data)
        self.assertEqual(snap.NAME, self.data['name'])

    def test_rejects_extra_files_and_a_sixth_image(self):
        with tempfile.TemporaryDirectory() as t:
            folder = Path(t)
            for path in kit.UPLOAD.iterdir():
                (folder / path.name).write_bytes(path.read_bytes())
            (folder / 'extra.png').write_bytes((kit.UPLOAD / kit.ICON).read_bytes())
            with self.assertRaises(AssertionError):
                kit.check_upload(folder, self.data)
            data = json.loads(json.dumps(self.data))
            data['screenshots'].append({'file': 'extra.png', 'source': '', 'caption': ''})
            with self.assertRaisesRegex(AssertionError, 'five slots'):
                kit.check_upload(folder, data)


if __name__ == '__main__':
    unittest.main()
