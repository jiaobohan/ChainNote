# ChainNote 性能瓶颈记录

> 日期：2026-11-15（初版 2026-11-08；2026-11-15 完成第一、第二阶段优化）
>
> 平台：Windows 11 x64（AMD Ryzen 5 7500F，32 GB RAM；release）
>
> 范围：**第一、第二阶段优化后**的剩余性能瓶颈。第一阶段包含布局二次扫描修复、
> 富文本重建的解析结果复用、查找跳转不重建；第二阶段包含表格单元格、空行首字符、
> 选区替换和普通段落回车的局部布局路径。不改变 W2/W3/M9 的验收状态。

## 1. 结论

- 2026-11-15 修复了 2026-11-10 引入的 O(行数 × 行内 run 数) 布局扫描：
  1 MB `parse + layout` 从 **553.9 ms** 降到 **约 49 ms**，10 MB 核心打开
  （读 + parse + layout）从 **85.9 s** 降到 **约 0.68 s**。
- 富文本重建复用同一次 parse 计算大纲/字数，不再在 200 ms 后做第二次全文
  parse；F3/Shift+F3 与查找查询变化只移动选区，不再重建布局。
- 第二阶段的局部路径已覆盖：
  - 表格单元格普通文本：1 MB **0.03–0.04 ms p95**，10 MB **0.07–0.08 ms p95**；
  - 普通段落回车：1 MB **2.4–2.8 ms p95**，10 MB **26 ms p95**；
  - 单行选区替换：1 MB **0.005–0.008 ms p95**；
  - 顶层空行首字符：直接转为 Paragraph。
- 普通单行输入仍走增量路径：1 MB p95 约 0.21 ms、10 MB p95 约 2.95 ms。
- **剩余瓶颈**集中在：结构编辑全量重建（Markdown 标记、列表/引用/代码/表格
  结构、格式化、撤销/重做）、表格 chrome/链接单元格回退、局部编辑后的 meta
  解析、10 MB 内存、宽度变化 rewrap、恢复快照、查找栏打开时的查找刷新、
  文件夹/图片同步 I/O，以及 `ListView` reset。
- 10 MB 工作集峰值仍为 **约 310–319 MB**，高于 M9 的 ≤300 MB 目标；行模型与
  解析模型内存是第三阶段的主要工作。
- W2-AC7 的“1 MB 全量重建 p95 < 50 ms”在单独运行的复测中为
  **46.6–50.2 ms**（临界；换行全量重建 64.3 ms）；换行路径仍超 50 ms，
  W2 保持“待验收”。

## 2. 实测基线（2026-11-15，release）

| 项目 | 1 MB | 10 MB | 来源/口径 |
| --- | --- | --- | --- |
| `parse + layout`（富文本核心路径） | 48–50 ms | parse 211–216 ms + layout 445–455 ms，合计约 0.68–0.72 s；应用内再加约 134 ms analysis | `wysiwyg_performance`、`m9_performance` |
| 普通单行输入增量 | median 0.054 ms，p95 0.13 ms | median 2.3 ms，p95 2.9 ms | `wysiwyg_performance` |
| 结构编辑全量重建（布局） | median 46.6 ms，p95 50.2 ms | 约 0.68 s（打开同口径） | `wysiwyg_performance`、`m9_performance` |
| 重建时 analysis（outline+words） | 约 26 ms（1 MB 分析 49 ms 含 parse） | 约 134 ms | `m7_performance`、`m9_memprobe` |
| 表格单元格局部编辑 | median 0.028 ms，p95 0.043 ms | median 0.067 ms，p95 0.080 ms | `wysiwyg_performance` |
| 普通段落回车局部拆分 | median 2.41 ms，p95 2.65 ms | median 25.9 ms，p95 26.5 ms | `wysiwyg_performance` |
| 单行选区替换（单 span/整段纯文本） | median 0.005 ms，p95 0.008 ms | 未单独实测；同期局部路径 | `wysiwyg_performance` |
| 换行全量重建（360 px） | median 62.3 ms，p95 64.3 ms | 未单独实测 | `wysiwyg_performance` |
| `rewrap`（不重新解析） | median 12.1 ms，p95 13.0 ms | 未单独实测；按行数估算 150–250 ms | W2 基准 |
| Source 1 MB 构建 / 增量 | 12.1 ms / p95 0.09 ms | 未单独实测 | `wysiwyg_performance` |
| 1 MB 查找 | 0.84 ms（核心） | 未单独实测；线性估算约 8 ms | M9 基准 |
| 恢复快照 | 很小 | 每 5 s 全量 clone + JSON + 原子写 | `app/recovery.rs` |
| 10 MB 内存 | — | 工作集峰值 309.9–318.7 MB；分配器 live 峰值 345.1 MB（parse 阶段）；布局后 live 214.7 MB；`Row` 256 B | `m9_performance`、`m9_memprobe` |
| 20k 行布局 | — | 20.5–20.8 ms，工作集增量约 12.6 MB | `m9_performance` |
| 10 × 1 MB 标签 | — | 创建 7.8–8.8 ms，工作集增量 14.4 MB | `m9_performance` |

> 全量编辑基准测 `parse + layout`，不含 Document 更新、Slint 绘制和模型通知；
> 实际 UI 按键路径会略高。结构编辑现在额外包含 analysis（1 MB 约 26 ms、
> 10 MB 约 134 ms）。局部路径的基准只测 `apply_local_edit`，不含桥接通知和
> Slint 绘制。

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
| 表格单元格局部编辑 | `WysiwygLayout::apply_local_table_edit`、`TableGrid::with_replaced_row_line` | 只重解析当前表格行并更新列宽/表格宽度/后续表格 range；含链接/引用式链接/图片、padding、分隔行、跨格仍回退 |
| 空行首字符 | `apply_local_edit` Blank 分支 | 顶层空行直接转 Paragraph；表格后、列表/引用后或空白/标记开头回退 |
| 选区替换 | `plan_replace_spans`、整段纯文本分支 | 单 span/整段纯文本局部；跨 run、含 marker 回退 |
| 普通段落回车 | `apply_local_newline` | 未格式化顶层段落、空行、任意 Source 行局部拆分；列表/引用/代码/表格/带格式段落回退 |
| 后续表格/只读缓存平移 | `shift_tables_from`、`shift_wysiwyg_readonly_cache` | 任意局部编辑后保持后续表格绝对 range 与只读范围正确 |
| 视觉行插入通知 | `LayoutEdit.inserted_visual`、`WysiwygRowsModel::notify_local_edit` | 软换行拆分时正确增删 `ListView` 行，不 reset 模型 |

证据：[`doc/evidence/PERF-phase2/`](evidence/PERF-phase2/README.md)。

## 4. 剩余全量路径

| 路径 | 代码位置 | 触发条件 | 成本/影响 |
| --- | --- | --- | --- |
| Wysiwyg 全量重建 | `ui_bridge::wysiwyg::rebuild_inner`、`after_document_change` | Markdown 标记字符、块级前缀变化、格式化/缩进/链接、撤销/重做、跨行粘贴、列表/引用/代码/表格结构编辑、切标签/模式、字体/主题变化 | 全文 parse + analysis + 全量 layout + `notify.reset()`；1 MB 约 75–80 ms，10 MB 约 0.8 s |
| 表格单元格回退 | `apply_local_table_edit` 的拒绝分支 | padding/管道、分隔行、跨格/跨行、`\|` 转义、含链接/引用式链接/图片的单元格、增删行列/整表操作 | 每键全量重建（1 MB 约 75 ms、10 MB 约 0.8 s） |
| 结构回车回退 | `apply_local_newline` 的拒绝分支 | 列表/引用/代码/表格、带行内格式的段落、非 `"\n"` 续行（`> `、`- ` 等） | 全量重建 |
| 选区替换回退 | `plan_replace_spans`/`block_prefix_changed` 拒绝 | 跨 run、跨行、含 marker、替换文本含 Markdown 标记 | 全量重建 |
| 局部编辑后的 meta | `ui_bridge::refresh_document_meta` | 单行/表格/回车局部编辑后 200 ms 空闲 | 仍是完整 `markdown::parse` + `analyze`：1 MB 约 49 ms，10 MB 约 345 ms |
| 宽度变化 rewrap | `ui_bridge::wysiwyg::rewrap`、`WysiwygLayout::rewrap` | 窗口/大纲宽度变化，100 ms 防抖 | 遍历所有行重算 `apply_wrap` 并 reset `ListView`；1 MB p95 13.9 ms，10 MB 估算 150–250 ms |
| 恢复快照 | `app::recovery::save_dirty_tabs` | 脏文档 1 s 防抖，之后每 5 s | 全量复制文本、`serde_json` 序列化、原子写；10 MB 下周期性 O(n) I/O/分配 |
| 查找刷新 | `EditorController::refresh_search_matches` | 查找栏打开时每次编辑 | 全文搜索且每次重建正则；1 MB 0.84 ms，10 MB 估算约 8 ms |
| `ListView` 模型 reset | `WysiwygRowsModel::reset` | 全量重建、rewrap、部分 `wrap_changed` 局部编辑 | 清空行高度/滚动缓存；需要锚点恢复并放大滚动/IME 抖动风险 |
| 文件夹扫描 | `app::folder_tree::scan_directory` | 打开/刷新/文件操作后 | UI 线程同步 `read_dir` + 排序；单目录上限 2000 项，展开目录全部重扫 |
| 图片解码 | `ui_bridge::wysiwyg` 行模型 `CachedImage::load` | 滚动到含本地图片的行 | UI 线程同步 `slint::Image::load_from_path`；32 MP 上限在解码后检查，缓存按编码字节计 |

> 表格单元格局部路径的宽度计算仍遍历整张表（`measure_table_widths`）；超大表格
> 的每键成本随表格大小增长，但不再随整篇文档增长。

### 4.1 容易被忽略的叠加

1. **Markdown 标记输入**：`*`、`_`、`~`、反引号、`[`、`]`、`<`、`&`、`\`、`|`、`=`、`!`、`#` 每个键都回退全量。
   `**bold**` 约 4 次全量重建；1 MB 约 0.3 s，10 MB 约 3.2 s。
2. **表格内 `|` 或链接单元格**：单元格普通文本是局部路径，但 `\|` 转义、
   含链接/图片的单元格仍每键全量重建。
3. **回车 + 新行首字符**：普通段落回车和新行首字符现在都走局部路径；
   列表/引用/表格等结构回车仍回退，首字符随后也可能回退。
4. **结构回车**：列表自动编号、引用续行、代码块、表格表头回车仍全量。
5. **切标签/进入 Wysiwyg**：一次 parse + analysis + layout；1 MB 约 75 ms，
   10 MB 约 0.8 s（不再额外做第二次 meta parse）。
6. **10 MB 窗口缩放**：rewrap 约 0.15–0.25 s 量级，并 reset `ListView`。
7. **局部编辑 + meta**：普通输入/表格/回车每 200 ms 空闲仍会完整 parse + analyze；
   连续输入时防抖会推迟，但停顿时仍有 1 MB 约 49 ms、10 MB 约 345 ms 的卡顿。
8. **10 MB 普通段落回车**：约 26 ms，主要成本是 `Vec` 插入和后续行的
   offset/visual_start 平移（O(行数)），不是 Markdown 解析。

## 5. 用户可见影响

| 场景 | 1 MB | 10 MB |
| --- | --- | --- |
| 普通连续输入 | 流畅（增量 p95 0.21 ms） | 流畅（增量 p95 2.95 ms） |
| 表格单元格普通文本每键 | 流畅（约 0.04 ms） | 流畅（约 0.07 ms） |
| 普通段落回车 | 约 2.8 ms | 约 26 ms |
| 回车后首字符 | 局部路径（若首字符为普通文本） | 局部路径 |
| 单行选区替换 | 即时（约 0.006 ms） | 局部路径 |
| 输入 `**bold**` | 约 0.3 s | 约 3.2 s |
| 表格内 `\|` / 链接单元格 | 约 75 ms | 约 0.8 s |
| 列表/引用/代码/表格回车 | 约 75–80 ms | 约 0.8 s |
| 格式化/撤销/重做 | 约 75–80 ms | 约 0.8 s |
| F3 查找跳转 | 即时（仅滚动/重绘） | 即时 |
| 停顿后的 meta | 约 49 ms | 约 345 ms |
| 切标签/进入 Wysiwyg | 约 75 ms | 约 0.8 s |
| 窗口/大纲缩放 | 约 14 ms | 估算 150–250 ms |
| 打开 | 约 76 ms（含分析） | 约 0.8 s（含分析；核心读+解析+布局 0.68 s） |

结论：**1 MB 目标下常见写作路径基本流畅；10 MB 下纯文字、普通表格单元格和
普通段落回车已达到毫秒级，但 Markdown 标记、结构回车、链接单元格和格式化仍是
0.8 s 量级。内存仍需第三阶段。**

## 6. 优化优先级

### 已完成

1. ~~修复 `is_single_image_line` 的 O(n²) 扫描~~；
2. ~~复用全量重建的 parse 结果做 meta~~；
3. ~~查找跳转/查询变化不重建布局~~；
4. ~~未换行行单可视行直接分配~~；
5. ~~表格单元格普通文本局部编辑~~；
6. ~~空行首字符增量~~；
7. ~~选区替换增量~~；
8. ~~普通段落/Source 行回车增量~~。

### P0：长文档内存与局部 meta

9. **10 MB 行模型内存**：`Row` 的 table/image 附加元数据装箱或侧表化，
   `VisualLine` 内联，降低 256 B/行；目标把 310–319 MB 峰值压回 ≤300 MB。
   同时评估 `MarkdownDoc`/`Block` 的 W3/P7 元数据增长（parse live 191.6 MB
   → 223.6 MB）。
10. **局部编辑后的 meta 增量**：从 layout/行模型计算 outline/字数，避免
    200 ms 后再次全文 parse + analyze（1 MB 约 49 ms，10 MB 约 345 ms）。

### P1：结构编辑与表格覆盖

11. **表格自包含行内链接**：确认 parser 自包含后放开 `link/link_syntax` 的
    单元格回退；引用式链接/图片仍保持全量。
12. **Markdown 标记按行/按块局部解析**：`**`、`[]`、反引号等只重算当前行。
13. **结构回车局部化**：列表自动编号、引用/列表续行、代码块、表格表头。
14. **切标签缓存 layout**：按字节预算 LRU；10 MB layout 约 123 MB/标签，
    不能无上限缓存。
15. **撤销/重做增量**：复用相邻 layout 或只重建受影响行。
16. **超大表格列宽增量测量**：避免每次单元格编辑遍历整张表。

### P2：周期性与外围路径

17. **恢复快照移出 UI 线程**：10 MB 下每 5 s 的全量 clone/JSON/写盘；
    内容 revision 未变时跳过重复写。
18. **查找刷新防抖/复用正则**：查找栏打开时不在每个键上全文扫描。
19. **rewrap 10 MB 基准与优化**：按行增量重排/保持行高缓存。
20. **文件夹扫描移出 UI 线程**：大目录打开/刷新不冻结界面，使用 generation
    丢弃过期结果。
21. **图片异步解码 + 解码字节预算**：避免滚动卡顿；缓存按解码像素而非编码
    字节计，优先在解码前检查尺寸。
22. **补端到端 UI 延迟基准**：覆盖 Document、Slint 绘制、模型通知和 meta，
    而不只是 `parse + layout`。

## 7. 相关位置

- 增量/局部编辑：`src/core/wysiwyg.rs`（`apply_local_edit`、
  `apply_local_table_edit`、`apply_local_newline`、`plan_replace_spans`、
  `shift_tables_from`）。
- 表格：`src/core/markdown/table.rs`（`TableGrid::with_replaced_row_line`、
  `TableGrid::shifted`）。
- 全量重建：`src/ui_bridge/wysiwyg.rs`（`rebuild_inner`、`notify_local_edit`、
  `try_apply_local_edit`）。
- 图片行探测：`src/core/wysiwyg.rs`（`is_single_image_line`）。
- meta：`src/ui_bridge/mod.rs`（`refresh_document_meta`、`apply_document_meta`、
  `schedule_document_meta`）。
- 查找跳转：`src/ui_bridge/mod.rs`（`reveal_search_selection`）。
- 只读缓存：`src/app/editor_controller.rs`（`shift_wysiwyg_readonly_cache`）。
- 恢复：`src/app/recovery.rs`。
- 基准：`tests/wysiwyg_performance.rs`、`tests/m9_performance.rs`、
  `tests/m7_performance.rs`、`examples/m9_memprobe.rs`。
- 证据：[`doc/evidence/PERF-phase1/`](evidence/PERF-phase1/README.md)、
  [`doc/evidence/PERF-phase2/`](evidence/PERF-phase2/README.md)、
  [`doc/evidence/W2/incremental-edit.txt`](evidence/W2/incremental-edit.txt)、
  [`doc/evidence/M9/README.md`](evidence/M9/README.md) 第 3 节。

## 8. 状态

- 第一、第二阶段代码与自动化门禁已完成，证据见
  `doc/evidence/PERF-phase1/`、`doc/evidence/PERF-phase2/`；
- W2/W3/S1 仍按原状态“待验收”，本轮不改变它们的验收结论；表格/回车/选区
  路径未做 Windows GUI 手工冒烟；
- 10 MB 内存峰值仍超 M9 目标，`open_10mb_release` 基准仍失败；
- 后续实现 P0/P1 时需同步更新本表、基准输出和对应路标证据。
