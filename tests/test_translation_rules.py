"""Run the four-column .zh entry points against a disposable app directory."""

from contextlib import redirect_stderr, redirect_stdout
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

import zhtool
import zhpaths
from gui import zhcore


class RuleApplicationTests(unittest.TestCase):
    def setUp(self):
        work = Path(__file__).resolve().parent.parent / ".work"
        work.mkdir(exist_ok=True)
        temp = tempfile.TemporaryDirectory(dir=work, prefix="rules-test-")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.app = self.root / "app-4.0.1" / "resources" / "app"
        self.app.mkdir(parents=True)
        self.rules = self.root / "4.0.1.zh"
        self.names = ("main.js", "renderer.js", "crash.js", "429.js")
        for name in self.names:
            (self.app / name).write_bytes(b'const label = "Open";\n')
        self.original = self.snapshot()
        zhtool.dump_zh([('"Open"', '"打开"', "display", t) for t in self.names], self.rules)

    def snapshot(self):
        return {p.name: p.read_bytes() for p in self.app.iterdir()}

    def cli(self, *args, expected=0):
        output = io.StringIO()
        argv = ["zhtool.py", *map(str, args)]
        with mock.patch.object(sys, "argv", argv), redirect_stdout(output), redirect_stderr(output):
            result = zhtool.main()
        self.assertEqual(result, expected, output.getvalue())
        return output.getvalue()

    def test_all_targets_round_trip_without_newline_conversion(self):
        args = ("apply", "--appdir", self.app, "--zh", self.rules)
        self.cli(*args, "--dry-run")
        self.assertEqual(self.snapshot(), self.original)
        self.cli(*args)
        manifest = json.loads((self.app / zhtool.MANIFEST_NAME).read_bytes())
        self.assertEqual(set(manifest["files"]), set(self.names))
        for name in self.names:
            self.assertEqual((self.app / name).read_bytes(), 'const label = "打开";\n'.encode())
            self.assertEqual((self.app / (name + ".bak")).read_bytes(), self.original[name])
        self.cli("verify", "--appdir", self.app)
        (self.app / "429.js").unlink()
        self.assertIn("429.js", self.cli("verify", "--appdir", self.app, expected=1))
        self.assertTrue(zhcore.restore(str(self.app), log=lambda _: None))
        self.assertEqual(self.snapshot(), self.original)

    def test_explicit_script_does_not_select_unrelated_installation(self):
        with mock.patch.object(zhtool, "autodetect_appdir", return_value=str(self.app)) as detect:
            self.cli("apply", "--main", self.app / "main.js", "--zh", self.rules, expected=1)
            detect.assert_not_called()
        self.assertEqual(self.snapshot(), self.original)

    def test_version_mismatch_permits_only_dry_run(self):
        wrong = self.rules.rename(self.root / "4.0.0.zh")
        args = ("apply", "--appdir", self.app, "--zh", wrong)
        self.cli(*args, "--dry-run")
        self.assertIn("4.0.0", self.cli(*args, expected=1))
        self.assertEqual(self.snapshot(), self.original)

    def test_unknown_script_does_not_fall_back_to_renderer(self):
        zhtool.dump_zh([('"Open"', '"打开"', "display", "430.js")], self.rules)
        self.assertIn("430.js", self.cli("apply", "--appdir", self.app, "--zh", self.rules, expected=1))
        self.assertEqual(self.snapshot(), self.original)

    def test_two_script_rules_ignore_unrelated_installed_chunks(self):
        zhtool.dump_zh([('"Open"', '"打开"', "display", t) for t in self.names[:2]], self.rules)
        self.cli("apply", "--appdir", self.app, "--zh", self.rules)
        manifest = json.loads((self.app / zhtool.MANIFEST_NAME).read_bytes())
        self.assertEqual(set(manifest["files"]), set(self.names[:2]))
        for name in self.names[2:]:
            self.assertEqual((self.app / name).read_bytes(), self.original[name])
            self.assertFalse((self.app / (name + ".bak")).exists())
        (self.app / "429.js").unlink()
        self.cli("verify", "--appdir", self.app)

    def test_rollback_after_last_optional_script_fails_preserves_mixed_line_endings(self):
        main = self.app / "main.js"
        main.write_bytes(b'const label = "Open";\r\n// comment\n')
        (self.app / "renderer.js.bak").write_bytes(b"older backup")
        before = self.snapshot()
        replace = os.replace

        def fail_last(src, dst):
            if Path(dst) == self.app / "429.js":
                raise OSError("injected last script failure")
            return replace(src, dst)

        with mock.patch.object(zhtool.os, "replace", side_effect=fail_last):
            self.cli("apply", "--appdir", self.app, "--zh", self.rules, expected=1)
        self.assertEqual(self.snapshot(), before)

    def test_watch_reapplies_only_when_recorded_optional_script_changes(self):
        self.cli("apply", "--appdir", self.app, "--zh", self.rules)
        (self.app / "429.js").write_bytes(self.original["429.js"])
        with mock.patch.object(zhtool, "_wait_for_stable", return_value=True) as stable, \
                mock.patch.object(zhtool.time, "sleep", side_effect=KeyboardInterrupt):
            self.cli("watch", "--appdir", self.app, "--zh", self.rules)
        stable.assert_called_once()
        self.assertIn("打开", (self.app / "429.js").read_text(encoding="utf-8"))
        self.cli("verify", "--appdir", self.app)

    def test_watch_waits_for_missing_recorded_script_without_overwriting_manifest(self):
        self.cli("apply", "--appdir", self.app, "--zh", self.rules)
        (self.app / "429.js").unlink()
        (self.app / "renderer.js").write_bytes(self.original["renderer.js"])
        before = self.snapshot()
        with mock.patch.object(zhtool.time, "sleep", side_effect=KeyboardInterrupt):
            output = self.cli("watch", "--appdir", self.app, "--zh", self.rules)
        self.assertIn("429.js", output)
        self.assertEqual(self.snapshot(), before)

    def test_watch_finds_new_sibling_even_if_old_directory_was_removed(self):
        old = self.root / "app-4.0.0" / "resources" / "app"
        with mock.patch.object(zhtool, "autodetect_appdir") as detect, \
                mock.patch.object(zhtool, "_wait_for_stable", return_value=True), \
                mock.patch.object(zhtool.time, "sleep", side_effect=KeyboardInterrupt):
            self.cli("watch", "--appdir", old, "--zh", self.rules)
            detect.assert_not_called()
        self.cli("verify", "--appdir", self.app)

    def test_unknown_portable_version_requires_explicit_confirmation(self):
        self.app.parent.parent.rename(self.root / "portable")
        self.app = self.root / "portable" / "resources" / "app"
        args = ("apply", "--appdir", self.app, "--zh", self.rules)
        self.assertIn("--allow-unknown-version", self.cli(*args, expected=1))
        self.assertEqual(self.snapshot(), self.original)
        self.cli(*args, "--allow-unknown-version")
        self.cli("verify", "--appdir", self.app)

    def test_one_script_rules_still_allow_a_complete_restore(self):
        zhtool.dump_zh([('"Open"', '"打开"', "display", "renderer.js")], self.rules)
        self.cli("apply", "--appdir", self.app, "--zh", self.rules)
        self.assertEqual((self.app / "main.js").read_bytes(), self.original["main.js"])
        self.assertIn("打开", (self.app / "renderer.js").read_text(encoding="utf-8"))
        self.assertTrue(zhcore.restore(str(self.app), log=lambda _: None))
        self.assertEqual(self.snapshot(), self.original)

    def test_prerelease_and_conflicting_package_do_not_receive_stable_rules(self):
        pkg = self.app / "package.json"
        pkg.write_text('{"version":"4.0.1-beta.1"}', encoding="utf-8-sig")
        before = self.snapshot()
        info = zhpaths.inspect_install(self.app)
        self.assertTrue(info.version_conflict)
        self.assertFalse(info.available)
        self.assertIn("package.json", self.cli("apply", "--appdir", self.app, "--zh", self.rules, expected=1))
        self.assertEqual(self.snapshot(), before)
        self.app.parent.parent.rename(self.root / "app-4.0.1-beta.1")
        self.app = self.root / "app-4.0.1-beta.1" / "resources" / "app"
        self.assertEqual(zhpaths.detect_version(self.app), "4.0.1-beta.1")
        self.cli("apply", "--appdir", self.app, "--zh", self.rules, expected=1)
        self.assertEqual(self.snapshot(), before)

    def test_deployment_root_uses_latest_complete_version(self):
        for version in ("3.7.9", "3.7.10", "4.0.1-beta.12", "4.0.2"):
            other = self.root / ("app-" + version) / "resources" / "app"
            other.mkdir(parents=True)
            (other / "main.js").write_bytes(b"main")
            (other / "renderer.js").write_bytes(b"" if version == "4.0.2" else b"renderer")
        self.cli("apply", "--appdir", self.root, "--zh", self.rules)
        self.assertEqual((self.app / "main.js.bak").read_bytes(), self.original["main.js"])
        self.assertFalse(any(p.parent != self.app for p in self.root.rglob("*.bak")))
