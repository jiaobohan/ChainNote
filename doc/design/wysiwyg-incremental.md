# Wysiwyg 结构化编辑毫秒级增量方案（P8.1–P8.4、P14 已完成）

> 日期：2026-11-15 状态：**P8.1–P8.4 已完成（2026-12-19）；P14 分块行存储与块相对坐标已完成（2026-12-19）**。目标是把 10 MB 文档的结构编辑从约 0.8 s 降到毫秒级；不改变 W2/W3/M9 的验收状态，也不承诺进入 v1.0。关联：[verification.md 7.2](../verification.md)。

## 1. 初始成本（2026-11-15 设计基线，10 MB）

当前性能基线与测量口径见 [`verification.md` 7.2](../verification.md)；本节只保留设计时的编辑路径记录。

触发全量重建的典型编辑：Markdown 标记字符、列表/引用/代码/表格结构、格式化、链接、撤销/重做、跨行粘贴。普通输入、普通段落回车、普通表格单元格和单 span 选区替换已有局部路径，但普通回车仍需更新后续所有行的绝对坐标。P8 与 P14 已完成后的当前指标见 `verification.md` 7.2。

## 2. 结论

毫秒级必须从“整篇文档 + 每行绝对坐标”改为**块级增量模型**，不能继续在 `apply_local_edit` 里加特判。需要消除：全文 parse、全量 layout、全量 analysis、O(行数) 绝对偏移/视觉行更新、`notify.reset()`。

目标结构：

```text
文本缓冲（String 或分块/rope）
  └─ BlockIndex：有序块索引 + 前缀和（Fenwick/order-statistics）
       └─ Block：源码范围、解析模型、行布局、outline/字数
            └─ Row：block_id + 块内相对偏移/相对 top/visual
```

## 3. 目标架构

- `Row` 不再保存全文 `source_start/end/top/visual_start`，改为 `BlockId + block-local offset/top/visual`；全局值由 `BlockIndex` 前缀和计算。
- 编辑只更新受影响块和索引的 O(log n) 节点；UI/控制器仍使用绝对 `usize`，由访问器映射，保持现有 API 语义。
- 按块缓存 `BlockLayout { parsed_block, rows, height, visual_lines, outline, word_count }`；编辑时只重新解析脏块窗口，其他块复用。
- `MarkdownDoc` 从“每次全量构建”变为可增删替换的块集合。
- 只在跨块结构变化或解析失败时回退 `rebuild_inner`。

## 4. 增量边界

- 先做块相对坐标与块索引；普通回车/删除/插入只更新索引和受影响块。
- 段落/标题内 Markdown 标记输入、普通段落回车走块级 parse + layout。
- 脏窗口逐步扩展到 list/quote/fence/table 子树；有序列表重排只重建该 list，表格增删行列只重建当前表。
- 每块维护 outline/字数，编辑后只更新脏块；不再 200 ms 后全文 parse + analyze。
- 引用式链接定义、超大单个容器、跨块粘贴允许回退全文，但必须有日志/测试。

## 5. 实施顺序与目标

| 阶段 | 内容 | 10 MB 目标 |
| --- | --- | --- |
| P0 | 块相对坐标、Fenwick 索引、后续行更新改索引 | 回车/删除/插入 p95 <3 ms |
| P1 | 段落级增量 parse + layout，覆盖段落标记 | 行内标记 p95 <5 ms |
| P2 | 列表/引用/代码/表格结构脏窗口 | 结构编辑 p95 <10 ms（超大容器除外） |
| P3 | 块级 outline/字数 meta | meta 更新 <10 ms |
| P4 | 视实测引入 chunked text/rope、脏块撤销、避免 reset | 单块撤销 <5 ms |

每阶段验收都必须覆盖：光标、选区、滚动、IME、撤销、查找、表格滚动不回归；增量结果与全文重建逐行/逐 span 一致；失败可无损回退全文重建。

## 6. 预期与边界

目标：段落标记 1–5 ms、普通回车 1–3 ms、列表/引用小块 2–10 ms、表格单元格 0.1–0.5 ms、块内格式化/撤销 2–10 ms；打开 10 MB 仍约 0.6 s，全文 Replace All 仍约 0.6–0.8 s。不承诺全文操作、超大单容器首次打开达到毫秒级。

## 7. 正确性与风险

- 随机编辑差分测试：增量结果与全文 `parse + build` 逐行/逐 span 一致；
- Markdown 源文本、表格 padding、列表编号、引用前缀不得被增量路径改写；
- 增量失败必须无损回退；块索引/缓存内存仍满足 M9 内存目标（见 `doc/verification.md` 7.1）；
- 复杂场景回退必须有明确测试，不能静默降级。

## 8. 状态

- P8.1 已交付（2026-12-19）：[P8 块级增量重解析](../milestones/P8-incremental-wysiwyg.md)、[ADR-0024](../decisions/ADR-0024-incremental-block-reparse.md)。叶子块（段落/标题/分隔线/独立图片）内的 Markdown 标记与段落内跨行编辑按空行边界取最小完整窗口重解析并拼接行，复用既有 `LayoutEdit` 与行模型通知；结果与全量重建差分一致，10 MB 段落结构编辑 p95 达到本文件 P1 的 <5 ms 目标（数据见 `verification.md` 7.2）。
- P8.2–P8.4 已完成（2026-12-19，[ADR-0025](../decisions/ADR-0025-incremental-containers-analysis.md)）：列表/引用/代码块与表格进入同一块窗口重解析（表格网格/索引/边界与 UI 只读/滚动状态同步，P2 目标 <10 ms 达成）；`AnalysisCache` 按顶层块增量更新 outline/字数并在 UI 桥接按 serial/revision 缓存（P3 目标 <10 ms 达成）；单块撤销复用局部布局与缓存更新（P4 目标 <5 ms 达成），`row_widths` 并行缓存替代收缩宽度时的逐行扫描；未引入 chunked text/rope。
- P0/P14 已完成（2026-12-19，[ADR-0026](../decisions/ADR-0026-chunked-row-storage.md)、[P14](../milestones/P14-chunked-row-storage.md)）：`WysiwygLayout::rows` 改为按 128 行目标分块的 `RowStore`，`Row` 改为块相对坐标 + Fenwick 前缀索引 + `RowView` 访问器，表格网格与 span 仍用文档绝对坐标；普通段落回车 10 MB p95 约 0.1 ms（原约 9.5 ms，目标 <3 ms 达成），`Row` 216 B（原 240 B），10 MB 打开工作集峰值约 267.9 MB（同机优化前约 280.4 MB）。文本缓冲仍是控制器单一 `String`，未引入 rope；P8 的块窗口重解析与块级分析缓存继续使用既有顶层块窗口。
- 原始 HTML 块、引用/脚注定义、front matter 与超大窗口（>2048 行或 >64 KiB）仍回退全量重建/全文分析。
