# ChainNote 性能瓶颈记录

> 日期：2026-11-08
>
> 平台：Windows 11 x64（AMD Ryzen 5 7500F，32 GB RAM；release）
>
> 范围：Wysiwyg 普通输入已改为增量更新后的**剩余性能瓶颈**。本文只记录问题、
> 实测/估算数据和优化顺序，不改变 W2/M9 的验收状态。

## 1. 结论

- 2026-11-08 起，单行普通文本插入/删除不再每次全文解析、全量重建布局或
  `notify.reset()` 整个 `ListView`；1 MB p95 约 0.08 ms、10 MB p95 约 3.7 ms
  （仅布局路径，见 `evidence/W2/incremental-edit.txt`）。
- 剩余瓶颈集中在**结构编辑**、**防抖的大纲/字数解析**、**宽度变化重排**、
  **恢复快照**和**查找刷新**。
- 1 MB：剩余全量路径约 40–50 ms/次，属于可感知但可接受的短暂卡顿；
  连续标记输入和“回车 + 首字符”会叠加。
- 10 MB：剩余全量路径约 0.5 s/次；纯文字输入流畅，但结构化写作仍不可用。

## 2. 实测与估算基线

| 项目 | 1 MB | 10 MB | 来源/口径 |
| --- | --- | --- | --- |
| 全量 `markdown::parse` + `WysiwygLayout` | 约 39–50 ms | 解析 204–228 ms + 布局 257–271 ms，合计约 0.46–0.50 s | `wysiwyg_performance`、M9/W2 证据 |
| 普通单行输入增量布局 | median 0.034 ms，p95 0.076 ms | median 1.875 ms，p95 3.709 ms | `evidence/W2/incremental-edit.txt` |
| 大纲/字数 meta 全量解析 | 20.6–21.5 ms（解析） | 约 0.23 s（按解析耗时估算） | M9/W2 解析基准 |
| `rewrap`（不重新解析） | p95 约 11 ms | 未单独实测；按行数线性估算约 90–110 ms | W2 基准 |
| 查找刷新（搜索框打开时/编辑） | 0.84 ms | 未单独实测；线性估算约 8 ms | M9 查找基准 |
| 恢复快照 | 很小 | 未单独实测；全量 text clone + JSON + 原子写，O(n) 每 5 s | `app/recovery.rs` |
| 10 MB 内存 | — | MarkdownDoc live 191.6 MB、布局 live 123.6 MB；`m9_memprobe` live 峰值 313.1 MB；M9 工作集峰值 261–272 MB | 两种指标口径不同，见 M9 证据 |

> 全量编辑基准只测 `parse + layout`，不含 Document、Slint 绘制和模型 reset；
> 实际 UI 按键路径会略高。10 MB 的 meta/rewrap/查找/恢复数字为估算时已明确标注。

## 3. 剩余全量路径

| 路径 | 代码位置 | 触发条件 | 成本/影响 |
| --- | --- | --- | --- |
| Wysiwyg 全量重建 | `ui_bridge::wysiwyg::rebuild_inner`、`after_document_change` | 回车、行首退格/删除、跨行粘贴、选区替换首键、Markdown 标记字符、格式化/缩进/链接、撤销/重做、切标签/模式、字体/主题变化 | 全文 parse + 全量 layout + `notify.reset()`；1 MB 约 40–50 ms，10 MB 约 0.46–0.50 s；10 MB 每次约 300 MB 瞬时分配峰值 |
| 大纲/字数 meta 解析 | `ui_bridge::mod::refresh_document_meta` | 编辑后 200 ms 空闲；加载/切标签后立即调用 | 完整 `markdown::parse` + `analyze`；1 MB 约 20 ms，10 MB 约 0.23 s；结构编辑会在全量重建后再解析一次 |
| 宽度变化 rewrap | `ui_bridge::wysiwyg::rewrap` | 窗口/大纲宽度变化，100 ms 防抖 | 不重新解析，但遍历所有行重算 `apply_wrap` 并 reset `ListView`；1 MB p95 约 11 ms，10 MB 估算约 90–110 ms |
| 恢复快照 | `app::recovery::save_dirty_tabs` | 脏文档 1 s 防抖，之后每 5 s | 全量复制文本、`serde_json` 序列化、原子写；10 MB 下为周期性 O(n) I/O/分配，未单独基准 |
| 查找刷新 | `EditorController::refresh_search_matches` | 搜索框打开时每次编辑 | 全文搜索；1 MB 0.84 ms，10 MB 估算约 8 ms；相对全量布局较小，但仍是每键 O(n) |
| `ListView` 模型 reset | `WysiwygRowsModel::reset` | 全量重建、rewrap | 只重建可见行 DTO，CPU 不是主要头；会清空行高度/滚动缓存，需要锚点恢复，并放大滚动/IME 抖动风险 |

### 3.1 容易被忽略的叠加

1. **回车 + 新行首字符**：回车走全量；新行是 `Blank` 行，首字符也回退全量。
   1 MB 约 80–100 ms，10 MB 约 1 s。
2. **结构编辑 + 200 ms 后 meta**：全量重建已经解析一次，meta 再完整解析一次。
   10 MB 一次回车/格式化实际约 0.5 s + 0.23 s。
3. **Markdown 标记输入**：`*`、`_`、`~`、反引号、`[`、`]`、`<`、`&`、`\`、`|`、`=`、`!`、`#` 每个键都回退全量。
   `**bold**` 约 4 次全量重建；10 MB 下约 2 s。
4. **选区替换首键**：选区非空 + 替换文本非空目前不走增量；首键全量，后续字符恢复增量。
5. **切标签/进入 Wysiwyg**：全量重建后紧接着 meta 解析；10 MB 实际 UI 延迟接近 0.7 s。
6. **10 MB 窗口缩放**：rewrap 约 0.1 s 量级，并 reset `ListView`；不是全量 parse，但仍有明显卡顿。

## 4. 用户可见影响

| 场景 | 1 MB | 10 MB |
| --- | --- | --- |
| 普通连续输入 | 流畅（增量 p95 0.08 ms） | 流畅（增量 p95 3.7 ms） |
| 回车/换行 | 约 40–50 ms，明显但可接受 | 约 0.5 s，结构化写作不可用 |
| 回车后首字符 | 约 80–100 ms | 约 1 s |
| 输入 `**bold**` | 约 160–200 ms | 约 2 s |
| 格式化/撤销/重做 | 约 40–50 ms | 约 0.5 s |
| 切标签/进入 Wysiwyg | 约 40–50 ms + meta | 约 0.5 s + 0.23 s |
| 停顿后的 meta | 约 20 ms | 约 0.23 s |
| 窗口/大纲缩放 | 约 11 ms | 估算约 0.1 s |

结论：**1 MB 目标下剩余路径基本可用；10 MB 目标下只解决了纯文字输入，结构化编辑
仍需要下一阶段优化。**

## 5. 优化优先级

### P0：低风险、收益最大

1. **复用全量重建的 parse 结果做 meta**：`rebuild_inner` 解析后顺手计算
   outline/stats（在 drop `MarkdownDoc` 前），消掉结构编辑后的第二次 0.23 s 解析。
2. **空行首字符增量**：允许 `Blank` 行的首次普通插入只更新该行，避免
   “回车 + 首字符”双全量。
3. **选区替换首键增量**：把单行内的非空 range + 普通 replacement 纳入局部 span 更新。

### P1：结构化写作体验

4. **回车/换行增量**：单行拆分 + 后续行偏移平移；至少避免每次回车全量。
5. **标记字符按行/按块局部解析**：`**`、`[]`、反引号等只重算当前行，不长文档全量。
6. **切标签缓存 layout**：避免每次切回都重新 parse；需评估多标签 10 MB 内存上限。
7. **撤销/重做增量**：复用相邻 layout 或只重建受影响行。

### P2：周期性与外围路径

8. **恢复快照移出 UI 线程或降低频率**：10 MB 下每 5 s 的全量 clone/JSON/写盘。
9. **查找刷新防抖**：搜索框打开时不在每个键上全文扫描。
10. **rewrap 10 MB 基准与优化**：目前只有估算；按行增量重排/保持行高缓存。
11. **补端到端 UI 延迟基准**：覆盖 Document、Slint 绘制、模型通知和 meta，而不只是
    `parse + layout`。

## 6. 相关位置

- 增量编辑实现：`src/core/wysiwyg.rs`（`apply_local_edit`）、
  `src/ui_bridge/wysiwyg.rs`（`try_apply_local_edit`、`notify_local_edit`）。
- 全量重建：`src/ui_bridge/wysiwyg.rs`（`rebuild_inner`）。
- meta：`src/ui_bridge/mod.rs`（`refresh_document_meta`、`schedule_document_meta`）。
- 恢复：`src/app/recovery.rs`。
- 基准：`tests/wysiwyg_performance.rs`、`tests/m9_performance.rs`、`examples/m9_memprobe.rs`。
- 证据：`doc/evidence/W2/incremental-edit.txt`、`doc/evidence/W2/README.md` 第 12 节、
  `doc/evidence/M9/README.md` 第 3 节。

## 7. 状态

- 本文只记录瓶颈与优化顺序，不把 W2/M9 标记为完成；
- W2 的真实微软拼音续行复核仍待项目所有者；
- 若后续实现 P0/P1，需要同步更新本表、基准输出和 W2/M9 证据。
