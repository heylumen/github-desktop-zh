"""Verify tracked artifacts and round-trip available Windows release packages offline."""

from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest import mock
import zipfile

from gui import zhcore
from zhtool import load_zh


ROOT = Path(__file__).resolve().parent.parent
WORK = ROOT / ".work"
RELEASES = json.loads((ROOT / "scripts/windows-releases.json").read_bytes())


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(folder):
    return {p.name: sha256(p) for p in folder.iterdir() if p.is_file()}


class ReleaseDictionaryTests(unittest.TestCase):
    def test_tracked_outputs_and_rules_match_pinned_release_manifests(self):
        self.assertEqual(set(RELEASES), {"3.6.11", "3.7.0", "3.7.1", "3.7.2", "4.0.0", "4.0.1"})
        catalog = json.loads((ROOT / "dictionaries" / "manifest.json").read_bytes())
        for version, lock in RELEASES.items():
            with self.subTest(version=version):
                dictionary = ROOT / "dictionaries" / version
                manifest = json.loads((dictionary / "provenance.json").read_bytes())
                rules = ROOT / "translations" / (version + ".zh")
                self.assertEqual(manifest["version"], version)
                self.assertEqual(manifest["package_sha256"], lock["package_sha256"])
                self.assertEqual(manifest["translation_rules_sha256"], sha256(rules))
                entries = load_zh(rules)
                self.assertEqual(len(entries), len(rules.read_bytes().splitlines()))
                self.assertEqual(len(entries), len({(e[3], e[0]) for e in entries}))
                targets = Counter(e[3] for e in entries)
                self.assertEqual(set(targets), set(lock["files"]))
                self.assertEqual(set(manifest["files"]), set(targets))
                self.assertEqual({p.name for p in dictionary.glob("*.js")}, set(targets))
                catalog_files = catalog["versions"][version]["files"]
                self.assertEqual(set(catalog_files), set(targets))
                for name, record in manifest["files"].items():
                    self.assertEqual(record["original_sha256"], lock["files"][name]["original_sha256"])
                    self.assertEqual(record["translated_sha256"], sha256(dictionary / name))
                    self.assertEqual(catalog_files[name]["sha256"], record["translated_sha256"])
                    self.assertEqual(catalog_files[name]["size"], (dictionary / name).stat().st_size)
                    self.assertEqual(record["matched_rules"], targets[name])
                    self.assertEqual(record["unmatched_rules"], 0)
                    validation = record["validation"]
                    self.assertEqual(validation["reviewedSitesSha256"], lock["files"][name]["sites_sha256"])
                    self.assertTrue(validation["structureUnchanged"])
                    self.assertTrue(validation["protectedConstantsUnchanged"])
                for license_file in ("LICENSE.github-desktop", "LICENSE.translations",
                                     "main.js.LICENSE.txt", "renderer.js.LICENSE.txt", "crash.js.LICENSE.txt"):
                    self.assertGreater((dictionary / license_file).stat().st_size, 0)

    def check_release(self, version):
        scripts = ["main.js", "renderer.js", "crash.js"]
        if version not in ("3.6.11", "3.7.0"):
            scripts.append("429.js")

        source = WORK / version / "original"
        dictionary = ROOT / "dictionaries" / version
        names = scripts + ["package.json"]
        if not all((source / name).is_file() for name in names):
            package = WORK / "packages" / f"GitHubDesktop-{version}-x64-full.nupkg"
            if not package.is_file():
                message = f"Official {version} inputs not available under .work/"
                if os.environ.get("GDF_REQUIRE_PACKAGES") == "1":
                    self.fail(message)
                self.skipTest(message)
            temp = tempfile.TemporaryDirectory(prefix="release-input-", dir=WORK)
            self.addCleanup(temp.cleanup)
            source = Path(temp.name)
            with zipfile.ZipFile(package) as archive:
                for name in names:
                    (source / name).write_bytes(archive.read("lib/net45/resources/app/" + name))

        metadata = json.loads((source / "package.json").read_bytes())
        manifest = json.loads((dictionary / "provenance.json").read_bytes())
        self.assertEqual(metadata["version"], version)
        self.assertEqual(manifest["version"], version)
        originals = {"package.json": sha256(source / "package.json")}
        applied = originals.copy()
        for name in scripts:
            record = manifest["files"][name]
            originals[name] = record["original_sha256"]
            applied[name] = record["translated_sha256"]
            applied[name + ".bak"] = originals[name]
            self.assertEqual(sha256(source / name), originals[name], name)
            self.assertEqual(sha256(dictionary / name), applied[name], name)
            self.assertNotEqual(originals[name], applied[name], name)

        with tempfile.TemporaryDirectory(prefix="release-test-", dir=WORK) as temp:
            app = Path(temp) / "GitHubDesktop" / ("app-" + version) / "resources" / "app"
            app.mkdir(parents=True)
            for name in originals:
                shutil.copyfile(source / name, app / name)

            # Never pick up dictionaries next to the user's Python executable.
            with mock.patch.object(zhcore, "local_dict_dir", return_value=str(Path(temp) / "external")):
                self.assertEqual(zhcore.detect_version(app), version)
                self.assertEqual(set(zhcore.dictionary_snapshot(version)["files"]), set(scripts))
                messages = []
                # A real older dictionary is available, but must be rejected before backup.
                rejected = zhcore.apply_version(app, "3.6.10", log=messages.append)
                self.assertFalse(rejected.ok, messages)
                self.assertEqual(rejected.code, "version_mismatch")
                self.assertIn(version, "\n".join(messages))
                self.assertEqual(snapshot(app), originals)

                for attempt in (1, 2):
                    result = zhcore.apply_version(app, version, log=messages.append)
                    self.assertTrue(result.ok, messages)
                    self.assertEqual(result.code, "applied")
                    self.assertEqual(set(result.data["backup_paths"]), set(scripts))
                    installed = snapshot(app)
                    installed.pop(zhcore.BACKUP_MANIFEST_NAME)
                    self.assertEqual(installed, applied, f"Application {attempt}")
                    backup = json.loads((app / zhcore.BACKUP_MANIFEST_NAME).read_bytes())
                    self.assertEqual(backup["client_version"], version)
                    self.assertEqual(backup["dictionary_version"], version)
                    self.assertEqual(set(backup["files"]), set(scripts))
                    for name, entry in backup["files"].items():
                        self.assertEqual(entry["patched_sha256"], applied[name])
                        self.assertEqual(entry["backup_sha256"], originals[name])
                        self.assertEqual(entry["backup_created"], attempt == 1)
                        self.assertEqual(entry["current_before_sha256"],
                                         originals[name] if attempt == 1 else applied[name])

                restored = zhcore.restore(app, log=messages.append)
                self.assertTrue(restored.ok, messages)
                self.assertEqual(restored.code, "restored")
                self.assertEqual(snapshot(app), originals)

    def test_3_6_11(self):
        self.check_release("3.6.11")

    def test_3_7_0(self):
        self.check_release("3.7.0")

    def test_3_7_1(self):
        self.check_release("3.7.1")

    def test_3_7_2(self):
        self.check_release("3.7.2")

    def test_4_0_0(self):
        self.check_release("4.0.0")

    def test_4_0_1(self):
        self.check_release("4.0.1")
