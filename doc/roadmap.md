# ChainNote 路标总表

> 状态：以第 1 节状态表和第 7 节当前状态为准。
>
> 更新日期：2026-12-06

本文件只负责“顺序、依赖、发布切片和状态”。每个路标的目标、验收标准和证据要求见 `milestones/` 下对应文档。

## 1. 路标总表

| ID | 路标 | 可独立验证的结果 | 依赖 | 版本 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M0 | [项目基线与可运行窗口](milestones/M0-project-baseline.md) | `cargo run` 打开 Slint 窗口；fmt/clippy/test/release 门禁通过（双平台构建暂缓至 M9 前） | 无 | v1.0 | 已完成 |
| M1 | [文档核心与文件读写](milestones/M1-document-core.md) | 无 UI 的文档模型与文件服务；编码/换行/原子保存测试通过（本机；双平台运行暂缓） | M0 | v1.0 | 已完成 |
| M2 | [渲染技术验证与架构决策](milestones/M2-rendering-spike.md) | 当前平台源码编辑与 Markdown 预览原型；两份 ADR 被接受 | M0 | v1.0 决策门 | 已完成 |
| M3 | [单文档编辑器外壳](milestones/M3-editor-shell.md) | 可打开、编辑、保存、关闭保护的单文档应用 | M1, M2 | v1.0 | 已完成 |
| M4 | [编辑命令层](milestones/M4-editing-commands.md) | 撤销/重做、查找/替换；核心与控制器测试通过 | M1, M3 | v1.0 | 已完成 |
| M5 | [Markdown 解析与实时预览](milestones/M5-markdown-preview.md) | CommonMark/GFM 子集解析；分栏预览面板 2026-11-07 移除，解析模型保留 | M2, M3 | v1.0 | 已完成（面板已移除） |
| M5.5 | [WYSIWYG 架构与可行性](milestones/M5.5-wysiwyg-feasibility.md) | 自定义富文本架构 + Windows 编辑原型；验证 IME/选择/撤销/往返 | M5 | v1.0 决策门 | 已完成 |
| W1 | [WYSIWYG MVP](milestones/W1-wysiwyg-mvp.md) | 自定义富文本编辑、每页 Wysiwyg/Source 切换、Markdown 往返 | M5.5 | v1.0 | 已完成 |
| W2 | [Wysiwyg 软换行](milestones/W2-wysiwyg-word-wrap.md) | 按视口宽度软换行；光标/选区/IME/大纲仍字节精确；可关闭回单行横向滚动 | W1, M9 设置/宽度 | v1.0 | 已完成（2026-11-26 验收通过；2026-11-22 GUI/IME 通过；W2-AC7 1 MB 换行 p95 43.10 ms，证据见 `doc/evidence/PERF-phase4/`） |
| W3 | [Wysiwyg 表格渲染](milestones/W3-table-rendering.md) | GFM 浅灰网格；单元格内联编辑/光标/选区/IME；表格右侧/下方各一条 16 px 操作条带与居中 `+`；删除通过菜单/快捷键/框选；框选清空/整行或整列结构删除/表头提升/整表删除/Ctrl+A 单元格→整表→全文逐级选择 | W1, W2 | v1.0 | 已完成（2026-11-22 验收通过） |
| W4 | [只读预览](milestones/W4-read-only-preview.md) | 每标签只读按钮；Wysiwyg 隐藏全部普通行标记、点击不显示原文；图片/表格保持渲染；编辑与撤销/重做被拒绝 | W1, W3, S1 | v1.0 | 已完成（2026-11-22 验收通过） |
| S1 | [Source 模式虚拟化](milestones/S1-virtual-source.md) | Source 复用 Wysiwyg 的 `ListView`/lazy 行模型；移除 500 行窗口与提示；全文选择/复制、软换行、查找/撤销/模式切换 | W1, W2, W3 | v1.0 | 已完成（2026-11-22 验收通过） |
| M6 | [Markdown 源码语法高亮](milestones/M6-syntax-highlighting.md) | 增量高亮（已取消，保留 G5 记录） | M2, M3, M5 | 已取消 | 已取消 |
| M7 | [导航与写作辅助](milestones/M7-navigation-formatting.md) | 大纲跳转、格式化快捷键、字数统计（按 WYSIWYG 模型） | W1 | v1.0 | 已完成 |
| M8 | [多标签与会话恢复](milestones/M8-tabs-session.md) | 多标签、最近文件、会话/崩溃恢复 | M4, M7 | v1.0 | 已完成 |
| M8.5 | [UI 打磨与鼠标光标](milestones/M8.5-ui-polish.md) | 设计 token、统一组件状态、光标语义、缩放视觉基线 | M8 | v1.0 | 已完成 |
| M8.6 | [标签页关闭右键菜单](milestones/M8.6-tab-close-menu.md) | 标签页右键关闭/关闭其他/左侧/右侧/全部、重命名与锁定/解锁（溢出常驻）；批量未保存保护；关闭全部保留窗口 | M8 | v1.0 | 已完成（2026-11-22 验收通过；重命名与锁定为 follow-up） |
| M9 | [性能、可靠性与发布](milestones/M9-release-hardening.md) | 设置/主题/性能/可靠性/文档；Debian 13 便携包已重建并解压冒烟，发布说明/升级回滚已补；当前正式支持 Windows 11 amd64 与 Debian 13 amd64，双平台包与验收按收尾推进（W2 已验收；S1 已验收） | M8.5, W2, S1 | v1.0 | 进行中 |
| M10 | [文件夹侧边栏](milestones/M10-folder-sidebar.md) | 打开本地文件夹；左侧懒加载树展示所有可见文件；点击文件打开；Reopen 恢复上次文件夹；会话恢复 | M8, M8.5 | v1.0 | 已完成（2026-11-22 验收通过） |
| M10.5 | [文件夹右键菜单与文件操作](milestones/M10.5-folder-context-menu.md) | 文件树右键菜单；打开/定位/复制；新建/重命名/回收站删除；标签路径同步 | M10 | v1.0 | 已完成（2026-11-22 验收通过） |
| M10.6 | [文件夹拖拽移动](milestones/M10.6-folder-drag-move.md) | 拖动文件/文件夹到目录；先确认后移动；标签/最近文件/展开状态同步 | M10.5 | v1.0 | 已完成（2026-11-22 验收通过） |
| M10.7 | [文件夹文档与子节点面板](milestones/M10.7-folder-documents.md) | 文件夹作为隐藏同名笔记文档（`.<folder-name>.md`）；直接子节点右侧栏只读面板（与大纲共用，仅一个时占满整栏）及同行前 50 字预览、可拖动居中分割线、无子节点空状态；树形/文档节点设置；空白笔记保存不落盘并自动删除；节点标题隐藏小写笔记后缀（ADR-0011、ADR-0012） | M10.6 | v1.0 | 已完成（2026-11-22 验收通过） |
| M10.8 | [外部修改检测与保存保护](milestones/M10.8-external-change-detection.md) | 切换/点击标签和打开已打开路径时检测外部修改；干净文档自动重载；脏文档重载/保留；保存前检查并提供覆盖/另存为/取消；关闭保存复用同一保护 | M8, M10.7 | v1.0 | 已完成（2026-11-22 验收通过） |
| M10.9 | [文件节点与子节点创建](milestones/M10.9-file-node-children.md) | 文件首次创建子节点时提升为文件夹节点（`foo.md` → `foo/.foo.md` + `foo/bar.md`）；文件/文件夹及空白区共用节点右键菜单，支持新建同级节点；附件保持叶子（ADR-0013） | M10.7 | v1.0 | 已完成（2026-11-22 验收通过） |

> M6 源码高亮已取消；W1 交付 WYSIWYG MVP，M7 的大纲/格式化在 W1 之后按富文本模型实现。
>
> v1.0 的支持与验收范围只有 **Windows 11 amd64** 与 **Debian 13 amd64**（ADR-0017）。
> 双平台 CI 门禁已按 2026-11-02 的范围变更**暂缓**：开发期只在当前开发平台
> （Debian 13 x86_64）运行 fmt/clippy/test/release；Windows 11 amd64 验收、双平台
> headless 测试与发布验收在 M9 发布收尾阶段补齐（恢复 CI 或改为手工/VM 流程）。
> 平台矩阵见 `doc/README.md` 3.5，变更记录见第 6 节。
>
> 内存目标是硬门禁：空载/≤256 KB 预览 ≤100 MB；1 MB/10k–20k 行 ≤200 MB；10 MB ≤300 MB；
> 口径见 `verification.md` 7.1。M2 基线为空载 74 MB、1 MB 源码 206 MB、1 MB 预览 212 MB，
> M3/M5/M9 必须通过视口化/块级虚拟化达标。超出 20k 行或 10 MB 不承诺固定上限。
>
> **M2 已完成（2026-11-02）**：ADR-0001 选定窗口化原生编辑器（约 500 行窗口），
> ADR-0002 选定块级布局 + 内联 `StyledText`。M3 已完成（2026-11-02）；
> Windows 冒烟、控制器测试和 1 MB 窗口化数据见 `doc/evidence/M3/`。
> M4 编辑命令层与 M5 Markdown 解析/实时预览均已完成（2026-11-02）；M5 的分栏
> 预览面板已于 2026-11-07 移除，解析模型保留给 WYSIWYG/统计；
> 证据见 `doc/evidence/M4/`、`doc/evidence/M5/`。
>
> **WYSIWYG 主目标（2026-11-02）**：产品所有者将 WYSIWYG 提升为主要目标
> （ADR-0005），并选定自定义富文本、禁止 WebView、目标 v1.0、每页
> `Wysiwyg`/`Source` 切换（ADR-0006）。M6 源码高亮取消；M5.5 已完成（2026-11-03，
> 含项目所有者真实微软拼音手工复核），证据见 `doc/evidence/M5.5/`。
> **W1 完成（2026-11-04，项目所有者确认）**：主应用已集成每页模式切换、光标
> 附近标记显隐、格式化/链接事务、只读占位、隐藏 IME 输入桥与 1 MB 性能路径；
> 自动化、Windows GUI 冒烟与真实微软拼音复核均通过。证据见 `doc/evidence/W1/`；
> M7 导航与写作辅助已完成并验收通过（2026-11-05，含项目所有者真实微软拼音复核），
> 证据见 `doc/evidence/M7/`。
>
> **M8 已完成（2026-11-05）**：`TabManager` 多标签、标签栏与 `Ctrl+T/W/Tab`、最近文件、
> 会话原子保存/恢复、崩溃快照/启动恢复/丢弃/7 天清理、命令行多文件打开；
> 每标签独立文档/历史/光标/模式/滚动。Windows 冒烟含强杀恢复且不覆盖原文件；
> 证据见 `doc/evidence/M8/`。M8.5 已在 M8 之后完成。
>
> **M8.5 已完成（2026-11-05）**：设计 token、统一组件状态、鼠标光标矩阵、
> 标签拖拽重排、800×600/150%/200% 视觉基线均已落地；证据见 `doc/evidence/M8.5/`。
> 下一步进入 M9 的主题/字体/发布加固。详见 [M8.5 UI 打磨与鼠标光标](milestones/M8.5-ui-polish.md)。
>
> **M9 非发布部分完成（2026-11-06）**：版本化设置文件与最小设置界面、浅色/深色/
> 跟随系统、字体/字号/自动换行、会话/恢复开关；WYSIWYG 延迟行模型与 10 MB 内存优化；
> proptest 不变量、设置故障演练、panic 日志、WCAG 对比度静态检查；10 MB 打开约 480–490 ms、
> 工作集峰值约 265 MB。证据见 `doc/evidence/M9/`。按项目所有者 2026-11-06 范围变更，
> 打包、CI、三平台安装验收与 LICENSE 决策保留为发布收尾项。
>
> **S1 Source 虚拟化（2026-11-12）**：Source 已从 500 行原生 `TextInput` 切换为
> `WysiwygLayout::build_source` + `WysiwygRowsModel` + 共享 `ListView`/隐藏 IME
> 输入；移除窗口化提示和旧原生 pane。全文选择/复制、跨行拖选、软换行、查找、
> 撤销/重做和模式切换已通过 Windows GUI 冒烟；真实微软拼音复核待项目所有者。
> 旧 500 行控制器窗口代码仅保留给 headless 测试/旧会话兼容。
> 详见 [ADR-0008](decisions/ADR-0008-virtualized-source.md) 与
> [`evidence/S1-virtual-source/`](evidence/S1-virtual-source/README.md)。

## 2. 依赖图

```mermaid
graph TD
    M0[M0 基线] --> M1[M1 文档核心]
    M0 --> M2[M2 渲染决策]
    M1 --> M3[M3 编辑器外壳]
    M2 --> M3
    M1 --> M4[M4 编辑命令]
    M3 --> M4
    M2 --> M5[M5 Markdown 预览]
    M3 --> M5
    M5 --> M5_5[M5.5 WYSIWYG 架构]
    M5_5 --> W1[W1 WYSIWYG MVP]
    W1 --> M7[M7 导航/写作辅助]
    W1 --> W2[W2 Wysiwyg 软换行]
    W2 --> W3[W3 表格渲染]
    W3 --> W4[W4 只读预览]
    W3 --> S1[S1 Source 虚拟化]
    M8_5 --> W2
    M4 --> M8[M8 多标签/会话]
    M7 --> M8
    M8 --> M8_5[M8.5 UI 打磨/光标]
    M8 --> M8_6[M8.6 标签关闭菜单]
    M8 --> M10[M10 文件夹侧边栏]
    M8_5 --> M10
    M10 --> M10_5[M10.5 右键菜单/文件操作]
    M10_5 --> M10_6[M10.6 拖拽移动]
    M10_6 --> M10_7[M10.7 文件夹文档]
    M10_7 --> M10_8[M10.8 外部修改检测]
    M10_8 --> M10_9[M10.9 文件节点子节点]
    W2 --> M9[M9 发布加固]
    W3 --> M9
```

关键路径：`M0 → (M1 ∥ M2) → M3 → M5 → M5.5 → W1 → M7 → M8 → M8.5 → W2 → W3 → S1 → M9`。
M10 文件夹侧边栏在 M8 之后可并行，不阻塞 M9 发布收尾；M10.5 在其上补齐右键菜单与文件操作，M10.6 继续补齐拖拽移动。M8.6 是 M8 标签栏的关闭右键菜单 follow-up，不改变会话语义。
W4 只读预览是 W1/W3/S1 之上的 v1.0 阅读体验增强，不改变文档持久化、保存或会话格式。
M6 源码高亮已取消，不进入关键路径。W2 是 2026-11-06 新增的 v1.0 发布前置；
W3 表格渲染是 2026-11-08 新增的 v1.0 增强，包含单元格内联编辑；P7 第一阶段已把独立本地图片升级为缩略图并支持 Wysiwyg 直接编辑，行内图片/HTML 仍保持只读占位。
M1 与 M2 可在 M0 后并行，实际关键分支取决于两者耗时；M4 与 M5 可在 M3 后并行。

## 3. 发布切片

v1.0 是唯一发布切片：M0–M10.9 的全部能力都并入 v1.0 交付（2026-11-27 收敛，见
第 6 节变更记录）；未排期候选见第 8 节。

### v1.0 — 稳定的桌面产品（M0–M10.9，含 M8.5）

文档与编辑：

- 打开/新建/保存/另存为 Markdown；UTF-8、LF/CRLF/BOM 策略、原子保存与未保存保护；
- 撤销/重做、查找/替换、行列/字数状态栏、错误提示；
- 多标签、最近文件、会话恢复、崩溃草稿恢复；标签页右键关闭/关闭其他/左侧/右侧/全部、重命名与锁定/解锁（锁定标签在溢出时常驻固定区，M8.6 + follow-up）；
- Source 模式复用虚拟化行模型，移除 500 行窗口与提示（S1）。

Markdown 与 WYSIWYG：

- CommonMark/GFM 子集解析；每标签 `Wysiwyg`/`Source` 切换、不并排（ADR-0006，无 WebView）；
- 标题/强调/列表/任务/引用/代码/链接可编辑；HTML 只读占位、Source 可编辑；
- 相对路径/本地 Markdown 链接在 Wysiwyg 中打开（P1，已完成）；文档内标题锚点与
  跨文件 `a.md#标题` 跳转（P2，已完成）；
- Wysiwyg 软换行（W2）、表格网格与单元格内联编辑/增行列（W3）、只读预览（W4）；
- 独立本地图片缩略图与粘贴图片到 `assets/`（P7 第一、二阶段）；行内图片仍为源文本；
- 大纲跳转、格式化快捷键、字数统计（M7）。

工作区、设置与发布：

- 文件夹侧边栏（M10）、右键文件操作（M10.5）、拖拽移动（M10.6）；
- 文件夹作为同名笔记文档并在底部查看直接子节点（M10.7）；
- 切换标签或保存前检测外部修改（M10.8）；
- 文件首次创建子节点时提升为文件夹节点，文件与文件夹共用节点右键菜单（M10.9）；
- 文件/文件夹统一节点标题，隐藏小写 `.md`/`.markdown`（ADR-0011）；
- 设置/主题/字体/自动换行；非 Markdown 文件默认 Source（P9）；简体中文/英文界面（P10）；
- UI 设计 token、统一组件状态和鼠标光标语义（M8.5）；
- 性能/可访问性/可靠性加固、便携包与发布文档（M9）；正式支持范围见 `README.md` 3.5。

v1.0 之后的新能力按第 8 节候选评估，不提前插入 M0–M10.9。

## 4. 决策门

| 决策门 | 位置 | 必须回答的问题 | 未通过时 |
| --- | --- | --- | --- |
| G1 源码编辑器方案 | M2 | 用 Slint `TextEdit` 还是自定义编辑器？能否支持光标/选择/IME/滚动/高亮？ | 先交付无高亮的 MVP，WYSIWYG M5.5 前重新评估 |
| G2 Markdown 预览方案 | M2 | 原生富文本、逐行布局、位图渲染还是 WebView？质量/成本如何？ | 降级为块级样式或调整 v1.0 范围，需明确记录 |
| G3 保存策略 | M1 | Windows 11 与 Debian 13（Unix）上如何原子替换？失败时原文件是否完好？ | 采用保守备份/替换方案，不允许直接截断写 |
| G4 Markdown 子集 | M5 | 哪些语法进 v1.0？HTML/图片/链接如何处理？ | 收窄子集，非目标写入文档 |
| G5 高亮可行性 | M6（已取消） | 高亮是否破坏 IME/选择/撤销/性能？ | M6 已取消（ADR-0005）；验证记录保留，源码高亮降为 P4 实验 |
| G6 发布平台 | M9 | Windows 11 amd64 / Debian 13 amd64 发布包格式、签名、文件关联范围 | 双平台便携包先行；安装包/签名可延后但需记录。2026-11-15 按 ADR-0009、2026-11-30 按 ADR-0017 收敛为 GPL-3.0-only + Windows 11 amd64/Debian 13 amd64 便携包 |

## 5. 执行顺序建议

更细的分步任务、出口条件和起步动作见 [implementation-steps.md](implementation-steps.md)。

1. 完成 M0，锁定 Rust/Slint 版本和本地构建门禁；
2. 并行推进 M1（文件/文档）与 M2（渲染原型/ADR）；M1 文件测试在开发机运行，双平台复跑暂缓；
3. 依据 ADR 完成 M3，形成第一个可演示的单文档编辑器，并在当前平台（Debian 13）做 UI 冒烟；
4. M4 与 M5 可并行；先保证数据安全与编辑命令，再扩大预览语法；
5. M5.5、W1、M7 与 M8 均已完成（W1/M7 含真实微软拼音复核）；M6 源码高亮取消；
6. M8.5 已完成；M9 设置/主题/性能/可靠性已完成；
7. W2 Wysiwyg 软换行已于 2026-11-26 验收关闭（2026-11-22 当前平台 GUI/IME 通过；W2-AC7 复测：1 MB 无换行 p95 36.96 ms、换行 43.10 ms、rewrap 4.30 ms、10 MB 打开 643.6 ms）；M9 发布收尾已按 ADR-0009 收敛：LICENSE 定为 GPL-3.0-only，Windows 11 amd64 便携 ZIP 已构建并冒烟，Debian 13 amd64 tar.gz 已验证可复现（2026-11-25），并于 2026-11-27 从当前工作树重建、解压启动冒烟通过（SHA-256 见证据）；发布说明/升级回滚已补；当前 Debian 13 产物硬性要求 glibc 2.35+，`GLIBC_2.39` 仅弱符号；Ubuntu 22.04 仅做过历史加载器级验证，现已不在支持范围；AppImage 为可选增强，未产出不阻塞发布；安装包/CI/双平台验收仍暂缓；
8. M8.6 标签页关闭右键菜单、M10 文件夹侧边栏、M10.5 右键菜单与文件操作、
   M10.6 文件夹拖拽移动、M10.7 文件夹文档与子节点面板、节点标题规则、
   M10.8 外部修改检测与保存保护、M10.9 文件节点与子节点创建、M10.7 follow-up
   点前缀文件展示均已验收通过（2026-11-22，无截图）；
9. W3 表格渲染、单元格内联编辑与快速增行/增列，以及 W4 只读预览、S1 Source 虚拟化、
   P7 本地图片、P9 非 Markdown 默认 Source、P10 界面多语言均已验收通过（2026-11-22，
   无截图）；单元格富文本编辑仍不在范围；
10. WYSIWYG 实现后按第 8 节评估后续候选；P1 与 P2 已于 2026-11-30 验收通过并
    关闭，P4 等仍按第 8 节评估，不提前插入 M0–M10。

## 6. 状态图例与更新规则

- **未开始**：只有文档，没有代码；
- **进行中**：已开始实现，尚未满足全部验收项；
- **待验收**：实现完成，等待按验收脚本验证；
- **已完成**：验收通过，证据已记录；
- **阻塞**：依赖未满足或决策未通过；
- **已取消**：明确不做，需在文档中写原因。

更新规则：

- 完成路标时，在对应文档文首增加“完成日期 / 证据位置”；
- 任何范围变化都必须同时修改本表和对应验收标准；
- 不允许用“后续路标会补”作为当前路标验收失败的借口；
- 决策门未通过时，不得默默进入依赖它的实现路标。

### 变更记录

- 2026-12-06：**修复 Wysiwyg 删除线相对行内文本偏低**（用户请求，参考
  `abcABC中文` 贯穿位置）。P5 把行内文本顶部改为按实测字体盒计算的
  `row.text-top` 后，删除线仍沿用旧的 `font-size * 0.15` 常量，导致绘制原点比
  文本低 `0.15 em - text-top`（14 px 约 0.8 px、28 px 标题约 1.7 px，CJK 回退
  行盒更高时更多）。现改与链接下划线一致，使用
  `row.text-top + row.strike-offset`；`strike_offset_for_row` 的
  `cap-height / 2` 目标不变，1 px 线顶边重新落在字身中部。更新
  `m8_5_ui_theme`、`wysiwyg_editing` 的 Slint 接线断言；`fmt`/`clippy`/
  `test --all-targets`/`build --release` 通过。该变更不改变路标状态、平台范围
  或 M9 发布收尾。

- 2026-12-05：**修复表格内光标偶尔消失**。表格行首/行尾、管道、引用/列表前缀和
  分隔行没有可编辑光标位置，`sync_caret` 在这些位置把 `caret-visible` 置为 false。
  方向键跨过表格行边界、`Ctrl+Home`/`Ctrl+End`、全选后左右收拢、点击表格下方
  空白区、会话恢复和删除表格行后都可能落入这些位置。现在
  `WysiwygLayout::snap_table_caret` 把表格 chrome 吸附到最近的单元格内容边界
  （分隔行使用表头），`move_caret`、选择收拢和目标为文档末的指针命中都使用它，
  `sync_caret` 还会在绘制前校正折叠的残留光标；非折叠选区保持原始端点，
  `Ctrl+A`/显式选区仍覆盖管道。新增核心与控制器回归测试，用户指南与 W3-AC27
  同步。`fmt`/`clippy`/`test --all-targets`/`build --release` 通过；当前平台
  GUI 手工复核待项目所有者。该变更不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-05：**修复表格末行位于文档末尾时 Enter 无法开新行**。表格最后一行同时
  是文档最后一行（文件没有尾随换行）时，末行的换行属于只读表格 chrome，
  `WysiwygLayout` 下方没有可移动的目标，`table_enter` 因此把 Enter 吞掉。现在
  `WysiwygLayout::table_exit_edit` 在“光标位于最后一个可编辑表格行且表格块结束于
  文档末尾”时返回在表格块后补一个换行的编辑，bridge 通过表格结构化编辑路径
  （跳过可编辑范围守卫）应用；引用内表格补 `>` 前缀，列表内表格保留缩进，仅有
  表头的表格在分隔行之后插入。表格后已有行或尾随空行时行为不变。新增核心与
  控制器回归测试，用户指南与 W3-AC26 同步。`fmt`/`clippy`/`test --all-targets`/
  `build --release` 通过；当前平台 GUI 手工复核待项目所有者。该变更不改变路标
  状态、平台范围或 M9 发布收尾。

- 2026-12-05：**修复大纲/锚点跳转后视口停在旧章节**。Wysiwyg 跳转会把光标所在
  行的 Markdown 标记显示出来并可能触发行重排，`sync_caret` 因此安排一次 0 ms 的
  旧视口恢复；该定时器在目标滚动之后执行，把可见区域拉回点击前的章节，导致光标
  与视口不一致。现在大纲与标题锚点共用同一跳转路径，在计算并应用目标滚动前显式
  接管视口、作废所有待执行的布局滚动恢复；首个标题的分步回顶与 Source 模式路径
  保持不变。新增 bridge 单元测试覆盖恢复代次失效。`fmt`/`clippy`/
  `test --all-targets`/`build --release` 通过；当前平台 GUI 手工复核待项目所有者。
  该变更不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-05：**打开文档改为始终在新标签打开（用户请求）**。此前 `Primary+O` 与
  活动栏“打开”复用并覆盖当前标签：脏标签会先触发 Save / Discard / Cancel，干净
  标签则被直接替换。现在打开统一走 `open_node_path`：目标路径已打开时激活已有
  标签，否则新增标签；当前标签的未保存修改不再因打开文件而弹出提示或被替换。
  仅当标签栏只有一个未修改的空白 `Untitled` 时，该初始标签会被新文档替换。移除
  只被旧打开路径使用的 `TabManager::open_in_active`，`request_action(Open)` 跳过
  未保存决策；同步更新 TabManager/P9 测试、用户指南、已知限制与 M8 快捷键说明。
  `fmt`/`clippy`/`test --all-targets`/`build --release` 通过；当前平台 GUI 手工
  复核待项目所有者。该变更不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-05：**子节点面板与大纲共用右侧栏（用户请求）**。此前大纲占满右侧高度，
  子节点面板固定在编辑区底部整宽显示。现在两者共用同一个右侧侧边栏：同时显示时
  大纲在上半部、子节点在下半部；仅显示一个时该面板占满整栏。子节点面板宽度随
  共用侧边栏一起调整，编辑区宽度在任一面板可见时都避开该侧边栏；上下分割线默认
  等分，可拖动调整，双击恢复等分（不再固定为 220 px）。子节点面板的内容、只读
  语义、标题/预览分割线与活动栏开关保持不变；面板标题固定显示“子节点”，不再
  拼接当前节点名称。新增 Slint 布局接线断言并更新
  `tests/ui_activity_rail.rs` 的侧栏高度检查；用户指南与 M10.7 后续变更说明同步。
  `fmt`/`clippy`/`test --all-targets`/`build --release` 通过；当前平台 GUI 手工
  复核待项目所有者。该变更不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-04：**新增可选的标签页堆叠模式**。设置 → 外观新增“标签页堆叠”开关
  （`workspace.tab_stacking`，默认关闭）。开启后标签栏按编辑区可用宽度计算列数，
  把锁定标签与未锁定标签按管理器顺序放进多行网格，行数随标签数量增长，标签栏
  高度按整行增加、正文区域相应缩小；不再显示横向滚动条，也不再响应标签栏滚轮
  横向滚动。关闭后恢复原来的单行 `ScrollView` 横向滚动，并把活动标签重新滚入
  可视区。网格位置按标签索引推导（锁定前缀不可拖拽），未锁定标签可跨行拖拽，
  目标槽位夹在未锁定区域内，保持锁定/未锁定分组语义。该设置写入设置 DTO，旧
  配置缺省为关闭；切换后立即生效。新增设置往返测试与 UI/bridge 静态接线断言；
  `fmt`/`clippy`/`test --all-targets`/`build --release` 通过；当前平台 GUI 手工
  复核待项目所有者。该变更不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-04：**标签栏对齐编辑区，标签右键菜单新增锁定/解锁**。顶部标签卡片改为
  只排在中间编辑区正上方：`ui/app-window.slint` 的标签行使用
  `folder-offset`/`outline-offset` 作为左右内边距，活动栏、文件夹树和大纲上方
  不再出现标签卡片。活动栏、文件夹树和大纲改为根级覆盖层，从窗口顶部延伸到
  状态栏上方，与标签栏顶边对齐，不再留空；面包屑/格式栏内容同步只排在中间
  编辑区。标签右键菜单在“重命名…”与“关闭”之间新增锁定/解锁：
  `Tab` 新增 `locked`，`TabManager::set_tab_locked` 用稳定排序维护“锁定前缀 +
  未锁定组”，锁定标签进入标签栏左侧固定区、未锁定标签继续横向滚动，因此标签
  过多时锁定标签仍可见；锁定标签保留 `×` 和全部关闭命令，仍可正常关闭，回退
  之前的关闭保护；解锁后标签成为未锁定组第一个，固定区标签不可拖拽。锁定
  状态写入会话 DTO（旧会话缺省未锁定，恢复时归一化前缀顺序）。标签栏底部滚动条
  改为跨固定区与滚动区绘制，滑块长度按全部标签数计算、滚动范围仍只对应未锁定
  标签，锁定/解锁不改变滚动条长度。新增 `TabManager` 锁定排序/关闭包含锁定标签
  与锁定会话往返测试、UI 固定区/滚动条与标签栏对齐静态断言；
  `fmt`/`clippy`/`test --all-targets`/`build --release` 通过；
  当前平台 GUI 手工复核待项目所有者。该变更不改变路标状态、平台范围或 M9
  发布收尾。

- 2026-12-04：**修复表格下方紧邻行 Backspace 误报只读占位**。光标位于表格下方的
  空白分隔行或普通段落行首时，通用上行合并删除范围覆盖表格最后一行的换行符，
  `is_editable_range` 将其判为表格 chrome 并弹出“该块为只读占位”。现在
  `delete_backward` 先识别表格下边界：空白行删除该行自身的换行（与在该行按
  `Delete` 相同，不碰表格字节），非空段落与表格末尾虚拟空行静默无操作；
  单元格内/单元格边界的删除行为不变。新增
  `backspace_on_the_line_below_a_table_does_not_report_read_only` bridge 回归
  测试，用户指南与 W3 验收项同步补充。该修复不改变路标状态。

- 2026-12-04：**修复多个表格同时显示“新增行”条带**。悬停表格下方/末行的新增行
  条带时，其他表格下方的条带边框也会显示。根因是 `ui/app-window.slint` 用窗口级
  `table-row-hover: bool` 控制条带边框，而文档可同时含多张表格；任一新增行条带
  悬停都会点亮所有 `table-after` 行。现在改为 `table-row-hover: int` 保存悬停行
  索引，边框和 `+` 只作用于当前行（含点击后清理旧悬停）；多表格、空白行后置与
  末行回退两种条带都各只有一个可见。同步收紧 `table_actions_are_wired_in_the_ui`
  与 W3-AC15。该修复不改变路标状态。

- 2026-12-04：**表格内 Ctrl+A 改为单元格→整表→全文逐级选择**。此前首次
  `Ctrl+A` 直接选中整表。现在从光标所在单元格开始：第一次只选当前单元格内容
  （去掉管道和 padding；空单元格直接跳到整表），第二次选整表，第三次回到全文
  选择；已有选区覆盖某一级时跳过该级，不会回缩。右键菜单“全选”共用同一逻辑，
  `⋯ → 选中整表` 仍只选整表。新增 `select_all_*` bridge 测试；
  `fmt`/`clippy`/`test --all-targets`/release 通过，2026-12-04 项目所有者
  当前平台 GUI 手工验收通过。该变更不改变路标状态。

- 2026-12-04：**修复表格空白单元格/单元格边界删除误报只读占位**。在空白单元格
  内（或非空单元格内容首/尾）按 `Backspace`/`Delete` 时，单元格感知的
  `move_caret` 会跳到相邻单元格，旧代码把 `previous..cursor`/`cursor..next`
  直接交给 `apply_range`；该范围覆盖两格之间的管道与 padding，
  `is_editable_range` 判为不可编辑并弹出“该块为只读占位”。现在新增
  `table_delete_range`：只有删除范围仍位于当前单元格 padding 范围内才执行，
  空白格与内容首/尾的边界删除静默无操作；单元格内删除、框选清空、菜单/快捷键
  结构删除不变。新增 `table_delete_stays_inside_the_cell_instead_of_deleting_chrome`
  bridge 回归测试；`fmt`/`clippy`/`test --all-targets` 通过。该修复不改变路标状态。

- 2026-12-03：**修复表格单元格光标宽度/间距不一致（`**` 标记后方漂移）**。
  活动单元格按每个 Slint `Text` span 的实际字形绘制（粗体权重、Markdown 标记、
  字体回退、逐 span 取整），但 `sync_caret` 对表格行禁用了前缀实测、退回字符
  网格估算，导致单元格内不同位置及 `**粗体**` 后方文字的光标 x 与绘制文字
  不一致。现在表格行也使用隐藏的前缀测量布局：活动单元格按原始 marker span
  （含粗体/标记）生成前缀，居中/右对齐列另用整格实测宽度计算对齐偏移；空单元格
  与刚输入的尾部空格同样按绘制结果定位。新增 `table_cell_caret_measure_*` bridge
  测试与 `table_cell_caret_uses_the_measured_prefix_layout` UI 接线测试；
  `fmt`/`clippy`/`test --all-targets` 通过；真实窗口手工验收待项目所有者。
  该修复不改变路标状态。

- 2026-12-03：**修复表格方向键导航（光标不显示、无法跨格）**。上/下方向键从表格
  相邻的普通行进入表格时，跨行移动仍按原始源码行的字符列换算偏移，落点可能是
  表格管道或 padding；`sync_caret` 找不到单元格后走非表格分支，把 `caret-visible`
  置为 false，于是光标不显示。现在 `WysiwygLayout::offset_in_row_at_column` 在目标
  行为表格时按列穿过单元格网格（`table_cell_at_x` + 标记吸附），落点保证在单元格
  内容内。另修复表格内 Left/Right 无法跳到相邻格：`table_move_caret` 在内容首端
  Left 进入左侧单元格末尾、在末端 Right 进入右侧单元格开头（跳过分隔行，表格首格
  Left/末格 Right 保持），尾部空格 padding 内 Right 同样进入下一格；新增
  `table_adjacent_cell` 复用给 Tab 导航与边界跳转。新增
  `vertical_motion_into_a_table_lands_inside_a_cell`、扩展
  `table_cell_editing_geometry_and_navigation` 等回归测试；`fmt`/`clippy`/
  `test --all-targets` 通过；真实窗口手工验收待项目所有者。该修复不改变路标状态。

- 2026-12-03：**修复表格单元格内光标无法移动到 Markdown 标记外侧**。W3 的单元格
  光标运动把左右/Home/End 限制在 `table_cell_editable_start/end`（标记内侧）并在
  每次移动后吸附出标记，导致 `**test**` 单元格里光标停在 `test` 两端，无法到达
  第一个 `**` 前或第二个 `**` 后。现在 `table_move_caret` 的普通左右在单元格内容
  范围内移动，落入多字符标记时方向性地整段跳过（`**`、`](url)` 一步跨过），
  Home/End 直接到内容首尾（活动单元格本就会显示原始标记），新增
  `table_cell_arrows_reach_the_edges_around_markers`；词导航仍跳过整段标记；
  `table_cell_snap_editable_local` 保留内容首尾不再吸附，仅标记内部位置仍吸附到
  边界（粘贴、选区端点、活动格鼠标点击），`table_cell_at_x_visible` 将单元格左右
  padding 内的点击映射到内容首尾；`sync_caret` 只在标记严格内部吸附，保证绘制的
  光标与插入点一致。`fmt`/`clippy`/`test --all-targets` 通过；真实
  窗口手工验收待项目所有者。该修复不改变路标状态。

- 2026-12-03：**修复表格选区高亮与选中文字不一致**。直接原因有两类：① 表格行仍会
  绘制行级选区矩形，它按原始源码行的字符网格定位、忽略单元格 padding/管道，会在
  另一个单元格里叠出一条多余高亮（例如只选中第二格 `B` 时第一格出现一条粉色带），
  现在表格行只保留单元格级高亮；② 单元格部分高亮只在光标位于该格时绘制，反向
  拖选（选区端点仍在格内、光标在表外）会让已选文字没有高亮，高亮范围还会随拖动
  方向变化；另外，非活动格/只读预览隐藏 Markdown 标记后仍按原始源码计算几何，
  `**粗体**`、行内代码和链接的标记宽度会混入高亮，尾部未绘制的 padding 也会被
  高亮。现在 `table_cells_for_row` 在选区与单元格内容相交时绘制部分高亮，活动格用
  原始文本几何，其余格新增 `WysiwygLayout::table_cell_relative_x_visible` 按实际
  渲染（标记隐藏）的前缀计算；高亮端点截到可见内容末尾，不再覆盖尾部 padding。
  新增核心几何测试与 bridge 回归测试（行级矩形不泄漏、正反拖选对称、只读预览标记
  隐藏），`fmt`/`clippy`/`test --all-targets`/`build --release` 通过；真实窗口手工
  验收待项目所有者。该修复不改变路标状态。

- 2026-12-03：**修复表格后的普通文本被吞进表格（渲染/解析边界）**。GFM 只在空行或
  块级结构处结束表格，紧贴表体的 `**test**：内容。` 会被 `pulldown-cmark` 当作
  单格表体行，Wysiwyg 因此把它画成表格的一部分。`core::markdown::parse` 现在要求
  表体物理行仍含 `|`：首个无管道正文行结束表格（表格范围截到上一行末尾，不再包含
  该行），该行与后续仍被解析器当作表体行的内容按段落合并，行内样式与引用/列表
  嵌套保留；表头、分隔行与含管道的表体行行为不变。`remove_columns` 在去掉无外框
  管道行的最后一个分隔符时补一个空尾格 ` |`，避免该行重解析后退出表格。新增核心
  解析、Layout（普通/引用/列表）与删列回归测试；该修复不改变路标状态。本地
  `fmt`/`clippy`/`test --all-targets`/`build --release` 通过，真实窗口手工验收待
  项目所有者。

- 2026-12-03：**修复 Windows 便携包打包脚本必然失败（`Compress-Archive` 条目分隔符）**。
  Windows PowerShell 5.1 的 `Compress-Archive` 把 ZIP 条目名写成 `\` 分隔，既不符
  APPNOTE 4.4.17，也让按 `/` 比对的归档自检报告全部必需条目缺失，失败处理再清理
  暂存目录与压缩包。`scripts/package-windows.ps1` 改为用
  `System.IO.Compression.ZipArchive` 逐条写入（`/` 分隔、序数排序、固定
  2000-01-01 本地零点时间戳），自检额外拒绝带 `\` 的条目。Windows 11 amd64 上
  `-SkipChecks` 端到端打包通过：629 个条目、9 项必需条目齐全、两次运行 SHA-256
  一致，Python `zipfile` 解压目录结构正确。该变更不改变路标状态、平台范围或 M9
  发布收尾。

- 2026-12-03：**Windows 11 amd64 自动化复核完成，并修复两个 Windows 门禁问题**。
  在 Windows 11 24H2 x86_64 上执行 `scripts/check.ps1`：fmt/clippy、48 套件
  884 passed/0 failed/19 ignored、release 构建、`large_file` 与 PowerShell 语法检查
  全部通过。UI 探针覆盖 2026-12-01/02 follow-up：格式栏/只读/Wysiwyg-Source 按钮
  点击后 tooltip 更新并在移开后消失；设置对话框关闭后无 tooltip 残留；表格右侧/
  下方 `+` 条带显示 tooltip，增行/增列后无残留；标签右键第一项“重命名…”可用，
  文件实际改名且标签/路径同步，`Untitled` 第一项禁用；文件夹工作区 + 未保存文档时
  子节点按钮保持可见但禁用并显示“保存文档后可查看子节点”，活动栏不再包含查找
  图标。空白文件夹笔记行为由 `m10_7_folder_notes`、`m10_9_file_node_children` 与
  `file_service` 测试覆盖并通过。复核中发现并修复：`normalize_lexical` 改用
  `Path::has_root()`，Windows 根相对路径不再越过根生成 `\..\b`；`i18n_catalog`
  测试在 CRLF `.po` 检出的 Windows 上先归一化换行，避免误报缺少翻译。证据见
  [`evidence/windows-11-review-2026-12-03/`](evidence/windows-11-review-2026-12-03/README.md)。
  该复核是自动化 UI 探针与截图检查，项目所有者最终目视确认与 Debian 13 复跑仍待
  执行；不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-02：**标签右键菜单新增重命名（用户请求“放在第一个位置”）**。顶部标签页与
  关闭按钮右键菜单第一项新增“重命名…”，复用 M10.5 的名称对话框与 `file_ops::rename`；
  Markdown 笔记只改标题并保留后缀，附件修改完整文件名。重命名同步所有标签、最近
  文件、会话路径与目录树，正文、历史、脏状态不变；文件夹文档标签重命名对应文件夹，
  `Untitled` 与工作区根笔记禁用该命令，右键仍不切换活动标签。新增标签重命名目标
  单元测试与 UI 菜单顺序静态断言；用户指南、已知限制、M8.6 里程碑说明与 CHANGELOG
  同步。该变更不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-02：**修复点击按钮后提示语不消失（UI follow-up）**。此前 tooltip 的归属
  由“文案 + 锚点几何”推导（`TooltipHost.text == root.text` 且四个 anchor 全等）：
  格式栏开关、Wysiwyg/Source、只读开关在点击后立刻换文案，布局重排会改锚点，
  表格新增行/列的指针锚点甚至鼠标一动就变。归属一旦丢失，悬停结束时的
  `changed hovered` 就不再执行隐藏，tooltip 只能等下一个带 tooltip 的控件进入
  hover 才被清掉；若点击直接销毁控件（对话框/菜单按钮、重建的表格条带），连
  hover 退出事件都不会到达。现在每个 `TooltipSource` 在 `init` 分配稳定的 owner
  id，归属只按 id 判定；文案/placement 变化由 owner 直接更新宿主，不再重新发布
  并丢掉归属。离开控件一定调用 `TooltipHost.dismiss()`；
  `AppButton`/`IconButton`/`ToggleSwitch`/`SelectButton`/`HoverAction` 点击时也先
  dismiss，覆盖“点击即销毁控件”的场景。新增 `tests/ui_tooltip.rs` 静态断言；
  fmt/clippy/test/release 通过；当前平台 GUI 手工复核待项目所有者（脚本见
  `doc/evidence/UI-tooltip-placement/README.md` 第 6 节）。该变更不改变路标状态、
  平台范围或 M9 发布收尾。

- 2026-12-02：**桌面集成安装脚本串行化（重复 / 并发执行）**。
  `install-desktop.sh`、`uninstall-desktop.sh` 与 `scripts/install-linux-dev.sh`
  现在共用 `packaging/linux/desktop-integration.sh`（随便携包发布）：写任何文件前对
  `${XDG_DATA_HOME:-~/.local/share}/.chainnote-desktop.lock` 取独占 `flock`，默认
  **不排队**——发现已有安装/卸载在运行就提示后直接退出（退出码 75，不写任何文件），
  不再重复执行同一次安装；需要排队时加 `--wait`（上限 30 秒，超时同样 75）。
  `.desktop` 与每个图标先写目标目录内的隐藏临时文件再 `mv` 原子替换，`--uninstall`
  与安装互斥；持锁时顺带清理上次 `SIGKILL` 残留的临时文件。重复执行仍然幂等，
  并发安装/安装、安装/卸载不再交错写同一个入口；缺 helper、缺 `share/`、缺可执行
  文件仍在写入前失败。`scripts/package-linux.sh` 把 helper 打进包并纳入归档自检，
  `tests/m9_icons.rs` 增加静态断言；release.md、known-limitations 与 CHANGELOG 同步；
  证据见 `doc/evidence/desktop-installer-locking/`；fmt/clippy/test/release 与快速失败、
  并发、锁超时、卸载冒烟通过（Debian 13 x86_64）。该变更不改变应用功能、平台范围
  与 M9 状态。

- 2026-12-01：**空白文件夹笔记不再落盘（用户请求“`.<folder>.md` 无内容时自动删除”）**。
  文件夹笔记只保存有正文的内容：缺失笔记在正文为空白时 `Ctrl+S` 不再创建文件；
  已有空笔记保存时自动删除，标签保持打开并回到路径绑定的虚拟空文档；最近文件
  只记录实际存在的文件。文件节点首次创建子节点时，若源文件正文为空白，提升后
  也不再保留空的隐藏笔记。空白判定为去首尾空白后为空（仅空格/换行算空），保存
  失败仍保留原文件与脏状态。用户指南、M10.7/M10.9 里程碑、ADR-0010/ADR-0012 与
  CHANGELOG 同步；fmt/clippy/test/release 通过；当前平台 GUI 手工复核待项目所有者。
  该变更不改变路标状态、平台范围或 M9 发布收尾。

- 2026-12-01：**打包脚本加固（修复用户报告的 `install-desktop.sh` 缺 `share/`）**。
  一次未跑完的 `scripts/package-linux.sh` 留下半成品 `dist/` 目录，同时上一版
  `tar.gz` 与 `SHA256SUMS.txt` 仍在且校验通过，于是从残缺目录运行安装脚本时报
  “missing desktop integration files under …/share”。现在：图标尺寸清单收敛到
  `packaging/icons/sizes.txt`（`build.rs`、`tests/m9_icons.rs`、`scripts/gen-icon.*`、
  打包与开发安装脚本共用，`build.rs` 拒绝清单外 PNG）；`install-desktop.sh` 镜像
  包内实际图标并对称卸载；Linux 打包改为临时目录暂存 + 归档逐项自检后才发布，
  失败清理本次产物；Windows 打包先删旧 zip/校验和并在压缩后自检；开发安装脚本
  复用 `.desktop` 模板；`check.sh`/`check.ps1` 增加脚本语法检查。证据见
  `doc/evidence/packaging-hardening/`；fmt/clippy/test/release 与打包、安装、卸载、
  失败清理冒烟通过；Windows 打包脚本未在本机执行，发布前需在 Windows 11 amd64
  冒烟。该变更不改变应用功能、平台范围与 M9 状态。

- 2026-12-01：**简化“开启只读模式”提示**。工具栏只读按钮的悬停提示从
  “开启只读模式（点击 Markdown 符号不再显示原文）”改为“开启只读模式”，关闭
  提示保持“关闭只读模式（恢复编辑并显示光标附近标记）”。同步 zh_CN 翻译目录
  与 CHANGELOG；fmt/clippy/test/release 通过；当前平台 GUI 手工复核待项目所有者。

- 2026-12-01：**移除活动栏查找按钮**。按需求去掉左侧活动栏的“查找”按钮
  （`Icons.search`），文档命令组只保留新建/打开；查找仍可通过
  `Ctrl+F`/`Ctrl+H`、工具栏“更多操作 → 查找与替换”和编辑区右键“查找所选”
  打开，搜索面板本身的关闭按钮不变。用户指南与 CHANGELOG 同步；
  `tests/ui_activity_rail.rs` 更新按钮顺序并新增“活动栏不渲染查找图标”断言；
  fmt/clippy/test/release 通过；当前平台 GUI 手工复核待项目所有者。

- 2026-12-01：**新建文档后子节点按钮保持可见（UI follow-up）**。此前活动栏“子节点”
  按钮按“文档节点模式且有可用子节点”渲染；新建的未保存文档没有路径，点击新建会
  让按钮随底部面板一起消失，与 M10.7-AC3“只有无活动文件、工作区关闭或树形模式下
  按钮禁用”的约定不符。现在打开文件夹且开启节点模式时按钮始终渲染，
  `children-panel-available` 为 false 时改为禁用，并通过透明 hover 层的 tooltip
  提示“保存文档后可查看子节点”；选中态和用户开关保留，保存或切回有路径的标签后
  恢复。用户指南与 CHANGELOG 同步；`tests/ui_activity_rail.rs` 静态断言改为覆盖
  可见+禁用状态；fmt/clippy/test/release 通过；当前平台 GUI 手工复核待项目所有者。

- 2026-11-30：**默认文件夹显示改为文档节点**。`FolderDisplayMode::default()` 从
  `Tree` 改为 `Document`；新安装、旧配置缺失 `workspace.folder_display` 或值非法时
  默认打开文件夹笔记，显式 `tree` 的配置保持不变。未知值的回退提示从 `tree` 改为
  `document`；用户指南、M10.7 里程碑说明与设置默认值/旧配置回归测试同步。该变更
  不改变 P1/P2、平台范围或 M9 发布收尾状态。

- 2026-11-30：**支持平台收窄为 Windows 11 amd64 与 Debian 13 amd64**。项目所有者
  确认 v1.0 只支持这两个平台，决策见
  [ADR-0017](decisions/ADR-0017-supported-platforms.md)。macOS、Windows 10、
  Ubuntu/其他 Linux、Debian 12、glibc < 2.35 与非 x86_64 不再进入发布与验收范围；
  M9 的验收标准、发布检查表、发布说明与验证规范同步改为双平台口径。两个平台都
  必须完成干净环境、恢复演练、可访问性、SHA-256 与同 commit 包验收。历史证据与
  已完成路标中的“三平台”表述保留为历史记录，不再代表当前承诺。

- 2026-11-30：**P1、P2 验收通过并关闭**。项目所有者在当前平台（Debian 13
  x86_64 / KDE Wayland）完成 P1 相对路径/本地 Markdown 链接与 P2 文档内标题
  锚点/跨文件 fragment 的 GUI 手工验收，未附截图；P1-AC1–AC10
  与 P2-AC1–AC17 按里程碑脚本判定通过。状态改为“已完成”，证据落在
  `doc/evidence/P1-local-file-links/` 与 `doc/evidence/P2-in-document-anchors/`。
  v1.0 功能范围至此全部验收完毕，剩余工作只有 M9 发布收尾（版本号/CHANGELOG/
  Git tag、同 commit 重建包与 SHA-256、按支持矩阵暂缓的双平台验收）。

- 2026-11-29：**P2 文档内标题锚点实现完成，进入待验收**。项目所有者确认采用
  GitHub 风格 slug 并支持跨文件 `a.md#标题`。`core::markdown` 新增
  `LinkKind::Anchor`、`LinkTarget.fragment` 与统一 `split_fragment`；
  `core::analysis` 新增共享标题遍历、`HeadingAnchor`、`slugify_heading`、
  `resolve_anchor` 与点击时按需解析的 `anchor_offset`（引用块标题生成锚点，M7
  大纲仍排除；不在防抖的大纲/字数刷新中生成 slug）；`app::link_service` 返回
  路径 + 解码 fragment，插入链接归一化为 `#slug`；`Tab` 增加一次性 pending anchor，
  `load_active_tab` 消费后跳过保存滚动恢复并跳转，避免被 0 ms 滚动定时器覆盖；
  Wysiwyg 的 Ctrl/Cmd+Click、右键和中键自动支持同文档与跨文件锚点，缺失锚点只
  在状态栏提示；链接地址框输入 `#` 时列出标题与 `#锚点`，支持点击、`↑`/`↓`、
  `Enter` 填入并按标题/锚点过滤；`notes/a.md#` 读取目标 Markdown 文件（已打开
  标签使用内存，否则读取磁盘）。Wysiwyg 正文输入 `[文字](` 后输入 `#` 也会在光标
  附近显示同一标题列表，选择只替换目标 token；代码块/代码 span、只读预览和 Source
  模式不显示；标题建议列表较长时，`↑`/`↓` 选中项会自动滚入可视区域；本地路径
  没有 `#` 时提示工作区/当前目录、打开标签和最近文件中的 Markdown 文件，选择后
  插入相对路径；目录也会显示，选中后追加 `/` 并刷新内容，目录本身不作为最终链接
  目标；以 `/` 结尾的目录只列直接项（`../` 为父目录直接项）。已存在目录作为链接
  目标时映射到 `<folder>/.<folder-name>.md`，`(folder)` 与直接隐藏笔记等价。
  新增“显示文件夹笔记”设置，默认关闭；开启后文件树和文件建议显示保留笔记；
  文件建议显示非 Markdown 文件并可选择，打开时强制 Source（二进制/非法 UTF-8 报错）。
  决策见 [ADR-0016](decisions/ADR-0016-heading-anchors.md)，验收项见
  [P2 里程碑](milestones/P2-in-document-anchors.md)。自动化门禁通过；当前平台 GUI
  手工验收待项目所有者，状态保持“待验收”。

- 2026-11-28：**P1 相对路径 / 本地 Markdown 链接实现完成，进入待验收**。项目所有者
  确认范围：只支持 Markdown 文件、允许 `..` 与绝对路径、本地链接不弹确认、暂不处理
  `#` 锚点。`core::markdown` 新增 `LinkKind`/`LinkTarget`/`classify_link`；新增
  `app::link_service` 与共享 `app::local_path`（`image_service`/`image_paste` 复用）；
  Wysiwyg 本地链接经 Ctrl/Cmd+Click、右键菜单或鼠标中键经 `open_node_path` 激活
  已有标签或新建标签，外链确认流程不变；双击仍选词，普通文本中键不粘贴；
  链接插入对话框接受本地 Markdown 路径并做百分号编码；可打开链接文字下方增加
  accent 细下划线（普通行与表格单元格，跨行逐段绘制，危险协议不画线）。决策见
  [ADR-0015](decisions/ADR-0015-local-file-links.md)，验收项见
  [P1 里程碑](milestones/P1-local-file-links.md)。自动化门禁通过；当前平台 GUI 手工
  验收待项目所有者，状态保持“待验收”。

- 2026-11-27：**版本收敛为 v1.0**。移除 v1.0 之外的全部版本切片和占位版本，
  M0–M10.9 的全部能力并入唯一的 v1.0 发布切片；第 8 节未排期候选的目标版本
  统一记为 v1.0，仍不阻塞当前发布。历史 ADR、证据与更早的变更记录保留原文。

- 2026-11-27：**支持范围收窄为当前开发平台**。项目所有者决定暂不处理跨发行版
  打包/兼容性；正式支持仅为 Debian 13 x86_64 / KDE Wayland。Windows 11 x64 保留
  历史验证，Ubuntu 22.04/24.04 与 Debian 12 为 best-effort，macOS、glibc < 2.35、
  非 x86_64 不支持。M9 三平台/干净环境验收仍暂缓，M9 保持进行中；矩阵见
  `doc/README.md` 3.5。

- 2026-11-27：**M9 发布收尾可执行项完成**。Linux x64 tar.gz 从当前工作树
  重新构建（release 二进制 33,748,928 B；包大小与 SHA-256 见
  `doc/evidence/M9-portable-packages/logs/linux-package.txt`），连续两次打包字节级
  一致，并在 Debian 13 / KDE Wayland 下解压到仓库外临时目录、以隔离的 XDG/HOME
  启动，成功打开
  `fixtures/markdown/kitchen-sink.md`（Wysiwyg；8 秒后仍存活；stderr/stdout 为空；
  无 `panic.log`；SIGTERM 正常退出）。补齐 `doc/release.md` 第 7 节 0.1.0 发布说明
  与第 8 节升级/回滚，README 中英文下载段增加升级/回滚与 glibc 说明；M9 检查表
  新增 §11.1 进度。Debian 13 产物最高硬性依赖是 `GLIBC_2.35`；`GLIBC_2.39` 只是
  可选弱符号（`pidfd_spawnp`/`pidfd_getpid`），用 Ubuntu 22.04 的 glibc 2.35 与
  原生运行库执行 `ld.so --list` 只报警告并解析全部 NEEDED 库（退出码 0）。
  Ubuntu 22.04/24.04 完整 GUI 实跑、Windows 同 commit 重建、三平台干净环境验收、
  CI、安装包/签名与 macOS 包仍未完成；M9 保持“进行中”。证据见
  `doc/evidence/M9-portable-packages/`。

- 2026-11-26：**W2 Wysiwyg 软换行验收关闭**。W2-AC7 的最后缺口是 1 MB
  换行全量重建 p95 66.7 ms 高于 50 ms。`core::wysiwyg` 改为 `WrapToken` 流水线
  （ASCII 按字节、CJK 按字符，emoji/组合字符回退 grapheme）、行宽足够时跳过
  wrap mask、`style_line` 按 run/marker gap 分段；1 MB 基准改为 100 样本，并新增
  逐字符/逐 grapheme 差异测试。Debian 13 release 串行复测：1 MB 无换行 p95
  36.96 ms、换行 p95 43.10 ms、rewrap p95 4.30 ms、10 MB 打开 643.6 ms；完整
  门禁通过。W2 状态改为“已完成”，证据见 `doc/evidence/PERF-phase4/` 与
  `doc/evidence/W2/`。基准必须使用 `--test-threads=1`，并行会因 CPU 争用把
  1 MB 重建 p95 抬高到 105–122 ms。

- 2026-11-26：**3 个 UI follow-up 验收通过**。项目所有者当前平台（Debian 13
  x86_64 / KDE Wayland）GUI 手工验收通过：编辑区滚动条滑块长度稳定、活动栏与
  文件夹头部按钮分组及命中区、删除图片行保持视口首行；无肉眼可见回归，未附截图
  （`verification.md` 第 5 节按需）。状态与证据已同步。
- 2026-11-25：**编辑区纵向滚动条滑块长度稳定（UI follow-up）**。此前把
  Wysiwyg/Source 纵向滚动条拖到底部时，滑块长度会在指针下变化：
  `ListView.content-height` 是按当前已实例化行计算的平均高度估计，滚过标题、
  图片、表格或更矮的末尾留白行时该值会改变。新增桥接属性
  `editor-scroll-content-height`，由行模型发布
  `layout.total_height + tail.rows * tail.height` 的文档实际高度；`AppScrollBar`
  只用它计算滑块长度，滚动位置仍使用 `ListView` 估计，因此拖动到底部时长度
  不变且仍可到达文档末尾。新增
  `row_model_total_height_includes_tail_padding` 与 UI 接线静态断言；
  fmt/clippy/test/release 通过；项目所有者 2026-11-26 当前平台 GUI 手工复核通过
  （无肉眼可见回归，未附截图）。
- 2026-11-25：**活动栏与文件夹头部按钮优化（UI follow-up）**。活动栏按
  “文档命令（新建/打开/查找）→ 工作区/面板（打开文件夹/文件结构/大纲/子节点）→
  底部工具（Reopen/设置）”重新分组排序，前两组间加细分隔线，底部工具用
  spacer 固定；改用 `VerticalLayout`，移除 41/77/117 等绝对 y 坐标。按钮命中区改为
  44×36 px，视觉方块 30 px、图标 18 px；选中的文件结构/查找/大纲/子节点在
  活动栏左缘显示 2 px accent 竖条。“打开文档”改为文件+上箭头图标，Reopen
  改为 history 图标。无工作区时“文件结构”直接打开文件夹选择器，子节点按钮
  只在文档节点模式且有可用子节点时渲染；禁用 `IconButton` 通过透明 hover 层
  保留 tooltip，键盘焦点也显示 tooltip。文件夹头部按钮 24→28 px，根标题改为
  独立布局命中区并增加 hover，移除 `parent.width - 124px` 硬编码；大纲
  tooltip 补 `Ctrl+Shift+O`，标签栏 New tab tooltip 修正为 `Ctrl+N`。新增
  `tests/ui_activity_rail.rs`，fmt/clippy/test/release 通过；项目所有者
  2026-11-26 当前平台 GUI 手工验收通过（无肉眼可见回归，未附截图）。
  证据见 `doc/evidence/UI-activity-rail/`。
- 2026-11-25：**删除图片行保持滚动位置（P7-AC5 follow-up）**。此前在文档中部选中
  一行固定 180 px 的独立图片并删除会触发整体重建：旧实现把重建前的视口像素偏移
  直接套到新布局，图片行消失后该像素落到更靠后的源行；随后光标可见性检查又把视口
  拉回，表现为大幅跳跃。现在行项把 `ListView` 实际绘制的首个可视行及其行内偏移
  上报给桥接层，结构性编辑从该行捕获绝对源偏移，按本次编辑的 range/替换长度平移，
  重建后在 `ListView` 平均行高空间恢复并做一次首行校正，使第一行保持原来的相对
  位置；表格行/列编辑也走该路径。新增 `deleting_a_tall_image_line_keeps_the_top_source_line`、
  `scroll_anchor_keeps_the_reported_first_visual_row_and_offset`、
  `anchor_edit_mapping_handles_insertions_and_containing_deletes` 单元测试；
  自动化门禁通过；项目所有者 2026-11-26 当前平台 GUI 手工复核通过
  （无肉眼可见回归，未附截图）。
- 2026-11-22：**证据规范调整：截图改为按需**。`doc/verification.md` 第 5 节第 3 项由
  “每个路标必须留关键界面截图”改为“仅在存在肉眼可见回归时要求截图”，录屏同样按需；
  第 2.1 节、第 3 节平台说明与第 6 节 DoD 同步。可复现性改由固定 fixtures、逐项
  “通过/失败/不适用”结果与自动化门禁输出保证，截图/录屏是补充材料。存量
  `doc/evidence/` 下的截图保留为历史取证材料，不删除。
- 2026-11-22：**W3/W4/S1、P7、P9、M8.6、M10/M10.5–M10.9 与全部 UI follow-up 验收通过**。
  项目所有者确认已实现功能在当前平台（Debian 13 x86_64 / KDE Wayland）全部通过
  GUI/IME 手工验收；无肉眼可见回归，未附截图（§5 已改为按需）（P10 见下一条）。本表状态改为
  “已完成”，各 `doc/evidence/<ID>/README.md` 首部状态改为“验收通过”，对应路标文档、
  `doc/verification.md`、`doc/implementation-steps.md` 与 `README.md` 状态同步；剩余工作
  只有 M9 发布收尾（打包/CI/三平台验收），仍按 2026-11-06、2026-11-22 范围变更暂缓。
  W2 例外：GUI/IME 手工验收通过，但 W2-AC7“1 MB 换行全量重建 p95 < 50 ms”实测
  66.7 ms 仍未达标（见 `doc/evidence/PERF-phase3/`），暂留“待验收”，等性能目标确认
  （后于 2026-11-26 复测达标并关闭，见上方 2026-11-26 条目）。
- 2026-11-22：**P10 界面多语言实现完成并验收通过**。源语言为英文，简体中文作为
  `zh_CN` 翻译；Slint 通过 bundled `.po` 编译进二进制，Rust 通过
  `app::i18n::tr/trf` 使用同一套英文源串。设置新增 `language`（system / `zh_CN` /
  `en`，settings schema v2），语言切换重启后生效；默认跟随系统。`.slint` 全部
  用户文案和 `src/app`/`src/ui_bridge` 用户提示已迁移，`tests/i18n_catalog.rs`
  检查翻译覆盖与无直写中文。文档内容、文件名、路径和 Markdown 语法不翻译；
  `Source`/`Wysiwyg` 模式名在中文界面显示为「源码」/「渲染」。决策见
  [ADR-0014](decisions/ADR-0014-i18n.md)。当前平台（Debian 13 x86_64 / KDE
  Wayland）中英文 GUI 手工验收通过，无肉眼可见回归，未附截图；
  证据见 [`evidence/P10-i18n/`](evidence/P10-i18n/README.md)。
- 2026-11-22：**P9 非 Markdown 文件默认 Source（Auto/Manual）**。项目所有者确认：
  打开 `.md`/`.markdown`/`.mdown`（扩展名大小写不敏感）默认 `Wysiwyg`，其他 UTF-8
  文本文件默认 `Source`；无路径 `Untitled` 仍默认 `Wysiwyg`。模式来源区分
  Auto/Manual：手动切换后标签固定；Auto 在另存为/重命名跨越 Markdown↔非 Markdown
  时跟随新类型，同类型改名/移动保持模式。会话与崩溃快照新增 `view_mode_manual`
  （旧文件缺省 Auto）；新增设置 `editor.source_for_non_markdown`（默认开启，关闭后
  所有新打开文件默认 `Wysiwyg`），修改设置不切换已打开标签。新增
  `app::node_title::is_markdown_path`、`tests/p9_non_markdown_source.rs` 与设置接线；
  证据见 `doc/evidence/P9-non-markdown-source/`。当前平台 GUI 手工验收通过
  （打开/切换/另存为/设置开关/重启恢复，2026-11-22，无截图）。
- 2026-11-22：**Wysiwyg/Source 模式切换保持滚动位置（S1 follow-up）**。此前切换
  模式走整体重建且不恢复锚点，滚轮滚到中段后切到另一模式会回到顶部；光标在
  视口外时，“光标可见”逻辑还会把视口拉回光标。现在重建前从旧布局捕获视口
  顶部对应的绝对源偏移，安装新行模型后按新布局的真实行高恢复，并抑制同步
  光标滚动。`ScrollAnchor` 由行号/行内偏移改为绝对源偏移，避免两种布局的
  行高和行索引差异影响恢复位置。新增跨 Source/Wysiwyg 布局的锚点单元测试。
  证据待当前平台 GUI 手工验收（滚轮到中段后连续切换模式）。
- 2026-11-22：**开发期 UI 手工验收改为当前平台**。项目所有者确认不再固定以 Windows
  为开发期手工验收平台；`AGENTS.md`、本文件与 `verification.md` 改为在当前开发平台
  （2026-11-22 起 Debian 13 x86_64 / KDE Wayland）执行 UI/IME/截图验收，Windows 11
  的既有证据保留为历史记录，M9 三平台发布验收不变。新增 `scripts/capture-window.sh`
  （KDE Wayland 用 `spectacle`，兼容 `gnome-screenshot` 与 X11 `import`），P7 手工
  脚本按平台选择截图工具；此前“待 Windows GUI 验收”的状态统一改为“待当前平台 GUI
  验收”。
- 2026-11-22：**P7 第二阶段：粘贴图片文件到 `assets/`（方案 B）**。项目所有者要求
  支持从文件管理器复制图片后在应用内粘贴为 `![]()`，并固定使用 `assets/` 目录。
  新增 `app::image_paste`：仅接受 png/jpg/jpeg/gif/webp/bmp/ico/svg（大小写不敏感），
  校验文件存在、普通文件、单文件 ≤16 MB 后复制到文档同目录 `assets/`，返回
  独立图片行 Markdown；重名追加 `-2`/`-3`，空格/括号/`#`/`%` 等百分号编码并可由
  `image_service` 解析回同一路径，已在 `assets/` 内的图片直接复用；一次粘贴一个
  撤销事务，复制失败回滚本次新建文件、不修改文档。`file_service::copy_file_to_new`
  使用 `create_new` 保证绝不覆盖既有文件；`arboard` 下限提升到 3.7 以使用
  `Get::file_list`（锁文件已是 3.7.0）。剪贴板读取仍只发生在
  `ui_bridge::wysiwyg::paste`：优先文件列表，无图片时回退文本；未保存文档、
  只读块、表格单元格给出类型化提示；非图片文件忽略并提示。粘贴成功后清空文档
  作用域图片缓存，使已缓存为“缺失”的 destination 重新加载。修复空白行粘贴
  图片 Markdown 走本地增量编辑、遗漏图片元数据的问题（强制全量重建）。
  新增 `image_paste` 15 项、`file_service` 1 项、bridge 图片缓存 1 项测试，并扩展
  core 本地编辑守卫测试；fmt/clippy/test/release 通过；当前平台 GUI 手工验收待
  项目所有者。
  证据见 [`evidence/P7-local-images/`](evidence/P7-local-images/README.md) 第 8 节。
- 2026-11-22：**默认字体缺失时的等宽回退（W2/M9 follow-up）**。项目所有者反馈
  鼠标拖选时光标与高亮背景相差数个字符。根因是默认字体 `Maple Mono Normal NL NF
  CN` 未安装时 Slint 回退到平台 UI 字体（Linux 为比例字体），而选区/命中仍按
  `FontMetrics` 等宽网格估算、光标按实测前缀绘制，两者沿长行累计漂移。桥接层现在
  用既有字体度量探针识别比例回退，仅在配置仍为默认字体时自动切换到平台等宽字体
  （Windows Consolas / macOS Menlo / Linux DejaVu Sans Mono），并通过
  `Theme.editor-font-fallback` 让绘制和全部探针共用同一字体；显式选择其它字体
  的行为和警告不变。设置面板打开时通过 Slint 共享 fontique 集合解析请求族，
  字体输入下方显示渲染器实际选择的族；不存在的族名显示 SansSerif/SystemUi
  回退，默认族的平台等宽回退也会标注。Linux GUI 手工复核拖选光标/高亮一致；
  P5 完整比例字体排版仍未排期。
- 2026-11-21：**Linux Wayland 内置 fcitx5 输入桥**。KDE Wayland 下 winit/Slint
  只走 `zwp_text_input_v3`，KWin 未配置虚拟键盘后端时不会把该协议转给 fcitx5；
  新增 `app::platform::linux_ime`，在检测到 KWin 缺少输入法后端且会话总线存在
  fcitx5 时，直接通过 D-Bus 输入上下文处理组合、候选与提交，候选面板在编辑器内
  按光标定位并支持鼠标选词；提交复用隐藏输入的 `edited` 管线，因此选区替换、
  取消、表格/只读与撤销语义不变。X11、其他合成器和 fcitx5 缺失时保持原路径；
  ibus 暂不覆盖。新增键位映射单元测试；Debian 13 + KDE Plasma 6 + fcitx5 5.1.12
  本地烟测通过（普通提交、点选候选、选区替换、Esc 取消），Linux 正式 IME
  验收仍待 M9。
- 2026-11-21：**光标/行盒改用实测字体垂直度量（P5 切面）**。`EditorFontMetrics`
  增加 `descent`（Slint `font-metrics.descent` 取正），`FontMetrics` 增加
  `descent` 与唯一的 `caret_box()`（`ascent + descent`，1.2–2.0 em 限幅）；
  Wysiwyg/Source 行高取 `max(设计行高, caret_box × font-size)`，光标高度和行内
  `text_top` 共用 `caret_box`，删除 `1.2 × font-size` 与 `0.15em` 常量。Debian
  默认字体回退到 Noto Sans CJK（ascent 1.16 / descent 0.288）时，16 px 光标
  19.2→23.2 px、Source 行距 20→23.2 px；Windows 默认度量 1.17 em 仍走 1.2 em
  下限（Wysiwyg 几何不变，Source 文本顶部从 0 变成与光标顶边一致的 0.025 em，
  约 0.35 px），新增 `caret_box_tracks_the_measured_vertical_metrics`、
  `rows_grow_to_the_measured_font_box`、
  `caret_and_text_top_follow_the_measured_font_box`；Linux 上 fmt/clippy/test/release
  通过。拉丁主字体 + 更高 CJK 回退的逐行行盒仍为 P5 剩余项。
- 2026-11-20：**多平台图标素材与 Linux 桌面集成**。`ui/icon.svg` 逐尺寸渲染到
  `packaging/icons/`（16–256），Windows `.ico`、Slint 窗口图标与 Linux hicolor
  主题共用同一批位图；`build.rs` 校验各档 PNG 尺寸、`.ico` 条目与
  `ui/icon.png`/256 档一致性，漂移直接编译失败。启动时设置 XDG app id，
  `.desktop` 增加 `StartupWMClass`；Linux tar.gz 与 AppImage 都安装完整
  `share/applications` 与 `share/icons/hicolor`，另提供 `scripts/install-linux-dev.sh`
  把用户级 `.desktop` 与图标装到 `~/.local/share`，使 `cargo run` 也能显示图标。
  新增 `tests/m9_icons.rs` 与 `scripts/gen-icon.sh`；Linux 上 fmt/clippy/test/release
  通过，Windows 打包与 Wayland/X11 桌面手工验收待补。
- 2026-11-20：**点前缀文件展示仅隐藏文件夹笔记**。文件结构树与底部子节点面板
  不再跳过所有 `.` 开头条目，只隐藏当前文件夹自己的保留笔记
  `<folder>/.<folder>.md`；`.gitignore`、`.draft.md`、`.config/` 等其他点前缀
  文件/目录按普通节点显示、排序和打开。文件夹笔记的路径、打开/保存、重命名
  同步与标题映射不变；“新建子节点”的可用性改用 `file_ops::note_folder_path`
  同一规则，保留名为文件夹/附件时不可用。新建与重命名允许其他点前缀名称，
  但不能占用当前文件夹的保留笔记名（`ReservedNote`）；拖拽移动同样拒绝落入
  保留名。新增/更新树、桥接与 M10.7 集成测试，fmt/clippy/test/
  release 通过；当前平台 GUI 手工验收待项目所有者。证据见
  [`evidence/UI-dotfile-display/`](evidence/UI-dotfile-display/README.md)。
- 2026-11-20：**更多操作改为最近文件夹**。`更多操作` 溢出菜单的“最近文件”分组
  改为“最近文件夹”：打开文件夹（含 Reopen）成功后记录工作区根目录，按平台路径
  去重并受 `recent.max` 限制；点击条目重新打开该工作区、显示并展开文件结构；
  支持清除列表、启动时清理缺失目录。`TabManager` 新增独立的最近文件夹路径列表，
  重命名/移动目录时同步、删除目录时移除条目；会话 DTO 新增向后兼容的
  `recent_folders` 字段，最近文件字段继续保留以兼容旧会话但不再展示。
  新增 3 项列表/会话测试与 1 项 UI 接线测试，fmt/clippy/test/release 通过；
  项目所有者 2026-11-20 Windows GUI 手工验收通过；证据见
  [`evidence/UI-recent-folders/`](evidence/UI-recent-folders/README.md)。
- 2026-11-18：**文件结构逐级折叠当前标签目录**。标题栏定位与刷新按钮之间新增
  chevrons-up 折叠按钮；`FolderTree::collapse_active_directory` 从当前文档目录
  向上折叠最近一个仍展开的祖先，连续点击逐级折叠上级目录，已折叠目录和固定的
  根目录标题跳过；文档节点模式下文件夹笔记从所属文件夹行开始。新增 4 项树单元
  测试与 2 项桥接测试，自动门禁通过；证据见
  [`evidence/UI-folder-collapse/`](evidence/UI-folder-collapse/README.md)。
- 2026-11-18：**文件树切换标签默认保持展开状态**。切换标签默认不再调用
  `FolderTree::reveal`，文件树的展开状态、可见行和滚动位置与切换前一致；活动高亮
  只更新当前可见行，活动文件位于折叠目录时不误高亮其他行。新增设置
  `workspace.reveal_active_on_tab_switch`（界面“切换标签展开”，默认关闭），
  开启后恢复自动展开，并在布局后把活动节点滚动到可视区中央；最近文件、文件
  对话框、工作区节点、恢复草稿等显式打开始终展开目标祖先。文件结构标题栏新增
  定位按钮，手动展开当前标签文件的祖先并滚动到其行，不受该设置影响；无工作区路径、
  工作区外或没有可见节点时在错误条提示。新增 bridge 回归测试
  `switching_to_a_nested_tab_keeps_the_tree_collapsed` 与
  `tab_switch_setting_reveals_the_nested_file_when_enabled`，更新 M10/M10.7 文档、
  README 与实现步骤说明。
- 2026-11-19：**P7 图片行直接编辑与 Backspace 修复（follow-up）**。图片行不再
  属于只读块：未激活时仍显示缩略图/占位卡片，光标进入后显示原始 Markdown，可
  输入、删除、Enter、Backspace、格式化、链接和查找替换；离开后若仍解析为独立
  图片则恢复缩略图。从图片下一行按 Backspace 不再触发“该块为只读占位”，图片
  源编辑触发完整重解析；表格/HTML/front matter/引用定义仍只读，W4 每标签只读模式
  仍阻止所有编辑。新增 core、控制器、编辑/往返测试，Windows GUI 冒烟确认输入与
  Backspace 无错误条；fmt/clippy/test/release 通过，证据见
  `doc/evidence/P7-local-images/` 第 7 节。
- 2026-11-19：**W2 鼠标跨行拖选卡死修复**。拖选由被按下行的 `TouchArea`
  持有鼠标抓取，活动行标记换行重置行模型或自动滚动把该行移出虚拟化视口都会
  销毁它，后续 Move/Up 不再送达。指针按下/拖动期间改为延迟标记换行与自动
  滚动，释放后统一应用；保留按下行相对偏移拖选（不依赖 `ListView` 的平均
  行高虚拟 content-y），表格按目标表横向偏移命中；Cancel 也结束手势，任务
  复选框/链接点击保持视口。新增 core 拖选映射测试与 UI 接线测试，
  fmt/clippy/test/release 通过，项目所有者于 2026-11-19 手工复核通过；
  拖选期间不再自动滚动，越过视口继续拖动会选中屏外行并在释放时滚到最终
  光标；W2 因真实微软拼音复核仍保持“待验收”。
- 2026-11-18：**W2 选区 IME 行内预编辑**。选中纯文本后开始组合输入时，先把选区
  从临时布局替换为 preedit，后续文本与换行随组合宽度移动，不再被覆盖层遮住；
  提交/取消时恢复原选区与文本，controller 文档/撤销历史仍只在提交时改变。
  表格单元格、跨可视行或含 Markdown 结构的选区继续走覆盖层；直接提交非空
  preedit 的平台路径单独处理。新增 core 选区能力判断、bridge 布局往返测试，
  fmt/clippy/test 通过；真实微软拼音选区复核仍待项目所有者。
- 2026-11-16：**节点标题与物理文件名分离（M10.7 follow-up）**。文件结构树、
  底部子节点面板、标签页和窗口标题统一使用节点标题：大小写敏感地隐藏小写
  `.md`/`.markdown`，文件夹名与附件后缀不变；同级冲突时文件夹保留裸标题，
  冲突文件显示完整物理名；排序按标题、大小写敏感。新建/重命名笔记改为
  “标题 + 固定后缀”，物理路径、会话、最近文件和链接不变。新增
  `app::node_title` 唯一实现与单元测试，更新 M10/M10.5/M10.7 文档及
  `tests/editor_controller.rs`；fmt/clippy/test/release 门禁通过，Windows
  截图见 `doc/evidence/UI-node-titles/`。ADR 见
  `doc/decisions/ADR-0011-node-titles.md`。
- 2026-11-16：**文件结构树行移除类型图标（M10 follow-up）**。左侧文件夹树不再为
  目录/文件绘制 folder/file 图标，名称从原图标列开始；chevron、30 px 行高、12 px
  缩进、活动卡片、右键菜单、拖拽落点与展开/折叠行为不变。更新
  `tests/m10_folder_sidebar.rs` 的 UI 接线断言以锁定行内无类型图标；
  fmt/clippy/test/release 门禁通过；Windows 截图见
  `doc/evidence/UI-folder-tree-plain-labels/`。
- 2026-11-17：**Wysiwyg 斜体与光标附近标记修复（W1 follow-up）**。工具栏在空光标
  插入 `**` 占位后，首个输入字符会强制重解析，`*文字*` 立即显示斜体；行内增量
  编辑在删除/替换改变强调 flanking（如 `*foo *`、`_ foo_` 删空格、`**foo**` 内边缘
  插空格）时回退全量解析，不再保留旧 span。`visible_markers_for_caret` 改为检查
  所有与光标相接的 span，并跨越连续标记组寻找相邻样式，修复缩进强调、标题/
  列表/任务正文左边界只显示块前缀、不显示行内 `*`/`**` 的问题。新增 core 与
  UI 桥接测试；CJK 真正倾斜仍为 P6（无 italic face，仅色调辅助）。
- 2026-11-16：**W2 行内 IME 组合输入（W2/IME follow-up）**。预编辑框最初参与行内
  布局会把行尾拼音裁掉、行首正文推走；中间版本改为覆盖层，但拼音不占真实位置。
  现在普通行首次非空 preedit 通过 `WysiwygLayout::apply_local_edit` 临时插入布局，
  当前行重新换行、后续行移动，后续字母用 UTF-8 公共前后缀做局部 diff；提交/
  取消反向删除，controller 文档/撤销/脏状态不变。`RichRow` 暴露逐可视行的
  `preedit-x1/x2/visible`，UI 在正文背后画组合高亮；隐藏 IME 输入保持原文/
  光标，提交前静默还原真实布局，指针偏移从预览映射回文档。选区替换、表格
  单元格和无法增量应用的组合回退到覆盖层（含行尾左移）。新增 core/bridge/
  UI 静态测试，fmt/clippy/test/release 通过；`CHAINNOTE_WYSIWYG_PREEDIT`
  Windows 截图为行首/行尾 1100×760、行首 800×600 与 150%。真实微软拼音
  组合/提交/取消仍待项目所有者复核。证据见 `doc/evidence/W2/README.md`
  第 18–19 节与 `ime-preedit-inline-*.png`。
- 2026-11-17：**M10.9 文件节点与子节点创建**。普通 Markdown 文件首次创建子节点或
  子节点时提升为文件夹节点：`foo.md` 变为 `foo/.foo.md`，并创建 `foo/bar.md`；
  文件与文件夹行及文件结构空白区共用节点右键菜单；支持新建同级节点；子节点面板 `+` 可触发；
  已有文件夹无隐藏笔记时采用，冲突时拒绝；首次创建不额外显示转换说明；附件保持叶子。见
  [ADR-0013](decisions/ADR-0013-file-node-children.md)；fmt/clippy/test/release
  门禁通过，当前平台 GUI 手工验收待项目所有者。
- 2026-11-17：**文件夹笔记统一为点前缀隐藏名（M10.7 follow-up）**。普通子文件夹与
  工作区根目录统一使用 `<folder>/.<folder-name>.md`；扫描器按 `.` 前缀跳过，
  隐藏笔记不再作为子节点出现；树形模式右键文件夹新增“打开”。
  旧可见同名笔记 `<folder>/<folder-name>.md` 不再识别。见
  [ADR-0012](decisions/ADR-0012-hidden-folder-notes.md)；fmt/clippy/test/release
  门禁通过，当前平台 GUI 手工验收待项目所有者。
- 2026-11-16：**M10.7 文件夹文档与底部子节点面板**。设置新增“树形 / 文档节点”；
  文档节点模式保留树层级和 chevron，主行打开隐藏文件夹笔记
  `<folder>/.<folder-name>.md`；缺失笔记打开路径绑定的 clean 空文档，首次保存才原子创建；
  页面底部新增当前文件夹文档的直接子节点只读面板，由左侧活动栏“子节点”按钮开关（图标与大纲区分），普通文件
  无子节点时显示空状态，每行左侧名称、右侧前 50 个可见字符，中间分割线默认居中可拖动；文件夹重命名同步笔记与标签路径。fmt/clippy/test/release 通过；Windows
  GUI 手工验收待项目所有者。ADR 见 `doc/decisions/ADR-0010-folder-documents.md`，
  证据见 `doc/evidence/M10.7-folder-notes/`。
- 2026-11-16：**W4 只读预览**。每标签新增锁形只读按钮；只读时 Wysiwyg 普通行不再显示 Markdown 标记，点击/选择不再切回原文，图片保持缩略图/占位、表格单元格保持渲染样式、增行/增列 `+` 隐藏；输入、格式化、链接、任务、表格结构、撤销/重做与替换被拒绝，Source 隐藏 IME 输入同样只读，保存/另存为/关闭保护/选择/复制/查找保留。`WysiwygLayout` 新增只读状态并在进入时清除 active caret、按隐藏标记重排；控制器在替换文档时重置只读。新增核心/控制器/桥接测试，fmt/clippy/test/release 通过；当前平台 GUI 手工验收待项目所有者。证据见 `doc/evidence/W4-read-only-preview/`。
- 2026-11-15：**Wysiwyg 复制不再带入块级前缀（W1 follow-up 修复）**。复制/剪切
  仍输出选区对应的 Markdown 源字节并补全行内标记（`**bold**`、`` `code` ``、
  `[link](url)`），但不再把标题/列表/引用/任务前缀补进剪贴板：在 `# title`
  中选中 `title` 复制得到 `title`，选中整行源码仍得到 `# title`；标题内选中
  粗体得到 `**bold**`，尾随 ATX 结束标记（`##`）也不会混入。新增
  `markdown_text_for_range_omits_block_prefixes_from_partial_blocks` 并更新
  既有剪贴板断言；fmt/clippy/test 通过，证据见 `doc/evidence/W1/README.md`
  第 28 节。
- 2026-11-15：**Wysiwyg 复制行内标记边界审计（W1 follow-up 修复）**。检查标题、
  段落、列表、引用、Setext、链接（含引用式/自动链接）、图片、HTML 占位、行内/围栏
  代码、删除线、表格、脚注引用与转义后，确认块级前缀已全部排除；发现并修复相邻
  行内结构互相借用标记（如 `[a](u)[b](v)` 复制 `a` 多带 `[`、`**bold**`+`` `code` ``、
  `~~a~~**b**`）、嵌套强调产生不配对标记、跨行强调与引用式链接需整文档解析、
  以及选区从转义标点开始时丢失反斜杠。新增 `core::markdown::inline_construct_ranges`
  流式提取跨越选区的行内结构，`WysiwygLayout::clipboard_bounds` 仅在结构可见内容
  全部选中时扩展到完整源码；隐藏转义反斜杠随选区进入剪贴板（选区结束在转义标点
  之前时排除），`cut_range` 同步扩展剪切删除范围避免残留 `\`。表格保持原始源码
  复制、只读占位/代码块行为不变。
  新增 5 个 core 测试（相邻标记、嵌套/跨行、引用式链接与转义、剪切范围、结构区间）；
  fmt/clippy/test/release 通过，证据见 `doc/evidence/W1/README.md` 第 29 节。
- 2026-11-15：**UI 调色板改为黑红（Crimson Noir / Ember Light，非路标）**。浅色改为
  白画布 + 墨黑正文 + 血红 `#c1121f` 强调（白字与红字均 6.22:1），深色改为近黑
  `#0b0a0a` 画布、`#131011` 外壳与 `#ef4444` 强调，中性色统一带淡红底调；深色
  `on-accent` 改为近黑 `#120a0a`，使强调红同时胜任按钮填充与画布链接文字。
  `danger` 与 `accent` 同族，靠明度与填充样式区分（深色偏橙 `#ff7a68`、浅色
  `#991b1b`），IME 预编辑保留琥珀，选区改为低饱和血红。语义 token 名称与数量（42）、
  控件绑定与浅/深/跟随系统切换均未变；`tests/m9_theme.rs` 新增 accent
  hover/pressed、链接、danger 按下态与焦点环对比度断言。fmt/clippy/test/release
  通过，Windows GUI 截图（浅/深工作区、未保存确认框、设置对话框）与像素采样一致；
  证据见 `doc/evidence/UI-crimson-palette/`。已知限制：红色焦点环在含多个红按钮的
  对话框中与破坏性按钮易混，后续可改中性焦点环或把 danger 改为实心填充。
- 2026-11-15：**M10.6 文件夹拖拽移动**。文件树支持按住左键拖动文件/文件夹到
  目录行，6 px 阈值区分点击与拖拽；源行变暗，浮动卡片跟随指针，合法目标显示强调色
  背景与焦点边框。松开后先弹出移动确认框，显示源名称与目标相对路径；取消/`Esc`
  不改变文件系统，确认后才执行 `fs::rename`。校验与执行共用 `file_ops::check_move`/
  `move_entry`，拒绝自身/子文件夹、同父目录、同名大小写冲突、非目录与缺失源；悬停
  校验按目标路径缓存。移动后同步标签/最近文件/会话，迁移目录展开状态并自动展开目标；
  Wysiwyg 活动路径变化后重建以重新解析相对图片。跨卷移动直接报错，不产生部分复制。
  新增 4 个 `file_ops` 单元测试与 `tests/m10_6_folder_drag_move.rs` 集成/UI 静态测试；
  fmt/clippy/test/release 通过；当前平台 GUI 手工验收待项目所有者。证据见
  `doc/evidence/M10.6-folder-drag-move/`。
- 2026-11-15：**记录 P8 结构化编辑毫秒级增量方案（未排期，不改变验收状态）**。
  新增 [`wysiwyg-incremental-plan.md`](wysiwyg-incremental-plan.md)：把
  `Row` 的全文绝对坐标改为块相对坐标 + `BlockIndex`，按脏块窗口增量 parse/
  layout/meta，消除 10 MB 结构化编辑的全文 parse（约 213 ms）、全量 layout
  （约 396 ms）、analysis（约 128 ms）和 O(行数) 平移（普通回车约 23 ms）。
  方案给出 P0–P4 顺序、脏窗口表、目标（段落标记 1–5 ms、普通回车 1–3 ms、
  小块结构 2–10 ms）与差分测试/回退要求；只记录方案，不进入 v1.0 范围。
- 2026-11-15：**性能第三阶段（非路标）**。`Row.table` 装箱、单可视行内联，
  内联 run 归属叶子 block 并在 block 结束后释放；`build_owned_with_font_wrap`
  逐块消费 `MarkdownDoc`，不再同时持有完整解析模型与全部 block/run span。
  10 MB 工作集峰值 309.9–318.7 MB → **250.3 MB**（m9 ≤300 MB 达标），核心打开
  约 625 ms，`Row` 256 B → 224 B。恢复快照按 revision 去重、序列化/原子写移到
  worker；查找 session 缓存编译正则；图片缓存改为 128 MB 解码字节预算；新增
  10 MB rewrap 基准（约 64 ms）。fmt/clippy/test/release 与 m9 基准通过；
  真实 GUI 内存与恢复强杀时序待验收。证据见 `doc/evidence/PERF-phase3/`。
- 2026-11-15：**性能第二阶段（非路标）**。Wysiwyg 表格单元格普通文本改为只
  重解析当前表格行并更新列宽/表格宽度/滚动几何，不再全文重建；顶层空行首字符、
  单 span 选区替换、普通段落/Source 行回车也进入局部路径。`LayoutEdit` 增加
  表格行刷新与视觉行插入信息，软换行回车不 reset `ListView`；控制器只读范围
  按 byte delta 平移。release 基准：1 MB 表格单元格 0.03–0.04 ms p95、
  普通回车 2.4–2.8 ms、选区替换 0.005–0.008 ms；10 MB 表格单元格
  0.07–0.08 ms、普通回车 26 ms p95。
  含标记/链接/表格结构/引用式链接的编辑仍回退全量。fmt/clippy/test/release
  通过；10 MB 内存峰值约 310–319 MB 仍超 300 MB 目标，GUI 冒烟待 W2/W3
  验收。证据见 `doc/evidence/PERF-phase2/`，剩余瓶颈见
  [`performance-bottlenecks.md`](performance-bottlenecks.md)。
- 2026-11-15：**性能第一阶段（非路标）**。修复 `core::wysiwyg::is_single_image_line`
  对每一行遍历全部 `inline_runs` 的二次扫描：1 MB `parse + layout` 553.9 ms →
  50.5 ms，10 MB 核心打开 85.9 s → 约 0.68 s（应用内完整重建约 0.8 s）。富文本重建改为复用同一次 parse 计算
  大纲/字数，消除结构编辑/切标签后约 211 ms（10 MB）的第二次 parse；F3/Shift+F3
  与查找查询变化只更新现有布局选区并滚动，不再重建；未换行行直接构造单可视行
  slice。fmt/clippy/test/release 与 release 基准通过；10 MB 工作集峰值 312.8 MB
  仍高于 300 MB 目标，W2-AC7 的 50 ms 全量重建 p95 当前为 50–56 ms，均保留为
  后续阶段。证据见 `doc/evidence/PERF-phase1/`，剩余瓶颈见
  [`performance-bottlenecks.md`](performance-bottlenecks.md)。
- 2026-11-15：**M8.6 标签页关闭右键菜单**。顶部标签页/关闭按钮支持右键菜单，仅提供关闭、关闭其他标签页、关闭左侧标签页、关闭右侧标签页、关闭所有标签页；五个关闭命令始终显示；右键只记录目标标签，不切换活动标签。批量关闭复用 M8 Save/Discard/Cancel 流程，全部决策完成后统一移除，Cancel/Save 失败中止；“关闭所有标签页”保留窗口并留下空白 Untitled，单个关闭最后一个标签仍关闭窗口。新增 `CloseScope::Tabs`、TabManager 批量关闭测试与 UI 静态检查；fmt/clippy/test/release 通过，证据见 `doc/evidence/M8.6-tab-close-menu/`。
- 2026-11-15：**M10.5 文件夹右键菜单与文件操作（P0+P1）**。文件树新增文件/目录/空白区
  右键菜单：打开、默认应用打开、文件管理器定位、复制绝对/相对路径、刷新、关闭文件夹；
  新建文件/文件夹、重命名、移入系统回收站。右键只设置上下文高亮，不切换活动标签；
  重命名同步更新标签/最近文件/会话，目录重命名迁移展开状态；删除前阻止脏标签，
  删除后关闭受影响的干净标签并清理恢复快照。名称校验、大小写冲突、回收站（Windows
  `SHFileOperationW`、macOS `~/.Trash`、Linux freedesktop Trash）集中在
  `app::file_ops`/`app::platform`。自动化门禁通过；当前平台 GUI 手工验收待项目所有者。
  后续修复：任一右键菜单打开时，在编辑器行、文件树、标签页或菜单项上继续右键，
  会先关闭当前菜单并在同一窗口坐标重新派发右键，因此编辑器/文件树/标签页菜单
  可以直接互相切换，不再被全窗口遮罩吞掉。
  证据见 `doc/evidence/M10.5-folder-context-menu/`。
- 2026-11-14：**右键“格式/插入”拆分与插入表格（W3 follow-up）**。格式二级菜单
  仅保留行内与段落/列表/引用格式；新增“插入”二级菜单提供链接、代码块与
  2×2 表格。`core::markdown::insert_table` 在空行替换、非空行后插入并保证空行
  分隔，光标落在首个表头单元格，整次插入为一次撤销事务。新增 core/控制器/
  UI 静态测试与 GUI 截图；fmt/clippy/test/release 通过，证据见
  `doc/evidence/W1/README.md` 第 27 节。
- 2026-11-14：**行内格式包含 Markdown 标记（W1 follow-up）**。选区边界切到
  强调标记组、或只把一对标记的一侧纳入选区时，先扩展到完整样式 run/标记对，
  再在最外层添加新标记；选区内部已有目标样式标记时先归一化，避免
  `~~~~a~~ ~~b~~~~` 和 `**~~bold** ...~~` 之类的重复/断裂标记。选区从块级
  前缀（`# `、`- `、`> `、任务标记）开始时，前缀也进入标记；只选正文时
  仍保留前缀在标记外。严格位于长样式 run 内部的选区保持精确范围，仍允许
  嵌套格式。新增/更新 core 与控制器测试；fmt/clippy/test/release 通过，
  证据见 `doc/evidence/W1/README.md` 第 26 节。
- 2026-11-13：**W2 按可见标记动态换行**。非活动行把隐藏的
  Markdown 标记视为 0 宽，按渲染文本换行；活动行按显示源码重排，链接标签
  整体、可见 URL 在视口边缘按字素断行。`WysiwygLayout` 保存活动 caret，
  `set_active_caret` 只重排受影响源行；`sync_caret` 在标记显隐变化时保持
  视口锚点。新增 4 个 core 测试；fmt/clippy/test/release 通过，release
  `rewrap_1mb` p95 13.8 ms；Windows GUI 冒烟通过，项目所有者复核待完成。证据见 `doc/evidence/W2/README.md` 第 17 节。
- 2026-11-13：**编辑区右键菜单扩展（W1/W3 follow-up）**。右键不再只在选区内
  提供两个复制命令：新增剪切/粘贴、撤销/重做、表格感知的全选、查找所选、
  “格式”打开二级菜单选择行内/段落格式；链接目标提供打开/编辑/复制地址/移除，表格目标提供
  下方插行/右侧插列/删除行列/选中整表，任务行提供完成状态切换。桥接层保存
  命中目标的 offset/visual/列号，菜单位于选区外时先折叠光标到点击处；光标/
  选区/IME 仍共用既有几何。新增 `remove_link` core 事务、上下文目标单元测试
  与 UI 静态接线测试；fmt/clippy/test/release 通过，Windows GUI 冒烟覆盖
  选区/链接/任务/表格菜单，项目所有者复核待完成。证据见
  `doc/evidence/W1/README.md` 第 25 节。
- 2026-11-13：**W2 CJK 避头尾（局部规则；UAX #14 暂缓）**。
  `core::wysiwyg::wrap_ranges` 增加 CJK 行首/行尾禁则：闭标点不开始可视行、
  开标点不结束可视行；断点候选先于溢出判断记录，闭标点放不下时悬挂在当前行；
  代码块、ASCII 标点和 Markdown 标记保持原换行规则。新增 4 个 core 测试；
  `scripts/check.ps1` 通过，release `rewrap_1mb` p95 19.0 ms；当前平台 GUI
  手工复核待项目所有者。完整 UAX #14 会新增 URL/ASCII/Markdown 标记断点，
  记录为暂缓方案（ADR-0007 第 3、5 节；证据 `doc/evidence/W2/README.md` 第 16 节）。
- 2026-11-12：**S1 Source 虚拟化实现完成（Windows；待真实 IME 复核）**。
  Source 改用 `WysiwygLayout::build_source` + `WysiwygRowsModel` + 共享
  `ListView`/隐藏 IME 输入；移除 500 行窗口提示、上一窗/下一窗与旧原生
  `TextInput` pane。新增 plain row/软换行/增量编辑/选区 core 测试与
  `source_1mb_build_and_incremental_edit` release 基准（1 MB/55,291 行构建
  12.1 ms，增量 p95 0.284 ms）；Windows GUI 冒烟覆盖输入、跨行拖选、Ctrl+A
  全文选择、查找、粘贴/撤销、制表符、800×600 软换行与模式切换。真实微软拼音
  复核待项目所有者；同日修复 Source 光标对齐（字体度量变化同时重建 Source；plain 行 `text-top = 0`、光标高 `1.2 × font_size`、宽度 1 px）；2026-11-13 修复带圈数字 `①` 的 East Asian Ambiguous 宽度（JetBrains Mono 缺字时按 CJK fallback 2 cell 计算，Source/Wysiwyg 共用）；同日按 ADR-0008 方案 A 将非表格行光标 x 改为可见行前缀的 Slint 实测宽度，并在 ADR-0008 第 6 节记录方案 C（统一布局源，未排期），证据见 `doc/evidence/S1-virtual-source/`。
- 2026-11-12：**Wysiwyg IME 候选窗跟随真实行高（W2 follow-up）**。隐藏
  `TextInput` 此前用 `ListView` 的平均行高坐标系（`caret-y + content-y`）定位，
  标题/表格/图片使平均行高与真实行高产生累计偏差，行越靠下候选窗/预编辑框
  离可见光标越远。现在光标行把自己的真实视口 y 上报到 `caret-viewport-y`，
  隐藏输入绑定该值，并在滚动/重排后重新发送 IME 光标区域；新行先以行内偏移
  作为种子。release Windows 冒烟中顶层行偏差 0，表格区行 23/37 分别为
  60.74/106.86 px；fmt/clippy/test/release 通过。证据见
  `doc/evidence/W2/README.md` 第 15 节与 `ime-anchor-trace.txt`；真实微软拼音
  复核仍待项目所有者，W2 保持“待验收”。
- 2026-11-12：**Wysiwyg 选区右键复制菜单（W1 follow-up）**。选中文本后在选区内
  右键弹出上下文菜单，提供“复制”和“以纯文本复制”；“复制”沿用 Markdown 源文本，纯文本复用
  `selected_display_text`（跳过隐藏标记；表格按可见单元格输出 Tab 分隔文本并
  跳过对齐行，只读占位沿用原文），右键不改动
  选区，菜单外点击或 `Esc` 关闭。新增 bridge 纯文本断言与 UI 静态接线测试；
  fmt/clippy/test 通过，隔离 `APPDATA` 的 Windows GUI 冒烟将选中 `粗体` 以纯文本
  复制为 `粗体`，证据见 `doc/evidence/W1/README.md` 第 24 节。
- 2026-11-12：**Wysiwyg 复制/剪切改为输出 Markdown 源文本（W1 follow-up）**。
  复制/剪切不再跳过语法标记：选区对应源字节会写入剪贴板，且当选区正好覆盖
  完整可见片段时自动补全相邻标记组（例如 `**bold**`、`[link](url)`、标题/
  列表/引用前缀），部分选区仍保留精确源字节；表格选区继续复制原始表格字节，
  Source 模式保持精确源码。查找框初始查询仍取可见文本。新增
  `core::wysiwyg::tests::markdown_text_for_range_keeps_markers_and_completes_whole_runs`、
  `markdown_text_for_range_spans_rows_and_keeps_intermediate_markers`；
  `ui_bridge::wysiwyg::tests::clipboard_text_uses_markdown_source_only_in_wysiwyg_mode`
  覆盖 bridge 的 Wysiwyg/Source 分派；fmt/clippy/test 与隔离 `APPDATA` 的
  Windows GUI 冒烟通过（选中渲染粗体复制为 `**粗体**`），证据见
  `doc/evidence/W1/README.md` 第 23 节及 `copy-markdown-source.png/.txt`。
- 2026-11-11：**Wysiwyg 引用 lazy continuation 渲染修复（W1/W2 follow-up）**。
  `>` 引用下一行没有空行且没有 `>` 标记时，CommonMark 会把它折叠进引用；布局
  此前继承解析器的 quote depth，导致普通文本出现引用竖线、底色和缩进。现在
  Wysiwyg 的引用深度只取源行实际写出的 `>` 标记：无标记行回到正文列，嵌套续行
  只显示本行显式层级，带标记的引用/代码行保持原层级。自动化测试与
  fmt/clippy/test/release 通过；回归见
  `core::wysiwyg::tests::lazy_quote_continuations_without_markers_use_the_text_column`。
- 2026-11-10：**标签栏滚轮横向滚动（UI follow-up，非路标）**。标签条溢出时，
  普通纵向鼠标滚轮在标签栏上映射为横向滚动；横向滚轮仍交给 Slint `ScrollView`，
  `Shift+滚轮` 在 Windows 上走同一横向映射。标签点击、拖拽重排、关闭按钮和活动
  标签自动定位不变。
  新增 `tab_wheel_target` 3 项边界测试与 1 项 UI 静态检查；Windows debug GUI
  冒烟（12 个标签）确认滚动与滚动后标签点击正常。证据见
  `doc/evidence/M8.5/README.md` 第 12 节及 `tab-wheel-before/after.png`。
- 2026-11-10：**W2 点击光标就近字形边界**。点击字符左半部分定位到该字符左侧，
  右半部分定位到右侧；命中按 grapheme 中点吸附，非 ASCII 文本不再拆开组合字符/
  emoji 序列，隐藏标记与表格单元格复用同一实现。自动化测试与 fmt/clippy/test 通过；
  证据见 `doc/evidence/W2/README.md` 第 13 节；当前平台 GUI 复核待项目所有者。
- 2026-11-11：**W3 自动换行下的每表独立横向滚动条（UI follow-up）**。
  `WysiwygLayout` 为每张表分配稳定序号并给出可视宽度/滚动上限；
  `ui/controls.slint` 新增横向 `AppHScrollBar`，只在最后一条非分隔行绘制。
  拖动底部条、横向滚轮或 `Shift+滚轮` 只平移当前表；点击/拖选/双击/链接悬停
  会补偿表偏移，光标移动时当前表自动平移使光标可见；行模型重建按表源行起点
  保留各自偏移，切换标签重置；关闭自动换行回归编辑区横向滚动。新增
  `fixtures/markdown/table-wide.md`、800×600 拖前/拖后截图与核心/bridge 测试；
  fmt/clippy/test/release 门禁通过。证据见 `doc/evidence/W3-table-rendering/`。
- 2026-11-09：**Wysiwyg 块级左缘 + 活动行 inline 前缀（W1/W2 follow-up）**。
  按参考 `o1/o2/o3`：非活动行隐藏标题/列表/引用前缀，正文/标题文本、代码卡
  背景、引用竖线/底色共用左缘 X；代码/引用正文约 X+16，列表符号/正文约
  X+11/X+30。光标所在行（`o2` 状态）在 X 显示真实 `#`/`- `/`> ` 前缀，
  标题/列表/引用的第 0 条可视行从纯文本列 `PADDING_X` 开始，后续文本
  按原始 Markdown 前缀单元格推进，与 Source 缩进一致；标题文本右移，
  列表/引用正文回到 Source 缩进。只有当前行变化；引用竖线/普通列表圆点
  在前缀可见时隐藏，任务列表保留复选框（raw `- [ ] ` 仍只在光标到达
  前缀时显示）；点击软换行列表项的任意一行都会激活整个列表项：第 0 条可视
  行显示 inline 前缀，续行从前缀后的文本列开始、与首行正文左对齐；活动
  源行切换时刷新旧/新列表项的全部可视行（2026-11-10 修正），整体缩进；
  Up/Down 跨可视行补偿行首差异；
  换行点仍按原始列宽计算。去掉 marker gutter/`lead-shift`，`ListView`
  恢复居中；`QUOTE_INDENT=16`、`LIST_INDENT=30`、`CODE_INDENT=16`，
  行背景从 `editor-block-left` 开始。fmt/clippy/test/release 通过；证据见
  `doc/evidence/W1/README.md` 第 19 节。
- 2026-11-08：**新增 W3 Wysiwyg 表格渲染（实现完成，待验收）**。GFM 表格按
  表头/分隔行/表体渲染为浅灰网格，透明表头、30 px 行高，保留列对齐与行内样式；
  表格右侧 16 px 条带居中 `+` 增列、下方 16 px 条带居中 `+` 增行，边缘不显示 `−` 删除按钮，通过一次控制器事务完成，保留引用/列表前缀与
  Markdown 字节；单元格可直接在 Wysiwyg 内编辑（活动格显示原始标记、点击可见文字
  跳过标记、Tab/Enter/箭头导航、`|` 转义、行内格式/链接/查找替换/撤销/保存），
  跨格选区支持复制；部分框选 `Delete` 清空内容，整行/整列框选删除结构，表头整行提升下一表体行，整表框选或表格内 `Ctrl+A` 选中整表后删除整表；宽表在自动换行下仍可横向滚动。
  分隔行/仅剩一列时受保护；表头行的菜单删除仍受保护；跨格批量输入/粘贴、
  列宽拖动、合并单元格不在范围；真实微软拼音复核待项目所有者。fmt/clippy/test/release 门禁与 Windows GUI 点击/保存/撤销冒烟通过；证据见
  `doc/evidence/W3-table-rendering/`，手工脚本见 `doc/milestones/W3-table-rendering.md`。
- 2026-11-08：**新增 M10 文件夹侧边栏（实现完成，待 GUI 验收）**。新增
  `app::folder_tree` 懒加载目录树、左侧可调宽侧边栏、工具栏 **Folder** 与
  `Primary+Shift+K`、`Primary+Shift+B` 显示/隐藏；点击目录展开/折叠，点击
  所有可见文件（不限扩展名）在新标签打开或激活同路径标签，活动文件高亮并在切换
  标签时自动展开祖先目录；关闭文件夹保留最近根路径，工具栏 **Reopen** 可一键恢复，
  重启后仍可用；刷新手动重扫，跳过符号链接（2026-11-20 起点前缀项仅跳过
  文件夹自身笔记），单目录上限 2000 项；会话保存
  根路径、上次文件夹与侧边栏可见性；左侧行沿用大纲的 30 px 行高、chevron 展开图标、
  folder/file 图标与 12 px 层级缩进，活动行使用白色浮起卡片。8 项树单元测试与 6 项集成/UI 接线测试；
  fmt/clippy/test/release 门禁通过。证据见 `doc/evidence/M10/`，手工脚本见
  `doc/milestones/M10-folder-sidebar.md` 第 6 节。
- 2026-11-08：**Obsidian 风格 UI 刷新（非路标）**。外壳改为活动栏 + 文件侧栏 +
  中央页签/面包屑/居中写作栏 + 大纲；新增默认隐藏的上下文格式栏和右上角溢出菜单，
  侧栏使用 folder/file 图标与白色浮起选中卡片；浅/深色调色板改为白色画布、
  低对比灰色侧栏和紫色强调色，页签/活动栏/格式开关统一使用中性白色高亮，活动栏查找
  按钮支持再次点击关闭，编辑区纵向滚动条靠近大纲侧栏，查找/替换面板仅占中央编辑区，
  脏状态改用圆点。
  不改变文档/文件/标签/会话/IME 业务行为；fmt/clippy/test/release 通过，证据见
  `doc/evidence/UI-obsidian-refresh/`。
- 2026-11-08：**新增候选任务 P7（WYSIWYG 本地图片显示）**。第一版只支持独立
  图片块 `![alt](relative.png)` 的缩略图，基于文档目录解析本地路径，拒绝
  远程/`data:`/`file:`/UNC；固定图片行高、缓存/失败降级，不改变 Markdown 往返。
  图片编辑、行内图片、自然尺寸、拖放/粘贴插入列为后续阶段；未排期，不阻塞 v1.0。
- 2026-11-10：**P7 第一阶段实现完成、待验收**。`Block::Image` 保留
  destination/title/raw destination；新增 `app::image_service`（文档目录解析、
  绝对路径、百分比解码、Windows 反斜杠原始路径回退、URI/UNC/设备路径拒绝、
  16 MB 上限）；独立图片行及被 CommonMark 折叠进段落的 image-only 行固定
  180 px、`ImageFit.contain`，
  文档作用域缓存 8 项/32 MB 编码/32 MP 解码，切换文档或 Save As 清空；图片行背景
  与编辑器一致且不画只读警告条，点击图片行显示原始 Markdown 并可编辑源码；
  缺失/损坏/远程图片降级为 alt 占位。Windows GUI 截图冒烟与 fmt/clippy/test/release
  门禁通过；证据见 `doc/evidence/P7-local-images/`。行内图片、自然尺寸、刷新与插入
  仍不在第一阶段范围。
- 2026-11-08：**新增候选任务 P6（CJK/无 italic 字形的真正倾斜）**。当前
  `font-italic` 对 Latin 生效，CJK fallback 字体无 italic face，因此保留
  `text-muted` 色调降级；P6 依赖 P5/等效 shaping 层，要求 advance、基线、
  光标/选区/IME 几何不变，并补 ADR/里程碑与三平台验收；未排期，不阻塞 v1.0。
- 2026-11-08：**Wysiwyg 交互增强（W1 follow-up）**。任务复选框从只读改为可点击
  切换（`core::wysiwyg::task_toggle`、`EditorController::toggle_task_at`）；
  复制/剪切在 WYSIWYG 中输出选区对应的 Markdown 源文本（2026-11-12 起由
  `WysiwygLayout::markdown_text_for_range` 实现；完整可见片段补全周边标记，
  部分选区保留精确字节，只读占位仍复制原文）；列表/引用中 Enter 自动续写前缀
  （`quote_continuation`），空引用行再次 Enter 由 `empty_quote_exit` 退出引用；
  查找框优先用可见文本作为初始查询。同时修复引用渲染：子块 span 从 `>`
  前缀之后开始时不参与行首 context，导致引用竖线/缩进缺失；现从源行前缀恢复
  quote depth 与嵌套 kind，按层级生成竖线。引用标记改用普通“光标到达前缀才
  显示”规则：光标在正文时隐藏 `>` 且只画竖线；光标到达前缀或空引用
  行时显示 `>` 并隐藏该行竖线，避免二者重复（2026-11-09 起活动行
  含正文光标即显示 inline 前缀并随之前移）。后续补齐 1–3 个前导空格引用、
  列表项内引用的渲染/续行，以及 4 空格缩进代码不被误识别为引用。
  同轮补充：删除线按 span 几何绘制贯穿线，无斜体字形的 CJK 用色调辅助区分；
  front matter 与引用/脚注定义改为可见只读占位，行内脚注引用保持可见；
  有序列表 Enter 自动编号；删除/插入/粘贴项、行合并、格式化/缩进等结构改动后，
  同一层级列表从首项编号自动重排后续项（删除首项重置为 1；同一历史事务，保留
  嵌套、引用前缀和 `.`/`)` 分隔符，跳过代码块/只读占位，支持 lazy continuation）；
  空列表项 Enter 退出列表。`renumber_ordered_lists_after_edit` 覆盖编辑后重排，
  列表内容纯输入不触发扫描。后续补齐：代码块行不触发列表/引用 Enter、Backspace
  和块级格式；Wysiwyg 查找替换 current/all 走编号重排且保持一次撤销；深层
  list→quote→list 续行保留完整前缀，嵌套有序项参与重排。
  新增/扩展 `tests/wysiwyg_editing.rs` 测试（任务、复制、续行、前导空格/列表内
  引用、深层嵌套、查找替换编号、列表编号/首项重置/退出、元数据占位、斜体/
  删除线 UI 接线），W1 支持矩阵与已知限制、README/CHANGELOG 已同步；证据见
  `doc/evidence/W1/` 第 12–18 节。
- 2026-11-18：**front matter 边界修复（W1 follow-up）**。front matter 识别统一到
  `core::markdown::front_matter_range`，由 `MarkdownDoc::front_matter()` 在解析时
  记录一次；首尾围栏必须位于列 0，YAML 块标量里的缩进 `---` 不再提前闭合，
  缩进开头的 `---` 按普通 Markdown 规则/Setext 处理，未闭合块降级为普通 Markdown。
  Wysiwyg 元数据行不再继承列表/引用缩进，也不再把 YAML 里的管道行渲染成表格；
  大纲与字数统计跳过元数据，YAML 注释 `# ...` 与闭合围栏形成的 Setext 标题不再
  进入大纲。只读占位错误文案统一为 `app::editor_controller::READONLY_BLOCK_ERROR`，
  并补充 front matter/引用定义。新增 `fixtures/markdown/front-matter.md`；
  fmt/clippy/test/release 门禁通过；证据见 `doc/evidence/W1/` 第 30 节。
- 2026-11-18：**front matter 折叠面板（W1 follow-up）**。`RowKind::FrontMatter`
  与 `RawHtml` 分离；所有 front matter 默认折叠为**一行**折叠面板头（左右
  `Theme.color.border` 分割线、左侧 `Front Matter · N 行`、右侧 chevron，整行点击
  展开/折叠，头部悬停 `surface-muted`），标题/闭合围栏不绘制但保留字节；不提供
  编辑按钮（编辑走现有 Source 切换）；隐藏行保留原文、span、source range 与
  visual line，仅绘制高度为 0，`Row.hidden` 参与命中测试与光标移动（水平越界
  回退、上下跳过折叠块、折叠前把隐藏区的光标移出、恢复光标/选区在隐藏区时移到
  面板头并保持折叠、查找命中隐藏区自动展开），折叠后重算内容宽度避免隐藏长行产生
  横向滚动；
  展开状态按文档 serial 记忆，不同标签/文档重置为折叠。fmt/clippy/test/release
  通过；证据见 `doc/evidence/W1/` 第 31 节。
- 2026-11-08：**W2 Wysiwyg 普通输入改增量更新**。单行普通文本插入/删除不再每次
  全文 `markdown::parse`、全量重建 `WysiwygLayout` 或 `notify.reset()` 整个
  `ListView`；只更新受影响行、后续行偏移和对应 Slint 行通知。结构编辑
  （回车、标记字符、跨行选区、格式化、撤销/重做）仍走全量重建。`Document`
  增量维护 `LineIndex` 与字符计数，格式化/链接命令复用只读范围缓存，标签模型
  仅在标题/脏状态/活动页变化时刷新。release 基准：1 MB 增量布局 p95 0.07 ms
  （原全量约 44 ms），10 MB 增量布局 p95 1.9–3.7 ms；`cargo fmt`/`clippy`/
  `test --all-targets`/`build --release` 通过。证据见
  `doc/evidence/W2/incremental-edit.txt` 与 `doc/evidence/W2/README.md` 第 12 节；
  剩余瓶颈见 [`performance-bottlenecks.md`](performance-bottlenecks.md)。
- 2026-11-07：**移除 M5 分栏预览面板**。删除 `PreviewRow`/`preview_model`、
  会话 `preview_*` 字段、预览定时器/搜索自动隐藏逻辑和旧 `tests/markdown_preview.rs`
  （链接确认测试迁移到 `tests/link_confirmation.rs`）；Markdown 解析模型保留给
  WYSIWYG/统计。新增非等宽字体检测与可关闭警告（探针增加 `i`，与 space/cell 比较）；
  完整比例字体排序列入后续候选 P5。修复纯英文行插入/删除中文时的行位移：span/
  预编辑 Text 改为顶部对齐 + 固定行内 offset，避免 Slint 居中行盒跟随 fallback
  ascent；默认 Cascadia Mono 14/20/28 px 稳定，Consolas 等仍有少量残余位移。
- 2026-11-07：**W2 字体度量实测修复（Windows GUI 复核）**。WYSIWYG 不再使用单一
  `char_advance` + 固定 `12/7` cell：新增 `FontMetrics`（ASCII/space/CJK/emoji/ZWJ/
  flag/VS16 em 比例）与 7 个隐藏 Slint `Text` 探针；span 宽度改为 `ceil` 对齐 Slint，
  删除 `/28` 空格修正；字母采样从 40 提高到 200，消除长行累计偏差。`cjk-emoji.md`
  行尾光标截图在 14 px / Consolas 20 px 下分别修正约 37/38 px；证据见
  `doc/evidence/W2/` 第 7 节。真实微软拼音复核仍待项目所有者。
- 2026-11-06：**W2 Wysiwyg 软换行实现完成（Windows；待真实 IME 复核）**。每个源行按视口宽度拆分为可视行，
  `ListView` 按可视行实例化；换行按含标记的原始列宽计算，光标显隐标记不重排；
  光标/选区/点击/拖选/IME 按可视行定位，上下方向键跨可视行；宽度变化 100 ms 防抖
  `rewrap`（不重解析），并按视口顶部源行/像素锚点恢复滚动（光标在视口外也不跳回顶部）；
  关闭 `editor.word_wrap` 恢复单行横向滚动。新增 core/bridge
  单元测试与 wrapped proptest；证据见 `doc/evidence/W2/`（1 MB 换行编辑 p95 43.6 ms、
  rewrap 11.4 ms、10 MB 打开 540 ms/峰值 268.2 MB）。`scripts/check.ps1` 通过；真实微软拼音续行复核待项目所有者。
- 2026-11-06：**新增 W2 Wysiwyg 软换行（v1.0 必须项）**。项目所有者确认
  Wysiwyg 自动换行为发布必须项：新增 ADR-0007（可视行模型、按原始列宽稳定换行、
  宽度变化只 rewrap 不重解析）与 `milestones/W2-wysiwyg-word-wrap.md`；
  `editor.word_wrap` 同时控制 Wysiwyg，关闭时保留 W1 单行 + 横向滚动；
  M9 发布收尾改为依赖 W2。
- 2026-11-06：**M9 非发布部分完成**。新增 `app::settings`（版本化 config.json、非法值
  回退、原子写）、最小设置界面与 `Ctrl+,`、浅色/深色/跟随系统主题、可配置字体/字号/
  自动换行、会话/恢复开关；WYSIWYG 改为延迟行模型并在布局前释放 MarkdownDoc，
  10 MB 工作集峰值从 414 MB 降至约 265 MB；新增 `tests/m9_settings.rs`、
  `tests/m9_theme.rs`、`tests/m9_reliability.rs`、`tests/m9_performance.rs`；
  设置/主题截图与性能记录见 `doc/evidence/M9/`。按项目所有者 2026-11-06 范围变更，
  打包、CI、三平台安装验收与 LICENSE 决策暂缓，M9 保持“进行中”。
- 2026-11-05：**M8.5 验收通过**。新增 `ui/theme.slint` 与 `ui/controls.slint`，
  统一颜色/字体/间距/圆角/控件高度与 hover/pressed/focus/disabled 状态；工具栏分组、
  状态栏层级、对话框、错误条和窗口化提示统一；空白编辑区不显示占位内容；
  落实鼠标光标矩阵（I-beam、Pointer、
  Grab/Grabbing、ColResize、默认箭头，不使用自定义图片光标）；WYSIWYG 链接悬停复用
  唯一行内几何；为 AC4 补充标签拖拽重排并保持活动文档身份。新增
  `tests/m8_5_ui_theme.rs` 与标签重排测试；800×600/150%/200% 截图、光标探针、
  1 MB 性能记录归档于 `doc/evidence/M8.5/`；`scripts/check.ps1` 通过。M8.5 标记
  “已完成”，下一步进入 M9。
- 2026-11-05：**M8 验收通过**。新增 `TabManager`（每标签独立文档/历史/光标/模式/滚动）、
  标签栏与 `Ctrl+T/W/Tab`、最近文件（平台感知去重、最多 10 条）、会话原子保存/恢复、
  崩溃快照（1 s 防抖、5 s 更新、启动恢复/丢弃、7 天清理）、命令行多文件打开与
  Save As 路径冲突保护。新增 `tests/m8_tab_manager.rs`、`tests/m8_session.rs`、
  `tests/m8_recovery.rs`；Windows GUI 冒烟覆盖多标签、逐标签关闭提示、会话恢复、
  强杀恢复且原文件未变化；`scripts/check.ps1` 通过。证据见 `doc/evidence/M8/`；
  M8 标记“已完成”，下一步进入 M8.5。
- 2026-11-05：**M7 验收通过**。修复大纲跳转抖动/定位、首个标题定位、文末方向
  键/回车失效与标题尾部空格光标；跳转改为原地更新光标行 + 真实行高锚点，首个
  标题分步回填到 offset 0；Wysiwyg 光标与隐藏 IME 输入使用同一 ListView 坐标系
  并夹在编辑区内。项目所有者确认真实微软拼音复核通过；自动化（120 项 lib、14 项
  M7 测试）、Windows GUI 冒烟与 canonical `scripts/check.ps1` 通过。证据见
  `doc/evidence/M7/`；M7 标记“已完成”，下一步进入 M8。
- 2026-11-04：**M7 导航与写作辅助实现完成，待 IME 复核**。新增
  `core::analysis`（大纲/字数/阅读时间）、行内多行格式化与块级格式/缩进纯函数、
  控制器大纲跳转与事务 API、右侧可分级折叠大纲面板、块级工具栏与快捷键、
  状态栏词数/阅读时间；新增 `tests/m7_navigation_formatting.rs` 与
  1 MB 分析性能探针。自动化、Windows GUI 冒烟与 800×600 布局通过；
  大纲移至右侧并支持按层级折叠；Wysiwyg 选区/光标按渲染 span 取整宽度计算，
  修复中文/行内代码混合标题末尾光标落入 glyph 的问题；Setext 标题行选中时
  显示下方的 `=`/`-` 下划线；修复滚动到底部后首次点击大纲标题未定位的问题；
  大纲跳转按 ListView 缓存平均行高单次定位并恢复编辑器焦点，避免抖动；
  输入标题后大纲按 200 ms 防抖更新；
  点击表格/图片/HTML 只读占位不再因错误条改变布局高度而位移。
  真实微软拼音复核待项目所有者确认。证据见 `doc/evidence/M7/`。
- 2026-11-04：**W1 WYSIWYG MVP 完成并验收通过**。主应用新增每页
  `Wysiwyg`/`Source` 切换、光标附近标记显示、其余隐藏、格式化与链接事务、
  表格/图片/HTML 只读占位、隐藏 IME 输入桥、查找/替换与撤销/剪贴板集成；
  新增 `tests/wysiwyg_editing.rs`，1 MB GUI 重建 p95 约 30.9 ms、内存约 103 MB。
  自动化门禁、Windows GUI 冒烟、真实微软拼音复核与项目所有者验收均通过。
  证据见 `doc/evidence/W1/`；M7 已实现，证据见 `doc/evidence/M7/`，待 IME 复核。
- 2026-11-03：**M5.5 WYSIWYG 原型完成并验收通过**。新增 `core::wysiwyg`
  行级富文本布局/命中/选择模型、控制器全文/范围编辑 API、
  `examples/spike_wysiwyg_editor` 原型、Markdown 往返与 1 MB 性能证据；
  键盘/选择/撤销/剪贴板/滚动/查找/模式切换/只读占位已通过 Windows GUI 冒烟。
  预编辑文本改为前缀/预编辑框/后缀三段布局，修复标题开头输入遮挡已有字符的问题。
  真实微软拼音候选窗/组合输入由项目所有者手工复核通过，M5.5 标记完成；
  下一步进入 W1 WYSIWYG MVP。证据见 `doc/evidence/M5.5/`。
- 2026-11-02：**WYSIWYG 架构确定**（ADR-0006）：自定义富文本、禁止 WebView、
  目标 v1.0、每页 `Wysiwyg`/`Source` 切换且不并排。新增 W1 WYSIWYG MVP；
  M5.5 原型进行中，M7 改为依赖 W1。
- 2026-11-02：**WYSIWYG 提升为主要产品目标**（ADR-0005）。M6 源码语法高亮取消；
  新增 **M5.5 WYSIWYG 架构与可行性**决策门；M7 依赖改为 M5.5；WYSIWYG 目标版本和
  v1.0 切片待 M5.5 重新基线化。
- 2026-11-02：**G5 验证完成，M6 进入阻塞**。原生 `TextInput` 无行内 token 着色 API，
  `StyledText` 只读，覆盖层被 M6/ADR-0001 拒绝；ADR-0004 推荐 C（降级/推迟高亮），
  待项目所有者确认。验证证据见 `doc/evidence/M6/`。
- 2026-11-02：**M5 Markdown 解析与实时预览验收完成**，状态改为“已完成”。
  新增复制/粘贴焦点恢复、`Ctrl+Insert`/`Shift+Insert`、软换行可见渲染；
  独立 `[]`/`[x]` 保持普通文本。证据见 `doc/evidence/M5/`。
- 2026-11-02：记录产品范围变更（同日后续更新：WYSIWYG 提升为主线，见上一条）：
  最终产品形态为 **WYSIWYG**；相对路径/本地文件链接、文档内锚点链接和 WYSIWYG
  曾排入后续候选 P1–P3，不进入当时的 v1.0。
- 2026-11-02：**M5 Markdown 解析与实时预览实现完成**，状态改为“待验收”。
  新增 `core::markdown`（稳定块/行内模型、源范围、CommonMark/GFM 子集解析、链接白名单）、
  `pulldown-cmark` 正式依赖、10 个 Markdown 夹具与快照、控制器预览缓存与链接确认状态、
  50/50 可拖动分栏、`ListView` 块级虚拟化、150 ms 防抖与链接确认框。
  Windows 截图、1 MB 解析 23.2 ms、<=256 KB/1 MB 预览内存（约 77 MB）见
  `doc/evidence/M5/`。M5 待最终人工复核。
- 2026-11-02：**M4 编辑命令层验收完成**，状态改为“已完成”；项目所有者复核
  AC10/AC11（查找/替换交互与 `Primary+Z` 单历史），证据见 `doc/evidence/M4/`。
  M5 Markdown 解析与实时预览随即启动。
- 2026-11-02：记录**跨窗选择/复制**的处理现状：未作为独立路标或验收项列入
  M7/M8/M8.5/M9；M6 是唯一自然解决点，需在 G5 决策中明确 A/B/C，默认继续作为
  已知限制。详见 M6 3.1。
- 2026-11-02：**M4 编辑命令层实现完成**，状态改为“待验收”。新增 `core::history`、
  `core::search`、控制器集成、Undo/Redo 与 Find/Replace 查找栏、`Primary+Z/Y/F/H`、
  F3/Shift+F3、Esc；Windows 冒烟与 1 MB 搜索记录见 `doc/evidence/M4/`。
- 2026-11-02：**M3 单文档编辑器验收完成**，状态改为“已完成”。Windows IME 候选窗
  跟随录屏与正式 p95 仪表按项目所有者确认转为 M9 复核项；M3-AC8/AC15 同步调整。
  M4 编辑命令层进入“进行中”。
- 2026-11-02：新增 **M8.5 UI 打磨与鼠标光标**（位于 M8 与 M9 之间），明确设计 token、
  组件状态、鼠标光标矩阵和 800×600/150%/200% 视觉验收；M9 依赖改为 M8.5。
- 2026-11-02：M3 单文档编辑器实现完成（控制器、窗口化编辑区、原生对话框封装、
  未保存保护、状态栏/错误条），进入“待验收”；证据见 `doc/evidence/M3/`。
- 2026-11-02：**暂时移除 CI 环节**。M0–M8 不再以三平台 CI 作为门禁；开发期只在本机运行
  质量门禁，M0/M1 依本地证据转为“已完成”；M0-AC11/AC12、M1-AC10 及 M2–M8 中的 CI
  验收项标记为“暂缓”，保留 ID 以便 M9 前恢复；M9 的跨平台验证改为“CI 或手工/VM 流程”。

## 7. 当前状态

- 规划文档：完成；
- 代码：M0–M5、M5.5、W1、W2、M7、M8、M8.5、W3/W4/S1、P7、P9、P10、M8.6、
  M10/M10.5–M10.9 与全部 UI follow-up 已验收通过（含 2026-11-25 的滚动条滑块、
  活动栏分组、删除图片行滚动锚点，2026-11-26 验收；W2 于 2026-11-26 关闭）；
  P1 相对路径/本地 Markdown 链接与 P2 文档内标题锚点/跨文件 fragment 已于
  2026-11-30 验收通过并关闭；M9 非发布部分完成，M9 整体仍为“进行中”
  （打包、CI、三平台验收暂缓）；
- 本地验收：Windows 11 x64 上 fmt/clippy/test/release/窗口冒烟通过（历史）；2026-11-22
  起开发机为 Debian 13 x86_64，门禁与后续 GUI 验收在当前平台执行；M0–M5、M7、W1、
  M8、M8.5、W2/W3/W4/S1、P7、P9、P10、M8.6、M10 系列与 UI follow-up 已完成验收
  （最近一批为 2026-11-30 的 P1/P2 验收；此前为 2026-11-26 的 W2 性能复测与
  3 个 UI follow-up）；
- M2 证据：`doc/evidence/M2/` 已有截图、交互记录、debug/release 性能数据；M2 已完成；
  M3 窗口化后 1.1 MB 源码峰值约 94.9 MB；M2 的 1 MB 预览 211.8 MB 已由 M5 的
  块级虚拟化降至约 77 MB（编辑后峰值 113.7 MB）；
- M3 证据：`doc/evidence/M3/` 已有控制器测试、UI 截图、未保存保护/错误/换窗/1 MB
  内存与输入数据；M3 已完成；IME 候选窗跟随录屏与正式 p95 仪表转为 M9 复核项；
- M4 证据：`doc/evidence/M4/` 已有 126 个自动化测试、Windows 查找/替换/撤销截图、
  800×600 与 150% 布局、1 MB 搜索 0.8 ms 与 1 MB UI 搜索截图；M4 已完成；
- M5 证据：`doc/evidence/M5/` 已有 176 个自动化测试、10 份模型快照、kitchen-sink/
  表格/代码/中文/HTML/图片/链接确认/分栏拖动/隐藏/800×600/150% 截图、
  1 MB 预览截图、1 MB 解析 23.2 ms 与预览内存约 77 MB（编辑后峰值 113.7 MB）；
  M5 已完成；
- 跨平台矩阵：v1.0 仅 Windows 11 amd64 与 Debian 13 amd64；双平台 CI 门禁按
  2026-11-02 变更暂缓；
- 验证节奏：开发期只在当前开发平台（2026-11-22 起 Debian 13 x86_64）运行门禁和
  手工验收；Windows 11 amd64 验收在 M9 收尾补齐；
- M5.5 证据：`doc/evidence/M5.5/` 已有自定义行级富文本原型、kitchen-sink/代码/表格/
  只读占位/中文/emoji/800×600/150%/1 MB/选择/粘贴/撤销/查找/链接确认/未保存截图、
  Markdown 往返测试、1 MB GUI 重建 p95 33.9 ms 与工作集 103.8 MB；
  项目所有者真实微软拼音候选窗/组合输入复核通过；
- W1 证据：`doc/evidence/W1/` 已有 Wysiwyg/Source 切换、格式化/链接、只读占位、
  IME 输入桥、查找/撤销/剪贴板、1 MB 性能与真实微软拼音复核；W1 已完成；
- M7 证据：`doc/evidence/M7/` 已有大纲/格式化/字数测试、Windows 截图、1 MB 分析 p95 约 38 ms；
  项目所有者真实微软拼音复核通过，M7 已完成；
- W2 证据：`doc/evidence/W2/` 已有换行开关、续行预编辑探针、跨行拖选、
  跨源行/非首行选择高亮修复前后截图、方向键折叠选区截图、Shift 键方框
  修复前后截图、滚动锚点、800×600/150%/200% 截图与 1 MB/10 MB 性能记录；
  2026-11-22 项目所有者当前平台 GUI/IME 手工验收通过（无肉眼可见回归，未附截图）；
  W2-AC7 于 2026-11-26 复测达标（1 MB 无换行 p95 36.96 ms、换行 43.10 ms、
  rewrap 4.30 ms、10 MB 打开 643.6 ms），证据见 `doc/evidence/PERF-phase4/`；
- 支持范围（2026-11-30，ADR-0017）：正式支持仅 **Windows 11 amd64** 与
  **Debian 13 amd64 / KDE Wayland**；macOS、Windows 10、Ubuntu/其他 Linux、
  Debian 12、glibc < 2.35 与非 x86_64 不支持；矩阵见 `doc/README.md` 3.5；
- M9 证据：`doc/evidence/M9/` 已有设置/浅色/深色截图、设置/主题/可靠性/性能测试、
  10 MB 打开约 480–490 ms 与工作集峰值约 265 MB、20k 行 24.1 MB、10×1 MB 标签 22.4 MB；
  `doc/evidence/M9-portable-packages/` 新增 2026-11-27 Debian 13 门禁（46 套件 789
  passed/0 failed）、重建包（SHA-256 见证据日志）、解压启动截图与日志；当前包硬性
  要求 glibc 2.35+（2.39 为弱符号）；双平台干净环境/CI/安装包/签名暂缓，M9 仍为
  “进行中”；
- UI 调色板：2026-11-15 起浅色/深色为黑红两套（Ember Light / Crimson Noir），
  语义 token 与主题切换机制不变，证据见 `doc/evidence/UI-crimson-palette/`；
- P10 界面多语言：英文源 + `zh_CN` 翻译、设置语言项、Rust `tr/trf` 与
  `tests/i18n_catalog.rs` 已实现，当前平台中英文 GUI 验收通过（2026-11-22，
  无截图，证据见 `doc/evidence/P10-i18n/`）；
- UI follow-up（2026-11-25 实现）：编辑区滚动条滑块长度稳定、活动栏与文件夹头部
  按钮分组、删除图片行保持视口首行；自动化门禁通过，项目所有者 2026-11-26 当前
  平台 GUI 手工验收通过（无肉眼可见回归，未附截图）；活动栏证据见
  `doc/evidence/UI-activity-rail/`，图片行锚点见 `doc/evidence/P7-local-images/`
  第 9 节；
- Windows 11 复核（2026-12-03）：在 Windows 11 24H2 amd64 上跑完整
  `scripts/check.ps1`（48 套件 884 passed/0 failed/19 ignored），并用隔离配置的
  release 构建完成 tooltip、标签重命名、活动栏/子节点按钮、表格条带 UI 探针；
  空白文件夹笔记由集成测试覆盖。复核修复 `normalize_lexical` 的 Windows 根相对
  路径越界和 `i18n_catalog` 的 CRLF 误报；证据见
  `doc/evidence/windows-11-review-2026-12-03/`。项目所有者最终目视确认与 Debian 13
  复跑仍待执行；
- 下一步：P1/P2 已于 2026-11-30 关闭，v1.0 功能范围不再有未验收项；剩余为 M9
  发布收尾——Debian 13 上的版本号/CHANGELOG/Git tag、同一 release commit 重建
  包与 SHA-256 校验，以及按支持矩阵暂缓的 Windows 11 amd64/Debian 13 amd64
  干净环境验收、CI、安装包/签名；M9 可执行的发布收尾（Debian 13 重建/冒烟、发布说明/
  升级回滚、检查表进度）已于 2026-11-27 完成；M6 源码高亮不排期；
- v1.0 后：按第 8 节评估 P4（源码高亮实验）与 P5（非等宽/比例字体的完整
  WYSIWYG 排版）、P6（CJK/无 italic 字形的真正倾斜）；P7 本地图片显示第一阶段与
  第二阶段（粘贴图片文件到 `assets/`）均已验收，行内图片/自然尺寸/刷新仍待评估；
  WYSIWYG 由 M5.5 主线决定。

## 8. 后续候选需求（未排期）

> WYSIWYG 已提升为主线（ADR-0005），不再是候选。P1、P2 已于 2026-11-30 验收
> 通过并关闭；其余需求尚未排期，目标版本统一记为 v1.0，但不代表已承诺进入本次
> 发布或时间；进入实现前必须补里程碑文档/ADR 和验收标准。

| 编号 | 候选需求 | 目标版本 | 前置条件 | 状态 |
| --- | --- | --- | --- | --- |
| P1 | [相对路径 / 本地 Markdown 链接](milestones/P1-local-file-links.md) | v1.0（2026-11-28 进入实现） | 路径解析与安全 ADR；用户确认；M8 多标签路径上下文 | 已完成（2026-11-30 验收通过，无截图；证据见 `doc/evidence/P1-local-file-links/`） |
| P2 | [文档内标题锚点](milestones/P2-in-document-anchors.md) | v1.0（2026-11-29 进入实现） | 复用 M7 标题/源范围；GitHub 风格标题 ID 与重复标题规则（ADR-0016）；跨文件 fragment | 已完成（2026-11-30 验收通过，无截图；证据见 `doc/evidence/P2-in-document-anchors/`） |
| P3 | ~~WYSIWYG 编辑器~~ | 已提升为主线 | 由 M5.5 决策；不再是候选需求 | 已提升 |
| P4 | 源码语法高亮（实验） | 待定 | 仅在 WYSIWYG 架构允许或 Slint 提供可编辑富文本后评估 | 未排期 |
| P5 | 非等宽/比例字体与 fallback 基线的完整 WYSIWYG 排版 | v1.0（未排期） | 方案 C：统一渲染/布局源（Slint 前缀测量扩展到换行/选区/命中，或引入 shaping 引擎）；当前精确交互仍要求等宽/网格兼容字体，比例字体只保证显示/编辑；S1 已实现可见光标前缀实测，2026-11-21 光标/行盒改为实测 ascent+descent 与 ten-line line-box，换行/选区/命中与回退墨迹剩余项未排期 | 未排期 |
| P6 | WYSIWYG CJK/无 italic 字形的真正倾斜 | 待定（依赖 P5） | 字形 shaping/合成斜切能力；保持 advance/基线/光标/选区/IME 不变；ADR 与验收基线 | 未排期 |
| P7 | [WYSIWYG 本地图片显示](milestones/P7-local-images.md) | v1.0（第一/二阶段已交付；剩余项未排期） | Markdown 图片目标保留；app 路径解析/加载与缓存；固定高度可编辑图片行；本地安全规则；粘贴文件复制到 `assets/` | 第一阶段与第二阶段均已验收通过（2026-11-22） |
| P8 | [WYSIWYG 结构化编辑毫秒级增量架构](wysiwyg-incremental-plan.md) | 待定 | 块相对坐标/索引、增量解析/布局/meta、差分测试；10 MB 结构化编辑目标 1–10 ms | 方案记录，未排期 |
| P9 | [非 Markdown 文件默认 Source 模式](milestones/P9-non-markdown-source.md) | v1.0 follow-up（2026-11-22 指定） | `is_markdown_path`；Auto/Manual 模式来源；会话/恢复按标签保存来源；设置可关闭 | 已完成（2026-11-22 验收通过） |
| P10 | [界面多语言（i18n）](decisions/ADR-0014-i18n.md) | v1.0（2026-11-22 已实现） | 英文源 + `zh_CN` 翻译；Slint bundled `.po` + Rust `tr/trf`；设置语言项；重启生效；`tests/i18n_catalog.rs` 覆盖检查 | 已完成（2026-11-22，当前平台 GUI 验收通过） |

规则：

- P1 已按 ADR-0015 复用 M5 的链接分类/确认流程：外部链接仍确认，本地 Markdown
  链接直接打开；不得在 v1.0 内静默放开 `file:`、UNC 或系统默认程序；P2 允许已存在
  文件在应用内按 Source 打开，并继续
  复用同一 `LinkTarget` 分类，并在打开目标后按 ADR-0016 跳到标题锚点；
- P3 已提升为主线，由 M5.5 的 ADR-0006 决定实现范围；P4 不再阻塞任何路标；
- P5 未实现前只保留非等宽警告；完整比例字体不得用“近似宽度”冒充验收，
  需先补里程碑/ADR；
- P7 第一阶段只支持独立本地图片块，不加载远程/`data:`/HTML；图片源码可在
  Wysiwyg 直接编辑，行内图片保持普通可编辑源文本，HTML 仍为只读占位；第二阶段
  只处理文件管理器复制的图片文件（复制到 `assets/`），不支持剪贴板位图/截图、
  拖放或远程图片；
- M9 功能冻结不变；P1、P2 已验收通过，不改变 M9 范围；P4/P5/P6/P7 的目标版本统一为
  v1.0，但仍未排期、不阻塞当前 v1.0 发布；进入实现前必须补里程碑/ADR 并经项目
  所有者确认；
- P10 已实现英文源 + 简体中文翻译并暴露语言设置；新增语言必须先通过
  `tests/i18n_catalog.rs` 覆盖检查，不得先上线半量翻译。

> 2026-11-13 记录：默认 `renderer-femtovg` 的 font hinting/整像素 y 取整会让同字号、
> 同样式的 CJK 可见墨迹高度出现 1–3 px 差异（例如 `没`/`有`、`做`），布局 advance
> 与行盒仍一致。候选处理为 software 渲染器、patch femtovg `.hint(false)` 或改用具
> CJK 等宽字体，均未排期；像素测量与复现见
> [`evidence/W2/README.md`](evidence/W2/README.md) 7.5。

### P6：CJK / 无 italic 字形的真正倾斜（候选任务）

现状（2026-11-08）：WYSIWYG 对所有 italic span 设置 `font-italic`，但 Cascadia Mono
及常见 CJK fallback 字体没有 italic face；Slint 1.18 的 `Text` 只有
`transform-rotation`/`transform-scale`，没有 skew/shear，因此 Latin 可倾斜，CJK
主要靠 `text-muted` 色调辅助区分。这是可见降级，不是真正的斜体排版。

目标：在**不使用 WebView** 的前提下，让 CJK/无 italic 字形文本获得可见且稳定的
倾斜效果，同时保持现有 WYSIWYG 的字节精确几何。

前置条件：

- 先完成 P5 或提供等效的字形 shaping/度量层；
- 明确斜切由字体渲染层还是自绘字形实现；不得用改变字宽或旋转整行的近似冒充；
- 新增 ADR 与里程碑/验收文档，确认实现范围、字体 fallback 和回退策略。

必须验收：

1. CJK 斜体可见倾斜，不再只靠颜色区分；
2. 正体/斜体的 advance、换行点、行高和基线一致，光标、选区、链接命中与 IME
   锚点无偏移；
3. Latin 保留原生 italic 或明确 fallback；代码、链接、删除线互不破坏；
4. 800×600、150%/200%、CJK/emoji/组合字符截图与 1 MB 性能记录；
5. Markdown 保存/重开字节与结构不变；
6. Windows 11 amd64 与 Debian 13 amd64 字体 fallback 验证；任一平台不通过时必须保留
   `font-italic` + 色调 fallback，并在设置/文档中明确提示。

不采用：WebView/CSS skew、旋转整行、改变字宽、仅为截图伪造倾斜。


### P7：WYSIWYG 本地图片显示（第一阶段、第二阶段已验收）

现状（2026-11-10）：第一阶段已实现：`Block::Image` 保留 `destination`/`title`，
`app::image_service` 按文档目录解析本地路径并拒绝远程/`data:`/`file:`/UNC/设备
路径，`WysiwygLayout::Row` 携带 `ImageInfo`，独立图片行及无空行折叠的
image-only 行固定 180 px 并由 `ImageFit.contain` 显示；bridge 使用文档作用域
缓存（8 项/128 MB 解码 RGBA/32 MP 解码），
缺失/损坏/超大图片降级为 alt 占位。行内图片仍显示 Markdown 源文本；远程图片、
`data:` URI、HTML `<img>` 仍明确不加载。里程碑与验收见
[`milestones/P7-local-images.md`](milestones/P7-local-images.md)。

目标：第一版在 WYSIWYG 中显示独立图片块 `![alt](local.png)` 的本地缩略图；
未激活时显示缩略图，激活后可直接编辑图片源并保持 Markdown 往返；插入、拖放、
自然尺寸和行内图片放到后续阶段。

建议实现：

1. `Block::Image` 保存 `destination`/`title`（仅字符串，core 不访问文件系统）；
2. 新增 `app::image_service`：相对当前 `.md` 文件目录解析，支持路径安全校验和
   `slint::Image` 加载；拒绝 `http(s)`/`data:`/`file:`/UNC/设备路径；
3. `WysiwygLayout::Row` 携带图片纯数据；`ui_bridge` 的 `RowModelData` 保存
   文档目录和图片缓存，在 `RichRow` 输出 `image`、`show-image`、`image-alt`；
4. 第一阶段使用固定图片行高（如 180 px）+ `ImageFit.contain`，缺失/损坏/超大
  图片显示 alt 占位和错误提示；
5. 图片行未激活时显示缩略图，激活后显示原始 Markdown 并可直接编辑；离开后
   恢复缩略图；不改变用户未编辑的 Markdown 字节。

第一阶段必须验收：

1. 独立图片块按相对文档目录显示本地图片；
2. 远程 URL、`data:`、UNC/`file:` 路径不加载，缺失/损坏图片降级为占位；
3. 文档切换后不显示上一个文档的图片缓存；
4. 图片行可在 Wysiwyg 直接编辑，Source 仍可编辑；保存/重开 Markdown 字节与
   编辑结果一致；从图片下一行 Backspace 和图片行 Enter 不触发只读错误
   （2026-11-19 follow-up）；
5. 固定高度图片行不破坏光标、选区、滚动锚点和 IME；
6. 1 MB 文档滚动/普通图片加载无明显卡顿，并记录图片缓存上限；
7. Windows 11 amd64 与 Debian 13 amd64 路径与大小写行为测试。

不包含（第一阶段）：行内图片、自然尺寸/缩放、拖放/粘贴插入、远程图片、
HTML `<img>`、WebView。第二阶段已实现“粘贴文件管理器复制的图片文件”；拖放、
自然尺寸、行内图片、非 UTF-8 路径、图片刷新与图形化插入命令仍待评估。

#### P7 第二阶段：粘贴图片文件到 `assets/`（2026-11-22 已验收）

现状：`app::image_paste` 负责校验、命名、复制与 Markdown 转义；`arboard` 的
文件列表读取留在 `ui_bridge::wysiwyg::paste`，文本粘贴路径不变。从文件管理器
复制一个或多个图片文件后在 Wysiwyg/Source 粘贴，每个受支持图片复制到文档同目录
的 `assets/`，插入一张独立图片行 `![文件名](assets/文件名.png)`；重名自动追加
`-2`/`-3`，空格/括号/`#` 等按需百分号编码，`image_service` 能解析回原文件；
插入点在文字中时自动补空行使图片独立成段。
一次粘贴是一个撤销事务；撤销只恢复 Markdown，不删除 `assets/` 中的文件。
详细验收项与手工脚本见 [`milestones/P7-local-images.md`](milestones/P7-local-images.md)
第 5 节。

> 本任务不改变 W1/W2/M9 的已完成/待验收状态，也不进入 v1.0 发布门禁。

### P8：WYSIWYG 结构化编辑毫秒级增量架构（候选，未排期）

现状（2026-11-15）：普通输入、普通段落回车、普通表格单元格和单 span 选区
替换已走局部路径；但 Markdown 标记、列表/引用/代码/表格结构、格式化、撤销/
重做仍触发全文 `parse + layout + analysis`（10 MB 约 0.8 s），普通回车也因
逐行平移绝对坐标而有约 23 ms。

目标：把 10 MB 的常见结构化编辑降到毫秒级（段落标记 1–5 ms、普通回车
1–3 ms、小块列表/引用 2–10 ms），同时保持 Markdown 字节、光标/选区/IME/
滚动/撤销语义不变。

前置条件：

- 块级相对坐标和 `BlockIndex`（Fenwick/前缀和）替代每行全局绝对偏移；
- 脏块窗口解析 + 块级行布局缓存；
- 块级 outline/字数；
- 增量结果与全文重建的差分/property 测试；
- 允许复杂场景（引用式链接定义、超大容器、全选替换）保守回退全文。

完整架构、脏窗口表、实施顺序 P0–P4、目标数据和风险见
[`wysiwyg-incremental-plan.md`](wysiwyg-incremental-plan.md)。

本任务不改变 W2/W3/S1/M9 的验收状态，也不进入 v1.0 门禁。
