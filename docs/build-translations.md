# 从官方 Windows x64 完整包重建字典

[版本核对表](releases-3.6.10-4.0.1.md)列出各版官方完整包、校验清单和 SHA-256。这里的构建脚本覆盖表中新增的 6 个正式版。3.6.10 沿用[原有构建脚本和说明](3.6.10.md)。

| GitHub Desktop | 规则 | 文本片段 | 脚本数 | 独立字典 |
|---|---:|---:|---:|---|
| 3.6.11 | 2,401 | 2,940 | 3 | [来源与验证](../dictionaries/3.6.11/provenance.json) |
| 3.7.0 | 2,711 | 3,268 | 3 | [来源与验证](../dictionaries/3.7.0/provenance.json) |
| 3.7.1 | 2,711 | 3,265 | 4 | [来源与验证](../dictionaries/3.7.1/provenance.json) |
| 3.7.2 | 2,714 | 3,268 | 4 | [来源与验证](../dictionaries/3.7.2/provenance.json) |
| 4.0.0 | 2,824 | 3,392 | 4 | [来源与验证](../dictionaries/4.0.0/provenance.json) |
| 4.0.1 | 2,824 | 3,392 | 4 | [来源与验证](../dictionaries/4.0.1/provenance.json) |
| 合计 | 16,185 | 19,525 | 22 | |

`.zh` 中一条规则可能覆盖同一模板的多个片段，或同时处理相邻的字符串。为避免误改同名的 Git 参数、CSS 类和程序常量，部分规则包含原文两侧的 JavaScript。匹配后只替换已审校的文本。关于计数口径和保留的英文，见[4.0.1 翻译审校记录](4.0.1-translation-audit.md)。

## 准备输入

在仓库根目录运行。使用项目支持的 Python 3.10–3.13、Node.js 和 Acorn 8.15.0。本次验证使用 Python 3.13 和 Node.js 22。

1. 下载所需版本的 Windows x64 完整包，按官方文件名放入 `.work/packages/`。例如 `.work/packages/GitHubDesktop-4.0.1-x64-full.nupkg`。安装目录的更新缓存可能采用不同封装，完整包散列不一定相同。
2. 将解析器装入已忽略的 `.work/` 目录。若已有 Acorn 8.15.0，可以直接给下方命令传入对应的 `acorn.mjs`。

```powershell
npm install --prefix .work/js-parser --no-save acorn@8.15.0
```

## 重建并核对

```powershell
# 只重建 4.0.1
python scripts/build_translations.py --acorn .work/js-parser/node_modules/acorn/dist/acorn.mjs --version 4.0.1

# 重建全部六版
python scripts/build_translations.py --acorn .work/js-parser/node_modules/acorn/dist/acorn.mjs

# 在临时目录重建后逐文件核对现有产物
python scripts/build_translations.py --acorn .work/js-parser/node_modules/acorn/dist/acorn.mjs --check
python scripts/build_dictionary_manifest.py --check
python scripts/check_dictionaries.py
python -X utf8 -B -m unittest discover -s tests -v
```

可重复传入 `--version`。`--packages` 可指定其他完整包目录，`--output` 可指定另一个存放版本子目录的父目录。该脚本只读本地输入，不启动或修改已安装的 GitHub Desktop。

修改词条并重建对应字典后，先运行 `python scripts/build_dictionary_manifest.py` 更新[仓库清单](../dictionaries/manifest.json)，再执行上述校验。清单的 `targets` 列出所有版本必需的 `main.js` 和 `renderer.js`，每版的 `files` 则记录该版全部脚本的大小和 SHA-256。当前 28 版共 66 个脚本，构建的 EXE 仅包含 4.0.1 和 4.0.0 的字典，其他版本从「字典」页导入。

[构建脚本](../scripts/build_translations.py)先校验完整包散列、`package.json` 版本和每份官方脚本的散列，再使用 [zhtool.py](../zhtool.py) 按目标脚本分别应用 [translations](../translations/) 下的规则。有规则未命中就停止。每版至少有 `main.js`、`renderer.js` 和 `crash.js`。3.7.1 起另有 `429.js`，这是这些版本的 Git 钩子模块，不应对其他编号脚本套用相同规则。

[验证器](../scripts/verify_translation.mjs)用 Acorn 对比两份脚本的语法树，逐项核对标识符、调用、属性键、比较常量、枚举、插值表达式及顺序。它还核对所有改动位置之间的原文，确保没有夹带额外代码或注释。全部版本通过后，才将脚本、上游随附的许可和 `provenance.json` 写到对应的 `dictionaries/<版本>/`。

## 修订译文

- 每行仍为 `原文>*.*<译文>*.*<源文件提示>*.*<目标脚本`。英文和中文字段均为编译后脚本中的原始片段，需保留引号、转义、模板插值和必要的上下文。源文件提示便于回查，精确位置以原版脚本为准。
- [windows-releases.json](../scripts/windows-releases.json) 固定官方包和脚本的 SHA-256，以及已审校的字符串位置。`sites_sha256` 取原版脚本中各处实际改动的字符串字面量或模板文本节点，按起点、终点升序排列，使用 Acorn 的 UTF-16 起止偏移，拼为 `start:end,start:end` 后对 UTF-8 字节计算 SHA-256，末尾没有换行。修改已有位置的措辞通常无需改变该值。新增或移除位置前应先在源码中确认文本用途，重新审校改动位置。
- 示例命令中的测试在没有下载完整包时仍会核对仓库内的规则、脚本和清单。有对应的 `.work/packages/` 原包或已提取的 `.work/<版本>/original/` 时，还会在临时安装目录验证跨版拒绝、重复汉化、备份和还原。GUI 测试需要 PySide6，并模拟更新设置。请查看测试报告中的跳过项。
- 临时目录和脚本验证不能代替实际客户端的登录、联网或仓库操作。打包 EXE 和应用字典的步骤见 [README](../README.md)。
