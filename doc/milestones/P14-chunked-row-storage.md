# P14 分块行存储与块相对坐标

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-19；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（v1.0 之后；不改变 v1.0 范围与发布门禁） |
| 依赖 | W1、W2、W3、S1、W5、P7、P8 |
| 关联决策 | [ADR-0026](../decisions/ADR-0026-chunked-row-storage.md)、[ADR-0024](../decisions/ADR-0024-incremental-block-reparse.md)、[ADR-0025](../decisions/ADR-0025-incremental-containers-analysis.md) |

## 1. 目标

消除 `WysiwygLayout` 对单一 `Vec<Row>` 的 O(n) 行移动与后续行绝对字段平移：把行按块存储并改用块相对坐标 + Fenwick 前缀索引，把 `Row` 的文档全局坐标访问迁移到布局访问器，使 10 MB 文档普通段落回车 p95 达到 <3 ms，同时不回归 P8 的结构编辑/撤销/分析缓存与 M9 的内存上限。

## 2. 范围

- **分块行存储**：`RowStore` 以 128 行为目标块大小保存 `Row` 与并行的行宽；块超过 256 行拆分，删除后过小相邻块合并（合并不超过 256 行）。
- **块相对坐标**：`Row` 移除 `source_start`/`source_end`/`top`/`visual_start` 全局字段；只保留行文本、样式、高度、视觉行、表格/图片/脚注等本地数据。全局源码偏移、顶部坐标与视觉行号由块内数据与前序块前缀和计算。
- **Fenwick/前缀索引**：块级源码字节跨度、视觉行数、行数使用无符号 Fenwick 树，块级高度使用浮点 Fenwick 树；支持单行修改后的 `O(log blocks)` 点更新和块结构变化后的索引重建。
- **`Row` 访问器迁移**：新增 `RowView<'_>`，`WysiwygLayout::row(index)` 返回带全局坐标解析的行视图；核心、UI 桥接、示例与测试中全局坐标字段访问迁移到 `RowView`/布局访问器。`RowStore::iter_range` 提供带全局坐标的行迭代，保留 `Index<usize>` 只读访问行本地字段。
- **不改变语义**：Markdown 解析、布局测量、光标/选区/IME、表格网格绝对坐标与 `shift_tables_from`、撤销/历史、脏状态与保存路径保持不变；不引入 chunked text/rope，不把 `FontMetrics` 固化进行存储/访问器（为后续 P5 保留替换空间）。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P14-AC1 | 行按块存储；块内坐标经块前缀/ Fenwick 索引解析后与扁平行列表的源码起点/终点、视觉起点、顶部坐标、宽度一致；插入/替换/删除触发块拆分与合并且不留空块或超限块 | `core::wysiwyg::tests::chunked_row_store_splits_merges_and_replaces_with_exact_coordinates` |
| P14-AC2 | 跨多个行块的 WYSIWYG 本地编辑结果与全量重建逐行一致；既有随机编辑/结构编辑差分测试不回归 | `core::wysiwyg::tests::multi_block_incremental_edits_match_full_rebuild`、`core::wysiwyg::tests::random_plain_edit_sequences_match_full_rebuild`、`core::wysiwyg::tests::random_structural_edits_match_full_rebuild`、`core::wysiwyg::tests::block_reparse_containers_and_tables_match_full_rebuild`、`core::wysiwyg::tests::local_table_cell_edits_match_full_rebuild` |
| P14-AC3 | 10 MB 文档普通段落回车 p95 < 3 ms；1 MB 与 10 MB 单行增量输入、块级/容器/表格结构编辑、单块撤销、局部表格编辑与 rewrap 保持既有性能门槛 | `cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 local_enter_10mb local_enter_1mb structural_edit_ structural_container_edit_10mb structural_table_edit_10mb undo_block_edit_10mb local_table_edit_10mb rewrap_10mb edit_1mb_incremental_layout edit_10mb_incremental_layout` |
| P14-AC4 | 10 MB 打开工作集峰值 ≤300 MB 且较 P14 前同机基线下降；`Row` 体积下降；20k 行/10×1MB 标签内存不回归 | `cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1`；记录见 `doc/verification.md` 7.2 |
| P14-AC5 | 块级分析缓存增量结果与全文分析一致，10 MB 元数据增量 p95 <10 ms 不回归 | `core::analysis::tests::random_cache_edits_match_full_analysis_when_accepted`、`cargo test --release --test m7_performance -- --ignored --nocapture --test-threads=1 incremental_analysis` |
| P14-AC6 | 通用质量门禁通过（格式化、clippy、全量测试、release 构建） | `scripts/check.ps1`、`scripts/check.sh` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib chunked_row_store_splits_merges_and_replaces_with_exact_coordinates
cargo test --lib multi_block_incremental_edits_match_full_rebuild
cargo test --lib wysiwyg
cargo test --test wysiwyg_editing --test table_rendering --test wysiwyg_roundtrip
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 local_enter_10mb local_enter_1mb structural_edit_ structural_container_edit_10mb structural_table_edit_10mb undo_block_edit_10mb local_table_edit_10mb rewrap_10mb edit_1mb_incremental_layout edit_10mb_incremental_layout
cargo test --release --test m7_performance -- --ignored --nocapture --test-threads=1 incremental_analysis
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

## 5. 性能与内存记录

当前基线与口径见 `doc/verification.md` 7.2。P14 完成后同机（Windows 11 amd64，release）记录：10 MB 普通段落回车 p95 约 0.10 ms（优化前约 9.9 ms，目标 <3 ms）；10 MB 单行增量布局 p95 约 0.03 ms（优化前约 3.0 ms）；10 MB 单块撤销 p95 约 0.27 ms（优化前约 1.4 ms）；`Row` 216 B（优化前 240 B）；10 MB 打开工作集峰值约 267.9 MB（优化前同机约 280.4 MB），整文打开约 0.63 s（优化前同机约 0.59 s，布局构建阶段约 373 ms 对 337 ms，拆分块分配与索引更新带来约 11% 构建代价）。
