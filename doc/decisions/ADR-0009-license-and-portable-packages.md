# ADR-0009：许可证与便携版分发

| 项目 | 内容 |
| --- | --- |
| 状态 | 已接受 |
| 日期 | 2026-11-15 |
| 决策门 | G6 发布平台/安装包 |
| 关联 | M9 性能、可靠性与发布；M9 §5 打包与发布 |

> **2026-12-17 更新**：发布平台已按 ADR-0017 收窄为 Windows 11 amd64 与 Debian 13 amd64；打包与 tag CI 已于 2026-12-15 恢复，Debian 13 便携包已于 2026-11-27 构建并通过归档自检，发布流程以 `doc/release.md` 与 `.github/workflows/` 为准；下文保留 2026-11-15 的决策原文。

## 1. 背景

M9 的发布收尾项要求先确认许可证，再产出发布包（`M9-release-hardening.md` §5.3）。Slint 采用 **GPLv3 / 商业许可双授权**（`slint 1.18.1` 的清单为 `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`），因此“能不能分发二进制”取决于本项目自身的许可证选择，而不是打包脚本。

同时，2026-11-06 的范围变更把打包/CI 暂缓，三平台安装包、签名/公证都没有落地。项目所有者 2026-11-15 明确：**许可证走 GPLv3；只做 Windows 与 Linux 的便携版**。

## 2. 决策

1. **许可证**：项目以 `GPL-3.0-only` 发布。
   - `LICENSE` 采用 GPLv3 原始文本，`Cargo.toml` 增加 `license = "GPL-3.0-only"`；
   - Slint 按其 GPLv3 分支使用，不采购商业许可；
   - 选择 `only` 而不是 `or-later`：Slint 是 `GPL-3.0-only`，组合作品的许可集合由更严格一方决定，声明 `-only` 可以避免“下游可升级到 GPLv4”的误解；
   - 二进制分发必须同时提供对应源码，并保留 `THIRD_PARTY_NOTICES.md`。
2. **发布形态**：只产出便携包。
   - Windows x64：`ChainNote-<version>-win-x64.zip`（解压即用）；
   - Linux x64：`ChainNote-<version>-linux-x86_64.tar.gz`，`appimagetool` 可用时额外产出 `.AppImage`；
   - 每个包都附 `SHA256SUMS.txt`，包内包含 `chainnote(.exe)`、`README.md`、`LICENSE`、`CHANGELOG.md`、`THIRD_PARTY_NOTICES.md`。
3. **Windows 二进制属性**：
   - 静态 MSVC CRT（`-C target-feature=+crt-static`），干净系统无需 VC++ 运行库；
   - GUI 子系统（release 不弹控制台窗口）；
   - 窗口/任务栏图标按 DPI 从 exe 的多尺寸图标资源加载（`app::platform::window_icon`：`LoadImageW` + `WM_SETICON` 的 `ICON_SMALL`/`ICON_SMALL2`/`ICON_BIG`），避免 winit 只交一张位图后被系统重采样；
   - 图标与 `VERSIONINFO`（产品名、版本、GPLv3 声明）由 `build.rs` 通过 Windows SDK `rc.exe` 嵌入；缺少 `rc.exe` 时降级为无资源并给出 Cargo 警告，打包脚本把这种降级视为错误。
4. **图标来源**：`ui/icon.svg`（墨竹卷轴 + 朱红绳结/流苏 + 笔触圆环，透明背景）是唯一图标源，**原样使用**：`scripts/gen-icon.ps1` 只读取它并用本机 Chromium（Chrome/Edge）无头渲染，按目标尺寸生成 `packaging/windows/chainnote.ico`（exe 资源，供资源管理器/任务栏使用）与 `ui/icon.png`（由 `ui/app-window.slint` 的 `Window.icon` 嵌入，驱动标题栏与任务栏图标，Linux 包内也使用该 PNG），脚本不修改、不简化、不重绘源文件；生成物提交到仓库，正常构建不依赖浏览器或渲染工具。
5. **明确不做**：安装程序/文件关联/代码签名、macOS 包与公证、自动更新、CI 矩阵。这些仍是 M9 的发布收尾候选，恢复时需要新的范围确认。

## 3. 后果

- 分发门槛从“技术问题”变成“合规问题”：任何二进制发布都要附源码（Git tag + 归档），并且不可宣称“闭源分发”；
- 静态 CRT 让 Windows 包真正便携，代价是二进制略大（约 24.5 MB，ZIP 后约 9.2 MB）；
- `build.rs` 引入对 Windows SDK 的可选依赖：没有 SDK 的机器仍能构建（无图标），但正式打包只在具备 SDK 的环境进行；
- `THIRD_PARTY_NOTICES.md` 由脚本生成（478 个 crate，覆盖 Windows/Linux x64 构建输入），依赖升级后必须重新生成；
- Linux 包尚未在 Linux 环境构建/运行验证，只有脚本与 `bash -n` 语法检查，验收状态在 M9-AC9 中保持“部分完成”。

## 4. 被否决的替代方案

| 方案 | 否决原因 |
| --- | --- |
| 采购 Slint 商业许可后闭源分发 | 项目所有者明确选择 GPLv3；商业许可成本与维护无关收益 |
| 只发源码、不发二进制 | 便携版是可演示、可分发的产品形态；源码分发无法验证打包链路 |
| 先做 Windows 安装包（Inno Setup/WiX） | 安装包涉及卸载、文件关联、SmartScreen 与签名；便携 ZIP 已能覆盖试用/内测 |
| 三平台同时发（含 macOS `.dmg`） | 无 macOS 环境、未公证；`Gatekeeper` 流程无法实测，假验收风险高 |
| 动态 MSVC CRT + 附带 VC++ 运行库 | 需要额外安装步骤，破坏“解压即用” |

## 5. 重新评估条件

- 需要闭源分发 → 先购买 Slint 商业许可，并重新选择项目许可证；
- 需要 macOS 发布 → 补 `Info.plist`/Universal 构建、公证与干净环境验收；
- 恢复 CI → 复用 `scripts/check.ps1`、`scripts/package-windows.ps1`、`scripts/package-linux.sh`，三平台矩阵与发布工作流按 M9 §5.4 重建；
- 依赖新增/升级 → 重新运行 `scripts/gen-notices.ps1` 并更新声明。
