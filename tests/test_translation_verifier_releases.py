"""Exercise the pinned AST verifier offline using tracked dictionaries and rules."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from zhtool import apply_entries, load_zh

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "verify_translation.mjs"
ACORN = ROOT / ".work/js-parser/node_modules/acorn/dist/acorn.mjs"
NODE = shutil.which("node")


def fixture(version, name):
    """Recover a small official input and check its digest without requiring a NuGet download."""
    folder = ROOT / "dictionaries" / version
    record = json.loads((folder / "provenance.json").read_bytes())["files"][name]
    translated = (folder / name).read_bytes().decode("utf-8")
    rules = load_zh(ROOT / "translations" / (version + ".zh"))
    reverse = [(zh, en, cat, script) for en, zh, cat, script in rules if script == name]
    original = apply_entries(translated, reverse)[0]
    if version == "3.6.10" and name == "main.js":
        # Three pairs of menu labels share a Chinese translation in the archived rules.
        original = original.replace('"&Delete…"', '"&Remove…"', 1)
        original = original.replace('"&Stash all changes"', '"&Stash all changes…"', 1)
        original = original.replace('"&View on GitHub",id:"branch-on-github"',
                                    '"View branch on GitHub",id:"branch-on-github"')
    if hashlib.sha256(original.encode()).hexdigest() != record["original_sha256"]:
        raise AssertionError(f"Fixture does not match the official {version}/{name}")
    return original, translated, record["validation"]


class ReleaseVerifierTests(unittest.TestCase):
    def setUp(self):
        if NODE is None or not ACORN.is_file():
            message = "需要 Node.js 与 .work 中的 Acorn 8.15.0（见 docs/3.6.10.md）"
            if os.environ.get("GDF_REQUIRE_NODE") == "1":
                self.fail(message + "；GDF_REQUIRE_NODE=1 不允许跳过")
            self.skipTest(message)
        temp = tempfile.TemporaryDirectory(prefix="verify-release-")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def verify(self, original, translated, name="429.js", release="4.0.1", error=None):
        source = self.root / "original.js"
        target = self.root / name
        source.write_bytes(original.encode())
        target.write_bytes(translated.encode())
        command = [NODE, str(SCRIPT), str(source), str(target), str(ACORN)]
        if release is not None:
            command.append(release)
        result = subprocess.run(command, capture_output=True, encoding="utf-8")
        if error is not None:
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn(error, result.stderr)
            return
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_archived_output_requires_both_exact_hashes(self):
        original, translated, expected = fixture("3.6.10", "main.js")
        self.assertEqual(self.verify(original, translated, "main.js", None), expected)
        # Keep the sites and AST shape identical while changing one side at a time.
        error = "outside reviewed display context"
        self.verify(original.replace("&Remove…", "&Delete…", 1), translated, "main.js", None, error)
        self.verify(original, translated.replace("删除", "移除", 1), "main.js", None, error)

    def test_known_sites_permit_rewording_without_changing_the_report(self):
        original, translated, expected = fixture("4.0.1", "429.js")
        self.assertEqual(self.verify(original, translated), expected)
        self.assertEqual(self.verify(original, translated.replace('"已完成"', '"完成"')), expected)

    def test_release_and_script_must_match_the_official_source(self):
        original, translated, _ = fixture("4.0.1", "429.js")
        self.verify(original, translated, release="unknown", error="Unknown version or script")
        self.verify(original, translated, name="430.js", error="Unknown version or script")
        self.verify(original + " ", translated + " ", error="Unexpected original script")

    def test_missing_and_extra_text_sites_fail(self):
        original, translated, _ = fixture("4.0.1", "429.js")
        error = "Changed an unreviewed site or missed a translation"
        self.verify(original, translated.replace('"已完成"', '"done"'), error=error)
        self.verify(original, translated.replace("正在运行 ${$}", "Running ${$}"), error=error)
        self.verify(original, translated.replace('"pre-commit"', '"提交前"'), error=error)

    def test_critical_marker_cannot_be_added_at_a_reviewed_site(self):
        original, translated, _ = fixture("4.0.1", "429.js")
        self.verify(original, translated.replace('"已完成"', '"已完成 4.0.1"'),
                    error="Critical marker changed: 4.0.1")

    def test_interpolations_and_bytes_between_sites_are_protected(self):
        original, translated, _ = fixture("4.0.1", "429.js")
        self.verify(original, translated.replace("${e}", "${n}", 1), error="Non-text value changed")
        self.verify(original, "/*extra*/" + translated, error="Non-text bytes changed before")
        self.verify(original, translated + "\n/*extra*/", error="Non-text bytes changed after")


if __name__ == "__main__":
    unittest.main()
