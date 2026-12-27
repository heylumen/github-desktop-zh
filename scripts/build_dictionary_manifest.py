#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""生成或校验 ``dictionaries/manifest.json``。

用法（仓库根目录）：
    python scripts/build_dictionary_manifest.py            # 重新生成
    python scripts/build_dictionary_manifest.py --check    # 仅校验，失败返回 1
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
DICTIONARIES = ROOT / "dictionaries"
TARGETS = ("main.js", "renderer.js")
OPTIONAL_TARGETS = ("crash.js", "429.js")
SCHEMA = 1


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def version_key(version):
    numbers = [int(part) for part in re.findall(r"\d+", version)]
    return (1, numbers) if numbers else (0, [])


def collect():
    """收集每版实际提供的脚本，核对官方适配版的来源记录后再生成清单。"""
    entries = {}
    for directory in sorted(DICTIONARIES.iterdir(), key=lambda p: version_key(p.name)):
        if not directory.is_dir():
            continue
        scripts = {p.name for p in directory.iterdir() if p.suffix.lower() == ".js" and p.is_file()}
        if not scripts and not re.fullmatch(r"\d+\.\d+\.\d+", directory.name):
            continue
        missing = set(TARGETS) - scripts
        extra = scripts.difference(TARGETS, OPTIONAL_TARGETS)
        if missing:
            raise ValueError(f"{directory.name}: 缺少必需脚本 {', '.join(sorted(missing))}")
        if extra:
            raise ValueError(f"{directory.name}: 不支持的脚本 {', '.join(sorted(extra))}")
        files = {}
        for target in TARGETS + OPTIONAL_TARGETS:
            if target not in scripts:
                continue
            path = directory / target
            size = path.stat().st_size
            if not size:
                raise ValueError(f"{directory.name}/{target}: 脚本为空")
            files[target] = {"sha256": sha256(path), "size": size}
        source = "upstream-743859910"
        provenance = directory / "provenance.json"
        if provenance.is_file():
            record = json.loads(provenance.read_text(encoding="utf-8"))
            if not isinstance(record, dict) or record.get("version") != directory.name:
                raise ValueError(f"{directory.name}: provenance.json 版本不一致")
            recorded = record.get("files")
            if not isinstance(recorded, dict) or set(recorded) != scripts:
                raise ValueError(f"{directory.name}: 脚本列表与 provenance.json 不一致")
            for target, info in files.items():
                item = recorded[target]
                if not isinstance(item, dict) or item.get("translated_sha256") != info["sha256"]:
                    raise ValueError(f"{directory.name}/{target}: 散列与 provenance.json 不一致")
            source = "official-adaptation"
        entries[directory.name] = {"source": source, "files": files}
    return entries


def build_manifest(entries):
    return {
        "schema": SCHEMA,
        "generated_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "targets": list(TARGETS),
        "versions": entries,
    }


def check(manifest):
    """比对每版完整的文件集合，漏登记或额外登记可选脚本均视为失败。"""
    if not isinstance(manifest, dict) or manifest.get("schema") != SCHEMA or manifest.get("targets") != list(TARGETS):
        return ["清单格式或必需脚本列表不匹配"]
    versions = manifest.get("versions")
    if not isinstance(versions, dict) or not versions:
        return ["清单未登记字典版本"]
    try:
        actual = collect()
    except (OSError, ValueError) as error:
        return [str(error)]
    failures = []
    for version, entry in actual.items():
        saved = versions.get(version)
        if not isinstance(saved, dict) or not isinstance(saved.get("files"), dict):
            failures.append(f"{version}: 目录存在但清单未登记文件")
            continue
        if saved.get("source") != entry["source"]:
            failures.append(f"{version}: 字典来源不一致")
        for target in sorted(entry["files"].keys() | saved["files"].keys()):
            if target not in saved["files"]:
                failures.append(f"{version}/{target}: 清单未登记")
            elif target not in entry["files"]:
                failures.append(f"{version}/{target}: 文件缺失或不支持")
            elif entry["files"][target] != saved["files"][target]:
                failures.append(f"{version}/{target}: 散列或文件大小不一致")
    for version in sorted(versions.keys() - actual.keys(), key=version_key):
        failures.append(f"{version}: 清单已登记但目录不可用")
    return failures


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="只校验，不写入")
    args = parser.parse_args(argv)
    manifest_path = DICTIONARIES / "manifest.json"

    if args.check:
        if not manifest_path.is_file():
            print(f"[错误] 缺少 {manifest_path}", file=sys.stderr)
            return 1
        try:
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            print(f"[错误] 清单无法解析：{error}", file=sys.stderr)
            return 1
        failures = check(manifest)
        if failures:
            for failure in failures:
                print("✗ " + failure, file=sys.stderr)
            return 1
        print(f"✓ 字典清单校验通过：{len(manifest.get('versions') or {})} 个版本")
        return 0

    try:
        entries = collect()
    except (OSError, ValueError) as error:
        print(f"[错误] 无法生成清单：{error}", file=sys.stderr)
        return 1
    if not entries:
        print("[错误] 未找到任何字典版本", file=sys.stderr)
        return 1
    manifest = build_manifest(entries)
    temp = tempfile.NamedTemporaryFile(dir=DICTIONARIES, delete=False, mode="w", encoding="utf-8")
    temp_path = Path(temp.name)
    try:
        with temp:
            json.dump(manifest, temp, ensure_ascii=False, indent=2)
            temp.write("\n")
        os.replace(temp_path, manifest_path)
    finally:
        temp_path.unlink(missing_ok=True)
    print(f"✓ 已生成 {manifest_path}（{len(entries)} 个版本）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
