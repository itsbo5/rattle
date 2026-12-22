# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

"""Tests for `cargo rattle new`.

All tests run cross-platform without needing Bazel or the compiled `rattle` binary.

Run: python3 -m unittest discover -s tests -p "test_new.py" -v
"""

import json
import tempfile
import unittest
from pathlib import Path

from test_cargo_rattle import _cwd, run_cargo_rattle


class NewTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.dir = Path(self._tmp.name).resolve()

    def test_new_creates_library_package_that_packs(self):
        with _cwd(self.dir):
            code, out, err = run_cargo_rattle("new", "tiny")
        self.assertEqual(code, 0, out + err)
        self.assertIn("created library `tiny` package", out)
        pkg = self.dir / "tiny"
        manifest = json.loads((pkg / "Rattle.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest, {
            "name": "tiny",
            "version": "0.1.0",
            "crates": {"tiny": {"path": ".", "deps": ["std"]}},
        })
        self.assertTrue((pkg / "rattle.toml").is_file())
        self.assertTrue((pkg / "src" / "lib.rt").is_file())
        self.assertFalse((pkg / "src" / "main.rt").exists())
        with _cwd(pkg):
            pcode, pout, perr = run_cargo_rattle("pack")
        self.assertEqual(pcode, 0, pout + perr)
        self.assertTrue((pkg / "tiny-0.1.0.zip").is_file())

    def test_new_bin_creates_main_rt_and_supports_name_override(self):
        with _cwd(self.dir):
            code, out, err = run_cargo_rattle("new", "my-tool", "--bin", "--name", "mytool")
        self.assertEqual(code, 0, out + err)
        self.assertIn("binary (application) `mytool`", out)
        pkg = self.dir / "my-tool"
        manifest = json.loads((pkg / "Rattle.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["name"], "mytool")
        self.assertTrue((pkg / "src" / "main.rt").is_file())
        self.assertFalse((pkg / "src" / "lib.rt").exists())

    def test_new_refuses_existing_destination_invalid_name_and_stdlib_collision(self):
        (self.dir / "taken").mkdir()
        with _cwd(self.dir):
            code, _, err = run_cargo_rattle("new", "taken")
        self.assertEqual(code, 1)
        self.assertIn("already exists", err)

        for bad in ("bad-name", "Upper", "std", "core"):
            with _cwd(self.dir):
                code, _, err = run_cargo_rattle("new", "okfolder", "--name", bad)
            self.assertEqual(code, 1, bad)
            self.assertFalse((self.dir / "okfolder").exists())


if __name__ == "__main__":
    unittest.main()
