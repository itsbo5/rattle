# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

"""Tests for `cargo rattle clean`.

All tests run cross-platform without needing Bazel or the compiled `rattle` binary.

Run: python3 -m unittest discover -s tests -p "test_clean.py" -v
"""

import os
import stat
import tempfile
import unittest
from pathlib import Path

from test_cargo_rattle import _cwd, run_cargo_rattle


class CleanTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.base = Path(self._tmp.name).resolve()
        self.pkg = self.base / "demo"
        self.pkg.mkdir()
        (self.pkg / "Rattle.json").write_text('{"name":"demo","version":"0.1.0","crates":{}}\n',
                                             encoding="utf-8")
        for sub, content in (("rattle-bench/a.bin", b"12345"), ("rattle-fuzz/b.bin", b"123456"),
                             ("rattle-run/demo.bin", b"1234")):
            f = self.pkg / "target" / sub
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(content)

    def test_clean_dry_run_and_targeted_clean_and_full_clean(self):
        with _cwd(self.pkg):
            code, out, err = run_cargo_rattle("clean", "--dry-run")
        self.assertEqual(code, 0, out + err)
        self.assertIn("3 files, 15 B total (dry run)", out)
        self.assertTrue((self.pkg / "target").exists())

        with _cwd(self.pkg):
            code, out, err = run_cargo_rattle("clean", "--bench")
        self.assertEqual(code, 0, out + err)
        self.assertIn("1 file, 5 B total", out)
        self.assertFalse((self.pkg / "target" / "rattle-bench").exists())
        self.assertTrue((self.pkg / "target" / "rattle-fuzz").exists())

        ro = self.pkg / "target" / "rattle-run" / "demo.bin"
        os.chmod(ro, stat.S_IREAD)
        with _cwd(self.base):
            code, out, err = run_cargo_rattle(
                "clean", "--manifest-path", str(self.pkg / "Rattle.json"))
        self.assertEqual(code, 0, out + err)
        self.assertIn("2 files, 10 B total", out)
        self.assertFalse((self.pkg / "target").exists())


if __name__ == "__main__":
    unittest.main()
