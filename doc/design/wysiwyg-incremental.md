# Wysiwyg 结构化编辑毫秒级增量方案（候选，未排期）

> 日期：2026-11-15
>
> 状态：**方案记录，未实现**。目标是把 10 MB 文档的结构编辑从约 0.8 s 降到
> 毫秒级；不改变 W2/W3/M9 的验收状态，也不承诺进入 v1.0。
>
> 关联：[verification.md 7.2](../verification.md)、W2/W3/S1 证据。

## 1. 当前成本（10 MB）

| 步骤 | 成本 |
| --- | ---: |
| `markdown::parse` | 约 213–220 ms |
| 全量 `WysiwygLayout` | 约 396–450 ms |
| 全量 analysis（outline/字数） | 约 128 ms |
| 后续行绝对坐标平移 | 约 23 ms（普通回车局部路径） |
| `ListView` reset + 绘制 | 额外开销 |

触发全量重建的典型编辑：Markdown 标记字符、列表/引用/代码/表格结构、格式化、
链接、撤销/重做、跨行粘贴。普通输入、普通段落回车、普通表格单元格和单 span
选区替换已有局部路径，但普通回车仍需约 23 ms，因为要更新后续所有行的绝对坐标。

## 2. 结论

毫秒级必须从“整篇文档 + 每行绝对坐标”改为**块级增量模型**，不能继续在
`apply_local_edit` 里加特判。需要消除：全文 parse、全量 layout、全量 analysis、
O(行数) 绝对偏移/视觉行更新、`notify.reset()`。

目标结构：

```text
文本缓冲（String 或分块/rope）
  └─ BlockIndex：有序块索引 + 前缀和（Fenwick/order-statistics）
       └─ Block：源码范围、解析模型、行布局、outline/字数
            └─ Row：block_id + 块内相对偏移/相对 top/visual
```

## 3. 目标架构

- `Row` 不再保存全文 `source_start/end/top/visual_start`，改为
  `BlockId + block-local offset/top/visual`；全局值由 `BlockIndex` 前缀和计算。
- 编辑只更新受影响块和索引的 O(log n) 节点；UI/控制器仍使用绝对 `usize`，
  由访问器映射，保持现有 API 语义。
- 按块缓存 `BlockLayout { parsed_block, rows, height, visual_lines, outline,
  word_count }`；编辑时只重新解析脏块窗口，其他块复用。
- `MarkdownDoc` 从“每次全量构建”变为可增删替换的块集合。
- 只在跨块结构变化或解析失败时回退 `rebuild_inner`。

## 4. 增量边界

- 先做块相对坐标与块索引；普通回车/删除/插入只更新索引和受影响块。
- 段落/标题内 Markdown 标记输入、普通段落回车走块级 parse + layout。
- 脏窗口逐步扩展到 list/quote/fence/table 子树；有序列表重排只重建该 list，
  表格增删行列只重建当前表。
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

每阶段验收都必须覆盖：光标、选区、滚动、IME、撤销、查找、表格滚动不回归；
增量结果与全文重建逐行/逐 span 一致；失败可无损回退全文重建。

## 6. 预期与边界

目标：段落标记 1–5 ms、普通回车 1–3 ms、列表/引用小块 2–10 ms、表格单元格
0.1–0.5 ms、块内格式化/撤销 2–10 ms；打开 10 MB 仍约 0.6 s，全文 Replace All
仍约 0.6–0.8 s。不承诺全文操作、超大单容器首次打开达到毫秒级。

## 7. 正确性与风险

- 随机编辑差分测试：增量结果与全文 `parse + build` 逐行/逐 span 一致；
- Markdown 源文本、表格 padding、列表编号、引用前缀不得被增量路径改写；
- 增量失败必须无损回退；块索引/缓存内存仍满足 M9 ≤300 MB（当前峰值 250.3 MB）；
- 复杂场景回退必须有明确测试，不能静默降级。

## 8. 状态

- 只记录方案，不排期、不改变 v1.0 范围；
- 进入实现前先完成 P0 坐标/索引设计与差分测试基线，并评估内存；
- 若只选一个小切口，优先 P0 + P1（段落标记与普通回车）。
