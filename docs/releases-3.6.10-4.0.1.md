# GitHub Desktop 3.6.10 至 4.0.1 版本核对

对照 [GitHub 官方发布记录](https://github.com/desktop/desktop/releases)、[版本标签](https://github.com/desktop/desktop/tags)和[更新日志](https://github.com/desktop/desktop/blob/release-4.0.1/changelog.json)，从 3.6.10 到 4.0.1（含两端）共发布 **7 个 Windows x64 正式版**。仓库原已收录 3.6.10，本次补齐中间的 5 个正式版及本机安装的 4.0.1。

## 正式版和完整包

发布时间取自 [Releases API](https://api.github.com/repos/desktop/desktop/releases?per_page=100) 的 `published_at` 字段，按 UTC 记录。版本号链接到官方发布页，散列对应 Windows x64 的 `-full.nupkg` 完整包。各版官方校验清单中的 SHA-256 均与发布页资产摘要一致。

| 版本 | 发布时间（UTC） | 官方文件 | 完整包 SHA-256 |
|---|---|---|---|
| [3.6.10](https://github.com/desktop/desktop/releases/tag/release-3.6.10) | 2026-10-30 08:14:26 | [完整包](https://github.com/desktop/desktop/releases/download/release-3.6.10/GitHubDesktop-3.6.10-x64-full.nupkg) · [校验清单](https://github.com/desktop/desktop/releases/download/release-3.6.10/GitHub.Desktop-3.6.10-checksums.txt) | `0b6c599f45cf675208abd68459b3c8e99a533cc0a03e0d1544868a06d64e05fc` |
| [3.6.11](https://github.com/desktop/desktop/releases/tag/release-3.6.11) | 2026-11-16 12:24:16 | [完整包](https://github.com/desktop/desktop/releases/download/release-3.6.11/GitHubDesktop-3.6.11-x64-full.nupkg) · [校验清单](https://github.com/desktop/desktop/releases/download/release-3.6.11/GitHub.Desktop-3.6.11-checksums.txt) | `9b9a135cb70202a01f2495d2d60b2a58f728ea5ffd1c63285ba31673e5976eb5` |
| [3.7.0](https://github.com/desktop/desktop/releases/tag/release-3.7.0) | 2026-11-25 08:42:04 | [完整包](https://github.com/desktop/desktop/releases/download/release-3.7.0/GitHubDesktop-3.7.0-x64-full.nupkg) · [校验清单](https://github.com/desktop/desktop/releases/download/release-3.7.0/GitHub.Desktop-3.7.0-checksums.txt) | `fc28d36a804219b387655a893ecd7559f1d2f2a8483df242effec318ad1698dc` |
| [3.7.1](https://github.com/desktop/desktop/releases/tag/release-3.7.1) | 2026-11-27 16:02:02 | [完整包](https://github.com/desktop/desktop/releases/download/release-3.7.1/GitHubDesktop-3.7.1-x64-full.nupkg) · [校验清单](https://github.com/desktop/desktop/releases/download/release-3.7.1/GitHub.Desktop-3.7.1-checksums.txt) | `5efba3020f8866df9acda3cca6386914d9a970c72ad063a794836e6ed89c251a` |
| [3.7.2](https://github.com/desktop/desktop/releases/tag/release-3.7.2) | 2026-12-04 19:47:37 | [完整包](https://github.com/desktop/desktop/releases/download/release-3.7.2/GitHubDesktop-3.7.2-x64-full.nupkg) · [校验清单](https://github.com/desktop/desktop/releases/download/release-3.7.2/GitHub.Desktop-3.7.2-checksums.txt) | `ff87fc5b1945344213a47ca76a0321a61ae7e0c29222ee95ee9a3978bf105e31` |
| [4.0.0](https://github.com/desktop/desktop/releases/tag/release-4.0.0) | 2026-12-11 10:19:03 | [完整包](https://github.com/desktop/desktop/releases/download/release-4.0.0/GitHubDesktop-4.0.0-x64-full.nupkg) · [校验清单](https://github.com/desktop/desktop/releases/download/release-4.0.0/GitHub.Desktop-4.0.0-checksums.txt) | `7b75cb617900cc0a825db979947736d58a5273f39bac5739c74b8fbfd94dc47d` |
| [4.0.1](https://github.com/desktop/desktop/releases/tag/release-4.0.1) | 2026-12-17 09:22:05 | [完整包](https://github.com/desktop/desktop/releases/download/release-4.0.1/GitHubDesktop-4.0.1-x64-full.nupkg) · [校验清单](https://github.com/desktop/desktop/releases/download/release-4.0.1/GitHub.Desktop-4.0.1-checksums.txt) | `358b7fd6fbb3733996b0bddf96e54b42e4bacc9d21d9de31dd8afa1851d660b3` |

## 预发布版

区间内另有 9 个公开测试版，单独列出，不计入正式版字典。官方仅发布了 3.6.12 和 3.7.3 的测试版，没有同号正式版。

- 3.6.11 [beta1](https://github.com/desktop/desktop/releases/tag/release-3.6.11-beta1)
- 3.6.12 [beta1](https://github.com/desktop/desktop/releases/tag/release-3.6.12-beta1)、[beta2](https://github.com/desktop/desktop/releases/tag/release-3.6.12-beta2)
- 3.7.1 [beta1](https://github.com/desktop/desktop/releases/tag/release-3.7.1-beta1)、[beta2](https://github.com/desktop/desktop/releases/tag/release-3.7.1-beta2)
- 3.7.2 [beta1](https://github.com/desktop/desktop/releases/tag/release-3.7.2-beta1)、[beta2](https://github.com/desktop/desktop/releases/tag/release-3.7.2-beta2)
- 3.7.3 [beta1](https://github.com/desktop/desktop/releases/tag/release-3.7.3-beta1)、[beta2](https://github.com/desktop/desktop/releases/tag/release-3.7.3-beta2)

## 本机 4.0.1 底包核验

本机可执行文件与应用的 `package.json` 均标明 4.0.1，可执行文件为 x64，GitHub, Inc. 数字签名验证通过。先按上表校验官方完整包，再将包内 `lib/net45/resources/app/` 与安装目录的 `resources/app/` 逐文件比对。9 个 JavaScript 文件、9 个源码映射、3 份第三方许可及 `package.json` 共 **22 个文件逐字节一致**，其中本次汉化使用的四个脚本是 `main.js`、`renderer.js`、`crash.js` 和 `429.js`。

原版和译版脚本的散列及验证记录见 [4.0.1 字典来源清单](../dictionaries/4.0.1/provenance.json)。
