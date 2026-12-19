# ADR-0025：WYSIWYG 容器/表格增量与块级分析缓存（P8.2–P8.4）

| 项目 | 内容 |
| --- | --- |
| 状态 | accepted |
| 日期 | 2026-12-19 |
| 关联 | [P8 块级增量重解析](../milestones/P8-incremental-wysiwyg.md)、[ADR-0024](ADR-0024-incremental-block-reparse.md)、[增量方案](../design/wysiwyg-incremental.md) |

> **后续更新（2026-12-19）**：本决策拆出的 P14 已由 [ADR-0026](ADR-0026-chunked-row-storage.md) 完成分块行存储、块相对坐标与 Fenwick 前缀索引；10 MB 普通段落回车 p95 约 0.1 ms（目标 <3 ms 达成）。本文保留 P8.2–P8.4 决策时的记录。

## 背景

P8.1（ADR-0024）只覆盖叶子块的窗口级重解析：列表、引用、代码块与表格结构编辑仍回退整篇重建，`apply_structural_edit` 的表格命令绕过了局部路径；outline/字数 meta 仍在防抖后整篇 `parse + analyze`；单个内容收缩编辑会为了重算 `content_width` 遍历所有行；普通单行插入还会因 `Vec<Row>` 无余量而触发重分配。设计文档 P8 的 P2/P3/P4 目标尚未达成。

## 决策

1. **容器与表格纳入块窗口（P2）**：`is_incremental_window_row` 与 `block_is_incremental` 允许列表、引用、代码块与表格（递归校验嵌套块）；仍拒绝 front matter、引用式链接定义、脚注定义与原始 HTML 块；新增保护：窗口后存在未闭合围栏或原始 HTML 块时用哨兵解析回退，历史或新列表窗口后存在缩进块时回退，窗口前列表与新窗口缩进首行仍回退。表格行按窗口重算后平移网格到文档坐标、续接 `table_index`、修正 `table_count`，并校正窗口边界的 `table_after` / `table_add_row`；`LayoutEdit.tables_changed` 让 UI 桥接刷新只读范围缓存与每表滚动偏移模型，`apply_structural_edit` 先尝试局部增量路径再回退全量重建。
2. **块级分析缓存（P3）**：`core::analysis::AnalysisCache` 按顶层块保存并行数组（起止偏移、字数、相对块起点的 outline 条目）；字数用与 `preview_text`/`count_words` 相同的块文本构造，保证跨样式 run 的词不会被拆开计数。`AnalysisCache::apply_window` 只替换窗口内块并按字节差平移后续块，遇到全局定义、脚注、front matter、未闭合容器或块越界时返回 `false`。`WysiwygLayout::analysis_edit_window` 以空行边界取窗口并包含窗口后的空行与换行分隔符（使独立解析的块范围与全文一致），超过 2048 行或 64 KiB 的窗口返回 `None`。UI 桥接的 `Shared` 按（文档 serial, revision）保存缓存：重建时用已解析文档构建，`refresh_document_meta` 命中缓存时不再整篇解析，本地编辑在 `try_apply_local_edit` 中同步推进缓存，任何不匹配都丢弃缓存并回退全文分析。`apply_document_meta` 在 outline 形状不变时保留 `outline_model` 条目，只按索引重映射折叠集合的起始偏移。
3. **撤销、宽度缓存与行存储预热（P4 与 P0 部分）**：结构编辑与撤销都复用同一局部增量路径，单块撤销目标通过局部布局与缓存更新达成；`Row` 的坐标/高度热字段重排到结构体前部并给行与宽度向量预留少量余量；布局维护与 `rows` 同步的 `row_widths: Vec<f32>`，所有编辑路径更新对应条目，收缩 `content_width` 时扫描紧凑宽度数组而不是逐行计算。该改动不改变 Markdown/解析/光标/选区/撤销语义。
4. **不引入 rope/chunked text（P4 范围收敛）**：实测单块撤销在 10 MB 下已低于 5 ms 目标，文档文本仍由控制器单一 `String` 持有；设计文档 P4 的“视实测引入 chunked text/rope”不触发，留待后续有实测需求时再评估。
5. **P8.0 拆分为候选 P14**：分块行存储、块相对坐标与 Fenwick/前缀索引不纳入 P8，从 P8 拆出为候选 P14（未排期）；普通段落回车在 10 MB 下仍为 `Vec<Row>` 行插入与后续行字段平移（见 `doc/verification.md` 7.2 与 `doc/roadmap.md` P14 的差距记录与优化计划）。ADR-0024 的绝对坐标模型保持有效。

## 备选方案

| 方案 | 拒绝原因 |
| --- | --- |
| 容器/表格继续全量重建 | 10 MB 结构编辑约 0.6 s，无法达到 P2 的 <10 ms 目标 |
| 表格命令留在 `apply_structural_edit` 的全量重建路径 | 增删行列、清空/整表删除等常用表格操作仍会重置行模型 |
| `AnalysisCache` 直接用 run 文本逐段计词 | 词可以跨样式 run 边界（`push_runs` 只在块末补空格），会得到偏大的字数；改为复用块文本构造再 `count_words` |
| 收缩 `content_width` 时逐行调用 `row_right_edge` | 每行需访问多个缓存行，10 MB 下约 5 ms；并行 `row_widths` 数组把扫描降到约 0.2 ms |
| 为达成原 P0（现 P14）回车目标立即引入分块行存储和访问器重构 | 需要改动约 600 处绝对坐标访问与 UI 桥接，风险远大于当前局部编辑收益；先记录差距与计划，作为后续独立里程碑 |

## 后果

- 容器与表格结构编辑进入局部路径：10 MB 列表结构编辑 p95 约 1.4 ms、表格结构编辑 p95 约 0.15 ms（目标 <10 ms），见 `doc/verification.md` 7.2。
- 本地编辑后的块级 meta 更新 10 MB p95 约 3.7 ms（目标 <10 ms）；含全局定义、脚注、front matter、未闭合容器或超大块窗口的文档仍回退全文解析。
- 单块撤销 10 MB p95 约 1.4 ms（目标 <5 ms）；普通单行插入/删除 p95 约 2.2 ms 已达 <3 ms 目标；普通段落回车仍约 9.5 ms，未达到 <3 ms 目标，已拆分为候选 P14 并记录在验证基线与 P8 里程碑第 6 节。
- 额外内存：每行 4 B 的 `row_widths`（10 MB 文档约 1.9 MB）与每顶层块的分析缓存条目；行容量预留少量余量以避免插入时整表重分配。
- 原始 HTML 块、引用/脚注定义与 front matter 邻域仍走全量重建；片段窗口无法证明与全文一致时缓存会被丢弃而非返回错误结果。
