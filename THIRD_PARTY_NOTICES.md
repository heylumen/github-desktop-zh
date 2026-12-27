# 第三方组件与许可说明

本项目自身以 MIT 许可发布，见 [LICENSE](LICENSE)。分发二进制或源码时，还需同时保留以下第三方声明。本文档用于汇总可见性，不构成法律意见；正式发布前建议由维护者按各依赖许可证再做一次合规确认。

## 汉化内容

- **[heylumen/github-desktop-zh](https://github.com/heylumen/github-desktop-zh)** 采用 MIT 许可。原作者 © 2026 heylumen 的版权声明保留于 [LICENSE](LICENSE)。
- **743859910 / GitHub_Desktop_Simplified_Chinese** 采用 MIT 许可，版权归 © 2008–2026 743859910（我只是你的过客工作室）。3.5.0–3.6.7 的整文件汉化来自该仓库。3.6.10 的译文以其 3.6.7 词典为基础，后续 6 个正式版沿用并修订其中的中文词条。
- **GitHub Desktop（desktop/desktop）** 采用 MIT 许可。[3.6.10 至 4.0.1 的 7 个正式版](docs/releases-3.6.10-4.0.1.md)分别适配同版本官方脚本，包括 `main.js`、`renderer.js` 及部分版本的 `crash.js`、`429.js`。官方许可文本保留在 [licenses/github-desktop-LICENSE](licenses/github-desktop-LICENSE) 与各适配版字典目录的 `LICENSE.github-desktop`。
- 各 JavaScript 包附带的第三方许可见对应目录的 `*.LICENSE.txt`。

## 运行时与构建依赖

| 组件 | 版本基线 | 许可证 | 说明 |
|---|---|---|---|
| Qt / PySide6 | 6.11.2 | LGPL-3.0 / GPL / 商业许可（以 Qt 官方为准） | EXE 动态打包 Qt 库；分发时需保留许可文本并满足 LGPL 对替换/重链接的要求，正式发布前请复核 |
| Python | 3.13.x | PSF License | PyInstaller 打包运行时 |
| PyInstaller | 6.22.2 | GPL-2.0-or-later，附 bootloader 例外 | 仅构建期使用 |
| pyinstaller-hooks-contrib | 2026.7 | Apache-2.0 / GPL 组合（见包元数据） | 构建期 |
| pefile / altgraph / pywin32-ctypes / packaging | 见 `gui/constraints-build.txt` | 各自许可证 | 构建期 |
| Acorn | 8.15.0 | MIT | 用于字典构建与 JavaScript 语法树校验，不进入 EXE |

## 发布注意事项

- 建议在 Releases 中同时提供：`LICENSE`、本文件、`licenses/github-desktop-LICENSE`，以及构建产物的 `SHA256SUMS.txt` 与 `build-info.json`。
- EXE 内的 `_MEIPASS` 不便于最终用户直接查看许可文本，因此**不要只把许可藏在单文件内部**。
- 若未来启用代码签名，应同时记录证书主体与时间戳服务，便于验证构建来源。
