# M9 性能、可靠性与发布

| 项目 | 内容 |
| --- | --- |
| 状态 | 进行中（设置/性能/可靠性/可访问性/文档完成；Windows 11 amd64 门禁与人工 GUI 验收通过；Debian 13 便携包曾构建与解压冒烟、发布说明/升级回滚已补；正式支持 Windows 11 amd64 与 Debian 13 amd64；版本号/CHANGELOG/tag、同 commit 双平台包、干净环境与可访问性验收按收尾推进） |
| 阶段 | v1.0 |
| 依赖 | M8.5、W2、W5（WYSIWYG 目标版本由 M5.5 决定） |
| 验收方式 | Windows 11 amd64 与 Debian 13 amd64 双平台基准 + 干净环境安装 + 发布检查表 |
| 关联决策 | G6 发布平台/安装包、ADR-0005（WYSIWYG 主目标）、ADR-0017（支持平台） |

> **范围提示（2026-11-02）**：WYSIWYG 已提升为主要目标，但其目标版本和 v1.0 切片需在 M5.5 决策后重新基线化；本路标不假设发布时仍是“源码 + 预览”形态。M6 源码高亮已取消，不再作为 M9 的前置。**范围追加（2026-12-09）**：项目所有者要求 Wysiwyg 支持脚注、引用式链接定义行与原始 HTML，并确认 HTML 按文本处理、脚注定义原地渲染且前缀与正文可编辑、目标版本 v1.0。新增 [W5](W5-footnotes-html-text.md)（[ADR-0018](../decisions/ADR-0018-footnotes-and-html-as-text.md)）作为 v1.0 前置：版本号/tag、同 commit 双平台产物与人工 GUI 验收在 W5 验收通过后重跑；现有 Windows 11 amd64 / Debian 13 amd64 结论不再代表最终发布形态。**W2 前置（2026-11-06）**：项目所有者确认“Wysiwyg 自动换行”为 v1.0 必须项，新增 [W2](../history/delivered.md#w2) 与 ADR-0007；W2 已于 2026-11-22 通过当前平台 GUI/IME 手工验收（无肉眼可见回归，未附截图），并于 2026-11-26 完成 W2-AC7 复测后关闭。2026-11-13 W2 增加局部 CJK 避头尾（闭标点不开始可视行、开标点不结束可视行）；完整 UAX #14 暂缓，迁移条件见 ADR-0007 第 3 节。**UI 变更（2026-11-07）**：M5 分栏预览面板已移除，发布形态为 Wysiwyg/Source 单页；下方与预览相关的性能/验收项保留为历史范围，M9 发布收尾以 W2/字体度量证据为准。非等宽字体会显示可关闭警告；完整比例字体排序列入 `roadmap.md` 后续候选 P5（未排期）。**范围变更（2026-11-06）**：项目所有者要求本轮实现 M9 时**不包含打包与 CI**。因此本轮完成设置/主题/字体、性能、可靠性、可访问性与用户文档；Windows 11 amd64 与 Debian 13 amd64 打包、签名、干净环境安装验收、双平台自动化与 LICENSE/第三方声明决策保留为**发布收尾项**，在恢复打包/CI 工作时继续，不在本轮声明 v1.0 已发布。**打包范围收敛（2026-11-15）**：项目所有者确认许可证为 **GPL-3.0-only**，发布形态只做便携版：Windows x64 ZIP + Linux x64 tar.gz（可选 AppImage）。安装包、代码签名/ 公证与 CI 矩阵仍暂缓；macOS 已按 [ADR-0017](../decisions/ADR-0017-supported-platforms.md) 移出 v1.0。实现与校验见 [ADR-0009](../decisions/ADR-0009-license-and-portable-packages.md) 与 `doc/evidence/release/README.md`：Windows 包已构建、校验并在解压后的独立目录启动验证；Linux 脚本只有语法检查，未在 Linux 环境执行；W2 已于 2026-11-26 关闭（W2-AC7 达标，见 `doc/evidence/README.md#perf`）。

## 1. 目标

把功能完整的应用收敛为可发布的 v1.0：

- 设置与主题可用；
- 大文件/多标签性能达标；
- 可靠性、错误处理、恢复流程经过系统验证；
- 基本可访问性与高 DPI 在 Windows 11 amd64 与 Debian 13 amd64 可用；
- Windows 11 amd64 ZIP 与 Debian 13 amd64 tar.gz 可解压、运行、清理；
- 文档、许可证、第三方声明、发布流程齐全。

## 2. 独立验收边界

- 只依赖：M0–M8.5、W5；
- 不依赖：后续版本；
- 可单独演示：在干净的 Windows 11 amd64 与 Debian 13 amd64 环境分别解压 → 启动 → 打开/编辑/预览/多标签/恢复 → 清理；
- 不验收：roadmap 第 8 节未排期候选的新功能。

## 3. 范围

### 3.1 包含

- 设置文件与最小设置界面；
- 浅色/深色/跟随系统主题；
- 字体、字号、自动换行、预览默认、会话/恢复开关；
- 性能基准与优化；
- 可靠性/模糊/属性测试；
- 键盘可访问性、焦点、缩放、对比度；
- Windows 11 amd64 便携 ZIP（安装包不在当前发布形态）；
- Debian 13 amd64 tar.gz（可选 AppImage）；`.deb` 不在当前范围；
- 双平台自动化验证（CI 或手工/VM）、版本号、变更日志、许可证与第三方声明；
- 用户文档与已知限制。

### 3.2 不包含

- 自动更新器；
- 代码签名证书采购（可选；无签名需说明 SmartScreen 提示）；
- 多窗口/单实例；
- Windows ARM64 / Linux ARM64 官方包（不在支持范围）；
- 插件系统、云同步、协同编辑。

## 4. 已完成的加固

- 设置：版本化 `config.json`、原子保存、非法值/损坏/未来版本降级；语言/主题/字体/换行。
- 主题：浅色/深色/跟随系统；WCAG AA 对比度静态检查。
- 性能：1 MB 输入/软换行、10 MB 打开与内存目标；当前基线见 [`verification.md` 7.2](../verification.md)。
- 可靠性：故障演练、proptest 不变量、panic 日志、恢复/会话降级。
- 可访问性：键盘/Tab 焦点/缩放/对比度检查；Narrator/Orca 随发布收尾。
- 逐项证据见 §7–§8 与 [`doc/evidence/README.md#m9`](../evidence/README.md#m9)。

## 5. 打包与发布

### 5.1 Windows 11 amd64

> 状态：便携 ZIP 由 `scripts/package-windows.ps1` 产出（静态 CRT、GUI 子系统、图标与 `VERSIONINFO`、SHA-256）；安装包不在当前发布形态。当前构建/校验状态见 8.1。

- 便携 ZIP：`chainnote.exe` + 必要资源 + `LICENSE` + 第三方声明 + `README.md`；
- 安装包不在当前发布形态；若恢复，需另立 ADR，保留用户目录安装、开始菜单、卸载不删用户数据、可选 `.md` 关联与签名说明；
- 发布产物附 SHA-256 校验和。

### 5.2 Debian 13 amd64

> 状态：`scripts/package-linux.sh` 产出 tar.gz（可选 AppImage），携带 `.desktop` 与 16–256 px hicolor 图标；2026-11-27 包已验证连续打包一致、解压启动冒烟通过；glibc 硬性要求 2.35+（`GLIBC_2.39` 为弱符号）；AppImage/`.deb` 不在必选范围。fcitx5 输入桥接见 known-limitations 第 6 节。

- 主发布包为 Debian 13 x86_64（amd64）tar.gz；AppImage 为可选增强，不阻塞发布；`.deb` 不在当前范围；
- 提供 `.desktop` 文件、图标、可选 `.md` MIME 关联；
- glibc 基线 2.35+；2026-11-27 的 Debian 13 产物硬性要求 2.35+，`GLIBC_2.39` 仅为可选弱符号；Ubuntu/其他发行版不在支持范围，不再做 GUI 或加载器验收；
- 不要求 root/管理员权限；AppImage 需要可执行权限；
- 无代码签名机制；发布产物附 SHA-256 校验和；
- 文档说明 tar.gz 解压运行与可选 AppImage 的桌面集成/依赖限制。

### 5.3 许可证合规

> 决策（2026-11-15）：项目采用 **GPL-3.0-only**，Slint 按其 GPLv3 分支使用，不采购商业许可；`LICENSE`、`Cargo.toml` 的 `license` 字段、`VERSIONINFO` 与 `THIRD_PARTY_NOTICES.md` 已一致落地，详见 [ADR-0009](../decisions/ADR-0009-license-and-portable-packages.md)。

- **Slint 采用 GPLv3/商业双许可证（以锁定版本的 LICENSE 为准）**；发布前必须明确本项目许可证：
  - 若项目开源且与 GPLv3 兼容，按 GPLv3 发布并满足源码提供义务；
  - 若计划闭源分发，必须取得 Slint 商业许可证；
- 审计所有依赖许可证（`cargo-license`/`cargo-deny`），生成第三方声明；
- 仓库包含 `LICENSE`、`THIRD_PARTY_NOTICES`；
- 未完成许可证决策不得发布。

### 5.4 双平台自动化验证

- CI 门禁已于 2026-12-15 通过 GitHub Actions 恢复：`.github/workflows/release.yml` 仅 `v*` tag 触发，`check-tag` job 先校验 tag 与 `Cargo.toml` 版本，再由 Windows（`windows-latest`）与 Debian 13 容器（`debian:13`）的打包脚本执行 `scripts/check.ps1`/`scripts/check.sh`（fmt、clippy、test、release build）并缓存 Cargo 依赖，最后打包、合并校验和并创建 GitHub Release；`.github/workflows/sync-from-gitee.yml` 每天从 Gitee 同步分支与 tag（含删除清理，GitHub 默认分支受保护；`SYNC_TOKEN` 需 Contents 与 Workflows: Read and write）；普通 push 与 PR 不构建；
- 首次实跑通过后把日志归档到 `doc/evidence/` 作为 M9-AC11 证据；真实 GUI/IME 验收仍由手工检查表覆盖，GitHub Windows runner 为 Windows Server x64。

## 6. 文档

README、用户指南、已知限制、发布说明/升级回滚、证据索引与第三方声明已交付；状态与入口以 `doc/roadmap.md`、`doc/README.md` 为准。

## 7. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| M9-AC1 | 设置文件/设置界面/非法值回退正确（Windows 11 与 Debian 13 路径） | 单元 + 手工 |
| M9-AC2 | 浅色/深色/跟随系统主题在双平台可用，重启保留 | 手工 + 人工验收 |
| M9-AC3 | 字体/字号/换行设置生效且不破坏光标/滚动；Wysiwyg 软换行见 W2（双平台） | 手工 |
| M9-AC4 | `verification.md` 7.1/7.2 的性能目标在双平台达标，或逐平台记录例外 | 基准报告 |
| M9-AC5 | 属性/模糊测试覆盖核心不变量，无 panic | 测试输出 |
| M9-AC6 | 恢复/保存/会话故障演练在双平台通过 | 手工 + 日志 |
| M9-AC7 | Windows 11 Narrator 冒烟；Debian 13 Orca 可用时冒烟（否则记录限制）；键盘/缩放/对比度通过 | 检查表 + 人工验收 |
| M9-AC8 | 干净 Windows 11 amd64 与 Debian 13 amd64 环境解压、启动、清理成功 | 手工检查表 |
| M9-AC9 | Windows 11 amd64 ZIP 与 Debian 13 amd64 tar.gz 均可运行；可选 AppImage 若产出也需可运行，校验和正确 | 手工 + 哈希 |
| M9-AC10 | 许可证/第三方声明/双平台用户文档齐全 | 文档审查 |
| M9-AC11 | 双平台自动化验证通过（CI 或手工/VM），无 P0/P1 未解决缺陷 | 验证日志 + 缺陷列表 |
| M9-AC12 | 发布检查表全部完成 | 发布记录 |
| M9-AC13 | 双平台系统拦截提示（Windows SmartScreen/可选 AppImage 权限）已实测并写入文档 | 手工 + 文档 |

## 8. 发布检查表

- [ ] 版本号更新（Cargo.toml、exe `VERSIONINFO` 与包名一致；应用没有关于对话框）；
- [ ] `CHANGELOG.md` 完成；
- [x] `LICENSE`、`THIRD_PARTY_NOTICES` 完成且与 Slint 许可决策一致；
- [x] 全部自动化测试/质量门禁通过（Debian 13 2026-11-27）；
- [ ] GitHub Actions 双平台门禁实跑通过并归档运行日志（M9-AC11）；
- [x] 性能与内存基准报告归档（口径见 `verification.md` 7.1）；
- [ ] 干净 Windows 11 amd64 环境解压/启动/清理测试；
- [ ] 干净 Debian 13 amd64 环境 tar.gz 运行/清理测试；可选 AppImage 首次运行测试；
- [ ] 双平台便携包在无开发环境机器运行；
- [ ] 恢复/崩溃演练在双平台通过；
- [ ] 双平台可访问性冒烟；
- [x] 用户文档/已知限制/隐私说明/平台安装说明；
- [ ] 双平台便携包的 SHA-256；
- [x] 发布说明与升级/回滚说明（按平台）；
- [ ] 标记 Git tag 并归档产物。

### 8.1 收尾进度（2026-12-11 更新）

| 检查项 | 状态 | 说明 |
| --- | --- | --- |
| 支持范围 | 已收窄 | 正式支持仅 Windows 11 amd64 与 Debian 13 amd64 / KDE Wayland（ADR-0017）；macOS、Windows 10、Ubuntu/其他 Linux、Debian 12、glibc < 2.35、非 x86_64 不支持；矩阵见 `doc/README.md` 3.5 |
| 质量门禁 | 完成 | Debian 13 运行 `bash scripts/check.sh`：46 套件 789 passed / 0 failed / 19 ignored，fmt/clippy/release/large_file 均通过；日志见 `doc/evidence/release/README.md`。Windows 11 amd64 于 2026-12-03 运行 `scripts/check.ps1`：48 套件 884 passed / 0 failed / 19 ignored，fmt/clippy/release/large_file 与 PowerShell 语法检查通过；证据见 `doc/evidence/README.md#windows-review` |
| 性能/内存报告 | 完成 | M9、W2/PERF-phase4 证据已归档；1 MB 软换行 p95 43.10 ms、10 MB 打开 643.6 ms；Windows 11 amd64 未复测（性能证据沿用 Debian 13 记录） |
| 许可证/第三方声明 | 完成 | GPL-3.0-only、`LICENSE`、`THIRD_PARTY_NOTICES.md`；`cargo-deny` 尚未接入 CI，单独跟踪 |
| Windows 11 人工 GUI 验收 | 完成 | 2026-12-07 项目所有者完成人工 GUI 验收并通过（无截图）：2026-12-03 UI 探针目视确认 + 2026-12-01～12-06 UI follow-up；Debian 13 复跑仍待发布收尾 |
| Debian 13 便携包 | 部分完成 | 2026-11-27 从当前工作树（提交 `928831f`）重建，连续打包 SHA-256 一致（见证据日志），解压启动冒烟通过；该 tar.gz 当前不在 `dist/`，发布前需与 Windows 包一起从同一 release commit 重建；Debian 13 产物硬性要求 glibc 2.35+（2.39 为弱符号）；Ubuntu/其他发行版不在支持范围 |
| 发布说明/升级回滚 | 部分完成 | `doc/release.md` 第 7、8 节与 README 升级/回滚入口已就绪；第 7 节仍停在 2026-11-27 口径，需合并之后的 `[Unreleased]` 并校正产物状态后才算定稿 |
| Windows 11 便携包 | 部分完成 | `dist/` 现有 ZIP 为 2026-12-11 工作树（含未提交改动）构建，按 `packaging/docs.txt` 精简文档，哈希见 `dist/SHA256SUMS.txt`；2026-11-15 历史构建与 2026-12-03 门禁/UI 复核见证据；发布前需从同一 release commit 重建并复核 SHA-256 |
| macOS/其他平台 | 不支持 | 按 ADR-0017 移出 v1.0，不产出发布包 |
| 安装包/签名 | 暂缓 | 不在当前发布形态；Windows SmartScreen（带 MOTW）与可选 AppImage 权限提示未实测（M9-AC13） |
| GitHub Actions 双平台门禁 | 部分完成 | `.github/workflows/release.yml` 仅 `v*` tag 触发（`check-tag` 校验版本后先门禁再双平台打包发布），`sync-from-gitee.yml` 定时从 Gitee 同步（`SYNC_TOKEN` 需 Contents+Workflows）；待首次实跑通过并归档日志（M9-AC11） |
| 双平台干净环境 | 未完成 | Windows 11 amd64 与 Debian 13 amd64 的干净环境解压/运行/清理验收未做（M9-AC8） |
| 版本号/CHANGELOG/Git tag | 未完成 | 0.1.0 保持未发布；打 tag 前合并 `[Unreleased]` 并重建双平台包；`dist/` 的 Windows 包来自未提交工作树，Debian 包不在 `dist/` |

## 9. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| Slint 许可证与项目分发方式冲突 | 发布前明确开源/商业许可；必要时购买商业许可证；不绕过 |
| 10 MB/多标签/大文档内存不达标 | 提前基准；视口化 + 预览虚拟化 + 去重；按 `verification.md` 7.1 记录；必要时调整目标并取得确认 |
| 可访问性能力受 Slint 限制 | 做能力范围内的键盘/对比度/缩放；明确限制，不虚假声明 |
| 双平台打包/签名 | 发布包无法启动或被系统拦截；先发便携包（Windows 11 amd64 ZIP、Debian 13 amd64 tar.gz）；安装包按平台逐步补齐；签名可选并文档说明 |
| Debian glibc/AppImage 依赖 | Debian 13 以外的系统无法运行或不被支持；以 Debian 13 为唯一支持基线；AppImage 仅作可选增强；不承诺 Ubuntu/其他发行版 |
| 恢复文件泄露正文 | 用户目录、权限、清理、隐私说明；不写日志 |
| 磁盘满/权限错误损坏文件 | M1 原子写 + M9 故障演练；保留原文件 |
| 双平台环境差异 | 锁定依赖；GitHub Actions 门禁（2026-12-15 恢复）与发布前干净环境/VM 验收；真实 GUI/IME 仍人工验收 |
| 支持平台功能缺口 | 开发期 Debian 13 + M9 双平台完整验收；双平台构建须在 M9 前补齐；不允许“Windows 通过即发布” |
| 发布前范围膨胀 | 冻结 v1.0 功能；新需求进入 roadmap 第 8 节未排期候选 |

## 10. v1.0 之后（不在本路标）

- 自动更新器；
- 单实例/文件关联转发；
- Windows ARM64 / Linux ARM64 官方包（不在支持范围）；
- 本地图片自然尺寸/行内图片、滚动同步、脚注/数学；
- 源码语法高亮实验（roadmap P4）；
- 插件/主题市场；
- 代码签名与安装包。
