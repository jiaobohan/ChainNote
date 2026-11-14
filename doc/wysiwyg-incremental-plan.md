# Wysiwyg 结构化编辑毫秒级增量方案（候选，未排期）

> 日期：2026-11-15
>
> 状态：**方案记录，未实现**。本文描述把 10 MB 文档的 Markdown 标记、列表/引用/
> 代码/表格结构编辑从当前的约 0.8 s 降到毫秒级的架构、实施顺序、验收目标和风险。
> 不改变 W2/W3/M9 的验收状态，也不承诺进入 v1.0。
>
> 关联：[performance-bottlenecks.md](performance-bottlenecks.md)、
> [verification.md](verification.md) 7.0、W2/W3/S1 路标与证据。

## 1. 当前成本

2026-11-15 第三阶段后，10 MB 文档的结构化编辑仍会触发全量路径：

| 步骤 | 10 MB 成本 | 位置 |
| --- | ---: | --- |
| `markdown::parse` | 约 213–220 ms | `core::markdown::parse` |
| 全量 `WysiwygLayout` | 约 396–450 ms | `WysiwygLayout::build_owned_with_font_wrap` |
| 全量 analysis（outline/字数） | 约 128 ms | `EditorController::analysis` / `refresh_document_meta` |
| 后续行绝对坐标平移 | 约 23 ms（普通回车局部路径） | `WysiwygLayout::apply_local_edit` |
| `ListView` reset + 绘制 | 额外开销 | `WysiwygRowsModel::reset` |

当前触发全量重建的典型编辑：

- Markdown 标记字符：`*`、`_`、`~`、反引号、`[`、`]`、`<`、`&`、`\`、`|`、
  `=`、`!`、`#`；
- 列表/引用/代码块/表格的结构编辑、有序列表重排；
- 格式化、缩进、链接、撤销/重做、跨行粘贴；
- 表格内 `|` 转义、链接/引用式链接/图片单元格、padding/分隔行/跨格编辑。

普通输入、普通段落回车、普通表格单元格和单 span 选区替换已经有局部路径；
其中普通回车仍需约 23 ms，因为它要遍历更新后续所有行的
`source_start/end/top/visual_start`。

## 2. 结论

要在 10 MB 上稳定做到毫秒级，必须从“整篇文档 + 每行绝对坐标”改为
**块级增量模型**。仅继续在 `apply_local_edit` 里加特判，无法消除：

1. 全文 `markdown::parse`；
2. 全量 `WysiwygLayout`；
3. 全量 analysis；
4. O(行数) 的绝对偏移/视觉行更新；
5. `notify.reset()`。

目标架构：

```text
文本缓冲（String 或分块/rope）
  └─ BlockIndex：有序块索引 + 前缀和（Fenwick/order-statistics）
       └─ Block：源码范围、解析模型、行布局、outline/字数
            └─ Row：block_id + 块内相对偏移/相对 top/visual
```

## 3. 目标架构

### 3.1 块相对坐标

- `Row` 不再保存全文 `source_start/end/top/visual_start`，改为
  `BlockId + block-local offset/top/visual`。
- 全局源码偏移、顶部、视觉行号通过 `BlockIndex` 的前缀和按需计算。
- 编辑后只更新受影响块和索引的 O(log n) 节点；不再遍历 56 万行。
- UI/控制器仍使用绝对 `usize` 偏移；由访问器完成映射，保持现有 API 语义。

### 3.2 块级解析缓存

- 维护 `BlockLayout { parsed_block, rows, height, visual_lines, outline, word_count }`。
- 编辑时只重新解析“脏块窗口”，其他块复用。
- `MarkdownDoc` 从“每次全量构建”变为可增删替换的块集合。

### 3.3 块级布局缓存

- 脏块重新生成 `Row`，行索引只替换该块对应的行区间。
- `WysiwygRowsModel` 只收到局部 `row_added/removed/changed`，不 reset。
- 现有 `LayoutEdit.inserted_visual`/`table_rows` 的局部通知思路推广为
  “脏块视觉区间”。

### 3.4 块级 meta

- 每个块维护 outline/字数；全局统计通过块索引合并。
- 编辑后只更新脏块，不再在 200 ms 后全文 parse + analyze（10 MB 约 345 ms）。

### 3.5 文本与行索引

`Document::replace_range` 目前在 10 MB `String` 上复制尾部，`LineIndex` 也会平移
后续行。若目标稳定 <2 ms，需要：

- 分块文本缓冲（例如 64 KB chunk）或 rope/piece table；
- 块内行索引；
- 或先接受约 1–2 ms 的 String/LineIndex 成本，优先去掉行遍历和全量
  parse/layout。

## 4. 增量解析的脏窗口

| 编辑 | 脏窗口 |
| --- | --- |
| 段落内输入 `*`、`**`、`[]`、反引号 | 当前段落块 |
| 段落回车/合并 | 当前块 + 相邻块（可能产生新块） |
| 列表项回车/缩进/编号 | 当前 list + 受影响项；有序列表重排只重算该 list |
| 引用内编辑 | 当前 quote 子树或受影响子块 |
| 表格单元格 | 当前表格块（现已约 0.1 ms） |
| 代码围栏内编辑 | 当前 fence 块 |
| Setext 标题 | 当前标题 + 下划线行 |
| 跨行粘贴/选区格式 | 覆盖的所有脏块，按块数线性 |
| 引用式链接定义 | 定义块 + 引用该 label 的块（维护 label→块索引） |
| 全选替换 / Replace All | 全文，仍约 0.6–0.8 s，属于合理例外 |

`pulldown-cmark` 本身不支持增量解析；对脏窗口源码重新 parse 即可。窗口通常只有
几行到几十行，成本远低于全文。窗口边界必须保守，不能截断列表/引用/表格/围栏。

## 5. 回车 23 ms 的消除

当前 `apply_local_edit` 的回车路径会：

```text
插入 Row
→ 遍历后续所有行：
   source_start/end += 1
   top += height_delta
   visual_start += visual_delta
```

10 MB / 56 万行约 23 ms。块相对坐标后：

- 行只保存块内 `local_top/local_visual`；
- 全局值由 `BlockIndex` 的 Fenwick 前缀和得到；
- 插入/拆分块只更新 O(log n) 节点；
- `ListView` 视觉索引 → 行/块通过同一索引查询。

预计普通段落回车可降到 **1–3 ms**。

## 6. 实施顺序与验收目标

### P0：块相对坐标（最低风险）

1. 引入 `BlockId` 和块级索引（Fenwick 维护 source/top/visual 前缀）。
2. `Row` 改为块内相对坐标；提供 `absolute_source_start()` 等访问器。
3. 把 `apply_local_edit` 的后续行遍历改成块索引更新。

验收：

- 10 MB 普通回车/删除/插入 p95 **<3 ms**；
- 光标、选区、滚动、IME、撤销、查找、表格滚动不回归；
- 增量结果与全文重建逐行一致。

### P1：段落级增量 parse + layout

1. 按顶层块缓存 `parsed_block + rows`。
2. 覆盖“段落/标题内 Markdown 标记输入”和“普通段落回车”。
3. `rebuild_inner` 只用于跨块结构变化或解析失败回退。

验收：

- 10 MB 输入 `**bold**`、行内链接、行内代码 p95 **<5 ms**；
- 块内 Markdown 标记不再触发全文 parse/layout；
- 失败可无损回退全文重建。

### P2：列表/引用/代码/表格结构

1. 脏窗口扩展到 list/quote/fence/table 子树。
2. 有序列表重排只重建该 list。
3. 表格结构操作只重建当前表（单元格已局部）。

验收：

- 10 MB 列表回车/缩进、引用续行 p95 **<10 ms**（超大容器除外）；
- 表格增删行列只重建当前表；
- W3 的 padding/转义/撤销/IME 语义不变。

### P3：块级 meta

1. 每块维护 outline/word count，Fenwick 合并。
2. 编辑后只更新脏块，不再 200 ms 后全文 parse + analyze。

验收：

- 10 MB 停顿后 meta 更新 **<10 ms**；
- outline 折叠状态、当前章节高亮、字数/阅读时间与全文分析一致。

### P4：文本/行索引与撤销

1. 视 P0–P3 后的实测决定是否需要 chunked text/rope。
2. 历史记录保存脏块快照，撤销/重做只恢复受影响块。
3. 避免 `notify.reset()`，保留 ListView 行高/滚动缓存。

验收：

- 10 MB 单块撤销/重做 **<5 ms**；
- 多块事务按脏块数线性；
- 滚动锚点、IME、选区不跳变。

## 7. 预期效果与边界

| 场景 | 目标（10 MB） |
| --- | ---: |
| 段落内 Markdown 标记 | 1–5 ms |
| 普通段落回车/合并 | 1–3 ms |
| 列表/引用小块结构编辑 | 2–10 ms |
| 表格单元格 | 0.1–0.5 ms |
| 块内格式化/撤销 | 2–10 ms |
| 跨多块粘贴/格式 | 按脏块数线性，可能 10–50 ms |
| 打开 10 MB | 仍约 0.6 s |
| Replace All / 全选替换 | 仍约 0.6–0.8 s |
| 引用式链接定义变更 | 可能回退全文 |

**不承诺**：10 MB 的全文操作、超大的单个列表/引用容器、首次打开仍会是百毫秒级；
这些需要流式解析、后台预计算或更彻底的 rope/piece-table 文本层。

## 8. 正确性与风险

这是比第一至第三阶段更大的架构改动，必须用差分测试保证：

- 随机编辑序列：增量结果必须与全文 `parse + build` 逐行/逐 span 完全一致；
  以现有 `core::wysiwyg::tests::random_plain_edit_sequences_match_full_rebuild`
  为起点扩展结构化编辑；
- 字节精确：Markdown 源文本、表格 padding、列表编号、引用前缀不能被增量路径
  改写；
- 覆盖 IME、选区、拖选、滚动锚点、撤销/重做、Tab 切换；
- 增量失败必须能无损回退全文重建，不能出现“布局和文档不一致”；
- 块索引/缓存的内存开销必须仍满足 M9 ≤300 MB（当前 10 MB 峰值 250.3 MB）；
- 引用式链接定义、超大容器、跨块粘贴等复杂场景允许回退，但必须有明确日志/
  测试，不能静默降级。

## 9. 相关代码位置

- 全文 parse：`src/core/markdown/parse.rs`（`pulldown-cmark`）。
- 全量 layout：`src/core/wysiwyg.rs`（`build_*`、`layout_parts_owned`、
  `from_parts`）。
- 局部编辑及后续行平移：`src/core/wysiwyg.rs`（`apply_local_edit`、
  `apply_local_table_edit`、`apply_local_newline`、`shift_tables_from`）。
- 全量重建入口：`src/ui_bridge/wysiwyg.rs`（`rebuild_inner`、
  `after_document_change`）。
- 行模型与通知：`src/ui_bridge/wysiwyg.rs`（`WysiwygRowsModel::reset`、
  `notify_local_edit`）。
- meta：`src/ui_bridge/mod.rs`（`refresh_document_meta`）与
  `src/app/editor_controller.rs`（`analysis`）。
- 文本/行索引：`src/core/document.rs`（`Document::replace_range`、`LineIndex`）。
- 基准：`tests/wysiwyg_performance.rs`、`tests/m9_performance.rs`。

## 10. 决策与状态

- 本文只记录方案，不排期、不改变 v1.0 范围，也不把 W2/W3/S1 标记为已验收；
- 进入实现前必须先完成 P0 的坐标/索引设计与差分测试基线，并评估内存；
- 若只选择一个小切口，优先做 **P0 + P1（段落标记与普通回车）**：它能在不改
  Markdown 语义的前提下，把最常见的 10 MB 结构化编辑从秒级降到毫秒级；
- 列表/引用/代码/表格结构、meta、撤销与文本层可后续分阶段推进。
