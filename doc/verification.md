# 验证与验收规范

> 状态：M0–M5 已完成（Windows 本地证据）；M5.5 WYSIWYG 原型、W1 WYSIWYG MVP、W2 软换行、M7 导航与写作辅助、M8 多标签/会话、M8.5 UI 打磨、W3 表格渲染、W4 只读预览、S1 Source 虚拟化、M8.6 标签关闭菜单、M10/M10.5–M10.9 文件夹系列、P7 本地图片（两阶段）、P9 非 Markdown 默认 Source 与 P10 界面多语言均已验收通过（2026-11-22 项目所有者当前平台 GUI/IME 手工验收，无肉眼可见回归，未附截图，证据见 `doc/evidence/`；W2 于 2026-11-26 完成 W2-AC7 复测并关闭）；P1 本地 Markdown 链接与 P2 文档内标题锚点已实现并通过自动化验证，且于 2026-11-30 经项目所有者当前平台 GUI 验收通过（无截图），状态改为已完成；M9 非发布部分完成，Debian 13 便携包已于 2026-11-27 重新构建并解压冒烟，发布说明/升级回滚已补；M9 整体仍进行中（Windows 11 amd64 与 Debian 13 amd64 双平台打包/CI/干净环境验收暂缓）；M6 已取消；CI 门禁暂缓
>
> 更新日期：2026-11-30
> 适用：所有路标

本规范定义“怎样才算验证通过”。每个路标的文档只写该路标特有的验收项；通用门禁、证据格式和手工验收方法以本文为准。

## 1. 通用质量门禁

代码开始后，每个路标合并前必须通过：

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

`scripts/check.sh` / `scripts/check.ps1` 串起上述四项：Linux 额外跑
`cargo test --release --test large_file` 与 `bash -n`（`scripts/*.sh`、
`packaging/linux/*.sh`），Windows 额外跑 `large_file` 与 `scripts/*.ps1` 的
PowerShell 语法解析。两个打包脚本默认调用同一个检查脚本，只有显式传
`--skip-checks`（Windows 为 `-SkipChecks`）才跳过。

要求：

- 门禁在开发机（当前平台；2026-11-22 起为 Debian 13 x86_64）执行；双平台门禁已按 2026-11-02 变更暂缓，M9 前重新评估是否恢复 CI 或改为手工/VM 流程；
- 不允许用 `#[allow(...)]` 掩盖新警告，除非在代码注释中说明原因；
- 测试必须可在干净 checkout 上重复运行；
- 测试不得依赖网络、真实用户目录或未提交的本地文件；
- 文件系统测试使用临时目录，测试结束自动清理；
- GUI 手工验收使用提交到 `fixtures/` 的固定样例，不使用临时手写内容作为唯一证据。

## 2. 测试分层

| 层级 | 位置 | 目标 | 是否阻塞 |
| --- | --- | --- | --- |
| 核心单元测试 | `core/` 内 `#[cfg(test)]` | 文档、历史、搜索、Markdown、词法分析 | 是 |
| 文件/服务集成测试 | `tests/` | 打开/保存/编码/原子替换/故障安全 | 是 |
| 控制器测试 | `app/` 或 `tests/` | 命令序列、脏状态、关闭决策、会话 | 是 |
| Markdown 快照测试 | `tests/` + `insta` | 渲染模型稳定、回归可见 | 是 |
| 性能基准 | `benches/` 或带标记的测试 | 大文件、解析、高亮、搜索 | M9 起作为发布门禁；各里程碑的局部性能 AC 仍阻塞该路标 |
| UI 手工脚本 | 路标文档 | 真实窗口、IME、对话框、视觉 | 是 |
| UI token 静态检查 | `tests/m8_5_ui_theme.rs`、`tests/m9_theme.rs` | 颜色/字号集中、光标矩阵、浅/深色 token 与 WCAG 对比度 | 是（M8.5/M9 起） |
| UI tooltip 静态检查 | `tests/ui_tooltip.rs` | 归属按稳定 owner id、悬停退出与点击 dismiss 接线、文案跟随 owner | 是（2026-12-02 起） |
| Wysiwyg 软换行 | `core::wysiwyg` 单元测试、`tests/m9_reliability.rs`、`tests/wysiwyg_editing.rs` | 可视行覆盖/断点、光标/选区/拖选映射、可见标记动态换行、rewrap 可逆、拖选延迟换行/释放接线 | 是（W2 起） |
| 只读预览 | `core::wysiwyg`、`app::editor_controller`、`ui_bridge::wysiwyg` 单元测试 | 只读清除 active 标记、编辑/撤销守卫、表格/图片渲染不回退源码 | 是（W4 起） |
| 图片粘贴 | `app::image_paste`、`app::file_service`、`core::wysiwyg` 单元测试，`ui_bridge` 手工/静态检查 | 复制到 `assets/`、重名、百分号编码与 `image_service` 解析、失败回滚、未保存/只读/表格拒绝、非图片忽略、文本粘贴不回归、图片 Markdown 全量重建 | 是（P7 第二阶段起） |
| 本地 Markdown 链接 | `core::markdown`/`core::wysiwyg`、`app::local_path`、`app::link_service` 单元测试、`tests/p1_local_links.rs`、`ui_bridge::wysiwyg` | 外链/本地分类、相对/绝对/`..` 解析、Markdown 扩展名、缺失/目录、未保存、`%XX`/片段、UNC/设备/危险协议、标签去重、插入编码、只读预览可跳转、中键/双击边界、普通行与表格链接下划线/跨行/IME 跳过 | 是（P1 起） |
| 文档内标题锚点 | `core::analysis`、`core::markdown`、`app::link_service`、`app::tab_manager` 单元测试、`tests/p2_in_document_anchors.rs`、`ui_bridge` 静态接线 | GitHub slug/重复后缀/引用块标题/front matter 排除、fragment 解码与归一化、Anchor/Local 分类、跨文件 pending anchor、同文档/跨文件跳转、缺失锚点提示、链接地址框与正文 `[text](` 的 `#` 标题/文件建议与过滤（当前文档、目标 Markdown 文件、工作区/当前目录文件；非 Markdown 文件可选择并强制 Source；目录结尾 `/` 仅直接项、目录浏览与最终文件选择、目录链接映射隐藏文件夹笔记；选中行滚动跟随）、Source/只读边界 | 是（P2 起） |
| front matter 元数据 | `core::markdown::front_matter`、`core::analysis`、`core::wysiwyg`、`ui_bridge::wysiwyg` 单元测试、`tests/wysiwyg_editing.rs` | 列 0 围栏、`...` 闭合、块标量缩进、缩进/未闭合降级、元数据行无列表/引用/表格几何、大纲与字数排除、默认全折叠、折叠高度/整行命中/光标跳过/搜索展开、折叠面板 UI 接线（无编辑按钮）、夹具 `fixtures/markdown/front-matter.md` | 是（2026-11-18 起） |
| 设置/可靠性属性测试 | `tests/m9_settings.rs`、`tests/m9_reliability.rs` | 设置降级、编辑/撤销/搜索不变量、显示文件夹笔记往返 | 是（M9 起） |
| 视图模式默认 | `app::node_title`、`app::editor_controller`、`app::tab_manager`、`app::session`、`app::recovery` 单元/集成测试、`tests/p9_non_markdown_source.rs` | 扩展名矩阵、Auto/Manual、另存为/重命名跨类型、会话/恢复、设置关闭、外部重载 | 是（P9 起） |
| 文件夹树 | `app::folder_tree` 单元测试、`tests/m10_folder_sidebar.rs` | 排序/所有文件展示、展开/折叠、刷新、打开失败保留旧树、Reopen/会话往返 | 是（M10 起） |
| 节点标题 | `app::node_title` 单元测试、`tests/editor_controller.rs` | 大小写敏感的后缀隐藏、同级冲突消歧、固定后缀新建/重命名、标签/子节点标题 | 是（ADR-0011 起） |
| 外部修改检测 | `app::editor_controller` 单元测试、`tests/editor_controller.rs`、`tests/m8_tab_manager.rs` | 磁盘版本检测、干净重载、脏标签保留、保存/关闭保护、删除与虚拟笔记 | 是（M10.8 起） |
| 文件拖拽移动 | `app::file_ops` 单元测试、`tests/m10_6_folder_drag_move.rs` | 移动校验（自身/子目录/同父/冲突/缺失）、标签/最近文件路径同步、嵌套展开、UI 拖拽接线 | 是（M10.6 起） |
| 最近文件夹 | `app::recent_files` 单元测试、`tests/m8_tab_manager.rs`、`tests/m8_session.rs`、`tests/m10_folder_sidebar.rs` | 去重/上限、缺失目录清理、会话往返、重命名/移动/删除同步、溢出菜单静态接线 | 是（M10 follow-up 起） |
| 界面多语言 | `app::i18n` 单元测试、`tests/i18n_catalog.rs`、`tests/m9_settings.rs` | 语言解析/占位符、`.po` 覆盖、无直写中文、设置语言持久化、启动选择 | 是（P10 起） |
| UI 自动化（可选） | 视 Slint 测试能力 | 减少手工回归 | 否 |

### 2.1 为什么不把 GUI 自动化作为唯一验收

Slint 的测试后端/窗口自动化能力取决于锁定的版本和平台。MVP 阶段以：

1. `core`/`app` 的 headless 测试保证业务正确性；
2. 固定手工脚本保证真实交互；
3. 截图/录屏作为补充证据（仅在肉眼可见回归或无法用文字说明时按需提供）；

为主。只有在 M2 确认可稳定运行后，才把 Slint UI 自动化加入门禁。

## 3. 手工验收环境

除非路标另有说明，手工验收至少覆盖：

| 项目 | 要求 |
| --- | --- |
| 操作系统 | 开发期：当前平台（2026-11-22 起为 Debian 13 x86_64 / KDE Wayland）；M9：Windows 11 x86_64（amd64）与 Debian 13 x86_64（amd64） |
| 缩放 | 100% 与 150% 各一次（M9 加 200%） |
| 输入法 | 开发期：当前平台输入法（2026-11-22 起为 Debian 13 fcitx5）；M9：补 Windows 11 微软拼音与 Debian 13 fcitx5，每个支持平台至少一次中文候选词输入 |
| 键盘 | 所有声明的快捷键仅用键盘可完成；`Primary` 在 Windows 11 与 Debian 13 均为 Ctrl |
| 主题 | 浅色；M9 加深色/高对比度 |
| 文件 | 固定 fixtures，包含 LF/CRLF、中文、emoji、长行 |
| 屏幕 | 1280×720 与 1920×1080 各一次（M9） |

记录验收机器的 CPU/内存/磁盘类型，性能数据必须注明是 debug 还是 release。

### 3.1 平台冒烟矩阵

| 阶段 | 自动化 | UI 手工/冒烟 |
| --- | --- | --- |
| M0 | 本机构建 + 冒烟测试 | 当前平台（开发机）窗口启动 |
| M1 | 本机运行文件/编码/原子保存测试 | 无 UI |
| M2 | 本机可构建 | 当前平台原型；其他平台差异记录为 M9 待验证项 |
| M3/M5/M5.5/W1/M7/M8/M8.5 | 本机构建 + headless 测试 | 只在当前平台（开发机）做 UI/IME/性能手工验收；其他平台留给 M9 |
| M9 | 双平台自动化验证（CI 或手工/VM） | Windows 11 amd64 与 Debian 13 amd64 完整解压/运行/清理验收 |

开发期手工验收只要求当前平台；双平台构建与 headless 测试暂缓（CI 暂缓），但必须在 M9 前补齐，且不替代 M9 的双平台发布验收。真实 GUI/IME 始终由手工脚本验收，每个路标的证据应注明平台。

> 2026-11-06 范围变更：M9 本轮只做设置/主题/性能/可靠性/文档，仅记录 Windows 11
> 证据；Windows/macOS/Linux 打包、干净环境安装与三平台自动化随发布收尾项继续。
>
> 2026-11-15 打包范围收敛（ADR-0009）：只做便携版（Windows x64 ZIP、Linux x64
> tar.gz，AppImage 可选），Windows 包已冒烟；Linux 包已在 Debian 13 上构建/验证；安装包、签名/
> 公证、macOS 包与三平台自动化仍随发布收尾项继续。
>
> 2026-11-22 平台约定变更：开发期 UI 手工验收改为**当前开发平台**（当前 Debian 13
> x86_64 / KDE Wayland）；Windows 11 的历史证据保留为历史记录，M9 三平台发布验收
> 不变。需要截图时（仅肉眼可见回归）Linux/KDE 使用
> `scripts/capture-window.sh`（Windows 仍可用 `spikes/capture-window.ps1`）。
>
> 2026-11-27 发布收尾：Linux tar.gz 从当前 commit 重建（SHA-256 见证据日志），
> 连续打包可复现，解压启动冒烟通过；当前 Debian 13 产物硬性
> 要求 glibc 2.35+，`GLIBC_2.39` 仅为弱符号；已用 Ubuntu 22.04 的 glibc 2.35 做
> 加载器级验证，完整 GUI 实跑待做。发布说明与升级/回滚见
> `doc/release.md` 第 7、8 节，证据见 `doc/evidence/M9-portable-packages/`。
>
> 2026-11-27 支持范围收窄（已被 2026-11-30 变更取代）：当时暂定为仅 Debian 13
> x86_64 / KDE Wayland；Windows 11 x64 为历史验证，Ubuntu/其他 Linux 为
> best-effort，macOS 不支持。
>
> 2026-11-30 平台范围变更（ADR-0017）：v1.0 仅支持 **Windows 11 amd64** 与
> **Debian 13 amd64**，两者都必须完成 M9 双平台验收。macOS、Windows 10、
> Ubuntu/其他 Linux、Debian 12、glibc < 2.35 与非 x86_64 均不在支持范围。
> 此前“三平台”、macOS、Ubuntu best-effort 的验收要求与本变更冲突时以本变更
> 为准；已完成路标与历史证据中的“三平台”保留为历史记录。矩阵见
> `doc/README.md` 3.5。
>

## 4. 测试夹具约定

建议目录（代码阶段创建）：

```text
fixtures/
├─ files/
│  ├─ empty.md
│  ├─ lf.md
│  ├─ crlf.md
│  ├─ bom.md
│  ├─ mixed-endings.md
│  ├─ unicode.md
│  ├─ long-line.md
│  └─ invalid-utf8.bin
├─ markdown/
│  ├─ kitchen-sink.md
│  ├─ headings.md
│  ├─ emphasis.md
│  ├─ lists.md
│  ├─ tables.md
│  ├─ code.md
│  ├─ links-images.md
│  ├─ local-links.md / local-link-target.md（P1 GUI 手工验收）
│  ├─ html-raw.md
│  ├─ cjk-emoji.md
│  ├─ malformed.md
│  └─ large-1mb.md（可由脚本生成，避免提交大文件）
└─ session/
   ├─ valid.json
   └─ corrupt.json
```

规则：

- 每个夹具在对应路标文档中说明“验证什么”；
- 快照测试的期望输出与夹具一起提交；
- 大文件用生成脚本或 `#[ignore]` 基准测试，避免仓库膨胀；
- 非法 UTF-8 用二进制夹具，不用文本编辑器手工制造。

## 5. 证据规范

每个路标完成时，至少留下以下证据（可放在 PR 描述、提交说明或 `doc/evidence/Mx/`）：

1. 自动化命令与结果摘要（失败数为 0，注明平台与运行方式）；
2. 手工验收脚本的逐项结果（通过/失败/不适用，注明平台）；
3. **仅在存在肉眼可见回归时**要求关键界面截图（窗口、错误提示、未保存对话框、
   预览效果，注明平台），例如字体墨迹/行高抖动、光标或选区偏移、颜色与间距异常；
   无可见回归时不需要截图，用逐项结果和项目所有者确认记录代替。需要截图时，
   开发期 Linux/KDE 用 `scripts/capture-window.sh`，Windows 用
   `spikes/capture-window.ps1`；
4. 需要交互证明的录屏（IME、滚动、关闭保护、恢复）同样按需提供，仅在无法用逐项
   结果说明时使用（开发期当前平台，M9 双平台）；
5. 性能与内存数据（release、平台、机器配置、样本大小、重复次数；工作集峰值/空闲值）；
6. 已知限制与后续路标链接。

证据不得只写“已验证”。可复现性由固定 fixtures、逐项“通过/失败/不适用”结果和
自动化门禁输出保证；截图与录屏是补充材料，不是完成的前置条件。

## 6. 完成定义（DoD）

一个路标只有同时满足以下条件才算完成：

- [ ] 路标文档中的验收项全部通过；
- [ ] 新增/修改逻辑有对应测试；
- [ ] 通用质量门禁通过；
- [ ] 没有引入前一路标的回归；
- [ ] 手工脚本已执行并留下逐项结果（截图仅在肉眼可见回归时按需补充）；
- [ ] 文档中的状态、依赖、已知限制已更新；
- [ ] 若产生架构决策，ADR 已写入 `doc/decisions/` 并被接受；
- [ ] 没有把后续路标的功能当作本路标验收依据。

## 7. 性能验证方法

> 当前已知瓶颈、实测/估算数据和优化优先级见
> [`performance-bottlenecks.md`](performance-bottlenecks.md)。

M9 起额外运行（本机固定脚本）：

```bash
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

性能目标统一在 **release 构建**、固定机器、固定夹具上测量：

```bash
cargo build --release
cargo bench            # 若使用 criterion
```

报告至少包含：

- 机器：CPU、内存、磁盘类型、OS/版本/架构；
- 平台：开发期记录当前平台（2026-11-22 起为 Debian 13 x86_64）；M9 分别记录 Windows 11 amd64 与 Debian 13 amd64；目标以各平台参考机为准；
- 构建：`--release`，是否开启 LTO；
- 样本：文件大小、行数、语言/字符组成；
- 指标：中位数与 p95（至少 5 次，冷/热启动分开）；
- 测量点：打开、保存、首次预览、输入到预览更新、搜索、滚动帧时间、内存峰值；
- 内存：工作集峰值、加载后空闲工作集、Private Bytes（口径见 7.1）。

建议目标（M9 最终验收，可按实测调整但需记录理由）：

| 指标 | 目标 |
| --- | --- |
| 冷启动到可输入 | < 1.5 s |
| 打开 1 MB Markdown | < 500 ms |
| 打开 10 MB Markdown | < 3 s |
| 1 MB 文档 Markdown 解析 | < 300 ms |
| 按键到编辑器屏幕更新 p95 | < 50 ms（1 MB 文档，不含预览防抖） |
| 预览更新（150 ms 防抖后） | < 300 ms（1 MB 文档） |
| 查找 1 MB 文档 | < 200 ms |
| 空闲 CPU | 接近 0% |

### 7.1 内存目标与测量口径

内存目标按“文档规模 × 预览开关”分档，主指标是 **release 构建的进程工作集峰值**：

| 场景 | 文档规模 | 预览 | 目标（工作集峰值） |
| --- | --- | --- | ---: |
| 空载 / Untitled | 0 | 关闭 | ≤ 100 MB |
| 小文档 | ≤ 256 KB | 开启 | ≤ 100 MB |
| 中大型源码 | 1 MB / 10,000 行 | 关闭 | ≤ 200 MB |
| 中大型预览 | 1 MB（固定夹具，记录块数） | 开启（块级虚拟化） | ≤ 200 MB |
| 大文档源码 | 20,000 行（约 2 MB） | 关闭 | ≤ 200 MB |
| 超大文档 | 10 MB | 开/关（虚拟化/视口化） | ≤ 300 MB |
| 超出范围 | > 20,000 行或 > 10 MB | — | 不承诺固定上限；记录并在 UI 提示 |

测量要求：

- 主指标：`PeakWorkingSet64`（Windows 11）、`VmHWM`（Debian 13）；
  同时记录加载后空闲 10 s 的工作集（WorkingSet / RSS）与 Private Bytes；
- release 构建、1200×800 窗口、100% 缩放、无调试器；加载完成后 10 s 内采样；
- 至少 3 次运行（M9 发布验收至少 5 次），报告中位数与最大值；注明机器、构建配置和是否 LTO；
- 固定夹具：1 MB Markdown（记录块数）、10,000/20,000 行源码、≤256 KB 小文档，
  必须包含中文/emoji；预览开/关分别记录；
- 1 MB/10 MB 预览未实现块级虚拟化时，按未达标处理，不能临时放宽目标；
- 当前 M2 基线（Windows，release，空闲 8 s 工作集，非峰值）：空载 74 MB、
  ≤100 KB 预览 91 MB、256 KB 预览 112 MB、1 MB 源码 206 MB、1 MB 预览 212 MB；
  M3 将 1.1 MB 源码降到约 94.9 MB；M5 的块级虚拟化将 256 KB/1 MB 预览降到约 77 MB
  （编辑后峰值 113.7 MB），证据见 `doc/evidence/M5/performance.txt`；M9 继续复核；
- 未达标时必须记录原因、优化计划、是否阻塞发布，并取得项目所有者确认；
  不允许静默降低目标；
- M9 双平台功能验收均需通过；性能例外需逐平台记录并说明原因；
  开发期只记录当前平台数据。

## 8. 回归策略

- 每个路标结束时，运行之前所有路标的自动化测试；
- 手工回归至少覆盖：打开、编辑、保存、未保存关闭、预览、查找/替换、IME；
- 修复 bug 时先加失败测试，再修复；
- Markdown 渲染模型变更必须更新快照并在 PR 中展示差异；
- 性能回归超过 20% 必须解释原因。

## 9. 安全与隐私检查

- 预览不得执行脚本、加载远程图片或自动打开链接；
- 外部链接必须用户确认，且只允许 `http`/`https`/`mailto`；
- 恢复文件只写入应用数据目录，退出/恢复后清理；
- 日志不得记录文档正文、完整路径（可记录文件名或哈希）；
- 发布包不包含测试夹具、调试符号（可选）或开发密钥。
