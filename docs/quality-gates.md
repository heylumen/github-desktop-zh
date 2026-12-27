# 质量门禁（开发者 + 用户视角）

自动测试和构建验证统一由 [GitHub Actions](../.github/workflows/ci.yml) 执行。日常本地打包使用 `gui/build.bat`，不触发测试。

## 1. 分层

| 层级 | 何时 | 目标 |
|---|---|---|
| L0 本地 | 按需 | 准备依赖和打包 |
| L1 PR/推送 | main、codex/**、PR 或手动触发 | 代码、状态、文档、构建、打包冒烟 |
| L2 发布 | tag/Release | 清洁工作树、tag、哈希、发布元数据 |
| L3 人工 | 发版前/夜间 | 真实客户端、Win10/Win11、高对比度、Snap |

## 2. 线上运行方式

1. 推送到 `main` 或 `codex/**` 分支、提交拉取请求，或在 Actions 中手动运行 **ci**。
2. Windows 运行器校验字典、源码和界面规范。按锁定散列缓存官方 Windows x64 完整包，缺失时下载并验证。使用 Acorn 8.15.0 核对 3.6.10 的两个历史脚本以及后续六版的全部脚本与来源清单。
3. 在线运行全部测试与截图回归，通过后构建 EXE，校验归档、HTTPS 插件、头像解码及无头自检。下载构建产物可查看 EXE、SHA256SUMS、构建信息和许可证。
4. 推送版本标签时，[发布工作流](../.github/workflows/release-gate.yml) 复用同一套检查，另行校验标签、工作树和产物散列。流程不创建 GitHub Release。

## 3. 当前覆盖

- 单一事实源：`gui/product_meta.py` → spec/build_release/verify_archive/app。
- 版本选择器状态：0/1/2/3/4 个版本、chips/combo、busy（`test_app_main.py`）。
- 覆盖率：`coverage` 总覆盖率门禁 68%（`gui/cli.py` 子进程路径暂未计入）。
- 截图：`tests/visual/baseline/` 4 张（light/dark × 首页/About），像素差异阈值 2%。
- 贡献者目录使用离线模拟验证刷新、分页、头像、失败重试与断网回退，不依赖线上名单。
- 打包态：四页、About、版本选择器、窗口 chrome（`--self-test` + `smoke_exe`）。
- 属性/方法：`check_self_methods.py`，防止 `self._missing()`。
- 对比度：`check_contrast.py`，11–13px 可读文字低于 4.5:1 失败。
- 类型/死代码：`pyright` 当前 0 errors；`ruff check` 当前 0 errors（F401/F841/F821/F811）。
- 发布：`.github/workflows/release-gate.yml` + `check_release.py`。

## 4. 开发者视角检查

- 改 UI：同时看 light/dark、2/4 个版本、busy、0 版本、最小窗口。
- 改版本：更新 `product_meta`，跑 consistency；不要手改多处。
- 改文案：不要写“一键/极速”，状态要具体；About 区分“内置”和“仓库来源”。
- 改 QSS：跑 contrast；`#9ca3af`（浅色）/`#6b7280`（深色）只用于禁用。
- 删功能：搜残留关键词并删除模块/QSS/截图/文档，跑 self-method/死代码检查。
- 发布：只在 tag + clean + gate 通过后上传；Release 资产为 EXE、SHA256SUMS 与选定的官方客户端安装包。

## 5. 用户视角检查

- 首次启动：无崩溃；无版本 / 1 版 / 2 版 / 多版都能看到合理选择器。
- 选路径：官方/便携/无效/长路径都有明确反馈。
- 应用/还原：busy 时控件禁用，成功/失败文案具体，失败有日志路径。
- 切换主题：light/dark/high contrast 文字可读，无颜色/表面回退。
- 关闭/退出：Copilot 未保存、后台任务未完成有确认，不静默丢数据。
- 窗口：标题栏拖动、双击最大化、边缘缩放、最小尺寸不压扁内容。

## 6. 未自动化的边界

- 真实 GitHub Desktop 汉化 → 启动 → 还原（需要安装环境，L3 人工）。
- Win11 Snap/Alt+Space/多屏/高 DPI（L3）。
- 代码签名、SBOM、依赖漏洞（P2）。
- 视觉风格主观评审（ADR/人工）。
