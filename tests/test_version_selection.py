"""Exercise GitHub Desktop version selection using only temporary installations."""
from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "gui"))
import cli
import zhcore

OPTIONAL = ("crash.js", "429.js")


class VersionSelectionTests(unittest.TestCase):
    def setUp(self):
        work = ROOT / ".work"
        work.mkdir(exist_ok=True)
        temp = tempfile.TemporaryDirectory(prefix="version-test-", dir=work)
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.installs = self.base / "Local [test]" / "GitHubDesktop"
        self.builtin = self.base / "dictionaries"
        self.external = self.base / "external"
        for patch in (
            mock.patch.dict(os.environ, {"LOCALAPPDATA": str(self.installs.parent)}),
            mock.patch.object(zhcore, "REPO_ROOT", str(self.base)),
            mock.patch.object(zhcore, "local_dict_dir", return_value=str(self.external)),
        ):
            patch.start()
            self.addCleanup(patch.stop)
        for version in ("3.6.10", "4.0.1"):
            self.scripts(self.builtin / version, version, optional=version == "4.0.1")
        self.write_manifest()

    def write_manifest(self):
        versions = {}
        for directory in self.builtin.iterdir():
            if directory.is_dir():
                files = {file.name: {"sha256": hashlib.sha256(file.read_bytes()).hexdigest(),
                                    "size": file.stat().st_size}
                         for file in directory.glob("*.js") if file.name in zhcore.TARGETS + OPTIONAL}
                versions[directory.name] = {"files": files}
        (self.builtin / "manifest.json").write_text(
            json.dumps({"schema": 1, "versions": versions}), encoding="utf-8")

    @staticmethod
    def scripts(folder, label, optional=False):
        folder.mkdir(parents=True, exist_ok=True)
        names = ["main.js", "renderer.js"]
        if optional:
            names.extend(OPTIONAL)
        for name in names:
            (folder / name).write_bytes(f"{label} {name}".encode("utf-8"))
        return folder

    def install(self, version, package=None, optional=False):
        folder = self.installs / ("app-" + version) / "resources" / "app"
        self.scripts(folder, "original", optional)
        if package is not None:
            (folder / "package.json").write_text(json.dumps({"version": package}), encoding="utf-8-sig")
        return folder

    @staticmethod
    def snapshot(folder):
        return {p.name: p.read_bytes() for p in folder.iterdir()}

    def run_cli(self, *args):
        output = StringIO()
        with redirect_stdout(output), redirect_stderr(output):
            try:
                result = cli.main(list(args))
            except SystemExit as exc:
                result = exc.code
        return result, output.getvalue()

    def test_locate_latest_complete_numeric_version_and_prefer_same_number_stable(self):
        self.install("3.6.9")
        stable = self.install("3.6.10", package="3.6.10")
        self.install("3.6.10-beta.11")
        self.install("3.6.11", package="3.6.10")
        (self.install("4.0.2") / "main.js").unlink()
        (self.install("4.0.3") / "renderer.js").write_bytes(b"")
        self.assertEqual(Path(zhcore.locate()), stable)
        latest = self.install("4.0.1", package="4.0.1")
        self.assertEqual(Path(zhcore.locate()), latest)

    def test_prerelease_does_not_receive_stable_scripts(self):
        beta = self.install("4.0.1-beta.2", package="4.0.1-beta.2")
        before = self.snapshot(beta)
        self.assertEqual(zhcore.detect_version(beta), "4.0.1-beta.2")
        self.assertFalse(zhcore.apply_version(beta, "4.0.1", log=lambda _: None))
        self.assertEqual(self.snapshot(beta), before)

    def test_cli_uses_detected_older_version_and_leaves_optional_scripts_untouched(self):
        app = self.install("3.6.10", optional=True)
        result, output = self.run_cli("apply", "--path", str(app))
        self.assertEqual(result, 0, output)
        self.assertEqual((app / "main.js").read_bytes(), b"3.6.10 main.js")
        for name in OPTIONAL:
            self.assertEqual((app / name).read_bytes(), f"original {name}".encode())
            self.assertFalse((app / (name + ".bak")).exists())

    def test_cli_refuses_missing_version_and_explicit_mismatch_before_backups(self):
        app = self.install("4.0.2")
        before = self.snapshot(app)
        for args in ((), ("--version", "4.0.1")):
            with self.subTest(args=args):
                result, output = self.run_cli("apply", "--path", str(app), *args)
                self.assertNotEqual(result, 0)
                self.assertIn("4.0.2", output)
                self.assertEqual(self.snapshot(app), before)

    def test_reject_directory_package_conflict_even_when_selected_version_matches_one(self):
        app = self.install("4.0.1", package="3.6.10", optional=True)
        before = self.snapshot(app)
        for version in ("3.6.10", "4.0.1"):
            with self.subTest(version=version):
                messages = []
                self.assertFalse(zhcore.apply_version(app, version, log=messages.append))
                self.assertIn("package.json", "\n".join(messages))
                self.assertEqual(self.snapshot(app), before)

    def test_portable_requires_package_version_or_explicit_confirmation(self):
        app = self.scripts(self.base / "app-1.0.0" / "copy" / "resources" / "app", "original")
        before = self.snapshot(app)
        for args in ((), ("--version", "4.0.1")):
            result, output = self.run_cli("apply", "--path", str(app), *args)
            self.assertNotEqual(result, 0, output)
            self.assertEqual(self.snapshot(app), before)
        result, output = self.run_cli("apply", "--path", str(app), "--version", "4.0.1", "--allow-mismatch")
        self.assertEqual(result, 0, output)
        self.assertEqual((app / "renderer.js").read_bytes(), b"4.0.1 renderer.js")
        for name in OPTIONAL:
            self.assertFalse((app / name).exists())
        self.assertTrue(zhcore.restore(app, log=lambda _: None))
        (app / "package.json").write_text(json.dumps({"version": "3.6.10"}), encoding="utf-8-sig")
        result, output = self.run_cli("apply", "--path", str(app))
        self.assertEqual(result, 0, output)
        self.assertEqual((app / "renderer.js").read_bytes(), b"3.6.10 renderer.js")

    def test_cannot_apply_partial_install_or_incomplete_dictionary(self):
        app = self.install("4.0.1", optional=True)
        missing = app / "renderer.js"
        missing.unlink()
        before = self.snapshot(app)
        self.assertFalse(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.assertEqual(self.snapshot(app), before)
        missing.write_bytes(b"original renderer.js")
        (self.builtin / "4.0.1" / "renderer.js").write_bytes(b"")
        before = self.snapshot(app)
        self.assertFalse(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.assertEqual(self.snapshot(app), before)

    def test_confirm_unknown_version_cannot_override_newly_detected_mismatch(self):
        app = self.scripts(self.base / "portable" / "resources" / "app", "original")
        self.assertIsNone(zhcore.detect_version(app))
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None, allow_unknown=True))
        self.assertTrue(zhcore.restore(app, log=lambda _: None))
        (app / "package.json").write_text(json.dumps({"version": "3.6.10"}), encoding="utf-8")
        before = self.snapshot(app)
        blocked = zhcore.apply_version(app, "4.0.1", log=lambda _: None, allow_unknown=True)
        self.assertFalse(blocked.ok)
        self.assertEqual(blocked.code, "version_mismatch")
        self.assertEqual(self.snapshot(app), before)
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None, allow_mismatch=True))

    def test_optional_and_primary_scripts_restore_originals(self):
        app = self.install("4.0.1", optional=True)
        original = self.snapshot(app)
        for _ in range(2):
            result, output = self.run_cli("apply", "--path", str(app))
            self.assertEqual(result, 0, output)
            for file, data in original.items():
                self.assertEqual((app / file).read_bytes(), (self.builtin / "4.0.1" / file).read_bytes())
                self.assertEqual((app / (file + ".bak")).read_bytes(), data)
        result, output = self.run_cli("restore", "--path", str(app))
        self.assertEqual(result, 0, output)
        self.assertEqual(self.snapshot(app), original)

    def test_restore_uses_backups_even_when_target_scripts_or_dictionary_are_missing(self):
        app = self.install("4.0.1", optional=True)
        original = self.snapshot(app)
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        for name in original:
            (app / name).unlink()
            (self.builtin / "4.0.1" / name).unlink()
        self.assertTrue(zhcore.restore(app, log=lambda _: None))
        self.assertEqual(self.snapshot(app), original)

    def test_only_matching_optional_scripts_are_applied(self):
        app = self.install("4.0.1", optional=True)
        (self.builtin / "4.0.1" / "429.js").unlink()
        (self.builtin / "4.0.1" / "430.js").write_bytes(b"unrelated chunk")
        self.write_manifest()
        (app / "430.js").write_bytes(b"original 430.js")
        original = self.snapshot(app)
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.assertEqual((app / "crash.js").read_bytes(), b"4.0.1 crash.js")
        self.assertEqual((app / "429.js").read_bytes(), original["429.js"])
        self.assertFalse((app / "429.js.bak").exists())
        self.assertEqual((app / "430.js").read_bytes(), original["430.js"])
        self.assertFalse((app / "430.js.bak").exists())
        self.assertTrue(zhcore.restore(app, log=lambda _: None))
        self.assertEqual(self.snapshot(app), original)

    def test_empty_optional_chunk_fails_before_writing_any_script(self):
        app = self.install("4.0.1", optional=True)
        (self.builtin / "4.0.1" / "429.js").write_bytes(b"")
        original = self.snapshot(app)
        self.assertFalse(zhcore.validate_builtin(log=lambda _: None))
        self.assertFalse(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.assertEqual(self.snapshot(app), original)

    def test_builtin_manifest_covers_optional_script_contents_and_presence(self):
        app = self.install("4.0.1", optional=True)
        original = self.snapshot(app)
        script = self.builtin / "4.0.1" / "429.js"
        self.assertTrue(zhcore.validate_dictionaries(log=lambda _: None).ok)
        for change in ("tampered", "missing", "extra"):
            with self.subTest(change=change):
                if change == "tampered":
                    script.write_bytes(b"0" * script.stat().st_size)
                elif change == "missing":
                    script.unlink()
                else:
                    self.write_manifest()
                    script.write_bytes(b"unregistered")
                checked = zhcore.validate_dictionaries(log=lambda _: None)
                self.assertFalse(checked.ok)
                self.assertEqual(checked.data["failures"], ["4.0.1"])
                applied = zhcore.apply_version(app, "4.0.1", log=lambda _: None)
                self.assertEqual(applied.code, "dictionary_mismatch")
                self.assertEqual(self.snapshot(app), original)

    def test_import_records_both_optional_files_and_excludes_unrelated_chunks(self):
        source = self.scripts(self.base / "download" / "4.0.1" / "Windows", "translated", optional=True)
        (source / "430.js").write_bytes(b"other module")
        imported = zhcore.import_local_dictionary(source.parent, log=lambda _: None)
        self.assertTrue(imported.ok, imported.details)
        self.assertEqual(imported.data["version"], "4.0.1")
        directory = self.external / "4.0.1"
        record = json.loads((directory / zhcore.LOCAL_IMPORT_RECORD).read_bytes())
        self.assertEqual(set(record["files"]), set(zhcore.TARGETS + OPTIONAL))
        self.assertEqual(record["files"], imported.data["hashes"])
        self.assertFalse((directory / "430.js").exists())
        info = zhcore.dictionary_snapshot("4.0.1")
        self.assertEqual(info["source"], "本地")
        self.assertEqual(set(info["files"]), set(record["files"]))
        for name, item in record["files"].items():
            self.assertEqual(item["sha256"], hashlib.sha256((source / name).read_bytes()).hexdigest())
            self.assertEqual(info["files"][name]["sha256"], item["sha256"])
        app = self.install("4.0.1", optional=True)
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None).ok)
        for name in OPTIONAL:
            self.assertEqual((app / name).read_bytes(), (source / name).read_bytes())

    def test_optional_import_failure_keeps_previous_local_dictionary(self):
        source = self.scripts(self.base / "download" / "4.0.1", "translated", optional=True)
        previous = self.scripts(self.external / "4.0.1", "previous", optional=True)
        before = self.snapshot(previous)
        copy = zhcore.shutil.copy2

        def fail_copy(src, dst):
            if Path(src).name == "429.js":
                raise OSError("could not copy hooks")
            return copy(src, dst)

        with mock.patch.object(zhcore.shutil, "copy2", side_effect=fail_copy):
            result = zhcore.import_local_dictionary(source, log=lambda _: None)
        self.assertFalse(result.ok)
        self.assertEqual(result.code, "dictionary_import_failed")
        self.assertEqual(self.snapshot(previous), before)
        self.assertEqual(list(self.external.iterdir()), [previous])

    def test_optional_backup_group_rejects_missing_or_tampered_members(self):
        app = self.install("4.0.1", optional=True)
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None).ok)
        backup = app / "429.js.bak"
        backup.unlink()
        for error in ("backup_incomplete", "restore_failed"):
            with self.subTest(error=error):
                if error == "restore_failed":
                    backup.write_bytes(b"corrupted")
                before = self.snapshot(app)
                reapplied = zhcore.apply_version(app, "4.0.1", log=lambda _: None)
                self.assertFalse(reapplied.ok)
                self.assertEqual(self.snapshot(app), before)
                restored = zhcore.restore(app, log=lambda _: None)
                self.assertFalse(restored.ok)
                self.assertEqual(restored.code, error)
                self.assertEqual(self.snapshot(app), before)

    def test_switching_to_two_script_dictionary_keeps_optional_backup_hashes(self):
        app = self.install("4.0.1", optional=True)
        original = self.snapshot(app)
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.scripts(self.external / "4.0.1", "custom")
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        records = json.loads((app / zhcore.BACKUP_MANIFEST_NAME).read_bytes())["files"]
        for name in OPTIONAL:
            self.assertEqual(records[name]["backup_sha256"], hashlib.sha256(original[name]).hexdigest())
            self.assertFalse(records[name]["backup_created"])
        self.assertTrue(zhcore.restore(app, log=lambda _: None))
        self.assertEqual(self.snapshot(app), original)

    def test_complete_external_dictionary_does_not_mix_in_builtin_optional_scripts(self):
        app = self.install("4.0.1", optional=True)
        self.scripts(self.external / "4.0.1", "custom")
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.assertEqual((app / "main.js").read_bytes(), b"custom main.js")
        for name in OPTIONAL:
            self.assertIsNone(zhcore.version_file("4.0.1", name))
            self.assertEqual((app / name).read_bytes(), f"original {name}".encode())
            self.assertFalse((app / (name + ".bak")).exists())

    def test_incomplete_external_dictionary_cannot_mix_with_builtin_scripts(self):
        app = self.install("4.0.1", optional=True)
        override = self.scripts(self.external / "4.0.1", "custom")
        (override / "main.js").unlink()
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        for name in ("main.js", "renderer.js", *OPTIONAL):
            self.assertEqual((app / name).read_bytes(), (self.builtin / "4.0.1" / name).read_bytes())

    def test_partial_staging_failure_leaves_all_targets_untouched(self):
        app = self.install("4.0.1", optional=True)
        original = self.snapshot(app)
        write = zhcore._write_temp

        def fail_last_copy(directory, prefix, data, mode=None):
            if prefix == ".429.js.zh-new-":
                self.assertEqual(Path(directory), app)
                raise OSError("disk full")
            return write(directory, prefix, data, mode)

        with mock.patch.object(zhcore, "_write_temp", side_effect=fail_last_copy):
            result, output = self.run_cli("apply", "--path", str(app))
        self.assertNotEqual(result, 0)
        self.assertIn("disk full", output)
        self.assertNotIn("应用完成", output)
        self.assertEqual(self.snapshot(app), original)

    def test_partial_first_backup_write_preserves_existing_backup_and_scripts(self):
        app = self.install("4.0.1", optional=True)
        (app / "main.js.bak").write_bytes(b"first backup")
        original = self.snapshot(app)
        replace = os.replace

        def fail_backup(source, destination):
            if Path(destination) == app / "429.js.bak":
                raise OSError("backup write failed")
            return replace(source, destination)

        with mock.patch.object(zhcore.os, "replace", side_effect=fail_backup):
            result, output = self.run_cli("apply", "--path", str(app))
        self.assertNotEqual(result, 0)
        self.assertIn("backup write failed", output)
        self.assertEqual(self.snapshot(app), original)

    def test_incomplete_or_empty_backup_cannot_be_used_for_recovery(self):
        app = self.install("4.0.1", optional=True)
        original = self.snapshot(app)
        write = zhcore._atomic_write

        def truncate_backup(dst, data, mode=None):
            return write(dst, data[:1] if str(dst).endswith(".bak") else data, mode)

        with mock.patch.object(zhcore, "_atomic_write", side_effect=truncate_backup):
            self.assertFalse(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.assertEqual(self.snapshot(app), original)
        (app / "429.js.bak").write_bytes(b"")
        before = self.snapshot(app)
        self.assertFalse(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.assertFalse(zhcore.restore(app, log=lambda _: None))
        self.assertEqual(self.snapshot(app), before)

    def test_late_replace_failure_rolls_back_first_apply_reapply_and_restore(self):
        app = self.install("4.0.1", optional=True)
        replace = os.replace

        def fail_last_file(source, destination):
            if Path(destination) == app / "429.js":
                raise PermissionError("file locked")
            return replace(source, destination)

        for mode in ("first", "reapply", "restore"):
            with self.subTest(mode=mode):
                if mode == "reapply":
                    self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
                    self.scripts(self.builtin / "4.0.1", "new translation", optional=True)
                    self.write_manifest()
                if mode == "restore":
                    (app / "crash.js").unlink()
                before = self.snapshot(app)
                command = "restore" if mode == "restore" else "apply"
                with mock.patch.object(zhcore.os, "replace", side_effect=fail_last_file):
                    result, output = self.run_cli(command, "--path", str(app))
                self.assertNotEqual(result, 0)
                self.assertIn("file locked", output)
                self.assertNotIn("应用完成", output)
                self.assertNotIn("还原完成", output)
                self.assertEqual(self.snapshot(app), before)

    def test_rollback_failure_retains_recovery_copy_and_keeps_other_backups(self):
        app = self.install("4.0.1", optional=True)
        self.assertTrue(zhcore.apply_version(app, "4.0.1", log=lambda _: None))
        self.scripts(self.builtin / "4.0.1", "new translation", optional=True)
        self.write_manifest()
        before = self.snapshot(app)
        replace = os.replace
        failed = False

        def fail_apply_and_one_rollback(source, destination):
            nonlocal failed
            if Path(destination) == app / "429.js":
                failed = True
                raise PermissionError("file locked")
            if failed and Path(destination) == app / "renderer.js":
                raise PermissionError("rollback blocked")
            return replace(source, destination)

        with mock.patch.object(zhcore.os, "replace", side_effect=fail_apply_and_one_rollback):
            result, output = self.run_cli("apply", "--path", str(app))
        self.assertNotEqual(result, 0)
        self.assertIn("rollback blocked", output)
        self.assertNotIn("应用完成", output)
        after = self.snapshot(app)
        copies = set(after) - set(before)
        self.assertEqual(len(copies), 1)
        recovery = copies.pop()
        self.assertIn(recovery, output)
        self.assertEqual(after[recovery], before["renderer.js"])
        for name in before:
            if name != "renderer.js":
                self.assertEqual(after[name], before[name])
