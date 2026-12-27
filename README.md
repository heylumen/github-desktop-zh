# GitHub Desktop 中文汉化工具（Rust）

![version](https://img.shields.io/github/v/release/heylumen/github-desktop-zh?label=version&color=0d6b5e) ![platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue) ![license](https://img.shields.io/badge/license-MIT-green) [![latest release](https://img.shields.io/github/v/release/heylumen/github-desktop-zh?color=0d6b5e&label=下载)](https://github.com/heylumen/github-desktop-zh/releases/latest)

> 面向 Windows 10 / 11 的 GitHub Desktop 简体中文本地化工具，使用 Rust 编写，单文件即可运行。
> 共支持 **28 个版本：3.5.0–3.6.7、3.6.10–3.7.2、4.0.0、4.0.1**；程序内置最新 **4.0.1**，其余版本可从仓库下载后导入。
> 默认不联网、不上传本机信息，路径中的 Windows 用户名默认隐藏显示。

> 当前版本：**v2.0.0** · [下载](https://github.com/heylumen/github-desktop-zh/releases/latest) · [更新日志](CHANGELOG.md)

![GitHub Desktop 中文汉化工具主界面](screenshots/main-ui.png)

⚠️ **免责声明**：本项目与 GitHub, Inc. / Microsoft 无任何关联，非官方产品，未获其背书。汉化只修改你本机已安装或选择的 GitHub Desktop 文件；Copilot 提示词功能会编辑当前用户的全局指令文件，请自行承担使用风险。

---

## 功能亮点

- **自动识别版本**：自动找到官方安装版、便携/绿色版；客户端版本与所选汉化不匹配时拒绝写入，避免误改。
- **自动备份、随时还原**：写入前自动备份，中途出错会自动恢复；任何时候都可以还原为英文原版。
- **离线运行、保护隐私**：运行时不联网、不上传数据；复制操作记录时会隐藏用户名；Copilot 的其他全局指令默认只显示行数摘要。
- **界面清爽**：自动跟随系统浅色/深色与高对比度；打开时窗口居中；支持标题栏拖动、双击最大化与四边四角缩放，窗口变小时自动调整排版。

## 支持的汉化版本

| 客户端版本 | 来源说明 |
|---|---|
| 3.5.0–3.6.7（21 个） | [743859910 汉化补丁](https://github.com/743859910/GitHub_Desktop_Simplified_Chinese)（MIT） |
| 3.6.10 | 官方完整包 + 上游译文适配 |
| 3.6.11、3.7.0–3.7.2、4.0.0、4.0.1（6 个） | 官方完整包 + 社区审校译文规则重新生成，保留菜单快捷键（如 `文件(&F)`） |

版本必须与客户端一致。详细来源与许可说明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## 下载与使用

### 1. 下载文件

到 [Releases](https://github.com/heylumen/github-desktop-zh/releases/latest) 下载：

- `github-desktop-zh-2.0.0.exe`：汉化工具本体（无需安装 VC++ 运行库）；
- `GitHubDesktop-4.0.1-x64-Setup.exe`：官方 GitHub Desktop 4.0.1 安装包（如果电脑还没装对应版本）；
- `SHA256SUMS.txt`：以上两个文件的校验值（用于核对文件是否完整，可选）。

### 2. 应用汉化

1. 若客户端还没安装或版本不符，先运行官方安装包 `GitHubDesktop-4.0.1-x64-Setup.exe`。
2. 运行汉化工具，点击「浏览」选择客户端目录，或把客户端目录 / `GitHubDesktop.exe` 拖进窗口；也可点「检测」。
3. 若客户端版本没有对应字典，到「字典」页点击「导入汉化包…」导入（见下一节）。
4. **先完全退出 GitHub Desktop**，回到工具点击「应用汉化」，完成后再打开 GitHub Desktop 查看效果。
5. 想恢复英文时点击「还原为英文原版」；安装在 `Program Files` 目录时请以管理员身份运行工具。

### 3. 导入其他版本

`4.0.0`、`3.7.2` 等未内置的版本，在仓库 [dictionaries](https://github.com/heylumen/github-desktop-zh/tree/main/dictionaries) 目录下都可以找到：

1. 进入对应的版本文件夹，下载 `main.js` 和 `renderer.js`（也可直接下载整个仓库 ZIP 解压后使用）。
2. 确保两个文件放在同一个文件夹里，文件夹名最好就叫版本号（如 `4.0.0`）。如果文件直接落在了浏览器的「下载」文件夹，也可以直接选择导入，工具会自动识别版本并检查文件完整性。
3. 在工具的「字典」页点「导入汉化包…」选中该文件夹即可。若文件夹名与文件实际版本不符（例如把 `4.0.0` 文件放进 `3.7.2` 文件夹），工具会拒绝导入并说明原因。
4. 导入后回到「汉化」页确认版本一致，再点击「应用汉化」。来源无法确认的字典会给出提示，应用前请确认文件可信。

> 提示：多个版本请分文件夹存放，避免浏览器把第二次下载保存成 `main (1).js` 导致找不到文件。若文件被改过或重命名导致无法识别，把文件夹改成版本号名称再试即可。

## 命令行使用

命令行版名为 `gdzh`，可从源码构建（构建后位于 `target\release\gdzh.exe`）：

```powershell
gdzh versions
gdzh apply --path "D:\GitHubDesktop\app-4.0.1\resources\app" --version 4.0.1
gdzh restore --path "D:\GitHubDesktop\app-4.0.1\resources\app"
gdzh import --source "D:\Downloads\3.6.11"
```

常用命令还有 `locate`、`update`、`copilot`，通过 `gdzh --help` 可查看全部用法与参数。退出码：`0` 成功、`1` 操作失败、`2` 路径或版本无法识别。

## 本地数据说明

本工具会在本机保留以下数据，方便下次使用和出错恢复：

- 上次使用的客户端路径、本地操作记录（位于 `%LOCALAPPDATA%\GitHubDesktopZh`，日志有大小上限并自动轮转）；
- 客户端目录下的 `.bak` 备份文件；Copilot 修改前的原文件备份（最多保留最近 5 份）。

工具的「清空本页显示」只清掉屏幕上的内容，不会删除这些文件；不需要时请自行删除。

## 从源码构建

需要 Windows 10/11、Rust 稳定版（`x86_64-pc-windows-msvc`）与 MSVC Build Tools：

```powershell
cargo test --workspace -- --test-threads=1
cargo run -p gdzh-tools -- build-release
target\release\github-desktop-zh.exe --self-test
```

桌面版产物为 `target\release\github-desktop-zh.exe`（约 7.7 MiB），静态链接运行库。

## 已知限制

- `app.asar` 单文件打包的便携版不支持直接汉化。
- `4.0.1` 仍有少量较长的法律说明或提示信息保留英文。
- Windows 11 22H2 及以上的半透明背景效果仍在验证中，系统条件不满足时会使用纯色背景；Windows 10 使用纯色背景。
- 仅支持 Windows x64，暂不支持 ARM64 与 Windows 11 Snap Layouts（悬停最大化按钮的贴靠面板）。
- 「禁止自动更新」会同时阻止安全更新，请按需开启。

## 官方相关链接

- GitHub Desktop 官网：https://desktop.github.com
- GitHub Desktop 仓库：https://github.com/desktop/desktop
- GitHub Desktop 发行版：https://github.com/desktop/desktop/releases/latest
- 汉化上游项目：https://github.com/743859910/GitHub_Desktop_Simplified_Chinese

## 许可与致谢

- 工具源码：[MIT License](LICENSE)。
- 第三方组件与汉化来源说明：[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
- 汉化内容 © 2008–2026 743859910（MIT）；部分审校译文规则由 SnowBall-Bqiu 贡献（MIT）。
