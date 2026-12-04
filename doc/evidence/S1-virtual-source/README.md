# S1 Source 模式虚拟化证据

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。

- 日期：2026-11-12
- 平台：Windows 11 x64（当前开发机）
- 构建：debug（自动化测试）、release（GUI 截图/性能）
- 范围：Source 从 500 行原生 `TextInput` 切换为 Wysiwyg 的虚拟化
  `ListView` + lazy `Model<RichRow>` + 隐藏 IME 输入；移除窗口化提示和旧原生 pane
- 关联：ADR-0008、`milestones/S1-virtual-source.md`

## 1. 结果

| 项目 | 结果 |
| --- | --- |
| 大文档提示 | 超过 500 行的 Source 文档不再显示“窗口化编辑”提示；无上一窗/下一窗按钮 |
| 全文选择 | `Ctrl+A` 选择完整文档（截图 `Sel 90450`）；复制输出精确 Markdown 源字节 |
| 跨行选择 | 鼠标拖选跨 2 行（`Sel 127`）；复制包含两行原文 |
| 渲染 | 每源行一个 plain `Row`；`ListView` 只实例化视口附近行；所有 Markdown 标记可见 |
| 编辑 | 单行输入走 `apply_local_edit`；Enter 插入字面换行；Backspace/Delete 普通字素/选区删除 |
| 软换行 | 800×600 下按视口换行；关闭 `theme.word_wrap` 恢复单行横向滚动 |
| 模式切换 | Source/Wysiwyg 切换保留文本、光标、滚动和脏状态；不出现窗口提示 |
| 查找 | Source 中 Ctrl+F 正常定位/高亮（截图 `1/1170`） |
| 制表符 | 文档保留 `\t`，绘制为 4 个空格；光标/选区几何按 4 列计算 |
| IME | 隐藏 `TextInput` 只承载当前可视行；真实微软拼音组合/提交/取消待项目所有者复核 |

## 2. 自动化门禁

命令：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release large_file
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

结果：`quality-gate.txt` 末行 `All quality gates passed.`。

新增/相关测试：

- `src/core/wysiwyg.rs`
  - `source_layout_keeps_markdown_markers_and_source_offsets`：source layout
    每行一个 plain row、marker 可见、无只读块/表格；
  - `source_layout_wraps_and_round_trips_caret_offsets`：软换行与光标字节往返；
  - `source_layout_local_edit_keeps_later_rows_in_sync`：增量编辑同步后续行偏移；
  - `source_layout_local_edit_allows_markers_and_empty_lines`：`#` 等 Markdown
    字符与空行也走增量路径；
  - `source_layout_selection_segments_cover_each_visual_line`：跨行选区按可视行
    切分；
  - 既有 `apply_local_edit`、`rewrap`、`move_caret` 测试继续覆盖共享几何。
- `tests/wysiwyg_performance.rs`
  - `source_1mb_build_and_incremental_edit`（ignored，release 手动基准）：
    1 MB / 55,291 行 plain layout 构建与 16 次单字符增量编辑。
- `ui_bridge::wysiwyg::tests::source_caret_height_matches_text_top_and_rich_keeps_the_wysiwyg_height`：
  Source plain 行光标高度与文本顶部/行高对齐，rich Wysiwyg 仍保持 1.2×字体高度。
- `ui_bridge`/UI：`handle_shortcut` 从旧 Source `TextInput` 提取为共享函数；
  Source 的 Enter/Backspace/Delete 分支、`sync_caret`、hidden IME
  `handle_hidden_edited`/preedit 均不再按 `ViewMode` 拒绝 Source；UI 两种模式
  共用 `editor-view` ListView。

## 3. 性能（release）

`performance.txt`：

```text
source_initial_1mb: bytes=1048646 rows=55291 build_ms=12.114
source_edit_1mb_incremental: samples=16 median_ms=0.059 p95_ms=0.284 rows=55291
```

说明：该测试只测 core 行模型构建与增量布局，不含 Slint 绘制；GUI 冒烟使用
约 1,200 行 / 143 KB 的 Source 文档，输入、拖选、全选、查找、粘贴/撤销与模式
切换均正常。

## 4. GUI 冒烟

使用仓库现有 `spikes/capture-window.ps1` / `spikes/click-window.ps1`，以隔离的
`APPDATA`/`LOCALAPPDATA` 和临时会话启动 release：

| 场景 | 结果 | 截图 |
| --- | --- | --- |
| Source 初始视图（1,200 行 Markdown） | 无窗口化提示；原始标记全部可见；状态栏 27,000 词 / 90,450 字符 | `source-virtualized.png` |
| 点击第 1 行并输入 `X` | 光标/状态更新为 Ln 1, Col 8；文档变脏 | `source-edit.png` |
| 拖选第 1–2 行 | `Sel 127`；Ctrl+C 剪贴板包含两行原始 Markdown | `source-cross-row-selection.png` |
| `Ctrl+A` | `Sel 90450`，滚动到文末；全文选择不再受 500 行限制 | `source-full-selection.png` |
| 空行点击并输入 `X` | 空行首字符走增量布局；状态 Ln 2, Col 2 | `source-empty-line.png` |
| 800×600 软换行 | 长行按宽度换行，续行从左边距开始 | `source-word-wrap-800x600.png` |
| 关闭自动换行（800×600） | 长行保持单行，超出视口部分横向滚动 | `source-no-wrap-800x600.png` |
| 150% / 200% 缩放 | 光标、选区、软换行和状态栏可读，无重叠/截断（200% 路径按设计省略） | `source-scale-150.png`、`source-scale-200.png` |
| `Ctrl+F` + `Markdown` | Source 中定位并高亮，计数 `1/1170` | `source-search.png` |
| `Ctrl+V` 粘贴中文/emoji/空格，再 `Ctrl+Z` | 字符数从 90,450 → 90,459 → 恢复 90,450；脏状态恢复为已保存 | 人工记录 |
| `Ctrl+Shift+E` 切到 Wysiwyg | 保留光标/滚动附近位置，富文本正常渲染 | `source-wysiwyg-toggle.png` |
| 含 `\t` 的 Source 文档 | 制表符显示为 4 个空格，不再是缺字方框 | `source-tabs.png` |

## 5. Source 光标对齐修复（2026-11-12）

用户反馈 Source 插入光标偏高、偏右，部分位置落在字符内部。根因有三处：

1. **字体度量只重建 Wysiwyg**：首次布局先用设计 fallback，随后隐藏探针报告
   实测 advance；原逻辑只在 `ViewMode::Wysiwyg` 重建，Source 行仍按
   fallback `cell=7/12` 计算 x，沿长行累积偏移。现在 `apply_measured_metrics`
   对两种模式都重建。
2. **Source 行仍使用 Wysiwyg 的文本顶部偏移**：Wysiwyg 行高 1.5×字体，
   `0.15em` 偏移可把字形居中；Source 行高 1.25×字体，继续用 0.15em 会让
   字形偏低、光标相对偏高。新增 `RichRow.text-top`：Source 为 0，Wysiwyg
   保持 `0.15 × font-size`。
3. **光标高度/宽度仍按 Wysiwyg**：Source 光标高度改为
   `caret_height = 1.2 × font-size`，跨过整个 1.25× 行盒并略高于字形；
   Source 光标宽度改为 1 px，避免 1.5 px 跨在 CJK 满格字形边缘时看起来
   进入字符。Wysiwyg/表格保持原公式与宽度。

参考用户提供的插入光标截图（已归档为 `reference-caret.png`，光标跨行盒、
上下各超出字形约 3 px）后，最终 Source 光标在 16 px 字体下高约 19.2 px，
顶部/底部均超出 CJK 字形约 2–4 px；Wysiwyg 不受影响。

修复前后放大对比：

| 状态 | 截图 |
| --- | --- |
| 早期修复（光标高于 `#`/CJK 字符） | `source-caret-before.png` |
| 过度缩小后（0.85em 光标偏小） | `source-caret-small-before.png` |
| 参考目标（用户提供的截图，归档为 `reference-caret.png`） | `reference-caret.png` |
| 最终（1.2× 行盒光标、1 px 落在单元格边界） | `source-caret-after.png` |

新增/更新测试：
`ui_bridge::wysiwyg::tests::source_caret_height_matches_text_top_and_rich_keeps_the_wysiwyg_height`
覆盖 Source 光标高度 `1.2 × font-size` 与 rich Wysiwyg 的相同高度。

## 6. 带圈数字宽度导致光标进入字符（2026-11-13）

用户反馈的 Wysiwyg/Source 截图（已归档为
`ambiguous-caret-wysiwyg-before.png` 与 `ambiguous-caret-source-before.png`）：
光标落在 `知识` 的 `知` 内部。两个模式共用 `core::wysiwyg` 几何，因此同一根因。

复现文档行：

```text
**① 有 11 道题不能当知识背**（真题本身错了，见 0.2）...
```

根因：`①`（U+2460）在 `unicode-width` 中是 East Asian Ambiguous，`width()`
返回 1 个 cell；但当前字体 JetBrains Mono 没有该字形，Slint 用 CJK fallback
渲染为 **2 个 cell**（实测 16 px）。布局按 9.6 px 计算，导致 `①` 之后所有
光标位置累计左移 6.4 px，正好落在 `知` 内部。

修复：

- `FontMetrics` 新增 `enclosed` 字段；
- Slint 新增 `measure-enclosed` 隐藏探针（40 个带圈数字），随字体/字号重新测量；
- `character_em` 将 U+2460–24FF、U+3200–32FF、U+1F100–1F1FF 归类为
  `enclosed`，Source/Wysiwyg 共用；
- 其他 East Asian Ambiguous 符号（`×`、`→`、`“”`、`±` 等）实测由 JetBrains
  Mono 覆盖，仍按窄 cell 处理，避免反向错位。

结果截图：

| 状态 | 截图 |
| --- | --- |
| 修复前 Wysiwyg（光标在 `知` 内部） | `ambiguous-caret-wysiwyg-before.png` |
| 修复前 Source（光标在 `知` 内部） | `ambiguous-caret-source-before.png` |
| 修复后 Source（光标在 `知`/`识` 边界） | `ambiguous-caret-source-after.png` |
| 修复后 Wysiwyg（光标在 `知`/`识` 边界） | `ambiguous-caret-wysiwyg-after.png` |

回归测试：

- `core::wysiwyg::tests::source_layout_uses_the_enclosed_advance_for_circled_numbers`；
- `core::wysiwyg::tests::font_metrics_sanitize_invalid_advances` 增加 enclosed 断言。

## 7. 可见行前缀实测（方案 A，2026-11-13）

为避免继续为每种字体/每个 East Asian Ambiguous 字符补规则，非表格行光标 x
改为使用 Slint 自身布局测量：

- `sync_caret` 从当前可视行生成 `prefix-spans`
  （`visual_line.start..caret_local`），复用 `ui_spans_for_range`，因此
  marker 显隐、tab 展开、粗体/斜体/标题字号与绘制一致；
- 根组件隐藏 `measure-prefix-layout` 用相同字体、字号、字重、斜体和
  `baseline-sentinel` 渲染这些 span；
- `painted-caret-x = measure-prefix-start + preferred-width`，光标矩形和隐藏
  IME 输入共用；前缀超过 8 KB 时回退到 `FontMetrics` 几何，避免超长单行每键重排；
- 表格单元格不启用该路径，仍使用 cell 几何。

结果：实际文档中 `①` 后的光标从 x=381（落在 `知` 内部）移动到 x=388
（`知`/`识` 边界）；Wysiwyg 同样对齐。

| 场景 | 截图 |
| --- | --- |
| Source `①` 行光标实测 | `measured-caret-source.png` |
| Wysiwyg `①` 行光标实测 | `measured-caret-wysiwyg.png` |
| `A★B`：`★` 未被类别探针覆盖，前缀实测仍把光标放在 `★`/`B` 边界 | `measured-caret-star.png` |

新增静态接线测试：
`tests/m8_5_ui_theme.rs::caret_x_uses_the_measured_prefix_layout`。

剩余范围：换行、选区端点、鼠标命中测试和表格单元格仍使用
`FontMetrics` 近似；完整统一布局源（方案 C）已记录在
[`ADR-0008`](../../decisions/ADR-0008-virtualized-source.md) 第 6 节，
未排期。

## 8. 待办

- 项目所有者使用真实微软拼音复核 Source 的组合输入、候选窗跟随、提交/取消、
  软换行续行与跨行选区替换；
- 复核通过后把 S1 状态改为“已完成”；若不通过，按 ADR-0008 回到 IME 输入桥
  重新评估。
