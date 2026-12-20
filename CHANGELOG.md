# Changelog

All notable changes to ChainNote are recorded here. `1.0.3` is the first published release: the `1.0.0` section adds P1 local Markdown links, P2 heading anchors, W5 footnotes/HTML text, P11 image tabs, P12 node reference sync and P13 folder demotion, plus later fixes; the `0.1.0` section records the M0–M10.9 development cycle, including W1–W4 Wysiwyg, S1 source virtualization, P7 local images, P9 non-Markdown defaults and P10 UI localization, and was not tagged or published on its own; the `1.0.1` section lists the fixes merged after the `v1.0.0` tag, the `1.0.2` section lists the Windows short-path handling fix merged after the `v1.0.1` tag, and the `1.0.3` section lists the Windows folder-operation short-path fix merged after the `v1.0.2` tag; the tag CI for `v1.0.0`, `v1.0.1` and `v1.0.2` failed before publishing any artifact. Packaging is limited to the portable Windows 11 amd64 ZIP and Debian 13 amd64 tar.gz; installers, code signing, macOS and other platforms remain out of scope, and M9 acceptance is two-platform only (2026-11-30 platform scope, ADR-0017).

## [Unreleased]

### 点击当前文件保持编辑区视口（2026-12-20）

#### Fixed

- 文件结构点击当前文件、点击当前标签、磁盘重载与编码切换等同一文档重载不再先把 `editor-view.content-y` 重置为 0 再靠 0 ms 定时器恢复，避免滚动条向上跳动和当前标签页抖动；同文档重载改用保持视口的行模型重建并跳过延迟滚动恢复。

### 写作栏居中默认开启（2026-12-20）

#### Changed

- 编辑器默认设置中 `editor.center_layout` 由关闭改为开启：Source 与 Wysiwyg 在自动换行时默认居中显示 860 px 写作栏。新安装、无配置文件及配置中缺失该字段时生效；已保存的 `false` 保持不变。

### 文件结构 Delete 快捷键删除选中节点（P20 扩展，2026-12-20）

#### Added

- 文件结构快捷键状态激活时，选中文件或文件夹节点后可按 `Delete` 触发与右键“Delete…”相同的移入系统回收站确认流程：继续拦截含未保存修改的标签、显示确认对话框、关闭受影响的干净标签并同步删除后父节点还原；工作区根节点按 `Delete` 无操作且不修改编辑区，未激活树选择时 `Delete` 仍由编辑器处理（ADR-0029，验收见 `doc/milestones/P17-folder-clipboard.md` P20-AC3）。
- 节点右键“Delete…”菜单项显示 `Delete` 快捷键提示；根菜单不显示。

#### Changed

- 右键删除与 `Delete` 快捷键共享 `ui_bridge::request_folder_delete` 确认入口，未保存拦截、对话框文案与回收站/还原流程保持唯一实现；`Backspace`、含修饰键的 `Delete` 或其他按键仍退出文件树选择并交给编辑器处理。

### 文件结构剪贴板、系统剪贴板互通与快捷键（P17–P20，2026-12-20）

#### Added

- 文件结构节点右键菜单新增“复制”“剪切”“粘贴”；工作区根标题与空白区菜单在剪贴板或系统文件列表非空时提供“粘贴”；文件行右键同样提供“粘贴”：可提升的 Markdown 文件节点按子节点粘贴（提升为文件夹节点并把粘贴项放入其子目录），附件等叶子文件粘贴到所在父目录；应用内使用进程内文件剪贴板，不写入会话或设置（ADR-0029，验收见 `doc/milestones/P17-folder-clipboard.md`）。
- 复制保留原文件字节并递归复制文件夹（含空目录），同名自动选择 `stem-N.ext`/`name-N`；复制文件夹顶层改名时同步重命名自身隐藏笔记使副本仍为文件夹节点；拒绝符号链接、特殊条目、复制到自身/子目录与目标保留笔记名，递归失败回滚本次新建目标。
- 剪切粘贴复用既有移动规则（同父目录/同名/自身子目录拒绝且不覆盖），成功后清空内部剪贴板并同步打开标签、最近文件与文件树展开；复制后保留剪贴板可连续粘贴，并刷新/揭示新路径。
- 新增 `app::platform::clipboard` 统一读取/写入系统文件列表：系统文件管理器复制文件/文件夹后在文件结构粘贴（仅复制、不读取剪切标记、不移动/删除源，支持多文件/文件夹、递归目录、去重、预校验、同名编号与失败回滚）；应用内右键“复制”将单个源路径发布到系统文件剪贴板供文件管理器粘贴（仅复制、Cut 不写入系统剪贴板/剪切标记，写入失败保留内部剪贴板并在错误条提示，回读系统列表更新来源快照）。
- 内部剪贴板与系统来源通过快照区分优先级：系统列表变化时优先系统来源并清除旧内部剪贴板，相同列表保留内部 Cut；系统粘贴后保留系统剪贴板可重复粘贴。
- 文件结构节点支持 `Ctrl+C`/`Ctrl+X`/`Ctrl+V` 快捷键：点击文件/文件夹行、展开箭头、根标题、下方空白处（选择工作区根）或打开节点右键菜单后激活，复用右键菜单动作；修饰键事件不清除选择，其他按键、点击编辑区、切换标签或文本编辑退出树快捷键状态并恢复编辑器快捷键；菜单项显示快捷键提示；重命名/移动重绑定选择路径，删除/新工作区/关闭菜单清除。

#### Changed

- 抽取拖拽移动的 `apply_moved_entry` 供剪切粘贴与拖拽移动共用；`file_ops::paste_into_note`/`paste_copies_into_note` 复用节点提升/回滚规则；`apply_pasted_note_paths`/`apply_copied_paths` 统一同步标签、最近文件、树展开、布局、恢复与会话；`app::file_ops` 集中复制/剪切/粘贴校验与编号命名，文件复制继续复用 `file_service::copy_file_to_new`；`app::platform::clipboard` 集中平台剪贴板读写；`ui_bridge` 负责来源优先级、树选择与快捷键路由。

#### Fixed

- 文件结构下方空白处左键点击选择工作区根节点，剪切后可直接 `Ctrl+V` 粘贴到工作区根；修饰键（Control/Shift/Alt/Meta 等）按键事件不提前清除文件树选择，修复按 `Ctrl+V` 误粘贴到编辑区的问题。

### 移动最后子节点时还原文件节点（P21，2026-12-20）

#### Fixed

- 将文件夹节点的唯一子节点剪切并粘贴到其他文件夹、工作区根或 Markdown 文件节点子目录后，父文件夹节点只剩隐藏笔记时自动还原为同级 `<folder>.md` 并删除空目录；拖拽移动唯一子节点离开文件夹同样触发还原（ADR-0021，验收见 `doc/milestones/P13-folder-demotion.md`）。
- 移动后还原复用 P13 的前置条件、引用重写、标签/最近文件同步与回滚；快捷键选择目标同步更新为还原文件，还原失败不回滚移动并显示类型化警告 `Moved, but could not restore the parent note: {error}`（已补 zh_CN 翻译）。

## [1.1.0] — 2026-12-19

### 非 UTF-8 文本手动切换显示编码（P16，2026-12-19）

#### Added

- 非 UTF-8 只读页签的状态栏编码项可点击切换受支持的遗留显示编码或恢复自动识别，菜单含当前自动识别编码并标记手动覆盖；“更多操作”菜单提供同一入口，支持键盘操作并在界面翻译清单中覆盖文案（ADR-0028，验收见 `doc/milestones/P16-encoding-switch.md`）。
- 手动切换只重新解码显示，不修改源文件字节、BOM 或换行风格，不解除 Source 只读、不进入脏状态也不写恢复草稿；显式选择编码始终允许显示，不设非法序列数量或控制字符比例门槛，非法字节以 `U+FFFD` 替代并显示可关闭警告；文件缺失、读取失败或外部同步失败时保留原显示与原编码并返回类型化错误，自动识别打开/重载仍沿用既有阈值与二进制筛查。

#### Changed

- 文档同时记录自动识别编码与当前显示编码；手动选择只在当前激活期间有效，切换标签、点击当前标签、重新打开、重载、恢复自动识别与会话恢复都恢复自动识别编码，不写入会话/最近文件/设置；重命名/移动保留当前显示并在下次激活或重载恢复。
- `core::encoding` 继续作为编码列表、筛查、阈值与解码唯一实现，`app::file_service` 增加按明确编码的显示读取，`app::editor_controller` 与 `app::tab_manager` 负责原子切换、复位与只读边界；UTF-8 打开/编辑/保存热路径不变。

### 非 UTF-8 文本只读显示（P15，2026-12-19）

#### Added

- 打开受支持的遗留编码文本并以 Source 只读显示：UTF-16LE/BE（BOM 或无 BOM 的明确 NUL 模式）、GBK/GB18030、Big5、Shift_JIS、EUC-JP、EUC-KR、常用 Windows-125x/ISO-8859、IBM866、KOI8-U；UTF-32、二进制与无法识别编码仍返回类型化错误（ADR-0027，验收见 `doc/milestones/P15-non-utf8-readonly.md`）。
- 状态栏显示检测到的源编码与只读；编码只读不可解除，锁形只读按钮、保存/另存为与模式切换禁用，编辑、撤销/重做、格式化、表格/任务/链接修改、粘贴图片与查找替换被拒绝；查找、选择和复制仍可用。
- 解码时少量非法字节序列替换为 `U+FFFD` 并在可关闭错误条警告：小于 4 KiB 最多 1 处，其余最多 16 处且非法源字节不超过总长度的 0.1%，超出按无法可靠解码拒绝。

#### Changed

- UTF-8 保持严格读取与可编辑快路径；文档打开/重载新增显示解码路径，文件操作、引用同步、隐藏笔记判断、标题建议、子节点预览与辅助 JSON 仍使用严格 UTF-8，非 UTF-8 文件保持原字节不重写。
- 非 UTF-8 文档重载时重新识别编码（变为合法 UTF-8 后可恢复编辑）；重命名保留编码只读并跳过引用同步；会话恢复重新识别；命中非 UTF-8 路径的旧恢复草稿转为未命名文档并提示，不覆盖原文件。
- 新增纯 Rust 依赖 `encoding_rs` 与 `chardetng`（Apache-2.0/MIT，GPL-3.0-only 兼容）。

### 分块行存储与块相对坐标（P14，2026-12-19）

#### Changed

- WYSIWYG 行布局由单一 `Vec<Row>` 改为按 128 行目标分块的行块存储（超过 256 行拆分、过小合并，合并后不超过 256 行）；行不再保存文档全局源码偏移、顶部坐标与视觉行号，改由块内数据与 Fenwick 前缀索引经 `RowView`/布局访问器计算，插入、删除与块级替换只改动命中块和 `O(log blocks)` 索引，后续行不再整体平移字段（ADR-0026，验收见 `doc/milestones/P14-chunked-row-storage.md`）。
- 10 MB 文档普通段落回车 p95 由约 9.5 ms 降到约 0.1 ms（目标 <3 ms 达成），单行增量输入、块级/容器/表格结构编辑、单块撤销与 rewrap 同步改善；`Row` 由 240 B 降到 216 B，10 MB 打开工作集峰值由同机约 280.4 MB 降到约 267.9 MB，整文打开仍约 0.63 s（性能口径见 `doc/verification.md` 7.2）。
- 迁移核心、UI 桥接、示例与测试中的全局行坐标访问到 `RowView`/`WysiwygLayout` 访问器；表格网格继续使用文档绝对坐标并在局部编辑时平移，Markdown、光标、选区、IME、表格与撤销行为不变。

### WYSIWYG 结构化编辑增量（P8，2026-12-19）

#### Added

- WYSIWYG 中段落、标题、分隔线与独立图片等顶层叶子块内的结构性编辑（输入 `*`、`_`、`~`、反引号、方括号、`!`、`|` 等 Markdown 标记，或一次编辑跨越同一块窗口的多行）改为块级增量重解析：按空行边界取编辑所在的最小完整窗口，只重解析并替换窗口行，增量平移后续行的源码偏移、顶部坐标与视觉行号，并通过既有局部行通知刷新行模型而不重置 `ListView`；结果与全量重建逐行/逐 span 一致（ADR-0024，验收见 `doc/milestones/P8-incremental-wysiwyg.md`）。
- 列表、引用、代码块与表格结构编辑纳入同一块窗口重解析：表格重算后平移网格、续接表索引并校正边界添加行几何，表格结构命令（增删行列、清空/整表删除等）与只读范围/每表滚动偏移同步走增量路径；原始 HTML 块、front matter、引用式链接定义、脚注定义、未闭合容器与跨空行列表缩进边界继续回退全量重建。
- 新增按顶层块的文档分析缓存（outline 与字数统计）：本地编辑只重解析受影响块并同步更新缓存，outline 形状不变时复用现有大纲模型并重映射折叠项；命中缓存的防抖刷新不再整篇解析，无法证明一致的窗口回退全文分析（ADR-0025）。
- 单块撤销复用同一局部增量布局与分析缓存路径，不重置行模型；布局维护并行行宽缓存并在收缩内容宽度时扫描紧凑数组，行与宽度向量预留少量插入余量。

#### Fixed

- 修复有序列表项被单行编辑清空或补全时未重新解析的问题（例如把可打断段落的 `1. r` 改为 `1.  ` 后段落合并），这类列表项空白状态变化现在回退到全量解析。

#### 后续

- P8.0 的块相对坐标、前缀索引与分块行存储从 P8 拆分为 P14，已由 P14（2026-12-19）交付，10 MB 普通段落回车 p95 降至约 0.1 ms（目标 <3 ms 达成，见 `doc/roadmap.md` P14 与 `doc/verification.md` 7.2）。

### 修复输入法在 Markdown 元素附近遮挡后续文本（2026-12-19）

#### Fixed

- 修复 Wysiwyg 中插入光标位于 `[`、`]`、链接目标、脚注引用、图片源码或其他行内 Markdown 标记内外等位置时，输入中文拼音回退到覆盖层并遮住后续文本的问题：临时预编辑现在在这些位置插入普通文本范围或扩展对应的行内标记范围，组合文本与候选词替换继续按行内布局排版并推右后续文本，提交/取消后恢复原布局；真实编辑仍走完整 Markdown 重解析。新增 `core::wysiwyg` 的 `preedit_near_inline_markers_stays_inline_and_reverses`、`preedit_updates_inside_a_link_marker_stay_inline` 与 `preedit_keeps_inline_layout_after_revealed_inline_markers` 回归测试。

### 图片语法本地路径补全（2026-12-19）

#### Fixed

- 修复 Wysiwyg 中 `![alt](路径` 没有本地文件/目录建议的问题：行内补全的源文本扫描现在同时识别 `[text](...)` 与 `![alt](...)`，图片目标共享工作区/当前文档目录、打开标签和最近文件候选，选择目录仍追加 `/` 并刷新；图片目标不显示 `#` 标题建议，转义的 `\!` 仍按普通链接处理。

### 行内图片（2026-12-18）

#### Added

- WYSIWYG 支持与文字同行的单行本地行内图片：按段落、标题、列表、引用和脚注正文中的 1.5 em × 1.25 em 有界原子槽渲染，槽内保持纵横比，参与软换行、光标、选区与命中测试；表格单元格、跨多行语法与链接标签内图片保持源文本/占位。光标进入图片源码范围或点击图片槽时显示原始 Markdown 供编辑，离开后恢复图片；只读预览不显示源码。
- 行内图片复用本地图片路径安全、格式白名单、16 MB/32 MP 限制与文档级缓存，按可见行按需解码；缺失或不支持目标显示紧凑 alt/错误占位。右键“刷新图片”、标签激活元数据复核与同一本地路径别名失效同时覆盖独立图片行与行内图片，不引入文件监视或后台轮询（ADR-0023，验收见 `doc/milestones/P7-inline-images.md`）。

### 图片自然尺寸移出候选范围（2026-12-18）

#### Changed

- 明确不做图片自然尺寸：WYSIWYG 独立图片行固定 180 px，独立图片查看页签按窗口适配，均不提供自然尺寸切换；`doc/roadmap.md` 第 8 节 P7 剩余候选仅保留行内图片。

### 渲染模式点击图片不再触发视口跳动（2026-12-18）

#### Fixed

- 修复渲染模式（Wysiwyg）点击图片行时页面抖动和滚动条大幅跳转：简单点击释放只应用活动行 Markdown 标记重排并保持点击时的视口，不再调用自动滚动到光标；只有实际拖选改变光标/选区后，释放时才执行最终光标可见滚动。避免 180 px 图片行在平均行高虚拟坐标下被误判为视口外而引发滚动与滚动条重估。

### 图片刷新（2026-12-18）

#### Added

- WYSIWYG 独立图片行右键菜单新增“刷新图片”：强制重新解析、读取并从新字节解码当前本地图片（绕过 Slint 进程级路径缓存），同一本地路径的多个 destination 同步失效；缺失/错误占位可恢复，手动刷新失败通过现有 shell 通知与图片行占位显示。
- 标签激活、点击当前标签或文档重载时，对当前文档已缓存的图片执行一次元数据（修改时间 + 文件大小）复核；变化项只移除缓存并在对应行下次绘制时按需解码，未知元数据可重试；不预解码离屏图片，不引入文件监视或后台轮询，不改变 Markdown 文本、revision、脏状态、撤销/重做、光标、选区或滚动位置；只读预览允许刷新。范围不含行内图片与 P11 图片页签刷新（ADR-0022，验收见 `doc/milestones/P7-image-refresh.md`）。

### 发布流程与版本元数据优化（2026-12-18）

#### Changed

- `Cargo.toml` 为唯一版本号来源，`CHANGELOG.md` 记录发布历史与发布说明，实际发布产物与状态以 GitHub Releases 为准；`doc/roadmap.md`、`doc/release.md` 与 `doc/milestones/M9-release-hardening.md` 不再随版本变更更新易变版本状态。
- `scripts/bump-version.ps1` 在改版本号时自动把 `CHANGELOG.md` 的 `## [Unreleased]` 合并为 `## [<version>] — YYYY-MM-DD`（缺少该小节时报错退出）；`-Check` 要求 `Cargo.lock` 与 `CHANGELOG.md` 最新已发布小节均等于 `Cargo.toml` 版本；新增 `tests/version_metadata.rs` 在 `cargo test --all-targets` 中执行同一校验。
- 精简文档：平台矩阵、CI 参数、门禁命令、性能数字、工具链版本、包内文档/图标清单与用户数据路径统一引用单一事实来源，移除 `README.md`/`README.en.md`、`doc/README.md`、`doc/release.md`、`doc/development.md`、`doc/verification.md`、`doc/roadmap.md`、`doc/known-limitations.md`、`doc/design/wysiwyg-incremental.md` 与里程碑文档中的重复枚举；`doc/decisions/README.md` 只保留链接与标题。

## [1.0.3] — 2026-12-18

首个实际发布产物的版本：`v1.0.2` tag 的 tag CI 在 Windows 门禁失败，未发布任何包或 GitHub Release，因此保留已推送的 `v1.0.0`、`v1.0.1`、`v1.0.2` tag 不动，改以 `1.0.3`（PATCH）发布，`v1.0.3` tag 的 tag CI 成功并首次产出双平台便携包与 GitHub Release；v1.0 功能范围见 `[1.0.0]`、`[1.0.1]`、`[1.0.2]` 与 `[0.1.0]` 小节。

### 版本号更新与 1.0.3 发布准备（2026-12-18）

#### Changed

- 版本号由 `1.0.2` 升至 `1.0.3`（`Cargo.toml`、`Cargo.lock`、exe `VERSIONINFO` 与便携包名一致）；`CHANGELOG.md` 新增 `## [1.0.3] — 2026-12-18`，并同步 `doc/release.md` 第 4、7 节、`doc/roadmap.md` 与 M9 发布状态；已推送的 `v1.0.0`、`v1.0.1`、`v1.0.2` tag 保持不变；`1.0.3` release commit 与 `v1.0.3` tag 已创建并推送，`v1.0.3` tag CI 成功并发布产物。

### 修复文件夹操作在 Windows 短路径下的路径处理（2026-12-18）

#### Fixed

- 文件夹重命名与拖拽移动在 Windows 下按平台实际存储路径匹配目录，临时目录 8.3 短名、长路径及混合分隔符不再导致目录展开状态或当前文件定位不一致。

## [1.0.2] — 2026-12-18

原计划作为首个实际发布产物的版本，但未产出产物：`v1.0.1` tag 的 tag CI 在 Windows 门禁失败，未发布任何包或 GitHub Release，因此保留已推送的 `v1.0.1` tag 不动，改以 `1.0.2`（PATCH）发布；`v1.0.2` tag 的 tag CI 同样在 Windows 门禁失败，实际首个发布产物的版本为 `1.0.3`（见 `[1.0.3]`）。v1.0 功能范围见 `[1.0.0]`、`[1.0.1]` 与 `[0.1.0]` 小节。

### 版本号更新与 1.0.2 发布准备（2026-12-18）

#### Changed

- 版本号由 `1.0.1` 升至 `1.0.2`（`Cargo.toml`、`Cargo.lock`、exe `VERSIONINFO` 与便携包名一致）；`CHANGELOG.md` 新增 `## [1.0.2] — 2026-12-18`，并同步 `doc/release.md` 第 4、7 节、`doc/roadmap.md` 与 M9 发布状态；已推送的 `v1.0.0`、`v1.0.1` tag 保持不变；`1.0.2` release commit 与 `v1.0.2` tag 已创建并推送。

### 修复文件夹活动刷新的 Windows 短路径处理（2026-12-18）

#### Fixed

- 文件夹活动刷新在 Windows 下按平台实际存储路径匹配目录，临时目录 8.3 短名、长路径及混合分隔符不再导致目录定位或折叠路径不一致。

## [1.0.1] — 2026-12-18

原计划作为首个实际发布产物的版本，但未产出产物：`v1.0.0` tag 的首次 tag CI 在双平台门禁失败，未发布任何包或 GitHub Release，因此保留已推送的 `v1.0.0` tag 不动，改以 `1.0.1`（PATCH）发布；`v1.0.1` tag 的 tag CI 同样在 Windows 门禁失败，实际首个发布产物的版本为 `1.0.3`（见 `[1.0.3]`）。v1.0 功能范围见 `[1.0.0]` 与 `[0.1.0]` 小节。

### 版本号更新与 1.0.1 发布准备（2026-12-18）

#### Changed

- 版本号由 `1.0.0` 升至 `1.0.1`（`Cargo.toml`、`Cargo.lock`、exe `VERSIONINFO` 与便携包名一致）；`CHANGELOG.md` 的 `[Unreleased]` 合并为 `## [1.0.1] — 2026-12-18`，并同步 `doc/release.md` 第 4、7 节、`doc/roadmap.md` 与 M9 发布状态；已推送的 `v1.0.0` tag 保持不变；`1.0.1` release commit 与 `v1.0.1` tag 已创建并推送。

### 点击正文末尾下方空白定位到文末（2026-12-18）

#### Fixed

- Wysiwyg 与 Source 中点击正文末尾下方的空白区现在等同于点击文末：此前只有内容高于视口的长文档带有可点击的尾部空白行，短文档的列表模型在最后一行后没有行，空白区点击没有命中行指针回调，光标不会移动。现在短文档会用 UI-only 尾行精确填满剩余视口高度（不增加滚动范围），编辑区两侧留白在末行以下的左键点击也会经同一文末映射定位光标；文末为表格时仍吸附到末格，Shift 点击以文末为端点扩展选区。

### 镜像同步改为每小时运行（2026-12-18）

#### Changed

- `.github/workflows/sync-from-gitee.yml` 的定时同步由每天 UTC 01:23 改为每小时第 23 分钟（`23 * * * *`），继续避开整点队列；同步推送分支/tag、清理已删除引用与手动触发行为不变。
- 同步更新 `doc/development.md`、`doc/verification.md`、`doc/README.md`、`doc/milestones/M9-release-hardening.md` 与 `doc/release.md` 中的运行频率说明。

### 修复 tag 发布门禁的跨平台路径校验与测试（2026-12-18）

#### Fixed

- 独立图片的直接路径校验同时检查原始拼写与绝对化后的路径，Debian 下以 `\\server\share\...` 或 `\\.\...` 开头的路径不再因被当作相对路径拼接到当前目录而绕过 UNC/设备路径拒绝。
- 文件夹树测试按平台实际存储路径（Windows 展开临时目录 8.3 短名并统一分隔符）构造期望根路径，Windows CI runner 下的折叠、路径返回与根笔记测试不再与真实规范路径不一致。

#### Tests

- 修复后 `scripts/check.ps1` 通过：fmt、clippy、`cargo test --all-targets` 52 套件 1046 passed / 0 failed / 20 ignored、`cargo build --release`、`cargo test --release --test large_file` 与 PowerShell 语法检查。

## [1.0.0] — 2026-12-17

### 版本号与发布准备（2026-12-17）

#### Changed

- 版本号由 `0.1.0` 升至 `1.0.0`（`Cargo.toml`、`Cargo.lock`、exe `VERSIONINFO` 与便携包名一致）；`CHANGELOG.md` 的 `[Unreleased]` 合并为 `## [1.0.0] — 2026-12-17`，并同步 `doc/release.md` 第 4、7 节与 M9 发布状态。

#### Tests

- 本地质量门禁在 release commit 工作树通过：`scripts/check.ps1`（fmt、clippy、`cargo test --all-targets` 52 套件 1046 passed / 0 failed / 20 ignored、`cargo build --release`、`cargo test --release --test large_file` 1 passed 与 PowerShell 语法检查）。

### 发布文档对齐 tag CI 流程（2026-12-17）

#### Changed

- 移除手动重建双平台包与手写 `dist/SHA256SUMS.txt` 的过期发布收尾口径：发布包、归档自检、校验和合并验证与发布说明提取由 `v*` tag 触发的 `.github/workflows/release.yml` 完成，本地打包脚本仅用于预检与可复现性校验。
- 同步修正 `doc/README.md`、`doc/roadmap.md`、`doc/release.md`、`doc/development.md`、`doc/decisions/ADR-0009-license-and-portable-packages.md`、`doc/milestones/M9-release-hardening.md`、`doc/milestones/W5-footnotes-html-text.md` 与 `doc/evidence/release/README.md` 中的过期产物状态、发布步骤与范围描述（含 W5 原始 HTML 为可编辑纯文本）。

### 功能文档验收项仅保留自动化验证（2026-12-16）

#### Changed

- 路标与功能文档的每个验收项只引用自动化测试、质量门禁或性能命令，并写明对应测试或命令。
- 规范、里程碑与示例同步为自动化验证口径。
- P11 图片查看页签同步标记为已完成；M9 保留版本号/CHANGELOG/tag、同 commit 双平台包、CI 实跑与自动化测试等发布收尾。

### 脚注定义内容支持 Primary+Click 跳回引用（2026-12-16）

#### Fixed

- 在 Wysiwyg 中按住 `Primary`（Ctrl）并用鼠标左键点击脚注定义内容（含定义前缀、首行、续行与嵌套块）时，现在会像点击编号徽标或中键点击一样跳回首个引用；此前 `Primary+Click` 只对脚注引用与链接生效，点击脚注定义内容只会定位光标并展开 `[^label]:` 源码。定义内容中嵌套的脚注引用仍优先跳到其对应定义，普通单击仍用于定位编辑，未被引用的定义不跳转。

#### Tests

- `ui_bridge::wysiwyg` 新增定义内容跳转目标解析测试；`tests/wysiwyg_editing.rs` 覆盖 `handle_row_pointer` 的 `Primary+Click` 定义分支与优先级。

### 粘贴后光标落点不再偏移到已有行内（2026-12-16）

#### Fixed

- 粘贴带有 CRLF 或孤立 CR 换行的多行文本后，光标不会越过粘贴内容落入后续已有行内。粘贴文本在计算插入后光标/选区偏移前先按文档模型归一化为 LF；此前直接用剪贴板原始字节长度（每个 CRLF 多算 1 字节）计算 `cursor_after`，在文档中间粘贴时每遇到一个换行就多前进一个字节，随后把光标放进下一段已有文本。Wysiwyg 与 Source 共用这条插入路径，表格单元格的转义文本不受影响。

#### Tests

- `ui_bridge::wysiwyg` 新增 CRLF/CR 粘贴回归测试，校验归一化文本长度与控制器落点（`line1|line2` 中间粘贴 `a\r\nb\rc` 后光标停在 `line1a\nb\nc` 末尾，而非 `line2` 行内）。

### 删除最后子节点时还原文件节点（2026-12-16）

#### Changed

- 删除文件夹节点的最后一个子节点后，如果目录内只剩隐藏笔记 `<folder>/.<folder>.md` 且同级 `<folder>.md` 不存在，自动把隐藏笔记移回同级文件、删除空目录，并把文档内相对本地链接/图片/引用式定义按父目录重写；打开中的标签作为同一历史事务同步（干净保持干净、脏保持脏），活动标签重建、最近文件/会话/恢复快照更新。目录仍有附件/子目录/其他文件或目标冲突时保持文件夹，工作区根不还原；失败时删除仍成功并给出警告。决策见 `doc/decisions/ADR-0021-folder-demotion.md`，验收项见 `doc/milestones/P13-folder-demotion.md`。
- 其他文档中直接路径缺失的旧目录链接 `foo`/`foo/` 与旧隐藏笔记链接 `foo/.foo.md` 在 ChainNote 解析（打开链接、标题建议与链接对话框存在检查）时回退到还原后的同级 `foo.md` 并保留 fragment；直接路径存在时优先，源码不改写。

### 节点提升时同步相对引用与旧链接回退（2026-12-16）

#### Changed

- 文件节点首次创建子节点提升为文件夹节点时，被提升文档自身的内联链接、内联图片与引用式定义相对本地目标按新目录自动重写，保留 fragment、title、尖括号与其余字节；外部 URL、绝对路径、代码块、原始 HTML 与 front matter 不改写，非 UTF-8/读取失败文件保持原字节继续提升。打开中的标签同步为同一历史事务：干净标签保持干净，脏标签保留未保存文本并重写其中引用，磁盘版本戳刷新；原子写失败时回滚本次子节点与移动。
- 其他文档中直接路径缺失的旧 `foo.md`/`foo.markdown` 本地链接在 ChainNote 的打开链接与标题建议中回退解析到 `foo/.foo.md` 并保留 fragment；直接路径存在时优先，源码不改写。决策见 `doc/decisions/ADR-0020-node-reference-sync.md`，验收项见 `doc/milestones/P12-node-reference-sync.md`。

### 编辑区边缘滚轮滚动（2026-12-14）

#### Fixed

- 开启自动换行时，在编辑区右侧边缘（包括侧边留白、居中写作栏两侧与右侧滚动条上方）滚动鼠标滚轮不再无响应：`ListView` 只接收自身几何范围内的滚轮事件，而编辑区始终保留 28 px 侧边留白（侧栏居中时更宽），滚动条又在 `ListView` 右侧之外，导致边缘滚轮被丢弃、滚动条不动。现在编辑区底层提供一个仅处理滚轮的兜底层，并在滚动条轨道上直接处理纵向滚轮；两者与拖选滚轮共用同一个 `content-y` 夹取函数，滚动范围与 `ListView` 一致，图片页签显示时兜底层禁用。

### 重新换行不再丢失阅读位置（2026-12-14）

#### Fixed

- 调整窗口宽度或切换自动换行后，编辑区不再跳到别的章节：`ListView` 缓存的是上次布局行的平均行高，重新换行让行数从 151 437 变成 163 114，旧代码却用「旧 `content-height` ÷ 新行数」算平均行高（偏低 7.7%），视口锚点按这个平均值换算后落在原阅读位置之前约 6 000 行（10 MB 样本约 5 屏）；0 ms 后的校正跑在 `ListView` 重新估算之前，看到的仍是同一套错误坐标，于是不会修正。现在 UI 在 `content-height` 变化时上报对应的行数（`editor-estimate-rows`），平均行高始终等于 `ListView` 自己缓存的平均值；锚点捕获/恢复、延迟校正、大纲与查找跳转、拖选越限命中与 IME 光标几何共用这一条换算。
- 滚动条滑块位置继续按估算内容高度计算，与真实文档比例可能有数个百分点偏差（已记入已知限制）。

### 点击标题不再把视口拉到文档开头（2026-12-14）

#### Fixed

- 10 MB 级文档用滚动条拖到底部后再点击最近的标题，不再让编辑区和右侧滚动条一起跳回文档开头。根因是视口锚点依赖 UI 上报的首个可视行：`ListView` 随机定位（大纲/锚点跳转、滚动条拖动、`Ctrl+End`）新建的行本来就位于视口顶部，不会触发变化通知，只有“尚未上报过”时才由 `init` 补种，于是 `editor-first-row` 仍停留在旧章节甚至第 0 行；下一次移动光标触发活动行重排时，锚点按这个旧行恢复，`content-y` 被写成旧行的位置（常为 0），视口与滚动条随之跳走。现在锚点与延迟校正统一从 `content-y` 在 `ListView` 平均行高空间里反推视口首行（与 `ListView` 自己随机定位的取整一致），上报值只在与该位置相差两行以内时用于细化行内偏移；拖选越限命中同样走这条路径，不再因上报过期而返回。

### 任务复选框切换保持视口（2026-12-14）

#### Fixed

- 点击渲染后的任务复选框（`- [ ]` / `- [x]`）不再让编辑区大幅跳动：重建后的视口锚点改用 `ListView` 实际绘制的首个可视行，不再把平均行高空间的 `content-y` 当成真实累计行高端点。视口上方存在图片、标题等不同高度的行时，两种坐标空间的累计差会表现为一次大跳；普通输入会由光标可见滚动掩盖同一偏差，而复选框切换按设计不跟随旧光标，因此以前最明显。

### 查找跳转不再被旧视口恢复覆盖（2026-12-13）

#### Fixed

- 查找/替换移动到另一个匹配时，选中行会显示 Markdown 标记并可能重新换行；`sync_caret` 为此安排的旧视口恢复定时器会在跳转滚动之后执行，把编辑区拉回查找前的位置，表现为按 Enter/Shift+Enter 后仍看不到匹配内容。现在查找跳转在 `sync_caret` 之后、滚动之前显式接管视口并作废待执行的恢复，与其他导航跳转一致。
- `Ctrl+F`/`Ctrl+H` 打开查找栏时，视口不再无条件滚回光标位置：此前用户滚到别处阅读后打开查找，滚动条和内容会被拉回光标处。现在打开查找栏不滚动，只有查询或上一个/下一个切换确实移动匹配时才显示目标。
- 查找导航改为与大纲跳转共用按真实行高计算的源行锚点，不再依赖平均行高的 `scroll_to_caret`；图片、表格、标题混排的文档中按 Enter/Shift+Enter 会把匹配行放到视口上方约 120 px 处，避免匹配已选中却落在视口外。

### 打包时间戳跟随提交（2026-12-12）

#### Changed

- 两个打包脚本改用 HEAD 的 committer date 作为归档时间戳（Windows 取 `%cI` 的墙钟并截断到 DOS 的 2 秒精度，Linux 取 `%ct` 传给 tar `--mtime`）；脏工作区只打印警告并继续使用 HEAD，没有 Git、无法读取 HEAD 或工作区状态、提交时间超出 1980–2107 时回退到当前时间，此时不再保证同一内容的 SHA-256 稳定。

### 文档统一排版（2026-12-11）

#### Changed

- 仓库 Markdown 文档统一为一个段落或一个列表项占一行，由查看器软换行，不再在连续文本中间手动断行；表格、代码块与逐字记录保持原样。
- 文档中的外部托管文档链接改为纯文本仓库路径，只保留许可证文本与 Releases/Issues 产品入口的外部链接。
- `AGENTS.md` 精简为规则索引：移除状态与日期，合并重复规则，补充 i18n、生成物、依赖与测试分层约束。

### 便携包文档精简（2026-12-11）

#### Changed

- 便携包只附带用户文档：`README.md`、`LICENSE`、`CHANGELOG.md`、`THIRD_PARTY_NOTICES.md`、`doc/user-guide.md`、`doc/known-limitations.md`、`doc/release.md` 与 `doc/assets/` 的两张截图；清单见 `packaging/docs.txt`，两个打包脚本与 `tests/m9_package_docs.rs` 共用。包内 `doc/` 从 122 个文件（约 918 KB）降到 5 个文件（约 275 KB）。
- `AGENTS.md`、`doc/README.md`、路标、验证规范、开发说明、ADR、里程碑与历史文档不再随包分发；包内 README 只用纯文本路径说明它们在源码仓库，不使用外部链接。
- 打包自检对比归档条目与清单：多带 `doc/` 文件或 `AGENTS.md` 会直接失败。

### 图片独立页签（2026-12-10）

#### Added

- 本地 `png`/`jpg`/`jpeg`/`gif`/`webp`/`bmp`/`ico`/`svg`/`svgz` 文件可从文件对话框、文件夹树、命令行与会话恢复作为独立只读页签打开；页签按窗口适配显示图片，并在底部显示文件名、像素尺寸和编码大小。
- 图片页签复用标签切换/关闭/锁定/重命名、文件夹定位、外部修改检测和会话恢复；应用内移动/重命名/删除图片时页签路径同步或关闭。
- 通过 `image` crate 的 feature 合并启用 GIF/WebP/BMP/ICO 解码；WYSIWYG 图片行、粘贴白名单和图片页签共享同一扩展名列表。
- 缺失、>16 MB、>32 MP、损坏或扩展名不符的图片显示类型化错误占位，不写盘、不崩溃；图片页签禁用编辑、保存、查找、格式化和模式切换，但保留窗口级快捷键。

#### Known limitations

- GIF/WebP 动画只显示第一帧；不支持缩放、平移、旋转、动画播放或自然尺寸切换。
- 按扩展名识别图片；重命名为非图片扩展名后，本次会话仍按图片显示，下次会话恢复按新扩展名重新分类。
- P11 为 v1.0 后候选，自动化测试已通过，2026-12-16 验收项由自动化测试覆盖；不阻塞当前 v1.0 发布收尾。

### 脚注定义前缀可编辑（2026-12-10）

#### Changed

- Wysiwyg 中 `[^label]:` 不再是只读标记：非光标行仍隐藏前缀并显示左侧编号徽标，光标进入定义行时显示完整源码，label 与前后缀语法都可直接编辑；前缀编辑回落整篇解析，由解析器重新判定定义、编号与引用。
- 移除 `core::wysiwyg` 的绝对 `footnote_prefixes` 只读索引及随增量编辑平移的逻辑；front matter 与表格仍是只读占位。

#### Fixed

- 清空脚注 label 时，`[^]:` 会被底层解析器当成 label 为 `^` 的链接引用定义，Wysiwyg 不再因此把改到一半的定义行显示成链接；空 label 期间保持脚注卡片，补全 label 后重新解析为正常脚注。

#### Known limitations

- 修改脚注 label 不会联动改写正文引用；旧 label 的引用在重新解析后回退为普通文本，需要用户自行修改引用。

### 文件结构节点模式排序（2026-12-09）

#### Changed

- 节点模式下文件结构树和底部子节点面板把“有可见子节点的节点”排在同级叶子节点之前，同组内仍按节点标题排序；树形模式的文件夹优先规则不变。
- 排序探测复用目录扫描的可见性规则（跳过符号链接、按设置隐藏文件夹保留笔记），每个未展开目录只做一次有界读取并缓存到下次刷新，不改变懒加载与展开状态。

#### Tests

- `app::folder_tree` 覆盖有子节点优先、仅含隐藏笔记的空文件夹留在叶子组、树与子节点面板同序、探测不展开目录以及“显示文件夹笔记”后的缓存失效。

### 脚注、HTML 纯文本与引用定义行（2026-12-09）

#### Changed

- 启用 GFM 脚注：`[^label]` 引用与 `[^label]: 正文` 定义成对解析，编号按首次引用顺序、重复引用同号、未被引用的定义不编号；未定义 label 保持普通文本，旧文档里手写的 `[^x]` 不会被隐藏。
- 脚注定义在 Wysiwyg 中**原地渲染**：`[^label]:` 作为只读隐藏前缀，左侧显示编号，正文（含续行、嵌套列表、代码块）可直接编辑并共用撤销/重做；`Primary+Click` 脚注引用跳到定义，悬停显示可点光标；不重排到文末。
- 原始 HTML 改为**可编辑纯文本**：去掉只读占位、警告条与只读守卫，背景、字号与行高与正文一致；不渲染标签/CSS、不执行脚本、不加载资源、不做实体解码。
- 行首内联 HTML（如 `<span>x</span>`）不再因为“以 `<` 开头”把整行判成只读 HTML 块；只有 CommonMark 块级标签、注释/声明/PI 才走 HTML 行。
- 链接引用定义行（`[label]: destination "title"`）改由 Markdown 模型驱动：`MarkdownDoc` 记录解析后的 label、目标、标题与源码范围，布局新增 `RowKind::ReferenceDefinition`，按元数据底色显示并保持只读。
- 引用定义行默认折叠为 label 文本（accent 色 + 可打开目标的下划线），方括号、冒号与目标作为隐藏 marker；光标进入该行时显示完整源码，可直接在 Wysiwyg 中编辑，目标内的普通插入/删除仍走增量编辑。引用块/列表前缀按 marker 隐藏，移除只读徽标。只读错误文案收窄为 front matter/表格（HTML、引用定义、脚注正文均可编辑）。
- 修复段落续行被误判为定义行而无法编辑：只有解析器确认为定义的行才进入只读元数据行，`foo\n[bar]: baz` 的第二行重新回到可编辑段落。
- 脚注视觉与链接区分：定义正文使用与窗口一致的中性卡片底色与首末行发丝线，左侧编号改为中性圆角徽标；`[^label]` 引用在非光标行渲染为弱化正文色上标编号（原子 chip，预留宽度参与换行/光标/选区/命中），不再复用链接的 accent 色与下划线。光标进入定义行时显示只读的 `[^label]:` 源码并隐藏编号徽标；光标移到某个引用附近时只显示该引用的完整 `[^label]` 源码，其他引用保持上标编号。光标行的 `[^label]` 源码使用脚注弱化色（与上标编号一致），不再用红色高亮；其他 Markdown marker 仍为灰色；表格单元格内保持源码。
- 脚注引用支持鼠标中键跳转到对应定义，脚注定义内容也支持中键跳回首个引用，和链接的中键语义一致；单击仍定位光标并展开 `[^label]` 源码。

#### Fixed

- 脚注定义左侧编号可点击跳回首个引用，与 `Primary+Click` 的引用→定义方向组成双向导航；未被引用的定义保持普通光标。
- 脚注前缀改为按行相对存储，并在单行编辑/换行/表格编辑后平移绝对索引；修复在定义上方插入或删除后正文首字符被判只读、前缀冒号可编辑、跳转目标偏移 1 字节。
- 空脚注定义（`[^a]:`）在正文起点输入首字符不再回退到整篇重建，保持增量编辑路径。

#### Tests

- `core::markdown` 覆盖定义范围/标题、段落续行回退、脚注编号/未定义回退/前缀裁剪、`styled_markdown` 保留脚注引用与脚注正文计入字数；
- `core::wysiwyg` 覆盖定义行只读、跨行标题、引用块、代码围栏不误判、脚注正文可编辑与前缀保护、marker 不在光标行显形、HTML 行可编辑与内联 `<` 回退、脚注标签/定义定位；`core::analysis`、`wysiwyg_editing`、`wysiwyg_roundtrip` 同步更新，`markdown_model` 快照新增定义记录。

### 撤销/重做保持滚动位置与滚动条（2026-12-08）

#### Fixed

- `Primary+Z` / `Primary+Shift+Z` 不再重置编辑区滚动位置。此前 Source 模式和工具栏/右键菜单的撤销/重做会按 `ScrollTarget::Caret` 重载文档，视口被拉到恢复后的光标处，右侧滚动条随之跳动；即使 Wysiwyg 的快捷键路径不重载到光标，整页 `ListView` 模型重建也会让滚动条按新的行高估算重新定位。
- 普通单行事务现在复用打字时的增量行更新，不重建行模型；结构性事务才回退到完整重建，并按撤销/重做的净文本变化平移视口顶部的源锚点。恢复后的光标在视口外时保持当前阅读位置，不再主动滚回光标。
- `core::history` 新增 `undo_change` / `redo_change`，把多编辑事务折叠为一次净文本替换；控制器用 `undo_applied` / `redo_applied` 把该变化交给 UI。

#### Tests

- `core::history` 覆盖单次与多编辑事务的净范围/替换文本；`editing_commands` 覆盖控制器返回的撤销/重做编辑；`wysiwyg_editing` 锁定编辑器快捷键与工具栏/菜单共用保留视口的历史路径，并检查回退重建不恢复光标滚动。

### 子节点面板开关随会话恢复（2026-12-07）

#### Fixed

- 活动栏“子节点”开关此前只保存在运行期，退出后重启会回到关闭状态。现在开关写入会话并在启动时恢复，与大纲、文件结构侧边栏的显示状态一致。
- 会话记录的是用户开关偏好：当前标签暂时无法显示面板（例如新建未保存文档）时开关仍保留，保存或切回可显示子节点的标签后继续按原开关显示。

#### Tests

- `m10_folder_sidebar` 覆盖工作区与会话 DTO 的开关往返；`m10_7_folder_notes` 覆盖新字段恢复、旧会话缺省关闭以及真实 folder note 标签；`m8_session` 覆盖 headless DTO 的默认关闭状态。

### 修复拖选时无法滚轮滚动与边缘不自动滚动（2026-12-07）

#### Fixed

- 按住鼠标拖选时，`ListView` 行 `TouchArea` 持有鼠标抓取，滚轮被行吞掉而无法交给文档滚动；拖到视口顶部/底部后也没有自动滚动，选区停在原位置。
- 现在拖选期间滚轮由当前行或窗口级拖选覆盖层转成文档滚动；指针停在视口上下 24 px 内（或越出视口）时以定时器持续自动滚动，滚动方向与指针一致，右侧滚动条随视口同步移动，并按布局的首行/偏移把指针映射回真实可视行，继续扩展选区。
- 修正自动滚动的 `content-y` 符号：此前向下拖选实际会向上滚、向上拖选会向下滚，表现为滚动条朝反方向移动。
- 拖选覆盖层提升到常规控件之上（`z: 50`，仍低于菜单/对话框），并向窗口四周扩展 4096 px 虚拟范围；指针悬停转移到其他控件或越出窗口时只暂停自动滚动，不再结束手势。窗口外仍可继续拖选和松开，重新进入后继续同一选区。此前来回滑动经过工具栏/窗口边缘时，`has-hover`、行 `Cancel` 或覆盖层命中不到窗口外坐标，会提前终止拖选或丢失释放，表现为突然无法继续选中。
- 行模型回收按下行、丢失鼠标抓取后，窗口级覆盖层接管同一手势直到释放，跨屏拖选不再中断；任务复选框、链接、右键和中键打开不会启动拖选覆盖层。
- 释放仍延迟应用活动行换行与最终光标滚动，避免拖选期间行模型重置。

#### Tests

- `core::wysiwyg` 覆盖视口首行+偏移到真实可视行的映射、负偏移/滚动末尾/尾部空行的收敛；`wysiwyg_editing` 同步检查滚轮、自动滚动定时器和覆盖层接线。

### 验收记录改为文字说明（2026-12-07）

#### Changed

- 移除全部验收截图与录屏（约 30 MB）；验证以自动化测试与质量门禁结果为准，保留自动化命令输出与性能数据。
- `doc/verification.md` 第 5 节、ADR、里程碑、README 与发布说明同步移除截图要求与引用；便携包不再包含 evidence 图片。
- 压缩 W1/W2 记录与里程碑的逐次修复叙述，合并 `verification.md` / `performance-bottlenecks.md` 中的重复表格；具体过程保留在 Git 历史。
- 已交付路标合并为 `doc/history/delivered.md`；移除验收记录目录与可重建门禁日志。
- 压缩 `doc/README.md` 的架构/范围重复、M9 历史状态与 0.1.0 列表；新增 `doc/decisions/README.md` 索引，历史索引补 ADR 链接。

### 修复删除线相对行内文本偏低（2026-12-06）

#### Fixed

- Wysiwyg 删除线在绘制时仍使用硬编码的 `font-size * 0.15` 作为行内文本顶部，而正文、链接下划线和光标早已改用按实测字体盒计算的 `row.text-top`。删除线因此比参考位置低约 0.06 em：14 px 正文约 0.8 px，28 px 标题约 1.7 px，CJK 回退字体行盒更高时偏移更明显。现在删除线与链接下划线共用 `row.text-top + row.strike-offset`，1 px 贯穿线重新落在 cap-height 中点，与 `abcABC中文` 混合行的字身中部一致。
- 删除线的水平范围、颜色、标记显隐和特殊行（图片、表格、只读占位）行为不变。

#### Tests

- `m8_5_ui_theme` 断言删除线使用 `row.text-top + row.strike-offset`，并禁止重新引入 `font-size * 0.15` 常量；`wysiwyg_editing` 同步 UI 接线断言。

### 修复表格内光标偶尔消失（2026-12-05）

#### Fixed

- 表格行首/行尾、管道、引用/列表前缀和分隔行没有可编辑光标位置，`sync_caret` 此前在这些位置直接隐藏光标，导致方向键跨过表格行边界、`Ctrl+Home`/`Ctrl+End`、全选后左右收拢、点击表格下方空白区、会话恢复以及删除表格行后的光标不可见。现在 `WysiwygLayout::snap_table_caret` 把这些位置吸附到最近的单元格内容边界（分隔行使用其表头），光标移动、段落首尾跳转、指针命中测试和折叠光标的同步都会走这条规则；非折叠选区保留原始端点，`Ctrl+A` 仍覆盖表格管道。
- 修复后的光标始终落在可编辑单元格内，方向键和键入都立即可用。

#### Tests

- `core::wysiwyg` 覆盖行首/行尾/分隔行/引用表格的吸附、单元格内位置不变、跨表格行边界的左右移动以及 DocStart/DocEnd；`table_rendering` 覆盖删除行后光标从表格 chrome 吸附回单元格，并校验 bridge 在同步与尾部点击处调用核心规则。

### 修复表格末行按 Enter 无法开新行（2026-12-05）

#### Fixed

- 表格最后一行同时是文档最后一行（没有尾随换行）时，单元格内的 `Enter` 不再被吞掉：在表格下方新增一行空行并把光标移入该行，可直接继续输入普通段落。
- 表格后已有行（普通段落或尾随换行形成的空行）时行为不变，`Enter` 仍在表格内向下移动；引用内的表格新增行保留 `>` 前缀，列表内的表格保留缩进。
- 末行的换行属于表格只读 chrome，新增行通过表格结构化编辑路径应用，撤销/重做与普通编辑共用同一历史。

#### Tests

- `core::wysiwyg` 新增 `table_exit_edit` 回归测试，覆盖无尾随换行、已有尾随换行/后续段落、非末行、仅有表头的表格与引用/列表前缀；`table_rendering` 覆盖新增行作为一次可撤销事务，并断言 bridge 使用结构化表格编辑路径。

### 修复大纲跳转后视口停在旧章节（2026-12-05）

#### Fixed

- Wysiwyg 中点击大纲条目或标题锚点后，目标标题行会因显示 Markdown 标记而重新换行，`sync_caret` 因此安排一次延迟的旧视口恢复；该定时器在跳转目标滚动之后执行，会把视口拉回点击前的章节，造成光标与可见区域不一致。现在大纲/锚点跳转在计算目标滚动前接管视口并作废所有待执行的布局滚动恢复。
- Source 模式、首个标题的分步回到顶部路径不变。

#### Tests

- `src/ui_bridge` 新增视口接管单元测试：旧的恢复代次在跳转后失效，新的布局代次仍可正常恢复。

### 打开文档改为新标签页打开（2026-12-05）

#### Changed

- `Primary+O`、活动栏“打开”与文件对话框现在始终在新标签打开文档，不再替换当前标签；目标路径已在标签中打开时切换到该标签。当前标签的未保存修改保持原样，不再因为打开文件弹出 Save / Discard / Cancel。
- 仅当标签栏只有一个未修改的空白 `Untitled` 时，该初始标签会被新文档替换；其他空白 `Untitled` 标签保留。
- 移除 `TabManager::open_in_active`，打开流程统一复用 `open_node_path`。

#### Tests

- `m8_tab_manager` 覆盖首次打开替换初始 `Untitled` 以及打开新文档时脏标签保持内容与未保存状态；`p9_non_markdown_source` 改为在两个新标签之间切换，并验证打开已打开路径只激活标签、不改写模式。

### 子节点面板与大纲共用右侧栏（2026-12-05）

#### Changed

- 子节点面板从编辑区底部整宽面板移到右侧侧边栏，与大纲共用同一列：两者同时显示时大纲占上半部、子节点占下半部；只显示一个时该面板占满整栏。
- 共用侧边栏的宽度由左边缘拖动调整，编辑区在任一面板可见时都避开该列；上下分割线默认等分，可拖动调整，双击恢复等分。
- 子节点面板标题固定显示“子节点”，不再拼接当前节点名称。

#### Tests

- `m10_7_folder_notes` 新增子节点面板与大纲共用右侧栏的 Slint 布局断言；`ui_activity_rail` 更新共享侧栏高度检查。

### 标签页堆叠模式（2026-12-04）

#### Added

- 设置 → 外观新增“标签页堆叠”开关，默认关闭。开启后标签过多时按编辑区宽度分成多行同时展示，不再使用横向滚动条；标签行数随数量增长，正文区域高度相应缩小。锁定标签仍固定在最前列，未锁定标签可跨行拖拽重排，拖拽目标不会落入锁定区。
- 该设置写入 `workspace.tab_stacking`；旧配置缺少字段时默认关闭，不影响现有单行横向滚动行为。切换后立即生效，并在关闭堆叠时重新把活动标签滚入可视区。

#### Tests

- `m9_settings` 覆盖 `tab_stacking` 的 JSON 写入、读取与新配置缺省值；`m8_5_ui_theme` 增加堆叠网格、多行高度、滚动条隐藏和 bridge/设置接线断言。

### 移除标签栏右上角的新建按钮（2026-12-04）

#### Removed

- 标签栏右上角不再提供新建标签按钮，标签栏只显示标签卡片与滚动条；新建文档仍可使用左侧活动栏的“新建文档”、`Primary+N`，以及链接、文件树等既有入口打开新标签。
- 移除 `New tab (Ctrl+N)` 的 tooltip 与对应 `zh_CN` 翻译条目；`new-requested` 回调仍由活动栏的“新建文档”按钮使用。

### 标签栏对齐编辑区与标签锁定（2026-12-04）

#### Changed

- 顶部标签卡片改为只排列在中间编辑区正上方：标签行使用活动栏/文件夹偏移和大纲偏移作为左右内边距，标签不再出现在左侧面板或右侧大纲的上方；溢出滚动与新建标签按钮随编辑区宽度收缩。
- 左侧活动栏、文件夹树与右侧大纲同步上移到窗口顶部，高度延伸到状态栏上方，与标签栏顶边对齐，不再在侧边面板上方留下空白带；面包屑和格式栏内容也只排在中间编辑区，侧边面板覆盖其左右空白区域。
- 标签页/关闭按钮右键菜单在“重命名…”与“关闭”之间新增“锁定标签页/解锁标签页”。锁定标签移到标签栏左侧固定区并显示锁图标，未锁定标签继续横向滚动；标签过多时锁定标签始终可见。锁定标签仍可正常关闭，关闭 `×`、`Primary+W` 和批量关闭都不再被阻止；解锁后标签成为未锁定组第一个。锁定状态写入会话，恢复时把锁定标签稳定归入前缀，旧会话默认未锁定。固定区标签不可拖拽重排。
- `TabManager` 新增 `Tab::is_locked` 与 `TabManager::set_tab_locked`，锁定/解锁用稳定排序维护“锁定前缀 + 未锁定组”；`move_tab` 阻止跨组拖拽，关闭流程中禁止切换锁定。
- 标签栏底部滚动条改用 `AppHScrollBar`，滚动区隐藏原生滚动条；滚动条跨固定区与滚动区绘制，滑块长度按全部标签数和整条轨道计算，滚动范围仍只对应未锁定标签，因此锁定/解锁不会改变滚动条长度。

#### Tests

- 新增 `tests/m8_6_tab_close_menu.rs` 锁定排序、锁定标签仍可关闭、批量关闭包含锁定标签与关闭流程拒绝切换测试，`tests/m8_session.rs` 锁定前缀会话往返/旧顺序归一化测试，`tests/m8_5_ui_theme.rs` 标签栏对齐静态断言，并扩展标签菜单与固定区 UI 接线断言。

### 表格下方紧邻行 Backspace 不再误报只读占位（2026-12-04）

#### Fixed

- 修复在表格下方紧邻的行（空白分隔行或普通段落）按 `Backspace` 时提示 “该块为只读占位”的问题。默认的上行合并会删除表格最后一行的换行符，该字节属于只读表格 chrome。现在表格下方空白行按 `Backspace` 删除该空行自身的换行（与在该行按 `Delete` 效果相同，不触碰表格字节）；紧贴表格的普通行行首和表格末尾的虚拟空行按 `Backspace` 静默无操作，不再弹出只读占位错误。表格结构仍可在 Source 模式调整。新增 `backspace_on_the_line_below_a_table_does_not_report_read_only` 回归测试。

### 表格下方新增行按钮只显示在悬停的表格（2026-12-04）

#### Fixed

- 修复文档中有多个表格时，悬停任一表格下方/末行的“在下方新增行”条带会让其他表格下方也同时画出 16 px 条带边框的问题。悬停状态此前是窗口级 `bool`，任一新增行条带悬停都会点亮所有 `table-after` 行的边框；现在改为记录单个行索引，条带边框与 `+` 都只出现在当前悬停的行上。同步收紧 W3 接线测试与 W3-AC15 验收项。

### 表格内全选按单元格、整表、全文逐级扩展（2026-12-04）

#### Changed

- 在 Wysiwyg 表格单元格内按 `Ctrl+A` 时，先选中当前单元格内容，再次按下选中整表，第三次按下回到全文选择；空单元格直接进入整表选择。右键菜单“全选”遵循同一顺序，`⋯ → 选中整表` 仍只选整表。此前首次按下会直接选中整表。

### 表格空白单元格与单元格边界删除不再误报只读占位（2026-12-04）

#### Fixed

- 修复在空白表格单元格（以及非空单元格内容首/尾）按 `Backspace`/`Delete` 时提示“该块为只读占位”的问题。单元格边界的单元格感知光标移动会跳到相邻单元格，旧的删除范围因此覆盖两个单元格之间的管道和 padding，被只读校验拒绝。现在删除范围必须落在当前单元格的 padding 范围内：空白单元格或内容首/尾的 `Backspace`/`Delete` 静默无操作，不再弹出错误条；单元格内正常删除、框选清空以及菜单/快捷键结构删除保持不变。

### 表格单元格光标按实测字形定位（2026-12-03）

#### Fixed

- 修复表格单元格内不同位置光标间距不一致，以及单元格含 `**粗体**`、行内代码、链接等标记时，标记后方文字的光标相对位置与绘制文字不一致。根因是表格单元格的光标 x 仍按字符网格估算，而活动单元格按每个 Slint `Text` span 的实际字形（粗体权重、标记、字体回退、逐 span 取整）绘制，两者沿单元格内容累计漂移。现在活动表格单元格复用普通行的隐藏测量布局：前缀按同一组原始 marker span 测量，居中/右对齐列再按整格实测宽度计算对齐偏移；空单元格和刚输入的尾部空格也按绘制结果定位。新增 bridge 几何测试和 UI 接线测试。

### 表格方向键导航修复（2026-12-03）

#### Fixed

- 修复从表格上下相邻的行按 Up/Down 进入表格时光标不显示的问题：跨行移动此前只用原始源码行的字符列换算偏移，落在表格的管道或 padding 上，`sync_caret` 因此走非表格分支并把光标隐藏。现在跨行目标为表格行时按列穿过单元格网格（`offset_in_row_at_column`），落点始终在单元格内容内，光标可见、可直接输入。
- 修复表格内 Left/Right 无法切换到相邻单元格的问题：单元格内容边界不再停在原地，在单元格首个字符前按 Left 进入左侧单元格末尾，在末尾按 Right 进入右侧单元格开头（跳过分隔行）；表格首格 Left、末格 Right 保持不动；已输入尾部空格的 padding 内按 Right 同样进入下一格。

### 表格单元格光标可到达 Markdown 标记外侧（2026-12-03）

#### Fixed

- 修复表格单元格内方向键无法到达 `**test**` 等标记外侧的问题：此前单元格光标的普通左右/Home/End 被限制在“标记内侧”的可编辑范围，停在 `test` 两端后无法再移动到第一个 `**` 前或第二个 `**` 后。现在活动单元格显示原始 Markdown 时，左右方向键在单元格内容范围内移动，落入多字符标记时整段跨过（`**`、`](url)` 一步跳过），Home/End 到内容首尾；单元格边缘的鼠标点击同样映射到内容首尾。词导航（Ctrl+左右）仍跳过整段标记，粘贴仍会把标记内部位置吸附到最近的标记边界，绘制光标与插入点保持一致。

### 表格选区高亮与选中文本对齐（2026-12-03）

#### Fixed

- 修复“表格中选中文本与高亮部分不完全一致”：行级选区矩形此前仍对表格行绘制，它按原始源码行的字符网格定位、忽略单元格 padding/管道，会在另一个单元格里叠出一条多余的粉色条带（例如选中第二格的 `B` 时第一格也出现一条高亮）；现在表格行只绘制单元格级高亮，不再绘制行级矩形。同时端点单元格的部分高亮只要选区与内容相交就绘制，反向拖选（光标在表外）不再丢失；高亮只覆盖实际渲染的可见文字：活动格显示原始 Markdown 时按原始文本计算，非活动格与只读预览隐藏标记时按渲染文本计算（跳过 `**`、反引号、链接语法等），也不再包含单元格尾部未绘制的 padding。新增核心几何与 bridge 回归测试（行级矩形不泄漏、方向对称、只读标记隐藏）。

### 表格后无管道行恢复为普通段落（2026-12-03）

#### Fixed

- 修复紧贴表格下方的普通文本被当成表格行渲染的问题。GFM 只会用空行或块级结构结束表格，因此 `| a | b |` + 分隔行 + 表体后直接输入 `**test**：内容。` 时，该行会被 `pulldown-cmark` 解析为一行表格并被网格吞掉。Markdown 解析现在要求表体的每个物理行仍包含 `|`：首个不含管道的正文行会结束表格（表格范围截到上一行末尾），该行及其后续仍被解析器视为表格行的内容合并为一个普通段落，保留行内样式，引用/列表内的表格同样适用；表头/分隔行/含管道的表体行不变。删除列时如果去掉无外框管道行的最后一个分隔符，会补一个空尾格 ` |`，避免该行在重新解析后变成段落。

### Windows 便携包打包修复（2026-12-03）

#### Fixed

- 修复 `scripts/package-windows.ps1` 在 Windows PowerShell 5.1 上必然失败：`Compress-Archive` 把 ZIP 条目名写成 `\` 分隔（APPNOTE 4.4.17 要求 `/`），归档自检按 `/` 比对，于是报告全部必需条目缺失，失败处理再删掉暂存目录与压缩包。脚本改为用 `System.IO.Compression.ZipArchive` 逐条写入 `/` 分隔、序数排序、固定时间戳的条目，自检额外拒绝带 `\` 的条目；同一提交重复打包仍得到相同 SHA-256，Linux `unzip`/Python `zipfile` 也能解出正确目录结构。

### Windows 11 门禁修复（2026-12-03）

#### Fixed

- 修复 Windows 上 `normalize_lexical` 对根相对路径的归一化：`\a\..\..\b` 这类 “有根但非绝对”的路径不再保留 `..` 生成 `\..\b`，而是停在根上；Unix 行为不变。这会影响本地 Markdown 链接/图片路径的归一化。
- 修复 `tests/i18n_catalog.rs` 在 Windows CRLF 检出 `.po` 文件时的误报：解析前统一换行，翻译目录内容不变。
- Windows 11 amd64 完整门禁（fmt/clippy/test/release/`large_file`）与 UI 复核通过。

### 标签右键菜单支持重命名（2026-12-02）

#### Added

- 顶部标签页/关闭按钮右键菜单第一项新增“重命名…”，复用文件树的名称对话框：Markdown 笔记保持 `.md`/`.markdown` 后缀只改标题，附件修改完整文件名；重命名后同步所有标签、最近文件与会话路径，正文、历史与脏状态不变。未保存的 `Untitled` 标签禁用该命令；文件夹文档标签重命名对应文件夹。右键仍不切换活动标签。
- `tests/m8_6_tab_close_menu.rs` 增加菜单顺序与接线静态断言，`ui_bridge` 增加标签重命名目标解析单元测试。

### 按钮提示语移开鼠标后不消失（2026-12-02）

#### Fixed

- 点击按钮后提示语不再残留：此前 tooltip 的归属用“文案 + 锚点几何”反推，点击会立刻改写这些值（格式栏开关、Wysiwyg/Source、只读开关在点击后换文案，布局重排改锚点，表格新增行/列的锚点随鼠标移动），归属一旦丢失，悬停结束就不会隐藏 tooltip；点击直接销毁控件（对话框/菜单按钮、重建的表格条带）时更是连 hover 退出事件都没有。现在每个 tooltip 在创建时分配稳定 id，归属只按 id 判断，文案变化由当前主人直接更新；离开控件一定隐藏，共享按钮（含表格边缘条带）点击时也先隐藏。`tests/ui_tooltip.rs` 新增静态断言。
- 点击后仍停留在按钮上超过 500 ms 时，提示语会用新文案重新出现（例如格式栏开关从“Hide formatting toolbar”换成“Show formatting toolbar”），移开鼠标即消失。

### 桌面集成安装脚本串行化（2026-12-02）

#### Changed

- `install-desktop.sh`、`uninstall-desktop.sh` 与 `scripts/install-linux-dev.sh` 共用随包发布的 `desktop-integration.sh`：写任何文件前先对 `${XDG_DATA_HOME:-~/.local/share}/.chainnote-desktop.lock` 取独占 `flock`。默认 **发现另一个安装/卸载正在运行就提示并直接退出**（退出码 75，不写文件），不再重复执行同一次安装；需要排队时显式加 `--wait`（最多等 30 秒，超时退出码 75）。
- `.desktop` 与每个图标先写目标目录内的隐藏临时文件再 `mv` 原子替换：重复执行仍幂等，同时启动两次安装、或安装与卸载并发时读者不会看到截断的入口，被打断的运行也不留半截文件；持锁时会清理上次（如 `SIGKILL`）残留的临时文件。
- 便携包新增 `desktop-integration.sh`，`scripts/package-linux.sh` 的归档自检同步要求该文件。

### 空白文件夹笔记自动删除（2026-12-01）

#### Changed

- 文件夹笔记 `.<folder>.md` 只在有正文时落盘：缺失笔记在正文为空白时保存不再创建文件；已有笔记清空后保存会自动删除，标签保持打开并回到路径绑定的虚拟空文档状态。仅空格/换行也视为空白，保存失败仍保留原文件与脏状态。
- 文件节点首次创建子节点时，源文件正文为空白不再留下空的隐藏笔记；正文不为空白时仍按原逻辑移动到 `<folder>/.<folder>.md`。
- 最近文件只记录保存后实际存在的文件；虚拟/空文件夹笔记不再加入列表。

### 打包脚本加固（2026-12-01）

#### Changed

- 图标尺寸清单收敛到 `packaging/icons/sizes.txt`：`build.rs`、`tests/m9_icons.rs`、`scripts/gen-icon.sh`、`scripts/gen-icon.ps1`、`scripts/package-linux.sh` 与 `scripts/install-linux-dev.sh` 共用这一份清单，`build.rs` 还会拒绝清单外的多余 `packaging/icons/<n>.png`。此前同一份 16–256 列表硬编码在 6 处，新增尺寸漏改一处就会让包内图标与安装脚本不一致。
- `install-desktop.sh` 改为镜像包内 `share/icons/hicolor` 的实际文件：包里有什么就装什么，`--uninstall` 清理用户目录下所有 `chainnote.png`/`chainnote.svg`，不再因硬编码尺寸表漏装或漏删。包内缺少 `share/` 时提示“这是残缺副本，请用 `scripts/package-linux.sh` 重新打包”，不再只报一句 missing。
- `scripts/package-linux.sh` 改为在 `dist/.staging.*` 暂存，tar 后逐项校验归档内容（二进制、发布文档、`AGENTS.md`、`doc/` 关键文档、两个安装脚本、`.desktop` 与每个尺寸的图标）才移入 `dist/`；任何一步失败都会删除本次产物，不会留下 “半成品目录 + 旧压缩包 + 旧校验和同时可校验”的混合状态。`scripts/package-windows.ps1` 同样先删旧 zip 与 `SHA256SUMS.txt`、压缩后校验归档，失败时删除 zip 与暂存目录。
- `scripts/install-linux-dev.sh` 改为基于 `packaging/linux/chainnote.desktop` 模板生成开发桌面项（只改写 `Name`/`Comment`/`Exec`/`TryExec`），不再内嵌第二份 Desktop Entry。
- `scripts/check.sh` 增加 `scripts/*.sh`、`packaging/linux/*.sh` 的 `bash -n` 语法检查；`scripts/check.ps1` 增加 `scripts/*.ps1` 的语法解析。

### 简化“开启只读模式”提示（2026-12-01）

#### Changed

- 工具栏只读按钮的开启提示去掉括号说明，只显示“开启只读模式”；关闭提示 “关闭只读模式（恢复编辑并显示光标附近标记）”保持不变。

### 移除活动栏查找按钮（2026-12-01）

#### Changed

- 左侧活动栏不再提供查找按钮，文档命令组保留“新建/打开”。查找仍可通过 `Ctrl+F`/`Ctrl+H`、工具栏“更多操作 → 查找与替换”和编辑区右键“查找所选” 打开；`tests/ui_activity_rail.rs` 增加活动栏不渲染查找图标的静态断言。

### 新建文档后子节点按钮保持可见（2026-12-01）

#### Fixed

- 活动栏“子节点”开关不再因为新建/未保存文档没有路径而消失：打开文件夹并开启节点模式时按钮始终渲染，活动文档无路径时改为禁用并提示“保存文档后可查看子节点”；保存文档或切回有路径的标签后恢复原有开关和面板。`tests/ui_activity_rail.rs` 同步断言按钮可见、禁用状态与提示文案。

### “居中布局”改为“写作栏居中”（2026-11-30）

#### Changed

- 设置项“居中布局”改为“写作栏居中”，提示改为“关闭时铺满编辑区；开启后居中并限制行宽（需自动换行）”；无障碍标签改为“居中显示写作栏”。860 px 具体宽度只保留在用户指南，行为与 `editor.center_layout` 取值不变。

### “非.md文件默认源码打开”设置改名（2026-11-30）

#### Changed

- 设置项“非 MD 默认源码”改为“非.md文件默认源码打开”，提示改为“仅影响之后打开的文件”；标题以 `.md` 指代 Markdown，`.markdown`/`.mdown` 仍按 Markdown 处理。开关行为与 `editor.source_for_non_markdown` 取值不变。

### 设置改为“节点模式”开关（2026-11-30）

#### Changed

- “文件夹显示：树形 / 文档节点”二选一改为“节点模式”开关，默认开启（对应原 “文档节点”）。关闭时与系统文件结构一致，文件夹只用于展开；开启后所有文件和文件夹都视为统一节点，文件夹也能打开自己的笔记。`workspace.folder_display` 字段及 `tree`/`document` 取值不变。

### 文件夹默认显示为文档节点（2026-11-30）

#### Changed

- 新安装、缺失字段或非法 `folder_display` 的配置现在默认使用“文档节点”模式：文件夹主行打开 `<文件夹>/.<文件夹名>.md`，树层级和 chevron 保留。已有配置中显式写入的 `tree` 不受影响，仍保持树形；未知值回退提示改为 `document`。
- 同步更新用户指南、M10.7 里程碑说明与设置默认值回归测试。

### 支持平台收窄（2026-11-30）

#### Changed

- v1.0 正式支持范围收窄为 **Windows 11 x86_64（amd64）** 与 **Debian 13 x86_64（amd64，KDE Plasma 6 / Wayland）**；macOS、Windows 10、Ubuntu/其他 Linux 发行版、Debian 12、glibc < 2.35 与非 x86_64 不再产出发布包，也不参与 M9 验收。决策见 ADR-0017。
- M9 验证标准、发布状态表、平台支持矩阵、发布说明与验证规范同步改为双平台口径；历史记录与已完成路标中的“三平台”保留为历史记录。

### Wysiwyg 空标题保持可见（2026-11-30）

#### Fixed

- Wysiwyg 中单独一行 `#`（以及 `##`、`# ##` 等空 ATX 标题）不再整行空白：光标离开该行后标记仍保持可见；输入正文后 `#` 恢复为按光标显隐的标记并按标题渲染，删回空标题时再次显示。Setext 下划线继续只在标题行激活时显示。新增核心布局与 UI 桥接回归测试。

### Wysiwyg 选词保留 Markdown 标记（2026-11-29）

#### Fixed

- Wysiwyg 中双击选词不再把周围或表格单元格内的 Markdown 标记纳入选区。此前双击 `**粗体**` 会选中全部 8 个字节，随后输入中文（或任何字符）会连同 `**` 一起替换，导致加粗/斜体/代码、链接和表格边框等符号被覆盖；现在只选中当前可见文字，提交后标记保持不变。按词左右移动同样在 Markdown 标记边界停止，单次按词扩展不会选中标记。新增核心 `word_range_excluding_markers`、可见文字按词移动与 Wysiwyg 双击回归测试。
- 在 `~~文字~~`、`**文字**`、行内代码或链接文字的末尾、关闭标记之前用中文输入法输入时，预编辑框不再遮住关闭标记。此前该位置被局部布局判定为“插入到 marker 前”而回退到覆盖层；现在插入会附加到前一个行内 run 并右移关闭标记，长拼音和自动换行时也保持 `~~`/`**`/反引号/`](...)` 可见，真实提交仍按完整 Markdown 重解析。新增核心 run 末尾插入与真实 fcitx5 GUI 复核。
- 选中 `~~文本~~` 中的“文本”后直接用中文输入法替换时，关闭 `~~` 也不再消失。选区预编辑此前会误走“空占位回退”，把整行压成一个 marker span，release 构建下关闭标记没有 span 可绘制；现在只有替换文本为空才走占位回退，选区替换正常保留前后标记。新增选区替换预览/回退测试与真实 fcitx5 GUI 复核。
- 空选区插入的格式占位（`~~~~`、`****`、`**`、行内代码）以及手动空开的 `~~ ~~` 也支持行内 preedit 预览；此前占位行只能走覆盖层，`~~ni hao~~` 的关闭 `~~` 会被盖住。预览现在覆盖行内任意位置以及标题/列表/引用前缀内的占位；真实编辑仍强制完整重解析，所以 `- ~~~~` 输入后会成为列表项内的删除线而不是停留在代码块。提交后合法占位得到正确的删除线、粗体、斜体或行内代码。新增 `apply_local_preedit` 与占位/行内占位预览、真实提交重解析测试。

### P2 文档内标题锚点（2026-11-29）

#### Added

- Wysiwyg 中的 `#标题` 可在当前文档跳转；`notes/a.md#标题` 会先打开/激活目标 Markdown 标签，再滚动到对应标题。Ctrl/Cmd+Click、右键“打开链接”和鼠标中键共用同一行为。
- 标题 ID 采用 GitHub 风格 slug（小写、空白转 `-`、保留 CJK/字母/数字/`_`/`-`、删除其他标点）；重复标题按文档顺序追加 `-1`/`-2`；引用块标题可定位，front matter 伪标题不参与；空标题跳过。
- fragment 支持 percent-decode 与同一 slug 归一化（`#Hello%20World`、`#hello-world`、`#Hello World` 等价）；单独的 `#` 回到文档顶部。
- 链接插入/编辑对话框接受 `#标题` 与 `notes/a.md#标题`，写入前归一化为 `#slug`；地址框输入 `#` 时列出标题和 `#锚点`，支持点击、`↑`/`↓`、`Enter` 填入，并按标题文字或锚点过滤。`notes/a.md#` 会读取目标 Markdown 文件标题（已打开标签优先使用内存，其次磁盘）。Wysiwyg 正文手动输入 `[文字](` 后输入 `#` 也会在光标附近显示同一标题列表，选择只替换目标 token；代码块/代码 span、只读预览和 Source 模式不显示。标题建议列表较长时，`↑`/`↓` 选中项会自动滚入可视区域。本地路径没有 `#` 时提示可选 Markdown 文件，来源为工作区/当前目录、打开标签和最近文件，选择后插入相对路径；目录也会显示，选中后追加 `/` 并刷新内容，目录本身不作为最终链接目标。以 `/` 结尾的目录只提示该目录直接项（`../` 为父目录直接项）。
- 已存在目录可作为链接目标：`(folder)` 与 `(folder/.folder.md)` 映射到同一隐藏文件夹笔记，支持 `#标题` 跳转；隐藏笔记缺失时两者一致返回目标不存在。
- 新增核心 `HeadingAnchor`/`slugify_heading`/`resolve_anchor` 与标签级一次性 pending anchor；跨文件跳转由 `load_active_tab` 在加载完成后执行，避免被保存滚动位置恢复覆盖。

#### Changed

- Markdown 模型新增 `LinkKind::Anchor` 与 `LinkTarget.fragment`；`#标题` 不再作为普通源文本，`a.md#标题` 的 fragment 不再被忽略。
- 找不到标题锚点时只在状态栏提示，不改变选区、视口或文档；外部修改冲突时先提示，不跳到旧内容。
- Source 模式仍不提供链接命中；外部 URL fragment 仍交给系统浏览器。

#### Docs

- 新增 ADR-0016 与 P2 里程碑；同步用户指南、已知限制、roadmap、验证规范与 P1 片段说明。

### P1 相对路径 / 本地 Markdown 链接（2026-11-28）

#### Added

- Wysiwyg 中的相对路径、`..` 和绝对路径本地 Markdown 链接（`.md`/`.markdown`/ `.mdown`）可 Ctrl/Cmd+Click、通过右键菜单或鼠标中键打开；目标已打开时激活已有标签，否则新建标签。双击仍选词，普通文本上的中键不粘贴。
- 链接插入/编辑对话框接受本地 Markdown 路径，并把空格、`%`、括号等编码为 bare Markdown destination。
- 可打开的链接文字下方增加 1 px 主题 accent 下划线；普通行与表格单元格、跨行链接均覆盖，marker、危险协议和 IME 替换区不画线。
- 新增 `app::link_service` 与共享 `app::local_path`；`image_service`/`image_paste` 复用同一套百分号编解码、UNC/设备/URI scheme 检测与词法归一化。

#### Changed

- Markdown 模型将链接分类为 `External`/`Local`；外部 `http`/`https`/`mailto` 链接仍需要确认，本地 Markdown 链接直接打开。
- P1 实现时 `#标题` 片段暂时忽略，只打开文件；P2 已补上标题解析与跳转。
- 非 Markdown 文件、缺失文件、目录和 UNC/设备路径不会交给系统默认程序打开。

#### Docs

- 新增 ADR-0015 与 P1 里程碑；同步用户指南、已知限制、roadmap 与验收规范。

## [0.1.0] — 2026-11-27

First public release. It bundles the M0–M10.9 milestones with W1–W4, S1, P7, P9 and P10. The entries below keep the development-time records in reverse chronological order; milestone status and evidence live in `doc/roadmap.md`.

### 支持范围收窄为当前开发平台（2026-11-27）

#### Changed

- Formal support is now **Debian 13 x86_64 / KDE Plasma 6 / Wayland**. Windows 11 x64 remains historically verified; Ubuntu 22.04/24.04 and Debian 12 are best-effort; macOS, glibc < 2.35 and non-x86_64 targets are unsupported. The matrix lives in `doc/README.md` 3.5 and is summarized in README, the release guide, known limitations, the roadmap and M9.

### M9 发布收尾：Linux 包校验与升级文档（2026-11-27）

#### Added

- `doc/release.md` now contains the 0.1.0 release-notes section and per-platform upgrade/rollback instructions, including where settings, sessions and recovery drafts live and what happens when downgrading a newer settings schema.

#### Changed

- Rebuilt `dist/ChainNote-0.1.0-linux-x86_64.tar.gz` from the current working tree, reproducible across two consecutive builds; the exact size and SHA-256 were recorded in the historical build log. The archive was extracted outside the repository and launched with isolated XDG/HOME paths; it opened `fixtures/markdown/kitchen-sink.md` in Wysiwyg mode, stayed alive, wrote no settings/session state, produced no stderr/stdout or `panic.log`, and exited on SIGTERM.
- The Debian 13 build has a hard glibc floor of 2.35, matching the Ubuntu 22.04 baseline. `GLIBC_2.39` is a weak version reference for optional Rust `pidfd_spawnp`/`pidfd_getpid` symbols, so the Ubuntu 22.04 glibc 2.35 loader only warns. A loader-level check with Ubuntu 22.04 glibc and runtime libraries resolved every NEEDED library (exit 0); a full GUI run on Ubuntu 22.04/24.04 remains a release follow-up. glibc < 2.35 is unsupported.
- README (Chinese and English) links the new upgrade/rollback guidance and calls out the glibc floor and the Ubuntu 22.04/24.04 compatibility boundary.

#### Fixed

- `scripts/check.sh` and `scripts/package-linux.sh` are executable again, so the documented `scripts/package-linux.sh` release command (and its internal `scripts/check.sh` call) works without an explicit `bash`.

#### Tests

- Linux release gates: `bash scripts/check.sh` passed with 46 suites, 789 passed, 0 failed, 19 ignored.

### W2 换行全量重建性能达标（2026-11-26）

#### Changed

- W2 soft-wrap is closed: the 1 MB wrapped full-rebuild p95 dropped from 66.7 ms to 43.10 ms, and the non-wrapped path from 47.3 ms to 36.96 ms, so both are below the 50 ms W2-AC7 target. A 10 MB open takes 643.6 ms in the release benchmark.
- The wrap scan now builds `WrapToken`s directly for ASCII bytes and CJK / kana / precomposed Hangul characters, falling back to Unicode grapheme segmentation only for emoji and combining sequences. Rows that already fit skip the wrap mask and break scan, and `style_line` is segmented by parser runs and marker gaps instead of per-character iteration.
- The 1 MB benchmarks use 100 samples so p95 is not a single cold-start sample. Reference-implementation tests cross-check the token-based wrap and style output against per-character/per-grapheme results.

#### Tests

- Run `tests/wysiwyg_performance.rs` with `--test-threads=1`; parallel runs contend for CPU and can push the 1 MB p95 back above 100 ms.

### 编辑器滚动条滑块长度稳定（2026-11-25）

#### Fixed

- The Wysiwyg/Source overlay scrollbar no longer changes its thumb length while it is dragged or while the document scrolls. Slint's `ListView` reports `content-height` as an average-height estimate from the rows it currently has instantiated, so scrolling over headings, images and the shorter UI-only tail rows could resize the thumb under the pointer. The bridge now publishes the complete row-model height (document rows plus tail padding), and the scrollbar uses that stable value for the thumb length while keeping the `ListView` estimate for the scroll position. New unit and UI-wiring assertions lock the split; `cargo fmt`, `clippy`, `test` and `build --release` remain the gate.

### 活动栏与文件夹头部按钮优化（2026-11-25）

#### Changed

- The left activity rail is now grouped and ordered as document commands (New, Open, Find), workspace/panels (Open folder, File tree, Outline, Child nodes), and bottom utilities (Reopen when no workspace is open, Settings). A short rule separates the document and workspace groups; a stretch spacer pins utilities to the bottom and replaces hard-coded y coordinates.
- Rail buttons expose a 44×36 px hit target while keeping the 30 px visual square. Checked panel toggles add a 2 px accent bar on the rail's left edge.
- The Open document icon is now a file with an up arrow (previously a folder with an arrow, which was easily confused with Open folder); Reopen uses a history icon instead of the shared Refresh icon.
- With no workspace open, File tree now opens the folder picker instead of remaining a disabled dead button. Child nodes is only rendered when document node mode has available children.
- Disabled `IconButton`s keep their tooltip reachable through a transparent hover layer, and keyboard focus also shows the tooltip.
- The folder header actions use 28 px targets. The root title is its own layout target (no more hard-coded `parent.width - 124px`) and shows a hover background.
- The outline rail tooltip now includes `Ctrl+Shift+O`; the tab-strip New tab tooltip now says `Ctrl+N` (the actual shortcut).

#### Added

- `tests/ui_activity_rail.rs` locks the rail order/groups, full-width hit target hooks, no-workspace File tree fallback, child-node visibility, and the folder-header layout target.

### 删除图片行保持滚动位置（2026-11-25）

#### Fixed

- Deleting a selected line that contains a standalone image no longer makes the Wysiwyg viewport jump. Structural edits now capture the first visual row that Slint actually paints at the viewport top, including its within-row offset, translate that anchor through the controller's applied edit range, and restore the row at the same relative position after the new row model is installed. The target is placed in the `ListView`'s average-height scroll space and then corrected once against the newly reported first row. A fixed 180 px image row, heading or table can no longer make the old pixel offset resolve to a later source line. Table row/column edits use the same anchored rebuild path.

### 打包可复现与 release 裁剪（2026-11-25）

#### Added

- Linux portable packages ship `install-desktop.sh`, which installs the user-level `.desktop` entry and hicolor icons under `${XDG_DATA_HOME:-~/.local/share}` and rewrites `Exec`/`TryExec` to the extracted binary's absolute path. `--uninstall` removes the user-level copy.
- `uninstall-desktop.sh` is the standalone uninstall entry point; it delegates to `install-desktop.sh --uninstall` and prints the folder/data locations that remain after removing the desktop integration.
- Linux tar.gz and Windows ZIP packages now include `AGENTS.md` and the complete `doc/` tree (including evidence screenshots and logs), so README links and screenshots resolve offline. The packaging scripts no longer strip screenshot lines from the staged README. AppImage stays lean and does not carry docs.

#### Changed

- Linux portable archives are reproducible: `scripts/package-linux.sh` now sorts tar entries, pins timestamps to 2000-01-01 UTC, records root ownership and uses the GNU header format. Repacking the same commit yields the same SHA-256 and no longer embeds the build user name.
- `[profile.release] strip = true` removes the symbol table and debug info from packaged executables (Linux x64 package: 46,859,488 → 33,665,856 B).

### README 改为应用介绍（2026-11-25）

#### Changed

- Root `README.md` / `README.en.md` are now product introductions: positioning, screenshots, features, download/run, settings, limitations, feedback and a documentation map. Per-slice status stays a short summary pointing at the roadmap.
- Build environment, commands and repository layout moved to `doc/development.md`; packaging, icons, versioning and release steps moved to `doc/release.md`. `AGENTS.md` and `doc/README.md` record the new single-source split.

### 界面多语言（英文源 + zh_CN 翻译，2026-11-22）

#### Added

- Settings now include `language` (`system` / `zh_CN` / `en`, settings schema v2). The default follows the operating-system locale; a language change is persisted and applies after restart.
- Simplified Chinese and English UI support. English is the source language; Slint strings use bundled gettext `.po` files under `translations/<lang>/LC_MESSAGES/chainnote.po`, and Rust app/UI messages use `app::i18n::tr/trf` with the same English source strings.
- `tests/i18n_catalog.rs` checks `.po` coverage, no empty translations, and no untranslated Chinese literals in `.slint` or `src/app`/`src/ui_bridge`.
- `doc/decisions/ADR-0014-i18n.md` records the source/target language policy, restart behaviour, and non-goals.

#### Changed

- All user-visible `.slint` strings and all `src/app`/`src/ui_bridge` messages and error texts are localized. Document text, file names, paths, Markdown syntax, and third-party OS error details remain untranslated.
- Language selection is exposed as a dropdown in the settings dialog; changing it requires a restart. See `doc/decisions/ADR-0014-i18n.md`.
- The Chinese UI now renders the `Source`/`Wysiwyg` mode names as「源码」/「渲染」, including the toolbar mode button, tooltips, read-only placeholder, settings hint, and Rust error messages.

### 非 Markdown 默认 Source 与 Auto/Manual 模式（2026-11-22）

#### Added

- Non-Markdown UTF-8 text files (`.txt`, `.json`, files without an extension,…) now open in `Source` by default, while `.md`/`.markdown`/`.mdown` (case-insensitive) keep opening in `Wysiwyg`. A path-less `Untitled` document still starts in `Wysiwyg`.
- Each tab records whether its mode is automatic or was chosen by the user. Manual choices survive Save As/rename; automatic modes follow the file type when a path changes between Markdown and non-Markdown and keep the current view for same-kind renames/moves. The origin is persisted in the session and crash-recovery snapshots (`view_mode_manual`, defaulting to auto for older files).
- Settings now expose `editor.source_for_non_markdown` (default on). Turning it off makes new opens default to `Wysiwyg`; changing the setting does not switch already-open tabs.

#### Changed

- External-change reloads keep both the current view mode and its auto/manual origin. Session restore prefers the saved per-tab mode over the current file-type default.

### 模式切换保持滚动位置（2026-11-22）

#### Fixed

- Switching between `Wysiwyg` and `Source` no longer resets a scrolled document to the top. The bridge captures the source line at the viewport top from the outgoing layout and restores it after the new row model is installed. The scroll anchor now stores an absolute source offset, so the exchange of row heights and row indices between the two layouts cannot move the viewport; an off-screen caret also no longer pulls the view back when the mode changes.

### 正文末尾留白与光标底部余量（2026-11-22）

#### Added

- Long documents now keep a UI-only tail of about half a viewport below the last visual line, so the end of the document can scroll up to the vertical centre instead of sticking to the status bar or bottom child panel. The padding lives only in the lazy `ListView` model; it never enters `Document.text`, byte/line mapping, selection, search, undo or the outline. Documents that already fit the viewport get no extra blank space.
- Automatic caret scrolling now keeps about two text rows (at least 32 px) below the caret, including after `Primary+End` and search-result jumps. The tail rows let that margin remain reachable at the very end of a long document.

### 开发期 UI 检查改为当前平台（2026-11-22）

#### Changed

- Development-time UI/IME/performance checks now run on the current development platform (Debian 13 x86_64 / KDE Wayland as of this date) rather than a fixed Windows machine. Historical Windows 11 records remain historical; M9 still covers Windows, macOS and Linux.
- Added `scripts/capture-window.sh` (KDE Spectacle, GNOME Screenshot, X11 ImageMagick fallback) as the Linux counterpart of `spikes/capture-window.ps1`; P7 helper scripts choose the tool by platform.

### 粘贴图片文件到 `assets/`（2026-11-22）

#### Added

- Copying one or more image files in the OS file manager and pasting with `Primary+V` now copies each image into `assets/` next to the Markdown file and inserts one standalone `![name](assets/name.png)` block per image. Supported extensions are png/jpg/jpeg/gif/webp/bmp/ico/svg (case-insensitive); each file may be at most 16 MB, and duplicate names get `-2`, `-3`, … suffixes. Images already inside `assets/` are reused instead of duplicated. Multiple images are inserted in clipboard order, separated by blank lines, as one undo transaction. Clipboard file lists are read through `arboard`; the existing text paste path is used when no image files are present.
- `app::image_paste` owns validation, unique naming, copying and Markdown escaping; `file_service::copy_file_to_new` creates the target with `create_new`, so an existing asset is never overwritten.
- Non-image files in the clipboard are ignored with a status-bar notice; unsaved documents, read-only blocks and table cells are rejected before any copy.

#### Changed

- Raised the `arboard` dependency floor to 3.7 for `Get::file_list` (the lock file already resolved 3.7.0). No new crate is added.

#### Fixed

- Pasting image Markdown into an empty WYSIWYG row now takes the full rebuild path, so the new row gets image metadata and renders as a thumbnail instead of staying a plain paragraph.

### 默认字体缺失时的等宽回退（2026-11-22）

#### Added

- The Settings dialog now shows the effective editor font below the font field. The bridge resolves the requested family through Slint's shared fontique collection, so an uninstalled family names the actual sans-serif/system-UI fallback instead of echoing the unavailable name; the default-family monospace substitution is marked as well.

#### Changed

- Enabled Slint's `unstable-fontique-011` feature to read the renderer's shared font collection. No new crate is added, and the UI does not keep a second system-font scan.

#### Fixed

- When the default editor family is not installed, Slint falls back to the platform UI font. On Linux that face is proportional, while WYSIWYG hit-testing and selection geometry assume a monospace grid, so dragging over text left the painted highlight several characters away from the measured caret. The bridge now detects the proportional fallback from the existing font-metric probe and switches the editor and every hidden measurement probe to a platform monospace face (Consolas on Windows, Menlo on macOS, DejaVu Sans Mono on Linux). Explicit non-default font choices keep the existing warning.

### Linux Wayland fcitx5 输入桥（2026-11-21）

#### Added

- KDE Wayland sessions where KWin has no virtual-keyboard/input-method backend now get a built-in fcitx5 client over the session D-Bus. Preedit, candidate lists and commits work without changing KWin or desktop settings; the candidate panel is drawn by the editor at the caret and supports mouse selection. Commits still go through the hidden input's `edited` pipeline, so selection replacement, cancel, tables, read-only documents and undo keep their existing behaviour.
- The bridge is enabled only on Wayland when fcitx5 owns its D-Bus service and KWin's `VirtualKeyboard.available` is false. X11 (XIM), other compositors and sessions without fcitx5 keep the platform input path. ibus is not covered.

### 光标/行盒跟随实测字体度量（2026-11-21）

#### Fixed

- The painted caret height and the rich-text text top no longer assume a 1.2 em / 0.15 em font box. The bridge now measures `descent` together with `ascent`, plus the real natural line height from a ten-line probe, and the single `FontMetrics::caret_box()` drives the caret height, the text top and the minimum row height, so changing the editor font (or landing on a different fallback face on Linux) keeps the caret aligned with the line box.
- Source rows grow to the measured font box, so a face whose ascent + descent exceeds the 1.25 em pitch (for example Noto Sans CJK at 1.448 em) no longer lets descenders and the caret overflow into the next line.

#### Changed

- `EditorFontMetrics` and `FontMetrics` gained `descent` and `line_box`; the 1.2 em floor keeps the Cascadia/Maple-like Wysiwyg geometry unchanged. Source rows now share the caret's top edge at 0.025 em instead of 0 (about 0.35 px at the 14 px design size).

### 多平台图标构建与 Linux 桌面集成（2026-11-20）

#### Added

- `packaging/icons/` holds native renders for 16/24/32/48/64/128/256 px, shared by the Windows `.ico`, Slint's window icon and the Linux hicolor theme; `scripts/gen-icon.sh` regenerates the PNGs on Linux/macOS (the `.ico` still needs `scripts/gen-icon.ps1` on Windows).
- `tests/m9_icons.rs` asserts PNG sizes, `.ico` entries, the 256 px byte match and the Linux packaging layout.
- `scripts/install-linux-dev.sh` installs a per-user `.desktop` entry and the hicolor icon set so `cargo run` shows the icon in the dock/panel; `--release` points at the release binary and `--uninstall` removes the user-level copy.

#### Changed

- `build.rs` now validates the committed icon set: wrong PNG dimensions, missing `.ico` sizes or a drifted `ui/icon.png` fail the build instead of shipping a mismatched icon.
- Linux packages ship `share/applications/chainnote.desktop` and the full hicolor icon tree (tar.gz and AppImage), and the app sets the `chainnote` XDG app id so Wayland/X11 panels resolve the icon; the desktop entry gained `StartupWMClass=chainnote`.
- Platform-gated helpers (`trash::unique_target`, the Windows-only reveal test) are now `cfg`-gated on the platforms that use them, so the documented clippy `-D warnings` gate also passes on Linux. No behavior change.

### 图片行可直接编辑（2026-11-19）

#### Changed

- Wysiwyg image rows are no longer read-only placeholders. The inactive row keeps its thumbnail or missing/remote fallback card; moving the caret onto the row reveals the raw Markdown source, and typing, deletion, Enter, Backspace, formatting, links and find/replace operate on that source like a normal line. Leaving the row restores the thumbnail when the syntax still parses as a standalone image.
- The image fallback card now says “点击此行编辑 Markdown” instead of directing the user to Source mode.

#### Fixed

- Backspace from the line after an image can now delete across the image-line boundary, and Enter on an image row creates the expected paragraph break. Both used to show the read-only-placeholder error.
- `RowKind::Image` is no longer in the read-only block set, and image rows are no longer published in `WysiwygLayout::readonly_ranges`. Tables, raw HTML, front matter and reference/footnote definitions remain read-only; W4 per-tab read-only mode still blocks every edit.
- Image-source edits fall back to a full Markdown parse/layout update (P8 incremental editing is still pending).

### front matter 折叠面板（2026-11-18）

#### Added

- Every YAML front-matter block now starts collapsed as a disclosure panel row: `Front Matter · N 行` on the left, a chevron on the right, and a hairline divider above and below. Clicking anywhere on the header expands or collapses it; expanded rows show the YAML body in compact literal lines. The opening and closing fences are panel chrome and are not painted (their bytes stay in the layout).
- Search matches inside collapsed metadata expand the panel before revealing; a restored caret that points into the hidden rows moves to the visible header row, so opening/reloading a document never expands the panel by default.

#### Changed

- The panel has no edit action: editing still happens through the existing Wysiwyg/Source switch. The read-only preview keeps the display-only toggle.
- `RowKind::FrontMatter` is separate from `RowKind::RawHtml`; `Row.hidden` drops the painted height of collapsed lines while keeping their text, spans, source ranges, visual lines and read-only ranges byte-exact. Horizontal caret motion stops at the hidden boundary and vertical motion treats the collapsed panel as one visual stop.
- The header row is 30 design px tall and uses the standard `text`/`border`/ `surface-muted` tokens; no new theme tokens were added (42 tokens in both palettes).
- Collapsing recomputes the content width so hidden long YAML lines no longer create horizontal scroll; `rewrap` preserves the collapsed state.
- Panel expansion is remembered per document/tab serial and resets to collapsed on switch.

### front matter 边界修复（2026-11-18）

#### Fixed

- Leading YAML front matter is detected by one shared, column-zero rule in `core::markdown` (`front_matter_range`, cached on `MarkdownDoc`). Indented `---` lines (YAML block-scalar content) no longer close the block, an indented opener stays ordinary Markdown, and an unterminated block degrades to normal Markdown instead of turning the rest of the file read-only.
- Wysiwyg metadata lines no longer inherit Markdown list/quote indentation and are never rendered as table grids. The outline and word statistics skip the block, so YAML comments (`# ...`) and the closing fence's Setext candidate can no longer appear as headings or inflate the reading time.
- Wysiwyg read-only rejections now mention front matter and reference definitions; the controller and bridge share `READONLY_BLOCK_ERROR`.
- New fixture `fixtures/markdown/front-matter.md`; unit and integration tests cover fences, block scalars, layout geometry, outline and stats.

### 文件结构逐级折叠当前标签目录（2026-11-18）

#### Added

- A chevrons-up button in the file-tree header collapses the directory that holds the active tab. Consecutive clicks keep folding parent directories; already collapsed folders and the fixed workspace-root header are skipped. Folder notes in document mode start from their own folder row.
- The tree owns the ancestor walk (`FolderTree::collapse_active_directory`); the bridge only maps outcomes to one-shot error-strip notices and rebuilds the row model. Unit and bridge tests cover nested walks, document mode, already collapsed parents, untitled tabs and paths outside the workspace.

### 文件树切换标签保持展开状态（2026-11-18）

#### Added

- New setting `workspace.reveal_active_on_tab_switch` (Settings → “切换标签展开”, off by default). When enabled, switching tabs reveals the active file's ancestor folders again and scrolls the tree so the active row is centered; explicit opens always reveal them.
- A locate button next to the file-tree refresh button expands the active tab's ancestors and scrolls to its row on demand, regardless of the setting above. Untitled tabs, paths outside the workspace, and targets without a visible row show a one-shot error-strip notice explaining why they cannot be located.

#### Changed

- By default, switching tabs no longer expands the active file's ancestor folders in the workspace tree. The tree keeps its current expansion state, visible rows and scroll position; the active row only moves when it is already visible. Explicitly opening a file (recent files, file dialog, workspace node, recovery) still reveals its ancestors before loading the tab.
- Added the `switching_to_a_nested_tab_keeps_the_tree_collapsed` and `tab_switch_setting_reveals_the_nested_file_when_enabled` bridge regression tests and updated the M10/M10.7 acceptance notes, settings UI and README scope.

### 打开失败提示与横幅范围（2026-11-18）

#### Fixed

- 点击无法打开的文件（二进制/非 UTF-8、已删除或无权限）时，“无法打开…”提示改为窗口级一次性提示，不再写入当前标签的错误状态；切换标签、关闭标签、加载或新建文档后清除，点击提示的关闭按钮同样清除。
- 错误与字体警告横幅限制在中央编辑区列内，不再压缩活动栏、文件夹树和大纲的高度；搜索栏与编辑视口只在编辑区内向下让位。

### File-node children (2026-11-17)

#### Added

- A Markdown file node can now create its first child. `foo.md` is promoted to `foo/.foo.md`, and the child is created at `foo/bar.md`; the logical node keeps its title, content, history, dirty state and read-only state.
- File context menu “新建子节点…” and the child-panel `+` button both trigger the flow. The existing name dialog is used without an extra path-conversion explanation or confirmation.
- File and folder rows share one node context menu with “新建同级节点…” for creating a Markdown note in the node’s parent directory. The empty tree area exposes the same node actions (without rename/delete for the workspace root).
- An existing folder without `.<stem>.md` is adopted and its children are kept. An existing hidden note or child name is rejected without moving the source. Attachments stay leaf nodes; `.markdown` sources move to the canonical `.<stem>.md` note.
- The operation is transactional: failed child creation restores the source file and removes a newly created empty folder. See ADR-0013.

### Hidden folder notes (2026-11-17)

#### Changed

- Folder-backed documents now use `<folder>/.<folder-name>.md` for every folder, including the workspace root. The previous visible `<folder>/<folder-name>.md` path is no longer recognised as a folder note.
- Dot-prefixed folder notes are skipped by the normal directory scan, so they no longer appear as children in either Tree or Document mode. Tree mode exposes them through the folder context menu (“打开”).
- Folder rename continues to sync the hidden note path and open-tab/recent-file paths. See ADR-0012.

### 外部修改检测与保存保护（2026-11-20）

#### Added

- 切换标签、点击当前标签、再次打开已打开路径时比较磁盘 `mtime + len`；干净的文档自动重新加载，保留光标、滚动、`Wysiwyg`/`Source` 与只读状态。
- 脏文档发现外部修改时显示“重新加载 / 保留本地修改 / 取消”，不会自动丢弃未保存内容；保留本地后同一次外部修改不再重复弹窗。
- 所有保存入口在写入前检查磁盘版本：普通保存、关闭流程保存和待执行动作保存冲突时提供“覆盖保存 / 另存为… / 取消”。干净文档按 `Ctrl+S` 时只重新加载，不会把旧内容写回磁盘。
- 文件被删除或 metadata 不可读时保留缓冲区并显示提示；覆盖保存可重新创建文件。重载或丢弃本地修改后会清理该标签的崩溃恢复快照。

#### Limits

- 没有文件监视或后台轮询；停留在当前标签且不点击、不保存时不会自动刷新。
- 只比较 `mtime + len`，不计算内容哈希；保存检查与原子替换之间仍有极小 TOCTOU 窗口。

### Wysiwyg 鼠标跨行拖选修复（2026-11-19）

#### Fixed

- 长按鼠标拖动跨越多行选择文本时，不再在拖选途中卡住。此前拖动经过带 Markdown 标记的行会让活动行标记换行重置整个 `ListView` 行模型，自动滚动也会把被按下的行移出虚拟化视口；两者都会销毁持有鼠标抓取的行 `TouchArea`，后续移动事件不再送达，选区停在半途。
- 拖选继续使用按下行的相对偏移，并按真实可视行高解析目标行，不使用 `ListView` 的平均行高虚拟 `content-y`；标题/换行混排时光标与选区端点不会漂移。表格拖选按目标表格的横向偏移命中。
- 拖动期间不再自动滚动编辑区，释放时统一应用活动行标记换行并滚动到最终光标；越过视口继续拖动会选中屏外行。指针离开窗口（Cancel）也会结束手势。任务复选框、Ctrl+链接等不改变选区的按下不会在释放时触发滚动，保持点击前的视口。

### Selected-text IME inline preview (2026-11-18)

#### Fixed

- 中文输入法在选中文本上开始组合时，拼音现在替换选区的真实布局，而不是浮在选区起点上方遮住后面的正文。选中的纯文本会先从临时布局中移除，后续文本随组合宽度移动/换行；提交/取消时恢复选区和原文，controller 文档与撤销历史仍只在提交时改变。
- 覆盖层继续用于表格单元格、跨可视行/含 Markdown 结构的选区，以及 `apply_local_edit` 拒绝的临时编辑。提交前恢复真实布局和隐藏输入选区的行为保持不变，另处理平台从非空 preedit 直接提交的选区路径。

### Wysiwyg 斜体与光标附近标记修复（2026-11-17）

#### Fixed

- 工具栏在空光标处插入 `**` 斜体占位后，输入第一个字符现在会重新解析行内结构，`*文字*` 立即显示为斜体；此前增量布局把新字符并入普通 span，文字会一直保持正体，直到下一次全量解析。
- 行内增量编辑会在删除/替换可能改变强调边界时回退全量解析。例如删除 `*foo *`、`_ foo_` 中的空格，或在 `**foo**` 内边缘插入空格，不再保留旧的正体/粗体 span；斜体是否成立以重新解析后的 Markdown 为准。
- 光标标记显隐改为检查所有与光标相接的 span，并能跨连续标记组找到相邻行内样式。缩进强调、标题/列表/任务正文左边界上的 `*`/`**` 现在会随光标显示；普通正文仍只显示所在行或列表/引用前缀。
- CJK 字体通常没有真正的 italic face，`font-italic` 仍不会让中文倾斜；当前继续使用 `text-muted` 色调辅助区分，真正倾斜见 roadmap P6。

### Node titles (2026-11-16)

#### Changed

- Tree rows, the child panel, tab labels and the window title now use a derived node title. Lowercase `.md`/`.markdown` suffixes are hidden case-sensitively; folder names and attachment extensions are unchanged. When visible siblings collide, folders keep the bare title and colliding files show their full physical name. Titles are never persisted; paths remain the node identity.
- New and renamed notes edit the title with a fixed note suffix; the physical extension is preserved. Folders and attachments still edit the full name. Node-title collisions and sorting are case-sensitive.

### Tree rows without type icons (2026-11-16)

#### Changed

- The file-structure tree no longer draws folder/file glyphs on its rows; names start in the former glyph column. Chevrons, row height, indentation, active card, context menus and drag targets are unchanged. The drag ghost keeps its temporary type icon.

### Inline IME composition (2026-11-16)

#### Fixed

- IME pinyin now occupies a real position in the row layout like body text. A temporary incremental layout edit inserts/updates/removes the preedit without touching the document, so the current line re-wraps, following rows move, and each wrapped visual line paints its own composition background. Long pinyin at the start or end of a line no longer clips the composition or pushes body text out of view.
- The previous overlay remains a fallback for selections, table cells and edits that cannot be applied incrementally, including its overflow shift. The hidden IME input keeps the original line/cursor while the preview is active and the real layout is restored before commit. Source and Wysiwyg share the path.

### Activity rail child-panel control (2026-11-16)

#### Changed

- The child-panel toggle moved out of the file-structure sidebar into the left activity rail, next to the outline toggle. It uses a dedicated hierarchy icon (`Icons.child-nodes`) so it is no longer confused with the outline icon; the child-panel header reuses the same icon. The toggle stays available when the file-structure sidebar is hidden.

### Folder sidebar tooltips (2026-11-16)

#### Fixed

- Hovering the folder-sidebar header or a tree row no longer shows the absolute directory path in a tooltip. The long overlay could cover the tooltip of an adjacent header/toolbar button; names are already visible in the tree and the context menus still copy paths.

### Read-only preview (2026-11-16)

#### Added

- A per-tab lock button in the breadcrumb action row. Enabling read-only keeps all ordinary Wysiwyg rows in their rendered form: clicking or selecting Markdown syntax no longer reveals `#`, `**`, backticks or link source. Image rows keep their thumbnail/placeholder, table cells keep rendered inline styles and the add-row/add-column `+` strips are hidden.
- While read-only, the controller rejects typing, deletion, formatting, links, task toggles, table structure commands, undo/redo and replace operations. The hidden IME input is marked read-only in both Wysiwyg and Source modes; save, Save As, close protection, selection, copy and search still work.
- The status bar shows “只读”。 Turning read-only off restores editing, caret-near marker reveal and the pre-existing undo history.

### Folder documents (2026-11-16)

#### Added

- Folder-document display mode (Settings → folder display: Tree / Document). The tree keeps its hierarchy and chevrons; a main-row click opens the folder's same-name note (`<folder>/<folder-name>.md`), while the chevron only expands or collapses. Folder notes are hidden from their own child list, and the root header opens the hidden root note (`.<root-name>.md`).
- A bottom, resizable child panel for the active folder document. It lists direct children only, is toggled from the folder-sidebar header, shows an empty state for ordinary files and empty folders, and never becomes part of `Document.text`, the WYSIWYG/Source row model, undo history, search or the outline. Each row keeps the child name on the left and the first 50 visible characters of its content on the right (bounded 4 KiB read, whitespace collapsed, failures shown as an empty preview). A vertical divider between the columns starts centered, can be dragged, and double-clicks back to centered.
- A missing folder note opens as a clean, path-bound empty document. The file is created by the normal atomic save on the first `Ctrl+S`; invalid UTF-8, permission errors and directory targets are still rejected, never silently replaced. Virtual notes enter the recent-file list only after saving.
- Folder rename in document mode also renames the same-name note, with rollback, and updates open-tab/recent paths.

#### Changed

- Folder-note tabs show the folder name as their display title while the status bar keeps the real note path.

#### Compatibility

- `config.json` gains `workspace.folder_display` with a serde default of `tree`; old settings files keep the existing tree behaviour.

### Portable distribution (2026-11-15)

#### Added

- `scripts/bump-version.ps1` keeps `Cargo.toml`, `Cargo.lock` and the CHANGELOG heading in sync (`-Check` reports drift) and documents the release steps.
- `LICENSE` with the GNU General Public License version 3 and a matching `license = "GPL-3.0-only"` field in `Cargo.toml`; Slint is used under its GPLv3 option. `THIRD_PARTY_NOTICES.md` lists the crates that ship in the Windows x64 and Linux x64 packages.
- `packaging/windows/` (icon, resource script) and `packaging/linux/` (`.desktop`). `ui/icon.svg` is the single icon source; `scripts/gen-icon.ps1` rasterises it into `packaging/windows/chainnote.ico` (shell icon) and `ui/icon.png` (window icon).
- `scripts/package-windows.ps1` builds a static-CRT `chainnote.exe` and writes `dist/ChainNote-<version>-win-x64.zip` with `SHA256SUMS.txt`; `scripts/package-linux.sh` produces the matching `tar.gz`, an AppImage when `appimagetool` is available, and checksums.
- `scripts/gen-icon.ps1` re-rasterises `ui/icon.svg` into the packaged icon assets with a headless Chromium browser, and `scripts/gen-notices.ps1` regenerates the notices from `Cargo.lock`.

#### Changed

- Local quality gates (`scripts/check.ps1`, `scripts/check.sh`) no longer dump every test binary: each command is logged to a temporary file and only a compact summary is printed (suites/passed/failed/ignored). On Windows this also removes the misleading red `NativeCommandError` blocks that PowerShell 5.1 produced for cargo's progress lines. The last gate runs only `tests/large_file.rs`, so no suite reports "0 passed ... filtered out".
- The Windows portable build is now reproducible: the link uses `/Brepro`, staged documents are normalised to CRLF (so `core.autocrlf` cannot change the archive) and their timestamps are fixed, so rebuilding and packaging the same commit yields the same executable and archive SHA-256.
- `scripts/package-windows.ps1` now stops with a clear message when a ChainNote instance is still running, instead of failing later with an "access denied" delete error.
- The application now uses `ui/icon.svg` everywhere: the executable, shell and window/taskbar icon (through Slint `Window.icon`), and the Linux package icon.
- The icon artwork is now an ink-and-crimson illustration (rolled bamboo scroll, red binding cord and tassel, brush-stroke ring on a transparent background; Inkscape/VTracer trace of 1933 paths). `ui/icon.svg` is used verbatim: the generator never edits it, and the committed `.ico`/`.png` are a straight chrome-headless render, so any SVG viewer shows the same artwork. Each ICO size is rendered natively from the vector, so the shell and window icons match the SVG at their own resolution. `scripts/gen-icon.ps1` renders each size through a host page with explicit pixel dimensions, because viewport units produced misplaced captures at some sizes.
- Windows release builds use the GUI subsystem, so launching the packaged executable no longer opens a console window.
- The window and taskbar icon now comes from the executable's multi-resolution icon resource, loaded at the DPI-appropriate size (`app::platform::window_icon`). Previously winit passed a single bitmap that Windows resampled for the 16 px title bar, which made it look unlike the SVG; the title bar now shows the same pixels as the 16 px icon entry (verified byte-identical).
- `build.rs` embeds the icon and `VERSIONINFO` (product name, version, GPLv3 notice) into Windows/MSVC builds; it degrades to a warning when the Windows SDK resource compiler is unavailable. Pre-release versions (`0.2.0-rc.1`) are accepted: the string fields keep the suffix and `FILEVERSION` uses `0,2,0,0`.

### Folder drag-to-move (2026-11-15)

#### Added

- Dragging a file or folder row onto a directory in the workspace tree now opens a confirmation dialog before moving it. The source row dims, a floating label follows the pointer, and legal folder/root targets are highlighted.
- Moves are validated and performed by the shared `file_ops::check_move` / `move_entry` path, rejecting self/descendant targets, the current parent and case-insensitive name collisions. Tabs, recent files, session paths and folder expansion state follow the moved item; document text, history and dirty state are preserved.

### Wysiwyg incremental-editing plan (2026-11-15)

#### Docs

- Recorded the candidate architecture for millisecond-level structured editing at 10 MB: block-relative row coordinates with a block index, dirty-block incremental parse/layout/meta, O(log n) offset/visual updates, and differential tests against full rebuilds. The plan is not scheduled and does not change W2/W3/S1/M9 acceptance status. See `doc/wysiwyg-incremental-plan.md` and roadmap P8.

### Performance phase 3 (2026-11-15)

#### Changed

- 10 MB working-set peak drops from 309.9-318.7 MB to 250.3 MB, meeting the M9 <=300 MB target in the headless benchmark. `Row` shrinks from 256 B to 224 B by boxing table metadata and inlining the common single visual line.
- The owned layout path consumes the parsed `MarkdownDoc` one top-level block at a time and drops leaf inline runs when their block ends, instead of holding the full parsed document while all block/run spans are collected.

#### Added

- Recovery snapshots skip unchanged document revisions and serialize/write on a worker thread; delete/clear flushes pending writes first.
- The find session caches its compiled regex while the query/options are unchanged.
- A 10 MB rewrap benchmark (about 64 ms p95 on the reference machine).

#### Fixed

- The image cache now budgets decoded RGBA bytes (128 MB) instead of encoded file bytes, preventing several 32 MP images from retaining close to 1 GB.

### Performance phase 2 (2026-11-15)

#### Added

- Local Wysiwyg layout paths for GFM table cell text, the first plain character on a top-level blank line, single-run selection replacement, and plain paragraph/Source-mode Enter. Table edits rebuild only the edited row's grid and refresh column widths, table scroll geometry and later table ranges; Enter splits the row without reparsing the document.
- `LayoutEdit` now reports refreshed table rows and inserted visual lines, so the lazy row model updates scrollbars and wrapped paragraphs without a reset.
- The controller shifts its cached read-only ranges after local edits.

#### Changed

- Structural edits still fall back to the full parser: Markdown markers, list/quote/code/table structure, formatted paragraphs, table chrome/padding, reference links/images in table cells, and cross-span selections.

### Performance phase 1 (2026-11-15)

#### Fixed

- Rich Wysiwyg layout no longer scans every inline run on every source line to detect image-only rows. `wysiwyg_initial_1mb` drops from 553.9 ms to 50.5 ms and a 10 MB core open (read + parse + layout) from 85.9 s to about 0.68 s on the reference machine; a full in-app rebuild with outline/word analysis is about 0.8 s.
- Rich rebuilds reuse their parsed document for the debounced outline/word count, removing a second full parse after structural edits and tab switches (about 211 ms saved at 10 MB).
- Find navigation (F3/Shift+F3 and query edits) no longer rebuilds the layout; it updates the existing selection and scrolls to the caret.
- Rows without soft wrapping allocate their single visual line directly.

#### Changed

- The wrapped 1 MB benchmark now uses a 360 px viewport (dynamic marker wrap made 600 px fit without wrapping) and its full-rebuild guard is 100 ms; the per-key incremental target is unchanged.

### Context menu retarget

#### Fixed

- Right-clicking another editor row, tree row, tab or menu item while a context menu is open now closes the old menu and opens the menu for the new target. Previously the window-sized dismissal backdrop swallowed the press. The bridge hides every menu and replays the right-button sequence after that visibility change, so the target still uses the normal hit-testing path and a closing backdrop cannot keep the mouse grab.

### Tab close context menu (2026-11-15)

#### Added

- Right-clicking a tab or its close button opens a close-only context menu: Close, Close Others, Close to the Left, Close to the Right, and Close All. All five commands stay visible even when a direction or the single tab makes them no-ops.
- Right-click keeps the active document unchanged; the menu is anchored to the pointer and clamped inside the window, with Escape/outside-click dismissal.
- Batch closes reuse the existing per-tab Save/Discard/Cancel flow and only remove tabs after every dirty tab is resolved. Cancel or a failed save aborts the whole batch.
- Close All keeps the window open and leaves one blank Untitled tab; closing the last tab with the single Close command still closes the window.
- Recovery snapshots are removed for tabs closed by a batch close.

### Folder context menu and file operations (2026-11-15)

#### Added

- Workspace-tree context menus for files, folders and blank space. File rows open in the editor or default application, reveal in the system file manager, copy absolute/relative paths, rename, move to the system trash, or close an already-open tab. Folder rows can create notes/folders. Blank space targets the workspace root (new note/folder, refresh, reveal, copy root path, close folder).
- New/rename dialogs validate cross-platform names (reserved names, invalid characters, hidden names, trailing dots, case-insensitive collisions) and default new notes to `.md`. The dialog now has an action icon, target-location pill, helper text, focus ring, keyboard hints and an inline error callout.
- Rename rebases every affected tab, recent-file entry and the saved session while preserving text and dirty state; folder renames keep nested expansion.
- Delete moves the target to the platform trash (Windows `SHFileOperationW`, macOS `~/.Trash`, Linux freedesktop Trash). Dirty affected tabs block the operation; clean affected tabs close after a successful move.
- Context-menu targeting is independent from the active file: right-clicking never opens a file or switches tabs.

### M9 code hardening + W2 soft wrap (2026-11-06)

#### Added

- Row context menu (editor and Source row surface): cut/copy/copy-as-plain-text/ paste, undo/redo, select-all (table-aware), find selected text, and “格式” opens a second-level menu for inline, list and quote formatting; heading H1–H6 commands remain in the format bar and `Primary+1…6`. A separate “插入” menu contains link, table and code-block insertion; a new table is a 2-column, 2-row (header + one body row) block inserted at the caret line, with blank-line separation, one undo transaction and the caret in the first header cell. Right-clicking a link adds open/edit/copy-address/remove; a rendered table adds insert row below, insert column right, delete row/column (with header/delimiter/last-column guards), and select table; a task row adds a checked/unchecked toggle. “以纯文本复制” now uses a distinct copy-with-text icon instead of sharing the format icon. Right-clicking outside the selection now collapses the caret at the click point, while a click inside the selection preserves it. The hit-tested link/table/task target is kept separately so commands act on the clicked cell rather than the selection start.

- New **按原边距居中** setting (`editor.center_layout`, default off): when word wrap is on, Source and Wysiwyg both center an 860 px writing column inside the same 28 px side margins; with word wrap off both editors use the full pane. The option is shared by both modes and persisted with the other editor settings.
- Wysiwyg local image blocks (P7 first stage): standalone `![alt](local.png)` paragraphs and image-only lines folded into an adjacent paragraph (for example a link line directly followed by `![alt](path)` without a blank line) now render as a read-only thumbnail at a fixed 180 px row height. Image rows use the editor background (no readonly tint or warning bar); clicking an image moves the caret onto the row and reveals its raw Markdown source, then the thumbnail returns when the caret leaves. Destinations are resolved relative to the Markdown file's directory through the new `app::image_service`; absolute local paths (forward or backslash, angle-bracket spaces and percent escapes) are also supported without a saved Markdown file, while `http(s)`/`data:`/`file:` schemes, UNC/device paths and percent-encoded variants are rejected. For Windows drive paths, the decoded destination is tried first and the raw source spelling is used as a fallback when CommonMark consumed a backslash (for example `\.hidden`). Markdown percent escapes are decoded, files are limited to 16 MB, and missing/undecodable/oversized images fall back to an alt + reason placeholder. The UI bridge caches decoded images per document (8 entries / 32 MB encoded / 32 MP decoded), clears the cache on tab switch or Save As, and leaves inline images as raw Markdown. Image rows stay read-only; Source editing and byte-for-byte Markdown round-trips are unchanged. See `doc/history/delivered.md#p7`.

- Wysiwyg GFM table rendering (W3): tables now render as a light grid with a transparent header, 30 px rows, a thin delimiter line, per-column left/center/right alignment, and inline bold/italic/strikethrough/code/link styling. The table chrome stays quiet until hovered: a 16 px strip appears along the table's right edge, spanning the full table height with a vertically centered **+** for adding a column (tooltip “在右侧新增列”); a 16 px strip appears below the table with a horizontally centered **+** for adding a row (tooltip “在下方新增行”). Edge **−** delete buttons are removed; row/column deletion is available from the `⋯` menu, the `Ctrl+Shift+Backspace` / `Ctrl+Shift+Delete` shortcuts, or a full-row/full-column box selection. The header row, delimiter row and last remaining column are protected. The add controls use a shared `HoverAction` edge component and dark `tooltip-background`/`tooltip-text` tokens. Additions and deletions are each one undoable controller transaction preserving quote/list prefixes, the delimiter alignment row, and untouched Markdown bytes. While word wrap is on, every overflowing table gets its own bottom horizontal scrollbar and offset: dragging the bar, a horizontal wheel or Shift+wheel pans only that table; the bridge preserves offsets across row-model rebuilds, reveals an off-screen caret in the active table, resets offsets on tab switches, and leaves ordinary wrapped prose without any document-level horizontal scroll. Turning word wrap off restores the editor-wide horizontal scroll. Table cells are directly editable in Wysiwyg: click a cell to place the caret, type/select/IME, use Tab/Shift+Tab between cells, Enter to move down and Up/Down across body rows. The active cell reveals raw Markdown markers; clicking painted text skips marker runs so `**bold**`, inline code and links stay intact. Typed/pasted `|` is escaped and newlines are flattened. Inline formatting, links, find/replace, undo and save use the existing controller history; Source still edits the raw Markdown. Table clicks no longer show the read-only placeholder badge/error strip. Pressing Enter at the end of an unparsed header row now inserts the GFM delimiter and an empty body row as one undoable edit, placing the caret in the first body cell; quote/list prefixes are preserved. See `doc/history/delivered.md#w3`.
- Wysiwyg table cells support rectangular marquee selection: drag across cells or Shift+click to extend, and every selected cell gets a full-cell highlight. `Delete`/`Backspace` clears a partial rectangle's cell contents, while a rectangle covering all columns of rows removes those rows, a rectangle covering all non-delimiter rows of columns removes those columns, and a rectangle covering the whole table removes the table block. Removing a selected header row promotes the next body row to header. These are one undoable controller transaction preserving pipes, padding, the alignment row, quote/list prefixes and unselected bytes. The delimiter row and the last remaining column cannot be removed structurally; a full-row/full-column selection there falls back to clearing contents. In a table cell, `Ctrl+A` selects the whole table (a second `Ctrl+A` falls back to document select-all); `Ctrl+X` copies first and then deletes. A normal text selection inside one cell keeps the existing partial highlight. Cross-cell typing/paste remains out of scope.
- Workspace folder sidebar (M10): **Folder**/`Primary+Shift+K` opens a local folder, the left pane lists directories and every visible file (regardless of extension) lazily, and clicking a file opens it as UTF-8 text in a tab (or activates the existing tab). The rows reuse the outline's 30 px height, chevron disclosure, folder/file glyphs and 12 px per-level indent; switching tabs reveals and expands the active file's ancestor folders, and the active row is a white raised card. Closing the folder keeps the last root behind a **Reopen** toolbar button that also survives a restart. Includes active-file highlight, manual refresh, close/hide, drag-to-resize, and session persistence for the root, last folder and sidebar visibility. Hidden entries and symlinks are skipped; no file watcher is added. See `doc/history/delivered.md#m10`.
- An overflowing document tab strip now scrolls horizontally with a plain vertical mouse wheel. Slint's Flickable only maps a vertical wheel to content-y, so the strip translates the rejected delta itself while horizontal wheels stay with Flickable and Shift+wheel takes the same horizontal path. Tab clicks, drag-reordering, close buttons and the active-tab keep-visible rule are unchanged.
- Wysiwyg task-list checkboxes are now clickable and toggle `[ ]` / `[x]` as one undoable controller transaction; only the first visual line of a task row owns the checkbox hit area.
- Wysiwyg copy/cut now returns the selected Markdown source as plain text instead of the painted text: syntax markers inside the selection are kept, and whole visible runs gain their adjacent marker runs (for example `**bold**`, `[link](url)`, heading/list prefixes). Partial selections keep the exact selected source bytes; Source mode still copies exact source. Read-only image/HTML placeholders keep their literal source text; rendered table selections still copy the source table bytes. The find bar continues to seed from painted visible text.
- Right-clicking inside a Wysiwyg selection opens a copy menu with **复制** and **以纯文本复制**. **复制** uses the Markdown source path with a copy icon; plain text uses the painted path (Markdown markers omitted; table rows become tab-separated cell text without the delimiter row; read-only placeholders keep their raw-source behavior), preserves the selection and caret, and returns focus to the hidden input. Clicking elsewhere or pressing Escape dismisses the menu. The popup height follows its layout's preferred height so the top and bottom padding match.
- Enter in a block quote continues the quote prefix (including nested `> > `); Enter again on the resulting empty quote line removes the prefix and exits the quote, and the find bar seeds its initial query from the same visible-text path.
- Wysiwyg strikethrough runs now paint a 1 px line over the styled span (Slint `Text` has no strikethrough property); the line is centered on the cap body using the ascent/cap-height measured from Slint's own text layout, so mixed `abcABC中文` runs line up and a fallback font with taller metrics no longer leaves the line above the text. Italic runs keep `font-italic` and use a muted tint when the fallback CJK font has no italic face.
- YAML front matter and reference/footnote definition lines are shown as visible read-only placeholders instead of hiding unmatched markers; inline `[^1]` footnote references stay visible.
- Ordered-list Enter inserts the next number and renumbers following sibling items as one undoable edit. Structural edits elsewhere (deleting/pasting an item, line joins, formatting/indent operations) also renumber the affected same-level run, or reset it to 1 after deleting the first item; nested levels, quote prefixes and `.`/`)` delimiters stay independent, code blocks and read-only placeholders are ignored, and the renumbering is part of the same undo transaction. Enter on an empty list item removes its marker and exits the list while preserving a quote prefix.
- A dismissible warning when the configured editor font is proportional. Hidden `Text` probes now measure a narrow `i` run alongside space/`M`, and `FontMetrics::looks_monospace()` compares them with the ASCII cell; Source mode remains usable with a proportional font.
- Wysiwyg soft wrapping driven by the editor viewport width and the `editor.word_wrap` setting. Each source row becomes one or more visual lines; caret/selection/hit-test/IME geometry stays byte-exact and Up/Down move across visual lines while Home/End stay on the logical source line.
- Resize rewrap without re-parsing Markdown (100 ms debounce); the parsed document is not rebuilt when the window or outline width changes. The viewport top is re-anchored to its source line after the model reset, so a mouse-wheel or session scroll position does not jump back to the caret/top (extreme cases may drift by up to one visual line).
- Versioned `config.json` settings with atomic writes, corrupt/future-version fallback, invalid-value clamping and user-visible warnings.
- Minimal settings dialog (`Primary+,` or the toolbar **设置** button): light/dark/system theme, editor font family/size (10–32), word wrap for Source and Wysiwyg, session restore and crash-recovery toggles.
- Light and dark semantic palettes; `system` follows the Slint platform colour scheme. Theme switching never edits the document or marks it dirty.
- `tests/m9_settings.rs`, `tests/m9_theme.rs`, `tests/m9_reliability.rs` and `tests/m9_performance.rs`.
- Panic log (`panic.log`) in the platform data directory; it records the panic location/message only and never document text.
- Static WCAG AA contrast checks for the light/dark palettes.

#### Changed

- Wysiwyg and Source now use a full-width writing pane with a fixed 28 px side margin in both word-wrap modes; the body-text left edge is exactly 28 px from the pane, and neither editor switches to a centered 860 px column.
- Default editor typography is now Maple Mono Normal NL NF CN 16 px (previously Cascadia Mono 14 px). The Wysiwyg layout baseline stays at 14 px (`DESIGN_FONT_SIZE`), so changing the default setting does not rescale row, indent or caret geometry; existing `config.json` values are still honored.
- The activity rail now separates **Open Folder** from **File Structure**: the former always opens the system folder picker, while the latter only toggles the file sidebar and stays disabled until a folder is open. This removes the previous combined button that opened a folder when none was open and toggled the sidebar otherwise.
- Wysiwyg table header cells now use the body text weight instead of a forced 600 weight. Explicit Markdown bold inside a header cell stays bold; the header is still distinguished by the top border and the delimiter line. This keeps the table header font consistent with ordinary table text.
- The application shell now follows an Obsidian-inspired layout: a persistent activity rail, quieter document tabs, a breadcrumb/action row, a contextual formatting bar hidden by default, an overflow menu for secondary commands and recent files, and a writing pane with fixed 28 px side margins for both Wysiwyg and Source. The light/dark palettes were retuned (white canvas, low-contrast grey chrome, violet accent); a `shadow` token drives the new neutral white raised cards for active tabs, sidebar rows, rail buttons and format toggles, replacing the earlier purple fills. The folder sidebar uses chevron/folder/file glyphs and white raised cards; non-interactive logo/footer pills, the duplicate folder new-file action and the sidebar quick-search row were removed, and header icons/titles now share the tree's icon columns. The rail find button toggles the find bar open/closed. Tab labels render dirtiness as a separate dot; the `* ` marker stays in the window title only.
- Wysiwyg task checkboxes now use a 14 px rounded box with a vector check mark, accent hover fill/border and a pointer cursor over the box. The painting and pointer hit test share the bridge-provided `task-x` origin and the UI `task-box-size`, so the larger target cannot drift from the glyph.

- Wysiwyg plain-text typing/deletion now updates only the edited row and notifies the affected Slint rows. It no longer reparses Markdown, rebuilds the whole `WysiwygLayout`, or resets the `ListView` model on every keystroke. Structural edits (newlines, marker characters, multiline selections, formatting commands, undo/redo) keep the full-rebuild path. Release benchmark: 1 MB incremental layout p95 0.08 ms (was ~44 ms full rebuild); 10 MB incremental layout p95 1.9–3.7 ms. Remaining structural/meta/rewrap/ recovery bottlenecks are recorded in `doc/performance-bottlenecks.md`.
- `Document::replace_range` updates the cached line index and Unicode char count incrementally; the status bar no longer rescans the whole document per keystroke. Formatting/link commands reuse the layout's cached read-only ranges instead of building a second full layout, and the tab model is only reset when its visible title/dirty/active state changes.
- Wysiwyg rows use a lazy Slint `Model`; only visible rows are materialized.
- `WysiwygLayout` collects lightweight block/inline spans, releases the parsed Markdown document before building rows, and stores exact-size span slices. On Windows, a 10 MB document's working-set peak dropped from ~414 MB to ~265 MB (release, measured by `tests/m9_performance.rs`).
- `StyledRun` link destinations are shared (`Arc<str>`); recent-file limits are configurable (`recent.max`, 1–50).
- `AppButton` participates in Tab focus navigation for keyboard access.
- `Primary+,` opens settings in both Wysiwyg and Source modes.

#### Fixed

- Wysiwyg inline formatting now treats a selection as one complete unit when it includes Markdown markers. Boundaries that cut an emphasis marker group (or leave only one side of an existing pair inside the selection) expand to the complete run before the new markers are added; this prevents malformed output such as `**~~bold** and *italic*~~`. When the selected text already contains markers for the target style, those inner markers are normalized first so strikethrough/italic/bold produce one outer pair (`~~a~~ ~~b~~` → `~~a b~~`) while preserving other styles. A selection that begins at or inside a block prefix (`# `, `- `, `> `, task marker) now includes that prefix in the inline markers (`# 标题` → `~~# 标题~~`); selecting only content still leaves the prefix outside. A selection strictly inside a longer styled run keeps its precise range and still nests (`**hello *world***`).

- Task-list checkboxes now stay inside the rich-text surface. Source rows are literal Markdown again (a `- [ ]` line no longer paints or hit-tests a checkbox there), and only parsed list rows can expose the checkbox, so literal `- [ ]` text inside fenced code or raw HTML stays plain. The painted box and its click target share one bridge-provided `task-x` origin; the old hit box sat to the right of the visible checkbox. Toggling a checkbox keeps the caret and viewport where they were instead of running the typing path's caret-visibility scroll, so clicking a task after scrolling no longer jumps the page back to an off-screen caret. `- []` without the inner space remains literal GFM list text rather than a checkbox.

- Wysiwyg soft wrap now follows the currently visible Markdown markers. Inactive rows treat hidden markers as zero-width, so the first paragraph of `kitchen-sink.md` renders on one line instead of wrapping early because of the hidden link destination. The caret row counts the markers it reveals; a visible link label stays atomic and its destination may break at any grapheme at the viewport edge. Moving into or out of a link/inline style therefore reflows only the affected source rows, while plain-text rows keep their wrap points. Source mode is unchanged. This supersedes the fixed raw-column wrap behavior and intentionally changes W2-AC4.

- Wysiwyg soft wrap now applies local CJK 避头尾: closing punctuation (`。，、；：？！）》」』】”’…—`) never starts a visual line, opening punctuation (`（《「『【“‘`) never ends one, and a closing mark that cannot fit is hung on the previous line instead of starting the next. Break candidates are recorded before the overflow check so a closing mark can be followed by the break, while ASCII punctuation and Markdown marker wrapping keep the existing word-boundary behavior. Full UAX #14 is recorded as a deferred option in ADR-0007.

- “以纯文本复制” now produces rendered table cell text instead of the raw Markdown table source: rows become tab-separated cell text, the delimiter row is omitted, inline markers are stripped, and selecting a whole table via `Ctrl+A` no longer yields a truncated source slice. **复制** still uses the exact Markdown source path, and read-only placeholders remain raw source.

- Wysiwyg document-wide selection now paints every table cell it covers. `Ctrl+A` from outside a table, and the second `Ctrl+A` inside a table that falls back to document select-all, previously left the table without a visible selection. A selection that crosses a table boundary now highlights fully covered cells as whole-cell selections, while a same-cell text selection keeps its partial highlight.

- The Wysiwyg IME candidate/preedit anchor now follows the painted caret on lower lines. `ListView` places rows at their real heights while `caret-y` used its average-height scroll space, so headings, tables and images made the hidden `TextInput` drift by the accumulated height difference (about 60-107 px on the kitchen-sink fixture). The caret row now reports its real viewport y into `caret-viewport-y`, the hidden input binds to it, and a scroll/layout move re-sends the IME cursor area because Slint only updates it on text/caret changes. A fresh caret row seeds its within-row offset. Trace with `CHAINNOTE_IME_ANCHOR_TRACE=1`.
- Wysiwyg lines no longer shift vertically when Latin letters are appended to or removed from an all-CJK line. Slint's line box ascent followed the font-run composition: an all-CJK line used the CJK fallback metrics, while adding an ASCII glyph switched to another ascent, moving the whole line by ~1 px for fonts without CJK coverage (reproduced with JetBrains Mono 16 px). Every rendered span and both IME preedit texts now carry an invisible zero-width sentinel (`U+200B`) so each `Text` element always includes the primary font run; the zero advance leaves caret/selection geometry, copied text and the preedit box width unchanged. One-time uniform baseline adjustment only.
- Wysiwyg IME compositions started over selected text now replace that selection from the first preedit update instead of drawing the pinyin after it. The bridge hides the selected text while composing, anchors the preedit and candidate window at the selection start, restores the selection when the composition is cancelled, and applies the commit as one selection replacement whose undo restores the original selection. Table-cell selections use the same path, and platforms that commit without a trailing empty-preedit update are handled by the pending-selection branch.
- IME commits over selected text no longer drop characters that also occur in the selection. Selecting `间` and committing `时间` now inserts `时间` instead of only `时`: the bridge extracts the commit from the unchanged prefix/suffix around the replaced selection, while the previous minimal diff treated the shared trailing `间` as context and removed it with the selection.
- Multi-line selections now prefill the single-line find field with `↵` line break markers instead of raw newlines that the widget cannot lay out. The controller receives the markers decoded back to literal `\n`, so the prefilled query still matches the selected multi-line source text.
- The find/replace bar now closes with `Esc` from the Wysiwyg editor as well as from the source editor, the find input and the replace input. The shared Escape check keeps every editor focus owner on the same close-only-when-open rule.
- Wysiwyg quote rows now follow the `>` markers actually present on each source line. A column-zero line directly after a quote (no blank line) is still a CommonMark lazy continuation, but it no longer renders with quote bars, tint or indentation; nested quote continuations show only the levels explicitly marked on that line. Marked quote/code lines keep their existing depth.
- Wysiwyg links now reveal the complete `[text](url)` source when the caret is anywhere inside the link, including mixed-style link text such as `[**bold** text](url)` where only the marker pair adjacent to the clicked run used to appear. Interior emphasis/code markers and the `](url)` tail are revealed together, while the structural block prefix (`- `, `> `, `# `) stays separate; reference links and autolinks follow the same rule. Link syntax is tracked separately from opener whitelisting, so relative destinations (`./picture.jpg`), unsafe schemes and other rejected destinations also reveal their complete source and keep the link accent color (never plain-text styling), while Ctrl+click still refuses to open them.
- Wysiwyg now renders a source line whose entire content is one image (`![alt](url)`) as the same read-only image placeholder as a standalone image paragraph, even when CommonMark folds it into a multi-line paragraph (for example a link line directly followed by an image without a blank line). List/task items whose only content is an image use the same placeholder; lines that mix an image with text keep the existing inline raw-Markdown display.

- Clicking any visual line of a soft-wrapped list item now activates the same prefix layout for the whole item: the first line shows its inline `- ` / `> ` prefix, continuation lines start after it and stay aligned with the first line's text, and every visual line of the item indents together. Row updates refresh all visual lines of the old and new prefixed source rows, so the previous item cannot keep a stale indent. Up/Down across visual lines compensates for the line-start delta.
- Wysiwyg block prefixes no longer absorb an adjacent inline emphasis marker. On `- *foo* bar` the list prefix and the opening `*` used to merge into one marker span, so placing the caret in the plain ` bar` revealed both `- ` and `*`. Marker spans are now split at the structural prefix boundary (`- `, `- [ ] `, nested lists/quotes and headings), and the always-visible block prefix stays separate from caret-local inline markers. Task rows also keep their checkbox when the caret enters an adjacent italic/bold run instead of exposing the raw `- [ ] ` prefix. Covers emphasis, bold, nested lists and headings in lists.
- Wysiwyg click positioning now snaps to the nearest grapheme boundary: clicking the left half of a character places the caret before it, and clicking the right half places it after it. The shared hit test covers ASCII, CJK, combining marks, emoji clusters, hidden Markdown markers and table cells. Previously a click inside a glyph always snapped to its left edge unless it landed within 0.01 columns of the right edge.
- Wysiwyg list indentation now requires a list marker or source indentation on the line. A column-zero line that CommonMark folds into the previous item as a lazy continuation (for example text typed after exiting a list, or a line whose `- ` prefix was deleted) renders at the plain paragraph column instead of aligning with the item text. Nested lists and indented quote/code children keep their full per-level list depth.
- Block left edges now follow the reference layout: body/heading text, code block backgrounds, quote bars/tints and read-only stripes start on the writing column's text edge (`PADDING_X`); table header lines start on their table's left edge. Code text keeps a 16 px card inset (`CODE_INDENT`), quote text steps in by 16 px (`QUOTE_INDENT`), and list bullets/text use a 30 px list indent, matching the reference's X / X / X+~16 / X+~13 / X+~30 relationship.
- Markdown block prefixes now follow the reference's live-preview behavior. Inactive rows hide heading/list/quote markers and use the rich-text indent; the row holding the caret renders the literal `#…`, `- `/`1. ` or `> ` prefix inline on the plain-text column (`PADDING_X`), and the following text uses the original source cells, matching Source-mode indentation. Heading text shifts right; list/quote text returns to the source indent (possibly left of the rich inactive indent). Only the active row changes; clicking any visual line reveals its prefix on the plain-text column, wrapped continuation lines start after it, and the whole item indents as one block. Non-active rows and the wrap points stay unchanged. Quote bars and list bullets/checkboxes hide while their literal prefix is visible; code fences, rules and read-only placeholders keep their literal source in the flow. Added core layout, UI bridge and round-trip tests for the inline prefix, block left edges, nested quotes and list markers.
- Native open/save dialogs now use the main window as their owner and a shared gate allows only one dialog at a time. Previously, clicking **Open Folder** again while the folder picker was open could stack another dialog behind the main window, making the application look frozen.
- Button and table-edge tooltips are now drawn by one window-level surface instead of Slint's cursor-anchored `Tooltip`: the activity-rail buttons open their tooltip to the right, toolbar/dialog buttons below, table add-column strips to the left and add-row strips above the pointer. Tooltips therefore no longer sit under the mouse cursor, and long text wraps and is clamped inside the window instead of being clipped at the right/bottom edge. The shared `AppButton`/`IconButton`/`HoverAction` components use the same 500 ms delay and styling.
- Tab cards no longer show a redundant title tooltip; the title is already visible on the tab, and the old tooltip could be covered by the pointer.
- Table add-row/add-column strips now clear their hover state as soon as the strip is clicked. Previously the old strip could remain visible over the rebuilt table until the pointer was moved back onto the new button and away again, because Slint had not emitted another hover-exit event.
- A line that only starts with `|` no longer becomes a read-only table placeholder. Wysiwyg now treats incomplete pipes (for example the first `|` typed into a blank line, or a lone pipe after a table) as ordinary editable prose; only a table that the Markdown parser actually completed gets table rows, grid rendering and read-only table chrome. Appending plain text to such a line also stays on the incremental layout path.
- The overflow menu is now anchored under the top-right `⋯` button regardless of outline visibility. It previously subtracted the outline width and opened over the middle of the editor when the outline was visible; it now behaves as a normal right-aligned dropdown and overlays the outline pane without moving it.
- The find/replace panel is now confined to the center editor region instead of being a full-width row in the root layout. Opening or closing find, or switching it to replace mode, only resizes the text viewport; the activity rail, folder tree, outline and their drag handles keep their exact position. Below a 620 px center width the search actions wrap onto a second compact row (replace mode uses three rows), so controls are not clipped or overlaid on a sidebar at 800 px.
- The Wysiwyg and Source vertical scrollbars now sit at the editor pane's right edge next to the outline instead of at the centered document column. The stock ScrollView/ListView vertical bars are hidden and replaced by the draggable `AppScrollBar` overlay (track click, thumb drag, wheel and keyboard scrolling stay in sync; the bar hides when content fits).
- Tab switches, new tabs and tab close/open now preserve the current folder sidebar and outline visibility. Per-tab session snapshots are still kept for startup compatibility, but they no longer flip the window-level rail buttons or close a sidebar when switching to a tab that was saved with it hidden.
- Fixed-size icons and labels in the breadcrumb row, folder/outline headers, formatting bar, find bar, status bar and menu items now share a centered cross-axis baseline instead of top-aligning against taller text rows. Header icons also share the folder-tree chevron/title columns, and the tab `+` button is centered against the tab cards.
- The tab strip now reserves a dedicated 18 px band below its 32 px cards for the Slint horizontal scrollbar. Previously the overlay bar covered the lower part of tab cards, so bottom-area clicks could grab the scrollbar instead of the tab/close button, and tab content looked vertically clipped when many documents were open. The strip is 50 px tall and all children top-align. The first layout pass no longer treats a zero tab viewport as 1 px, and `tabs-visible-width` changes re-scroll to the active tab, so the first active tab is not hidden immediately after opening multiple files.
- Wysiwyg list/quote Enter, Backspace prefix removal and block-style commands now ignore fenced/indented code rows instead of rewriting code literals; block commands show a short error instead of changing the code.
- Wysiwyg Find/Replace current and replace-all now run through the ordered-list renumbering path, including one undo step; a replacement that is cancelled by the automatic first-item sequence is no longer recorded as a no-op edit.
- Deep list -> quote -> list prefixes (`- > - item`, `1. > 2. item`) now keep the complete prefix chain on Enter, and nested ordered siblings renumber after the insertion.
- Block quotes with up to three leading spaces now use the same visual kind, marker visibility, Enter/exit and list-renumbering rules as unindented quotes; four-space indentation remains an indented code block. Quotes nested inside list items render their bar/indent (keeping the list bullet) and Enter continues the inner quote prefix.
- Quote markers now follow the normal caret-near rule instead of staying visible on every active quote row. With the caret in the content the prefix is hidden, so the text does not shift and only the decorative bar is painted; when the caret reaches the prefix (or the line is an empty quote) the `>` markers replace the bar instead of duplicating it. Quote bars are generated per nesting level, including three or more levels.
- Ordered-list renumbering now follows CommonMark lazy continuation lines when scanning a run, and deleting the first item resets the remaining sequence to `1.`, `2.`, ... (a blank line or paragraph between separate lists still stops the scan).
- Wysiwyg block quotes now recover quote depth from the source line prefix even when the parsed child block starts after `>`. Simple/nested quotes render their bar and indentation, quote headings/lists/code keep their nested visual kind, single-item lists get a bullet/indent, and an empty quote line reveals the `>` marker instead of looking blank. The child-span/context issue also affected quote continuation introduced above.
- Modifier and named keys are no longer inserted as text when a Wysiwyg selection is active. Slint reports Shift/ShiftR/CapsLock as control characters and function keys as private-use key codes; the fallback replaced the selection with `U+0010` (a tofu box) when Shift was tapped. Only committed text now replaces a selection.
- Plain Left/Right now collapse a Wysiwyg selection to its edges: Left moves to the first selected character and Right to the right of the last one, whether the mouse or Shift+arrow created the selection. Previously the arrow moved one character from the focus end, so both selection directions collapsed differently.
- Wysiwyg mouse selections now highlight every source row they cover. The selection segment builder compared global document offsets with row-local visual-line bounds, so only the first row of a cross-line selection (and a single later row) received a highlight. Bounds are converted to row-local once, with regression tests for cross-row, later-row and wrapped selections.
- Wysiwyg font metrics are measured from the configured font instead of a fixed monospace cell: ASCII/space/CJK/emoji/ZWJ/flag/VS16 advances come from hidden Slint `Text` probes, span widths use Slint's ceiling rule, and the `/28` space fudge is removed. This fixes multi-pixel caret/selection drift on emoji/ZWJ and CJK lines.
- Wysiwyg row text is top-aligned with a fixed `font-size * 0.15` offset instead of vertical centering. Slint's centered line box followed the CJK fallback ascent, so adding Chinese to a pure-English line moved it down 1 px and deleting the Chinese moved it back. Default Cascadia Mono is stable at 14/20/28 px; fonts with larger fallback metric differences (for example Consolas mixed CJK) may still shift and remain part of roadmap P5.
- Wysiwyg edits no longer reset the viewport top: every edit rebuild captures the top pixel, restores it after the lazy row model reset, and runs the caret visibility pass again after Slint recomputes `content-height`. This removes the visible line jump when a wrapped CJK line grows/shrinks under the caret.
- The hidden IME input is only re-focused when it lost focus, so a commit or Backspace no longer resets the active composition context on every edit.
- Wysiwyg span and preedit `Text` elements use the row height as their layout box, keeping mixed CJK/Latin span baselines stable across commits/deletes.
- Removed the remaining production `expect` calls in Wysiwyg marker handling.
- Typing a space at the end of a Wysiwyg table cell no longer hides the caret or swallows the next keystroke. The parser trims trailing cell padding, so the caret used to fall outside the cell content: the caret geometry disappeared and the next edit was rejected as table chrome. Padding now belongs to the cell for caret/edit geometry (the caret visibly advances over each typed space, Backspace removes the typed space, Tab still moves one cell, paste lands at the caret), while the hidden IME input keeps only the spaces typed after the content — not the table's original padding — so the next character turns the space into normal cell text.
- Settings/recovery/session failures degrade to defaults or a warning instead of blocking startup.

#### Removed

- The M5 split Markdown preview panel, `PreviewRow` UI model, `preview_model` bridge, preview timers/search auto-hide, controller preview cache and session `preview_*` fields. The `core::markdown` parser/model remains shared with WYSIWYG and document statistics; link confirmation tests moved to `tests/link_confirmation.rs`. Old session JSON preview fields are ignored.

#### Known limitations

- The folder sidebar has no file watcher; refresh manually after external changes. It lists all visible regular files, skips dotfiles and symlinks, caps one directory at 2000 entries, and does not persist non-UTF-8 root paths in the session. Binary files are listed but fail with an encoding error if clicked; use Source mode only for UTF-8 text.
- Soft wrap boundaries use measured glyph-class advances (ASCII/space/CJK/ emoji/ZWJ/flag/VS16); arbitrary ZWJ variants, non-monospace fonts and bold/italic runs still use representative widths. CJK punctuation now uses a local 避头尾 table rather than full UAX #14; full UAX #14 would add breaks in URLs/ASCII symbols/Markdown markers and is deferred (see ADR-0007 section 3).
- Font-family alignment is calibrated for monospace fonts. A proportional font shows a dismissible warning and remains approximate in Wysiwyg; Source mode is still usable. Full proportional-font layout is tracked as roadmap P5 (unscheduled). CJK/emoji widths are measured (see W2 evidence).
- CJK fallback glyphs can show 1–3 px visible ink-height differences at the same style and font size (notably the default 16 px) because the femtovg renderer enables font hinting and rounds glyph y positions (for example `没` can be shorter than `有`, and `做` can sit one pixel higher). Advances and line boxes remain uniform, so caret/selection geometry is unaffected. Not fixed; see W2 evidence 7.5. Candidate fixes are an unhinted/software renderer, a patched femtovg backend, or a CJK monospace font; tracked under roadmap P5 (unscheduled).
- CJK text has no separate italic face; Wysiwyg keeps `font-italic` for Latin and uses a muted tint as the visible fallback for CJK. True CJK/no-italic oblique is tracked as roadmap P6 (unscheduled) and must preserve advances, baseline, caret/selection and IME geometry.
- Inline images still display raw Markdown, standalone image blocks remain read-only placeholders, and local image display is tracked as roadmap P7 (unscheduled). HTML entities are not decoded.
- Packaging, signing, three-platform clean-environment acceptance and the Slint licence/third-party notice decision remain release follow-ups.
