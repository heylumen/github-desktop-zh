# GitHub Desktop 中文汉化工具

![platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue) ![license](https://img.shields.io/badge/license-MIT-green) [![已发布版本](https://img.shields.io/github/v/release/SnowBall-Bqiu/github-desktop-zh?label=已发布版本&color=0d6b5e)](https://github.com/SnowBall-Bqiu/github-desktop-zh/releases)

> Windows 版 GitHub Desktop 简体中文汉化工具，支持**官方安装与便携/绿色版**，可还原英文原版和管理 Copilot 全局提交提示词。
>
> [当前源码](https://github.com/SnowBall-Bqiu/github-desktop-zh)为 **v1.0.4（未发布）**，共收录 **28 个版本**。本地构建的 EXE 只内置最新 2 版 **4.0.1、4.0.0**，其余版本可在「字典」页导入。
>
> [已发布版本](https://github.com/SnowBall-Bqiu/github-desktop-zh/releases) · [更新日志](CHANGELOG.md) · [字典目录](dictionaries/)

![主界面截图](screenshots/main-ui.png)

> 界面跟随 Windows 明暗主题，使用中性表面；点击、拖动、窗口切换均不换色。

> 设计与协作规范：[DESIGN.md](DESIGN.md) · [AGENTS.md](AGENTS.md)

⚠️ **免责声明**：本项目与 GitHub, Inc. / Microsoft 无任何关联，非官方产品，未获其背书。
汉化修改仅作用于**你本机已安装的 GitHub Desktop 文件**；Copilot 提示词功能编辑当前用户的全局指令文件，请自行承担使用风险。

## 贡献者

感谢每一位参与项目的贡献者。[查看全部贡献者](https://github.com/SnowBall-Bqiu/github-desktop-zh/graphs/contributors)

[![GitHub Desktop 中文汉化工具贡献者](https://contrib.rocks/image?repo=SnowBall-Bqiu/github-desktop-zh)](https://github.com/SnowBall-Bqiu/github-desktop-zh/graphs/contributors)

---

## 一、汉化来源与支持版本

本仓库的 **3.5.0–3.6.7 共 21 个版本**直接使用
[`743859910/GitHub_Desktop_Simplified_Chinese`](https://github.com/743859910/GitHub_Desktop_Simplified_Chinese)
（MIT License，© 2008–2026 743859910 / 我只是你的过客工作室），并已按 MIT 条款保留其版权与许可声明
（见 [LICENSE](LICENSE) 与 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)）。

### 收录范围

- **支持平台**：本工具内置 Windows 文件；Linux / macOS 请参考上游项目的手动替换方法。
- **旧版**　3.5.0–3.5.12 和 3.6.0–3.6.7，共 21 版。仓库暂未收录 3.6.8 和 3.6.9。
- **同版本适配**　原有 3.6.10，本次新增 **3.6.11、3.7.0、3.7.1、3.7.2、4.0.0、4.0.1**。这 7 个 Windows x64 正式版均可单独导入。3.6.12 和 3.7.3 只有测试版，详见[正式版与测试版核对记录](docs/releases-3.6.10-4.0.1.md)。
- ⚠️ **请保持 GitHub Desktop 版本与汉化版本严格一致**。工具会在应用前校验版本，不一致默认阻止写入。

### 同版本适配与校验

这 7 版分别使用 GitHub 官方发布的**同版本 Windows x64 完整包**，按各版界面补译和修订中文词条。每版都有独立的脚本和来源清单，例如 [4.0.1 的 provenance.json](dictionaries/4.0.1/provenance.json)。即使界面相似，也不能混用不同版本的脚本。

构建时校验完整包与原始脚本的 SHA-256，并用 Acorn 逐节点核对语法树、已审校的改动位置和非文本内容。应用、备份、回滚及还原测试使用临时目录。真实客户端的登录、提交和推拉仍需单独验证。

- [4.0.1 漏译和改译审校记录](docs/4.0.1-translation-audit.md) · [逐条对照表（TSV）](docs/4.0.1-translation-audit.tsv)
- [使用官方底包重建六版字典](docs/build-translations.md) · [3.6.10 适配说明](docs/3.6.10.md)

### 上游相关链接

| 说明 | 链接 |
|---|---|
| GitHub Desktop 官网 | https://desktop.github.com |
| GitHub Desktop 仓库 | https://github.com/desktop/desktop |
| GitHub Desktop 发行版 | https://github.com/desktop/desktop/releases/latest |
| GitHub Desktop 发行说明 | https://desktop.github.com/release-notes |
| 仓库收录的汉化版本 | 3.5.0–3.6.7 及 3.6.10 至 4.0.1 的 7 个正式版，共 28 版 |
| 当前源码默认打包的汉化版本 | 4.0.1、4.0.0（最新 2 版） |

---

## 二、功能特性

- 🔍 **安装识别**　自动检测官方安装时按数字版本号选择最新的完整目录（`%LOCALAPPDATA%\GitHubDesktop\app-*\resources\app`）。工具会记住上次使用的路径，也支持选择或拖入便携版的客户端 EXE、根目录或 `resources/app`。
- 🧭 **版本匹配**：优先读取客户端 `package.json`，其次从 `app-X.Y.Z` 路径推断；与所选汉化版本不一致时**阻止写入**，无法识别版本时必须二次确认。
- ✅ **事务式汉化**　先备份原脚本并写入同目录临时文件，再整组替换并校验。写入或校验失败时自动尝试回滚。
- 📦 **多版本导入 + 小体积**：EXE 只内置最新 2 版；其他版本在「字典」页选择下载好的文件夹导入，自动推断版本、创建目录、校验并选中，**无需手工建目录或重启**。
- 🔎 **完整性检查**：内置字典按 `dictionaries/manifest.json` 逐文件 SHA-256 校验；本地字典明确标记为「未验证来源」。
- ↩️ **事务式还原**　从 `.bak` 整组恢复本次汉化涉及的脚本。缺少所需备份时停止还原。
- 🚫 **自动更新开关**：只反映本机实际状态，只有点击时才重命名 `Update.exe`；启动时不会自动修改。注意这会同时阻断安全更新。
- 🎨 **跟随系统外观**：明暗主题由 Windows 自动决定，无需手动切换；无边框自定义标题栏，使用中性表面。
- ✍️ **全局 Copilot 提交说明提示词**：读取、编辑并保存当前用户的全局指令，提供中文模板；只改受管区块，自动备份并保留其他指令。
- 🖥️ **命令行版**　`cli.py` 与 GUI 共享核心逻辑，支持 `locate / versions / apply / restore / update / import / copilot`。

### 界面四页

- **汉化**：安装路径、版本匹配提示、应用/还原、自动更新开关、运行日志
- **字典**：可用版本列表、**导入汉化包…**、打开本地字典目录、检查资源完整性
- **Copilot 提示词**：全局指令路径、编辑提交说明要求、保存/清除、打开目录
- **关于**　版本与支持范围、主要能力、许可与隐私说明、项目主页、字典主页和贡献者目录

### 贡献者目录与联网范围

每次进入「关于」页、刷新或翻页时，工具会从 [GitHub 贡献者接口](https://api.github.com/repos/SnowBall-Bqiu/github-desktop-zh/contributors) 获取公开账号和提交数，通过 `avatars.githubusercontent.com` 加载头像。点击账号可查看 GitHub 主页。断网时保留窗口内上次加载成功的名单，也可以手动重试。

本页的贡献者头像由 [contrib.rocks](https://contrib.rocks/) 根据仓库数据动态生成，无需手动维护。[GitHub 接口](https://docs.github.com/en/rest/repos/repos#list-repository-contributors)和图片服务均有缓存，新贡献可能延迟显示。

汉化、还原、导入字典和编辑提示词均可离线使用。Copilot 提示词默认保存在 `~/.copilot/copilot-instructions.md`，也可通过 `COPILOT_HOME` 指定绝对目录。只有支持全局指令的 Copilot 生成方式会读取该设置。

---

## 三、快速使用

### 1. 直接使用 EXE（推荐）

双击本地构建的 `github-desktop-zh-1.0.4.exe` 即可运行，无需另装 Python。若使用[此前发布的 EXE](https://github.com/SnowBall-Bqiu/github-desktop-zh/releases)，可用版本和功能以该发行包为准。客户端安装包请从 [GitHub Desktop 官方发布页](https://github.com/desktop/desktop/releases) 获取。

1. 点击「自动检测」，或选择客户端根目录 / 拖入 `GitHubDesktop.exe`。便携版没有 `app-X.Y.Z` 层级也可以。
2. 确认版本提示为「已匹配客户端 X.Y.Z」。若提示尚未导入，到「字典」页点击「导入汉化包…」。
3. 关闭 GitHub Desktop → 点击「应用汉化」→ 完成后重新打开客户端。
4. 若安装在 `Program Files` 等需管理员权限的目录，右键「以管理员身份运行」本 EXE。

> ⚠️ 便携版如果只有 `resources\app.asar`（单包封装），本工具不支持直接改写，会明确提示。请改用官方安装包或解包版客户端。

### 2. 命令行版

```bash
python gui/cli.py locate
python gui/cli.py locate --path "D:\Portable\GitHubDesktop"
python gui/cli.py versions
python gui/cli.py apply --version 4.0.1
python gui/cli.py apply --path "D:\Portable\GitHubDesktop"
python gui/cli.py restore
python gui/cli.py update --status
python gui/cli.py update --disable
python gui/cli.py update --enable
python gui/cli.py import --source "D:\Downloads\3.6.11" --version 3.6.11
python gui/cli.py copilot --show
python gui/cli.py copilot --file "prompt.txt"
python gui/cli.py copilot --preset
python gui/cli.py copilot --clear
```

- `apply` 省略 `--version` 时优先匹配已检测的客户端版本，默认阻止版本不符的写入。`--allow-mismatch` 会放宽校验，不能让不同版本的脚本兼容。
- `import` 会自动放入本地字典目录，立即被 `versions` 看到。
- 退出码：`0` 成功，`1` 操作失败或状态异常，`2` 参数/路径错误，适合脚本判断。

### 3. 自行构建

需要 Windows + **Python 3.10–3.13**（PySide6 6.11 要求 `>=3.10,<3.15`）：

```bat
cd gui
build.bat
```

本地脚本准备依赖，打包单文件 EXE，并生成构建信息、许可和文件散列。测试与归档验证由 GitHub Actions 执行。

生成的 `gui\dist\github-desktop-zh-1.0.4.exe` 已由 `.gitignore` 排除。构建不会自动发布。发布前请按[发布清单](docs/release-checklist.md)核对资产、许可与验证结果。

### 4. 线上测试

推送到 `main` 或 `codex/**` 分支、提交拉取请求均会触发 [GitHub Actions](.github/workflows/ci.yml)。也可在 Actions 页面手动运行 `ci`。工作流使用临时安装目录，测试完成后提供 Windows EXE、散列和构建信息。

---

## 四、更新到未内置的 GitHub Desktop 版本

以 3.7.0 为例，其他版本按相同流程导入。

1. 在 GitHub Desktop「帮助 → 关于」确认版本号。
2. 从本仓库获取完整的 [dictionaries/3.7.0/](dictionaries/3.7.0/) 目录，解压后保留同版本的所有脚本。
3. 打开本工具「字典」页 → **导入汉化包…** → 选择该版本文件夹（或其上级/`Windows` 目录）。
4. 工具自动识别版本并导入；无法识别时会要求填写版本号。
5. 回到「汉化」页，版本自动选中，确认匹配后应用即可。

> 导入的 JavaScript 会被 GitHub Desktop 执行，请只使用可信来源。要自行验证，可按[构建说明](docs/build-translations.md)从官方完整包重建字典，再与仓库文件逐一核对。

---

## 五、原理

1. 每份字典都包含 `main.js`（主进程与菜单）和 `renderer.js`（主界面）。
2. 从 3.6.11 起，字典另含 `crash.js`（崩溃提示）。从 3.7.1 起还提供 `429.js`（Git 钩子提示）。仅当安装目录和选定字典都包含某个可选脚本时，才会处理它。
3. 核对版本后，工具备份并整组替换 `resources/app` 内的对应脚本，记录备份清单。重复应用时保留最初的原件，主脚本与可选脚本一起还原。
4. 平台差异：`__DARWIN__` 在 macOS 下使用另一套文案，本工具内置 Windows 成品。

---

## 六、目录结构

```
.
├── README.md / CHANGELOG.md / THIRD_PARTY_NOTICES.md / LICENSE
├── DESIGN.md                     # 设计系统（色彩/字体/间距/组件/反模式）
├── AGENTS.md                     # 构建、架构与协作约束
├── zhpaths.py                    # 安装发现、便携版归一、版本识别（GUI/CLI/zhtool 共用）
├── zhtool.py                     # .zh 词典引擎（apply/scan/merge/verify/watch）
├── dictionaries/                 # 28 版 + manifest.json（逐文件散列清单）
├── gui/
│   ├── app.py                    # PySide6 图形界面（4 页，跟随系统明暗）
│   ├── theme.py                  # 明暗主题 QSS 与高对比度检测
│   ├── widgets.py                # 自绘导航图标与胶囊开关
│   ├── contributors.py           # GitHub 贡献者接口与公开账号数据
│   ├── contributor_panel.py      # 关于页贡献者列表、分页和头像
│   ├── zhcore.py                 # 核心：事务汉化/还原、更新器状态、字典导入与校验
│   ├── cli.py                    # 命令行版
│   ├── copilot_config.py         # Copilot 全局提交提示词（受管区块/原子写/备份）
│   ├── diagnostics.py            # 本地滚动诊断日志
│   ├── build.bat                 # 可复现构建入口
│   ├── requirements-build.txt    # 直接依赖（锁定）
│   ├── constraints-build.txt     # 传递依赖约束（锁定）
│   └── assets/icon.ico
├── scripts/
│   ├── build_dictionary_manifest.py  # 生成/校验字典散列清单
│   ├── check_dictionaries.py         # 清单 + Node 语法检查
│   ├── check_privacy.py              # 隐私/令牌/本地路径扫描
│   ├── check_self_methods.py         # self 方法静态检查
│   ├── check_consistency.py          # 版本/文档/构建一致性
│   ├── check_contrast.py             # 文字对比度
│   ├── check_visual.py               # 明暗/首页/About 截图回归
│   ├── check_release.py              # tag/clean/hash/dirty 发布门禁
│   ├── verify_archive.py             # EXE 归档内容与编译版本核验
│   ├── smoke_exe.py                  # 打包后无头自检
│   ├── build_release.py              # SHA256SUMS / build-info / licenses
│   ├── build_3_6_10.py               # 从官方包生成 3.6.10 字典
│   ├── build_translations.py         # 从同版本官方包生成或核对其余 6 版
│   ├── windows-releases.json         # 官方包、原版脚本和已审校位置的散列
│   └── verify_translation.mjs        # JavaScript 语法树与文本改动范围校验
├── tests/                        # 单元、CLI、GUI、旧引擎、AST 负面夹具；visual/baseline 截图基线
├── docs/                         # 版本核对、翻译审校、重建步骤、质量门禁、发布清单、故障排查
├── translations/                 # 各版本的 .zh 翻译规则
├── licenses/
├── screenshots/
└── .github/workflows/            # 线上测试、构建验证和发布检查
```

---

## 七、质量门禁

线上 CI 检查 28 版字典清单，使用 3.6.10 至 4.0.1 的七个官方安装包核对脚本，并执行静态检查、单元测试、界面截图对比、EXE 归档校验与自检。详见[质量门禁](docs/quality-gates.md)和[发布清单](docs/release-checklist.md)。

## 八、已知限制

- **Windows 专用**；macOS / Linux 请使用上游项目的手动方法。
- **app.asar 单包便携版不支持**。工具会识别并提示，不会尝试破坏性改写。
- 本地导入的字典无法用内置清单证明来源。缺少对应字典时，请勿把相近版本的文件改名后混用。
- 部分未匹配的文案、程序标识、条款原文、动态内容和远端返回的消息可能保留英文。
- 「禁止自动更新」会同时阻断**安全更新**，且绿色版可能没有更新器。工具不再在启动时自动禁用。
- 界面颜色稳定，点击、拖动、窗口切换都不会换色。
- 高对比度模式交还系统调色板，保证可读性。
- 明暗主题跟随系统，不提供手动切换；主题切换由 Qt `colorSchemeChanged` 实时响应。
- 自动更新改变 `resources/app` 目录名后，重新「自动检测」即可；`zhtool watch` 也会跟随版本目录。
- 本项目的自动化测试覆盖核心文件操作与 GUI 逻辑，但**不代替**真实客户端的启动、登录、提交与推拉验证。

故障排查见 [docs/troubleshooting.md](docs/troubleshooting.md)。版本变更见 [CHANGELOG.md](CHANGELOG.md)。

---

## 九、致谢与许可

- 汉化内容衍生自 [743859910/GitHub_Desktop_Simplified_Chinese](https://github.com/743859910/GitHub_Desktop_Simplified_Chinese)
  （MIT，© 2008–2026 743859910 / 我只是你的过客工作室）。欢迎给上游点亮 Star ⭐。
- 本项目基于 [heylumen/github-desktop-zh](https://github.com/heylumen/github-desktop-zh)，保留原作者的 [MIT 许可](LICENSE)及 © 2026 heylumen 版权声明。
- 第三方组件与分发注意事项见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
