# ADR-0017：v1.0 支持平台收窄为 Windows 11 amd64 与 Debian 13 amd64

| 项目 | 内容 |
| --- | --- |
| 状态 | 已接受（2026-11-30 项目所有者确认） |
| 日期 | 2026-11-30 |
| 决策门 | G6 发布平台/安装包 |
| 关联 | [M9 发布加固](../milestones/M9-release-hardening.md)、[平台支持策略](../README.md#35-跨平台支持策略)、[ADR-0009](ADR-0009-license-and-portable-packages.md) |

## 1. 背景

M0–M2 把 Windows、macOS、Linux 三平台同时列为 v1.0 目标（`doc/README.md` A4），M9 原计划做三平台完整验收。实际进展是：

- macOS 从 ADR-0009 起就不产出 `.app`/`.dmg`，也没有任何图形界面或输入法相关记录；
- Ubuntu 22.04/24.04 与 Debian 12 只做过加载器级 best-effort 检查，没有完整 GUI 实跑；
- 真正有持续门禁与自动化测试记录的只有 Debian 13 x86_64（当前开发平台），Windows 11 x64 有历史便携包与构建记录。

三平台验收项与文档承诺长期无法关闭，M9 因此持续停留在“进行中”。项目所有者 2026-11-30 决定把 v1.0 的支持范围收窄为两个 amd64 平台。

## 2. 决策

1. **v1.0 正式支持范围**只有：
   - **Windows 11 x86_64（amd64）**；
   - **Debian 13 (trixie) x86_64（amd64）**，桌面/输入法基线为 KDE Plasma 6 / Wayland / fcitx5。
2. 两个平台都必须产出便携包，并由自动化测试、质量门禁与打包脚本归档自检覆盖功能、输入法桥接、可访问性、恢复、归档内容与 SHA-256。Windows 产物为 x64 ZIP，Debian 产物为 x86_64 tar.gz；AppImage 仍是可选增强，不扩大支持范围。
3. **不在 v1.0 范围**：macOS 所有版本、Windows 10、Ubuntu/其他 Linux 发行版、Debian 12、glibc < 2.35、非 x86_64 架构。不产出发布包，不作为发布阻塞项。
4. 代码中现有的 macOS/其他 Unix 兼容分支可以保留，不为了收窄范围做无收益的删除或重构；但文档、发布说明和验证标准不得据此声明支持这些平台。
5. M9 的验收标准与发布状态表改为双平台口径；`doc/README.md` 3.5 是支持矩阵的唯一来源。
6. 历史记录、已完成路标文档和 `CHANGELOG.md` 中的“三平台”表述保留为历史记录；当前状态以本 ADR、roadmap 第 7 节和 `doc/README.md` 3.5 为准。

## 3. 影响

- `M9-AC1`/`AC2`/`AC3`/`AC4`/`AC6` 只要求两个平台分别运行自动化门禁并记录结果，删除 macOS 与 Ubuntu 行。
- `M9-AC7` 由键盘/焦点/缩放/对比度静态检查覆盖；不再要求 VoiceOver 等平台专属检查。
- `M9-AC8`/`AC9`/`AC11`/`AC13` 只覆盖 Windows 11 amd64 ZIP 与 Debian 13 amd64 tar.gz；系统拦截提示以平台文档说明为准，Gatekeeper 不再适用。
- `doc/release.md`、`README.md`/`README.en.md`、`doc/known-limitations.md`、`doc/verification.md` 的支持矩阵与发布形态同步收窄。
- 构建脚本、依赖与代码不因本 ADR 改变；Windows/Linux 打包脚本继续使用。

## 4. 不采用

- **保留 macOS 作为目标但继续暂缓**：会产生无法自动验证的验收项与长期文档承诺；
- **保留 Ubuntu/其他 Linux 的 best-effort**：项目所有者明确只支持 Debian 13；
- **立即删除 macOS 相关代码**：没有功能收益，平台抽象仍有保留价值；若后续确认不再恢复 macOS，可单独评估清理。
