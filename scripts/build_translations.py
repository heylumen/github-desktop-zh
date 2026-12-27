"""Rebuild the Windows x64 dictionaries after 3.6.10 from verified official packages.

Requires Python 3.8+, Node.js and Acorn 8.15.0. See docs/build-translations.md.
The build is offline. No installed GitHub Desktop files are accessed.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
from zhtool import _atomic_write_bytes, apply_entries, load_zh  # noqa: E402

LOCK = json.loads((ROOT / "scripts/windows-releases.json").read_text(encoding="utf-8"))
BASE = "lib/net45/resources/app/"
LICENSES = {
    "LICENSE.github-desktop": ROOT / "licenses/github-desktop-LICENSE",
    "LICENSE.translations": ROOT / "LICENSE",
}


def sha256(path):
    """Hash large release packages without loading them entirely into memory."""
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def build(version, work, args):
    """Verify one official package and stage its translated scripts and metadata."""
    lock = LOCK[version]
    package_name = f"GitHubDesktop-{version}-x64-full.nupkg"
    package = args.packages / package_name
    if sha256(package) != lock["package_sha256"]:
        raise ValueError(f"{package}: SHA-256 does not match official Windows x64 release")
    rules = ROOT / "translations" / (version + ".zh")
    entries = load_zh(rules)
    if (len(entries) != len(rules.read_bytes().splitlines())
            or any(not en or not zh for en, zh, _, _ in entries)
            or len({(target, en) for en, _, _, target in entries}) != len(entries)
            or {entry[3] for entry in entries} != set(lock["files"])):
        raise ValueError(f"{rules}: invalid entry or unexpected set of scripts")
    release = f"https://github.com/desktop/desktop/releases/download/release-{version}/"
    report = {
        "version": version,
        "platform": "win32-x64",
        "package_url": release + package_name,
        "checksums_url": release + f"GitHub.Desktop-{version}-checksums.txt",
        "package_sha256": lock["package_sha256"],
        "translation_rules": "translations/" + rules.name,
        "translation_rules_sha256": sha256(rules),
        "files": {},
    }
    staged = work / version
    staged.mkdir()
    with zipfile.ZipFile(package) as archive:
        metadata = json.loads(archive.read(BASE + "package.json"))
        if metadata["version"] != version:
            raise ValueError(f"{package}: unexpected package.json version")
        for target, expected in lock["files"].items():
            original = work / ("original-" + target)
            original.write_bytes(archive.read(BASE + target))
            if sha256(original) != expected["original_sha256"]:
                raise ValueError(f"{version}/{target}: unexpected source hash")
            # Use the same four-column rules and literal replacement order as zhtool.
            subset = [e for e in entries if e[3] == target]
            text, matched, unmatched = apply_entries(original.read_bytes().decode("utf-8"), subset)
            if unmatched or len(matched) != len(subset):
                raise ValueError(f"{version}/{target}: unmatched rules: {unmatched[:3]}")
            output = staged / target
            output.write_bytes(text.encode("utf-8"))
            result = subprocess.run(
                [args.node, str(ROOT / "scripts/verify_translation.mjs"), str(original),
                 str(output), str(args.acorn.resolve()), version],
                check=True, stdout=subprocess.PIPE, encoding="utf-8",
            )
            validation = json.loads(result.stdout)
            report["files"][target] = {
                "original_sha256": expected["original_sha256"],
                "translated_sha256": sha256(output),
                "matched_rules": len(matched),
                "unmatched_rules": len(unmatched),
                "validation": validation,
            }
            # The separate hooks chunk has no standalone license file in the package.
            license_name = target + ".LICENSE.txt"
            if BASE + license_name in archive.namelist():
                (staged / license_name).write_bytes(archive.read(BASE + license_name))
            print(f"{version}/{target}: {len(matched)} rules, "
                  f"{validation['changedLiterals'] + validation['changedTemplateParts']} text sites", flush=True)
    for name, source in LICENSES.items():
        (staged / name).write_bytes(source.read_text(encoding="utf-8").encode("utf-8"))
    (staged / "provenance.json").write_bytes(
        (json.dumps(report, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))
    return staged


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", type=Path, default=ROOT / ".work/packages")
    parser.add_argument("--acorn", type=Path, required=True, help="Path to Acorn 8.15.0 dist/acorn.mjs")
    parser.add_argument("--node", default="node", help="Node.js executable")
    parser.add_argument("--version", choices=LOCK, action="append", help="Repeat to select versions (default: all)")
    parser.add_argument("--output", type=Path, default=ROOT / "dictionaries", help="Parent of version directories")
    parser.add_argument("--check", action="store_true", help="Check existing outputs without replacing them")
    args = parser.parse_args()
    work = ROOT / ".work"
    work.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="build-dictionaries-", dir=work) as temp:
        # Validate every selected release before publishing any of them.
        staged = [build(version, Path(temp), args) for version in dict.fromkeys(args.version or LOCK)]
        for folder in staged:
            dest = args.output / folder.name
            if not args.check:
                dest.mkdir(parents=True, exist_ok=True)
            for source in folder.iterdir():
                target = dest / source.name
                if target.is_file() and sha256(target) == sha256(source):
                    continue
                if args.check:
                    parser.error(f"Missing or different output: {target}")
                _atomic_write_bytes(target, source.read_bytes())
        print("Verified" if args.check else "Built", len(staged), "dictionaries")


if __name__ == "__main__":
    main()
