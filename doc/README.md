# ChainNote 路标文档

> 状态与更新日期以 [roadmap.md](roadmap.md) 的状态表和变更记录为准。
>
> 目标平台：Windows 10/11 x64、macOS 13+（Intel/Apple Silicon）、Linux x86_64（Tier 1，见 3.5）
> 当前正式支持：Debian 13 x86_64 / KDE Wayland（2026-11-27 起；见 3.5）
>
> 技术栈：Rust + Slint

## 1. 文档目的

本文档把一个目标拆成多个**可独立验证**的路标（Milestone）：

> 用 Rust + Slint 编写一个本地优先、支持 Markdown 的桌面文本编辑器。

每个路标都满足以下条件：

1. 有明确的、用户可见或库可见的产出；
2. 有可复现的验收命令或手工验收脚本；
3. 验收只依赖已完成的前置路标，不依赖后续功能；
4. 有证据要求，避免“代码写完但无法证明可用”；
5. 明确不做什么，防止范围悄悄膨胀。

各里程碑的完成状态、待验收项、证据与更新规则统一见 [roadmap.md](roadmap.md) 第 1、7 节和 `doc/evidence/`；
本目录不再重复逐项状态。

## 2. 产品定义

**ChainNote** 是一个本地优先的 Markdown 文本编辑器：

- 直接编辑 UTF-8 Markdown 源文件；
- Wysiwyg 富文本内联编辑/预览，或切换到 Source 直接编辑 Markdown；
- 提供可靠的打开、保存、未保存保护和撤销/重做；
- 提供本地文件夹侧边栏、大纲、格式化快捷键、多标签与会话恢复；
- 不依赖云服务，不上传文档，不采集遥测。

### 2.1 目标用户与场景

- 写技术笔记、项目文档、README 的个人开发者；
- 需要快速打开本地 `.md` 文件并预览的写作者；
- 希望使用原生桌面应用、而不是浏览器或 Electron 编辑器的用户。

### 2.2 关键假设（需在 M0 前确认）

| 编号 | 假设 | 若假设不成立的影响 |
| --- | --- | --- |
| A1 | WYSIWYG 是主要产品目标，目标 v1.0；源码模式保留为每页可切换模式 | 需要自定义富文本编辑器；v1.0 是唯一发布切片 |
| A2 | MVP 单窗口单文档，多标签放到 v1.0 | 若必须首发多标签，M8 需前移 |
| A3 | 只支持 UTF-8，不做编码选择器 | 若需 GBK 等编码，M1 需增加编码检测/转换 |
| A4 | Windows、macOS、Linux 三平台均为 v1.0 发布目标；Windows 是当前开发环境；开发期手工验收只在当前平台，M9 做三平台完整验收 | 若要求每个开发路标都做三平台手工验收，测试成本和验证范围会显著增加 |
| A5 | 禁止 WebView；WYSIWYG 使用自定义富文本编辑器 | 实现成本高；不得以 WebView 或网页内核绕过 |
| A6 | 不实现协同编辑、插件系统、云同步 | 这些会改变架构与发布节奏 |
| A7 | 平台差异通过 `app::platform` 抽象；三平台构建与 headless 测试在 M9 前补齐（CI 暂缓） | 若把平台适配拖到 M9，发布风险会显著上升 |
| A8 | 开发期（M0–M8）只在当前平台做功能/UI/IME/性能验证；M9 做三平台完整发布验收 | 若要求开发期多平台手工验收，需增加测试机器和人工验收 |

## 3. 范围

v1.0 是唯一发布版本：M0–M10.9 的全部能力都并入 v1.0 交付（2026-11-27 收敛）。
以下按能力阶段分组说明。

### 3.1 MVP 范围（M0–M5）

必须可用：

- 启动应用，打开/新建/保存/另存为 Markdown 文件；
- 单文档编辑，UTF-8，保留 LF/CRLF 与 BOM 策略；
- 未保存修改保护（关闭/打开/新建时提示）；
- 撤销/重做、查找/替换；
- 当前平台（Windows）完成 UI/功能验证；三平台构建与验证在 M9 前补齐（CI 暂缓）；
- 内存目标：空载/≤256 KB 预览 ≤100 MB，1 MB/10k–20k 行 ≤200 MB，10 MB ≤300 MB
  （测量口径见 [`verification.md` 7.1](verification.md)）；
- Markdown 解析模型（CommonMark + 选定 GFM 子集，用于 WYSIWYG/统计；M5 分栏预览面板已移除）；
- 基础状态栏（行列、字数、编码、换行符、脏状态）；
- 文件错误、非法 UTF-8、保存失败不丢数据。

MVP **不要求**：

- 源码区语法高亮（M6 已取消，降为 P4 实验）；
- 多标签、会话恢复、最近文件（放到后续范围）；
- 大纲、格式化快捷键（放到后续范围）；
- 主题/字体设置、安装包（放到 v1.0）。

### 3.2 WYSIWYG 范围（M5.5–W1–M7）

> WYSIWYG 是主要目标（ADR-0005）；自定义富文本、禁止 WebView、每页
> `Wysiwyg`/`Source` 切换（ADR-0006）。M6 源码高亮取消。

- M5.5 自定义富文本原型与 IME/选择/撤销/往返验证；
- W1 WYSIWYG MVP（已完成）：标题/强调/列表/任务/引用/代码/链接可编辑；
  HTML 只读占位，Source 可编辑；表格在 W3 中改为网格渲染并支持单元格内联
  编辑；独立本地图片在 P7 第一阶段改为缩略图，激活后可直接编辑源码（行内图片
  仍为源文本）；
- 相对路径/本地 Markdown 链接在 Wysiwyg 中打开（P1）；文档内标题锚点与跨文件
  `a.md#标题` 跳转（P2）；
- 每页模式切换，不并排显示源码和预览；M5 分栏预览面板已移除；
- 大纲面板与跳转、格式化快捷键、字数统计（M7，按 WYSIWYG 模型）；
- 源码语法高亮不再作为 v1.0 目标。

### 3.3 工作区与发布范围（M8–M10.9，含 M8.5）

- 多标签、最近文件、会话恢复、崩溃恢复（M8）；标签页右键关闭/关闭其他/左右/全部（M8.6）；
- Wysiwyg 表格网格渲染、单元格内联编辑、快速增行/增列与每表独立横向滚动条（W3）；
- 文件夹侧边栏与本地工作区浏览（M10）；
- 文件树拖拽移动，松开后确认（M10.6）；
- 标签切换/保存前检测外部修改，干净文档自动重载，脏文档不静默覆盖（M10.8）；
- 文件节点首次创建子节点时提升为文件夹节点，文件与文件夹共用节点右键菜单（M10.9）；
- UI 设计 token、统一组件状态与鼠标光标（M8.5，已完成）；
- 主题、字体、换行等设置；
- 性能、可靠性、可访问性加固；
- Windows/macOS/Linux 发布包与发布文档；
- v1.0 包含 M0–M10.9 与已进入待验收的 P1/P2 的全部已交付能力；若 M9 收尾持续阻塞，按 roadmap 第 6 节重新基线化。

本地 Markdown 链接见 [P1 里程碑](milestones/P1-local-file-links.md) 与
[ADR-0015](decisions/ADR-0015-local-file-links.md)；文档内标题锚点见
[P2 里程碑](milestones/P2-in-document-anchors.md) 与
[ADR-0016](decisions/ADR-0016-heading-anchors.md)。

### 3.4 明确非目标（不进入 v1.0）

- 显式锚点 ID（`{#custom-id}`）、HTML 锚点、脚注/Wiki 链接；
- 协同编辑、账号、云同步；
- 插件/扩展市场；
- 移动端；
- PDF/Word 导出；
- 数学公式（KaTeX）、Mermaid、脚注、Wiki 链接；
- 远程图片加载、HTML 脚本执行；
- 行号栏、代码折叠、多光标；
- 外部文件修改监视/冲突合并（v1.0 前作为已知限制）；
- 完整 IDE 能力（LSP、调试、Git 集成）。

### 3.5 跨平台支持策略

**当前支持状态（2026-11-27）**

| 平台 | 版本/架构 | 状态 | 说明 |
| --- | --- | --- | --- |
| Debian Linux | 13 (trixie) x86_64；KDE Plasma 6 / Wayland / fcitx5 | 正式支持 | 当前构建、门禁、GUI/IME 与便携包冒烟均在此平台完成 |
| Windows | 11 x64（Windows 10 未单独验证） | 历史验证 | 2026-11-15/22 有便携 ZIP、GUI/IME 证据；当前未随 Debian 13 持续复验 |
| Ubuntu Linux | 22.04/24.04 x86_64，glibc ≥ 2.35 | 尽力支持，未验证 | 加载器级兼容检查通过；完整 GUI/IME/portal 未实跑 |
| Debian Linux | 12 (bookworm) x86_64，glibc 2.36 | 尽力支持，未验证 | 满足硬性 glibc 下限；未实跑 |
| macOS | 13+ | 不支持 | 当前不产出 `.app`/`.dmg` |
| 其他 Linux | glibc < 2.35、非 x86_64、其他桌面/输入法组合 | 不支持 | 不承诺；glibc < 2.35 无法运行 |

说明：**正式支持**是当前发布承诺与验收范围；**历史验证**是有证据但未随当前平台复验；**尽力支持**不阻塞发布，问题按 best-effort 处理。下表 Tier 1 是 v1.0 的目标平台，不等于当前支持承诺。

**Tier 1（v1.0 发布目标，功能验收必须全部通过）**

| 平台 | 版本/架构 | 发布产物 |
| --- | --- | --- |
| Windows | Windows 10 22H2+ / 11，x86_64 | 便携 ZIP + 安装包 |
| macOS | macOS 13+，x86_64 + Apple Silicon（Universal） | `.app` + `.dmg` |
| Linux | Ubuntu 22.04/24.04 LTS，x86_64，glibc 2.35+ | tar.gz（可选 AppImage） |

**Tier 2（尽力支持，不作为 v1.0 阻塞项）**

- Windows ARM64；
- Linux ARM64；
- 其他 Linux 发行版（优先通过 AppImage）；
- 其他 macOS 版本。

跨平台规则：

- 三平台 CI 门禁已于 2026-11-02 暂缓：开发期只在本机运行门禁，M9 前重新评估是否恢复 CI 或改为手工/VM 流程；
- 平台相关代码集中在 `app::platform`，禁止在 UI 层直接调用 Windows-only API；
- 快捷键统一写作 `Primary`：macOS 为 `Cmd`，Windows/Linux 为 `Ctrl`；
- 配置/数据/恢复目录使用 `directories` 或等价抽象，不硬编码 `%APPDATA%`；
- 路径一律使用 `PathBuf`；Windows/macOS 的大小写不敏感与 macOS Unicode 规范化、Linux 非 UTF-8 路径都要有明确策略；
- 文件对话框使用 `rfd`，外链使用跨平台 opener，字体使用系统字体并验证 CJK/emoji 回退；
- 内部换行统一 LF，保留原文件风格；新文件默认 LF（M9 可配置）；
- **验证节奏**：开发期只在当前平台（2026-11-22 起 Debian 13 x86_64 / KDE Wayland）做门禁、手工/UI/IME/性能验收；三平台构建与 headless 测试暂缓，M9 三平台验收按 2026-11-27 支持范围收窄暂缓；
- 原子保存等 headless 行为由 M1 的自动化测试覆盖（本机）；三平台复跑与关闭行为、IME、字体、渲染等 UI 行为仍属 M9 暂缓项；
- v1.0 的 Tier 1 目标仍要求三平台产物与干净环境验收；当前支持承诺按上表，不因目标平台自动生效。

## 4. 架构约束

### 4.1 分层

```text
+--------------------------------------------------+
| ui/        Slint .slint 文件 + Rust 桥接层        |
|            - 只做展示、输入事件、对话框            |
+-------------------------+------------------------+
                          |
+-------------------------v------------------------+
| app/       控制器、文件服务、会话、设置、平台适配  |
|            - 不依赖 Slint 类型，可 headless 测试   |
+-------------------------+------------------------+
                          |
+-------------------------v------------------------+
| core/      文档模型、编辑历史、搜索、Markdown 解析 |
|            语法高亮、纯 Rust，无 UI / 无文件系统   |
+--------------------------------------------------+
```

依赖规则：

- `core` 不得依赖 `slint`、`rfd` 或直接访问文件系统；
- `app` 可以依赖 `core`，公开 API 尽量不出现 Slint 类型；
- `ui` 依赖 `app`/`core`，负责 Slint 属性绑定与事件转发；
- 文件读写集中在 `app::file_service`，便于做原子保存和故障注入测试；
- Markdown 解析结果必须是可序列化的渲染模型，便于快照测试。

### 4.2 建议的仓库形态

初期采用**单 Cargo package，同时提供 lib 与 bin**：

```text
ChainNote/
├─ Cargo.toml
├─ Cargo.lock
├─ rust-toolchain.toml
├─ build.rs                 # slint-build 编译 .slint
├─ ui/                      # .slint 组件与主题
├─ src/
│  ├─ main.rs               # 启动、窗口、事件循环
│  ├─ lib.rs                # 暴露 core/app 供测试
│  ├─ core/
│  ├─ app/
│  │  └─ platform/          # 配置目录/路径比较/快捷键/外链
│  └─ ui_bridge/
├─ tests/                   # 集成测试
├─ fixtures/                # Markdown/编码/文件系统测试夹具
├─ examples/                # 手工验收工具与 M2 原型入口
├─ spikes/                  # M2 渲染夹具/截图脚本（不进入正式构建）
├─ scripts/                 # 本地质量门禁脚本
└─ doc/                     # 本目录
```

不在 M0 就拆 workspace；只有出现独立发布或编译时间问题时再拆 crate。

### 4.3 建议依赖（在 M0 锁定版本）

| 依赖 | 用途 | 引入路标 |
| --- | --- | --- |
| `slint` / `slint-build` | UI 与构建 | M0 |
| `thiserror` | 类型化错误 | M1 |
| `tempfile`（dev） | 原子保存/文件测试 | M1 |
| `rfd` | 原生打开/保存对话框 | M3 |
| `pulldown-cmark` | Markdown 解析 | M5 |
| `regex` | 字面量搜索的大小写/整词匹配 | M4 |
| `serde` / `serde_json` | 会话、设置序列化 | M8/M9 |
| `open`（或等价 crate） | 用户确认后打开外部链接 | M5 |
| `unicode-segmentation` | 字数统计 | M7 |
| 平台环境变量（`app::platform::paths`） | 配置/恢复目录定位（APPDATA/XDG/Application Support），不新增依赖 | M8 |
| `insta`（dev） | Markdown 渲染模型快照测试 | M5 |
| `proptest`（dev） | 编辑/撤销/搜索不变量 | M4/M9 |
| `criterion`（dev） | 性能基准 | M9 |
| `cargo-deny` / `cargo-license`（工具） | 许可证审计 | M9 |
| `tracing` / `tracing-subscriber` | 日志与诊断 | M9（可提前） |

具体版本以 M0 的 `Cargo.lock` 为准，不在规划文档中写死。

### 4.4 数据流（目标形态）

```text
Slint 输入事件
   -> ui_bridge 转发命令
   -> app::EditorController
   -> core::Document / History / Search / Markdown
   -> 产生 UiState（标题、文本、状态、预览模型、错误）
   -> ui_bridge 更新 Slint 属性
```

**单一事实来源**：文档文本与脏状态由 `EditorController` 持有；Slint 控件不直接成为业务状态的唯一来源。UI 文本回传时必须做“内容相同则忽略”，防止双向绑定死循环。

## 5. 路标索引

| ID | 路标 | 核心产出 | 阶段 |
| --- | --- | --- | --- |
| [M0](milestones/M0-project-baseline.md) | 项目基线与可运行窗口 | 可构建、可启动、质量门禁 | MVP |
| [M1](milestones/M1-document-core.md) | 文档核心与文件读写 | 无 UI 的可测试文档/文件层 | MVP |
| [M2](milestones/M2-rendering-spike.md) | 渲染技术验证与架构决策 | 编辑器/预览方案 ADR 与原型 | MVP 决策门 |
| [M3](milestones/M3-editor-shell.md) | 单文档编辑器外壳 | 打开/编辑/保存/未保存保护 | MVP |
| [M4](milestones/M4-editing-commands.md) | 编辑命令层 | 撤销/重做、查找/替换 | MVP |
| [M5](milestones/M5-markdown-preview.md) | Markdown 解析与实时预览 | 解析模型保留；分栏预览面板 2026-11-07 移除 | MVP |
| [M5.5](milestones/M5.5-wysiwyg-feasibility.md) | WYSIWYG 架构与可行性 | 自定义富文本原型 + ADR-0006 | v1.0 决策门 |
| [W1](milestones/W1-wysiwyg-mvp.md) | WYSIWYG MVP | 自定义富文本、每页模式、Markdown 往返 | v1.0 |
| [M6](milestones/M6-syntax-highlighting.md) | Markdown 源码语法高亮 | 已取消（保留 G5 记录） | 已取消 |
| [M7](milestones/M7-navigation-formatting.md) | 导航与写作辅助 | 大纲、跳转、格式化快捷键 | v1.0 |
| [M8](milestones/M8-tabs-session.md) | 多标签与会话恢复 | 多文档、最近文件、恢复 | v1.0 |
| [M8.5](milestones/M8.5-ui-polish.md) | UI 打磨与鼠标光标 | 设计 token、组件状态、光标语义 | v1.0 |
| [M8.6](milestones/M8.6-tab-close-menu.md) | 标签页关闭右键菜单 | 关闭/关闭其他/左侧/右侧/全部；批量未保存保护 | v1.0 |
| [M9](milestones/M9-release-hardening.md) | 性能、可靠性与发布 | 设置、打包、基准、发布 | v1.0 |
| [M10](milestones/M10-folder-sidebar.md) | 文件夹侧边栏 | 打开文件夹、左侧树、会话恢复 | v1.0 |
| [M10.5](milestones/M10.5-folder-context-menu.md) | 文件夹右键菜单与文件操作 | 右键菜单、新建/重命名、回收站删除、标签路径同步 | v1.0 |
| [M10.6](milestones/M10.6-folder-drag-move.md) | 文件夹拖拽移动 | 拖动文件/文件夹、确认后移动、路径/展开状态同步 | v1.0 |
| [M10.7](milestones/M10.7-folder-documents.md) | 文件夹文档与底部子节点面板 | 同名笔记文档、直接子节点只读面板、树形/文档节点模式 | v1.0 |
| [M10.8](milestones/M10.8-external-change-detection.md) | 外部修改检测与保存保护 | 标签激活/保存前检查、干净重载、脏冲突、覆盖/另存为 | v1.0 |
| [M10.9](milestones/M10.9-file-node-children.md) | 文件节点与子节点创建 | 文件首次创建子节点时提升为文件夹节点；文件与文件夹共用节点右键菜单 | v1.0 |
| [P7](milestones/P7-local-images.md) | WYSIWYG 本地图片显示（第一阶段） | 独立本地图片缩略图/可编辑源码行、路径安全、缓存/降级 | v1.0 候选（未排期） |

详细依赖、发布切片和状态见 [roadmap.md](roadmap.md)；具体实施顺序与每步任务见 [implementation-steps.md](implementation-steps.md)。

## 6. 路标依赖关系

```mermaid
graph TD
    M0[M0 项目基线] --> M1[M1 文档核心]
    M0 --> M2[M2 渲染验证/决策]
    M1 --> M3[M3 单文档编辑器]
    M2 --> M3
    M1 --> M4[M4 编辑命令]
    M3 --> M4
    M2 --> M5[M5 Markdown 预览]
    M3 --> M5
    M5 --> M5_5[M5.5 WYSIWYG 架构]
    M5_5 --> W1[W1 WYSIWYG MVP]
    W1 --> M7[M7 导航/写作辅助]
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
    M8_5 --> M9[M9 发布加固]
```

M1 与 M2 可以在 M0 完成后并行。M2 是决策门：M3/M5 的具体实现形态由 M2 的 ADR 决定；WYSIWYG 架构另由 M5.5/ADR-0006 决定。

## 7. 验证原则

1. **核心逻辑先于 UI**：能在 `core`/`app` 层验证的行为，不依赖 GUI 自动化。
2. **每个路标有独立演示**：只使用已完成路标的功能，就能演示该路标的验收项。
3. **测试分层**：单元测试、控制器集成测试、Markdown 快照测试、手工 UI 脚本、性能基准。
4. **手工验收必须有脚本**：写明前置条件、步骤、预期结果和证据形式。
5. **数据安全优先**：保存失败、非法编码、关闭提示等场景必须有测试或手工验收。
6. **不做“假验收”**：后续路标的占位控件不能作为当前路标的验收依据。

统一门禁、证据规范和手工验收模板见 [verification.md](verification.md)；
当前剩余性能瓶颈与优化顺序见 [performance-bottlenecks.md](performance-bottlenecks.md)；
10 MB 结构化编辑毫秒级增量方案（候选，未排期）见
[wysiwyg-incremental-plan.md](wysiwyg-incremental-plan.md)。

## 8. 主要风险

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| Slint 文本编辑/富文本能力不确定 | 语法高亮或 Markdown 预览可能无法按预期实现 | M2 先做原型与 ADR；明确降级/替代方案 |
| 自定义编辑器复杂度高 | 光标、选择、IME、剪贴板、滚动、可访问性都要自己实现 | 优先复用 Slint `TextEdit`；M2 评估后再决定 |
| 大文件性能 | 1–10 MB 文档卡顿 | 先设基准，M9 优化；必要时引入 rope/增量解析/虚拟化 |
| 三平台原子保存差异 | 保存失败可能损坏原文件 | M1 做临时文件 + 替换测试，保留原文件；三平台复跑暂缓，M9 前补齐 |
| macOS 路径规范化/大小写 | 最近文件、会话、重复打开判断错误 | 使用 `PathBuf` + 平台感知比较；M8 测试 |
| Linux 非 UTF-8 路径/桌面依赖 | 文件打不开或会话无法恢复 | 路径使用 `OsStr`；非 UTF-8 路径记录为已知限制；AppImage 降低依赖差异 |
| 三平台快捷键/IME/字体差异 | 交互不一致或输入异常 | `Primary` 抽象；开发期当前平台冒烟；M9 三平台完整验收 |
| 三平台打包/签名/公证 | 发布包无法安装或被系统拦截 | M9 分别验证安装包、Gatekeeper、AppImage；签名/公证可选并文档化 |
| Tier 1 平台功能缺口 | 某平台在 M9 才发现不可用 | 开发期当前平台 + M9 三平台完整验收；三平台构建/headless 测试须在 M9 前补齐 |
| 中文输入法/emoji/组合字符 | 光标、选择、搜索偏移错误 | M1 定义字节/字符列语义；M3 手工 IME 验收 |
| Markdown 规范范围膨胀 | 预览实现无限扩张 | 明确 CommonMark + GFM 子集，非目标写死 |
| 关闭/恢复流程复杂 | 丢失未保存内容 | M3 未保存保护；M8 恢复文件；M9 故障测试 |

## 9. 下一步

当前顺序、待验收项与下一步以 [roadmap.md](roadmap.md) 第 7 节为准。

## 10. 文档维护

- 路标文档是活文档；范围变化必须同时更新验收标准与依赖关系；
- 状态图例：`未开始` / `进行中` / `待验收` / `已完成` / `阻塞` / `已取消`；
- 已完成路标保留原文，并在文首记录完成日期和证据位置；
- 架构决策写入 `doc/decisions/ADR-XXXX-*.md`（由 M2 创建），不要只留在聊天记录里；
- 用户操作与快捷键维护在 `user-guide.md`，已知限制维护在 `known-limitations.md`；
- 构建环境与仓库结构维护在 `development.md`，打包/图标/版本发布维护在
  `release.md`；根 `README.md` 只做应用介绍与链接，不再放构建、打包与版本细节；
- 状态只维护在 `roadmap.md` 的状态表与第 7 节，README/AGENTS 只保留摘要和链接。
