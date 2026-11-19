# ChainNote 路标文档

> 状态：M0–M5 已完成；M5.5 WYSIWYG 原型已完成（含 IME 手工复核）；W1 WYSIWYG MVP 已完成并验收通过（2026-11-09 按参考图统一块级左缘：正文/标题文本、代码卡背景、引用竖线共用左缘；活动行在纯文本列 inline 显示 `#`/`>`/`- ` 前缀，后续文本与 Source 缩进一致；非活动行使用富文本缩进）；W2 Wysiwyg 软换行实现完成、2026-11-07 修复 IME 行抖动、2026-11-10 点击光标按字形中点就近吸附、2026-11-13 局部 CJK 避头尾（UAX #14 暂缓）与按可见标记动态换行、2026-11-19 修复鼠标跨行拖选卡死、待真实 IME 复核；W3 Wysiwyg 表格渲染、单元格内联编辑、快速增行/增列与自动换行下每表独立横向滚动条实现完成、待验收；W4 只读预览实现完成、待 Windows GUI 验收；S1 Source 模式复用 Wysiwyg 虚拟化行模型实现完成、待验收（移除 500 行窗口提示；真实微软拼音待复核）；P7 Wysiwyg 本地图片显示（第一阶段）实现完成、待验收（独立图片块及无空行 image-only 行按文档目录或绝对路径显示缩略图、固定 180 px；图片行未激活显示缩略图，激活后可直接编辑源码，输入/删除/Enter/Backspace/格式化和查找替换生效；行内图片/自然尺寸/刷新仍不在范围）；M7 导航与写作辅助已完成并验收通过（含真实 IME 复核）；M8 多标签/最近文件/会话与崩溃恢复已完成；M8.5 UI 打磨与鼠标光标已完成并验收通过；M8.6 标签页关闭右键菜单实现完成、待 Windows GUI 验收；M9 非发布部分完成（M9 整体进行中；打包与 CI 暂缓）；M10 文件夹侧边栏实现完成、待 Windows GUI 验收；M10.5 文件夹右键菜单与文件操作实现完成、待 Windows GUI 验收；M10.6 文件夹拖拽移动实现完成、待 Windows GUI 验收；M10.7 文件夹文档与底部子节点面板实现完成、待 Windows GUI 验收（ADR-0010、ADR-0012；节点标题见 ADR-0011）；M10.8 外部修改检测与保存保护实现完成、待 Windows GUI 验收；M10.9 文件节点与子节点创建实现完成、待 Windows GUI 验收（ADR-0013）；M10 follow-up 最近文件夹已完成并验收通过（2026-11-20，项目所有者 Windows GUI 手工验收）；M10.7 follow-up 点前缀文件展示实现完成、待 Windows GUI 验收（2026-11-20：仅隐藏文件夹自身保留笔记，其他点前缀文件/目录正常显示；新建/重命名允许点前缀，仅禁止占用保留笔记名）；M6 已取消；CI 门禁暂缓
>
> 更新日期：2026-11-20（2026-11-20 更多操作改为最近文件夹、点前缀文件改为仅隐藏文件夹笔记；2026-11-19 W2 修复鼠标跨行拖选卡死；2026-11-17 文件夹笔记统一为隐藏名、文件节点支持创建子节点；2026-11-16 新增 M10.7 文件夹文档；2026-11-15 新增 W4 只读预览与 M8.6 标签页关闭右键菜单；2026-11-13 记录 W2 CJK hinting 可见字高差异，未修复；W2 增加局部 CJK 避头尾与按可见标记动态换行，UAX #14 暂缓；S1 Source 虚拟化实现完成、待验收）
>
> 目标平台：Windows 10/11 x64、macOS 13+（Intel/Apple Silicon）、Linux x86_64（Tier 1，见 3.5）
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

M0 与 M1 已完成：M0 提供静态 Slint 外壳与质量门禁脚本，M1 提供无 UI 的文档模型、行索引、UTF-8/换行/BOM 处理和原子保存。本地 Windows 证据见
[`evidence/M0/`](evidence/M0/README.md) 与 [`evidence/M1/`](evidence/M1/README.md)。
M2 已完成：两个渲染原型与 `TextInput` 偏移探针，证据见
[`evidence/M2/`](evidence/M2/README.md)；ADR-0001 接受“窗口化原生编辑器”，
ADR-0002 接受“块级布局 + 内联 `StyledText`”。M3 已完成，证据见
[`evidence/M3/`](evidence/M3/README.md)。M4 编辑命令层已完成（2026-11-02），证据见
[`evidence/M4/`](evidence/M4/README.md)；M5 Markdown 解析与实时预览已完成（分栏预览面板于 2026-11-07 移除，解析模型保留），
证据见 [`evidence/M5/`](evidence/M5/README.md)。产品所有者已将 WYSIWYG 提升为
主要目标（ADR-0005）；架构选定自定义富文本、禁止 WebView、目标 v0.2、每页
`Wysiwyg`/`Source` 切换（ADR-0006）；M6 源码高亮取消。M5.5 原型已完成并通过项目所有者
真实微软拼音手工复核，证据见 [`evidence/M5.5/`](evidence/M5.5/README.md)。
W1 WYSIWYG MVP 已完成并验收通过：每页 `Wysiwyg`/`Source` 切换、光标附近标记显示、
格式化/链接事务、图片行可编辑、HTML 只读占位、隐藏 IME 输入桥、查找/撤销/剪贴板
（Markdown 源文本 / 右键编辑菜单）与 1 MB
性能路径；自动化、Windows GUI 冒烟与项目所有者真实微软拼音复核均通过。
2026-11-18 修复 front matter 边界（列 0 围栏、YAML 块标量、元数据行缩进/表格、
大纲与字数排除；夹具 `fixtures/markdown/front-matter.md`），并把元数据渲染为默认
折叠的折叠面板（左侧标题、右侧 chevron、整行点击，不提供编辑按钮；隐藏行零高度、
光标/查找安全）。
证据见 [`evidence/W1/`](evidence/W1/README.md) 第 30–31 节。
W3 Wysiwyg 表格渲染实现完成、待验收：GFM 表格按表头/分隔行/表体渲染为浅灰网格，
透明表头、30 px 行高；悬停右侧 16 px 条带中的 `+` 增列、悬停下方 16 px 条带中的 `+` 增行，一次撤销事务
并保留引用/列表前缀；单元格可在 Wysiwyg 内直接编辑（光标/选区/IME/Tab/Enter/
箭头、`|` 转义、行内格式/链接/撤销/保存），Source 仍可编辑原始 Markdown。
2026-11-11 新增自动换行开启时每张表格独立的底部横向滚动条与偏移（拖动/横向
滚轮只平移当前表、光标自动滚入、切换标签重置）。证据见
[`evidence/W3-table-rendering/`](evidence/W3-table-rendering/README.md)。
W4 只读预览实现完成、待 Windows GUI 验收：每标签独立只读按钮，开启后 Wysiwyg
不再在点击/选择 Markdown 符号时显示原始文本；图片保持缩略图/占位、表格单元格
保持渲染样式、增行/增列 `+` 条带隐藏；输入、格式化、链接、任务、表格结构和
撤销/重做均被拒绝；关闭只读后恢复编辑、标记显隐和原撤销历史。证据见
[`evidence/W4-read-only-preview/`](evidence/W4-read-only-preview/README.md)。
S1 Source 模式虚拟化实现完成、待验收：Source 从 500 行原生 `TextInput` 改为
复用 Wysiwyg 的 `ListView`/lazy 行模型/隐藏 IME 输入；移除窗口化提示；全文选择/
复制、跨行拖选、软换行、查找、撤销/重做和模式切换通过 Windows GUI 冒烟；真实
微软拼音复核待项目所有者。非表格行光标 x 已改为可见行前缀的 Slint 实测宽度；
完整统一布局源（方案 C）记录于 ADR-0008 第 6 节。证据见
[`evidence/S1-virtual-source/`](evidence/S1-virtual-source/README.md)。
M7 导航与写作辅助已完成并验收通过：大纲提取/面板/跳转/当前章节高亮、行内与块级
格式化、Tab 缩进、字数与阅读时间；自动化、Windows GUI 冒烟、1 MB 分析性能与
项目所有者真实微软拼音复核均通过，证据见
[`evidence/M7/`](evidence/M7/README.md)。
M8 多标签/最近文件/会话与崩溃恢复已完成，证据见
[`evidence/M8/`](evidence/M8/README.md)。
M8.5 UI 打磨与鼠标光标已完成并验收通过：设计 token、统一组件状态、光标矩阵、
标签拖拽重排、标签栏溢出时鼠标滚轮横向滚动与 800×600/150%/200% 视觉基线；
证据见 [`evidence/M8.5/`](evidence/M8.5/README.md)。
M8.6 标签页关闭右键菜单实现完成、待 Windows GUI 验收：标签页/关闭按钮右键提供
“关闭、关闭其他标签页、关闭左侧标签页、关闭右侧标签页、关闭所有标签页”；
五个关闭命令始终显示；右键不切换活动标签，
批量关闭复用 Save/Discard/Cancel，关闭全部保留窗口并留下空白 Untitled；
自动化门禁通过，证据见
[`evidence/M8.6-tab-close-menu/`](evidence/M8.6-tab-close-menu/README.md)。
M10 文件夹侧边栏实现完成、待 Windows GUI 验收：`app::folder_tree` 懒加载目录树、
左侧可调宽侧边栏（沿用大纲行高/缩进/展开标记）、打开/刷新文件夹、展示所有
可见文件、点击文件按 UTF-8 文本打开、活动文件高亮、切换标签默认保持树展开状态
（设置可开启自动展开祖先并定位活动节点）、标题栏定位按钮可手动定位当前标签节点
（不在文件结构时错误条提示）、标题栏折叠按钮可从当前标签目录开始连续点击逐级
折叠上级目录、显式打开时展开祖先目录、关闭后
**Reopen** 恢复上次文件夹、会话恢复根路径/可见性；不提供关闭文件夹；自动化门禁通过，证据见
[`evidence/M10/`](evidence/M10/README.md)，手工脚本见
[`milestones/M10-folder-sidebar.md`](milestones/M10-folder-sidebar.md)。
M10.5 文件夹右键菜单与文件操作实现完成、待 Windows GUI 验收：文件/目录/空白区
共用节点右键菜单、默认应用打开、文件管理器定位、复制绝对/相对路径、新建子节点/同级节点/重命名、
系统回收站删除；重命名同步标签/最近文件，删除阻止脏标签并关闭干净标签；
自动化门禁通过，证据见
[`evidence/M10.5-folder-context-menu/`](evidence/M10.5-folder-context-menu/README.md)。
M10.6 文件夹拖拽移动实现完成、待 Windows GUI 验收：文件树拖动文件/文件夹到目录行，
松开后先确认再移动；合法目标高亮，源行变暗并显示浮动卡片；移动同步标签、最近文件、
会话与目录展开状态，保留内容/脏状态/历史；自动化门禁通过，证据见
[`evidence/M10.6-folder-drag-move/`](evidence/M10.6-folder-drag-move/README.md)。
M10.7 文件夹文档与底部子节点面板实现完成、待 Windows GUI 验收：设置新增
“树形 / 文档节点”模式；文档节点模式下保留层级和 chevron，主行打开
隐藏文件夹笔记 `<folder>/.<folder-name>.md`；缺失笔记打开
路径绑定的 clean 空文档、首次保存才创建；隐藏笔记不会出现在子节点列表（2026-11-20
起只隐藏文件夹自身保留笔记，其他点前缀文件/目录正常显示；新建/重命名/移动允许点前缀，仅禁止占用该保留名）；页面底部提供当前文件夹文档的直接子节点只读面板
（左侧活动栏“子节点”按钮开关，图标与大纲区分，普通文件/无子节点显示空状态，每行左侧为子节点名称、右侧为内容前 50 个可见字符，
中间分割线默认居中可拖动、双击恢复）；文件夹重命名同步隐藏笔记与标签路径；
树行/标签/窗口标题使用节点标题（小写 `.md`/`.markdown` 隐藏，冲突时文件显示完整名，
新建/重命名笔记固定后缀；ADR-0011、ADR-0012）。
证据见 [`evidence/M10.7-folder-notes/`](evidence/M10.7-folder-notes/README.md) 与
[`evidence/UI-node-titles/`](evidence/UI-node-titles/README.md)，
手工脚本见 [`milestones/M10.7-folder-documents.md`](milestones/M10.7-folder-documents.md)。
M10.8 外部修改检测与保存保护实现完成、待 Windows GUI 验收：切换/点击标签、再次打开
已打开路径时比较磁盘 `mtime + len`；干净文档自动重载并保留光标/滚动/模式/只读，
脏文档提供“重新加载 / 保留本地修改 / 取消”；普通保存与关闭流程保存统一在写入前检查，
冲突时提供“覆盖保存 / 另存为… / 取消”；文件删除或 metadata 不可读时保留缓冲区并提示；
不引入文件监视或后台轮询。证据见
[`evidence/M10.8-external-change-detection/`](evidence/M10.8-external-change-detection/README.md)。
M10.9 文件节点与子节点创建实现完成、待 Windows GUI 验收：普通 Markdown 文件首次
创建子节点时提升为文件夹节点（`foo.md` → `foo/.foo.md` + `foo/bar.md`）；文件与
文件夹行共用一套节点右键菜单（新建子节点、新建同级节点、默认应用、文件管理器、复制、
刷新、重命名、删除、关闭标签页）；文件结构空白区同步节点菜单；文件右键
“新建子节点…”和子节点面板 `+` 均可触发；
已有文件夹无隐藏笔记时采用，冲突时拒绝；
首次创建不额外显示转换说明；附件保持叶子节点。ADR 见
[`ADR-0013`](decisions/ADR-0013-file-node-children.md)，证据见
[`evidence/M10.9-file-node-children/`](evidence/M10.9-file-node-children/README.md)。
M10 follow-up 最近文件夹已完成并验收通过（2026-11-20，项目所有者 Windows GUI 手工验收）：`更多操作`
溢出菜单的“最近文件”改为“最近文件夹”，打开文件夹成功后记录根目录（平台感知
去重、受 `recent.max` 限制），点击条目重新打开工作区并显示/展开文件结构；
支持清除列表和启动时清理缺失目录；目录重命名/移动/删除同步路径；会话新增
向后兼容的 `recent_folders` 字段。证据见
[`evidence/UI-recent-folders/`](evidence/UI-recent-folders/README.md)。
W2 Wysiwyg 软换行实现完成（待真实微软拼音续行复核）：按编辑区宽度换行、
光标/选区/IME/大纲字节精确、关闭自动换行恢复单行横向滚动；2026-11-07 修复编辑后
视口/行基线抖动与字体度量近似（CJK/emoji/space 改为隐藏 Text 实测），2026-11-13
记录 CJK hinting 可见字高差异（布局 advance/行盒一致，未修复，见 W2 7.5），
增加局部 CJK 避头尾（闭标点不开始可视行、开标点不结束可视行；完整 UAX #14
暂缓，见 ADR-0007）与按可见标记动态换行（非活动行忽略隐藏标记宽度，活动行
按显示源码重排，链接标签整体、可见 URL 在视口边缘断行），待真实 IME 复核；
证据见
[`evidence/W2/`](evidence/W2/README.md)。
M9 设置/主题/性能/可靠性/文档已完成：版本化 `config.json`、浅色/深色/跟随系统、
字体/字号/自动换行、WYSIWYG 延迟行模型与 10 MB 内存优化、proptest 与设置故障演练；
证据见 [`evidence/M9/`](evidence/M9/README.md)。2026-11-15 打包范围收敛为
**GPL-3.0-only + 便携版**（ADR-0009）：Windows x64 ZIP 已构建、校验并解压冒烟，
Linux x64 tar.gz/AppImage 脚本已提供但未在 Linux 验证；安装包、签名/公证、macOS 包、
CI 与三平台安装验收仍暂缓，证据见
[`evidence/M9-portable-packages/`](evidence/M9-portable-packages/README.md)。
三平台 CI 门禁已按 2026-11-02 的范围变更暂缓，详见 [roadmap.md](roadmap.md) 第 6 节。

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
| A1 | WYSIWYG 是主要产品目标，目标 v0.2；源码模式保留为每页可切换模式 | 需要自定义富文本编辑器；v1.0 建立在 v0.2 WYSIWYG 之上 |
| A2 | MVP 单窗口单文档，多标签放到 v1.0 | 若必须首发多标签，M8 需前移 |
| A3 | 只支持 UTF-8，不做编码选择器 | 若需 GBK 等编码，M1 需增加编码检测/转换 |
| A4 | Windows、macOS、Linux 三平台均为 v1.0 发布目标；Windows 是当前开发环境；开发期手工验收只在当前平台，M9 做三平台完整验收 | 若要求每个开发路标都做三平台手工验收，测试成本和验证范围会显著增加 |
| A5 | 禁止 WebView；WYSIWYG 使用自定义富文本编辑器 | 实现成本高；不得以 WebView 或网页内核绕过 |
| A6 | 不实现协同编辑、插件系统、云同步 | 这些会改变架构与发布节奏 |
| A7 | 平台差异通过 `app::platform` 抽象；三平台构建与 headless 测试在 M9 前补齐（CI 暂缓） | 若把平台适配拖到 M9，发布风险会显著上升 |
| A8 | 开发期（M0–M8）只在当前平台做功能/UI/IME/性能验证；M9 做三平台完整发布验收 | 若要求开发期多平台手工验收，需增加测试机器和人工验收 |

## 3. 范围

### 3.1 MVP（v0.1，M0–M5）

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
- 多标签、会话恢复、最近文件（放到 v1.0）；
- 大纲、格式化快捷键（放到 v0.2）；
- 主题/字体设置、安装包（放到 v1.0）。

### 3.2 v0.2（M5.5–W1–M7）

> WYSIWYG 是主要目标（ADR-0005）；自定义富文本、禁止 WebView、每页
> `Wysiwyg`/`Source` 切换（ADR-0006）。M6 源码高亮取消。

- M5.5 自定义富文本原型与 IME/选择/撤销/往返验证；
- W1 WYSIWYG MVP（已完成）：标题/强调/列表/任务/引用/代码/链接可编辑；
  HTML 只读占位，Source 可编辑；表格在 W3 中改为网格渲染并支持单元格内联
  编辑；独立本地图片在 P7 第一阶段改为缩略图，激活后可直接编辑源码（行内图片
  仍为源文本）；
- 每页模式切换，不并排显示源码和预览；M5 分栏预览面板已移除；
- 大纲面板与跳转、格式化快捷键、字数统计（M7，按 WYSIWYG 模型）；
- 源码语法高亮不再作为 v0.2 目标。

### 3.3 v1.0（M8–M10.9，含 M8.5）

- 多标签、最近文件、会话恢复、崩溃恢复（M8）；标签页右键关闭/关闭其他/左右/全部（M8.6）；
- Wysiwyg 表格网格渲染、单元格内联编辑、快速增行/增列与每表独立横向滚动条（W3，实现完成、待验收）；
- 文件夹侧边栏与本地工作区浏览（M10，实现完成、待 GUI 验收）；
- 文件树拖拽移动，松开后确认（M10.6，实现完成、待 GUI 验收）；
- 标签切换/保存前检测外部修改，干净文档自动重载，脏文档不静默覆盖（M10.8，实现完成、待 GUI 验收）；
- 文件节点首次创建子节点时提升为文件夹节点，文件与文件夹共用节点右键菜单（M10.9，实现完成、待 GUI 验收）；
- UI 设计 token、统一组件状态与鼠标光标（M8.5，已完成）；
- 主题、字体、换行等设置；
- 性能、可靠性、可访问性加固；
- Windows/macOS/Linux 发布包与发布文档；
- v1.0 建立在 v0.2 的 WYSIWYG MVP 之上；若 W1 延期，M9 发布切片重新基线化。

本地/锚点链接见 [roadmap 第 8 节](roadmap.md)。

### 3.4 明确非目标（v0.1 过渡形态）

- 本地文件/相对路径链接、文档内锚点跳转（v1.0 前不做；见 P1/P2）；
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

**Tier 1（v1.0 发布目标，功能验收必须全部通过）**

| 平台 | 版本/架构 | 发布产物 |
| --- | --- | --- |
| Windows | Windows 10 22H2+ / 11，x86_64 | 便携 ZIP + 安装包 |
| macOS | macOS 13+，x86_64 + Apple Silicon（Universal） | `.app` + `.dmg` |
| Linux | Ubuntu 22.04/24.04 LTS，x86_64，glibc 2.35+ | AppImage + `.deb` |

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
- **验证节奏**：开发期（M0–M8）只在当前平台（Windows）做门禁、手工/UI/IME/性能验收；三平台构建与 headless 测试暂缓，M9 发布前补齐三平台完整验收；
- 原子保存等 headless 行为由 M1 的自动化测试覆盖（本机）；三平台复跑与关闭行为、IME、字体、渲染等 UI 行为在 M9 做三平台验收；
- v1.0 三个 Tier 1 平台都必须有发布产物和干净环境验收记录。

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
| [M5.5](milestones/M5.5-wysiwyg-feasibility.md) | WYSIWYG 架构与可行性 | 自定义富文本原型 + ADR-0006 | v0.2 决策门 |
| [W1](milestones/W1-wysiwyg-mvp.md) | WYSIWYG MVP | 自定义富文本、每页模式、Markdown 往返 | v0.2 |
| [M6](milestones/M6-syntax-highlighting.md) | Markdown 源码语法高亮 | 已取消（保留 G5 记录） | 已取消 |
| [M7](milestones/M7-navigation-formatting.md) | 导航与写作辅助 | 大纲、跳转、格式化快捷键 | v0.2 |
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
| [P7](milestones/P7-local-images.md) | WYSIWYG 本地图片显示（第一阶段） | 独立本地图片缩略图/可编辑源码行、路径安全、缓存/降级 | v0.3+ 候选 |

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

1. M5.5 已完成（含真实微软拼音手工复核）；
2. [W1](milestones/W1-wysiwyg-mvp.md) 与 [M7](milestones/M7-navigation-formatting.md) 均已完成并验收通过；
   下一步进入 [M8](milestones/M8-tabs-session.md)；
3. 确认 3.5 的 Tier 1 平台组合与发布产物（Windows/macOS/Linux）；
4. M9 前重新评估三平台验证方式（恢复 CI 或手工/VM），并补齐 M0/M1 未跑的三平台证据；
5. WYSIWYG 架构确定后重新基线化 v1.0，并评估 P1/P2 链接需求；
6. 每完成一个路标，更新本目录中的状态与证据链接。

## 10. 文档维护

- 路标文档是活文档；范围变化必须同时更新验收标准与依赖关系；
- 状态图例：`未开始` / `进行中` / `待验收` / `已完成` / `阻塞` / `已取消`；
- 已完成路标保留原文，并在文首记录完成日期和证据位置；
- 架构决策写入 `doc/decisions/ADR-XXXX-*.md`（由 M2 创建），不要只留在聊天记录里。
