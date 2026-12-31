# ChainNote 产品范围与文档总览

> 路标状态以 [roadmap.md](roadmap.md) 的状态表和第 7 节为准。

目标平台见 3.5；技术栈：Rust + Slint。

## 1. 文档目的

本文档把一个目标拆成多个**可独立验证**的路标（Milestone）：

> 用 Rust + Slint 编写一个本地优先、支持 Markdown 的桌面文本编辑器。

每个路标都满足以下条件：

1. 有明确的、用户可见或库可见的产出；
2. 有可复现的自动化测试并需执行；验收项绑定自动化测试、质量门禁或性能命令；
3. 验证只依赖已完成的前置路标，不依赖后续功能；
4. 有自动化测试，避免“代码写完但无法证明可用”；
5. 明确不做什么，防止范围悄悄膨胀。

各里程碑的完成状态、验证记录与更新规则统一见 [roadmap.md](roadmap.md) 第 1、7 节；本目录不再重复逐项状态。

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

### 2.2 关键约束

- WYSIWYG 是主要目标，Source 为每页可切换模式；v1.0 是首个发布切片。
- UTF-8 文件正常编辑；可识别的非 UTF-8 文本固定以 Source 只读显示，可在状态栏手动切换显示编码（仅显示，不改写源字节或转存，切换标签/重开/重载恢复自动识别编码）。
- 正式支持 Windows 11 amd64 与 Debian 13 amd64；验收项只引用自动化测试、质量门禁与性能命令（ADR-0017，见 `doc/decisions/README.md`）。
- 禁止 WebView；WYSIWYG 使用自定义富文本编辑器。
- 不实现协同编辑、插件系统、云同步。
- 平台差异集中在 `app::platform`；CI 工作流定义见 `.github/workflows/`，发布流程见 `doc/release.md`。

## 3. 范围

v1.0 是首个发布版本，M0–M10.9 的能力全部并入。功能与操作细节见 [`user-guide.md`](user-guide.md)，完整行为边界与非目标见 [`known-limitations.md`](known-limitations.md)，逐版本条目见 [`CHANGELOG.md`](../CHANGELOG.md)；以下只列产品范围摘要。

### 3.1 文档与编辑

- 打开/新建/保存/另存为 Markdown；工具栏刷新当前已保存文本标签内容；UTF-8 正常编辑，非 UTF-8 文本解码后只读 Source 显示且禁止保存，可手动切换显示编码；LF/CRLF/BOM 策略、原子保存与未保存保护；
- 撤销/重做、查找/替换、状态栏与错误提示；
- 多标签、最近文件/文件夹、会话恢复与崩溃草稿恢复；Source 与 Wysiwyg 共用虚拟化行模型。

### 3.2 WYSIWYG 与 Markdown

- 每标签 `Wysiwyg`/`Source` 切换，不并排；CommonMark/GFM 子集解析与内联编辑；原始 HTML 仅作可编辑纯文本（不渲染/不执行/不加载资源）；
- 脚注、引用定义行、表格内联编辑、软换行、只读预览、大纲/格式化/字数、本地 Markdown 链接与标题锚点；
- 本地图片缩略图（独立图片行固定 180 px、行内图片使用有界行内槽）与只读图片页签（按窗口适配）；通过插入菜单、粘贴或位图剪贴板把图片写入 `assets/`；表格单元格、跨行语法与链接标签内图片保持源文本；不提供自然尺寸切换。

### 3.2.1 Mermaid 图表

当前支持顶层已闭合的 Mermaid 围栏代码块（信息串首个空白分隔 token 为 `mermaid`，反引号或波浪号围栏均支持）中的以下文档化子集，解析与布局由纯 Rust 的 `core::diagram` 完成，经 `ui_bridge` 映射为 Slint 原生 `Path`/`Text` 渲染：

| 图类型 | 当前支持摘要 |
| --- | --- |
| `flowchart` / `graph` | 方向、常见节点形状、实线/虚线/粗线边及标签、链式边与 `&` 组合、`%%` 注释与 `<br>` 换行；样式/交互指令忽略 |
| `sequenceDiagram` | `participant`/`actor` 声明、`as` 别名、常见消息箭头与标签、自消息；`activate`/`deactivate` 忽略 |
| `classDiagram` | 类成员块、空类、单成员声明、带标签关系箭头与自动建类 |
| `stateDiagram-v2` / `stateDiagram` | 状态转移与标签、`[*]` 起止标记与 `direction` |
| `gantt` | 标题、`YYYY-MM-DD` 日期、分区、`Nd`/`Nw` 任务与 `after` 依赖 |
| `pie` | 标题、`showData`、数值切片与百分比图例；使用低饱和灰调主题色并按索引生成明暗层次 |
| `erDiagram` | 实体属性块、关系及两侧基数符号 |
| `journey` | 标题、分区、任务评分与角色标签 |
| `gitGraph` | `commit`、`branch`、`checkout`/`switch`、`merge` 与分支泳道 |
| `mindmap` | 缩进树、根/节点标签与常见形状标记 |

- 显示行为：Wysiwyg 非活动块和只读预览显示原生图表卡片，点击、光标进入或选区覆盖时展开原始围栏代码编辑，离开且选区不再覆盖后恢复图形；拖选跨越图表时立即展开并按展开后的正文位置映射指针，拖选期间保持展开；Source 模式始终显示源码；不提供缩放、平移、导出图片、点击跳转或图内富文本。
- 回退策略：任一类型未支持语法、解析或布局失败、或超过源码/节点/边/标签/场景尺寸上限时，整块回退为普通代码块，不显示部分图形，也不影响打开、编辑或保存。
- 主题与布局：颜色只跟随 ChainNote 明/暗主题；流程图与状态图等有向图的边标签会避让节点框及其他标签；布局不要求与 mermaid.js 逐像素一致。
- 具体语法子集、资源上限、不支持项与显示边界见 [known-limitations.md](known-limitations.md)；架构决策见 [decisions/README.md](decisions/README.md) 的 ADR-0036。

### 3.3 工作区、设置与发布

- 文件夹侧边栏、文件操作（含右键复制/剪切/粘贴、系统文件剪贴板复制粘贴与应用内复制到系统粘贴）、拖拽移动、节点模式与文件夹笔记、子节点面板、外部修改检测；
- 设置/主题/字体/换行/中英文界面；性能、可靠性与可访问性加固；双平台便携包（发布范围见 3.5）。

### 3.4 明确非目标（不进入 v1.0）

完整非目标与行为边界见 [`known-limitations.md`](known-limitations.md)，本文件不再重复枚举。

### 3.5 跨平台支持策略

**当前支持状态（2026-11-30，ADR-0017 见 [决策记录](decisions/README.md)）**

| 平台 | 版本/架构 | 状态 | 说明 |
| --- | --- | --- | --- |
| Windows | 11 x86_64（amd64） | 正式支持 | 便携 ZIP；由 tag CI 从 release commit 构建并发布 |
| Debian Linux | 13 (trixie) x86_64（amd64）；KDE Plasma 6 / Wayland / fcitx5 | 正式支持 | 便携 tar.gz；由 tag CI 在 `debian:13` 容器构建并发布（glibc 2.35+） |
| 其他平台 | macOS 所有版本、Windows 10、Ubuntu/其他 Linux 发行版、Debian 12、glibc < 2.35、非 x86_64 | 不支持 | 不产出发布包，不作为发布阻塞项 |

说明：历史记录中的其他平台目标已被本表取代，不代表当前支持承诺。

#### 发布范围

- Windows 11 amd64：`ChainNote-<version>-win-x64.zip`；
- Debian 13 amd64：`ChainNote-<version>-linux-x86_64.tar.gz`；AppImage 为可选增强，不改变支持范围；
- 两个平台都产出便携包并附 SHA-256 校验和；验收项由自动化测试、质量门禁与性能命令覆盖。

跨平台规则：

- CI 工作流定义见 `.github/workflows/`；发布流程见 `doc/release.md`，门禁与验证口径见 `doc/verification.md`；
- 平台相关代码集中在 `app::platform`，禁止在 UI 层直接调用 Windows-only API；
- 快捷键统一写作 `Primary`：Windows 11 与 Debian 13 均为 `Ctrl`；
- 配置/数据/恢复目录使用 `directories` 或等价抽象，不硬编码 `%APPDATA%`；
- 路径一律使用 `PathBuf`；Windows 大小写不敏感与 Linux 非 UTF-8 路径都要有明确策略；
- 文件对话框使用 `rfd`，外链使用跨平台 opener，字体使用系统字体并验证 CJK/emoji 回退；
- 内部换行统一 LF，保留原文件风格；新文件默认 LF；
- 发布只产出两个平台的便携包并附 SHA-256；验收项只引用自动化测试、质量门禁或性能命令。

## 4. 架构约束

分层、依赖方向、数据归属、算法唯一实现与平台差异等强制规则见 [`AGENTS.md`](../AGENTS.md)；本文只描述产品范围与路标。

## 5. 路标索引

完整路标列表、状态、依赖、发布切片与执行顺序见 [roadmap.md](roadmap.md)；架构决策记录见 [decisions/README.md](decisions/README.md)；WYSIWYG 增量布局设计见 [design/wysiwyg-incremental.md](design/wysiwyg-incremental.md)；功能与已知限制分别见 [user-guide.md](user-guide.md) 与 [known-limitations.md](known-limitations.md)。

## 6. 路标依赖关系

依赖图、关键路径与并行关系见 [roadmap.md](roadmap.md) 第 2 节，本文不再重复维护。

## 7. 验证原则

验收项只引用具体自动化测试、质量门禁或性能命令；门禁、测试分层、验证策略与性能口径统一以 [`verification.md`](verification.md) 为准，本文件不再重复。

## 8. 主要风险

性能与内存风险由 `doc/verification.md` 的基线与门禁跟踪，架构取舍见 `doc/decisions/README.md`；本文件不再重复维护风险表。

## 9. 下一步

当前顺序与下一步以 [roadmap.md](roadmap.md) 第 5、7 节为准。

## 10. 文档维护

文档所有权、准入与更新规则以 [`AGENTS.md`](../AGENTS.md) 的“单一事实来源”表与第 6 节为准；同一易变事实只在对应唯一来源维护，其他文档只链接或引用；不新增重复的状态清单、里程碑名单或“更新日期”字段。
