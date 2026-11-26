# W2 证据（Wysiwyg 软换行）

> 状态：**已完成**（2026-11-26 验收通过）。GUI/IME 手工验收于 2026-11-22 通过
> （项目所有者当前平台，无肉眼可见回归，未附截图）；W2-AC7 于 2026-11-26 复测达标：
> 1 MB 无换行全量重建 p95 36.96 ms、换行 43.10 ms、rewrap 4.30 ms、10 MB 打开
> 643.6 ms，证据见 [`PERF-phase4`](../PERF-phase4/README.md)。

> 日期：2026-11-06（2026-11-07 增补字体度量修复；2026-11-13 记录 CJK hinting 可见字高差异、CJK 避头尾与按可见标记动态换行；2026-11-16 增补行内 IME 组合输入与覆盖层回退；2026-11-18 增补选区行内预编辑；2026-11-19 增补鼠标跨行拖选修复；2026-11-26 W2-AC7 达标）
> 平台：Windows 11 专业版 10.0.26100 x64；性能复测 2026-11-26 使用 Debian GNU/Linux 13 x86_64（KDE Wayland）
> 机器：AMD Ryzen 5 7500F（6C/12T），32 GB RAM；性能复测 AMD Ryzen 7 7840HS，12 GB RAM
> 工具链：rustc/cargo 1.99.1
> 关联：ADR-0007、`milestones/W2-wysiwyg-word-wrap.md`
>
> 说明：第 4 节及以后保留各修复当时的验收记录（包括“待复核/待验收”字样）；
> 当前状态以本文件首部与第 22 节为准。

## 1. 结果

| 项目 | 结果 |
| --- | --- |
| 换行模型 | 每个源行保存 `visual_lines`；Slint `ListView` 按可视行实例化，源行通过 `visual_start` 映射 |
| 换行规则 | 非活动行按可见文本（隐藏标记 0 宽）；活动行按显示源码；单词边界/CJK 行首/行尾禁则/闭标点悬挂；链接标签整体、活动 URL 按字素断行；代码块按字素换行 |
| 标记显隐 | 光标进入/离开链接或行内样式时仅重排受影响源行；非活动行忽略隐藏标记宽度，普通纯文本行不抖动 |
| 光标/选区 | 按可视行命中、选择、拖选（按 y 映射到指针下的可视行）、双击选词；上下方向键跨可视行，Home/End 保持逻辑行 |
| IME | 隐藏输入按可视行文本与行内偏移同步；普通行及同一可视行内的纯文本选区把预编辑通过临时布局编辑参与换行，跨行时逐行高亮；表格单元格、跨可视行/含 Markdown 结构的选区回退到覆盖层 |
| 宽度变化 | 100 ms 防抖 `rewrap`，不重新解析 Markdown；保存视口顶部源偏移锚点并在模型重置后恢复，光标不在视口内也不会跳回顶部 |
| 开关 | `editor.word_wrap` 同时控制 Source 与 Wysiwyg；关闭时恢复 W1 单行 + 横向滚动 |
| 自动化 | `scripts/check.ps1` 通过；`m9_reliability` 新增 wrapped proptest；bridge 可视行模型测试 |

## 2. 验收对照

| AC | 结果 | 证据 |
| --- | --- | --- |
| W2-AC1 | 通过（Windows） | `wrap-on-800.png`、`wrap-on-1216.png`、`word-wrap-before.png`：段落/标题/列表/引用/代码按宽度换行、无横向滚动；`active_wrapped_list_continuation_aligns_with_the_text_after_its_prefix`、`clicking_any_wrapped_list_line_indents_the_whole_item` 覆盖活动列表项续行对齐与点击任意行整体缩进 |
| W2-AC2 | 通过（Windows + 2026-11-22 当前平台 GUI/IME 复核） | `word-wrap-after-click.png`（续行点击）、`preedit-wrapped-line.png`（IME 预编辑在续行）、`selection-visual-lines.png`（Shift+Down 跨可视行选择）、`drag-selection-visual-lines.png`（鼠标跨 4 条可视行拖选，Sel 396）、`selection-cross-lines-before/after.png` 与 `selection-later-line-before/after.png`（跨源行/非首行选择高亮修复）、`arrow-collapse-mouse-left/right.png` 与 `arrow-collapse-shift-left/right.png`（方向键折叠选区）、`shift-key-box-before/after.png`（Shift 键方框修复）、`ime-preedit-overflow-before/after.png` 与 `ime-preedit-overflow-800-after.png`/`ime-preedit-overflow-150-after.png`（行尾长拼音完整显示）、`ime-preedit-start-before/after.png`（覆盖层回退）、`ime-preedit-inline-start.png`/`ime-preedit-inline-line-end.png`/`ime-preedit-inline-start-800.png`/`ime-preedit-inline-start-150.png`（组合文本占据真实布局并换行）；`wrapped_caret_and_hit_test_round_trip`、`selection_geometry_is_split_per_visual_line`、`selection_segments_cover_every_source_row`、`plain_arrows_collapse_a_selection_to_its_edges`、`named_keys_are_not_inserted_as_text`、`drag_offsets_cross_visual_lines_in_both_directions`；真实 IME 复核见里程碑 2026-11-22 记录 |
| W2-AC3 | 通过（Windows） | `up_and_down_cross_visual_lines_and_home_end_stay_logical`、`up_down_across_wrapped_list_lines_preserves_horizontal_position`；手工方向键/Home/End |
| W2-AC4 | 通过（自动化 + Windows GUI 冒烟 + 2026-11-22 当前平台复核） | 非活动行隐藏标记 0 宽；活动行只重排受影响源行：`inactive_rows_ignore_hidden_inline_marker_widths`、`active_row_rewraps_when_markers_are_revealed_and_restores_when_inactive` |
| W2-AC5 | 通过（自动化 + 2026-11-22 当前平台 GUI） | `wrap-off-1216.png`（关闭后单行 + 横向滚动）；`rewrap_updates_geometry_without_reparsing_and_is_reversible`；设置持久化；设置对话框即时切换未单独截图（§5 按需） |
| W2-AC6 | 通过（Windows） | 800×600 窗口与大纲宽度变化后防抖 rewrap；`scroll-anchor-before/after-outline.png`：鼠标滚轮/会话滚动到 section 21，光标在 Ln1 时打开大纲仍停留在 section 20/21；无 panic |
| W2-AC7 | 通过（2026-11-26：1 MB 无换行 p95 36.96 ms、换行 43.10 ms、rewrap 4.30 ms、10 MB 打开 643.6 ms） | [`PERF-phase4`](../PERF-phase4/README.md)；1 MB 换行/rewrap 基准串行运行，10 MB 工作集峰值沿用 2026-11-15 Windows 250.3 MB 证据；完整输出见 [`PERF-phase4/wysiwyg-performance.txt`](../PERF-phase4/wysiwyg-performance.txt)、[`PERF-phase4/m9-performance.txt`](../PERF-phase4/m9-performance.txt)、[`PERF-phase4/quality-gate.txt`](../PERF-phase4/quality-gate.txt) |
| W2-AC8 | 通过 | `tests/m9_reliability.rs::wrapped_layout_keeps_visual_lines_and_carets_valid`（48 cases）+ core 单元测试 |
| W2-AC9 | 通过（Windows） | `scale-150.png`、`scale-200.png`、`wrap-on-800.png`：800×600 与 150%/200% 下换行可读 |
| W2-AC10 | 通过 | README/README.en/CHANGELOG/M9/roadmap 与 ADR-0007 已更新 |
| W2-AC11 | 通过 | `content_y_anchor_maps_to_visual_lines_and_survives_rewrap`；`scroll-anchor-before/after-outline.png`；代际 generation 取消过期恢复 |
| W2-AC12 | 通过（自动化 + 2026-11-22 当前平台 GUI） | `soft_wrap_keeps_cjk_closing_punctuation_off_line_start`、`soft_wrap_keeps_cjk_opening_punctuation_off_line_end`、`soft_wrap_keeps_ascii_words_and_hangs_an_unplaceable_closing_mark`、`source_soft_wrap_applies_the_same_cjk_prohibitions`；完整 UAX #14 暂缓，见第 16 节 |
| W2-AC13 | 通过（自动化 + Windows GUI 冒烟 + 2026-11-22 当前平台复核） | `soft_wrap_uses_rendered_width_and_reveals_the_link_on_the_active_row`、`inactive_rows_ignore_hidden_inline_marker_widths`、`rewrap_preserves_the_active_rows_revealed_markers`；见第 17 节 |

## 3. 自动化命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance open_10mb_release -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance twenty_thousand_lines_release -- --ignored --nocapture --test-threads=1
```

结果：`quality-gate.txt` 末行 `All quality gates passed.`；性能输出见 `performance.txt`。
2026-11-26 当前平台（Debian 13）按同一 cargo 命令复跑通过，输出见
[`PERF-phase4/quality-gate.txt`](../PERF-phase4/quality-gate.txt)；性能数据见
[`PERF-phase4`](../PERF-phase4/README.md)。

新增/更新测试：

- `core::wysiwyg`：软换行覆盖/单词边界/CJK/代码、光标与命中往返、跨可视行上下移动、
  逐行选区、拖选 y 映射、按可见标记动态换行、rewrap 可逆、可视索引映射、
  内容 y → 可视行 → rewrap 锚点往返、CJK 行首/行尾禁则与闭标点悬挂；
- `ui_bridge::wysiwyg`：可视行模型按需构建、续行无 bullet、续行 IME 前缀/后缀；
- `tests/wysiwyg_editing.rs`：IME 预编辑宽度探针、溢出左移、隐藏输入平移与
  IME 光标区域重新发送的 UI 静态接线；
- `tests/m9_reliability.rs`：任意 Unicode + 宽度下可视行范围/光标位置合法。

## 4. 性能（release，Windows 11）

| 场景 | 结果 | 目标 |
| --- | --- | --- |
| 1 MB 解析 + 布局（无换行） | 39.4 ms | — |
| 1 MB 解析 + 布局（无换行） | 43.4 ms | — |
| 1 MB 编辑重建 p95（无换行） | 41.3 ms | < 50 ms（M9） |
| 1 MB 编辑重建 p95（600 px 换行） | 43.6 ms | < 50 ms（W2） |
| 1 MB rewrap p95（420↔380 px 压力） | 11.4 ms | < 50 ms（W2） |
| 10 MB 打开（含换行布局） | 540.4 ms（读 15.5 / 解析 212.5 / 布局 312.4） | < 3 s |
| 10 MB 工作集峰值 | 268.2 MB | ≤ 300 MB |
| 20k 行布局（换行） | 15.0 ms；工作集 23.9 MB | ≤ 200 MB |

> 10 MB 与 20k 行基准已改为走生产路径的 `build_*_with_font_wrap`。
>
> 2026-11-15 复测（第一阶段，见 [`PERF-phase1`](../PERF-phase1/README.md)）：
> 修复布局二次扫描后，1 MB `parse + layout` 为 50.5 ms，无换行全量重建 p95
> 47.3 ms（median 44.9），360 px 换行全量重建 p95 66.7 ms，1 MB rewrap p95
> 16.9 ms，10 MB rewrap p95 63.6 ms；10 MB 打开约 625 ms / 工作集峰值
> 250.3 MB。W2-AC7 的 50 ms 目标
> 当前仅中位数达标、p95 略超；漂移来自 2026-11-13 动态标记换行与 W3/P7
> 行元数据增长，不是第一阶段引入。`tests/wysiwyg_performance.rs` 的换行
> 全量重建守卫暂按 100 ms（全量路径，不是 M9 的逐键增量目标），W2 仍保持
> “待验收”，不得据此改为已验收。
>
> 2026-11-15 第二阶段（见 [`PERF-phase2`](../PERF-phase2/README.md)）：
> 普通段落回车改为拆分未格式化顶层段落/Source 行（1 MB p95 2.8 ms、
> 10 MB p95 26 ms），单行选区替换约 0.006 ms；软换行拆分通过
> `LayoutEdit.inserted_visual` 正确增删视觉行，不 reset `ListView`。
> 列表/引用/代码/表格、带行内格式的段落仍回退全量。W2 的换行全量重建
> 仍为约 67 ms p95；W2-AC7 的 50 ms 目标只对无换行全量重建满足，换行路径
> 仍超 50 ms，待项目所有者决定优化或记录例外。
>
> 2026-11-26 第四阶段（见 [`PERF-phase4`](../PERF-phase4/README.md)）：换行改为
> `WrapToken` 流水线（ASCII 按字节、CJK 按字符，emoji/组合字符回退 grapheme），
> 行宽已足够时跳过 wrap mask，`style_line` 按 run/marker gap 分段。1 MB 无换行
> 全量重建 p95 36.96 ms、换行 p95 43.10 ms、rewrap p95 4.30 ms、10 MB 打开
> 643.6 ms，W2-AC7 达标。基准须串行运行；并行执行时 CPU 争用会让 1 MB 全量
> 重建 p95 退化到 105–122 ms。
> 1 MB 换行编辑使用 600 px 视口（800×600 窗口去掉大纲/边距后的近似宽度）；
> rewrap 使用 420↔380 px 的更窄压力视口。

## 5. 手工验收与截图

| 文件 | 内容 |
| --- | --- |
| `wrap-on-1216.png` | 1216×839 默认开启：长段落按宽度换行 |
| `wrap-on-800.png` | 800×600：长段落换行、无横向滚动 |
| `word-wrap-before.png` | 800×600 固定夹具：标题（4 行）、列表续行、引用续行、代码块换行 |
| `word-wrap-after-click.png` | 点击标题续行后仍保持换行点；光标附近标记显示 |
| `preedit-wrapped-line.png` | 点击续行后 IME 预编辑框出现在该可视行（`CHAINNOTE_WYSIWYG_PREEDIT` 探针） |
| `selection-visual-lines.png` | 点击后 Shift+Down 跨可视行选择，选区逐行绘制 |
| `drag-selection-visual-lines.png` | 从可视行 0 拖到可视行 4：选区逐行绘制，状态栏 `Sel 396` 与剪贴板一致 |
| `scroll-anchor-before.png` | 会话恢复到 `scroll-anchor.md` 的 section 21/22，光标在 Ln1（视口外） |
| `scroll-anchor-after-outline.png` | 打开大纲（编辑区变窄、重新换行）后仍停留在 section 20/21，未跳回顶部 |
| `wrap-off-1216.png` | `word_wrap: false`：恢复单行 + 横向滚动 |
| `settings-word-wrap.png` | 设置界面自动换行开关及新提示文案 |
| `scale-150.png` / `scale-200.png` | 800×600 下 150%/200% 缩放换行 |

复现：

1. 用临时 `APPDATA`/`LOCALAPPDATA` 隔离配置；
2. 默认 `word_wrap: true` 启动 `target/release/chainnote.exe`；
3. 打开 `fixtures/files/long-line.md` 或 `fixtures/markdown/word-wrap.md`；
4. 在换行处点击/拖选，`Ctrl+,` 切换自动换行后重新应用；
5. 截图使用 `spikes/capture-window.ps1` / `spikes/click-window.ps1`（`SetCursorPos` +
   `mouse_event`；多步操作使用临时 PowerShell 包装脚本）。

滚动锚点复现：

1. 用临时 `session.json` 打开 `fixtures/markdown/scroll-anchor.md`，`cursor: 0`、
   `wysiwyg_scroll: -3000`、`outline_visible: false`；
2. 不传命令行参数启动，让会话恢复滚动位置（截图 `scroll-anchor-before.png`）；
3. 点击工具栏 **Outline** 使编辑区变窄并触发 rewrap；
4. 视口应仍停留在 section 20/21 附近，而不是跳回光标所在的 Ln1/顶部
   （截图 `scroll-anchor-after-outline.png`）。

## 6. 2026-11-07 IME 抖动修复（待真实 IME 复核）

项目所有者反馈：拼音输入法提交中文后光标所在行抖动，删除中文后同样抖动。

自动化无法进入真实微软拼音组合路径（`SendKeys`/`SendInput` 只验证了逐字提交），
因此本轮修复以结构性问题为主，并用隔离 `APPDATA` 的 Windows GUI 冒烟复核视口
稳定性：

| 修复 | 文件 | 说明 |
| --- | --- | --- |
| 编辑后保留视口顶部 | `src/ui_bridge/wysiwyg.rs` | `rebuild_preserving_scroll` 记录顶部像素，模型重置后立即恢复，并在下一事件循环用新的 `content-height` 再恢复一次；光标可见性检查延后，避免用过期高度抢先滚动 |
| 不重复聚焦 IME 桥 | `src/ui_bridge/wysiwyg.rs`、`ui/app-window.slint` | 新增只读属性 `hidden-focused`；仅在隐藏输入失焦时调用 `focus-hidden`，避免提交/删除回调中重入重置组合上下文 |
| 固定 span 行内盒 | `ui/app-window.slint` | 光标行、预编辑框与普通 span 的 `Text` 统一 `height: parent.height`，消除混合 CJK/Latin span 的 preferred-height 基线差 |

自动化结果：

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

全部通过；新增 `ui_bridge::wysiwyg::tests::scroll_anchor_maps_the_top_pixel_to_a_visual_line`。
focus 探针（临时 `CHAINNOTE_FOCUS_TRACE=1`）在逐字 CJK 提交与 Backspace 删除时
均为 `hidden_focused=true`，确认编辑回调不再重复调用 `focus-hidden`。

复现脚本（临时，未归档）：使用 `SendInput` 逐字发送 CJK，检查编辑前后同一
静态行的像素 y 坐标、`editor-scroll-y` 与 `content-height`；本次覆盖了普通段落、
标题、粗体混合行、换行行和文末滚动位置，未再出现视口/行基线抖动。

**仍需项目所有者用真实微软拼音复核**：在换行处组合输入中文、提交、Backspace
删除，确认光标行不再抖动；通过后 W2-AC2 才可标记完成。

## 7. 2026-11-07 字体度量实测修复（Windows GUI 复核）

项目所有者要求检查 WYSIWYG 的字体度量近似。静态走查、`W1/cjk-emoji.png` 像素测量
与字体表核对确认了四类系统误差：

| 问题 | 旧行为 | 实测 |
| --- | --- | --- |
| emoji / ZWJ | 固定 `12/7` cell（≈1 em），ZWJ 按码点累加 | Segoe UI Emoji 单 emoji `2812/2048 = 1.373 em`；`👨‍👩‍👧‍👦` 由 fallback 字体合成一个 glyph，旧模型按 4 个 emoji 计约 56 px |
| 采样量化 | 40 个 `M` 的 `preferred-width` 被 Slint `ceil` 后除以 40 | 14 px 下 8.225 px/char，比真实 8.203 大约 0.022 px/char；100 字符约 +2.2 px |
| CJK 比例 | 固定 `12/7` cell，只在 ratio=7/12 时等于 1 em | 运行时 ratio≈0.5875 时每字约 +0.1 px；30 字约 +3 px |
| span/空格 | 整 span 用 `round`，空格加 `1/28` cell 魔法修正；部分前缀不加 | Slint `text_layout_info` 用 `ceil`；Cascadia Mono 的 space 与 M advance 相同（`1200/2048`），`/28` 没有字体依据 |

修复内容：

- `core::wysiwyg::FontMetrics`：ASCII/space/CJK/带圈数字/emoji/ZWJ/flag/VS16 的 em 比例；
  `FontMetrics::from_advances` 负责从逻辑像素换算并降级非法值。
- `ui/app-window.slint`：8 个隐藏 `Text` 探针（`M`×200、空格×100、`中`×100、
  带圈数字×40、emoji×20、ZWJ/flag/VS16 各×10），字体族/字号变化后重新测量。
  （带圈数字探针为 2026-11-13 S1 光标修复补充。）
- `src/ui_bridge/mod.rs`：`editor-metrics-changed(EditorFontMetrics)` 应用测量值；
  字体变化不再把 metrics 清零，新探针会触发一次重建。
- `core::wysiwyg`：按 grapheme 分类 ZWJ、regional-indicator pair、VS16；
  span 宽度改为 `ceil` 对齐 Slint；删除 `/28`，空格使用实测 advance；
  IME 隐藏输入的 `column_in_line × char_width` 自动使用同一份 metrics。

运行时探针 `CHAINNOTE_FONT_TRACE=1`（Windows 11，隔离 `APPDATA`）：

```text
Cascadia Mono 14px:
  advance=8.205 space=8.206 narrow=8.210 wide=14.000 emoji=19.250 zwj=17.600 flag=14.700 vs16=19.300
  -> cell=0.5861 space=0.5861 narrow=0.5864 wide=1.000 emoji=1.375 zwj=1.257 flag=1.050 vs16=1.379
Consolas 20px:
  advance=11.000 space=11.000 narrow=11.000 wide=20.000 emoji=27.500 zwj=25.100 flag=21.000 vs16=27.500
  -> cell=0.5500 space=0.5500 narrow=0.5500 wide=1.000 emoji=1.375 zwj=1.255 flag=1.050 vs16=1.375
```

`space == advance` 证实旧模型的 `/28` 空格修正不成立。

GUI 复核（`spikes/click-window.ps1`，点击 `fixtures/markdown/cjk-emoji.md` 的 Emoji
行后按 `End`）：

| 截图 | 内容 |
| --- | --- |
| [`font-metrics-emoji-end-14.png`](font-metrics-emoji-end-14.png) | Cascadia Mono 14 px；光标落在行尾 `。` 单元格末端（像素 x≈218）。旧模型会偏右约 37 px（约在 x≈255） |
| [`font-metrics-consolas20-end.png`](font-metrics-consolas20-end.png) | Consolas 20 px；光标落在 `。` 单元格末端（x≈302）。旧模型会偏右约 38 px（约在 x≈340） |

自动化：

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

### 7.1 非等宽字体检测与警告

- 新增 `i`×100 探针；`FontMetrics::looks_monospace()` 用 `space/cell` 与
  `narrow/cell` 是否在 ±10% 内判断。
- 实测 Segoe UI 14px：`advance=12.575 space=3.728 narrow=3.400`（`space/cell=0.296`、
  `narrow/cell=0.270`），判定为非等宽；Cascadia Mono 14px：`advance=8.205
  space=8.206 narrow=8.210`，判定为等宽。
- 非等宽时编辑器顶部显示可关闭的黄色警告，不阻止 Source 模式编辑；字体族变化会
  重置“已关闭”状态，字号变化不会重复打扰。
- 完整比例字体排版不在本轮范围，已列入 `doc/roadmap.md` 后续候选 **P5**（未排期）；
  P5 需要逐字形/簇几何或与渲染一致的 shaping 度量层。
- GUI 证据：[`font-warning-segoe.png`](font-warning-segoe.png)（Segoe UI 显示警告）、
  [`font-warning-cascadia.png`](font-warning-cascadia.png)（Cascadia Mono 无警告）、
  [`font-warning-dismissed.png`](font-warning-dismissed.png)（点击 × 后隐藏）。

### 7.2 移除 M5 分栏预览面板

- 删除 `ui/app-window.slint` 的 `PreviewRow`/`PreviewCell`/`PreviewTableRow`、
  分栏拖动/预览 ListView、预览相关属性和回调。
- 删除 `src/ui_bridge/preview_model.rs`、预览定时器/重建函数、搜索自动隐藏逻辑、
  会话 `preview_scroll`/`preview_visible`/`preview_ratio` 字段和控制器预览缓存。
- `core::markdown` 解析模型保留给 WYSIWYG/统计；链接确认测试迁移到
  `tests/link_confirmation.rs`，旧 `tests/markdown_preview.rs` 的预览刷新测试随面板删除。
- 旧 session JSON 中的未知 `preview_*` 字段由 serde 忽略；新 session 不再写入。
  回归测试 `legacy_session_preview_fields_are_ignored`；GUI 证据
  [`legacy-session-no-preview.png`](legacy-session-no-preview.png)：带
  `preview_visible/preview_ratio/preview_scroll` 的旧 session 正常恢复文档，不显示分栏。

性能复测（release）：1 MB 编辑 p95 43.4 ms，1 MB wrapped p95 49.1 ms，rewrap
p95 12.3 ms，10 MB 打开 553.8 ms / 峰值 271.3 MB，20k 行 15.1 ms；与修复前同一
量级。原始输出见 [`performance-font-metrics.txt`](performance-font-metrics.txt)。

新增 `core::wysiwyg` 测试：`measured_emoji_cluster_advances_drive_columns`、
`text_presentation_symbols_keep_one_cell`、
`measured_space_advance_is_used_in_partial_and_whole_spans`、
`span_width_uses_slint_ceiling_instead_of_rounding`、
`font_metrics_sanitize_invalid_advances`、
`non_monospace_metrics_are_flagged`、
`columns_agree_between_full_and_prefix_scans`。

仍需注意：

- 任意 ZWJ 变体共用家庭序列的实测 advance；不同 ZWJ 组合可能相差几 px。
- flag/VS16 也使用代表序列的实测值；非等宽字体、粗体/斜体的独立 advance 仍不保证。
- M5 分栏预览面板已移除；`core::markdown` 模型保留给 WYSIWYG/统计。
- 真实微软拼音复核仍待项目所有者；W2 保持“待验收”。

### 7.3 2026-11-07 英文行插入/删除中文的行抖动修复

项目所有者反馈：当前行全部为英文时输入中文，当前行会抖动；删除新增中文后再抖动一次。

根因是 Slint 的 `Text` 在 `vertical-alignment: center` 下按 **fallback 字体的 ascent/descent**
居中行盒。纯英文行只使用 Cascadia Mono；加入中文后回退字体（Microsoft YaHei 等）
的 ascent 更大，整行基线向下移动约 1 px（字体/字号更大时更多），删除后移回。

复现与像素测量（`fixtures/markdown/ime-line-jitter.md`，点击英文行后粘贴
“中文测试”，再删除）：

| 状态 | 英文前缀 ink 行（14 px） |
| --- | --- |
| 修复前：纯英文 | 223–235 |
| 修复前：加入中文后 | 224–236（整行下移 1 px） |
| 修复后：纯英文 | 223–235 |
| 修复后：加入中文后 | 223–235 |

修复：

- WYSIWYG 的 span、预编辑和前缀/后缀 `Text` 改为 `vertical-alignment: top`；
- 三个行内 `HorizontalLayout` 使用 `y: row.font-size * 0.15`，近似原来的居中视觉位置；
- 行的文字顶部不再跟随 fallback ascent，插入/删除中文时基线保持不变。

复测：

- Cascadia Mono 14 px / 20 px：英文前缀行范围分别保持 223–235 / 252–271；
- 标题 28 px：159–192 保持；emoji 插入：223–235 保持；
- 预编辑框仍位于光标处，提交后行不移动；
- 静态回归：`tests/m8_5_ui_theme.rs::wysiwyg_rows_top_align_text_for_fallback_baseline_stability`；
- Consolas 20 px 仍观察到约 2 px 行位移（其 fallback descent/ascent 差异更大），
  已记录为已知限制并归入 roadmap P5；默认 Cascadia Mono 已修复。

证据：

- [`ime-jitter-center-before.png`](ime-jitter-center-before.png)、
  [`ime-jitter-center-after.png`](ime-jitter-center-after.png)：修复前纯英文/插入中文；
- [`ime-jitter-fixed-before.png`](ime-jitter-fixed-before.png)、
  [`ime-jitter-fixed-after.png`](ime-jitter-fixed-after.png)：修复后同一位置。

> 真实微软拼音组合输入仍需项目所有者复核；本轮用剪贴板/直接文本插入复现同一
> 布局重建路径（IME 提交也走 `line_diff` 事务）。

### 7.4 2026-11-11 全中文行追加英文的行抖动修复

项目所有者在 **JetBrains Mono 16 px** 下反馈：一行全为中文时，向行末输入英文
字母会让整行文字上下抖动。默认 Cascadia Mono 14 px 未复现，说明该问题取决于
主字体的 CJK 回退度量。

复现与像素测量（`fixtures/markdown/ime-cjk-line-jitter.md`，1100×800，word
wrap 开启，光标置行末后输入 `abc`）：

| 状态 | 第一行中文 ink 行 |
| --- | --- |
| 修复前：纯中文 | 124–139 |
| 修复前：追加 `abc` | 123–138（整行上移 1 px） |
| 修复后：纯中文 | 123–138 |
| 修复后：追加 `abc` | 123–138 |
| 修复后：删除 `abc` | 123–138 |

根因：Slint/parley 的行盒 ascent 取本行字体 run 的组合结果。纯中文行完全由
CJK 回退字体成形，插入 ASCII 后主字体 run 参与，行盒 ascent 切换到另一组
度量，`vertical-alignment: top` 只固定行顶，无法固定基线，于是整行文字移动。
探针确认：显式指定 Microsoft YaHei / SimSun / DengXian / Cascadia Mono 时
纯中文与追加英文的基线一致，只有缺少 CJK 覆盖且回退度量不同的 JetBrains Mono
发生位移。

修复：

- 在 `ui/app-window.slint` 增加零宽哨兵 `baseline-sentinel: "\u{200B}"`；
- 所有普通行、表格单元格的 `span.text` 以及两处 IME 预编辑 `Text` 都追加该
  哨兵。每个 `Text` 元素因此始终包含主字体的零宽 run，纯中文行与追加英文后的
  行盒 ascent 相同；哨兵不可见、advance 为 0，不影响光标/选区几何、复制文本
  或预编辑框宽度；
- 该改动让所有行统一采用“主字体参与”的基线；修复前的纯中文行会整体移动约
  1 px，之后追加/删除英文不再产生逐行抖动。

自动化覆盖：

- `tests/m8_5_ui_theme.rs::wysiwyg_rows_top_align_text_for_fallback_baseline_stability`
  断言哨兵定义、7 处 span 绑定和 2 处预编辑绑定；
- 完整门禁 `cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、
  `cargo test --all-targets` 通过。本轮用真实窗口截图 + 像素扫描复现/复测
  （`SendKeys` 输入 ASCII，无需 IME）；真实微软拼音复核仍待项目所有者执行，
  本轮未提交新的截图证据文件。

### 7.5 2026-11-13 CJK hinting 可见字高差异（未修复）

项目所有者反馈：默认 JetBrains Mono 16 px 下，`没有` 的 `没` 明显比 `有` 矮；
`**正确做法**` 的 `做` 中心偏高。复核确认不是 advance、行盒或 span 拆分问题：
所有汉字仍占 1em（16 px）列宽和 24 px 行盒，光标/选区几何不受影响；差异来自
默认 `renderer-femtovg` 的字体 hinting 与整像素 y 取整。

复现：`fixtures/markdown/cjk-hinting.md`，Windows 11，1216×800，默认
JetBrains Mono 16，Wysiwyg，word wrap 开启。像素扫描（灰度阈值 170；不同行 y
位置的结果会变化，下表为固定夹具中的代表行）：

| 场景 | 默认 femtovg | software（`SLINT_BACKEND=winit-software`） |
| --- | --- | --- |
| 普通 `没有`（首行） | `没` h13 / `有` h14 | `没`/`有` 均 h15 |
| `**没有**` | `没` h14（center 178.5）；`有` h17（center 179.0） | `没`/`有` 均 h15（center 180.0） |
| `**正确做法**` | `做` h16（center 274.5）；`正/确` 275.0；`法` 275.5 | `做/确/法` h15（center 276.0）；`正` h14（276.5） |
| 普通 `没有 没有 没有` | `没`/`有` 均 h14（center 226.5），说明同一文本换行后取整结果也会变 | 均 h15（center 228.0） |

同一字体 16.5/17 px 下该例基本对齐（17 px 的 `**做 正 确 法**` 四字中心均为
286.0），说明这是字号相关的栅格化取整，不是字体文件缺字或基线计算错误。

根因：

- `femtovg-0.27.0/src/text.rs` 的 `.hint(true)`（约第 762 行）和
  `glyph.y.round()`（约第 550 行）；Slint 1.18 默认 `renderer-femtovg`。
- hinting 会按字形把轮廓吸附到像素网格；CJK fallback（Microsoft YaHei）在
  16 px 下 `没`/`有` 的调整量不同，且随行 y 位置变化。
- 布局只负责 1em advance 与固定行盒；Slint `Text` 没有 per-glyph y 或墨迹框
  属性，`vertical-alignment`/`line-height`/`font-size`/`letter-spacing` 都不能
  只调整某个字形的栅格化结果。逐字固定 1em 盒子只保证布局空间（当前已经一致），
  不改变可见墨迹高度。

候选方案（均未采用）：

- **software 渲染器**：上表已验证 `没/有` 均 h15；需要重跑 1 MB/10 MB 输入、
  滚动、150%/200% 缩放和视觉基线，代价是 CPU 渲染、文字略柔。
- **patch/fork femtovg**：`.hint(false)`，最好补 subpixel y；保留 GPU，但需要
  vendor/上游变更或升级 Slint，不能只改 UI 属性。
- **换 CJK 字体**：本机测试 SimSun 16 px 下 `没/有` 均 h15，但宋体风格且
  Windows-only；DengXian/Noto Sans SC 约 1 px 且触发非等宽警告；只换
  Cascadia/Consolas 等拉丁字体无效，因为中文仍回退 YaHei。不是通用解。

结论：当前按已知限制记录，不修改字体或渲染路径；W2 仍待真实微软拼音复核。

## 8. 2026-11-07 跨源行/非首行选择高亮修复

项目所有者反馈：鼠标左键长按拖选时，选区高亮与实际选中的内容不一致。

根因：`selection_segments_for_row_visible` 收到的是全局文档偏移，而
`visual_lines` 与 `x_at_local_in_line_visible` 使用行内偏移。旧实现直接用全局
`start`/`end` 与行内可视行边界比较，导致跨源行选择只有第一条源行有高亮；
在 `source_start > 0` 的某一行内拖选时整行被跳过（状态栏有 `Sel N`，界面无高亮）。

修复：先 clamp 全局边界并减去 `source_start`，再计算可视行 segment。

| 证据 | 内容 |
| --- | --- |
| [`selection-cross-lines-before.png`](selection-cross-lines-before.png) | 同一拖选，修复前仅第一条源行高亮（`Sel 121`） |
| [`selection-cross-lines-after.png`](selection-cross-lines-after.png) | 修复后三条源行逐行高亮（`Sel 121`） |
| [`selection-later-line-before.png`](selection-later-line-before.png) | 第二条源行内拖选，修复前 `Sel 24` 但无高亮 |
| [`selection-later-line-after.png`](selection-later-line-after.png) | 修复后同一行内选区完整高亮 |

自动化：

- `core::wysiwyg::tests::selection_segments_cover_every_source_row`；
- `core::wysiwyg::tests::selection_segments_are_row_local_for_later_rows_and_wrapped_lines`；
- `ui_bridge::wysiwyg::tests::row_model_marks_selection_on_non_first_rows`；
- `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets`、`cargo build --release` 均通过。

## 9. 2026-11-07 方向键折叠选区修复

项目所有者反馈：Shift+方向键选区与鼠标选区后按左/右方向键的结果不一致；预期
Left 定位于选区第一个字符左侧，Right 定位于最后一个字符右侧。

根因：`move_or_select` 的非 Shift 分支从当前焦点端 `cursor` 移动一字符，没有使用
规范化后的 `selection.start/end`；反向选区（焦点在当前选区左端）时 Left 会越过
起点，Right 也可能停在选区内部。

修复：非 Shift 的 Left/Right 先折叠到规范化选区边界（Left → start，Right → end），
其他方向键和 Shift+方向键行为不变。

| 证据 | 内容 |
| --- | --- |
| [`arrow-collapse-mouse-left.png`](arrow-collapse-mouse-left.png) | 鼠标拖选后按 Left：`Ln 1, Col 1`，`Sel 0` |
| [`arrow-collapse-mouse-right.png`](arrow-collapse-mouse-right.png) | 鼠标拖选后按 Right：`Ln 1, Col 29`，`Sel 0` |
| [`arrow-collapse-shift-left.png`](arrow-collapse-shift-left.png) | Shift+Left 选区后按 Left：折叠到选区起点，`Col 28`，`Sel 0` |
| [`arrow-collapse-shift-right.png`](arrow-collapse-shift-right.png) | Shift+Right 选区后按 Right：折叠到选区终点，`Col 23`，`Sel 0` |

自动化：`ui_bridge::wysiwyg::tests::plain_arrows_collapse_a_selection_to_its_edges`；
`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
`cargo test --all-targets`、`cargo build --release` 均通过。

## 10. 2026-11-07 Shift 键插入方框修复

项目所有者反馈：选中内容后按一下 Shift，被选中内容变成一个方框。

根因：Slint 的 `key-pressed` 把修饰键/功能键也作为字符串上报：Shift `U+0010`、
ShiftR `U+0015`、CapsLock `U+0014`，F1–F24 等为 `U+F700..=U+F748`。
`handle_key` 的文本回退分支在选区非空时直接把非空 `text` 交给 `insert_text`，
因此 Shift 替换了选区，`U+0010` 渲染为控制字符方框。

修复：新增 `is_text_input`，只允许非空、非控制字符、且不在 Slint 私有键码区间的
文本进入替换逻辑；空格、中文、emoji 和普通字符不受影响。

| 证据 | 内容 |
| --- | --- |
| [`shift-key-box-before.png`](shift-key-box-before.png) | 选区后按 Shift：选区被 `U+0010` 替换，行首出现方框，文档变脏 |
| [`shift-key-box-after.png`](shift-key-box-after.png) | 同一操作后：选区保持 `Sel 21`，无方框，文档不变脏 |

自动化：`ui_bridge::wysiwyg::tests::named_keys_are_not_inserted_as_text`；
`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
`cargo test --all-targets`、`cargo build --release` 均通过。

## 11. 已知限制

- 普通单行输入/删除已走增量布局；回车、跨行删除/粘贴、标记字符、格式化、
  撤销/重做和宽度变化仍会全量重建并重置 `ListView` 模型。
- 大纲/字数统计仍由 200 ms 防抖的完整 Markdown 解析更新；10 MB 文档在停止输入
  后仍有一次约 0.2 s 的解析峰值，这是后续可继续优化的点。
- 换行按实测 glyph class（ASCII/space/CJK/emoji/ZWJ/flag/VS16）的 advance 计算；
  任意 ZWJ 变体、非等宽字体以及粗体/斜体仍使用代表值近似（见第 7 节）。
- 窗口/大纲宽度变化后的 rewrap 会重置 `ListView` 模型；当前通过视口顶部源偏移 + 行内像素偏移
  恢复位置。极端情况下（文档在 rewrap 前刚被编辑、或光标行高度变化很大）可能出现
  一行以内的像素级偏差，但不会跳回顶部。
- 非活动行把隐藏标记按 0 宽参与换行；活动行按显示的源码重排。光标进入/
  离开链接或行内样式时该行行高与后续行位置会变化，模型重置后按视口锚点恢复。
- 软换行使用局部 CJK 避头尾表，不是完整 UAX #14；泰文/高棉文等复杂上下文
  断行未覆盖。完整 UAX #14 会新增 URL、ASCII 符号或 Markdown 标记断点，暂缓；
  迁移条件见 ADR-0007 第 3 节和第 16 节。
- 表格/图片/分隔线占位保持单行；代码块按字素换行。
- 非等宽字体显示警告但 WYSIWYG 仍按单一 cell 近似，不保证比例字体的光标/选区；
  Source 模式不受影响。
- 默认 femtovg 的 CJK hinting 会让同字号、同样式的可见墨迹高度/中心出现
  1–3 px 差异（见 7.5）；布局 advance 与行盒一致，光标/选区不受影响。未修复。
- 英文行插入/删除中文的行位移已按默认 Cascadia Mono 修复；Consolas 等 fallback
  ascent/descent 差异更大的字体仍可能有 1–2 px 行位移，归入 roadmap P5。
- macOS/Linux 的字体度量、IME 与 150%/200% 缩放仍未在本轮验证；三平台验收仍属
  M9 发布收尾项。

## 12. 2026-11-08 普通输入增量编辑

问题：每次输入都会 `markdown::parse` 全文、全量构建 `WysiwygLayout`，并
`notify.reset()` 整个 `ListView` 模型。1 MB 文档的布局重建约 41–49 ms/键，
10 MB 约 0.5 s/键且伴随数百 MB 分配。

修复：

- `WysiwygLayout::apply_local_edit` 只接受单行普通文本插入/删除；更新该行
  text/spans/换行/高度，按字节差平移后续行偏移，并返回可视行增量和高度增量。
- `WysiwygRowsModel` 用 `row_changed` / `row_added` / `row_removed` 替代
  `reset()`；只刷新编辑行、旧/新光标行和选区行。
- 回车、跨行、标记字符、块级前缀变化、格式化、撤销/重做仍走全量重建。
- `Document::replace_range` 增量维护 `LineIndex` 和字符计数；格式化/链接命令
  复用布局只读范围缓存；标签模型仅在可见状态变化时 `set_vec`。

基准（release，Windows 11；仅布局路径，不含 Document/Slint 绘制）：

| 场景 | 结果 |
| --- | --- |
| 1 MB 普通文本增量布局 | median 0.034 ms，p95 0.076 ms（55,291 行） |
| 10 MB 普通文本增量布局 | median 1.875 ms，p95 3.709 ms（482,637 行） |
| 1 MB 全量重建基线（修复前） | median ~41 ms，p95 ~44 ms |
| 10 MB 全量解析 + 布局（修复前） | 约 500 ms/键 |

原始输出见 [`incremental-edit.txt`](incremental-edit.txt)。

新增测试：

- `core::wysiwyg::tests`：`local_insert_*`、`local_delete_*`、
  `local_edit_with_wrapping_matches_full_rebuild`、
  `random_plain_edit_sequences_match_full_rebuild`（5 组文档 × 160 次随机编辑，
  每次增量结果与全量重建逐行比较）、`local_edit_rejects_structural_changes`、
  `readonly_ranges_merge_adjacent_rows`；
- `core::document::tests`：`replace_range_keeps_incremental_line_index_in_sync`、
  `random_replacements_keep_line_index_and_char_count_in_sync`、
  `char_count_tracks_unicode_replacements`；
- `ui_bridge::wysiwyg::tests::local_edit_notifies_rows_without_resetting_the_model`；
- `app::editor_controller::tests`：`readonly_cache_includes_line_end_and_excludes_next_line_start`、
  `clamp_after_edit_matches_the_materialized_expected_text`。

> 说明：以上增量数值只覆盖布局更新；Document 的 `LineIndex` 平移、
> 状态栏和 Slint 行更新为常数级/行级。更大文档或结构编辑仍按全量路径记录。

> 剩余的全量路径（结构编辑、meta、rewrap、恢复、查找）及优先级见
> [`doc/performance-bottlenecks.md`](../../performance-bottlenecks.md)。

## 13. 2026-11-10 点击光标就近字形边界

问题：Wysiwyg 中点击字符右半部分时，插入光标仍定位到该字符左侧；只有点击
位置接近字符末端才定位到右侧。

修复：`local_at_column` 改为按字形中点吸附（左半 → 字符左边界，右半 →
字符右边界）。非 ASCII 文本统一按 grapheme 迭代，避免组合字符、emoji ZWJ
序列被拆开；隐藏 Markdown 标记的 `local_at_display_column` 同步改为按可视
字形中点吸附；表格单元格点击复用同一命中函数。

自动化：

- `core::wysiwyg::tests::click_rounds_to_the_nearest_grapheme_boundary`；
- `core::wysiwyg::tests::table_cell_click_rounds_to_the_nearest_character_boundary`；
- `core::wysiwyg::tests::hidden_marker_click_rounds_to_the_nearest_visible_boundary`；
- `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过；release 构建通过。

> 当前平台 GUI 手工复核待项目所有者确认；W2 仍保持“待验收”。

## 14. 2026-11-10 活动列表项整体缩进

问题：列表项软换行后，点击不同可视行会只让被点击行进入活动布局，列表项
各行缩进不一致；随后点击其他行时旧活动行的续行没有刷新通知，部分行保留
异常缩进，继续点击时才偶发恢复。

修复：

- `visible_markers_for_caret` 对光标所在源行整体显示块级前缀。点击第 0 条
  或任意续行都会激活同一前缀布局：第 0 条可视行从纯文本列开始，续行从
  前缀后的文本列开始并与首行正文左对齐，整个列表项一起缩进。
- `WysiwygRowsModel::update` 在 caret 源行变化时刷新旧/新带块级前缀源行
  的所有可视行，使整个列表项进入/退出活动布局时同步更新，不残留单行缩进。
- `WysiwygLayout::column_in_adjacent_line` 在 Up/Down 跨可视行时按两条
  可视行的实际行首差异补偿列偏移；任务列表因复选框/raw 前缀随光标切换，
  保持原始列。
- 换行点/选区/命中/IME 继续复用同一 `visible_text_start` 几何。

自动化：

- `core::wysiwyg::tests::active_wrapped_list_continuation_aligns_with_the_text_after_its_prefix`；
- `core::wysiwyg::tests::up_down_across_wrapped_list_lines_preserves_horizontal_position`；
- `ui_bridge::wysiwyg::tests::clicking_any_wrapped_list_line_indents_the_whole_item`（点击任意续行整体缩进、离开后全部可视行一起恢复）；
- `ui_bridge::wysiwyg::tests::visual_row_model_splits_wrapped_rows_and_keeps_markers_per_line`；
- `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过。

> 本轮未新增 GUI 截图；W2 仍保持“待验收”，真实微软拼音续行复核仍待项目
> 所有者完成。

## 15. 2026-11-12 IME 候选窗/预编辑框随真实行高定位

问题：Wysiwyg 中光标所在行越靠下，微软拼音候选窗和预编辑框离可见光标越远；
顶层行基本正常。真实微软拼音复核仍待项目所有者执行。

根因：

- `ListView` 按每个可视行的真实高度把它摆到 `actual-y`（相对 Flickable），
  但 `caret-y` 一直用 `listview_row_height × visual` 计算，即
  `content-height / visual-line-count` 的平均行高，再加 `content-y`；
- 标题、表格、图片等行与正文行高不同时，`ListView` 的平均锚点和真实累计
  行高会产生偏差；偏差从当前锚点行向光标行累计。可见光标画在行内，使用
  真实行 y；隐藏 `TextInput`（Windows IME 的唯一锚点）使用平均 y，因此
  候选窗/预编辑框会偏离可见光标；偏移方向取决于锚点与光标行之间的大小行，
  距离随累计偏差增大。`doc/evidence/W2/ime-anchor-trace.txt`
  记录了修复前的 `virtual`（平均空间）与修复后 `actual`（真实视口 y）：
  顶层行 0 的偏差为 0，表格区行 23、37 分别约 61 px、107 px。

修复：

- `ui/app-window.slint` 新增 `caret-viewport-y`，由光标行的真实视口 y 上报：
  `self.y + editor-view.content-y + (行高 - caret-height) / 2`；
  隐藏 IME 输入改为绑定该值，不再使用平均行高坐标系。
- 新创建的光标行先以行内偏移 `(行高 - caret-height) / 2` 作为种子；行
  被 `ListView` 摆到非零视口位置后 `changed caret-anchor-y` 再上报精确值。
  行在滚动/重排时同步更新，切换标签或重建行模型后由新行重新上报。
- Slint 只在隐藏文本/光标变化时请求 IME 更新，输入框自身移动不会触发；
  新增 `changed caret-viewport-y`，在锚点移动后重新
  `set-selection-offsets`，把新的光标区域发给平台 IME。
- 诊断工具：`CHAINNOTE_IME_ANCHOR_TRACE=1` 追加
  `target/ime-anchor.log`，输出光标行号、旧平均 y、新真实 y 和差值。
- 光标行未实例化（已滚出视口）时保留上一次真实锚点并夹在编辑区内；此时
  光标本身不可见，不属于本次候选窗跟随问题的可见光标场景。

自动化与证据：

- `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets`、`cargo build --release` 通过；
- release Windows GUI 冒烟（隔离 `APPDATA`，`kitchen-sink.md`）的顶层行
  delta 0.00，表格区行 23 delta -60.74，行 37 delta +106.86；
- 证据：[`ime-anchor-trace.txt`](ime-anchor-trace.txt)。

手工复核步骤（真实微软拼音）：

1. 打开 `fixtures/markdown/kitchen-sink.md`，在标题、正文、表格单元格和
   文末段落分别点击并输入拼音；
2. 确认候选窗和预编辑框紧贴当前光标，不再随行号向下漂移；
3. 用滚轮上下滚动、切换标签、拖动窗口改变宽度后重复第 1–2 步；
4. 在表格行/标题行/图片行与正文行之间上下移动光标，确认锚点跟随。

> W2 仍保持“待验收”；本修复不改变文档、选区、撤销或保存语义。

## 16. 2026-11-13 CJK 避头尾（局部规则；UAX #14 暂缓）

项目所有者反馈：开启自动换行后，中文闭标点可能出现在新可视行的第一个位置；
英文 `.` `,` 通常不会。复核确认不是 IME 或 Slint 换行：换行点由
`core::wysiwyg::wrap_ranges` 计算，旧规则只认“空白后”和“宽字符前”，没有区分
CJK 开/闭标点。

旧行为示例（6 列宽）：

```text
测试。后续
→ 测试 / 。后续
```

修复（Source/Wysiwyg 共用 `apply_wrap`）：

- 行首禁则：`。，、；：？！）》」』】”’…—` 等不得开始可视行；
- 行尾禁则：`（《「『【“‘` 等不得结束可视行；
- 断点候选在溢出判断前记录，允许在闭标点后断行；
- 闭标点本身放不下且没有更早候选时采用标点悬挂，留在当前行；
- 空白不作为断点候选（空白自身溢出的极端情况仍沿用兜底）；ASCII 标点与
  Markdown 标记内部不新增断点，仅允许在闭标点之后断行。

修复后示例（6 列宽）：

```text
测试。后续
→ 测试。 / 后续

中文（引用内容）后续
→ 中文 / （引用 / 内容） / 后续
```

自动化：

- `core::wysiwyg::tests::soft_wrap_keeps_cjk_closing_punctuation_off_line_start`；
- `core::wysiwyg::tests::soft_wrap_keeps_cjk_opening_punctuation_off_line_end`；
- `core::wysiwyg::tests::soft_wrap_keeps_ascii_words_and_hangs_an_unplaceable_closing_mark`；
- `core::wysiwyg::tests::source_soft_wrap_applies_the_same_cjk_prohibitions`；
- `scripts/check.ps1` 通过（fmt/clippy/test/release 均通过）；
- release `rewrap_1mb`：median 17.6 ms，p95 19.0 ms，目标 < 50 ms；
- 证据：[`cjk-kinsoku.txt`](cjk-kinsoku.txt)。

未采用完整 UAX #14（`unicode-linebreak`）：它会在 URL、`C++` 等 ASCII 符号或
Markdown 标记附近新增断点，改变 W2 既有 URL/ASCII 断行规则和行内代码布局；
本轮问题只需 CJK 避头尾，故使用局部表。后续若需要泰文/高棉文等完整断行，
再以独立变更引入 UAX #14，并补 URL、行内代码、Markdown 标记回归和 1 MB
性能记录；决策与迁移条件见 ADR-0007 第 3 节、第 5 节。

> 本轮未新增 Windows GUI 截图；W2-AC12 的 GUI 手工复核待项目所有者，W2 仍保持
> “待验收”（真实微软拼音续行复核也仍未完成）。

## 17. 2026-11-13 按可见标记动态换行

项目所有者反馈：打开 `fixtures/markdown/kitchen-sink.md` 后，首段
`[示例链接](https://example.com/docs)` 在 Wysiwyg 中被拆成
`示例链` / `接。` 两个可视行。目标效果：非活动行整行显示可见文本；
活动行显示 `[示例链接](https://...)` 并在 URL 内部按视口断行。

根因：

- 旧 `wrap_ranges` 按含 Markdown 标记的原始列宽计算；隐藏的目标 URL 仍占用
  换行宽度，非活动行因此提前换行；
- 活动行也不会在 URL 内部断行，链接放不下时只能整体下移或拆开标签。

修复：

- `WysiwygLayout` 保存当前活动 caret；非活动行把隐藏的 marker span 视为
  0 宽，活动行计入 `visible_markers_for_caret` 返回的标记；
- `Row::apply_wrap` 接收当前可见标记；`wrap_ranges` 跳过隐藏 marker 的宽度
  与断点，并用可见列宽做早退判断；
- 行内链接标签 `[text](` 作为原子范围；活动行可见 URL 作为
  `break_anywhere`，在每个字素边界产生断点，长 URL 在视口边缘续行；
- `set_active_caret` 只重排活动/失活源行并重算后续 `top`/`visual_start`；
  `sync_caret` 在标记显隐变化时重置行模型并保持视口锚点；
- Source 模式没有 marker span，行为不变；表格、图片、分隔线仍不换行。

复现/修复对照（默认字体度量，`font_scale=16/14`，620 px）：

```text
非活动（d1）：
普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.com/docs)。

活动（d2）：
普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.c
om/docs)。
```

自动化（Windows，debug）：

- `core::wysiwyg::tests::soft_wrap_uses_rendered_width_and_reveals_the_link_on_the_active_row`：
  非活动行整段一行，活动行在 URL 内部断行，离开后恢复；
- `core::wysiwyg::tests::inactive_rows_ignore_hidden_inline_marker_widths`；
- `core::wysiwyg::tests::active_row_rewraps_when_markers_are_revealed_and_restores_when_inactive`；
- `core::wysiwyg::tests::rewrap_preserves_the_active_rows_revealed_markers`；
- `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过；release `rewrap_1mb` median 12.3 ms，
  p95 13.8 ms（目标 < 50 ms）；
- Windows GUI 冒烟（隔离 `APPDATA`/`LOCALAPPDATA`，820×839 窗口）：非活动首段
  一行；光标在链接内时显示源码并在 `https://example.com/` 后断行，下一行
  `docs)。`；
- 证据：[`link-wrap.txt`](link-wrap.txt)。

活动行按显示的标记重排，光标进入/离开链接或行内样式时行高与后续行位置会
变化；这是“所见即所得换行”的刻意行为，普通纯文本行换行点不变。本轮 Windows
GUI 冒烟已覆盖该切换；项目所有者复核与真实微软拼音续行复核仍待完成，W2
仍保持“待验收”。

## 18. 2026-11-16 行首/行尾长拼音预编辑溢出修复（覆盖层回退）

> 普通行已在第 19 节改为行内组合输入；本节覆盖层仍用于选区替换、表格
> 单元格和无法增量应用的组合。

项目所有者反馈：在自动换行行末尾用中文输入法输入一长段拼音时，越靠后的拼音
越靠右，最终被编辑区右缘裁掉；随后又反馈在行首输入长拼音时，预编辑框把正文
向右挤，正文尾部同样被裁到显示区之外。

根因与修复：

- 旧实现把预编辑框作为行内布局的一部分插在前缀/后缀之间：行尾会裁掉后续
  拼音，行首会把整行正文向右推。隐藏 `TextInput` 的 IME 光标区域也以未平移
  的光标为锚点，原生组合/候选窗同样向右溢出。
- 新增离屏预编辑宽度探针；预编辑框改为覆盖层，不参与行内布局，正文始终按
  原位置绘制，行首长拼音不再推动正文，后缀也不会在组合期间移动。
- 仅当“光标 x + 预编辑宽度”超过编辑列右缘（20 px 内缩）时整体左移覆盖层；
  短拼音和行首位置不变，行尾仍能看到完整组合文本。
- 隐藏输入使用同一左移量，并在 `changed ime-preedit-shift` 重新发送 IME 光标
  区域；下界保留 2 px 可见宽度，避免 Slint 因完全裁剪而丢焦点。

GUI 证据（Windows，debug；`CHAINNOTE_WYSIWYG_PREEDIT` 探针，
`fixtures/files/long-line.md`）：

| 文件 | 内容 |
| --- | --- |
| [`ime-preedit-overflow-before.png`](ime-preedit-overflow-before.png) | 行尾修复前 1100×760：只显示组合文本开头的 `ni`，其余被右缘裁掉 |
| [`ime-preedit-overflow-after.png`](ime-preedit-overflow-after.png) | 行尾修复后同尺寸：43 字符拼音完整显示，尾部保持在编辑列内 |
| [`ime-preedit-overflow-800-after.png`](ime-preedit-overflow-800-after.png) | 行尾 800×600：完整显示 |
| [`ime-preedit-overflow-150-after.png`](ime-preedit-overflow-150-after.png) | 行尾 150% 缩放：完整显示 |
| [`ime-preedit-start-before.png`](ime-preedit-start-before.png) | 行首修复前 1100×760：预编辑框把正文右推，第一可视行尾部被裁切 |
| [`ime-preedit-start-after.png`](ime-preedit-start-after.png) | 行首修复后同尺寸：覆盖层遮住光标下文字，正文保持原位，剩余文字可见 |

自动化：

- `tests/wysiwyg_editing.rs::ime_preedit_uses_inline_layout_with_an_overflow_fallback`
  （预编辑宽度探针、覆盖层不参与行内布局、隐藏输入平移上下界、IME 光标
  重新发送）；
- `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过；
- 同一二进制手工冒烟：长拼音在行首/行中不再移动正文；短拼音不左移；Source
  模式与 Wysiwyg 行为一致；正常输入、保存状态和焦点未受隐藏输入平移影响。

真实微软拼音组合窗/候选窗的跟手位移仍需项目所有者复核；W2 仍保持“待验收”。

## 19. 2026-11-16 行内 IME 组合输入

项目所有者希望中文输入法的拼音在组合期间像正文一样占据实际位置，而不是
浮在文字上方。

实现：

- 首次非空 preedit 且无选区时，通过 `WysiwygLayout::apply_local_edit` 把
  preedit 临时插入 caret 处的布局；当前行重新换行，后续行位置同步移动。
  后续字母用 UTF-8 公共前后缀做局部 diff 编辑；提交/取消时反向删除。
  controller 文档、撤销历史、脏状态和会话全程不变。
- `RichRow` 新增 `preedit-x1/x2/visible`，UI 在 `row.spans` 文字背后按可视行
  画 `Theme.color.preedit-background`；长组合跨行时每行都有自己的高亮段。
- `sync_caret` 在预览期间把隐藏 `TextInput` 的原文/光标/宽度继续发给 Slint；
  行模型用 preedit 末尾作为活动 caret 计算可见标记和换行。
- 宽度变化（首次布局/rewrap）时先移除 preview、重排真实文本，再按新宽度
  重新捕获隐藏行并重新插入，避免提交时行边界失配。
- 提交前先静默还原真实布局，再走既有 `handle_hidden_edited`；取消、指针、
  只读和重建走同一还原路径。指针命中把预览偏移映射回真实文档偏移。
- 证据探针：`CHAINNOTE_WYSIWYG_PREEDIT_DELAY_MS` 延迟注入；
  `CHAINNOTE_WYSIWYG_PREEDIT_AT=first-line-end` 把光标放到首行末尾；
  `CHAINNOTE_WYSIWYG_PREEDIT_COMMIT_MS=2500` 在预览后模拟提交一个 `X`。
- 选区替换、表格单元格、以及 `apply_local_edit` 拒绝的组合回退到第 18 节
  覆盖层（2026-11-18 起，同一可视行内的纯文本选区也走行内预览，见第 20 节）。

GUI 证据（Windows，debug；`CHAINNOTE_WYSIWYG_PREEDIT` 探针，
`fixtures/files/long-line.md`）：

| 文件 | 内容 |
| --- | --- |
| [`ime-preedit-inline-start.png`](ime-preedit-inline-start.png) | 1100×760 行首：43 字符拼音占据首行，正文正常换行，不被覆盖/裁切 |
| [`ime-preedit-inline-line-end.png`](ime-preedit-inline-line-end.png) | 1100×760 行尾：组合文本换到下一可视行，正文保持原位 |
| [`ime-preedit-inline-start-800.png`](ime-preedit-inline-start-800.png) | 800×600 行首：正文换行、完整可见 |
| [`ime-preedit-inline-start-150.png`](ime-preedit-inline-start-150.png) | 150% 缩放行首：正文换行、完整可见 |
| [`ime-preedit-inline-commit.png`](ime-preedit-inline-commit.png) | 行尾组合提交探针：预览移除，文档仅 +1 字符，无残留拼音 |

自动化：

- `ui_bridge::wysiwyg::tests::preedit_diff_handles_append_delete_and_candidate_replacement`
  （追加/退格/候选替换/CJK 的 UTF-8 diff）；
- `ui_bridge::wysiwyg::tests::inline_preedit_insertion_rewraps_and_reverses`
  （插入后 visual 行增加，反向删除恢复行数/高度/文本）；
- `ui_bridge::wysiwyg::tests::inline_preedit_marks_the_inserted_range_for_backgrounds`
  （每个可视行的预编辑高亮段）；
- `ui_bridge::wysiwyg::tests::preedit_reversal_restores_wrap_boundaries`
  （多种宽度下插入/反向删除后可视行边界一致）；
- `tests/wysiwyg_editing.rs::ime_preedit_uses_inline_layout_with_an_overflow_fallback`
  （inline 字段、逐行背景、覆盖层回退和隐藏输入锚点）；
- `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过。

限制：行尾组合换到下一可视行时，原生 IME 候选窗仍锚定隐藏输入的组合起点；
选区替换和表格单元格仍用覆盖层。真实微软拼音的组合/提交/取消仍需项目
所有者手工复核；W2 保持“待验收”。

## 20. 2026-11-18 选区 IME 行内预编辑

项目所有者反馈：选中文本后用输入法输入，预编辑框会遮住选区后面的正文。

根因：选区路径一直回退到覆盖层。覆盖层从选区起点绘制，选区文字被隐藏后，
后续正文会移到起点附近，短选区上的长拼音就会盖住这些文字；普通折叠光标
已经有行内预览，但选区被排除在外。

实现（`src/core/wysiwyg.rs`、`src/ui_bridge/wysiwyg.rs`）：

- `WysiwygLayout::supports_preview_replacement` 判断选区是否可在真实布局中
  临时替换：必须位于同一可视行、非表格、内容为普通输入字符。
- 首次非空 preedit 遇到可替换选区时，先把 controller caret 折叠到选区起点，
  用 `apply_local_edit(selection, preedit)` 从临时布局移除选区并插入组合文本。
  后续字母继续走 UTF-8 前后缀局部 diff，后续正文随组合宽度移动/换行。
- `PreeditPreview` 保存原始选区、原文和 caret/anchor；结束预览时先反向恢复
  原文，再恢复 controller 选区。提交沿用既有 `handle_hidden_edited`，取消、
  指针、只读与重建走同一还原路径；宽度变化 rewrap 时先恢复原文再按新宽度
  重新插入。
- 平台从非空 preedit 直接提交且没有空 preedit 事件时，隐藏输入仍是折叠 caret；
  该路径按“在选区起点插入”提取提交文本，再一次性替换原选区。
- 表格单元格、跨可视行选区、含 Markdown 标记或 `apply_local_edit` 拒绝的
  选区继续使用第 18 节覆盖层。

自动化：

- `core::wysiwyg::tests::preview_replacement_supports_single_visual_line_selections`
  （同可视行、跨行、换行可视行、Markdown 标记和表格判断）；
- `ui_bridge::wysiwyg::tests::selection_preedit_replaces_and_restores_the_document_layout`
  （选区替换后后续行偏移更新，反向恢复原文与偏移）；
- `ui_bridge::wysiwyg::tests::ime_commit_handles_the_collapsed_pending_composition`
  新增选区预览折叠 caret 的提交字节提取用例；
- `tests/wysiwyg_editing.rs::ime_preedit_uses_inline_layout_with_an_overflow_fallback`
  继续锁定覆盖层回退与隐藏输入锚点；
- `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过。

限制：本轮没有新增真实微软拼音 GUI 截图；选区行内预览、提交/取消、跨可视行
回退仍需项目所有者手工复核，W2 保持“待验收”。

## 21. 2026-11-19 鼠标跨行拖选卡死修复

项目所有者反馈：鼠标长按拖动连续多行文本时，选区可能在拖动途中卡住、无法
继续移动；同一范围的 `Shift+方向键` 选择正常。

根因：拖选由被按下那一行的 `TouchArea` 持有鼠标抓取。拖动经过活动行时，
`refresh_active_wrap` 为了按光标附近可见标记重新换行会调用
`rows_model.reset()`；`ListView` 因此销毁并重建全部可见行。自动滚动也会在
指针越过视口边缘后把被按下的行移出虚拟化视口并销毁它。两者都会丢失鼠标
抓取，后续 Move/Up 事件不再送达，选区停在上一次移动的位置。

实现（`src/core/wysiwyg.rs`、`src/ui_bridge/wysiwyg.rs`、`ui/app-window.slint`）：

- 行的按下/拖动使用 `finish_pointer_selection` / `sync_caret_for_pointer`：
  手势期间不重置行模型、不自动滚动，释放时再由 `handle_row_release` 调用
  正常的 `sync_caret` 应用活动行标记换行并把最终光标滚入视口。只有真正改变
  选区的按下才会在释放时回滚（`pointer_selection_active`）；任务复选框、
  Ctrl+链接等点击不改变视口。
- 保留 `WysiwygLayout::visual_for_drag` 的按下行相对偏移映射：把偏移加到
  按下可视行的真实布局 top，再经 `visual_at_content_y` 按真实行高解析；
  `ListView` 的 `content-y`/`row.y` 是平均行高虚拟空间，绝对内容坐标在标题/
  换行行高不一致时会漂移。
- `row-drag` 改传指针原始行内 x，桥接层按目标行所属表格的
  `table-scroll-offsets` 补上横向平移，跨表格/表格外拖选不再误用按下行的偏移。
- Pointer Cancel（指针离开窗口）与 Up 一样结束手势，避免拖动状态粘滞。

自动化：

- `core::wysiwyg::tests::drag_offsets_cross_visual_lines_in_both_directions`
  （多源行/换行/向前向后/文档末尾越界映射）；
- `core::wysiwyg::tests::drag_offsets_use_real_visual_heights_for_mixed_rows`
  （标题/正文/代码块混合行高下每一条可视行的中点与底边归属）；
- `tests/wysiwyg_editing.rs::multi_line_mouse_drag_keeps_the_pressed_row_alive`
  （原始 x、Cancel、延迟换行/自动滚动与释放接线）；
- 完整门禁输出见 [`drag-selection-quality-gate.txt`](drag-selection-quality-gate.txt)：
  `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets`（37 suites，655 passed）、`cargo build --release`
  与 `cargo test --release --test large_file` 通过。

限制：本轮未新增 Windows GUI 截图；拖选期间不再自动滚动，指针越过视口
继续拖动会选中屏外行，释放时滚动到最终光标。项目所有者于 2026-11-19
手工复核通过；W2 因真实微软拼音复核仍保持“待验收”。

## 22. 2026-11-26 换行全量重建性能达标（W2-AC7 关闭）

此前 W2 唯一未关闭的验收项是 W2-AC7：1 MB 换行全量重建 p95 为 66.7 ms，高于
50 ms 目标。本轮在 `core::wysiwyg` 中把换行扫描改为 `WrapToken` 流水线：
ASCII 按字节、CJK/假名/预组合 Hangul 按字符生成 token，只有 emoji、组合字符
等可能形成多 code point grapheme 的文本回退到 `grapheme_indices`；行宽已经
足够时直接跳过 wrap mask 与换行扫描；`style_line` 改为按 parser run 与
marker gap 分段，移除逐字符循环。断点、CJK 避头尾、链接 URL 断行和 marker
显隐规则不变。

基准的 1 MB 全量重建从 16 个样本改为 100 个，避免 p95 退化为单次冷启动样本；
新增 `style_line_matches_the_per_character_reference` 与
`wrap_ranges_match_the_grapheme_reference`，以测试内参考实现验证新流水线。

2026-11-26 在 Debian 13 x86_64（release）串行复测：

| 场景 | 结果 | 目标 |
| --- | ---: | ---: |
| 1 MB `parse + layout` | 35.2 ms | — |
| 1 MB 全量重建 p95（无换行） | 36.96 ms | < 50 ms |
| 1 MB 全量重建 p95（360 px 换行） | 43.10 ms | < 50 ms |
| 1 MB rewrap p95（420↔380 px） | 4.30 ms | < 50 ms |
| 10 MB 打开 | 643.6 ms | < 3 s |
| 10 MB 工作集峰值 | 250.3 MB（2026-11-15 Windows 证据） | ≤ 300 MB |

完整输出、门禁和复现命令见 [`PERF-phase4`](../PERF-phase4/README.md)。
W2-AC7 关闭；W2 状态改为“已完成”。
