# W3 表格渲染证据

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。

- 日期：2026-11-08
- 平台：Windows 11 x64（当前开发机）
- 构建：debug（GUI 截图）、release（门禁/构建）
- 范围：W3 表格网格渲染 + 快速增行/增列 + 删除表体行/表头列 + 框选清空/结构删除/表头提升/整表删除/Ctrl+A 整表选择 +
  单元格 Wysiwyg 内联编辑（光标/选区/IME/Tab/Enter/行内格式/管道转义）；Source 仍可编辑原始 Markdown
- 补充（2026-11-08）：增加整行/整列删除（`⋯` 菜单、快捷键、框选结构删除）与
  矩形框选清空/结构删除；表头行、分隔行和仅剩一列时受保护
- 补充（2026-11-09）：新增行/列样式按参考图改为 16 px 操作条带与居中 `+`；
  右侧条带纵向贯穿整表，下方条带水平铺满表格，两者默认隐藏、悬停显示
- 补充（2026-11-15）：普通单元格文本编辑改走局部布局路径（只重解析当前表格
  行并更新列宽/表格宽度/滚动几何）；1 MB 约 0.04–0.05 ms p95、10 MB 约
  0.12 ms p95。含链接/引用式链接/图片、padding/管道、分隔行、跨格和增删行列仍回退全量。
  证据见 [`PERF-phase2`](../PERF-phase2/README.md)
- 补充（2026-11-11）：自动换行开启时每张表格拥有独立底部横向滚动条与偏移；
  拖动滚动条、横向滚轮或 `Shift+滚轮` 只平移当前表格；单元格光标自动滚入可视区；
  切换标签重置偏移；关闭自动换行仍恢复编辑区横向滚动
- 补充（2026-12-04）：修复多个表格同时显示“新增行”条带。悬停状态由窗口级
  `bool` 改为悬停行索引，`table-after` 条带边框与 `+` 只出现在当前悬停行；
  `table_actions_are_wired_in_the_ui` 断言不再回退为文档级开关（W3-AC15）
- 补充（2026-12-04）：表格下方紧邻行按 `Backspace` 不再误报只读占位。空白分隔行
  删除该行自身的换行；紧贴表格的普通行行首与表格末尾虚拟空行静默无操作，表格字
  节不变（W3-AC25）

## 1. 自动化门禁

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo test --all-targets` | 通过 |
| `cargo build --release` | 通过 |

新增/相关测试：

- `tests/table_rendering.rs`
  - `layout_attaches_grid_geometry_to_table_rows`
  - `each_table_gets_its_own_index_and_scrollbar_row`
  - `header_only_table_puts_the_scrollbar_on_its_header_row`
  - `wide_table_uses_a_per_table_scroll_slice_when_word_wrap_is_on`
  - `fitting_table_has_no_per_table_scroll_when_word_wrap_is_on`
  - `quick_add_row_and_column_are_single_undoable_controller_edits`
  - `add_column_preserves_quote_prefix_and_alignment`
  - `adding_a_row_rebuilds_the_table_with_the_new_physical_line`
  - `list_table_header_and_body_share_the_same_indent`
  - `nested_table_fixture_renders_quote_and_list_tables`
  - `table_add_row_control_uses_the_blank_line_or_last_row_fallback`
  - `table_cell_edits_and_formatting_share_controller_history`
  - `remove_row_and_column_are_single_undoable_controller_edits`
  - `clear_cell_rectangle_is_one_undoable_controller_edit`
  - `enter_after_a_header_creates_a_table_as_one_undoable_edit`（表头行末尾
    Enter 自动创建分隔行、空表体行并定位光标；一次撤销恢复）
  - `full_row_and_column_selection_edits_are_single_undoable_transactions`
  - `table_actions_are_wired_in_the_ui`
- `src/core/wysiwyg.rs` 单元格编辑单元测试
  - `incomplete_table_prefix_is_an_editable_paragraph`（孤立 `|` 是普通可编辑
    段落，不进入只读范围）
  - `incomplete_table_prefix_after_a_table_is_not_readonly`（表格后的孤立 `|`
    不继承已结束表格的只读状态）
  - `local_edit_on_incomplete_table_prefix_matches_full_rebuild`（在管道前缀
    后继续输入走增量布局，结果与全量重建一致）
  - `enter_on_a_completed_header_starts_a_table`（表头末尾 Enter 生成分隔行/
    空表体行，支持无尾管道和转义管道，光标在首格）
  - `table_header_enter_keeps_quote_and_list_continuation_prefixes`（引用/列表/
    嵌套前缀保留）
  - `table_header_enter_requires_complete_header_text`（空表头、无前导管道、
    光标不在行尾时不自动创建）
  - `table_cell_editing_geometry_and_navigation`
  - `table_cell_visible_click_skips_markers`
  - `table_cell_marker_snap_is_scoped_to_the_cell`
  - `table_cell_raw_text_and_links_are_available_for_editing`
  - `trailing_space_in_a_table_cell_stays_editable`（单元格末尾空格后光标随空格
    右移、删除/Tab/粘贴仍留在本单元格，下一字符把空格变成正常内容）
- `src/ui_bridge/wysiwyg.rs` 活动单元格 DTO 测试
  - `table_cell_editing_exposes_active_raw_spans_and_selection`
  - `table_cell_hidden_input_keeps_a_typed_trailing_space`（隐藏 IME 文本只包含
    用户刚输入的空格，不吞并表格原有 padding；预编辑前缀包含该空格以便锚定
    IME 框，普通活动单元格 spans 仍不因 padding 偏移）
- `src/app/editor_controller.rs` 只读缓存测试
  - `incomplete_table_prefix_is_not_in_the_readonly_cache`（空行输入 `|` 后不会
    被控制器只读缓存拦截）
  - `table_cell_padding_stays_editable_after_a_typed_space`
- `src/core/markdown/table.rs` 单元测试
  - 物理行/单元格范围/对齐、引用前缀增行、无首尾管道表格增列、空表 no-op
  - `remove_row_deletes_only_a_body_line`（表头/分隔行拒绝删除）
  - `remove_row_preserves_quote_and_list_prefixes`
  - `remove_row_at_eof_removes_the_preceding_newline`
  - `remove_column_updates_header_delimiter_and_body`
  - `remove_column_handles_first_last_and_ragged_rows`（单列表格最后一列拒绝删除）
  - `remove_column_preserves_quote_list_prefix_and_escaped_pipes`
  - `remove_rows_deletes_a_contiguous_body_block`
  - `remove_full_rows_promotes_the_next_body_row_for_header_selection`
  - `remove_full_rows_header_plus_body_promotes_the_next_remaining_row`
  - `remove_full_rows_all_rows_removes_the_table`
  - `remove_full_rows_preserves_quote_and_list_prefix_when_promoting`
  - `remove_table_removes_the_block_and_keeps_surrounding_text`
  - `remove_columns_removes_a_contiguous_column_block`
  - `cell_selection_maps_a_rectangular_drag`
  - `clear_cells_empties_only_the_selected_rectangle`
  - `clear_cells_spans_header_body_and_keeps_the_delimiter`
  - `clear_cells_preserves_quote_prefix_and_markdown_markers`
  - `clear_cells_on_empty_cells_is_a_noop`
  - `cell_text_escapes_pipes_and_flattens_newlines`
- `ui/controls.slint`：共享 `HoverAction` 边缘控制、`Icons.plus`/`Icons.minus`、
  深色圆角 tooltip；`ui/theme.slint` 新增 `tooltip-background`/`tooltip-text`
  token（浅/深色各 42 个颜色 token）。
- `src/ui_bridge/wysiwyg.rs` 单元测试
  - `table_rows_expose_rendered_cells_without_raw_pipes`（含列表表格只给表头一个项目符号）
  - `table_add_column_action_spans_the_table`（新增列条带纵向贯穿整张表，锚定
    最后一行表体；表头-only 表格锚定表头行）
  - `table_delete_actions_follow_the_caret_row_and_column_count`（菜单启用状态：
    表头只开列删除、表体开行/列删除、分隔行/非表格关闭、单列表格不开列删除）
  - `table_rectangle_selection_highlights_every_selected_cell`（矩形内所有格整格高亮，
    单格内普通文本选区仍用局部高亮）
  - `table_selection_delete_mode_promotes_full_rows_and_columns`（整行→删行/
    提升表头、整列→删列、整表→删表、部分选区→清空）
  - `table_grid_lookup_uses_the_live_source_line`
  - `table_scroll_reveals_only_off_screen_carets`（屏外光标只平移当前表的最小偏移；
    可见光标不改变滚动位置；过期偏移按当前上限钳制）
  - `backspace_on_the_line_below_a_table_does_not_report_read_only`（表格下方空白
    行删除自身换行；普通行行首/末尾虚拟空行静默无操作）

## 2. GUI 冒烟

使用 `spikes/capture-window.ps1` / `spikes/click-window.ps1` 捕获 Windows 窗口；
点击坐标为窗口坐标，`PrintWindow(PW_RENDERFULLCONTENT)` 截图；悬停截图使用
`capture-window.ps1 -HoverX/-HoverY`（`SetCursorPos` 后等待 tooltip 出现）。

| 截图 | 内容 |
| --- | --- |
| [`table-render.png`](table-render.png) | `fixtures/markdown/tables.md`：浅灰网格、透明表头、30 px 行高、表头/对齐、行内代码、转义管道、emoji、宽表；默认不显示操作条带 |
| [`table-hover-column.png`](table-hover-column.png) | 悬停表格右侧中部：出现 16 px 宽、纵向贯穿表格的新增列条带，`+` 位于表格垂直中点；tooltip “在右侧新增列” |
| [`table-hover-row.png`](table-hover-row.png) | 悬停表格下方空白行：出现 16 px 高、水平铺满表格的新增行条带与居中 `+`；tooltip “在下方新增行” |
| [`table-add-row.png`](table-add-row.png) | 点击下方 `+`，空表体行追加到表格末尾；`Ctrl+S` 保存后文件新增 `|  |  |  |  |` |
| [`table-add-column.png`](table-add-column.png) | 点击表格右侧居中 `+`，末尾新增空列，分隔行同步新增 `---` |
| [`table-delete-header-protected.png`](table-delete-header-protected.png) | 光标在表头行时按 `Ctrl+Shift+Backspace`（菜单/快捷键入口）：显示“表头行/分隔行不能删除”，文件不变；表头整行框选删除见 `table-header-promote.png` |
| [`table-delete-last-column-protected.png`](table-delete-last-column-protected.png) | 单列表格按 `Ctrl+Shift+Delete`：显示“表格至少保留一列”，文件不变 |
| [`table-cell-selection.png`](table-cell-selection.png) | 拖拽框选表体 2×2 单元格：矩形内所有单元格整格高亮，状态栏显示选区字符数 |
| [`table-clear-selection.png`](table-clear-selection.png) | 框选 2×2 后按 `Delete`、`Ctrl+S`：只清空选中格内容，其余列/行、管道和对齐行不变 |
| [`table-full-row-delete.png`](table-full-row-delete.png) | 框选表体一整行（全部列）后按 `Delete`、`Ctrl+S`：整行结构删除 |
| [`table-full-column-delete.png`](table-full-column-delete.png) | 框选表头到末行的整列（全部行）后按 `Delete`、`Ctrl+S`：整列结构删除，剩余对齐标记保留 |
| [`table-header-promote.png`](table-header-promote.png) | 框选表头整行后按 `Delete`、`Ctrl+S`：下一表体行提升为新表头，旧表头/被提升行移除，分隔行保留 |
| [`table-delete-all.png`](table-delete-all.png) | 框选整张表（所有行+所有列）后按 `Delete`、`Ctrl+S`：整张表块删除，周围内容保留 |
| [`table-ctrl-a-delete.png`](table-ctrl-a-delete.png) | 表格内 `Ctrl+A` 选中整表后按 `Delete`、`Ctrl+S`：整表删除，周围内容保留 |
| [`table-cell-edit.png`](table-cell-edit.png) | 点击表体单元格输入 `X`，活动单元格显示光标，`Ctrl+S` 后源码为 `aX` |
| [`table-enter-create.png`](table-enter-create.png) | 在空行输入 `| a | b |` 后按 Enter：自动生成分隔行和空表体行，光标进入首个表体单元格；继续输入 `x` 并保存 |
| [`table-cell-markers.png`](table-cell-markers.png) | 点击含 `**a**` 的单元格输入 `X`，活动单元格显示原始 `**aX**` 标记，保存后仍为粗体 |
| [`table-cell-preedit.png`](table-cell-preedit.png) | `CHAINNOTE_WYSIWYG_PREEDIT=你好` 调试预览：预编辑框出现在单元格光标处 |
| [`table-hscroll.png`](table-hscroll.png) | `fixtures/markdown/table-wide.md` 在 800×600：超宽表底部出现独立横向滚动条，较窄表没有；普通段落仍软换行 |
| [`table-hscroll-panned.png`](table-hscroll-panned.png) | 拖动第一张表的滚动条后：只有第一张表平移，第二张表保持原偏移，证明每表独立维护滚动状态 |

表格边缘只保留右侧/下方各一个居中 `+`；删除行/列通过 `⋯` 菜单、
`Ctrl+Shift+Backspace` / `Ctrl+Shift+Delete` 或框选结构删除完成。GUI 冒烟还验证了：

- 表格右侧悬停时出现一条纵向贯穿表格的 16 px 条带与垂直居中 `+`，下方悬停时
  出现一条水平铺满表格的 16 px 条带与水平居中 `+`；表体行/表头不显示
  边缘 `−` 删除按钮；
- `Ctrl+Shift+Backspace` / `Ctrl+Shift+Delete` 作用于光标所在行/列，保存结果与
  菜单删除一致；
- 表头行/分隔行删除被拒绝并提示，单列表格的最后一列删除被拒绝并提示，文件不变；
- 拖拽框选 2×2 单元格后按 `Delete`，保存的临时文件只清空该矩形内单元格内容；
- 框选表体一整行（全部列）后按 `Delete`，保存的临时文件删除整行结构；
- 框选表头到末行的整列（全部行）后按 `Delete`，保存的临时文件删除整列结构，
  剩余列对齐标记保留；
- 框选表头整行时提升下一表体行为新表头；框选整张表（所有行+所有列）时删除
  整张表；表格内 `Ctrl+A` 选中整表后 `Delete` 同样删除整表，再次 `Ctrl+A`
  回到全文选择；单列表格全选也按整表删除处理；
- `Ctrl+Z` 一次恢复后 `Ctrl+S` 的临时文件与原始 fixture 完全一致；`Ctrl+X` 先复制再删除；
- `⋯` 菜单包含“删除当前行/删除当前列”及快捷键提示，非表格光标下两项禁用。

GUI 冒烟结论：

- 表格显示为浅灰网格，表头透明且与正文同字重（显式 Markdown 粗体仍保留），30 px 行高，居中/右对齐列生效；
- 空行输入 `| a | b |` 后按 Enter 自动生成 `| --- | --- |` 分隔行与空表体行，光标进入首格；
  保存后为 `|  x|  |`（空单元格的表格 padding 被保留），表格重新解析为两列；
- 表头不再强制 600 字重；表头内的 `**粗体**` 仍按 Markdown 语义加粗，表头与表体
  仍通过顶部边框/分隔行区分；
- 默认不显示操作条带；悬停时表格右侧出现 16 px 宽、纵向贯穿表格的新增列条带，
  中央只有一个 `+`；表格下方出现 16 px 高、水平铺满表格的新增行条带，中央
  只有一个 `+`；均使用深色圆角 tooltip；表体行/表头不显示边缘 `−` 删除按钮；
- 右侧/下方 `+` 均可点击；点击后操作条带立即消失，不需要把鼠标移回旧按钮再移开；
- 增行/增列/删除表体行/删除列/框选清空后状态栏变为“已修改”，`Ctrl+S` 保存的
  Markdown 可重新解析；
- `Ctrl+Z` 一次可撤销增列（保存后文件与原始 `fixtures/markdown/tables.md` 完全一致）；
- 表格不再显示“只读占位”徽标或黄色只读背景；
- 单元格可点击输入/删除，活动单元格显示原始 Markdown 标记，非活动单元格显示富文本；
- 点击可见粗体/行内代码/链接文字不会插入标记内部；Home/End、左右箭头不进入标记区；
- Tab/Shift+Tab、Enter、上下方向键在单元格间导航；输入/粘贴 `|` 写成 `\|`，
  换行折叠为空格；单元格内加粗、链接、撤销/保存通过；
- 引用/列表内表格保留前缀，单元格编辑不跳出容器；
- 800×600 下 `fixtures/markdown/table-wide.md` 的第一张超宽表显示独立底部滚动条，
  拖动后只有该表内容平移，第二张表保持原样；普通段落仍按视口软换行；
- 真实微软拼音组合/提交仍待项目所有者复核（W3-AC14）；预编辑布局已用
  `CHAINNOTE_WYSIWYG_PREEDIT=你好` 调试预览截图验证。

## 3. 已知限制

- 跨格框选支持复制原文；部分选区 `Delete` 清空内容，整行/整列 `Delete` 删除结构，表头整行提升下一表体行，整表框选删除整表；跨格批量输入/粘贴暂不支持。
- 表头行的菜单/快捷键删除仍受保护；框选表头整行会提升下一表体行。分隔行和仅剩一列时不能结构删除，整行/整列框选时退化为清空内容。
- 活动单元格显示原始 Markdown 标记；IME 预编辑较长时可能被单元格宽度裁切，
  提交后列宽按原始 Markdown 重新计算。
- 表格内链接的 Ctrl+点击打开沿用现有链接路径，尚未单独做 GUI 证据。
- 表格单元格的删除线用弱化色表示，暂不绘制贯穿线（普通 Wysiwyg 行仍绘制）。
- 任务列表项内的表格只显示项目符号，任务标记仍在 Source 编辑。
- 查找命中会滚动到表格并激活对应单元格；框选矩形会整格高亮所有选中单元格。
- 列宽拖动、合并单元格、对齐菜单不在 W3 范围；hover/菜单的表头行删除仍受保护，整表删除用框选全表或切到 Source。
- 新增行/列条带的 tooltip 使用 Slint 内置 Tooltip；表格后方内容较近时可能
  遮住一部分下方内容，不影响条带点击与增行/增列结果。
- 自动换行开启时，表格横向滚动条画在最后一条非分隔行的底部；表格高度超过
  视口时需先滚到表格末尾才能看到该滚动条。表格不参与软换行；关闭自动换行后
  恢复编辑区横向滚动。

## 4. 2026-11-11 单元格选区 IME 组合替换

- 选中活动单元格内的文字后开始中文组合输入时，预编辑从选区起点显示并隐藏旧
  文字；取消组合恢复原选区，提交后按一次替换事务撤销。普通 Wysiwyg 行同步
  修复（见 `doc/evidence/W1/README.md` 第 21 节）。
- 自动化覆盖：`ui_bridge::wysiwyg::tests::ime_composition_hides_the_selected_cell_text`；
  真实微软拼音复核仍待项目所有者执行。
- 2026-11-12：待处理选区提交也按隐藏输入的前后缀截取提交文本，选中文字与
  提交文字存在重合字符时不再丢失（见 `doc/evidence/W1/README.md` 第 22 节）。

## 5. 2026-12-04 表格内 Ctrl+A 逐级选择

- 表格单元格内 `Ctrl+A` 改为逐级扩展：第一次选中当前单元格内容（去掉管道与
  padding；空单元格直接跳过），第二次选中整表，第三次回到全文选择；右键菜单
  “全选”使用同一顺序，`⋯ → 选中整表` 仍只选整表。
- 自动化覆盖（Windows x86_64 开发机）：
  - `ui_bridge::wysiwyg::tests::select_all_in_a_table_cell_walks_cell_table_document`；
  - `ui_bridge::wysiwyg::tests::select_all_outside_a_table_selects_the_document`；
  - `ui_bridge::wysiwyg::tests::select_all_skips_an_empty_table_cell_and_selects_the_table`。
- `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 与 release 构建通过。
- GUI 手工复核（单元格 → 整表 → 全文、右键菜单“全选”、空单元格）已通过
  （2026-12-04，项目所有者，当前平台；无肉眼可见回归，未附截图）。
