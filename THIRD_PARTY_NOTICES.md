# 第三方组件与许可说明

本项目自身以 MIT 许可发布，见 [LICENSE](LICENSE)。分发二进制或源码时，还需同时保留以下第三方声明。本文档用于汇总可见性，不构成法律意见；正式发布前建议由维护者按各依赖许可证再做一次合规确认。

## 汉化内容

- **743859910 / GitHub_Desktop_Simplified_Chinese**：MIT License，版权归 © 2008–2026 743859910（我只是你的过客工作室）。3.5.0–3.6.7 的整文件汉化来自该仓库；3.6.10 的译文映射与后续版本的补充译文以其为基础适配。
- **社区贡献者 SnowBall-Bqiu 译文规则**：MIT License（随仓库 `LICENSE` 发布，保留 `Copyright (c) 2026 heylumen` 与 743859910 版权行）。`translations/3.6.11.zh`、`3.7.0.zh`、`3.7.1.zh`、`3.7.2.zh`、`4.0.0.zh`、`4.0.1.zh` 的审校译文规则由该贡献者提供，经本项目工具按显示上下文规则重新生成字典；文件散列与对应官方底包散列见各 `dictionaries/<版本>/provenance.json`。
- **GitHub Desktop（desktop/desktop）**：MIT License。汉化文件是对官方 `main.js` / `renderer.js` 的修改版本；官方许可文本保留在 [licenses/github-desktop-LICENSE](licenses/github-desktop-LICENSE) 与各官方底包目录的 `LICENSE.github-desktop` 及 `*.LICENSE.txt`。
- 3.6.10 与 3.6.11–4.0.1 均使用官方同版本 `GitHubDesktop-<版本>-x64-full.nupkg` 为底包，只修改界面显示文案；3.6.10 为历史适配版。各版本完整散列见各自 `provenance.json`。
- 各 JavaScript 包附带的第三方许可见对应目录的 `*.LICENSE.txt`。

## 应用图标

- `crates/gdzh-gui/assets/icon.ico` 沿用本项目 v1.0.x（`gui/assets/icon.ico`，历史提交 `0198c17` 起）发布版的应用图标，用于 EXE 资源、窗口与标题栏标识。
- 该图标含有 GitHub Octocat 图形元素；GitHub 与 Octocat 是 GitHub, Inc. 的商标。本项目为非官方第三方汉化工具，使用该历史图标不代表获得 GitHub, Inc. 背书。

## Rust 运行时与构建依赖

依赖版本锁定在 `Cargo.lock`，许可证以各 crate 的 `Cargo.toml` / LICENSE 文件为准。主要直接依赖：

| 组件 | 用途 | 许可证 |
|---|---|---|
| `eframe` / `egui` | 单文件 GUI | MIT OR Apache-2.0 |
| `clap` | CLI 参数解析 | MIT OR Apache-2.0 |
| `serde` / `serde_json` | 配置、清单、结果序列化 | MIT OR Apache-2.0 |
| `sha2` | SHA-256 | MIT OR Apache-2.0 |
| `thiserror` | 错误类型 | MIT OR Apache-2.0 |
| `regex` | 版本解析与隐私扫描 | MIT OR Apache-2.0 |
| `chrono` / `dirs` | 时间与用户目录 | MIT OR Apache-2.0 |
| `rfd` / `open` / `winreg` | 文件对话框、打开目录、读取高对比度设置 | MIT / MIT / MIT |
| `oxc_parser` / `oxc_estree`（构建期工具） | Rust AST 校验与规则构建 | MIT |
| `image` | 解码应用 ICO 图标 | MIT OR Apache-2.0 |
| `miniz_oxide`（运行时与构建期） | 内嵌字典 zlib 压缩/解压 | MIT OR Zlib OR Apache-2.0 |
| `embed-resource`（构建依赖） | 编译并链接 `icon.rc` 图标资源 | MIT |

构建/发布前可用 `cargo metadata`、`cargo deny` 或 `cargo about` 生成完整依赖许可证清单。

## 发布注意事项

- 建议在 Releases 中同时提供：`LICENSE`、本文件、`licenses/github-desktop-LICENSE`，以及构建产物的 `SHA256SUMS.txt`。
- 不要只把许可文本藏在二进制内部；最终用户应能直接从发布页查看。
- 若启用代码签名，应同时记录证书主体与时间戳服务，便于验证构建来源。
