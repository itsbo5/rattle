# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

"""Tests for `cargo rattle remove`.

All tests run cross-platform without needing Bazel or the compiled `rattle` binary.

Run: python3 -m unittest discover -s tests -p "test_remove.py" -v
"""

import json
import tempfile
import unittest
from pathlib import Path

from test_cargo_rattle import _cwd, run_cargo_rattle


class RemoveTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.base = Path(self._tmp.name).resolve()
        self.pkg = self.base / "app"
        self.pkg.mkdir()
        (self.pkg / "Rattle.json").write_text(json.dumps({
            "name": "app",
            "version": "0.1.0",
            "crates": {"app": {"path": ".", "deps": ["std", "http", "json"]}},
            "requires": {"http": "0.1.0", "json": "0.2.0"},
            "packages": {
                "http": {"version": "0.1.0", "url": "https://example.org/http.zip", "sha256": "a" * 64},
                "json": {"version": "0.2.0", "url": "https://example.org/json.zip", "sha256": "b" * 64},
            },
        }, indent=2) + "\n", encoding="utf-8")

    def test_remove_drops_package_requires_and_crate_deps(self):
        with _cwd(self.pkg):
            code, out, err = run_cargo_rattle("remove", "http")
        self.assertEqual(code, 0, out + err)
        self.assertIn("removed http", out)
        data = json.loads((self.pkg / "Rattle.json").read_text(encoding="utf-8"))
        self.assertNotIn("http", data["packages"])
        self.assertNotIn("http", data["requires"])
        self.assertEqual(data["crates"]["app"]["deps"], ["std", "json"])
        self.assertIn("json", data["packages"])

        with _cwd(self.base):
            code, out, err = run_cargo_rattle(
                "remove", "json", "--manifest-path", str(self.pkg / "Rattle.json"))
        self.assertEqual(code, 0, out + err)
        data = json.loads((self.pkg / "Rattle.json").read_text(encoding="utf-8"))
        self.assertNotIn("json", data["packages"])
        self.assertNotIn("json", data["requires"])
        self.assertEqual(data["crates"]["app"]["deps"], ["std"])

    def test_remove_dry_run_writes_nothing_and_missing_refuses(self):
        before = (self.pkg / "Rattle.json").read_text(encoding="utf-8")
        with _cwd(self.pkg):
            code, out, err = run_cargo_rattle("remove", "json", "--dry-run")
        self.assertEqual(code, 0, out + err)
        self.assertIn("would remove json", out)
        self.assertEqual((self.pkg / "Rattle.json").read_text(encoding="utf-8"), before)

        with _cwd(self.pkg):
            code, _, err = run_cargo_rattle("remove", "missing")
        self.assertEqual(code, 1)
        self.assertIn("could not be found", err)
        self.assertEqual((self.pkg / "Rattle.json").read_text(encoding="utf-8"), before)


if __name__ == "__main__":
    unittest.main()
