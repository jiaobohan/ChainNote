# P24 选区显示 Markdown 标记

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-23；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（v1.0 之后；不改变 v1.0 范围与发布门禁） |
| 依赖 | W1、W2、W4 |
| 关联决策 | [ADR-0033](../decisions/ADR-0033-selection-markers.md) |

## 1. 目标

Wysiwyg 中光标附近的 Markdown 标记原本只在活动行显隐；用户选中跨多段文本时，选区覆盖到的 Markdown 元素（标题/列表/引用等块前缀、粗体/删除线/行内代码等成对标记、链接与图片源码、脚注与引用定义前缀）也显示完整语法，未接触的元素保持隐藏。选区收拢或取消后恢复原有规则；只读预览与 Source 保持原有行为，文档内容、撤销历史、保存与剪贴板语义不变。

## 2. 范围

包含：

- `core::wysiwyg::visible_markers_for_selection` 按选区与行内范围的相交关系返回完整 Markdown 元素标记；块前缀、任务框、引用/脚注/链接定义、图片、脚注引用与内联样式沿用既有标记配对规则；
- `WysiwygLayout` 记录选区并新增 `set_marker_selection` / `set_marker_focus` / `marker_selection`，只重排可见标记集合发生变化的行，保留 `set_active_caret` 现有调用；`rewrap` 与局部编辑后的选择状态保持/回退规则同步；
- 布局仅对受影响行重排通过既有增量 `ListView` 通知更新，不重置整表；选区落在编辑行之外时局部编辑回退全量重建，避免留下过期标记换行；
- `ui_bridge::wysiwyg` 渲染、点击/命中测试、光标与测量前缀几何统一使用“光标 + 选区”的可见标记；选区覆盖独立图片行时显示源码，只读预览仍显示缩略图/占位；选区状态在重建、光标同步与选区更新路径接入；行 DTO 的 `text` 仅携带当前可视行源码切片，不复制整行长文本；
- 用户指南、已知限制、roadmap、ADR、CHANGELOG 与验证记录同步。

不包含：

- 只读预览、Source 模式或表格单元格（沿用各自现有渲染与选区规则）显示隐藏标记；
- 多光标/多不连续选区、选中后整段切换为 Source、或把标记并入选区复制文本（复制/剪切继续按源范围输出 Markdown，纯文本复制继续去掉标记）；
- 改写文档字节、历史、保存、剪贴板或链接/脚注语义；
- 引入依赖、WebView、后台 I/O 或文件监视。

## 3. 验收项

验收项由自动化测试与质量门禁覆盖；每个验收项对应下表的测试或命令。

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P24-AC1 | 选区只显示相交 Markdown 元素的完整标记：块行前缀显示、未接触的内联粗体/链接保持隐藏、空选区不显示；脚注引用与引用/脚注定义前缀显示；图片/任务前缀等沿用既有显隐边界 | `cargo test --lib core::wysiwyg::tests::selection_reveals_markers_of_touched_constructs_only`；`cargo test --lib core::wysiwyg::tests::selection_reveals_footnote_and_reference_definition_prefixes` |
| P24-AC2 | 选中行按可见标记重新软换行，未选中行保持；宽度 rewrap 保留选区标记；选区收拢后恢复隐藏标记换行 | `cargo test --lib core::wysiwyg::tests::selection_markers_rewrap_selected_rows_and_clear_when_collapsed` |
| P24-AC3 | 非光标选区行渲染显示 Markdown 标记，未接触行与只读预览隐藏；选区覆盖独立图片行显示源码、只读预览保持缩略图/占位 | `cargo test --bin chainnote ui_bridge::wysiwyg::tests::selection_reveals_markers_on_non_caret_rows_only_when_touched`；`cargo test --bin chainnote ui_bridge::wysiwyg::tests::selecting_a_standalone_image_row_shows_its_source_unless_read_only` |
| P24-AC4 | 多行选区标记变化按受影响行发出增量行增删/刷新，不重置 `ListView` 模型，选中行行模型显示完整源码 | `cargo test --bin chainnote ui_bridge::wysiwyg::tests::selection_marker_wrap_change_notifies_multiple_rows_without_reset` |
| P24-AC5 | 跨多段选区端到端显示各段 Markdown 标记且不修改文档字节，收拢选区后恢复渲染文本 | `cargo test --bin chainnote ui_bridge::tab_behavior_tests::selecting_multiple_paragraphs_reveals_markdown_markers_without_editing` |
| P24-AC6 | 既有 Wysiwyg/Source/表格/图片/IME/只读、设置与全量测试不回归；通用门禁通过；1 MB 局部编辑/换行基准在回归阈值内 | `cargo test --all-targets`；`scripts/check.sh` / `scripts/check.ps1`；`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 edit_1mb_incremental_layout rewrap_1mb local_selection_replace_1mb`（数据见 `doc/verification.md` 7.2） |
| P24-AC7 | 超长单行/长段落软换行大量可视行的选区几何不再退化为平方级；单行查询只计算请求的可视行并与全行分段一致 | `cargo test --lib core::wysiwyg::tests::single_line_selection_segment_matches_full_row_segments`；`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 selection_geometry_on_long_wrapped_row_stays_bounded` |
| P24-AC8 | 行 DTO 文本仅为当前可视行切片，超长单行段落的每个可视行不再复制整行源文本，避免复制粘贴/重建时内存耗尽崩溃 | `cargo test --bin chainnote ui_bridge::wysiwyg::tests::wrapped_row_dto_text_is_bounded_to_the_visual_line` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib core::wysiwyg::tests::selection_reveals_markers_of_touched_constructs_only
cargo test --lib core::wysiwyg::tests::selection_reveals_footnote_and_reference_definition_prefixes
cargo test --lib core::wysiwyg::tests::selection_markers_rewrap_selected_rows_and_clear_when_collapsed
cargo test --lib core::wysiwyg::tests::single_line_selection_segment_matches_full_row_segments
cargo test --bin chainnote ui_bridge::wysiwyg::tests::selection_reveals_markers_on_non_caret_rows_only_when_touched
cargo test --bin chainnote ui_bridge::wysiwyg::tests::selecting_a_standalone_image_row_shows_its_source_unless_read_only
cargo test --bin chainnote ui_bridge::wysiwyg::tests::selection_marker_wrap_change_notifies_multiple_rows_without_reset
cargo test --bin chainnote ui_bridge::wysiwyg::tests::wrapped_row_dto_text_is_bounded_to_the_visual_line
cargo test --bin chainnote ui_bridge::tab_behavior_tests::selecting_multiple_paragraphs_reveals_markdown_markers_without_editing
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 selection_geometry_on_long_wrapped_row_stays_bounded
cargo test --all-targets
```

## 5. 边界记录

- 选区只改变显示与软换行；文档字节、撤销/重做、保存、复制/剪切的 Markdown 输出与查找/替换源范围不变。
- 只读预览、Source 模式与表格单元格保持原有行为；只读预览中选区不显示普通行 Markdown 标记，独立图片行保持缩略图/占位。
- 拖选期间标记显隐随选区即时绘制，软换行与行高在松开鼠标后按最终选区增量重排；拖选结束前保持既有防行回收的延迟策略。
- 选区高亮/命中几何使用按可视行的局部宽度计算，避免长段落全选时对每个可视行从行首重新扫描；旧实现的平方级卡顿已由 P24-AC7 覆盖。
- 完整行为边界见 `doc/known-limitations.md` 第 3 节，操作说明见 `doc/user-guide.md` 第 3 节。
