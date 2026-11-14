# 性能第二阶段证据（表格/空行/选区替换/回车局部路径）

> 日期：2026-11-15
> 平台：Windows 11 x64 10.0.26100
> 机器：AMD Ryzen 5 7500F（6C/12T），32 GB RAM
> 工具链：rustc/cargo 1.99.1，release
> 范围：`doc/performance-bottlenecks.md` 中第二阶段的 P0/P1 局部编辑路径
> 关联：W2（软换行）、W3（表格）、S1（Source 虚拟化）

## 1. 本轮改动

1. **表格单元格局部编辑**：`core::wysiwyg::WysiwygLayout::apply_local_table_edit`
   只重建当前表格（`core::markdown::table::TableGrid::with_replaced_row_line`），
   更新单元格 range/padding/列宽/表格总宽、`table_after` 宽度和后续表格的绝对
   range，不重新解析整个文档。一次编辑会通知整张表及其后 `table_after` 空行。
2. **空行首字符局部插入**：顶层空行（不在表格/列表/引用后）输入普通字符时直接
   转为 Paragraph，不重建文档。
3. **选区替换**：单行内、落在同一个非 marker span（或整段纯文本）中的替换
   直接更新 span；跨 run/标记仍回退全量解析。
4. **普通段落回车**：`apply_local_newline` 拆分未格式化顶层段落、空行或任意
   Source 行；处理两半软换行、视觉行插入、后续行偏移、后续表格 range 和
   `ListView` 的插入通知。列表/引用/代码/表格/带格式文本仍回退全量。
5. **配套修正**：`LayoutEdit` 增加 `table_rows`/`inserted_visual`；
   `shift_tables_from` 在任意局部编辑后平移后续表格 grid；
   `EditorController::shift_wysiwyg_readonly_cache` 按 byte delta 平移只读缓存。

## 2. 自动化门禁

```bash
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

结果：`All quality gates passed.`（fmt / clippy `-D warnings` /
`cargo test --all-targets` / `cargo build --release` / release `large_file`）。
摘要见 [`quality-gate.txt`](quality-gate.txt)。

新增/扩展测试：

- `core::wysiwyg::tests`：
  - `local_table_cell_edits_match_full_rebuild`（表头/表体、对齐、无尾管道、
    引用/列表内表格、第二张表平移、带空行表格宽度、行内粗体、尾随空格）；
  - `local_table_cell_edit_rejects_padding_pipes_and_delimiter`；
  - `local_table_cell_edit_falls_back_for_reference_links`；
  - `local_blank_line_first_character_matches_full_rebuild`；
  - `local_selection_replacement_matches_full_rebuild`（纯文本、粗体、链接、
    代码、标题、列表、引用、跨 span 回退）；
  - `local_enter_splits_plain_paragraphs`（首/中/尾、软换行、Source、带格式
    文本回退）；
  - `assert_layout_matches` 现在比较表格 grid/cells/widths、`table_after` 和
    `table_add_row`。
- `ui_bridge::wysiwyg::tests`：
  - `table_local_edit_notifies_every_physical_row`（含 `table_after` 空行）；
  - `wrapped_enter_notifies_at_the_second_half_visual`（软换行拆分的
    row_added/row_removed 语义）。
- `app::editor_controller::tests::readonly_cache_shifts_after_a_local_edit`。

## 3. 性能数据（release）

完整输出见 [`performance.txt`](performance.txt) 与
[`wysiwyg-performance.txt`](wysiwyg-performance.txt)。

| 场景 | 第二阶段前 | 第二阶段后 |
| --- | ---: | ---: |
| 1 MB 表格单元格每键 | 全量重建 ~50 ms | **0.03–0.04 ms p95** |
| 10 MB 表格单元格每键 | 全量重建 ~0.7–0.8 s | **0.07–0.08 ms p95** |
| 1 MB 普通段落回车 | 全量重建 ~50 ms | **2.4–2.8 ms p95** |
| 10 MB 普通段落回车 | 全量重建 ~0.7–0.8 s | **26 ms p95** |
| 1 MB 选区内替换 | 全量重建 ~50 ms | **0.005–0.008 ms p95** |
| 1 MB 普通输入增量 | 0.21 ms p95 | 0.21 ms p95 |
| 10 MB 普通输入增量 | 2.95 ms p95 | 2.95 ms p95 |
| 1 MB 全量重建 p95 | 48–56 ms | 46.6–50.2 ms（W2 50 ms 目标临界） |
| 1 MB 换行全量重建 p95 | 63–67 ms | 64.3 ms |
| 1 MB rewrap p95 | 13–18 ms | 13.0 ms |
| 10 MB 打开 | 680 ms / 309.9 MB | 未受本阶段影响 |

> 这组数字来自单独运行的基准；与 `scripts/check.ps1` 并行运行时，
> 全量重建和换行基准会因 CPU 争用升高到 80–135 ms，不作为结论。

## 4. 快速路径边界

以下情况**不走**局部路径，仍回到 `markdown::parse` + 全量 layout：

- 表格：分隔行、padding/管道、跨单元格/跨行、`|` 转义、含链接/图片
  （参考式链接依赖表外定义）、增删行列/整表操作；
- 空行首字符：空格/制表符开头、列表/引用后、表格后（可能变成表格行）、
  首字符是 Markdown 标记；
- 选区替换：跨 run、跨行、包含 marker、替换文本含 Markdown 标记；
- 回车：列表/引用/代码/表格、带行内格式的段落、非 `"\n"` 的续行编辑
  （如 `> `、`- `）；
- 其他：格式化、撤销/重做、跨行粘贴、标记输入、表格结构化编辑。

## 5. 已知问题

- **10 MB 内存仍超目标**：本阶段未改变行模型或解析模型，工作集峰值仍约
  310–319 MB（M9 目标 ≤300 MB）；第三阶段处理。
- **10 MB 回车仍约 26 ms**：`Vec` 插入和后续行 offset/visual_start 平移是
  O(行数)，不是 Markdown 解析；对 568k 行可接受但仍有感知。
- **局部编辑后的 meta** 仍会在 200 ms 后做完整 parse + analyze
  （1 MB 约 49 ms，10 MB 约 345 ms）；本阶段未改 meta 路径。
- **GUI 手工冒烟未执行**：表格单元格、回车、空行和选区替换的 Slint 模型通知
  已有 headless 测试，但真实窗口/IME/滚动需在 W2/W3 手工验收时复核。
- 表格单元格含行内链接（即使自包含）目前也回退全量；后续可在确认 parser
  自包含后放开。
- 基准与门禁并行运行会争用 CPU；性能数据必须单独运行。

## 6. 复现

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

## 7. 相关位置

- `src/core/wysiwyg.rs`：`apply_local_edit`、`apply_local_table_edit`、
  `apply_local_newline`、`plan_replace_spans`、`shift_tables_from`；
- `src/core/markdown/table.rs`：`TableGrid::with_replaced_row_line`、
  `TableGrid::shifted`；
- `src/ui_bridge/wysiwyg.rs`：`notify_local_edit`、`try_apply_local_edit`；
- `src/app/editor_controller.rs`：`shift_wysiwyg_readonly_cache`；
- `tests/wysiwyg_performance.rs`：本地表格/回车/替换基准。
