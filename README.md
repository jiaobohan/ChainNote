# ChainNote

[English](README.en.md) | 简体中文

> 项目默认使用中文文档，英文 README 仅作参考。

ChainNote 是一个使用 Rust + Slint 编写的本地优先 Markdown 桌面编辑器。

## 当前状态

- **M0 项目基线**：静态 Slint 外壳、质量门禁、本地验证脚本。
- **M1 文档核心与文件服务**：UTF-8 读取、BOM/换行符处理、脏状态 revision、行列索引、
  原子保存；当前 Windows 开发机上的 headless 测试全部通过。
- **M2 渲染验证**：`TextEdit`/`TextInput` 源码编辑原型、块级 Markdown 预览原型和
  截图/性能证据已在 `examples/`、`spikes/`、`doc/evidence/M2/`；ADR-0001 已定
  “窗口化原生编辑器”，ADR-0002 接受块级预览；M2 已完成。
- **M3 单文档编辑器**：新建/打开/保存/另存为、未保存保护、窗口化编辑区、状态栏、
  错误条和 `rfd` 原生文件对话框；Windows 冒烟和证据见 `doc/evidence/M3/`。
- **M4 编辑命令层**：撤销/重做、查找/替换、保存点语义与快捷键；证据见
  `doc/evidence/M4/`。
- **M5 Markdown 解析与实时预览**：CommonMark/GFM 子集、块级虚拟化、分栏预览、
  安全链接确认；证据见 `doc/evidence/M5/`。解析模型保留给 WYSIWYG/统计使用，
  分栏预览面板已于 2026-11-07 移除。
- **M5.5 WYSIWYG 架构与可行性（已完成）**：自定义行级富文本原型
  `examples/spike_wysiwyg_editor.rs` 已完成，支持每页 `Wysiwyg`/`Source` 切换、
  标记弱化、选择/撤销/剪贴板/查找、只读占位与 Markdown 往返；项目所有者已完成
  真实微软拼音手工复核，证据见 `doc/evidence/M5.5/`。
- **W1 WYSIWYG MVP（已完成）**：主应用已集成每页 `Wysiwyg`/`Source` 切换、
  光标附近显示/其余隐藏标记、格式化/链接事务、HTML 只读占位、
  隐藏 IME 输入桥、查找/替换/撤销/剪贴板与 1 MB 性能路径；自动化门禁、Windows
  GUI 冒烟与项目所有者真实微软拼音复核均通过。证据见 `doc/evidence/W1/`。
- **P7 Wysiwyg 本地图片显示（第一阶段实现完成、待验收）**：独立图片块及
  无空行折叠的 image-only 行 `![alt](local.png)` 按 Markdown 文件目录或绝对
  本地路径显示缩略图，固定 180 px 行高，背景与编辑器一致、无只读警告条；
  点击图片行显示原始 Markdown 并可直接编辑（输入/删除/Enter/Backspace/格式化/
  查找替换），离开后恢复缩略图；
  远程/`data:`/`file:`/UNC/设备路径不加载，缺失/损坏图片降级为 alt 占位；
  行内图片和自然尺寸/刷新/插入仍留待后续。证据见 `doc/evidence/P7-local-images/`。
- **M7 导航与写作辅助（已完成并验收通过）**：大纲面板/跳转/当前章节、
  行内与块级格式化、Tab 缩进、字数/阅读时间；自动化、Windows GUI 冒烟、
  1 MB 分析性能与项目所有者真实微软拼音复核均通过，证据见 `doc/evidence/M7/`。
- **M8 多标签、最近文件与会话恢复（已完成）**：每标签独立文档/历史/光标/模式/滚动、
  标签栏与快捷键、标签栏溢出时鼠标滚轮横向滚动、最近文件、会话原子保存/恢复、
  崩溃快照/启动恢复/丢弃/7 天清理、命令行多文件打开；Windows 冒烟含强杀恢复且
  原文件未被自动覆盖。证据见 `doc/evidence/M8/`。
- **M8.6 标签页关闭右键菜单（实现完成，待 Windows GUI 验收）**：顶部标签页/关闭按钮
  右键提供关闭、关闭其他标签页、关闭左侧标签页、关闭右侧标签页、关闭所有标签页；
  五个关闭命令始终显示；右键不切换活动标签；批量关闭复用 Save/Discard/Cancel，
  全部决策完成后统一移除；关闭全部保留窗口并留下空白 Untitled。证据见
  `doc/evidence/M8.6-tab-close-menu/`，手工脚本见
  `doc/milestones/M8.6-tab-close-menu.md`。
- **Obsidian 风格 UI 刷新（2026-11-08）**：活动栏、轻量页签、面包屑/操作行、默认隐藏的
  上下文格式栏、溢出让位菜单、写作栏和新的浅/深色调色板；侧栏使用白色浮起选中卡片
  （2026-11-16 起树行不再显示 folder/file 图标），页签/活动栏/格式开关统一使用中性白色高亮，活动栏查找按钮支持再次点击关闭，
  编辑区纵向滚动条靠近大纲侧栏，查找/替换面板只占中央编辑区且不影响侧栏。页签脏状态改为圆点。
  证据与截图见 `doc/evidence/UI-obsidian-refresh/`。
- **M10 文件夹侧边栏（实现完成，待 Windows GUI 验收）**：`Folder`/`Primary+Shift+K`
  打开本地文件夹，左侧懒加载树浏览目录与所有可见文件（不限扩展名）；点击目录
  展开/折叠，点击文件在新标签打开或激活已有标签，活动文件高亮；
  工具栏 **Reopen** 可恢复上次目录（例如启动时未打开文件夹），重启后仍可用；支持刷新、拖动调宽、
  `Primary+Shift+B` 显示/隐藏，以及会话恢复根路径和侧边栏可见性。树行显示节点标题：
  小写 `.md`/`.markdown` 从标题隐藏，同级冲突时文件显示完整物理名（ADR-0011）。证据见
  `doc/evidence/M10/`，手工脚本见 `doc/milestones/M10-folder-sidebar.md`。
- **M10.5 文件夹右键菜单与文件操作（实现完成，待 Windows GUI 验收）**：
  文件/目录/空白区共用节点右键菜单：打开、新建子节点/同级节点、默认应用打开、文件管理器定位、
  复制路径/相对路径、刷新、重命名、移入系统回收站删除；右键只设置上下文高亮，不切换活动标签；
  重命名同步标签/最近文件，删除阻止脏标签并关闭受影响的干净标签。证据见
  `doc/evidence/M10.5-folder-context-menu/`，手工脚本见
  `doc/milestones/M10.5-folder-context-menu.md`。
- **M10.6 文件夹拖拽移动（实现完成，待 Windows GUI 验收）**：
  在文件树中按住文件/文件夹拖到目录行，松开后先显示移动确认框；源行变暗、
  浮动卡片跟随指针、合法目标高亮。取消/`Esc` 不改变文件系统，确认后才移动；
  自身/子目录/同父目录/同名冲突被拒绝。移动同步标签与最近文件路径、会话和目录
  展开状态，保留内容、历史与脏状态。证据见
  `doc/evidence/M10.6-folder-drag-move/`，手工脚本见
  `doc/milestones/M10.6-folder-drag-move.md`。
- **M10.7 文件夹文档与底部子节点面板（实现完成，待 Windows GUI 验收）**：
  设置可在“树形 / 文档节点”之间切换；文档节点模式保留树层级和 chevron，
  主行打开隐藏文件夹笔记 `<文件夹>/.<文件夹名>.md`；缺失笔记打开
  路径绑定的 clean 空文档，首次保存才创建；页面底部提供当前文件夹文档的直接
  子节点只读面板，由左侧活动栏“子节点”按钮开关（图标与大纲区分），普通文件/无子节点时显示空状态；面板每行显示
  左侧子节点名称与右侧内容前 50 个可见字符；中间分割线默认居中、可拖动调整、
  双击恢复；文件夹重命名同步笔记与标签路径。树行/标签/窗口标题使用节点标题，
  小写 `.md`/`.markdown` 隐藏；新建/重命名笔记固定后缀。ADR 见
  `doc/decisions/ADR-0010-folder-documents.md`、`doc/decisions/ADR-0011-node-titles.md` 与
  `doc/decisions/ADR-0012-hidden-folder-notes.md`，
  证据见 `doc/evidence/M10.7-folder-notes/`、`doc/evidence/M10.7-hidden-folder-notes/` 与 `doc/evidence/UI-node-titles/`，手工脚本见
  `doc/milestones/M10.7-folder-documents.md`。
- **M10.8 外部修改检测与保存保护（实现完成，待 Windows GUI 验收）**：
  切换/点击标签、再次打开已打开路径时比较磁盘 `mtime + len`；干净文档自动
  重新加载并保留光标/滚动/模式/只读，脏文档选择“重新加载 / 保留本地修改 / 取消”；
  普通保存与关闭流程保存在写入前检查，冲突时提供“覆盖保存 / 另存为… / 取消”；
  文件删除或 metadata 不可读时保留缓冲区并提示。不引入文件监视或后台轮询。
  证据见 `doc/evidence/M10.8-external-change-detection/`，手工脚本见
  `doc/milestones/M10.8-external-change-detection.md`。
- **M10.9 文件节点与子节点创建（实现完成，待 Windows GUI 验收）**：
  普通 Markdown 文件首次创建子节点时提升为文件夹节点：`foo.md` 变为
  `foo/.foo.md` 并创建 `foo/bar.md`；用户看到的节点标题、标签、正文和历史保持不变。
  文件与文件夹行共用一套节点右键菜单（新建子节点、新建同级节点、默认应用、文件管理器、
  复制、刷新、重命名、删除、关闭标签页）；文件结构空白区同步节点菜单；文件右键
  “新建子节点…”与子节点面板 `+`
  均可触发；附件保持叶子节点；已有
  `foo/` 且无隐藏笔记时直接采用，已有 `foo/.foo.md` 或同名子节点时拒绝覆盖。
  首次创建不额外显示转换说明。ADR 见 `doc/decisions/ADR-0013-file-node-children.md`，
  证据见 `doc/evidence/M10.9-file-node-children/`，手工脚本见
  `doc/milestones/M10.9-file-node-children.md`。
- **最近文件夹（2026-11-20，已完成并验收通过）**：`更多操作`
  溢出菜单的“最近文件”改为“最近文件夹”；成功打开文件夹后按平台路径去重记录
  （默认 10 条），点击条目重新打开该工作区并展开文件结构；支持清除列表、
  启动时清理缺失目录，以及重命名/移动/删除后的路径同步。证据见
  `doc/evidence/UI-recent-folders/`。
- **M6 源码语法高亮**：已取消，保留 G5 验证记录。
- **W2 Wysiwyg 软换行（实现完成，待真实 IME 复核）**：按编辑区宽度软换行，
  光标/选区/IME/大纲仍按源字节定位；关闭自动换行恢复单行横向滚动；2026-11-13
  增加局部 CJK 避头尾（闭标点不开始可视行、开标点不结束可视行；完整 UAX #14
  暂缓，见 ADR-0007），并按当前可见标记动态换行：非活动行忽略隐藏标记宽度，
  活动行按显示源码重排，链接标签整体、可见 URL 在视口边缘断行；证据见
  `doc/evidence/W2/`。
- **S1 Source 模式虚拟化（实现完成，待验收）**：Source 改用 Wysiwyg 的
  `ListView` + lazy 行模型 + 隐藏 IME 输入；移除 500 行窗口提示；全文选择/复制、
  跨行拖选、软换行、查找/撤销/模式切换通过 Windows GUI 冒烟；真实微软拼音待复核。
  证据见 `doc/evidence/S1-virtual-source/`。
- **W3 Wysiwyg 表格渲染（实现完成，待验收）**：GFM 表格按表头/分隔行/表体渲染为
  网格，保留列对齐、行内样式；自动换行开启时每个宽表维护独立的底部横向滚动条与偏移，
  拖动/横向滚轮只平移当前表格；悬停右侧 16 px 条带中的 `+` 增列、悬停下方
  16 px 条带中的 `+` 增行，一次撤销事务并保留引用/列表前缀；单元格可在 Wysiwyg 内直接
  输入/选择/IME 编辑，`|` 自动转义，Tab/Enter/箭头导航；Source 仍可编辑原始
  Markdown。证据见
  `doc/evidence/W3-table-rendering/`。
- **W4 只读预览（实现完成，待 Windows GUI 验收）**：面包屑操作行新增锁形只读按钮；
  每标签独立状态，开启后在 Wysiwyg 中点击/选择 Markdown 符号不再显示原始文本，
  图片保持缩略图/占位、表格单元格保持渲染样式，右侧/下方增行/增列 `+` 条带隐藏；
  输入、格式化、链接、任务、表格结构命令与撤销/重做均被拒绝，关闭只读后恢复编辑、
  标记显隐和原撤销历史；状态栏显示“只读”。证据见
  `doc/evidence/W4-read-only-preview/`，手工脚本见
  `doc/milestones/W4-read-only-preview.md`。
- **M8.5 UI 打磨与鼠标光标（已完成）**：新增 `ui/theme.slint`/`ui/controls.slint`，
  统一颜色/字体/间距/控件高度与 hover/pressed/focus/disabled 状态；落实鼠标光标矩阵
  （I-beam、Pointer、Grab/Grabbing、ColResize、默认箭头），补充标签拖拽重排；
  800×600/150%/200% 截图、光标探针与 1 MB 性能记录见 `doc/evidence/M8.5/`。
- **M9 设置、主题与发布加固（非发布部分已完成）**：版本化 `config.json`（主题/
  字体/字号/自动换行/会话恢复/崩溃草稿）、浅色/深色/跟随系统、10 MB WYSIWYG
  内存优化（延迟行模型 + 文档提前释放）、proptest 不变量与设置故障演练；
  10 MB 打开的进程工作集峰值 M9 首测约 265 MB（第三阶段后约 250 MB）、
  20k 行 24.1 MB、10×1 MB 标签 22.4 MB。
  证据见 `doc/evidence/M9/`。2026-11-15 性能第一阶段修复布局二次扫描后，
  10 MB 核心打开（读 + 解析 + 布局）约 0.63 s，应用内完整重建约 0.8 s；
  峰值约 250 MB（headless m9 基准满足 ≤300 MB 目标），证据见
  `doc/evidence/PERF-phase1/`。2026-11-15 性能第二阶段为表格单元格普通文本、
  顶层空行首字符、单行选区替换和普通段落回车加入局部布局路径（1 MB 表格
  单元格约 0.03–0.04 ms、10 MB 约 0.07–0.08 ms；1 MB 回车约 2.4–2.8 ms、10 MB 约 26 ms），
  证据见 `doc/evidence/PERF-phase2/`。2026-11-15 第三阶段把 10 MB 工作集峰值
  降到约 250 MB（m9 基准达标），并把恢复快照序列化移出 UI 线程、缓存查找正则、
  按解码字节限制图片缓存；证据见 `doc/evidence/PERF-phase3/`。打包、三平台
  验收与 CI 按 2026-11-06 范围变更暂缓。
- 三平台 CI 门禁已暂缓（2026-11-02 范围变更）。开发期只在本机运行质量门禁；
  三平台构建/测试按 2026-11-06 范围变更暂缓，随 M9 发布收尾项补齐，可复用 `scripts/check.sh`。

## 环境要求

通用要求：

- Rust **1.99.1**（由 `rust-toolchain.toml` 固定）
- `rustfmt` 与 `clippy` 组件（`rustup component add rustfmt clippy`）
- 可访问 crates.io 的网络，或已配置的 Cargo 镜像/vendor 目录

### Windows 10/11 x64

- Visual Studio Build Tools 2019/2022，安装 **使用 C++ 的桌面开发** 工作负载
  （MSVC 工具链和 Windows SDK）。
- 目标三元组为 `x86_64-pc-windows-msvc`。

### macOS 13+

- 安装 Xcode Command Line Tools：`xcode-select --install`。
- Intel 或 Apple Silicon 上使用对应的 Rust 目标三元组即可。

### Ubuntu 22.04/24.04

安装 Slint 后端需要的系统库：

```bash
sudo apt-get update
sudo apt-get install -y \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libfontconfig1-dev libfreetype6-dev \
  libx11-dev libxcb1-dev libxi-dev libxcursor-dev \
  libxrandr-dev libxinerama-dev \
  libgl1-mesa-dev libegl1-mesa-dev libwayland-dev \
  pkg-config
```

## 构建与运行

```bash
# 开发构建
cargo build
cargo run

# 打开 fixture
cargo run -- fixtures/files/crlf.md

# 性能/手工验收必须使用 release（debug 下 Slint 布局明显更慢）
cargo run --release
cargo run --release -- fixtures/files/mixed-endings.md

# M5.5 WYSIWYG 原型
cargo run --release --example spike_wysiwyg_editor -- fixtures/markdown/kitchen-sink.md

# W1 主应用（默认 Wysiwyg，可在页面内切换 Source）
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

启动后显示 `Untitled — ChainNote` 和单文档编辑器：

- 工具栏：New / Open / Folder / Save / Save As / Undo / Redo / Find / Replace，
  Wysiwyg/Source 切换，B/I/S/行内代码/链接，设置，以及 M7 的大纲和块级格式
  （H1–H6、无序/有序/任务列表、引用、代码围栏）
- `Primary` 快捷键：`N` 新建、`O` 打开、`Shift+O` 显示/隐藏大纲、
  `Shift+K` 打开文件夹、`Shift+B` 显示/隐藏文件夹侧边栏、
  `S` 保存、`Shift+S` 另存为、`W` 关闭、`Q` 退出、
  `Shift+E` 切换 `Wysiwyg`/`Source`、`,` 打开设置
- Wysiwyg 默认视图：光标附近显示 Markdown 标记，其余隐藏；Setext 标题的 `=`/`-` 下划线在标题行选中/光标所在时显示；
  表格以浅灰网格渲染（表头/分隔行/表体、列对齐、行内样式），默认隐藏操作按钮；
  悬停右侧 16 px 条带中的 `+` 增列、悬停下方 16 px 条带中的 `+` 增行（一次撤销事务，保留引用/列表前缀）；
  单元格可在 Wysiwyg 内直接编辑（活动单元格显示原始标记，点击可见文字跳过标记），
  支持光标/选区/IME/Tab/Enter/箭头与 `|` 转义；独立本地图片未激活时显示缩略图，
  激活后可直接编辑源码；行内图片/原始 HTML 只读占位；front matter、引用式链接/
  脚注定义显示只读原文占位；任务复选框可点击切换；删除线绘制贯穿线，无斜体字形
  的 CJK 用色调辅助区分；引用按嵌套层级显示竖线/缩进（支持 1–3 个前导空格和
  列表项内引用），光标在正文时隐藏 `>`、光标到达前缀时用 `>` 替代竖线；
  有序列表新增/删除/粘贴项后自动重排后续同级编号（删除首项重置为 1，同一撤销
  事务，跳过代码块/只读占位），Enter 继续自动续写编号；代码块内的
  Enter/Backspace/块级格式不会触发列表或引用前缀；查找替换也走同一重排事务；
  深层 list→quote→list 前缀在 Enter 时保留完整链；空列表项 Enter
  退出列表；在列表/引用中按 Enter 续写前缀，空引用行再次 Enter
  退出引用；复制/剪切输出选区对应的 Markdown 源文本（完整可见片段自动补全
  周边语法标记，部分选区保留精确源字节；Source 保持精确源码）；编辑区右键菜单
  提供剪切/复制/纯文本复制/粘贴、撤销/重做/全选/查找所选与“格式/插入”
  （二级菜单）；插入菜单可插入链接、2×2 表格和代码块；链接上可打开/编辑/复制地址/
  移除，表格内可下方插行/右侧插列/删除行列/选中整表，任务行
  可切换完成状态；右键在选区外会先定位光标，选区内保持选区（纯文本复制去掉
  Markdown 标记，表格按单元格 Tab 分隔并跳过对齐行）
- 行内格式：`Primary+B/I`、`Primary+Shift+X`、`Primary+E`（兼容 ``Primary+` ``）；
  插入/编辑链接：`Primary+K`；`Primary+Click` 链接需确认后打开
- 块级快捷键：`Primary+1…6` 标题、`Primary+Shift+8` 无序列表、
  `Primary+Shift+7` 有序列表、`Primary+Shift+T` 任务列表、
  `Primary+Shift+9` 引用、``Primary+Shift+` `` 代码围栏；
  `Tab`/`Shift+Tab` 缩进/反缩进
- 左侧文件夹侧边栏可打开/关闭/刷新/拖动调宽，目录懒加载并沿用大纲的行高/缩进/展开标记；
  活动栏的 **打开文件夹** 与 **文件结构** 是两个独立按钮：前者始终打开系统文件夹选择器，
  后者只在已打开文件夹时显示/隐藏侧边栏；
  展示文件夹下所有可见文件；点击文件按 UTF-8 文本打开；活动文件高亮，切换标签时
  保持文件树的展开状态不变（可在设置中开启“切换标签展开”，自动展开祖先并滚动到
  活动节点）；标题栏刷新左侧的定位按钮可展开当前标签文件的祖先并滚动到其行，
  标签不在文件结构或没有可见节点时在错误条提示；从最近文件或对话框显式打开文件
  时展开其祖先目录；**Reopen** 可恢复上次文件夹；根目录和可见性随会话
  恢复；未打开文件夹时编辑区占满窗口
- 文件树右键菜单：文件/目录/空白区共用节点菜单，提供打开、新建子节点/同级节点、默认应用、
  文件管理器定位、复制路径、刷新、重命名与移入回收站删除；删除前阻止含未保存修改的标签；
  不提供关闭文件夹
- 标签页右键菜单：关闭、关闭其他标签页、关闭左侧标签页、关闭右侧标签页、关闭所有标签页；
  五个关闭命令始终显示，即使该方向/单标签下为空操作；
  右键不切换活动标签；批量关闭逐个保护未保存修改，关闭全部保留窗口
- 右侧大纲可折叠、可拖动宽度，并支持按标题层级折叠；
  点击标题跳转，光标移动时高亮当前章节
- Source 模式复用 Wysiwyg 的虚拟化行模型：全文档只实例化可见行，无 500 行
  窗口提示；“上一窗/下一窗”已移除；全选/复制/跨行拖选作用于完整文档
- 状态栏：路径、`Ln/Col`、选区字符数、文档字符数、词数、预计阅读时间、
  UTF-8、LF/CRLF、脏状态
- 未保存修改在新开/打开/关闭/退出前提示 Save / Discard / Cancel
- 文件对话框使用 `rfd` 原生实现
- M5 的左右分栏预览已由 W1 的单页模式取代；分栏面板、预览模型和会话字段已于
  2026-11-07 移除，Markdown 解析模型保留给 WYSIWYG/统计使用

完整人工验收脚本见 [M3 单文档编辑器外壳](doc/milestones/M3-editor-shell.md#8-手工验收脚本)，
当前剩余验收项和证据见 [M3 evidence](doc/evidence/M3/README.md)。

## 分发与安装（便携版）

当前发布形态是**无需安装的便携包**：Windows x64 的 ZIP 与 Linux x64 的 tar.gz
（Linux 另外可选 AppImage）。没有安装程序、文件关联、自动更新和代码签名；
macOS 包暂不产出（见 [M9 发布收尾](doc/milestones/M9-release-hardening.md)）。

### 生成发布包

```powershell
# Windows：dist/ChainNote-<version>-win-x64/ 与同名 .zip + dist/SHA256SUMS.txt
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -SkipChecks  # 跳过质量门禁
```

```bash
# Linux（建议在 Ubuntu 22.04 上构建，与声明的 glibc 基线一致）
scripts/package-linux.sh              # 需要 appimagetool 才会额外产出 AppImage
SKIP_APPIMAGE=1 scripts/package-linux.sh
```

两个脚本都会先跑 `scripts/check.*`，再把 `chainnote(.exe)`、`README.md`、`LICENSE`、
`CHANGELOG.md`、`THIRD_PARTY_NOTICES.md` 一起放进按版本命名的目录，压缩后输出
SHA-256。Windows 包使用静态 MSVC CRT，**不需要安装 Visual C++ 运行库**；
图标与版本资源由 `build.rs` 通过 `packaging/windows/chainnote.rc` 嵌入；图标源是
`ui/icon.svg`（墨竹卷轴插画），**原样使用**：`scripts/gen-icon.ps1` 只读取它并渲染出
`packaging/windows/chainnote.ico` 与 `ui/icon.png`（后者同时作为 Slint `Window.icon`
的标题栏/任务栏图标和 Linux 包图标），不修改、不简化、不重绘 SVG；
Windows 上窗口图标再按当前 DPI 从 exe 的多尺寸资源加载
（`app::platform::window_icon`），标题栏用 16/24 px 的原生渲染而不是缩放位图，
缺少 Windows SDK 的 `rc.exe` 时构建会降级为无图标并给出警告，
`scripts/package-windows.ps1` 则会把这种情况当作错误。

`dist/` 是构建产物，不进入版本库；发布时把 ZIP/tar.gz、`SHA256SUMS.txt` 与
发布说明一起上传，并在说明中写清版本号与对应提交。

### 使用方式

- Windows：解压后直接运行 `chainnote.exe`，可把任意 `.md` 文件路径作为参数；
  从网络下载的未签名程序首次运行会出现 SmartScreen 提示（“更多信息 → 仍要运行”）；
- Linux：解压后运行 `./chainnote`，或给 AppImage `chmod +x` 后直接执行；
  文件对话框走 xdg-desktop-portal，缺少 portal 的桌面环境下打开/另存对话框会失败；
- 配置、会话、恢复草稿与 `panic.log` 都写在本机用户目录（见下一节），
  卸载只需删除程序目录，不会自动删除这些数据。

### 许可

ChainNote 以 **GPL-3.0-only** 发布（见 `LICENSE`）。分发二进制时必须同时提供
对应源码，并保留 `THIRD_PARTY_NOTICES.md`；该文件由
`scripts/gen-notices.ps1` 从 `Cargo.lock` 生成，覆盖 Windows x64 与 Linux x64
的构建输入。Slint 采用 GPLv3/商业双许可，本项目按 GPLv3 使用。

## 版本管理

- **单一事实来源**：`Cargo.toml` 的 `version`（SemVer）。它自动流入 exe 的
  `VERSIONINFO`（`FileVersion`/`ProductVersion`）、便携包目录名与压缩包名，
  打包脚本还会校验 exe 的 `ProductVersion` 与之一致。
- **改版本**：

  ```powershell
  powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 0.2.0
  ```

  脚本会改写 `Cargo.toml`、用 `cargo update --workspace` 刷新 `Cargo.lock`，
  并打印后续发布步骤。预发布版本（如 `0.2.0-rc.1`）可用：`VERSIONINFO`
  的字符串字段保留后缀，数字字段取 `0,2,0,0`。
- **发布步骤**：

  1. 运行上面的 bump 脚本；
  2. 把 `CHANGELOG.md` 的 `[Unreleased]` 段改成 `## [0.2.0] — YYYY-MM-DD`；
  3. `scripts/check.ps1` 过门禁，再跑打包脚本；
  4. 提交后打标签：`git tag -a v0.2.0 -m "ChainNote 0.2.0"`，并附对应源码归档；
  5. 把压缩包、`SHA256SUMS.txt` 与证据一起归档。

- **自检**：`scripts/bump-version.ps1 -Check` 对比 `Cargo.toml`、`Cargo.lock` 与
  `CHANGELOG.md`；锁文件不一致时返回非零退出码。
- **0.x 语义**：1.0 之前不承诺兼容；功能或行为变化升 MINOR，修复升 PATCH。

## 设置与主题

设置保存在本机配置目录，不包含文档正文或完整文档路径：

- Windows：`%APPDATA%\ChainNote\config.json`
- macOS：`~/Library/Application Support/ChainNote/config.json`
- Linux：`$XDG_CONFIG_HOME/chainnote/config.json`（未设置时为
  `~/.config/chainnote/config.json`）

设置工具栏的“设置”按钮或 `Primary+,` 打开设置界面。支持：

- 主题：浅色 / 深色 / 跟随系统（使用 Slint 平台调色板；无法检测时退化为浅色）；
- 编辑器字体与字号（10–32，默认 Maple Mono Normal NL NF CN 16）；字体族建议使用等宽字体；
  非等宽字体会显示可关闭警告（Source 仍可用，Wysiwyg 不保证比例字体对齐）；
- 自动换行：影响 Source 与 Wysiwyg；Wysiwyg 按编辑区宽度软换行，宽表使用每张表自己的
  底部横向滚动条，关闭后长行与表格恢复编辑区横向滚动；
- 按原边距居中：Source 与 Wysiwyg 共用（默认关闭）；关闭时铺满编辑区并保持 28 px
  边距，开启且自动换行时居中显示 860 px 写作栏；
- 切换标签展开：默认关闭；开启后切换标签自动展开活动文件的祖先目录并把文件树
  滚动到活动节点，显式打开文件时始终展开目标祖先；
- 恢复上次会话：关闭后启动只打开一个新文档，不删除已有会话文件；
- 崩溃草稿恢复：关闭后不再写入或提示恢复快照；
- 最近文件夹/最近文件记录上限（1–50）通过配置文件 `recent.max` 调整。

非法值、损坏 JSON 或未来版本会回退默认值并在错误条提示；设置写入失败不会阻塞
编辑。恢复/会话/设置文件均为本地文件，应用不发送遥测或自动网络请求；崩溃时会在
数据目录写入 `panic.log`（只包含 panic 位置和消息，不记录正文）。

**已知限制**：软换行按实测 glyph class（ASCII/space/CJK/emoji/ZWJ/flag/VS16）宽度计算；
非等宽字体会显示可关闭警告，Source/Wysiwyg 均按等宽近似；粗体/斜体与任意 ZWJ 变体仍是近似；
CJK 回退字体在部分字号（尤其默认 16 px）会受渲染器 hinting/整像素取整影响，同样式的
不同汉字可见墨迹高度可能相差 1–3 px（例如 `没` 比 `有` 矮、`做` 偏上），但布局 advance
与行盒一致，不影响光标/选区；暂未修复，见 `doc/evidence/W2/README.md` 7.5；
CJK 标点采用局部避头尾表而非完整 UAX #14，泰文/高棉文等复杂上下文断行未覆盖；
完整 UAX #14 会新增 URL/ASCII 符号或 Markdown 标记断点，暂缓（ADR-0007）；
无斜体字形的 CJK 仅用色调区分，不是真正倾斜（真正倾斜列为 roadmap P6，未排期）；
行内图片仍显示原始 Markdown；独立本地图片按文档目录显示缩略图并可激活编辑源码
（P7 第一阶段，待验收），缺失/远程/损坏图片降级为占位；图片刷新、自然尺寸与插入
仍在 roadmap P7 后续阶段；
文件夹侧边栏没有文件监视，外部新增/删除需手动刷新；编辑器在标签切换/点击当前标签/重新保存时检查外部修改，
停留在当前标签且不交互时不会自动刷新；隐藏项、符号链接不列出，
非 UTF-8/二进制文件会显示但点击后按文本打开会提示错误；非 UTF-8 根路径不写入会话；
文件树右键菜单不提供键盘 F2/Delete、批量多选、拖拽移动或文件操作撤销；
HTML 实体不还原；
窗口宽度变化后会按视口顶部的源行/像素锚点恢复滚动位置，极端情况下可能有一行以内的偏差；
复制/剪切输出 Markdown 纯文本（选区对应源文本，完整可见片段补全周边标记），
不提供富文本/HTML 剪贴板；
10 MB WYSIWYG 目标以进程工作集为准，测量口径见 `doc/verification.md` 7.1。

## 测试与质量门禁

在仓库根目录运行：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

M1/M3 相关检查：

```bash
cargo test --test file_service
cargo test --test editor_controller
cargo test document
cargo test --release --test large_file
```

使用脚本一次跑完全部门禁：

```powershell
# Windows PowerShell
.\scripts\check.ps1

# M9 发布基准（release，手动；包含 10 MB/20k 行/10 标签）
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

```bash
# macOS / Linux
./scripts/check.sh
```

## 离线或镜像环境

如果无法访问 crates.io，可以在 `~/.cargo/config.toml` 中配置 Cargo 镜像，或使用
`cargo vendor` 离线构建。Cargo 可能继承失效的系统代理（例如 Git 的
`http.proxy=localhost:...`）；遇到网络错误时，清除 Cargo 代理设置或显式指定可用代理。
本地镜像配置不要提交到仓库。

## 仓库结构

```text
build.rs                  slint-build 入口 + Windows 图标/版本资源嵌入
packaging/windows/        chainnote.ico 与 chainnote.rc（图标、VERSIONINFO）
packaging/linux/          chainnote.desktop（图标取 ui/icon.png 与 ui/icon.svg）
scripts/package-windows.ps1   Windows x64 便携 ZIP 与 SHA-256
scripts/package-linux.sh      Linux x64 tar.gz / AppImage 与 SHA-256
scripts/gen-notices.ps1       生成 THIRD_PARTY_NOTICES.md
scripts/bump-version.ps1      改版本并刷新 Cargo.lock（-Check 自检）
scripts/gen-icon.ps1          ui/icon.svg → ico（exe）与 ui/icon.png（窗口图标）
ui/app-window.slint       M3 单文档编辑器外壳
ui/icon.svg               应用图标源（ico/png 由 scripts/gen-icon.ps1 生成）
ui/icon.png               由 svg 生成的 256 px 位图（Slint 窗口图标、Linux 图标）
src/main.rs               Slint 窗口启动与命令行入口
src/lib.rs                无 UI 库入口，供 headless 测试使用
src/core/                 文档模型、行索引、窗口映射、类型化错误（不依赖文件系统/Slint）
src/app/editor_controller.rs  单文档控制器与未保存状态机
src/app/settings.rs       版本化设置、校验、原子保存
src/app/diagnostics.rs    panic 日志（不含正文）
src/app/file_service.rs   UTF-8 读取、换行/BOM 策略、原子保存
src/app/platform/fs.rs    平台相关的原子替换
src/app/platform/file_dialog.rs  rfd 原生文件对话框封装
src/ui_bridge/            Slint 桥接、换窗与 UI 状态同步
tests/                    控制器、文件服务、文档/文件往返、1 MB 大文件测试
fixtures/files/           字节精确的 LF/CRLF/BOM/混合换行/非法 UTF-8 夹具
examples/                 手工验收辅助工具与原型的可执行入口
spikes/                   M2 渲染夹具与窗口捕获脚本（不进入正式构建）
doc/                      路标、验收规范、ADR 与证据
```

## 平台策略

- 开发期的 UI 手工验收在 Windows 上进行。
- `scripts/check.*` 可在 Windows、macOS、Ubuntu 上运行；CI 暂缓，本地门禁以 Windows 开发机为准。
- Windows 使用 `MoveFileExW` 原子替换；Unix 使用同目录 `rename` 并同步父目录。
- 混合换行/孤立 CR 在保存时统一为 LF，这是 M1 的明确行为。
- v0.1 仅支持 UTF-8；非法 UTF-8 返回带字节偏移的错误，不做 lossy 替换。

## 已知限制（M1）

- 混合换行或孤立 CR 文件保存为 LF。
- 非 UTF-8 路径以 `PathBuf`/`OsStr` 传递，UI 展示可能 lossy（M3）。
- v0.1 不保证符号链接的特殊保存语义。
- 外部文件修改监视、编码选择器和撤销历史不在 M1 范围内（M4/M9）。
- 自动换行同时影响 Source 与 Wysiwyg；关闭时 Source/Wysiwyg 均恢复单行横向滚动。Wysiwyg
  开启时宽表使用各自的底部滚动条（位于表格最后一行），表格高度超过视口时需先
  滚到表格末尾才能看到该滚动条。
- 窗口宽度变化后的 Wysiwyg 重新换行会按视口顶部锚点恢复位置；极端情况下可能有一行以内的偏差。
- 字体族按等宽字体设计；非等宽字体会显示可关闭警告。非表格行的光标 x 使用
  可见行前缀的 Slint 实测宽度；换行、选区、鼠标命中和表格单元格仍使用
  `FontMetrics` 近似，比例字体/复杂 shaping 不保证。CJK/emoji/空格/带圈数字
  宽度由隐藏 `Text` 实测
  （2026-11-07 W2 字体度量修复）。
- M9 的 Windows/macOS/Linux 打包、签名与三平台干净环境验收按 2026-11-06 范围变更暂缓。

## 相关文档

- [路标总表](doc/roadmap.md)
- [验证与验收规范](doc/verification.md)
- [M0 证据](doc/evidence/M0/README.md)
- [M1 文档核心与文件读写](doc/milestones/M1-document-core.md)
- [M1 证据](doc/evidence/M1/README.md)
- [ADR-0003 原子保存策略](doc/decisions/ADR-0003-atomic-save.md)
