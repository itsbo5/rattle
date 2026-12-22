# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

"""Tests for `cargo rattle init`.

All tests run cross-platform without needing Bazel or the compiled `rattle` binary.

Run: python3 -m unittest discover -s tests -p "test_init.py" -v
"""

import json
import tempfile
import unittest
from pathlib import Path

from test_cargo_rattle import _cwd, run_cargo_rattle


class InitTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.dir = Path(self._tmp.name).resolve()

    def test_init_initializes_existing_folder_without_overwriting_existing_files(self):
        pkg = self.dir / "demo"
        (pkg / "src").mkdir(parents=True)
        (pkg / "src" / "main.rt").write_text("#![dialect(Rust)]\nfn main() { /* keep */ }\n",
                                             encoding="utf-8")
        (pkg / "rattle.toml").write_text('[package]\nlicense = "MIT"\n', encoding="utf-8")
        with _cwd(pkg):
            code, out, err = run_cargo_rattle("init")
        self.assertEqual(code, 0, out + err)
        self.assertIn("binary (application) `demo`", out)
        self.assertIn("/* keep */", (pkg / "src" / "main.rt").read_text(encoding="utf-8"))
        self.assertIn('license = "MIT"', (pkg / "rattle.toml").read_text(encoding="utf-8"))
        manifest = json.loads((pkg / "Rattle.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["name"], "demo")

        with _cwd(pkg):
            code, _, err = run_cargo_rattle("init")
        self.assertEqual(code, 1)
        self.assertIn("already exists", err)

    def test_init_defaults_to_library_and_refuses_non_directory_path(self):
        pkg = self.dir / "mylib"
        pkg.mkdir()
        with _cwd(self.dir):
            code, out, err = run_cargo_rattle("init", "mylib", "--name", "customlib")
        self.assertEqual(code, 0, out + err)
        self.assertIn("initialized library `customlib` package", out)
        self.assertTrue((pkg / "src" / "lib.rt").is_file())
        self.assertFalse((pkg / "src" / "main.rt").exists())

        plain_file = self.dir / "notadir"
        plain_file.write_text("hi", encoding="utf-8")
        with _cwd(self.dir):
            code, _, err = run_cargo_rattle("init", "notadir")
        self.assertEqual(code, 1)
        self.assertIn("not a folder", err)


if __name__ == "__main__":
    unittest.main()
