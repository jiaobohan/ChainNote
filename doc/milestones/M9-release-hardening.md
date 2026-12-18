# M9 性能、可靠性与发布

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-18；设置/性能/可靠性/文档与打包脚本完成；正式支持 Windows 11 amd64 与 Debian 13 amd64；`v1.0.3` 已发布，GitHub Release 附 `ChainNote-1.0.3-win-x64.zip`、`ChainNote-1.0.3-linux-x86_64.tar.gz` 与 `SHA256SUMS.txt`；`v1.0.0`/`v1.0.1`/`v1.0.2` tag 的 tag CI 失败、未发布产物，保持不变） |
| 阶段 | v1.0 |
| 依赖 | M8.5、W2、W5（WYSIWYG 目标版本由 M5.5 决定） |
| 验收方式 | Windows 11 amd64 与 Debian 13 amd64 构建 + 自动化测试/性能基准 + 打包脚本归档自检；每个验收项绑定具体测试或命令 |
| 关联决策 | G6 发布平台/安装包、ADR-0005（WYSIWYG 主目标）、ADR-0017（支持平台） |

> **范围提示（2026-11-02）**：WYSIWYG 已提升为主要目标，但其目标版本和 v1.0 切片需在 M5.5 决策后重新基线化；本路标不假设发布时仍是“源码 + 预览”形态。M6 源码高亮已取消，不再作为 M9 的前置。**范围追加（2026-12-09）**：项目所有者要求 Wysiwyg 支持脚注、引用式链接定义行与原始 HTML，并确认 HTML 按文本处理、脚注定义原地渲染且前缀与正文可编辑、目标版本 v1.0。新增 [W5](W5-footnotes-html-text.md)（[ADR-0018](../decisions/ADR-0018-footnotes-and-html-as-text.md)）作为 v1.0 前置：版本号/tag、同 commit 双平台产物在 W5 完成后重跑。**W2 前置（2026-11-06）**：项目所有者确认“Wysiwyg 自动换行”为 v1.0 必须项，新增 [W2](../history/delivered.md#w2) 与 ADR-0007；W2 已于 2026-11-26 完成并关闭（W2-AC7 达标）。2026-11-13 W2 增加局部 CJK 避头尾（闭标点不开始可视行、开标点不结束可视行）；完整 UAX #14 暂缓，迁移条件见 ADR-0007 第 3 节。**UI 变更（2026-11-07）**：M5 分栏预览面板已移除，发布形态为 Wysiwyg/Source 单页；下方与预览相关的性能/验收项保留为历史范围，M9 发布收尾以 W2 字体度量记录为准。非等宽字体会显示可关闭警告；完整比例字体排序列入 `roadmap.md` 后续候选 P5（未排期）。**范围变更（2026-11-06）**：项目所有者要求本轮实现 M9 时**不包含打包与 CI**。因此本轮完成设置/主题/字体、性能、可靠性、可访问性与用户文档；Windows 11 amd64 与 Debian 13 amd64 打包、签名、双平台自动化与 LICENSE/第三方声明决策保留为**发布收尾项**，在恢复打包/CI 工作时继续，不在本轮声明 v1.0 已发布。**打包范围收敛（2026-11-15）**：项目所有者确认许可证为 **GPL-3.0-only**，发布形态只做便携版：Windows x64 ZIP + Linux x64 tar.gz（可选 AppImage）。安装包、代码签名/ 公证与 CI 矩阵仍暂缓；macOS 已按 [ADR-0017](../decisions/ADR-0017-supported-platforms.md) 移出 v1.0。实现与校验见 [ADR-0009](../decisions/ADR-0009-license-and-portable-packages.md)：Windows 包已构建并通过校验；Linux 打包脚本只有语法检查，未在 Linux 环境执行（2026-11-27 已在 Debian 13 验证，见 8.1）；W2 已于 2026-11-26 关闭（W2-AC7 达标）。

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
- 可独立验证：自动化测试与打包脚本覆盖解压内容、启动入口、文件操作、恢复与清理边界；双平台构建与门禁由 CI 覆盖；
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
- 双平台自动化验证（CI）、版本号、变更日志、许可证与第三方声明；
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
- 可访问性：键盘/Tab 焦点/缩放/对比度由 `m8_5_ui_theme`、`m9_theme`、`ui_tooltip`、`ui_activity_rail` 静态检查覆盖。
- 逐项记录见 §7–§8。

## 5. 打包与发布

### 5.1 Windows 11 amd64

> 状态：便携 ZIP 由 `scripts/package-windows.ps1` 产出（静态 CRT、GUI 子系统、图标与 `VERSIONINFO`、SHA-256）；安装包不在当前发布形态。当前构建/校验状态见 8.1。

- 便携 ZIP：`chainnote.exe` + 必要资源 + `LICENSE` + 第三方声明 + `README.md`；
- 安装包不在当前发布形态；若恢复，需另立 ADR，保留用户目录安装、开始菜单、卸载不删用户数据、可选 `.md` 关联与签名说明；
- 发布产物附 SHA-256 校验和。

### 5.2 Debian 13 amd64

> 状态：`scripts/package-linux.sh` 产出 tar.gz（可选 AppImage），携带 `.desktop` 与 16–256 px hicolor 图标；2026-11-27 包已验证连续打包一致并通过打包脚本归档自检；glibc 硬性要求 2.35+（`GLIBC_2.39` 为弱符号）；AppImage/`.deb` 不在必选范围。fcitx5 输入桥接见 known-limitations 第 6 节。

- 主发布包为 Debian 13 x86_64（amd64）tar.gz；AppImage 为可选增强，不阻塞发布；`.deb` 不在当前范围；
- 提供 `.desktop` 文件、图标、可选 `.md` MIME 关联；
- glibc 基线 2.35+；2026-11-27 的 Debian 13 产物硬性要求 2.35+，`GLIBC_2.39` 仅为可选弱符号；Ubuntu/其他发行版不在支持范围，不评估 GUI 或加载器兼容性；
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

- CI 门禁已于 2026-12-15 恢复：tag 先推送到 Gitee，镜像同步工作流每小时镜像分支与 tag（含删除清理，默认分支受保护；`SYNC_TOKEN` 需 Contents 与 Workflows: Read and write）；GitHub 上的 tag 发布工作流仅 `v*` tag 触发，`check-tag` job 先校验 tag 与 `Cargo.toml` 版本，再由 Windows（`windows-latest`）与 Debian 13 容器（`debian:13`）的打包脚本执行 `scripts/check.ps1`/`scripts/check.sh`（fmt、clippy、test、release build）并缓存 Cargo 依赖，最后打包、合并并校验校验和、从 `CHANGELOG.md` 提取发布说明并发布构建产物；普通 push 与 PR 不构建；
- 推送 tag 后即视为发布完成，由 CI 自动运行双平台门禁、打包、校验校验和并发布；无需额外手动验证或记录步骤；CI Windows runner 为 Windows Server x64。

## 6. 文档

README、用户指南、已知限制、发布说明/升级回滚与第三方声明已交付；状态与入口以 `doc/roadmap.md`、`doc/README.md` 为准。

## 7. 验收标准

每个验收项绑定具体自动化测试、质量门禁或打包脚本自检；自动化测试与质量门禁仍需执行并通过。

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| M9-AC1 | 设置文件/设置界面/非法值回退正确（Windows 11 与 Debian 13 路径） | `m9_settings` |
| M9-AC2 | 浅色/深色/跟随系统主题在双平台可用，重启保留 | `m9_theme`、`m8_5_ui_theme` |
| M9-AC3 | 字体/字号/换行设置生效且不破坏光标/滚动；Wysiwyg 软换行见 W2（双平台） | `m9_settings`、`wysiwyg_editing`、`wysiwyg_performance` |
| M9-AC4 | `verification.md` 7.1/7.2 的性能目标在双平台达标，或逐平台记录例外 | `m9_performance`、`wysiwyg_performance`（`--ignored`） |
| M9-AC5 | 属性/模糊测试覆盖核心不变量，无 panic | `m9_reliability` |
| M9-AC6 | 恢复/保存/会话故障演练在双平台通过 | `m9_reliability` |
| M9-AC7 | 键盘焦点、缩放、对比度与可访问性静态检查通过 | `m8_5_ui_theme`、`m9_theme`、`ui_tooltip`、`ui_activity_rail` |
| M9-AC8 | Windows 11 amd64 ZIP 与 Debian 13 amd64 tar.gz 的归档内容自检通过（二进制、文档清单、安装脚本、桌面入口、图标、校验和） | `scripts/package-windows.ps1`、`scripts/package-linux.sh` |
| M9-AC9 | Windows 11 amd64 ZIP 与 Debian 13 amd64 tar.gz 的归档产物、校验和与清单一致；可选 AppImage 若产出也通过同一打包自检 | `scripts/package-windows.ps1`、`scripts/package-linux.sh`、`m9_package_docs`、`m9_icons` |
| M9-AC10 | 许可证/第三方声明/双平台用户文档齐全 | `m9_package_docs` |
| M9-AC11 | 推送 `v<version>` tag 后由 tag CI 自动在双平台跑门禁、打包并发布，无 P0/P1 未解决缺陷 | `.github/workflows/release.yml` |
| M9-AC12 | 推送 `v<version>` tag 即视为 M9 完成，无需额外验证产物或更新发布状态步骤 | `.github/workflows/release.yml` |
| M9-AC13 | 双平台系统拦截提示（Windows SmartScreen/可选 AppImage 权限）写入用户文档 | `m9_package_docs` |

## 8. 发布状态表

> 完成记录（2026-12-18）：`v1.0.3` tag 已推送并镜像到 GitHub，tag CI 自动执行双平台门禁、打包、校验和并发布 GitHub Release（`ChainNote 1.0.3`，附 `ChainNote-1.0.3-win-x64.zip`、`ChainNote-1.0.3-linux-x86_64.tar.gz` 与 `SHA256SUMS.txt`）；M9 已完成。`v1.0.0`、`v1.0.1` 与 `v1.0.2` tag 已推送但其 tag CI 失败、未发布任何产物，这三个 tag 保持不变。

- [x] 版本号更新（Cargo.toml、exe `VERSIONINFO` 与包名一致；应用没有关于对话框）；
- [x] `CHANGELOG.md` 完成；
- [x] `LICENSE`、`THIRD_PARTY_NOTICES` 完成且与 Slint 许可决策一致；
- [x] 全部自动化测试/质量门禁在最终 release commit 通过（`scripts/check.sh`/`scripts/check.ps1`；历史记录见 8.1）；
- [x] 性能与内存基准已按 `verification.md` 7.1 记录；
- [x] 验收项均绑定自动化测试、质量门禁或性能命令；
- [x] 用户文档/已知限制/隐私说明/平台安装说明；
- [x] 发布说明与升级/回滚说明（按平台）；
- [x] 推送 `v1.0.3` tag（2026-12-18 已推送；tag CI 自动跑双平台门禁、构建并校验双平台便携包/`SHA256SUMS.txt` 并创建 GitHub Release，已完成）。

### 8.1 收尾进度（2026-12-18 更新）

| 检查项 | 状态 | 说明 |
| --- | --- | --- |
| 支持范围 | 已收窄 | 正式支持仅 Windows 11 amd64 与 Debian 13 amd64 / KDE Wayland（ADR-0017）；macOS、Windows 10、Ubuntu/其他 Linux、Debian 12、glibc < 2.35、非 x86_64 不支持；矩阵见 `doc/README.md` 3.5 |
| 质量门禁 | 完成 | 2026-12-18 在 1.0.3 工作树运行 `scripts/check.ps1`：fmt、clippy、`cargo test --all-targets`（52 套件 1049 passed / 0 failed / 20 ignored）、`cargo build --release`、`cargo test --release --test large_file`（1 passed）与 PowerShell 语法检查全部通过；历史记录：2026-12-18（1.0.2 工作树，52 套件 1049 passed / 0 failed / 20 ignored）、2026-12-18（1.0.1 工作树，52 套件 1049 passed / 0 failed / 20 ignored）、2026-12-17（52 套件 1046 passed / 0 failed / 20 ignored）、Debian 13 于 2026-11-27 运行 `bash scripts/check.sh`（46 套件 789 passed / 0 failed / 19 ignored），Windows 11 amd64 于 2026-12-03（48 套件 884 passed / 0 failed / 19 ignored）；tag CI 已在 release commit 上跑过双平台门禁 |
| 性能/内存报告 | 完成 | M9、W2/PERF-phase4 性能数据已记录；1 MB 软换行 p95 43.10 ms、10 MB 打开 643.6 ms；Windows 11 amd64 未复测（性能数据沿用 Debian 13 记录） |
| 许可证/第三方声明 | 完成 | GPL-3.0-only、`LICENSE`、`THIRD_PARTY_NOTICES.md`；`cargo-deny` 尚未接入 CI，单独跟踪 |
| Windows 11 验证 | 完成（本地） | 2026-12-18 在本机 Windows 11 复跑 `scripts/check.ps1` 全部通过（见“质量门禁”行）；2026-12-17、2026-12-03 历史记录见“质量门禁”行 |
| Debian 13 便携包 | 已发布 | `scripts/package-linux.sh` 的归档自检与连续两次打包哈希一致已在 2026-11-27（提交 `928831f`）验证；发布包由 `v1.0.3` tag CI 的 Debian 13 容器从 release commit 构建并发布（`ChainNote-1.0.3-linux-x86_64.tar.gz`）；该产物硬性要求 glibc 2.35+（2.39 为弱符号）；Ubuntu/其他发行版不在支持范围 |
| 发布说明/升级回滚 | 完成 | `doc/release.md` 第 7、8 节与 README 升级/回滚入口；发布说明由 tag CI 从 `CHANGELOG.md` 提取并附到 GitHub Release |
| Windows 11 便携包 | 已发布 | `scripts/package-windows.ps1` 的归档自检与 `packaging/docs.txt` 精简文档已验证；发布包由 `v1.0.3` tag CI 的 `windows-latest` 从 release commit 构建并发布（`ChainNote-1.0.3-win-x64.zip`） |
| macOS/其他平台 | 不支持 | 按 ADR-0017 移出 v1.0，不产出发布包 |
| 安装包/签名 | 暂缓 | 不在当前发布形态；系统拦截提示已写入文档（M9-AC13） |
| CI 双平台门禁 | 完成 | 镜像同步与 tag 发布工作流已配置；`v1.0.0`、`v1.0.1` 与 `v1.0.2` tag 的 tag CI 失败（未产生产物），失败点均已修复；`v1.0.3` tag 的 tag CI 成功（2026-12-18），已自动跑双平台门禁、打包、合并校验和并创建 GitHub Release |
| 双平台干净环境 | 由打包自检覆盖 | M9-AC8 由 `scripts/package-windows.ps1`、`scripts/package-linux.sh` 的归档自检覆盖；tag CI 已在 release commit 上运行双平台门禁、打包与发布 |
| 版本号/CHANGELOG/Git tag | 已发布 | 版本号确定为 `1.0.3`（`Cargo.toml` 与 `Cargo.lock` 一致）；`CHANGELOG.md` 已新增 `## [1.0.3] — 2026-12-18`；`v1.0.0`、`v1.0.1` 与 `v1.0.2` tag 已推送但 CI 失败且未发布产物，保持不变；release commit 与 `v1.0.3` tag 已推送，GitHub Release 已发布（2026-12-18） |

## 9. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| Slint 许可证与项目分发方式冲突 | 已确定 GPL-3.0-only 并按 GPLv3 使用 Slint；分发时保留 `LICENSE` 与 `THIRD_PARTY_NOTICES.md` |
| 10 MB/多标签/大文档内存不达标 | 提前基准；视口化 + 预览虚拟化 + 去重；按 `verification.md` 7.1 记录；必要时调整目标并取得确认 |
| 可访问性能力受 Slint 限制 | 做能力范围内的键盘/对比度/缩放；明确限制，不虚假声明 |
| 双平台打包/签名 | 发布包无法启动或被系统拦截；先发便携包（Windows 11 amd64 ZIP、Debian 13 amd64 tar.gz）；安装包与签名暂缓；系统拦截提示写入文档（M9-AC13） |
| Debian glibc/AppImage 依赖 | Debian 13 以外的系统无法运行或不被支持；以 Debian 13 为唯一支持基线；AppImage 仅作可选增强；不承诺 Ubuntu/其他发行版 |
| 恢复文件泄露正文 | 用户目录、权限、清理、隐私说明；不写日志 |
| 磁盘满/权限错误损坏文件 | M1 原子写 + M9 故障演练；保留原文件 |
| 双平台环境差异 | 锁定依赖；自动化测试与 CI 记录覆盖 |
| 支持平台功能缺口 | 双平台构建与自动化测试覆盖 |
| 发布前范围膨胀 | 冻结 v1.0 功能；新需求进入 roadmap 第 8 节未排期候选 |

## 10. v1.0 之后（不在本路标）

- 自动更新器；
- 单实例/文件关联转发；
- Windows ARM64 / Linux ARM64 官方包（不在支持范围）；
- 本地图片自然尺寸/行内图片、滚动同步、脚注/数学；
- 源码语法高亮实验（roadmap P4）；
- 插件/主题市场；
- 代码签名与安装包。
