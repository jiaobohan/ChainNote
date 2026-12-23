# ChainNote 路标总表

> 状态：以第 1 节状态表和第 7 节当前状态为准。更新日期：2026-12-23

本文件只负责“顺序、依赖、发布切片和状态”。路标文档见 `milestones/`，2026-12-07 前已交付的早期路标索引见 `history/delivered.md`。

## 1. 路标总表

| ID | 路标 | 可独立验证的结果 | 依赖 | 版本 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M0 | [项目基线与可运行窗口](history/delivered.md#m0) | `cargo run` 打开 Slint 窗口；fmt/clippy/test/release 门禁通过（双平台构建暂缓至 M9 前） | 无 | v1.0 | 已完成 |
| M1 | [文档核心与文件读写](history/delivered.md#m1) | 无 UI 的文档模型与文件服务；编码/换行/原子保存测试通过（本机；双平台运行暂缓） | M0 | v1.0 | 已完成 |
| M2 | [渲染技术验证与架构决策](history/delivered.md#m2) | 当前平台源码编辑与 Markdown 预览原型；两份 ADR 被接受 | M0 | v1.0 决策门 | 已完成 |
| M3 | [单文档编辑器外壳](history/delivered.md#m3) | 可打开、编辑、保存、关闭保护的单文档应用 | M1, M2 | v1.0 | 已完成 |
| M4 | [编辑命令层](history/delivered.md#m4) | 撤销/重做、查找/替换；核心与控制器测试通过 | M1, M3 | v1.0 | 已完成 |
| M5 | [Markdown 解析与实时预览](history/delivered.md#m5) | CommonMark/GFM 子集解析；分栏预览面板 2026-11-07 移除，解析模型保留 | M2, M3 | v1.0 | 已完成（面板已移除） |
| M5.5 | [WYSIWYG 架构与可行性](history/delivered.md#m55) | 自定义富文本架构 + Windows 编辑原型；验证 IME/选择/撤销/往返 | M5 | v1.0 决策门 | 已完成 |
| W1 | [WYSIWYG MVP](history/delivered.md#w1) | 自定义富文本编辑、每页 Wysiwyg/Source 切换、Markdown 往返 | M5.5 | v1.0 | 已完成 |
| W2 | [Wysiwyg 软换行](history/delivered.md#w2) | 按视口宽度软换行；光标/选区/IME/大纲仍字节精确；可关闭回单行横向滚动 | W1, M9 设置/宽度 | v1.0 | 已完成（2026-11-26） |
| W3 | [Wysiwyg 表格渲染](history/delivered.md#w3) | GFM 浅灰网格；单元格内联编辑/光标/选区/IME；表格右侧/下方各一条 16 px 操作条带与居中 `+`；删除通过菜单/快捷键/框选；框选清空/整行或整列结构删除/表头提升/整表删除/Ctrl+A 单元格→整表→全文逐级选择 | W1, W2 | v1.0 | 已完成（2026-11-22） |
| W4 | [只读预览](history/delivered.md#w4) | 每标签只读按钮；Wysiwyg 隐藏全部普通行标记、点击不显示原文；图片/表格保持渲染；编辑与撤销/重做被拒绝 | W1, W3, S1 | v1.0 | 已完成（2026-11-22） |
| W5 | [脚注、HTML 文本化与引用定义行](milestones/W5-footnotes-html-text.md) | 脚注原地定义、前缀与正文可编辑、引用上标编号（光标行显源码）与定义双向跳转；引用定义行按模型显示；HTML 作为可编辑纯文本（不渲染/不执行/不加载资源） | W1, W2, W3 | v1.0 | 已完成（2026-12-16；2026-12-09 立项，ADR-0018；W5.1–W5.5 与 W5-AC1–W5-AC12 通过） |
| S1 | [Source 模式虚拟化](history/delivered.md#s1) | Source 复用 Wysiwyg 的 `ListView`/lazy 行模型；移除 500 行窗口与提示；全文选择/复制、软换行、查找/撤销/模式切换 | W1, W2, W3 | v1.0 | 已完成（2026-11-22） |
| M6 | [Markdown 源码语法高亮](history/delivered.md#m6) | 增量高亮（已取消，保留 G5 记录） | M2, M3, M5 | 已取消 | 已取消 |
| M7 | [导航与写作辅助](history/delivered.md#m7) | 大纲跳转、格式化快捷键、字数统计（按 WYSIWYG 模型） | W1 | v1.0 | 已完成 |
| M8 | [多标签与会话恢复](history/delivered.md#m8) | 多标签、最近文件、会话/崩溃恢复 | M4, M7 | v1.0 | 已完成 |
| M8.5 | [UI 打磨与鼠标光标](history/delivered.md#m85) | 设计 token、统一组件状态、光标语义、缩放视觉基线 | M8 | v1.0 | 已完成 |
| M8.6 | [标签页关闭右键菜单](history/delivered.md#m86) | 标签页右键关闭/关闭其他/左侧/右侧/全部、重命名与锁定/解锁（溢出常驻）；批量未保存保护；关闭全部保留窗口 | M8 | v1.0 | 已完成（2026-11-22；重命名与锁定为 follow-up） |
| M9 | [性能、可靠性与发布](milestones/M9-release-hardening.md) | 设置/主题/性能/可靠性/文档与打包脚本；正式支持 Windows 11 amd64 与 Debian 13 amd64；tag CI 完成双平台门禁、便携包打包、校验和与 GitHub Release 发布（版本与发布历史见 `Cargo.toml`、`CHANGELOG.md`） | M8.5, W2, S1 | v1.0 | 已完成（2026-12-18） |
| M10 | [文件夹侧边栏](history/delivered.md#m10) | 打开本地文件夹；左侧懒加载树展示所有可见文件；点击文件打开；Reopen 恢复上次文件夹；会话恢复 | M8, M8.5 | v1.0 | 已完成（2026-11-22） |
| M10.5 | [文件夹右键菜单与文件操作](history/delivered.md#m105) | 文件树右键菜单；打开/定位/复制；新建/重命名/回收站删除；标签路径同步 | M10 | v1.0 | 已完成（2026-11-22） |
| M10.6 | [文件夹拖拽移动](history/delivered.md#m106) | 拖动文件/文件夹到目录；先确认后移动；标签/最近文件/展开状态同步 | M10.5 | v1.0 | 已完成（2026-11-22） |
| M10.7 | [文件夹文档与子节点面板](history/delivered.md#m107) | 文件夹作为隐藏同名笔记文档（`.<folder-name>.md`）；直接子节点右侧栏只读面板（与大纲共用，仅一个时占满整栏）及同行前 50 字预览、可拖动居中分割线、无子节点空状态；树形/文档节点设置；空白笔记保存不落盘并自动删除；节点标题隐藏小写笔记后缀（ADR-0011、ADR-0012） | M10.6 | v1.0 | 已完成（2026-11-22） |
| M10.8 | [外部修改检测与保存保护](history/delivered.md#m108) | 切换/点击标签和打开已打开路径时检测外部修改；干净文档自动重载；脏文档重载/保留；保存前检查并提供覆盖/另存为/取消；关闭保存复用同一保护 | M8, M10.7 | v1.0 | 已完成（2026-11-22） |
| M10.9 | [文件节点与子节点创建](history/delivered.md#m109) | 文件首次创建子节点时提升为文件夹节点（`foo.md` → `foo/.foo.md` + `foo/bar.md`）；文件/文件夹及空白区共用节点右键菜单，支持新建同级节点；附件保持叶子（ADR-0013） | M10.7 | v1.0 | 已完成（2026-11-22） |
| P4 | [代码文件源码模式语法高亮（VS Code 默认基础高亮扩展）](milestones/P4-code-syntax-highlighting.md) | 基础五类行内高亮已交付（ADR-0030，2026-12-20）；VS Code 默认基础高亮扩展已交付（ADR-0031，2026-12-20）：声明式规则/跨行状态、更细 scope 类别（类型/类、函数、方法、属性、字段、装饰器/属性/注解、运算符/标点、SQL/CSS 等）与 40 个明暗主题 token，保持 Markdown/Wysiwyg/Untitled 边界、只读约束与 10 MB 性能预算 | W1, S1, P9, P14 | 后续版本 | 已完成（2026-12-20；基础行内高亮与 VS Code 默认基础高亮扩展） |
| P23 | [图片插入入口与位图剪贴板](milestones/P23-image-insert.md) | 右键“插入 → 图片…”多选本地图片复用统一 `assets/` 写入管线；未保存文档先走另存为再继续插入；`Ctrl+V` 识别截图/位图剪贴板并编码 PNG 写入 `assets/`，按图片文件 → 位图 → 文本优先；只读块与表格单元格拒绝；不包含拖放与可配置资产目录 | P7, P11, P22 | 后续版本 | 已完成（2026-12-23） |
| P24 | [选区显示 Markdown 标记](milestones/P24-selection-markers.md) | 非空选区覆盖的 Markdown 元素显示完整语法（块前缀、成对行内标记、链接/图片源码、脚注/引用定义前缀），未接触元素保持隐藏；只读预览与 Source 不变；布局仅重排受影响行并走增量行通知，文档/历史/剪贴板不变 | W1, W2, W4 | 后续版本 | 已完成（2026-12-23） |

> M6 源码高亮已取消；P4 基础行内语法高亮（ADR-0030）与 VS Code 默认基础高亮扩展（ADR-0031）均已完成（2026-12-20）；支持矩阵见 `doc/README.md` 3.5，门禁与性能口径见 `doc/verification.md`，CI 工作流见 `.github/workflows/`。验收项由自动化测试、质量门禁与性能命令覆盖；内存目标与基线以 `doc/verification.md` 7.1/7.2 为准。各阶段历史实现与验证见 `doc/history/delivered.md`、`doc/decisions/`、`doc/evidence/` 与 Git 历史。

## 2. 依赖关系

依赖关系以第 1 节状态表的“依赖”列为准（本文件不再维护单独的依赖图）。关键路径：`M0 → (M1 ∥ M2) → M3 → M5 → M5.5 → W1 → M7 → M8 → M8.5 → W2 → W3 → S1 → W5 → M9`；M10 系列在 M8 之后可并行，不阻塞 M9；M6 已取消。

## 3. 发布切片

v1.0 是首个发布切片：M0–M10.9 的全部能力并入 v1.0（2026-11-27 收敛，见第 6 节变更记录）。功能与操作细节见 `doc/user-guide.md`，已知限制见 `doc/known-limitations.md`，逐版本条目见 `CHANGELOG.md`；里程碑状态与交付结果以第 1 节为准，未排期候选见第 8 节。

## 4. 决策门

| 决策门 | 位置 | 必须回答的问题 | 未通过时 |
| --- | --- | --- | --- |
| G1 源码编辑器方案 | M2 | 用 Slint `TextEdit` 还是自定义编辑器？能否支持光标/选择/IME/滚动/高亮？ | 先交付无高亮的 MVP，WYSIWYG M5.5 前重新评估 |
| G2 Markdown 预览方案 | M2 | 原生富文本、逐行布局、位图渲染还是 WebView？质量/成本如何？ | 降级为块级样式或调整 v1.0 范围，需明确记录 |
| G3 保存策略 | M1 | Windows 11 与 Debian 13（Unix）上如何原子替换？失败时原文件是否完好？ | 采用保守备份/替换方案，不允许直接截断写 |
| G4 Markdown 子集 | M5 | 哪些语法进 v1.0？HTML/图片/链接如何处理？ | 收窄子集，非目标写入文档 |
| G5 高亮可行性 | M6（已取消） | 高亮是否破坏 IME/选择/撤销/性能？ | M6 已取消（ADR-0005）；验证记录保留，源码高亮降为 P4 实验 |
| G6 发布平台 | M9 | Windows 11 amd64 / Debian 13 amd64 发布包格式、签名、文件关联范围 | 双平台便携包先行；安装包/签名可延后但需记录。2026-11-15 按 ADR-0009、2026-11-30 按 ADR-0017 收敛为 GPL-3.0-only + Windows 11 amd64/Debian 13 amd64 便携包 |

## 5. 执行顺序

M0–M10.9、P1/P2、P7（含刷新与行内图片）、P11–P13（含 P21 移动还原）、W5、P8（P8.1–P8.4）、P14、P15（非 UTF-8 文本只读显示）、P16（非 UTF-8 文本手动切换显示编码）、P17–P20（文件结构剪贴板、系统剪贴板互通与快捷键）、P22（工具栏刷新当前文档）、P23（图片插入入口与位图剪贴板，阶段 1–2）与 P24（选区显示 Markdown 标记）均已完成，历史分步任务可从 Git 历史取回；原 P8.0 已由 P14 交付。验收项由自动化测试、质量门禁与性能命令覆盖；M9 已完成（2026-12-18），v1.0 已发布，版本、发布说明与实际发布产物分别以 `Cargo.toml`、`CHANGELOG.md` 与 GitHub Releases 为准。发布步骤如下，供后续版本复用：

1. 在 `CHANGELOG.md` 的 `## [Unreleased]` 小节写入本次发布说明，再运行 `scripts/bump-version.ps1 <version>`（脚本同步 `Cargo.toml`/`Cargo.lock` 并把 `## [Unreleased]` 合并为 `## [<version>] — YYYY-MM-DD`）；
2. 提交 release commit 并在本地跑门禁（`scripts/check.sh` / `scripts/check.ps1`），可选再本地跑打包脚本预检归档自检与可复现性（本地 `dist/` 不是发布源）；
3. 在 Gitee（`origin`）打 `v<version>` tag 并推送；镜像同步工作流把 tag 同步到 GitHub 后，`.github/workflows/release.yml` 自动完成双平台门禁、打包、校验和与 GitHub Release 发布。推送 tag 后即视为该版本完成。

## 6. 状态图例与更新规则

- **未开始**：只有文档，没有代码；
- **进行中**：已开始实现，尚有未提交或未完成部分；
- **已完成**：内容已提交，验收项由自动化测试、质量门禁与性能命令覆盖并通过；
- **阻塞**：依赖未满足或决策未通过；
- **已取消**：明确不做，需在文档中写原因。

更新规则：

- 路标文档的每个验收项只引用具体自动化测试、质量门禁命令或性能命令，并写明测试文件、测试名或命令；完成路标时在对应文档文首记录完成日期；
- 任何范围变化都必须同时修改本表和对应范围说明；
- 不允许用后续路标占位内容冒充当前路标实现；
- 决策门未通过时，不得默默进入依赖它的实现路标。

### 变更记录

> 只记录范围、决策、平台与里程碑状态迁移；逐条版本历史与发布说明见 `CHANGELOG.md`，实际发布产物见 GitHub Releases。2026-12-07 之前的逐日过程记录可从 Git 历史与对应提交取回。

- 2026-12-23：**修复超长段落复制粘贴内存耗尽崩溃**（用户请求）。根因是 `RichRow.text` 为每个软换行可视行把整行源文本复制成 Slint `SharedString`：2.3 MB 单行段落约 2 万可视行时，每个可见行 DTO 各分配 2,306,973 字节，全选复制后新建文档粘贴重新物化行时内存不断膨胀，Slint `SharedVector` 分配失败并触发 panic（exit 101）。该字段未被 Slint 界面读取，改为只携带当前可视行源码切片；视口内几十行文本副本由数十至上百 MB 降至数 KB，全部实例化的理论上界由约 46.7 GB 降至约 2.3 MB。验收见 `ui_bridge::wysiwyg::tests::wrapped_row_dto_text_is_bounded_to_the_visual_line`（数据见 `doc/verification.md` 7.2）。

- 2026-12-23：**修复长段落全选卡顿**（用户请求）。根因是选区高亮几何对每个可视行调用 `columns_up_to` 从整行开头重算前缀列宽，且懒行模型为单个可视行重算整行所有可视行分段：含 2.3 MB 单行段落（约 2 万可视行）的文档全选时选区几何耗时约 37.6 s。`width_px_range` 改为按切片 `columns_of` 计算，新增 `selection_segment_for_line_visible_with_syntax` 单行查询并让构建 DTO 只计算请求的可视行；同规模 2.3 MB 单行夹具选区几何降至 1.81 ms（64 个单行查询 0.263 ms），行为与全行分段逐行一致。验收见 `core::wysiwyg::tests::single_line_selection_segment_matches_full_row_segments` 与 `wysiwyg_performance::selection_geometry_on_long_wrapped_row_stays_bounded`（数据见 `doc/verification.md` 7.2）。

- 2026-12-23：**P24 完成（选区显示 Markdown 标记）**（用户请求）。Wysiwyg 中非空选区覆盖到的 Markdown 元素显示完整语法：块前缀/块级结构前缀、粗体/删除线/行内代码成对标记、完整链接/图片源码、脚注与引用定义前缀，未接触元素保持隐藏；只读预览与 Source、表格单元格保持原有规则，独立图片行选中时显示源码（只读仍为缩略图/占位）。`core::wysiwyg::visible_markers_for_selection` 作为唯一相交规则，布局新增 `marker_selection`/`set_marker_focus` 仅重排可见标记变化的行并保留选区 rewrap；局部编辑选区跨行时退回全量重建；桥接渲染、点击命中与光标几何共用选区+光标标记，选区变化按受影响行增量通知不重置 `ListView`。只改显示与软换行，不修改文档、历史、保存或剪贴板输出；拖选软换行/行高延迟到松开后重排。同机 release 1 MB 基准：`edit_1mb_incremental_layout` 中位数 0.003 ms / p95 0.003 ms，`local_selection_replace_1mb` 0.011 / 0.016 ms，`rewrap_1mb` 中位数 2.762 ms / p95 3.445 ms（基线 p95 3.12 ms，+10.4%，未超过 20% 阈值）；验收见 `doc/milestones/P24-selection-markers.md`，决策见 [ADR-0033](decisions/ADR-0033-selection-markers.md)。

- 2026-12-23：**P23 完成（图片插入入口与位图剪贴板，阶段 1–2）**（用户请求）。右键“插入”新增“图片…”项（`Icons.image`、多选图片文件对话框、共享图片过滤器）复用统一图片写入管线 `app::image_paste::ImageSource`/`paste_image_sources`；文件复制与剪贴板位图编码 PNG 写入共用 `assets/` 命名、16 MB/32 MP 限制、回滚与 Markdown 插入，来源均为本地内存/文件，不新增远程或后台 I/O；未保存文档插入/粘贴图片先复用正常另存为流程，保存成功继续、取消或失败不写入资产；`Ctrl+V` 读取系统剪贴板 RGBA 位图并编码为 `image-YYYYMMDD-HHMMSS.png`（UTC），优先级为图片文件 → 位图 → 文本，读取失败无文本时提示；只读块与表格单元格继续拒绝。决策见 [ADR-0032](decisions/ADR-0032-image-insertion.md)，验收见 [P23 图片插入入口与位图剪贴板](milestones/P23-image-insert.md)。

- 2026-12-22：**修复点击内容元素与右键菜单导致的页面抖动和视口跳转**（用户请求）。Wysiwyg 光标在链接、脚注定义等会改变换行的行之间移动时，`refresh_active_wrap` 不再重置整个 `ListView` 行模型并用平均行高坐标恢复锚点，而是按新旧活动源行的可视行数变化发出增量的行插入/删除/刷新通知；`ListView` 原地调整可视偏移并重新计算一次平均行高，视口顶部源行与行内偏移保持不变。点击 front matter 标题改为保持视口重建，不再把视口滚到屏外光标；右键点击渲染区、菜单复制与编辑链接改用不滚动到光标的点击同步，并按更新后的活动行重新解析菜单目标；点击任务复选框、表格加行/加列与导航跳转经回归验证视口锚点稳定。验收见 `src/ui_bridge/wysiwyg.rs` 的 `active_wrap_change_notifies_rows_without_resetting_the_model` 与 `src/ui_bridge/mod.rs` 的 `clicking_active_folder_row_and_link_text_keeps_editor_viewport`。

- 2026-12-22：**修复脚注编号徽标落在定义卡片外**（用户请求）。Wysiwyg 脚注定义保持原有样式（编号徽标紧邻正文左侧、卡片左缘与正文左缘对齐）整体向右移动一个徽标宽度，非光标行的编号徽标位于写作栏左缘内，不再落入左侧页边距或卡片外；续行正文、引用/列表内脚注和空 label 卡片保持同一列，徽标点击与悬停命中区域同步移动；光标进入定义行显示 `[^label]:` 源码时，该行与卡片回到写作栏最左列（与其他活动行一致），徽标隐藏。验收见 `src/core/wysiwyg.rs` 的 `footnote_definition_rows_shift_right_by_the_badge_width` 与 `src/ui_bridge/wysiwyg.rs` 的 `footnote_badge_stays_inside_the_writing_column`。同机 release 1 MB 基准 before/after：`edit_1mb_supported_subset` 中位数 56.3→52.6 ms / p95 63.6→56.7 ms，`rewrap_1mb_footnotes_and_html` 中位数 6.79→6.16 ms / p95 9.44→8.11 ms。

- 2026-12-22：**列表续行缩进随光标行显示**（用户请求）。列表/引用容器续行缩进及列表项续行段落前导缩进在光标位于该行任意位置时显示，非光标行隐藏；列表续行标题同时显示缩进与 `# ` 标记。验收见 `src/core/wysiwyg.rs` 的 `list_continuation_indent_hides_and_heading_prefix_reveals`、`list_continuation_heading_and_paragraph_share_line_start_x`，以及 `src/ui_bridge/wysiwyg.rs` 的 `indent_guides_skip_hidden_list_continuation_prefix`。

- 2026-12-22：**修复列表续行标题与段落行首光标位置不一致**（用户请求）。列表项内带缩进标题的拆分前缀在光标位于行首/缩进内时仍从列表正文列开始显示，不再跳到纯文本页边距；块前缀宽度合并计算隐藏缩进与 `# ` 标记。验收见 `src/core/wysiwyg.rs` 的 `list_continuation_heading_and_paragraph_share_line_start_x`。

- 2026-12-22：**顶层缩进代码块恢复 CommonMark 边界**（用户请求）。Wysiwyg 顶层 3 个以内前导空格保持普通文本，顶层 4 个及以上前导空格按 CommonMark 渲染为缩进代码块卡片；缩进代码块在非光标行隐藏语法要求的 4 个空格、光标行（任意位置）显示，额外内容缩进始终可见（7 空格在非光标行显示为代码卡片内 3 空格 + 内容），`# 1` 等内容保持字面代码，不再按普通正文显示；文档首行或空行后的顶层行首按 Tab 插入 4 个空格后成为缩进代码块。验收见 `src/core/wysiwyg.rs` 的 `leading_spaces_stay_ordinary_text_at_block_start_and_after_blank`，`tests/wysiwyg_editing.rs` 的 `tab_indentation_after_a_blank_line_follows_indented_code_block_rule`，以及 `src/ui_bridge/mod.rs` 的 `tab_at_a_normal_line_start_after_a_blank_line_creates_indented_code`。

- 2026-12-22：**修复隐藏续行缩进前的 Backspace 不可见删除**（用户请求）。Wysiwyg 在光标进入或紧贴列表/引用容器续行缩进、列表项续行段落前导缩进时显示该前缀，Backspace 删除缩进空格时有可见反馈；光标离开缩进进入正文后恢复隐藏与对齐。验收见 `src/core/wysiwyg.rs` 的 `caret_touching_hidden_list_continuation_indent_reveals_it_for_backspace`。

- 2026-12-22：**修复移除列表项后缩进 `#` 行误判为标题**（用户请求）。Wysiwyg 行类型恢复仅在行首缩进不超过 3 列时按 `#`/引用/列表等源码前缀恢复，移除 `- 123` 的列表标记后 `    # 1` 保持普通段落文本，不再以标题样式显示字面 `#` 与空格；验收见 `src/core/wysiwyg.rs` 的 `removing_list_marker_keeps_four_space_hash_line_as_paragraph`。

- 2026-12-21：**列表项内缩进续行与标题前缀显示优化**（用户请求）。Wysiwyg 解析列表项标记行的续行前缀（引用标记保留、列表/任务标记替换为空格），容器续行所需缩进及列表项续行段落的前导缩进在光标未接触时隐藏、光标进入或紧贴时显示以便编辑；列表项内带缩进的标题（如 `    # 1`）在非光标行与列表项正文对齐，光标行（含行尾）只显示 `# ` 标记并从续行正文列开始，标题文字右移而续行段落文本保持不动；嵌套列表标记、引用/列表组合与列表内代码块续行使用同一前缀，代码块内容不再叠加容器缩进，缩进参考线跳过隐藏前缀。验收见 `src/core/wysiwyg.rs` 的 `list_continuation_indent_hides_and_heading_prefix_reveals`、`list_continuation_prefix_applies_to_nested_lists_quotes_and_code`，以及 `src/ui_bridge/wysiwyg.rs` 的 `indent_guides_skip_hidden_list_continuation_prefix`。同机 release 1 MB `edit_1mb_supported_subset` 基准 before 中位数 46.9 ms / p95 50.1 ms，after 中位数 50.0 ms / p95 51.8 ms（+6.6% / +3.4%，未超过 20% 回归阈值）。

- 2026-12-21：**Wysiwyg 围栏代码块 Enter 自动闭合**（用户请求）。Wysiwyg 在未闭合的反引号/波浪号起始围栏行行尾（空选区、非输入法组合）按 Enter 时，经 `core::wysiwyg::fence_enter` 解析模型校验起始围栏与未闭合状态，一次编辑插入空代码行与同字符、同长度闭合围栏，保留引用/列表续行前缀并把光标停在代码行内；已闭合块、块内内容/闭合行、行内代码、四空格缩进代码、非行首围栏、Source、只读预览、非空选区与输入法组合提交保持普通换行，起始围栏已有后续内容时闭合围栏仍插入原光标处。验收见 `src/core/wysiwyg.rs` 的 `enter_on_unclosed_fence_opening_line_inserts_matching_closing_fence`、`fence_enter_skips_closed_blocks_non_opening_lines_and_invalid_fences`，`tests/wysiwyg_editing.rs` 的 `fence_enter_auto_closes_unclosed_code_block_as_one_undo`，以及 `src/ui_bridge/wysiwyg.rs` 的 `fence_enter_edit_requires_empty_wysiwyg_selection_and_no_composition`。

- 2026-12-21：**`Tab` 行为与行首缩进显示优化**（用户请求）。普通文本与 Source 的 `Tab` 保持为在光标处插入一级缩进空格（设置新增 2/4 空格缩进宽度，默认 4），不引入整行智能缩进；Wysiwyg 将文档首行与空行后的顶层非围栏 4 空格缩进也按普通文本显示，并为普通文本与含空格空行增加缩进参考线；补全弹窗打开时 `Tab` 只接受当前建议并结束；表格首尾单元格、只读状态、无缩进可反缩进及结构标记前缩进在状态栏给出短提示。验收见 `tests/wysiwyg_editing.rs` 的 `tab_indentation_after_a_blank_line_follows_indented_code_block_rule`、`tab_indentation_uses_the_configured_two_space_width`，`src/core/wysiwyg.rs` 的 `leading_spaces_stay_ordinary_text_at_block_start_and_after_blank`，`src/ui_bridge/wysiwyg.rs` 的 `indent_guides_mark_leading_spaces_and_whitespace_only_lines`，`src/ui_bridge/mod.rs` 的 `tab_behavior_tests`，以及 `tests/m9_settings.rs` 的 `indent_width_setting_defaults_to_four_and_roundtrips_two`、`indent_width_setting_is_wired_through_ui_and_bridge`（其中顶层 4 空格缩进按普通文本显示已于 2026-12-22 按 CommonMark 调整为缩进代码块，见上方记录。）

- 2026-12-20：**P4 设置新增语法高亮开关**（用户请求）。在设置 → 外观新增“语法高亮”开关（`editor.syntax_highlighting`，默认开启，旧配置缺字段按开启处理），关闭后非 Markdown 代码文件 Source 模式显示普通文本并即时刷新，不改变编辑/只读/模式/其它设置；`ui_bridge::wysiwyg` 行模型增加显示层开关并跳过语法分段/跨行状态扫描，设置持久化与中英文文案（语法高亮、Source 模式下的代码文件、启用语法高亮）同步；ADR-0031 与 P4 验收项更新（P4-AC8），验收见 `tests/m9_settings.rs`、`tests/i18n_catalog.rs` 与 `source_rows_disable_highlighting_when_setting_is_off`。

- 2026-12-20：**P4 扩展完成（VS Code 默认基础高亮）**（用户请求）。按扩展方案实现声明式语法规则/状态引擎（`begin`/`end`/嵌套深度/`while`/`include`/捕获分组/有界状态栈）、跨行多行注释/多行与模板/raw 字符串/heredoc/文档注释及更细 scope 类别（类型/类/接口/枚举/类型参数/内置类型、函数/方法/构造函数、属性/字段、变量/参数、装饰器/属性/注解、运算符/标点、SQL/CSS 特定类别）；`ui/theme.slint` 扩展为 40 个明暗成对 `syntax-*` token 并通过对比度检查，`ui/app-window.slint` 仅按类别码映射主题色。着色仍只在显示层按需构建可见 Source 行，跨行状态采用跨行状态栈与每 64 行紧凑检查点懒填充/按编辑行及路径变化失效，不写入行模型、不建立全文 token/样式缓存、不进入编辑/历史/IME/保存路径；不新增依赖、不引入 WebView/VS Code 运行时/LSP/Tree-sitter/外部进程，Markdown/Wysiwyg/Untitled 边界与只读约束不变。决策见 [ADR-0031](decisions/ADR-0031-code-syntax-highlighting-grammar.md)，验收见 [P4 代码文件源码模式语法高亮](milestones/P4-code-syntax-highlighting.md)，性能与基准见 `doc/verification.md` 7.2。

- 2026-12-20：**P4 方案扩展为 VS Code 默认基础高亮（待项目所有者确认）**（用户请求）。修订 [P4](milestones/P4-code-syntax-highlighting.md)：在现有五类行内高亮基础上，目标范围扩展为 VS Code 默认 TextMate 语法规则层次的声明式状态/scope 着色与跨行能力，覆盖多行注释/字符串、模板/raw 字符串、heredoc、装饰器/属性以及类型/类、函数、方法、属性、运算符/标点等更细类别与明暗主题 token 映射；不引入 VS Code 运行时、WebView、LSP/Tree-sitter 或外部进程，不改变编辑/IME/只读/大文档性能边界。本文件不涉及具体代码实现，当前实现、用户指南与已知限制继续保持描述已交付的五类行内高亮；实现前需补 ADR、测试与性能验证。

- 2026-12-20：**P4 完成（非 Markdown 代码文件 Source 模式简单语法高亮）**（用户请求）。新增 [ADR-0030](decisions/ADR-0030-code-syntax-highlighting.md) 复审 ADR-0004 的 G5 结论并固定 P4 范围；`core::syntax` 提供按扩展名识别与通用按行扫描器，首批支持 `.rs`、`.py`、`.js`/`.jsx`、`.ts`/`.tsx`、`.json`/`.jsonc`、`.toml`、`.yaml`/`.yml`、`.sh`/`.bash`、`.c`/`.h`、`.cc`/`.cpp`/`.hpp`、`.go`、`.java`、`.sql`、`.css`（大小写不敏感），不处理跨行注释/字符串/heredoc 状态；着色只在显示层按需构建可见行 DTO 时计算并保留单行临时缓存，不改动 Source 行模型、编辑/历史/IME/保存路径；`ui/theme.slint` 明暗成对新增 `syntax-comment`/`syntax-keyword`/`syntax-string`/`syntax-number`/`syntax-constant` 并满足编辑器背景对比度，Slint 行 span 按类别码映射主题色；默认开启、无新增设置项或文案。验收见 [P4 代码文件源码模式简单语法高亮](milestones/P4-code-syntax-highlighting.md)。

- 2026-12-19：**P5/P6 暂缓**（项目所有者决策）。评估认为 P5 收益集中于比例字体排版精度且 P6 依赖 P5，而实现需复刻 Slint 私有 shaping 配方并迁移大面积网格几何，全量 shaping 估算会突破 1 MB/10 MB 打开与 rewrap 性能目标并挤压 300 MB 内存上限；P5、P6 状态改为暂缓，第 8 节补充暂缓说明与重新评估触发条件，暂缓期间保留非等宽警告且不单独实现 P6。

- 2026-12-20：**P22 完成（工具栏刷新当前文档）**（用户请求）。工具栏“保存文档”按钮右侧新增刷新按钮（`Icons.refresh`，悬停提示 `Refresh document` / “刷新文档”），点击后经 `ui_bridge::refresh_active_document` 重新加载当前已保存文本标签的磁盘内容；新增 `EditorController::can_refresh_document` 与 `can-refresh-document` 属性控制启用，未保存 `Untitled` 与只读图片页签禁用，非 UTF-8 只读文本仍可刷新。干净文档直接调用既有 `reload_from_disk`/`reload_active_from_disk` 重载并保持光标/选区、滚动视口、模式与只读，自动识别编码并清除手动显示编码；脏文档复用未保存修改对话框（`PendingAction::Reload`，保存 / 放弃修改 / 取消），放弃修改后重载、保存成功后继续重载且遇外部修改继续走覆盖/另存为/取消；文件缺失或读取失败保留缓冲区并显示类型化错误；不改变其他标签、文件树、最近文件或会话，不引入文件监视或轮询。验收见 [P22 工具栏刷新当前文档](milestones/P22-refresh-document.md)。

- 2026-12-20：**P17–P20 完成（文件结构剪贴板、系统剪贴板互通与快捷键）**（用户请求）。文件结构右键复制/剪切/粘贴支持进程内剪贴板、文件夹递归复制与同名编号、Markdown 文件节点子节点提升/回滚、剪切/复制移动后的标签与树同步；新增 `app::platform::clipboard` 统一读取/写入系统文件列表，支持系统文件管理器复制 → 应用内粘贴与应用内复制 → 系统文件管理器粘贴（均仅复制、忽略系统剪切标记），并通过快照区分内部与系统来源优先级；文件结构 `Ctrl+C/X/V` 复用菜单动作，点击节点/空白处/右键菜单激活，修饰键不清除选择，编辑区交互恢复文本快捷键。决策见 [ADR-0029](decisions/ADR-0029-folder-clipboard.md)，验收见 [P17–P20 文件结构剪贴板、系统剪贴板互通与快捷键](milestones/P17-folder-clipboard.md)。

- 2026-12-20：**文件结构 Delete 快捷键删除选中节点（P20 扩展）**（用户请求）。文件结构快捷键状态激活时，无 Control/Shift/Alt 的 `Delete`（Slint 文本 `\u{7f}`）对选中非根节点调用与右键“Delete…”共享的 `ui_bridge::request_folder_delete`，复用未保存修改拦截、移入系统回收站确认对话框、受影响干净标签关闭与最后子节点还原；工作区根节点消费按键但不修改编辑区，未激活选择时仍由编辑器处理 `Delete`，`Backspace` 与含修饰键 `Delete` 继续退出树选择并交编辑器处理；节点右键“Delete…”显示 `Delete` 提示。决策见 [ADR-0029](decisions/ADR-0029-folder-clipboard.md)，验收见 [P17–P20 文件结构剪贴板、系统剪贴板互通与快捷键](milestones/P17-folder-clipboard.md) P20-AC3。

- 2026-12-20：**P21 完成（移动最后子节点时还原文件节点）**（用户请求）。将文件夹节点唯一子节点剪切并粘贴到其他位置或拖拽移出后，父文件夹未还原的问题已修复：`apply_moved_entry`（目录/根剪切粘贴与拖拽移动）和 `apply_pasted_note_paths`（粘贴到 Markdown 文件节点子目录）在移动成功后对移动源父目录调用 `demote_source_parent_after_move`，复用 `file_ops::demote_folder_after_child_delete` 与 `sync_demoted_folder_after_child_delete` 的目录前提、引用重写、标签/最近文件/树/会话同步和回滚；还原失败保留移动并显示类型化警告，快捷键选择目标同步更新为还原文件节点。决策见 [ADR-0021](decisions/ADR-0021-folder-demotion.md)，验收见 [P13/P21 删除或移出最后子节点时还原文件节点](milestones/P13-folder-demotion.md)。

- 2026-12-19：**P16 完成（非 UTF-8 文本手动切换显示编码）**（用户请求）。P15 的只读与源字节边界保持不变；`core::encoding` 复用遗留编码列表与解码校验，`app::file_service` 增加按明确编码的显示读取，`app::editor_controller` 区分自动识别编码与当前显示编码并实现原子切换、手动编码始终宽松显示（非法字节以 U+FFFD 替代并警告，自动识别仍严格筛查）、读取失败保留原视图、恢复自动识别与重载/重命名边界，`app::tab_manager` 在标签激活时恢复自动识别。状态栏编码项、手动标记与菜单、更多操作入口、键盘操作与翻译文案已接入；手动覆盖仅在当前激活期间有效，不写盘、不进会话/最近文件/设置，切换标签/重新打开/重载/会话恢复恢复自动识别编码。决策见 [ADR-0028](decisions/ADR-0028-manual-display-encoding.md)，验收见 [P16 非 UTF-8 文本手动切换显示编码](milestones/P16-encoding-switch.md)。

- 2026-12-19：**P15 完成（非 UTF-8 文本只读显示）**（用户请求）。UTF-8 严格读取与编辑路径保持不变；新增 `core::encoding` 提供纯 Rust 编码检测、二进制筛查与解码（UTF-16LE/BE、GBK/GB18030、Big5、Shift_JIS、EUC-JP、EUC-KR、常用 Windows-125x/ISO-8859 等），`app::file_service` 通过独立显示读取解码并保留严格 UTF-8 读取供文件操作/引用同步/预览使用。非 UTF-8 文本固定 Source 只读，保存/另存为/强制保存在控制器与文件服务两层返回类型化错误，编辑/撤销/模式切换被拒绝，状态栏显示源编码与只读原因；少量非法字节（<4 KiB 最多 1 处，其余最多 16 处且非法字节 ≤0.1%）替换为 U+FFFD 并显示警告，超出则拒绝；重载重新识别编码，会话恢复重新识别，旧草稿命中非 UTF-8 路径转为未命名文档。决策见 [ADR-0027](decisions/ADR-0027-non-utf8-readonly-display.md)，验收见 [P15 非 UTF-8 文本只读显示](milestones/P15-non-utf8-readonly.md)。

- 2026-12-19：**P14 完成（分块行存储与块相对坐标）**（用户请求）。`WysiwygLayout` 的行由单一 `Vec<Row>` 改为按 128 行目标分块（>256 拆分、过小合并，合并后 ≤256）的 `RowStore`；`Row` 移除全局 `source_start/source_end/top/visual_start`，改由块内数据与 Fenwick 前缀索引计算，核心/UI 桥接/示例/测试的全局坐标访问迁移到 `RowView`/布局访问器。10 MB 普通段落回车 p95 约 0.1 ms（原约 9.5 ms，目标 <3 ms 达成），单行增量输入、块级/容器/表格结构编辑、单块撤销与 rewrap 同步改善；`Row` 216 B（原 240 B），10 MB 打开工作集峰值约 267.9 MB（同机优化前约 280.4 MB），全量布局构建约 +11% 但整文打开约 0.63 s 仍达标。决策见 [ADR-0026](decisions/ADR-0026-chunked-row-storage.md)，验收见 [P14 分块行存储与块相对坐标](milestones/P14-chunked-row-storage.md)，性能与内存口径见 [verification.md](verification.md) 7.2。

- 2026-12-19：**P8 完成（P8.1–P8.4），P8.0 拆分为候选 P14**（用户请求实现 P8 全部内容）。P8.1 块级增量重解析覆盖叶子块；P8.2 将列表、引用、代码块与表格纳入块窗口（表格网格/索引/边界与 UI 只读/滚动同步，表格结构命令接入局部路径）；P8.3 新增按顶层块的 `AnalysisCache` 与布局分析窗口，本地编辑同步更新 outline/字数并在形状不变时复用 outline 模型；P8.4 单块撤销复用局部路径并通过 `row_widths` 并行缓存与行容量余量优化收缩/插入开销；修正有序列表空白状态变化误判。原始 HTML、引用/脚注定义、front matter 与超大窗口仍回退全量解析；P8.0 的块相对坐标/Fenwick/分块行存储从 P8 拆分为候选 P14（同日后续由 P14 完成）；P8 交付时普通段落回车 10 MB p95 约 9.5 ms 未达到 <3 ms（普通单行插入/删除约 2.2 ms 达标），差距与优化计划记录在 `doc/verification.md` 7.2 与 P14。决策见 [ADR-0024](decisions/ADR-0024-incremental-block-reparse.md)、[ADR-0025](decisions/ADR-0025-incremental-containers-analysis.md)，验收见 [P8 块级增量重解析](milestones/P8-incremental-wysiwyg.md)。

- 2026-12-18：**P7 行内图片完成**（用户请求）。WYSIWYG 中与文字同行的单行本地图片显示为 1.5 em × 1.25 em 有界行内槽，槽内保持纵横比，参与软换行、光标、选区与命中测试；光标接触源码范围或点击图片显示原始 Markdown 供编辑，离开恢复图片；表格单元格、跨多行语法与链接标签内图片保持源文本/占位。复用路径安全、格式白名单、16 MB/32 MP、文档级缓存与刷新/激活复核，不引入文件监视或后台轮询，不改变 Markdown、脏状态、撤销/历史、光标选区与滚动。决策见 [ADR-0023](decisions/ADR-0023-inline-images.md)，验收项见 [P7 行内图片](milestones/P7-inline-images.md)。

- 2026-12-18：**P7 自然尺寸移出候选范围**（用户请求）。自然尺寸明确不做：WYSIWYG 独立图片行固定 180 px，独立图片查看页签按窗口适配，均不提供自然尺寸切换；P7 剩余候选仅保留行内图片。

- 2026-12-18：**P7 图片刷新完成**（用户请求）。WYSIWYG 独立图片行右键“刷新图片”强制重新解析、读取并解码，缺失或错误占位可恢复；标签激活、点击当前标签或文档重载时对当前文档已缓存图片做一次元数据（修改时间 + 文件大小）复核，变化项只移除缓存并在下次绘制时按需解码，不预解码离屏图片；同一本地路径别名同步失效，未知元数据可重试；不引入文件监视/轮询，不改变 Markdown、脏状态、撤销/历史、光标选区与滚动。范围不含行内图片与 P11 图片页签刷新；决策见 [ADR-0022](decisions/ADR-0022-image-refresh.md)，验收项见 [P7 图片刷新](milestones/P7-image-refresh.md)。

- 2026-12-18：**M9 标记完成**。v1.0 发布收尾完成，里程碑状态由进行中改为已完成；版本号、发布说明与实际发布产物分别以 `Cargo.toml`、`CHANGELOG.md` 与 GitHub Releases 为准，各次版本号变更与发布修复不再记入本节。

- 2026-12-17：**发布文档对齐 tag CI 流程**。发布包、归档自检、校验和验证与发布说明提取由 `.github/workflows/release.yml` 完成，本地打包脚本仅用于预检与可复现性校验；同步清理各文档中的过期产物状态与范围描述。

- 2026-12-16：**功能文档验收项仅保留自动化验证**（用户请求）。路标与功能文档的每个验收项只引用自动化测试、质量门禁或性能命令，并写明对应测试或命令。P11 图片查看页签同步标记为已完成；M9 保留版本号/CHANGELOG/tag、同 commit 双平台包、CI 实跑与自动化测试等发布收尾。

- 2026-12-16：**W5 标记完成**。W5 已提交，W5-AC1–W5-AC12 均由自动化测试、静态检查或性能命令覆盖；v1.0 功能范围无未完成项；M9 进入发布收尾（版本号/CHANGELOG/tag、同 commit 双平台包）。

- 2026-12-16：**新增 P13 删除最后子节点还原文件节点**（用户请求，[ADR-0021](decisions/ADR-0021-folder-demotion.md)）。删除文件夹节点的最后一个子节点后，目录仅剩隐藏笔记 `<folder>/.<folder>.md` 且同级 `<folder>.md` 可用时，自动把隐藏笔记还原为 `<folder>.md`、删除空目录并按父目录重写文档内相对引用；打开标签同步且保持干净/脏状态与历史；其他文档旧目录链接 `foo`/`foo/.foo.md` 在直接路径缺失时回退到 `foo.md`。目录含附件/子目录/其他文件或目标冲突时保持文件夹，工作区根不还原。实现与自动化测试已完成并提交（含删除时 RefCell 借用闪退回归），第 8 节候选状态改为已完成；验收项见 [P13](milestones/P13-folder-demotion.md)。

- 2026-12-16：**新增 P12 节点提升引用同步与回退解析**（用户请求，[ADR-0020](decisions/ADR-0020-node-reference-sync.md)）。文件节点首次创建子节点提升时，被提升文档自身的相对本地链接、图片与引用式定义按新目录重写，打开标签同步且保持干净/脏状态与历史；其他文档指向旧 `foo.md`/`foo.markdown` 的链接在直接路径缺失时回退解析到 `foo/.foo.md`。不扫描或改写其他文件，不处理重命名/拖拽移动；删除最后子节点的还原见 P13。实现与自动化测试已完成并提交，第 8 节候选状态改为已完成；验收项见 [P12](milestones/P12-node-reference-sync.md)。

- 2026-12-15：**恢复 CI/CD 与分支/tag 镜像同步（用户请求）**。工作流定义见 `.github/workflows/`；普通 push 与 PR 不构建，首次实跑前不改变 M9 状态与 M9-AC11 结论。

- 2026-12-10：**新增 P11 图片查看页签**（用户请求）。本地 PNG/JPEG/GIF/WebP/ BMP/ICO/SVG/SVGZ 可作为独立只读标签打开，复用 M8 标签/会话、M10 文件夹树与 P7 图片校验/格式白名单；保存、查找、格式化和模式切换对图片页签禁用。实现与自动化测试已完成，不改变当前 v1.0 发布门禁；决策见 [ADR-0019](decisions/ADR-0019-image-viewer-tabs.md)，验收项见 [P11](milestones/P11-image-viewer-tabs.md)。

- 2026-12-10：**脚注定义前缀可编辑**（用户请求）。Wysiwyg 中 `[^label]:` 不再是只读标记：非光标行隐藏前缀并显示编号徽标，光标行显示完整源码，label 与前后缀语法可直接修改；前缀编辑回落整篇解析，不联动改写引用，旧 label 的引用按解析器规则回退为普通文本。清空 label 时 `[^]:` 仍按脚注卡片显示，补全后恢复为脚注。决策修订见 [ADR-0018](decisions/ADR-0018-footnotes-and-html-as-text.md) 第 6 节，验收项见 W5-AC5。

- 2026-12-09：**节点模式排序：有子节点优先**（用户请求）。文件结构树与底部子节点面板在节点模式下把有可见子节点的节点排在同级叶子节点之前，同组内仍按节点标题排序；树形模式的文件夹优先不变。未展开目录只做一次有界探测并缓存到下次刷新，不改变懒加载与展开状态。

- 2026-12-09：**新增 W5（脚注/HTML 文本/引用定义行）为 v1.0 前置**（用户请求，[ADR-0018](decisions/ADR-0018-footnotes-and-html-as-text.md)）。脚注原地渲染且定义正文可在 Wysiwyg 中编辑；引用式链接定义行改为模型驱动；原始 HTML 作为可编辑纯文本，不渲染、不执行、不加载资源、不解码实体。脚注从 `README.md` 3.4 非目标中移出；HTML/CSS 渲染显式列为非目标。M9 的版本号/tag 与双平台发布包顺延到 W5 完成后重跑。

- 2026-12-08：**撤销/重做保持视口与滚动条**（用户请求）。Source 模式与工具栏/ 右键菜单的撤销此前走整页重载并滚到光标；Wysiwyg 的整页重建也会重置行模型和滚动条。现在两个入口共用增量历史路径，结构性事务按净编辑范围恢复源锚点，视口外的恢复光标不再被拉回。`wysiwyg_editing` 增加接线回归断言。

- 2026-12-07：**修复拖选期间滚轮与边缘自动滚动**（用户请求）。行 `TouchArea` 在拖选时持有鼠标抓取，滚轮被吞且拖到视口上下边缘不滚动；现在滚轮转为文档滚动，边缘由定时器持续自动滚动，行模型回收后由窗口级拖选覆盖层接管同一手势至释放。覆盖层向窗口外扩展虚拟命中范围，指针移出窗口后仍可继续拖选、自动滚动并正常松开；悬停转移只暂停自动滚动，重新进入继续同一选区，来回滑动不再突然中断。`core::wysiwyg` 新增视口首行/偏移到真实可视行的映射测试。

- 2026-12-07：**Windows 11 amd64 验证完成；文档精简**。同日精简 roadmap/README/M9 文档，删除与 CHANGELOG 重复的过程记录；移除验收截图与录屏（约 30 MB）及相关引用，验证以自动化测试与质量门禁结果为准；进一步压缩 W1/W2 记录与里程碑的逐次修复叙述、合并 verification 与性能文档中的重复表格；把 27 个已完成路标合并为 `doc/history/delivered.md`，并压缩 `doc/README.md`、M9 历史状态与 0.1.0 列表，新增 ADR 索引与历史 ADR 链接。
- 2026-12-03：**Windows 11 amd64 自动化复核通过**。`scripts/check.ps1` 48 套件 884 passed；修复 `normalize_lexical` 根相对路径越界与 i18n CRLF 误报。
- 2026-11-30：**支持范围收窄为双平台**（ADR-0017）。平台矩阵见 `doc/README.md` 3.5。
- 2026-11-30：**P1、P2 完成并关闭**。本地 Markdown 链接与文档内标题锚点/跨文件 fragment 由自动化测试覆盖；v1.0 功能范围至此全部完成。
- 2026-11-27：**版本收敛为 v1.0**。移除 v1.0 之外的全部版本切片，M0–M10.9 的全部能力并入唯一 v1.0 切片；第 8 节候选的目标版本统一记为 v1.0，不阻塞发布。
- 2026-11-27：**M9 发布收尾可执行项完成**。Debian 13 tar.gz 从当前工作树重建，连续打包字节级一致并通过归档自检；发布说明/升级回滚补齐。
- 2026-11-26：**W2 软换行完成**。验收基线见 `doc/verification.md` 7.2。
- 2026-11-22：**验证记录规范调整**。验证以自动化测试、质量门禁与固定 fixtures 结果为准。
- 2026-11-22：**开发期验证平台改为当前开发平台**（Debian 13 / KDE Wayland）；Windows 11 记录保留为历史记录，M9 做双平台发布验证。
- 2026-11-22：**W3/W4/S1、P7、P9、P10、M8.6、M10/M10.5–M10.9 批量完成**。
- 2026-11-21：**Linux Wayland 内置 fcitx5 输入桥**。正文编辑区不要求用户配置 KWin 虚拟键盘；其他输入框仍走平台 text-input（见 known-limitations 第 6 节）。
- 2026-11-15：**许可证与打包形态收敛**（ADR-0009）。GPL-3.0-only；仅便携包（Windows 11 amd64 ZIP、Debian 13 tar.gz，AppImage 可选），安装包/签名暂缓。
- 2026-11-13：**W2 CJK 避头尾采用局部规则**，完整 UAX #14 暂缓（ADR-0007）。
- 2026-11-08：**W3 表格渲染与单元格内联编辑加入 v1.0**；P6/P7 进入候选。
- 2026-11-07：**移除 M5 分栏预览面板**；解析模型保留给 WYSIWYG 与统计。
- 2026-11-06：**W2 软换行加入 v1.0 发布门禁**；M9 设置/主题/性能/可靠性完成，打包/CI 与许可证决策延后。
- 2026-11-02：**WYSIWYG 提升为主要目标**（ADR-0005），选定自定义富文本、禁止 WebView、每标签 Wysiwyg/Source 切换（ADR-0006）。
- 2026-11-02：**暂时移除 CI 门禁**。M0–M8 只在本机跑门禁；双平台验证改为 M9 前补齐。

## 7. 当前状态

- 规划文档：完成（含 P4、P17–P24）；P4 基础行内高亮与 VS Code 默认基础高亮扩展均已完成（ADR-0030、ADR-0031）；P23 图片插入入口与位图剪贴板（阶段 1–2）已完成（ADR-0032）；P24 选区显示 Markdown 标记已完成（ADR-0033）；
- 代码：M0–M10.9（含 M8.5、W1–W5、S1、P7、P9、P10 与全部 UI follow-up）、P1/P2、P4（基础行内高亮与 VS Code 默认基础高亮扩展）、P24（选区显示 Markdown 标记）均已实现并按已完成记录；M6 已取消；v1.0 功能范围无未完成项；
- 验证策略：功能文档的每个验收项只引用自动化测试、质量门禁或性能命令，并写明对应测试或命令；自动化测试、质量门禁与性能数据必须执行并保留结果；
- 支持范围：平台矩阵见 `doc/README.md` 3.5（ADR-0017）；

- 发布：M9 已完成（2026-12-18），v1.0 已发布；当前版本号见 `Cargo.toml`，发布历史与发布说明见 `CHANGELOG.md`，实际发布产物与状态见 GitHub Releases；打包、门禁与校验流程见 `doc/release.md`；安装包/签名暂缓（见 M9 第 8 节）；
- v1.0 后：按第 8 节评估 P4–P6；P4 基础行内语法高亮与 VS Code 默认基础高亮扩展均已完成（2026-12-20，见 [P4 代码文件源码模式语法高亮](milestones/P4-code-syntax-highlighting.md)、[ADR-0030](decisions/ADR-0030-code-syntax-highlighting.md) 与 [ADR-0031](decisions/ADR-0031-code-syntax-highlighting-grammar.md)）；P5/P6 已暂缓（2026-12-19，见第 8 节 P5/P6 暂缓说明）；P7 图片刷新与行内图片均已完成（2026-12-18，见 [P7 图片刷新](milestones/P7-image-refresh.md)、[P7 行内图片](milestones/P7-inline-images.md)），P7 无剩余候选，自然尺寸已移出候选；P11 图片查看页签、P12 节点提升引用同步/回退解析与 P13（含 P21 移动还原）删除或移出最后子节点还原文件节点均已提交并标记完成（2026-12-16）；P8 已完成（P8.1–P8.4，2026-12-19，见 [P8 块级增量重解析](milestones/P8-incremental-wysiwyg.md)）；P14 已完成（2026-12-19，见 [P14 分块行存储与块相对坐标](milestones/P14-chunked-row-storage.md)），原 P8.0 的块相对坐标/分块行存储已交付，普通段落回车 10 MB p95 约 0.1 ms（目标 <3 ms 达成），记录见 `doc/verification.md` 7.2；P15 非 UTF-8 文本只读显示已完成（2026-12-19，见 [P15 非 UTF-8 文本只读显示](milestones/P15-non-utf8-readonly.md) 与 [ADR-0027](decisions/ADR-0027-non-utf8-readonly-display.md)）；P16 非 UTF-8 文本手动切换显示编码已完成（2026-12-19，见 [P16 非 UTF-8 文本手动切换显示编码](milestones/P16-encoding-switch.md) 与 [ADR-0028](decisions/ADR-0028-manual-display-encoding.md)）；P17–P20 文件结构剪贴板、系统剪贴板互通与快捷键已完成（2026-12-20，见 [P17–P20 文件结构剪贴板、系统剪贴板互通与快捷键](milestones/P17-folder-clipboard.md) 与 [ADR-0029](decisions/ADR-0029-folder-clipboard.md)）；P21 移动最后子节点时还原文件节点已完成（2026-12-20，见 [P13/P21 删除或移出最后子节点时还原文件节点](milestones/P13-folder-demotion.md) 与 [ADR-0021](decisions/ADR-0021-folder-demotion.md)）；P22 工具栏刷新当前文档已完成（2026-12-20，见 [P22 工具栏刷新当前文档](milestones/P22-refresh-document.md)）；P23 图片插入入口与位图剪贴板（阶段 1–2：插入菜单/未保存另存为/位图剪贴板）已完成（2026-12-23，见 [P23 图片插入入口与位图剪贴板](milestones/P23-image-insert.md)）；P24 选区显示 Markdown 标记已完成（2026-12-23，见 [P24 选区显示 Markdown 标记](milestones/P24-selection-markers.md) 与 [ADR-0033](decisions/ADR-0033-selection-markers.md)）。

## 8. 后续候选需求（未排期）

> 已关闭：P1（本地链接）、P2（标题锚点）2026-11-30 完成；P3 已提升为主线；P9（非 Markdown 默认 Source）、P10（i18n）已完成；P7 第一/二阶段、图片刷新与行内图片均已完成。P8 已完成（P8.1–P8.4）；P14（由 P8.0 拆分）已完成（2026-12-19）；P15 非 UTF-8 文本只读显示已完成（2026-12-19）；P16 非 UTF-8 文本手动切换显示编码已完成（2026-12-19）；P17–P20 文件结构剪贴板、系统剪贴板互通与快捷键已完成（2026-12-20）；P21 移动最后子节点还原文件节点已完成（并入 P13，2026-12-20）；P22 工具栏刷新当前文档已完成（2026-12-20）；P23 图片插入入口与位图剪贴板（阶段 1–2）已完成（2026-12-23）；P24 选区显示 Markdown 标记已完成（2026-12-23）；P4 基础行内语法高亮与 VS Code 默认基础高亮扩展均已完成（2026-12-20）；P5/P6 已暂缓（2026-12-19，见下文）；进入实现前必须补里程碑/ADR 和验证范围，并经项目所有者确认。

| 编号 | 候选需求 | 前置条件 | 状态 |
| --- | --- | --- | --- |
| P4 | [代码文件源码模式语法高亮（VS Code 默认基础高亮扩展）](milestones/P4-code-syntax-highlighting.md) | 基础行内高亮（ADR-0030，2026-12-20）与 VS Code 默认基础高亮扩展（ADR-0031，2026-12-20）均已完成：声明式规则/跨行状态、更细 scope 类别与明暗主题 token，保持 Markdown/Wysiwyg/Untitled 边界、只读约束、对比度与 10 MB 性能预算 | 已完成（2026-12-20） |
| P5 | 非等宽/比例字体与 fallback 的完整 WYSIWYG 排版 | 统一渲染/布局源（扩展前缀测量或引入 shaping）；比例字体不得用近似宽度验收 | 暂缓（2026-12-19，见下文） |
| P6 | CJK / 无 italic 字形的真正倾斜 | 依赖 P5 的 shaping/合成斜切；见下文 | 暂缓（依赖 P5） |
| P7 | [行内图片](milestones/P7-inline-images.md)；刷新见 [P7 图片刷新](milestones/P7-image-refresh.md) | 第一/二阶段与刷新已完成；行内图片复用既有图片安全/缓存与布局槽 | 已完成（2026-12-18） |
| P8 | [WYSIWYG 结构化编辑毫秒级增量](design/wysiwyg-incremental.md)；[P8 块级增量重解析](milestones/P8-incremental-wysiwyg.md) | 增量解析/布局/meta、差分测试；P8.1–P8.4 已覆盖叶子/容器/表格窗口重解析、块级分析缓存与单块撤销；P8.0 已拆分为 P14 | 已完成（2026-12-19） |
| P11 | [图片查看页签](milestones/P11-image-viewer-tabs.md) | 复用 P7 图片校验与 M8 标签/会话；图片只读、无编辑/保存 | 已完成（2026-12-16） |
| P12 | [节点提升引用同步与回退解析](milestones/P12-node-reference-sync.md) | 提升时重写被提升文档自身相对引用并同步打开标签；其他文档旧路径回退解析，不改写其他文件 | 已完成（2026-12-16） |
| P13/P21 | [删除或移出最后子节点时还原文件节点](milestones/P13-folder-demotion.md) | 删除或剪切/拖拽移出文件夹节点唯一子节点后，仅剩隐藏笔记时还原为同级文件节点、删除空目录并同步引用、标签、树与快捷键目标；失败警告不回滚；旧目录链接回退 | 已完成（2026-12-16；移动扩展 2026-12-20） |
| P14 | [块相对坐标与分块行存储](milestones/P14-chunked-row-storage.md) | 分块行存储、块相对坐标、Fenwick/前缀索引、`Row` 访问器迁移与内存复核；普通段落回车 10 MB p95 约 0.1 ms（目标 <3 ms 达成） | 已完成（2026-12-19） |
| P15 | [非 UTF-8 文本只读显示](milestones/P15-non-utf8-readonly.md) | 识别 UTF-16/GBK/Big5/Shift_JIS/EUC-JP/EUC-KR/Windows-125x/ISO-8859 等并固定 Source 只读；保存/另存为/编辑拒绝且原字节不变；少量非法字节替代警告；重载/会话/恢复重识别；正常 UTF-8 路径不回归 | 已完成（2026-12-19） |
| P16 | [非 UTF-8 文本手动切换显示编码](milestones/P16-encoding-switch.md) | 非 UTF-8 只读页签可手动切换受支持遗留编码与恢复自动识别；不改源字节/只读/模式，手动解码始终显示并告警；读取失败保留原视图；切换标签/重开/重载/会话恢复恢复自动识别；状态栏可键盘操作并覆盖译名 | 已完成（2026-12-19） |
| P17–P20 | [文件结构剪贴板、系统剪贴板互通与快捷键](milestones/P17-folder-clipboard.md) | 文件夹/文件节点右键复制/剪切/粘贴、Markdown 文件节点子节点提升与回滚、系统文件管理器↔应用双向仅复制文件剪贴板与内部来源快照优先级；文件结构 Ctrl+C/X/V 复用菜单动作，Delete 复用右键删除确认流程并保留编辑器文本快捷键 | 已完成（2026-12-20；Delete 扩展 2026-12-20） |
| P22 | [工具栏刷新当前文档](milestones/P22-refresh-document.md) | 保存按钮旁刷新按钮重新读取当前已保存文本标签磁盘内容；干净文档保持视口重载，脏文档复用未保存修改对话框与外部修改保护，未保存/图片禁用，读取失败保留缓冲区 | 已完成（2026-12-20） |
| P23 | [图片插入入口与位图剪贴板](milestones/P23-image-insert.md) | 插入菜单多选图片、未保存文档先另存为、剪贴板位图编码 PNG 写入 `assets/`、粘贴优先级与限制；不包含拖放、可配置资产目录与撤销清理 | 已完成（2026-12-23，阶段 1–2） |
| P24 | [选区显示 Markdown 标记](milestones/P24-selection-markers.md) | 非空选区覆盖的 Markdown 元素显示完整语法（块前缀、成对行内标记、链接/图片源码、脚注/引用定义前缀），未接触元素与只读预览/Source 保持隐藏；布局仅重排受影响行并走增量行通知，独立图片行选中显示源码；不改文档/历史/剪贴板 | 已完成（2026-12-23） |

规则：

- 不得静默放开 `file:`、UNC 或系统默认程序；本地链接继续沿用 ADR-0015/ADR-0016/ADR-0020/ADR-0021 的分类、锚点与节点变更回退规则；
- P5/P6 暂缓（见下文），P5 未实现前只保留非等宽警告，P6 不单独实现；P7 不加载远程/`data:`/HTML，第二阶段只处理文件管理器复制的图片文件；P7 刷新不引入文件监视或后台轮询，图片解码绕过 Slint 路径缓存（ADR-0022）；P23 位图剪贴板只接受系统剪贴板 RGBA 位图并编码 PNG 写入 `assets/`，粘贴顺序固定为图片文件 → 位图 → 文本，不读取远程/`data:`/`file:`/UNC 路径（ADR-0032）；
- 新增语言必须先通过 `tests/i18n_catalog.rs` 覆盖检查；
- P8 增量路径不得绕过唯一解析实现：窗口重解析结果必须与全量重建逐行/逐 span 一致（差分测试），原始 HTML、定义/front matter、未闭合容器与无法保证一致的边界继续回退全量重建；分析缓存必须与全文 `analyze_source` 一致，无法证明一致的窗口丢弃缓存并回退全文分析（ADR-0024、ADR-0025）。
- P14 分块行存储保持唯一实现：全局行坐标经 `RowStore` 块内数据与 Fenwick 前缀索引计算，调用方通过 `RowView`/布局访问器读取；新增/修改编辑路径必须保持与全量重建逐行一致，块拆分不得留下空块或超过上限的块，表格网格仍使用文档绝对坐标并在局部编辑时平移（ADR-0026）。
- P24 选区标记显隐只改变显示与软换行：`visible_markers_for_selection` 是选区相交规则唯一实现，布局只重排可见标记变化的行；只读预览、Source、表格单元格保持原规则，不修改文档/历史/剪贴板，选择变化不得触发整表模型重置（ADR-0033）。

### P14：块相对坐标与分块行存储（P8.0 拆分，已完成）

P8.1–P8.4 已交付窗口级重解析、容器/表格增量、块级分析缓存与单块撤销；剩余块相对坐标、Fenwick/前缀和索引与分块行存储从 P8 拆出为候选 P14，现已完成（2026-12-19，见 [P14 分块行存储与块相对坐标](milestones/P14-chunked-row-storage.md) 与 [ADR-0026](decisions/ADR-0026-chunked-row-storage.md)）。`RowStore` 按块保存行与行宽，`Row` 改用块相对坐标并通过 `RowView`/布局访问器暴露全局坐标；10 MB 普通段落回车 p95 约 0.1 ms（原约 9.5 ms，目标 <3 ms 达成），`Row` 216 B（原 240 B），10 MB 打开工作集峰值约 267.9 MB（同机优化前约 280.4 MB）。基准与口径见 `doc/verification.md` 7.2。

### P6：CJK / 无 italic 字形的真正倾斜

Cascadia Mono 与常见 CJK fallback 没有 italic face，Slint 1.18 的 `Text` 也没有 skew/shear，因此当前 italic 对 CJK 只靠色调区分。目标是在不使用 WebView 的前提下提供可见且稳定的倾斜/合成斜切，保持 advance、基线、光标、选区与 IME 不变；实现前需补 ADR 与验证基线。现状见 `doc/known-limitations.md` 第 2 节。

### P5/P6 暂缓说明（2026-12-19）

项目所有者评估后决定暂缓 P5 及依赖它的 P6，不投入实现；P4 后于同日按 ADR-0030 完成独立实现，不改变 P5/P6 暂缓结论。收益集中于手动选择比例字体的排版精度与 CJK 真正倾斜，默认等宽字体路径已可用且非等宽警告保留；实现需直接依赖 parley 并复刻 Slint 私有 shaping 配方（Slint 1.18.1 未公开 shaping/text layout API，`fontique` 特性标记为 unstable），同时迁移 `core`/`ui_bridge` 的大面积网格几何。性能与内存风险高：临时 parley 探针估算全量 shaping 后 1 MB 打开超过 500 ms、10 MB 打开约 5.5 s（目标 <3 s）、10 MB rewrap 由约 5.11 ms 升至数秒，缓存 advance 还会挤压 300 MB 工作集上限；且验收不允许用近似宽度，需额外建立与 Slint 绘制一致的自动化对比。

重新评估的触发条件：Slint 提供公开且稳定的 shaping/文本布局/光标位置 API，不再需要复刻私有配方；出现明确要求比例字体精确交互或 CJK 真倾斜的真实用户需求；或并行/紧凑缓存/按需布局等优化使耗时与内存回到门禁预算内。届时先补 ADR 与里程碑再进入实现。
