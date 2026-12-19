# P8 WYSIWYG 结构化编辑毫秒级增量

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（P8.1–P8.4，2026-12-19；归档快照，状态与验证记录以 `doc/roadmap.md` 为准；P8.0 已由 P14 完成（2026-12-19）） |
| 目标版本 | 后续版本（不阻塞当前发布） |
| 依赖 | W1、W2、W3、S1、W5、P7 |
| 关联决策 | [ADR-0024](../decisions/ADR-0024-incremental-block-reparse.md)、[ADR-0025](../decisions/ADR-0025-incremental-containers-analysis.md)、[增量方案](../design/wysiwyg-incremental.md) |

## 1. 目标

把 WYSIWYG 中常见结构性编辑从整篇 Markdown 解析、全量布局与行模型重置，改为只重解析并替换受影响的块窗口；容器与表格结构编辑同样保持增量；outline/字数等 meta 按顶层块缓存并在本地编辑后增量更新；单块撤销保持局部更新目标。结果必须与全量重建逐行逐 span（分析结果逐项）一致，无法保证一致的编辑回退全量重建或全文分析。

## 2. 范围

已完成：

- **P8.1 叶子块窗口重解析**：单行局部快路径拒绝编辑后，按空行边界取编辑所在的最小完整块窗口（跨空行编辑纳入两侧相邻块），只对窗口源码调用现有 Markdown 解析与布局构建，再把窗口行拼接回原布局；仅接受顶层叶子行/叶子块（段落、标题、分隔线、独立图片、空行）。
- **P8.2 容器与表格增量**：窗口扩展支持列表、引用、代码块与表格（递归校验嵌套块）；表格重算后平移网格、续接表索引并校正边界 `table_after`/`table_add_row`；`LayoutEdit.tables_changed` 驱动 UI 刷新只读范围与每表滚动偏移；`apply_structural_edit` 的表格结构命令先走局部增量路径。原始 HTML 块、引用式链接定义、脚注定义、front matter、未闭合围栏与跨空行列表缩进边界继续回退全量重建。
- **P8.3 块级分析缓存**：`core::analysis::AnalysisCache` 按顶层块维护并行偏移/字数/相对 outline 数组；`apply_window` 只替换窗口块并平移后续块；`WysiwygLayout::analysis_edit_window` 提供与全文块范围一致的分析窗口（含尾随空行与换行分隔符，限制 2048 行/64 KiB）；UI 桥接按文档 serial/revision 缓存并在本地编辑时同步推进，`refresh_document_meta` 命中缓存时跳过全文解析，`apply_document_meta` 在 outline 形状不变时保留模型条目并重映射折叠起始偏移。无法证明一致的窗口丢弃缓存并回退全文分析。
- **P8.4 单块撤销与宽度缓存**：结构编辑与撤销共用同一局部增量布局与缓存更新路径，不重置行模型；`Row` 热字段重排、行/宽度向量预留少量容量余量、布局维护并行 `row_widths: Vec<f32>` 使 `content_width` 收缩扫描不再逐行计算；未引入 chunked text/rope（实测单块撤销已达标）。
- 修正有序列表项空白状态变化时单行快路径未回退解析的问题。

拆分说明：

- 原 **P8.0（块相对坐标、Fenwick/前缀和索引与分块行存储）** 不在 P8 范围，已拆分为候选 **P14**，并已于 2026-12-19 完成（见 [P14 分块行存储与块相对坐标](P14-chunked-row-storage.md)、`doc/roadmap.md` 第 8 节与 `doc/verification.md` 7.2）；P8 交付时普通段落回车 10 MB p95 约 9.5 ms（目标 <3 ms），P14 后约 0.1 ms 已达标。
- 原始 HTML 块、引用式链接定义、脚注定义、front matter 与超大窗口（>2048 行或 >64 KiB）仍回退全量重建/全文分析；超大单个容器不含在 P2 的毫秒目标承诺内。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P8-AC1 | 叶子块内的 Markdown 标记、行内分隔符与段落内跨行编辑走块级增量重解析，布局结果与全量重建逐行/逐 span 一致，包括重复标记插入与活动光标换行 | `core::wysiwyg::tests::local_edit_incremental_leaves_and_fallback_boundaries`、`core::wysiwyg::tests::random_structural_edits_match_full_rebuild`、`core::wysiwyg::tests::repeated_marker_insertion_in_a_paragraph_matches_full_rebuild`、`core::wysiwyg::tests::block_reparse_preserves_active_caret_wrapping`、`core::wysiwyg::tests::random_plain_edit_sequences_match_full_rebuild` |
| P8-AC2 | 列表、引用、代码块与表格结构/内容编辑走块窗口重解析，布局与全量重建一致；表格网格/索引/边界取得一致；原始 HTML、引用/脚注定义、front matter、未闭合围栏与跨空行列表缩进边界回退全量重建；有序列表空白项变化正确回退 | `core::wysiwyg::tests::block_reparse_containers_and_tables_match_full_rebuild`、`core::wysiwyg::tests::block_reparse_falls_back_for_definitions_raw_html_and_boundaries`、`core::wysiwyg::tests::local_table_chrome_edits_match_full_rebuild`、`core::wysiwyg::tests::emptying_an_interrupting_ordered_list_item_reparses`、`tests/table_rendering.rs` |
| P8-AC3 | 块级/容器/表格编辑只通知受影响行，不重置行模型；表格结构变化同步刷新只读缓存与每表滚动偏移模型 | `ui_bridge::wysiwyg::tests::block_reparse_edit_notifies_without_resetting_the_model`、`ui_bridge::wysiwyg::tests::local_edit_notifies_rows_without_resetting_the_model`、`tests/wysiwyg_editing.rs`、`tests/wysiwyg_roundtrip.rs` |
| P8-AC4 | 10 MB 下段落结构编辑 p95 <5 ms、容器结构编辑 p95 <10 ms、表格结构编辑 p95 <10 ms（超大容器除外） | `cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 structural_edit_ structural_container_edit_10mb structural_table_edit_10mb` |
| P8-AC5 | 块级分析缓存与全文分析一致；本地编辑后 10 MB meta 更新 p95 <10 ms；缓存失配/不支持窗口回退全文分析而不返回错误数据 | `core::analysis::tests::analysis_cache_from_doc_matches_full_analysis`、`core::analysis::tests::analysis_cache_tracks_local_edits_like_full_analysis`、`core::analysis::tests::random_cache_edits_match_full_analysis_when_accepted`、`ui_bridge::analysis_cache_tests::shared_analysis_cache_advances_through_local_edits`、`cargo test --release --test m7_performance -- --ignored --nocapture --test-threads=1 incremental_analysis` |
| P8-AC6 | 单块撤销 10 MB p95 <5 ms，布局与分析缓存恢复到与原文一致，视口/行模型不回归 | `cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 undo_block_edit_10mb`、`tests/wysiwyg_editing.rs::undo_preserves_the_viewport_and_avoids_a_full_row_model_reset`、`tests/wysiwyg_editing.rs::undo_change_drives_the_incremental_layout_edit` |
| P8-AC7 | 通用质量门禁通过（口径与命令见 `doc/verification.md` 第 1 节） | `scripts/check.ps1`、`scripts/check.sh` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib wysiwyg
cargo test --lib analysis_cache
cargo test --test wysiwyg_editing --test wysiwyg_roundtrip --test table_rendering --test p7_inline_images
cargo test --bin chainnote analysis_cache_tests
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 structural_edit_ structural_container_edit_10mb structural_table_edit_10mb undo_block_edit_10mb
cargo test --release --test m7_performance -- --ignored --nocapture --test-threads=1 incremental_analysis
```

## 5. 自动化测试

自动化测试与门禁仍需执行；每个验收项对应第 3 节的测试、门禁或基准命令。性能数据以 `doc/verification.md` 7.2 为准。

## 6. P8.0 拆分与后续优化计划（P14 已完成）

- 拆分去向：块相对坐标、Fenwick/前缀和索引、分块行存储已从 P8 拆出为 P14，并已于 2026-12-19 完成（见 [P14 分块行存储与块相对坐标](P14-chunked-row-storage.md) 与 `doc/roadmap.md` 第 8 节）。以下为 P8 交付时的历史差距与计划记录。
- P8 交付时差距：普通段落回车 10 MB p95 约 9.5 ms（目标 <3 ms）；普通单行插入/删除约 2.2 ms 已达标。
- 原因：行仍存储为单一 `Vec<Row>`，在文档中部/前部插入新行需要移动约半数 `Row`（10 MB 文档约 108 MB）并平移后续行的源码偏移、顶部坐标与视觉行号；`Row` 的绝对字段被约 600 处核心与 UI 代码直接读取，无法仅靠局部缓存规避。
- 优化计划（后续独立里程碑/ADR）：分块行存储 + 块相对坐标 + 前缀索引；为 `Row` 热字段提供布局级访问器并迁移调用点；迁移后重新评估 P14 目标与内存口径。
- 该项不影响 P8.1–P8.4 验收，也不阻塞当前发布；`doc/verification.md` 7.2 已记录差距。
