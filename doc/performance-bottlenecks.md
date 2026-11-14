# ChainNote 性能瓶颈记录

> 日期：2026-11-15（初版 2026-11-08；2026-11-15 完成第一阶段优化）
>
> 平台：Windows 11 x64（AMD Ryzen 5 7500F，32 GB RAM；release）
>
> 范围：**第一阶段优化后**的剩余性能瓶颈。第一阶段包含布局二次扫描修复、
> 富文本重建的解析结果复用、查找跳转不重建；不改变 W2/M9 的验收状态。

## 1. 结论

- 2026-11-15 修复了 2026-11-10 引入的 O(行数 × 行内 run 数) 布局扫描：
  1 MB `parse + layout` 从 **553.9 ms** 降到 **50.5 ms**，10 MB 核心打开
  （读 + parse + layout）从 **85.9 s** 降到 **0.68 s**（parse 211 ms +
  layout 455 ms）；应用内富文本重建还会加约 134 ms 的大纲/字数分析，
  完整重建约 0.8 s。
- 富文本重建现在复用同一次 parse 计算大纲/字数，不再在 200 ms 后做第二次
  全文 parse；10 MB 结构编辑从约 1.0 s 加第二次停顿，变为约 0.8 s 一次完成。
- F3/Shift+F3 与查找查询变化只移动选区，不再重建布局；10 MB 下从约 0.9 s
  变为仅滚动/重绘。
- 普通单行输入仍走增量路径：1 MB p95 约 0.35 ms、10 MB p95 约 3.2 ms。
- **剩余瓶颈**集中在：结构编辑全量重建（含表格单元格每键）、局部编辑后的
  meta 解析、10 MB 内存、宽度变化 rewrap、恢复快照、查找栏打开时的查找刷新、
  文件夹/图片同步 I/O，以及 `ListView` reset。
- 10 MB 工作集峰值仍为 **312.8 MB**，高于 M9 的 ≤300 MB 目标；行模型内存
  （`Row` 256 B × 568,601 行）是第三阶段的主要工作。
- W2-AC7 的“1 MB 全量重建 p95 < 50 ms”当前为 50–56 ms（换行全量重建
  67 ms），略超目标；该漂移来自动态标记换行与 W3/P7 行元数据增长，不是第一
  阶段引入，W2 仍保持“待验收”。

## 2. 实测基线（2026-11-15，release）

| 项目 | 1 MB | 10 MB | 来源/口径 |
| --- | --- | --- | --- |
| `parse + layout`（富文本核心路径） | 50.5 ms | parse 211–233 ms + layout 445–455 ms，合计约 0.68–0.72 s；应用内再加约 134 ms analysis | `wysiwyg_performance`、`m9_performance` |
| 普通单行输入增量 | median 0.054 ms，p95 0.35 ms | median 2.7–2.9 ms，p95 3.1–3.2 ms | `wysiwyg_performance` |
| 结构编辑全量重建（布局） | median 49.9 ms，p95 55.9 ms | 约 0.68 s（打开同口径） | `wysiwyg_performance`、`m9_performance` |
| 重建时 analysis（outline+words） | 约 26 ms（1 MB 分析 49 ms 含 parse） | 约 134 ms | `m7_performance`、`m9_memprobe` |
| 换行全量重建（360 px） | median 65.9 ms，p95 67.2 ms | 未单独实测 | `wysiwyg_performance` |
| `rewrap`（不重新解析） | median 15.0 ms，p95 16.3 ms | 未单独实测；按行数估算 150–250 ms | W2 基准 |
| Source 1 MB 构建 / 增量 | 11.3 ms / p95 0.26 ms | 未单独实测 | `wysiwyg_performance` |
| 1 MB 查找 | 0.84 ms（核心） | 未单独实测；线性估算约 8 ms | M9 基准 |
| 恢复快照 | 很小 | 每 5 s 全量 clone + JSON + 原子写 | `app/recovery.rs` |
| 10 MB 内存 | — | 工作集峰值 312.8 MB；分配器 live 峰值 345.1 MB（parse 阶段，parse live 223.6 MB）；布局后 live 214.7 MB；`Row` 256 B | `m9_performance`、`m9_memprobe` |
| 20k 行布局 | — | 20.5 ms，工作集增量 12.8 MB | `m9_performance` |
| 10 × 1 MB 标签 | — | 创建 8.8 ms，工作集增量 14.4 MB | `m9_performance` |

> 全量编辑基准测 `parse + layout`，不含 Document 更新、Slint 绘制和模型通知；
> 实际 UI 按键路径会略高。结构编辑现在额外包含 analysis（1 MB 约 26 ms、
> 10 MB 约 134 ms）。

## 3. 第一阶段已完成的优化（2026-11-15）

| 优化 | 位置 | 效果 |
| --- | --- | --- |
| 图片行探测快速拒绝 | `core::wysiwyg::is_single_image_line` | 消除逐行扫描全部 `inline_runs` 的二次复杂度；普通行不再进入重叠检查 |
| 重建 parse 复用 | `ui_bridge::wysiwyg::rebuild_inner` → `ui_bridge::apply_document_meta` | 富文本重建后不再第二次全文 parse；1 MB 省约 23 ms，10 MB 省约 211 ms |
| 查找跳转不重建 | `ui_bridge::reveal_search_selection` | F3/Shift+F3、查询变化只更新选区并滚动；不 parse、不 layout |
| 单可视行直接分配 | `core::wysiwyg::Row::apply_wrap` | 未换行行不再创建临时 `Vec`；55k 行级别减少分配 |
| 基准口径修正 | `tests/wysiwyg_performance.rs` | 动态标记换行后改用 360 px；换行全量重建守卫调整为 100 ms（该路径不是 M9 逐键目标） |

证据与原始输出见 [`doc/evidence/PERF-phase1/`](evidence/PERF-phase1/README.md)。

## 4. 剩余全量路径

| 路径 | 代码位置 | 触发条件 | 成本/影响 |
| --- | --- | --- | --- |
| Wysiwyg 全量重建 | `ui_bridge::wysiwyg::rebuild_inner`、`after_document_change` | 回车、行首退格/删除、跨行粘贴、选区替换首键、Markdown 标记字符、格式化/缩进/链接、撤销/重做、切标签/模式、字体/主题变化 | 全文 parse + analysis + 全量 layout + `notify.reset()`；1 MB 约 75–80 ms，10 MB 约 0.8 s；10 MB 每次约 300 MB 瞬时分配峰值 |
| 表格单元格编辑 | `WysiwygLayout::apply_local_edit` 拒绝 `RowKind::Table` | 表格内每次普通按键 | 每键走全量重建（1 MB 约 75 ms、10 MB 约 0.8 s），W3 结构化写作的主要瓶颈 |
| 局部编辑后的 meta | `ui_bridge::refresh_document_meta` | 单行增量编辑后 200 ms 空闲 | 仍是完整 `markdown::parse` + `analyze`：1 MB 约 49 ms，10 MB 约 345 ms |
| 宽度变化 rewrap | `ui_bridge::wysiwyg::rewrap`、`WysiwygLayout::rewrap` | 窗口/大纲宽度变化，100 ms 防抖 | 遍历所有行重算 `apply_wrap` 并 reset `ListView`；1 MB p95 16.3 ms，10 MB 估算 150–250 ms |
| 恢复快照 | `app::recovery::save_dirty_tabs` | 脏文档 1 s 防抖，之后每 5 s | 全量复制文本、`serde_json` 序列化、原子写；10 MB 下周期性 O(n) I/O/分配，未单独基准 |
| 查找刷新 | `EditorController::refresh_search_matches` | 查找栏打开时每次编辑 | 全文搜索且每次重建正则；1 MB 0.84 ms，10 MB 估算约 8 ms |
| `ListView` 模型 reset | `WysiwygRowsModel::reset` | 全量重建、rewrap | 只重建可见行 DTO，CPU 不是主要头；会清空行高度/滚动缓存，需要锚点恢复，并放大滚动/IME 抖动风险 |
| 文件夹扫描 | `app::folder_tree::scan_directory` | 打开/刷新/文件操作后 | UI 线程同步 `read_dir` + 排序（每比较一次 `to_lowercase()`）；单目录上限 2000 项，展开目录全部重扫 |
| 图片解码 | `ui_bridge::wysiwyg` 行模型 `CachedImage::load` | 滚动到含本地图片的行 | UI 线程同步 `slint::Image::load_from_path`；32 MP 上限在解码后检查，缓存按编码字节计（潜在解码内存风险） |

### 4.1 容易被忽略的叠加

1. **回车 + 新行首字符**：回车走全量；新行是 `Blank` 行，首字符仍回退全量。
   1 MB 约 150 ms，10 MB 约 1.6 s。
2. **Markdown 标记输入**：`*`、`_`、`~`、反引号、`[`、`]`、`<`、`&`、`\`、`|`、`=`、`!`、`#` 每个键都回退全量。
   `**bold**` 约 4 次全量重建；1 MB 约 0.3 s，10 MB 约 3.2 s。
3. **选区替换首键**：选区非空 + 替换文本非空仍不走增量；首键全量，后续字符恢复增量。
4. **表格内每次按键**：W3 单元格编辑尚未进入局部路径，10 MB 表格写作仍是秒级。
5. **切标签/进入 Wysiwyg**：一次 parse + analysis + layout；1 MB 约 75 ms，
   10 MB 约 0.8 s（不再额外做第二次 meta parse）。
6. **10 MB 窗口缩放**：rewrap 约 0.15–0.25 s 量级，并 reset `ListView`。
7. **局部编辑 + meta**：普通输入每 200 ms 空闲仍会完整 parse + analyze；
   连续输入时防抖会推迟，但停顿时仍有 1 MB 约 49 ms、10 MB 约 345 ms 的卡顿。

## 5. 用户可见影响

| 场景 | 1 MB | 10 MB |
| --- | --- | --- |
| 普通连续输入 | 流畅（增量 p95 0.35 ms） | 流畅（增量 p95 3.2 ms） |
| 回车/换行 | 约 75–80 ms | 约 0.8 s，结构化写作仍不可用 |
| 回车后首字符 | 约 150 ms | 约 1.6 s |
| 输入 `**bold**` | 约 0.3 s | 约 3.2 s |
| 表格单元格每键 | 约 75 ms | 约 0.8 s |
| 格式化/撤销/重做 | 约 75–80 ms | 约 0.8 s |
| F3 查找跳转 | 即时（仅滚动/重绘） | 即时 |
| 停顿后的 meta | 约 49 ms | 约 345 ms |
| 切标签/进入 Wysiwyg | 约 75 ms | 约 0.8 s |
| 窗口/大纲缩放 | 约 16 ms | 估算 150–250 ms |
| 打开 | 约 76 ms（含分析） | 约 0.8 s（含分析；核心读+解析+布局 0.68 s） |

结论：**1 MB 目标下剩余路径基本可用；10 MB 目标下纯文字输入已流畅，但结构化
写作仍需要第二阶段（表格/回车等局部路径），内存仍需第三阶段。**
W2-AC7 的 50 ms 全量重建目标当前为 50–56 ms，需在 W2 验收时决定优化或
记录例外，不得静默放宽。

## 6. 优化优先级

### 已完成（2026-11-15）

1. ~~修复 `is_single_image_line` 的 O(n²) 扫描~~；
2. ~~复用全量重建的 parse 结果做 meta~~；
3. ~~查找跳转/查询变化不重建布局~~；
4. ~~未换行行单可视行直接分配~~。

### P0：结构化写作与长文档可用性

5. **表格单元格本地布局**：只更新当前表格块/行，重算 cell padding、列宽和
   每表滚动偏移；普通单元格文本走局部路径，`|` 转义/格式/跨格/结构操作仍
   回退全量。
6. **空行首字符增量**：允许 `Blank` 行首次普通插入只更新该行，消除
   “回车 + 首字符”双全量。
7. **选区替换首键增量**：把单行内的非空 range + 普通 replacement 纳入局部
   span 更新。
8. **10 MB 行模型内存**：`Row` 的 table/image 附加元数据装箱或侧表化，
   `VisualLine` 内联，降低 256 B/行；目标把 312.8 MB 峰值压回 ≤300 MB。
   同时评估 `MarkdownDoc`/`Block` 的 W3/P7 元数据增长（parse live 191.6 MB
   → 223.6 MB）。

### P1：结构编辑与切标签

9. **回车/换行增量**：至少覆盖普通段落；列表自动编号、表格、引用、代码块
   仍可回退全量。
10. **标记字符按行/按块局部解析**：`**`、`[]`、反引号等只重算当前行。
11. **切标签缓存 layout**：按字节预算 LRU；10 MB layout 约 123 MB/标签，
    不能无上限缓存。
12. **撤销/重做增量**：复用相邻 layout 或只重建受影响行。
13. **局部编辑后的 meta 增量**：从 layout/行模型计算 outline/字数，避免
    200 ms 后再次全文 parse + analyze。

### P2：周期性与外围路径

14. **恢复快照移出 UI 线程**：10 MB 下每 5 s 的全量 clone/JSON/写盘；
    内容 revision 未变时跳过重复写。
15. **查找刷新防抖/复用正则**：查找栏打开时不在每个键上全文扫描。
16. **rewrap 10 MB 基准与优化**：按行增量重排/保持行高缓存。
17. **文件夹扫描移出 UI 线程**：大目录打开/刷新不冻结界面，使用 generation
    丢弃过期结果。
18. **图片异步解码 + 解码字节预算**：避免滚动卡顿；缓存按解码像素而非编码
    字节计，优先在解码前检查尺寸。
19. **补端到端 UI 延迟基准**：覆盖 Document、Slint 绘制、模型通知和 meta，
    而不只是 `parse + layout`。

## 7. 相关位置

- 增量编辑实现：`src/core/wysiwyg.rs`（`apply_local_edit`）、
  `src/ui_bridge/wysiwyg.rs`（`try_apply_local_edit`、`notify_local_edit`）。
- 全量重建：`src/ui_bridge/wysiwyg.rs`（`rebuild_inner`）。
- 图片行探测：`src/core/wysiwyg.rs`（`is_single_image_line`）。
- meta：`src/ui_bridge/mod.rs`（`refresh_document_meta`、`apply_document_meta`、
  `schedule_document_meta`）。
- 查找跳转：`src/ui_bridge/mod.rs`（`reveal_search_selection`）。
- 恢复：`src/app/recovery.rs`。
- 基准：`tests/wysiwyg_performance.rs`、`tests/m9_performance.rs`、
  `tests/m7_performance.rs`、`examples/m9_memprobe.rs`。
- 证据：[`doc/evidence/PERF-phase1/`](evidence/PERF-phase1/README.md)、
  [`doc/evidence/W2/incremental-edit.txt`](evidence/W2/incremental-edit.txt)、
  [`doc/evidence/M9/README.md`](evidence/M9/README.md) 第 3 节。

## 8. 状态

- 第一阶段代码与自动化门禁已完成，证据见 `doc/evidence/PERF-phase1/`；
- W2/W3/S1 仍按原状态“待验收”，本轮不改变它们的验收结论；查找路径未做
  Windows GUI 手工冒烟；
- 10 MB 内存峰值仍超 M9 目标，`open_10mb_release` 基准仍失败；
- 后续实现 P0/P1 时需同步更新本表、基准输出和对应路标证据。
