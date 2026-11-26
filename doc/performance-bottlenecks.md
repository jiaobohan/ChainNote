# ChainNote 性能瓶颈记录

> 日期：2026-11-26（初版 2026-11-08；2026-11-15 完成第一、二、第三阶段优化；
> 2026-11-26 完成第四阶段换行全量重建优化）
>
> 平台：Windows 11 x64（AMD Ryzen 5 7500F，32 GB RAM；release）；第四阶段复测
> Debian GNU/Linux 13 x86_64（AMD Ryzen 7 7840HS，12 GB RAM；release）
>
> 范围：**第一至第四阶段优化后**的剩余性能瓶颈。第一阶段修复布局二次扫描、
> 复用重建 parse、查找跳转不重建；第二阶段加入表格/空行/选区/回车局部路径；
> 第三阶段处理 10 MB 内存、恢复快照、查找正则、rewrap 基准和图片缓存预算；
> 第四阶段优化 Wysiwyg 换行全量重建与 1 MB 基准样本口径。

## 1. 结论

- 2026-11-15 修复了 2026-11-10 引入的 O(行数 × 行内 run 数) 布局扫描：
  1 MB `parse + layout` 从 **553.9 ms** 降到 **约 47–49 ms**，10 MB 核心打开
  （读 + parse + layout）从 **85.9 s** 降到 **约 625 ms**。
- 第三阶段把 10 MB 工作集峰值从 **309.9–318.7 MB** 降到 **250.3 MB**，
  在本机 headless m9 基准中满足 M9 的 ≤300 MB 目标；`Row` 从 256 B 降到
  224 B，布局 live 从 214.7 MB 降到 188.6 MB。
- 局部路径已覆盖：表格单元格普通文本（1 MB 0.04 ms、10 MB 0.12 ms p95）、
  普通段落回车（1 MB 2.3 ms、10 MB 23.7 ms）、单行选区替换（1 MB 0.007 ms）
  和顶层空行首字符；普通输入增量 1 MB 0.13 ms、10 MB 2.9 ms。
- 恢复快照不再每 5 s 重写未变化的 10 MB JSON，序列化/原子写移到 worker；
  查找栏复用已编译正则；图片缓存按解码 RGBA 字节计（128 MB），避免多个
  32 MP 图片接近 1 GB。
- 第四阶段把 Wysiwyg 换行扫描改为 `WrapToken` 流水线，并在行宽已足够时跳过
  wrap mask/扫描：1 MB 无换行全量重建 p95 从 **47.3 ms** 降到 **36.96 ms**，
  360 px 换行从 **66.7 ms** 降到 **43.10 ms**，1 MB rewrap 从 **16.9 ms** 降到
  **4.30 ms**。
- **剩余瓶颈**：Markdown 标记/格式化/结构回车/表格结构等全量重建、局部编辑
  后的 meta 解析、10 MB 解析阶段峰值、查找栏内每次编辑的全文扫描、
  文件夹/图片同步 I/O，以及部分 `ListView` reset。
- W2-AC7 已关闭：2026-11-26 复测 1 MB 无换行 p95 **36.96 ms**、换行 p95
  **43.10 ms**、rewrap p95 **4.30 ms**、10 MB 打开 **643.6 ms**，均达标；
  证据见 [`PERF-phase4`](evidence/PERF-phase4/README.md)。

## 2. 实测基线（2026-11-15，release）

| 项目 | 1 MB | 10 MB | 来源/口径 |
| --- | --- | --- | --- |
| `parse + layout`（富文本核心路径） | 47–50 ms | parse 213–220 ms + layout 396–450 ms，合计约 0.63–0.67 s；应用内再加约 128 ms analysis | `wysiwyg_performance`、`m9_performance` |
| 普通单行输入增量 | median 0.042 ms，p95 0.13 ms | median 2.1–2.2 ms，p95 2.9 ms | `wysiwyg_performance` |
| 结构编辑全量重建（布局） | median 44.9 ms，p95 47.3 ms | 约 0.63 s（打开同口径） | `wysiwyg_performance`、`m9_performance` |
| 重建时 analysis（outline+words） | 约 40 ms（含 parse；m7 p95） | 约 128 ms（analysis-only，memprobe） | `m7_performance`、`m9_memprobe` |
| 表格单元格局部编辑 | median 0.039 ms，p95 0.045 ms | median 0.108 ms，p95 0.124 ms | `wysiwyg_performance` |
| 普通段落回车局部拆分 | median 2.12 ms，p95 2.29 ms | median 23.1 ms，p95 23.7 ms | `wysiwyg_performance` |
| 单行选区替换（单 span/整段纯文本） | median 0.005 ms，p95 0.007 ms | 未单独实测；同期局部路径 | `wysiwyg_performance` |
| 换行全量重建（360 px） | median 64.6 ms，p95 66.7 ms | 未单独实测 | `wysiwyg_performance` |
| `rewrap`（不重新解析） | median 12.5 ms，p95 16.9 ms | **median 61.9 ms，p95 63.6 ms** | W2/新增 10 MB 基准 |
| Source 1 MB 构建 / 增量 | 8.8 ms / p95 0.19 ms | 未单独实测 | `wysiwyg_performance` |
| 1 MB 查找 | 0.84 ms（核心） | 未单独实测；线性估算约 8 ms | M9 基准 |
| 恢复快照 | 很小 | revision 未变时跳过；序列化/写盘在 worker | `app/recovery.rs`、`ui_bridge` |
| 10 MB 内存 | — | 工作集峰值 **250.3 MB**；布局 live 188.6 MB；布局 allocator 峰值 233.3 MB；`Row` 224 B | `m9_performance`、`m9_memprobe` |
| 10 MB 解析阶段 | — | parse live 223.6 MB；工作集 after parse 243.0 MB | `m9_memprobe` |
| 20k 行布局 | — | 20.2 ms，工作集增量 11.3 MB | `m9_performance` |
| 10 × 1 MB 标签 | — | 创建 8.3 ms，工作集增量 14.4 MB | `m9_performance` |

> 全量编辑基准测 `parse + layout`，不含 Document 更新、Slint 绘制和模型通知；
> 实际 UI 按键路径会略高。局部路径基准只测 `apply_local_edit`，不含桥接通知
> 和 Slint 绘制。m9 基准须单独运行；与门禁并行会因 CPU 争用抬高全量/换行数字。

## 3. 已完成的优化

### 3.1 第一阶段（2026-11-15）

| 优化 | 位置 | 效果 |
| --- | --- | --- |
| 图片行探测快速拒绝 | `core::wysiwyg::is_single_image_line` | 消除逐行扫描全部 `inline_runs` 的二次复杂度 |
| 重建 parse 复用 | `ui_bridge::wysiwyg::rebuild_inner` → `ui_bridge::apply_document_meta` | 1 MB 省约 23 ms，10 MB 省约 211 ms |
| 查找跳转不重建 | `ui_bridge::reveal_search_selection` | F3/查询变化只更新选区并滚动 |
| 单可视行直接分配 | `core::wysiwyg::Row::apply_wrap` | 未换行行不再创建临时 `Vec` |
| 基准口径修正 | `tests/wysiwyg_performance.rs` | 换行基准改用 360 px，守卫调整为 100 ms |

证据：[`doc/evidence/PERF-phase1/`](evidence/PERF-phase1/README.md)。

### 3.2 第二阶段（2026-11-15）

| 优化 | 位置 | 效果/边界 |
| --- | --- | --- |
| 表格单元格局部编辑 | `WysiwygLayout::apply_local_table_edit`、`TableGrid::with_replaced_row_line` | 只重解析当前表格行并更新列宽/表格宽度/后续表格 range；含链接/图片、padding、分隔行、跨格仍回退 |
| 空行首字符 | `apply_local_edit` Blank 分支 | 顶层空行直接转 Paragraph；表格/列表/引用后或空白/标记开头回退 |
| 选区替换 | `plan_replace_spans`、整段纯文本分支 | 单 span/整段纯文本局部；跨 run、含 marker 回退 |
| 普通段落回车 | `apply_local_newline` | 未格式化顶层段落、空行、任意 Source 行局部拆分；列表/引用/代码/表格/带格式段落回退 |
| 后续表格/只读缓存平移 | `shift_tables_from`、`shift_wysiwyg_readonly_cache` | 保持后续表格绝对 range 与只读范围正确 |
| 视觉行插入通知 | `LayoutEdit.inserted_visual` | 软换行拆分正确增删 `ListView` 行，不 reset 模型 |

证据：[`doc/evidence/PERF-phase2/`](evidence/PERF-phase2/README.md)。

### 3.3 第三阶段（2026-11-15）

| 优化 | 位置 | 效果 |
| --- | --- | --- |
| 表格元数据装箱 | `Row.table: Option<Box<TableRowInfo>>` | 非表格行每行省约 40 B |
| 单可视行内联 | `VisualLines::One/Many` | 去掉每行一次小 slice 分配；`Row` 224 B |
| 叶子 run 随 block 释放 | `BlockSpan.runs`、`block_inline_runs` | 不再持有全文 run 全局 Vec |
| 逐块消费解析模型 | `layout_parts_owned` | 10 MB 布局峰值 310→233 MB；工作集 315→250 MB |
| 恢复去重 + 异步写 | `ui_bridge` worker、`snapshot_for_tab`/`save_snapshot_in` | revision 未变跳过；JSON/写盘离开 UI；删除/清理前 flush |
| 查找正则缓存 | `SearchSession.compiled` | 查找栏编辑刷新不重复编译正则 |
| 图片缓存按解码字节 | `IMAGE_CACHE_DECODED_BYTES` | 128 MB 解码预算，避免多张 32 MP 图片接近 1 GB |
| 10 MB rewrap 基准 | `tests/wysiwyg_performance.rs::rewrap_10mb` | 实测 63.6 ms p95，无需额外优化 |

证据：[`doc/evidence/PERF-phase3/`](evidence/PERF-phase3/README.md)。

### 3.4 第四阶段（2026-11-26）

| 优化 | 位置 | 效果 |
| --- | --- | --- |
| WrapToken 流水线 | `core::wysiwyg::wrap_tokens` | ASCII 按字节、CJK 按字符；仅 emoji/组合字符回退 grapheme；1 MB 换行全量重建 p95 66.7→43.10 ms |
| 跳过无换行扫描 | `Row::apply_wrap` | 行宽已足够时不构造 wrap mask、不扫描断点 |
| style_line 分段 | `core::wysiwyg::style_line` | 按 parser run/marker gap 生成样式，移除逐字符循环 |
| 基准样本 100 | `tests/wysiwyg_performance.rs` | p95 不再退化为单次冷启动样本 |
| 差异测试 | 测试内参考实现 | `style_line_matches_the_per_character_reference`、`wrap_ranges_match_the_grapheme_reference` |

证据：[`doc/evidence/PERF-phase4/`](evidence/PERF-phase4/README.md)。

2026-11-26 Debian 13 release 串行复测：1 MB `parse + layout` 35.2 ms，无换行
全量重建 p95 36.96 ms，换行全量重建 p95 43.10 ms，1 MB rewrap p95 4.30 ms，
10 MB rewrap p95 7.01 ms，10 MB 打开 643.6 ms，20k 行布局 16.8 ms。

## 4. 剩余全量/外围路径

| 路径 | 代码位置 | 触发条件 | 成本/影响 |
| --- | --- | --- | --- |
| Wysiwyg 全量重建 | `ui_bridge::wysiwyg::rebuild_inner`、`after_document_change` | Markdown 标记字符、块级前缀变化、格式化/缩进/链接、撤销/重做、跨行粘贴、列表/引用/代码/表格结构编辑、切标签/模式、字体/主题变化 | 全文 parse + analysis + 全量 layout + `notify.reset()`；1 MB 约 75–80 ms，10 MB 约 0.8 s |
| 表格单元格回退 | `apply_local_table_edit` 的拒绝分支 | padding/管道、分隔行、跨格/跨行、`\|` 转义、含链接/引用式链接/图片的单元格、增删行列/整表操作 | 每键全量重建（1 MB 约 75 ms、10 MB 约 0.8 s） |
| 结构回车回退 | `apply_local_newline` 的拒绝分支 | 列表/引用/代码/表格、带行内格式的段落、非 `"\n"` 续行 | 全量重建 |
| 选区替换回退 | `plan_replace_spans`/`block_prefix_changed` 拒绝 | 跨 run、跨行、含 marker、替换文本含 Markdown 标记 | 全量重建 |
| 局部编辑后的 meta | `ui_bridge::refresh_document_meta` | 单行/表格/回车局部编辑后 200 ms 空闲 | 完整 `markdown::parse` + `analyze`：1 MB 约 40 ms，10 MB 约 345 ms |
| 宽度变化 rewrap | `ui_bridge::wysiwyg::rewrap`、`WysiwygLayout::rewrap` | 窗口/大纲宽度变化，100 ms 防抖 | 遍历所有行重算 `apply_wrap` 并 reset `ListView`；2026-11-26 复测 1 MB 约 4 ms、10 MB 约 7 ms（此前 17/64 ms） |
| 恢复快照 | `ui_bridge` worker | 脏文档 1 s 防抖，之后每 5 s | 文本 clone/元数据仍在 UI；JSON/写盘在 worker；revision 未变跳过 |
| 查找刷新 | `EditorController::refresh_search_matches` | 查找栏打开时每次编辑 | 全文扫描（正则已缓存）；1 MB 0.84 ms，10 MB 估算约 8 ms |
| `ListView` 模型 reset | `WysiwygRowsModel::reset` | 全量重建、rewrap、部分 `wrap_changed` | 清空行高度/滚动缓存；需锚点恢复并放大滚动/IME 抖动风险 |
| 文件夹扫描 | `app::folder_tree::scan_directory` | 打开/刷新/文件操作后 | UI 线程同步 `read_dir` + 排序；单目录上限 2000 项，展开目录全部重扫 |
| 图片解码 | `ui_bridge::wysiwyg` 行模型 `CachedImage::load` | 滚动到含本地图片的行 | UI 线程同步 `slint::Image::load_from_path`；缓存已按解码字节限制，但解码本身仍可阻塞 |
| 10 MB 解析阶段 | `core::markdown::parse` | 打开/结构编辑 | parse live 223.6 MB、工作集 after parse 243 MB；解析模型本身仍是峰值 |

> 表格局部路径的列宽计算仍遍历整张表；超大表格每键成本随表格大小增长，
> 但不随整篇文档增长。

### 4.1 容易被忽略的叠加

1. **Markdown 标记输入**：`*`、`_`、`~`、反引号、`[`、`]`、`<`、`&`、`\`、`|`、`=`、`!`、`#` 每个键都回退全量。
   `**bold**` 约 4 次全量重建；1 MB 约 0.3 s，10 MB 约 3.2 s。
2. **表格内 `|` 或链接单元格**：单元格普通文本是局部路径，但 `\|` 转义、
   含链接/图片的单元格仍每键全量重建。
3. **回车 + 新行首字符**：普通段落和首字符都走局部路径；列表/引用/表格等
   结构回车仍回退。
4. **结构回车**：列表自动编号、引用续行、代码块、表格表头回车仍全量。
5. **切标签/进入 Wysiwyg**：一次 parse + analysis + layout；1 MB 约 75 ms，
   10 MB 约 0.8 s。
6. **10 MB 窗口缩放**：rewrap 约 7 ms（2026-11-26 复测），并 reset `ListView`；
   重排本身已不再是主要延迟。
7. **局部编辑 + meta**：普通输入/表格/回车每 200 ms 空闲仍会完整 parse + analyze；
   停顿时 1 MB 约 40 ms、10 MB 约 345 ms。
8. **10 MB 普通段落回车**：约 24 ms，主要成本是 `Vec` 插入和后续行
   offset/visual_start 平移（O(行数)），不是 Markdown 解析。
9. **恢复首次快照**：文本 clone 在 UI；worker 完成前强杀进程可能丢失最后
   一份快照；clean close 前会 flush。

## 5. 用户可见影响

| 场景 | 1 MB | 10 MB |
| --- | --- | --- |
| 普通连续输入 | 流畅（增量 p95 0.13 ms） | 流畅（增量 p95 2.9 ms） |
| 表格单元格普通文本每键 | 流畅（约 0.04 ms） | 流畅（约 0.12 ms） |
| 普通段落回车 | 约 2.3 ms | 约 24 ms |
| 回车后首字符 | 局部路径（普通文本） | 局部路径 |
| 单行选区替换 | 即时（约 0.007 ms） | 局部路径 |
| 输入 `**bold**` | 约 0.3 s | 约 3.2 s |
| 表格内 `\|` / 链接单元格 | 约 75 ms | 约 0.8 s |
| 列表/引用/代码/表格回车 | 约 75–80 ms | 约 0.8 s |
| 格式化/撤销/重做 | 约 75–80 ms | 约 0.8 s |
| F3 查找跳转 | 即时（仅滚动/重绘） | 即时 |
| 停顿后的 meta | 约 40 ms | 约 345 ms |
| 切标签/进入 Wysiwyg | 约 75 ms | 约 0.8 s |
| 窗口/大纲缩放 | 约 4 ms | 约 7 ms + `ListView` reset（2026-11-26 复测） |
| 打开 | 约 76 ms（含分析） | 约 0.63 s（含分析） |
| 10 MB 工作集峰值 | — | 约 250 MB（headless 基准） |

结论：**1 MB 常见写作路径基本流畅；10 MB 的纯文字、普通表格单元格、普通
回车和缩放已进入可接受范围，但 Markdown 标记、结构回车、链接单元格、格式化
和局部 meta 仍是主要延迟来源。** 10 MB 内存已在 headless 基准达标，真实 GUI
进程需在当前平台 GUI 验收时复核。

## 6. 优化优先级

> 结构化编辑（Markdown 标记、列表/引用/代码/表格结构、格式化、撤销/重做）的
> 毫秒级完整增量架构见
> [wysiwyg-incremental-plan.md](wysiwyg-incremental-plan.md)。本文只保留当前
> 瓶颈与已落地优化；该方案未排期，不改变 W2/W3/M9 状态。

### 已完成

1. ~~修复 `is_single_image_line` 的 O(n²) 扫描~~；
2. ~~复用全量重建的 parse 结果做 meta~~；
3. ~~查找跳转/查询变化不重建布局~~；
4. ~~未换行行单可视行直接分配~~；
5. ~~表格单元格普通文本局部编辑~~；
6. ~~空行首字符增量~~；
7. ~~选区替换增量~~；
8. ~~普通段落/Source 行回车增量~~；
9. ~~10 MB 行/布局内存：`Row` 装箱/内联、逐块消费解析模型~~；
10. ~~恢复快照去重与异步序列化~~；
11. ~~查找正则缓存~~；
12. ~~图片缓存解码字节预算~~。

### P0：局部 meta 与解析阶段

13. **局部编辑后的 meta 增量**：从 layout/行模型计算 outline/字数，避免
    200 ms 后再次全文 parse + analyze（1 MB 约 40 ms，10 MB 约 345 ms）。
14. **10 MB 解析阶段**：parse live 223.6 MB、工作集 243 MB；缩小
    `MarkdownDoc`/`Block`/`StyledRun` 或流式解析，进一步降低首次打开峰值。

### P1：结构编辑与表格覆盖

15. **表格自包含行内链接**：确认 parser 自包含后放开 `link/link_syntax` 的
    单元格回退；引用式链接/图片仍保持全量。
16. **Markdown 标记按行/按块局部解析**：`**`、`[]`、反引号等只重算当前行。
17. **结构回车局部化**：列表自动编号、引用/列表续行、代码块、表格表头。
18. **切标签缓存 layout**：按字节预算 LRU；10 MB layout 约 120 MB/标签，
    不能无上限缓存。
19. **撤销/重做增量**：复用相邻 layout 或只重建受影响行。
20. **超大表格列宽增量测量**：避免每次单元格编辑遍历整张表。

### P2：周期性与外围路径

21. **查找刷新防抖**：查找栏打开时不在每个键上全文扫描。
22. **文件夹扫描移出 UI 线程**：大目录打开/刷新不冻结界面。
23. **图片异步解码**：避免滚动到超大图片时阻塞首帧；保留解码字节预算。
24. **恢复 worker 的手工故障演练**：强杀/磁盘满/关闭 flush 时序。
25. **补端到端 UI 延迟基准**：覆盖 Document、Slint 绘制、模型通知和 meta。

## 7. 相关位置

- 增量/局部编辑：`src/core/wysiwyg.rs`（`apply_local_edit`、
  `apply_local_table_edit`、`apply_local_newline`、`plan_replace_spans`、
  `shift_tables_from`）。
- 内存：`src/core/wysiwyg.rs`（`VisualLines`、`Row.table`、`block_inline_runs`、
  `layout_parts_owned`）。
- 表格：`src/core/markdown/table.rs`（`TableGrid::with_replaced_row_line`、
  `TableGrid::shifted`）。
- 全量重建：`src/ui_bridge/wysiwyg.rs`（`rebuild_inner`、`notify_local_edit`、
  `try_apply_local_edit`）。
- meta：`src/ui_bridge/mod.rs`（`refresh_document_meta`、`apply_document_meta`、
  `schedule_document_meta`）。
- 恢复：`src/app/recovery.rs`、`src/ui_bridge/mod.rs`（`RecoveryJob`）。
- 查找：`src/core/search.rs`（`SearchSession` 正则缓存）。
- 图片缓存：`src/ui_bridge/wysiwyg.rs`（`IMAGE_CACHE_DECODED_BYTES`）。
- 基准：`tests/wysiwyg_performance.rs`、`tests/m9_performance.rs`、
  `tests/m7_performance.rs`、`examples/m9_memprobe.rs`。
- 证据：[`doc/evidence/PERF-phase1/`](evidence/PERF-phase1/README.md)、
  [`doc/evidence/PERF-phase2/`](evidence/PERF-phase2/README.md)、
  [`doc/evidence/PERF-phase3/`](evidence/PERF-phase3/README.md)、
  [`doc/evidence/PERF-phase4/`](evidence/PERF-phase4/README.md)。

## 8. 状态

- 第一至第四阶段代码与自动化门禁已完成；`open_10mb_release` 现已通过
  （2026-11-26 复测总耗时 643.6 ms；10 MB 工作集峰值 250.3 MB 沿用 2026-11-15 证据）；
- W3/S1 已于 2026-11-22 验收通过，W2 已于 2026-11-26 关闭；内存/恢复/搜索/
  图片路径的当前平台 GUI 冒烟仍归入 M9 发布收尾；
- W2-AC7 换行全量重建 p95 已从 66.7 ms 降到 43.10 ms，满足 < 50 ms 目标；
- 后续实现 P0/P1 时需同步更新本表、基准输出和对应路标证据。
