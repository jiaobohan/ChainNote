# W2 Wysiwyg 软换行

| 项目 | 内容 |
| --- | --- |
| 状态 | **已完成**（2026-11-26 验收通过）。2026-11-22 项目所有者当前平台 GUI/IME 手工验收通过，无肉眼可见回归，未附截图；2026-11-26 W2-AC7 复测：1 MB 无换行全量重建 p95 36.96 ms、换行 43.10 ms、rewrap 4.30 ms、10 MB 打开 643.6 ms，均达标，证据见 `doc/evidence/PERF-phase4/`。实现与自动化记录：Windows 自动化/截图、2026-11-07 字体度量修复、英文行 CJK 行抖动修复、非等宽警告与预览面板移除完成；2026-11-13 局部 CJK 避头尾与按可见标记动态换行自动化通过，UAX #14 暂缓；2026-11-16 行内 IME 组合输入（覆盖层回退）；2026-11-18 选区行内预编辑；2026-11-19 鼠标跨行拖选卡死修复；三平台 IME 随 M9 发布收尾 |
| 阶段 | v1.0（M9 发布收尾前置） |
| 依赖 | W1、M9 设置/字体/宽度 |
| 验收方式 | headless 测试 + 当前平台 GUI/IME 冒烟 + 性能记录 |
| 关联决策 | ADR-0007 |

> **范围变更（2026-11-06）**：项目所有者确认“Wysiwyg 自动换行”为 v1.0 必须项。
> W1 的单行布局 + 横向滚动降级为“关闭自动换行”时的行为。W2 实现与 Windows
> 自动化/截图已完成；**GUI/IME 手工复核**已于 2026-11-22 通过（项目所有者当前平台，
> 无肉眼可见回归，未附截图）；**W2-AC7** 已于 2026-11-26 在 Debian 13 复测达标
> （1 MB 换行全量重建 p95 43.10 ms、rewrap 4.30 ms、10 MB 打开 643.6 ms），W2
> 状态改为“已完成”。
>
> 说明：本文第 4 节各小节中「待复核」「继续保持待验收」等字样是当时日期的历史记录，
> GUI/IME 手工复核已于 2026-11-22 通过，当前状态以上表为准。

## 1. 目标

Wysiwyg 编辑区按编辑区宽度自动软换行，光标/选区/IME/大纲与编辑事务在换行后仍
字节精确，且大文档性能与内存不退化。

## 2. 范围

### 2.1 包含

- `editor.word_wrap` 默认开启时，Wysiwyg 按视口宽度换行，无横向滚动；
- 段落、标题、列表、任务、引用、代码、原始 HTML 占位换行；
- CJK 避头尾：闭标点不开始可视行、开标点不结束可视行；
- 非活动行按渲染后的可见文本换行，隐藏标记不占列宽；活动行按显示出的源码
  换行，链接标签整体、可见 URL 在视口边缘按字素断行；
- 光标/选区/点击/拖选/双击选词/链接悬停按可视行命中；
- 上/下方向键跨可视行移动，Home/End 保持逻辑行语义；
- IME 预编辑框、候选窗锚点、隐藏输入桥在换行行上正确；
- 窗口/大纲宽度变化后的防抖 rewrap（不重新解析 Markdown），并保持视口顶部锚点；
- 设置关闭自动换行时恢复单行 + 横向滚动；
- 1 MB/10 MB 性能与内存记录，Windows 截图证据；
- 文档与已知限制更新。

### 2.2 不包含

- 源行内嵌套 DTO / 每行多个 ListView 子项的重构；
- Source 的滚动锚点（仅 Wysiwyg rewrap）；
- 完整字形 shaping/逐字形度量（仍按 ASCII/space/CJK/emoji/ZWJ/flag/VS16 glyph class 近似；非等宽字体不保证）；
- 表内单元格软换行、图片尺寸自适应；
- Source 模式（S1 后与 Wysiwyg 共用虚拟化行模型的 `rewrap`；旧原生 `TextInput` 已移除）。

> 2026-11-07：M5 分栏预览面板已移除；Wysiwyg/Source 单页模式为唯一编辑界面，
> `core::markdown` 解析模型保留给 WYSIWYG/统计。

## 3. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| W2-AC1 | 自动换行开启时，长篇段落/标题/列表/引用/代码在视口内换行，无横向滚动；续行与首行文本左对齐 | 手工 + 截图 |
| W2-AC2 | 换行后光标、选区、点击、拖选、双击、链接悬停、IME 预编辑均落在正确字节/可视行；真实微软拼音续行复核 | 单元 + 手工 |
| W2-AC3 | 上下方向键跨可视行移动并保持列位置；Home/End 仍到逻辑源行首尾 | 单元 + 手工 |
| W2-AC4 | 非活动行按可见文本换行，隐藏标记不占列宽；光标进入/离开链接或行内样式时仅重排受影响源行，普通纯文本行换行点不变 | 单元 + 截图 |
| W2-AC5 | 关闭自动换行立即恢复 W1 单行 + 横向滚动，重启后保持；开启/关闭都不产生脏状态（设置即时切换截图待补） | 手工 + 测试 |
| W2-AC6 | 窗口/大纲宽度变化经防抖后 rewrap，不重新解析；视口顶部锚点保持（光标在视口外也不跳回顶部）；大纲跳转、光标定位不 panic、不越界 | 手工 + 截图 |
| W2-AC7 | 1 MB 编辑重建 p95 < 50 ms；10 MB 打开 < 3 s、峰值 ≤ 300 MB；rewrap 1 MB < 50 ms（release 记录） | 基准报告 |
| W2-AC8 | 核心换行不变量有单元/proptest 覆盖：范围合法、无空行、覆盖全行、光标映射往返 | 测试输出 |
| W2-AC9 | 800×600 与 150%/200% 缩放截图；长行、CJK、emoji、代码、列表续行可读 | 截图 |
| W2-AC10 | README/CHANGELOG/M9 限制与设置说明已更新，证据归档 | 文档审查 |
| W2-AC11 | 视口顶部源偏移/行内像素锚点映射正确，rewrap 后可恢复；连续 resize 不出现过期锚点覆盖 | 单元 + 手工 |
| W2-AC12 | CJK 避头尾：闭标点不得开始可视行，开标点不得结束可视行；ASCII/Markdown 换行无回归 | 单元 + 手工 |
| W2-AC13 | 行内链接：非活动行不因隐藏 URL 提前换行；活动行标签整体、可见 URL 在视口边缘断行；离开后恢复非活动换行 | 单元 + 手工 |

> **2026-11-09 左缘稳定性补充**：活动行显示块级前缀（标题 `#…`、列表
> `- `/`1. `、引用 `> ` 链）时，标题/列表/引用的第 0 条可视行从纯文本列
> `PADDING_X` 开始 inline 渲染，后续文本按原始 Markdown 前缀单元格推进
> （与 Source 缩进一致）；此时活动行的软换行续行从前缀后的文本列开始，与
> 首行正文左对齐，非活动行及其续行保持富文本缩进；换行点按当前可见标记计算
> （2026-11-13 起；W2-AC4）。静态块左缘（代码卡/引用竖线与正文/标题共用 X，
> 代码/引用/列表缩进）见 [`evidence/W1/README.md`](../evidence/W1/README.md) 第 19 节。
>
> **2026-11-10 活动列表项整体缩进**：点击软换行列表项中的任意一行都会激活
> 整个列表项：第 0 条可视行显示 inline 前缀，续行从前缀后的文本列开始并
> 与首行正文左对齐；切换活动源行时刷新旧/新列表项的全部可视行，使整个
> 列表项作为一块整体缩进，不会只移动被点击的单行或残留旧缩进。Up/Down
> 跨可视行时补偿行首差异，光标不会横向跳动。
>
> 自动化覆盖：
>
> - `core::wysiwyg::tests::active_wrapped_list_continuation_aligns_with_the_text_after_its_prefix`
> - `core::wysiwyg::tests::up_down_across_wrapped_list_lines_preserves_horizontal_position`
> - `ui_bridge::wysiwyg::tests::clicking_any_wrapped_list_line_indents_the_whole_item`
> - `ui_bridge::wysiwyg::tests::visual_row_model_splits_wrapped_rows_and_keeps_markers_per_line`

## 4. 手工验收脚本

1. 准备 `fixtures/markdown/kitchen-sink.md` 与 1 MB 测试文档；用临时
   `APPDATA`/`LOCALAPPDATA` 隔离设置。
2. 默认设置启动（自动换行开启），打开文档，确认无横向滚动、长篇段落换行。
3. 在换行处点击、拖选、双击，确认光标/选区落在预期字符；用微软拼音在续行输入。
   另用 `fixtures/markdown/ime-line-jitter.md`：在纯英文段落/标题中插入中文再删除，
   确认整行不上下抖动；默认 Cascadia Mono 必须稳定，Consolas 记录残余位移。
   在 `kitchen-sink.md` 的标题、表格、图片之后点击靠下的正文行，确认候选窗/
   预编辑框仍紧贴光标（2026-11-12 修复；见 4.8）。用
   `fixtures/files/long-line.md` 在自动换行行的末尾和行首分别连续输入长拼音
   （不少于 20 个字母）：组合文本应像正文一样占据布局，行首时正文正常换行/
   下移，行尾时组合文本可换到下一可视行，不能被裁掉或被覆盖层遮住；
   选区替换和表格单元格仍使用覆盖层回退（2026-11-16；见 4.12/4.13）。
4. 用方向键上下跨换行行移动，确认列位置保持；Home/End 到逻辑行首尾。
5. 光标移入/移出标题、加粗、链接标记，确认非活动行按可见文本换行；活动行随显示标记重排，普通纯文本行不抖动。
6. `Ctrl+,` 关闭自动换行并应用，确认恢复单行 + 横向滚动；重启后保持关闭。
7. 用滚轮把视口滚到中段（光标仍在文档顶部），显示/隐藏大纲或拖动窗口宽度，确认
   视口仍停留在同一源位置而不是跳回光标/顶部；再执行大纲跳转。
8. 用 `SLINT_SCALE_FACTOR=1.5/2` 与 800×600 窗口重复第 2–4 步并截图。
9. 运行 `cargo test --release --test w2_performance -- --ignored --nocapture`。

## 4.1 2026-11-07 IME 抖动修复（2026-11-22 已复核）

项目所有者反馈：用拼音输入法提交中文后，光标所在行会抖动；删除中文后同样抖动。

本轮在不改变 Markdown 事实来源和可视行模型的前提下处理了三个结构性问题：

1. **每次编辑重置 `ListView` 后未恢复视口顶部。** `after_document_change` 现在走
   `rebuild_preserving_scroll`：编辑前记录顶部像素对应的可视行，模型重置后立即
   恢复，并在下一事件循环用 Slint 重新计算的 `content-height` 再恢复一次；
   光标可见性检查延后到该轮之后，避免用过期的 `content-height` 抢先滚动。
   rewrap、加载、切换标签仍使用原来的重建路径，不会覆盖显式滚动目标。
2. **每次编辑都重新聚焦隐藏 IME 输入。** `after_document_change` 仅在隐藏输入
   已失去焦点时调用 `focus-hidden`，避免在 IME 提交/Backspace 回调中重入地
   重置组合上下文。UI 新增只读属性 `hidden-focused`。
3. **混合 CJK/Latin span 的行内盒不稳定。** 光标行、预编辑框和普通 span 的
   `Text` 统一使用 `height: parent.height`，保证同一行内不同字体回退的
   preferred-height 不再改变垂直基线。

自动化：`cargo fmt` / `cargo clippy -D warnings` / `cargo test --all-targets`
通过；新增 bridge 单元测试
`ui_bridge::wysiwyg::tests::scroll_anchor_maps_the_top_pixel_to_a_visual_line`。

> 真实微软拼音组合路径无法由 `SendKeys`/`SendInput` 自动化复现（W1 证据已记录
> 同一限制），因此 W2-AC2 需要项目所有者用真实键盘复核；该复核已于 2026-11-22
> 在当前平台通过。

## 4.2 2026-11-07 字体度量实测修复

项目所有者要求检查 WYSIWYG 字体度量近似。旧实现用单一 `char_advance` + 固定
`12/7` cell 表示 CJK/emoji，并在整 span 上使用 `round` 与 `1/28` 空格修正：

- emoji/ZWJ 固定按 1 em 计，而 Windows emoji fallback 的实际 advance 约 1.37 em；
  `👨‍👩‍👧‍👦` 在 fallback 字体中是一个合成 glyph，旧模型按 4 个 emoji 计约 56 px；
- 40 字符 `M` 采样被 Slint 的 `ceil` 量化，长行会产生约 2 px/100 字符的累计偏差；
- CJK 固定 `12/7` cell 只在 `char_advance_ratio = 7/12` 时等于 1 em；
- Slint `text_layout_info` 使用 `ceil`，旧模型使用 `round`；空格 `1/28` 修正只作用于
  整 span，部分前缀不一致。

本轮改为：

1. `core::wysiwyg::FontMetrics`（ASCII/space/CJK/emoji/ZWJ/flag/VS16 的 em 比例）；
2. `app-window.slint` 用 7 个隐藏 `Text` 探针实测（`M`×200、空格×100、`中`×100、
   emoji×20、ZWJ/flag/VS16 各×10），字体/字号变化后重新测量；
3. `FontMetrics::from_advances` 换算并降级非法值；bridge 在 metrics 变化时重建；
4. 按 grapheme 分类 emoji 簇，span 宽度改为 `ceil`，删除 `/28`，空格使用实测
   advance；IME 隐藏输入继续使用同一份 metrics-aware 列宽；
5. 新增 core 测试覆盖 emoji/ZWJ/flag/VS16、空格、ceil 与非法 metrics；
6. 新增窄字符探针 `i`，`FontMetrics::looks_monospace()` 用 space/cell 与
   narrow/cell 判断；非等宽字体显示可关闭的顶部警告，Source 模式仍可继续使用。
7. 移除 M5 分栏预览面板、`preview_model`、会话 `preview_*` 字段和相关测试；
   链接确认测试迁移到 `tests/link_confirmation.rs`。

Windows GUI 证据：`font-metrics-emoji-end-14.png`、`font-metrics-consolas20-end.png`
（点击 `cjk-emoji.md` 的 Emoji 行后按 `End`，光标均落在行尾 `。` 单元格末端；
旧模型分别偏右约 37 px / 38 px）。详见 `doc/evidence/W2/README.md` 第 7 节。

> 真实微软拼音续行复核仍未完成；W2 继续保持“待验收”。

## 4.3 2026-11-07 英文行插入/删除中文的行抖动修复

项目所有者反馈：当前行全部为英文时输入中文会抖动，删除新增中文后再抖动一次。

根因：Slint `Text` 的 `vertical-alignment: center` 按 fallback 字体的 ascent/descent
居中行盒。纯英文行使用 Cascadia Mono；加入中文后 CJK fallback（Microsoft YaHei 等）
的 ascent 更大，整行基线向下移动约 1 px，删除后移回。

修复：

- WYSIWYG span、IME 预编辑、prefix/suffix `Text` 改为 `vertical-alignment: top`；
- 三个行内 `HorizontalLayout` 使用 `y: row.font-size * 0.15` 近似原居中位置；
- 行文字顶部不再跟随 fallback ascent，插入/删除中文时行位置稳定。

复测（默认 Cascadia Mono）：14 px 前缀 ink 行修复前 223–235 → 224–236（1 px），
修复后前后均为 223–235；20 px、标题 28 px、emoji 插入均稳定。Consolas 20 px
仍有约 2 px 行位移（fallback 度量差异更大），记录为已知限制并归入 P5。
证据见 `doc/evidence/W2/README.md` 7.3，夹具 `fixtures/markdown/ime-line-jitter.md`。

> 真实微软拼音组合输入仍需项目所有者复核；本轮用剪贴板/直接文本插入复现同一
> `line_diff` 布局重建路径。

## 4.4 2026-11-07 跨源行选择高亮修复

项目所有者反馈：鼠标左键长按拖选时，选区高亮与实际选中的内容不一致。

根因：`WysiwygLayout::selection_segments_for_row_visible` 收到的是**全局**文档
偏移，但 `visual_lines` 和 `x_at_local_in_line_visible` 使用**行内**偏移。旧实现
直接拿全局 `start`/`end` 与行内可视行边界比较，导致：

- 跨源行选择只有第一条源行有高亮；后续源行全部被跳过；
- 在文档中间某一行内拖选时（该行 `source_start > 0`），整行被跳过，状态栏
  显示 `Sel N` 但没有任何高亮；
- W2 的 `drag-selection-visual-lines.png` 只覆盖同一个源行的多条可视行
  （`source_start == 0`），因此没有暴露该问题。

修复：先把全局选区边界 clamp 并减去 `source_start`，统一转换为行内偏移后
再交给可视行范围和 x 坐标函数。

回归测试：

- `selection_segments_cover_every_source_row`：跨 3 条源行的选择逐行都有 segment；
- `selection_segments_are_row_local_for_later_rows_and_wrapped_lines`：非首行、
  软换行行内选区的 x1/x2 与光标几何一致；
- `ui_bridge::wysiwyg::tests::row_model_marks_selection_on_non_first_rows`：
  Slint 行 DTO 在第二条源行设置 `sel-visible`。

当前平台 GUI 复核（隔离 `APPDATA`）：
`selection-cross-lines-before/after.png`（同一拖选，修复前仅首行高亮）、
`selection-later-line-before/after.png`（第二条源行内拖选，修复前 `Sel 24`
但无高亮）。

> 真实微软拼音复核仍未完成；W2 继续保持“待验收”。

## 4.5 2026-11-07 方向键折叠选区修复

项目所有者反馈：用 Shift+方向键选区和用鼠标拖选后，再按左/右方向键的结果
不一致；预期左键定位于选区第一个字符左侧，右键定位于最后一个字符右侧。

根因：`move_or_select` 的非 Shift 分支始终从当前 `cursor`（焦点端）移动一个
字符，而未使用规范化后的 `selection.start/end`。因此鼠标从右往左拖选和
Shift+Left 选区的焦点在左端时，Left 会越过选区起点；Right 则可能停在选区内部。

修复：非 Shift 的 Left/Right 先按规范化选区折叠：Left → `selection.start`，
Right → `selection.end`，再令 anchor 等于新 cursor；其他方向键和 Shift+方向键
的扩展/收缩行为不变。

回归测试：`ui_bridge::wysiwyg::tests::plain_arrows_collapse_a_selection_to_its_edges`。

当前平台 GUI 复核（隔离 `APPDATA`）：
`arrow-collapse-mouse-left/right.png`、`arrow-collapse-shift-left/right.png`。

> 真实微软拼音复核仍未完成；W2 继续保持“待验收”。

## 4.6 2026-11-07 Shift 键插入方框修复

项目所有者反馈：选中一段内容后按一下 Shift，选区在界面中变成一个方框。

根因：Slint 把修饰键/功能键作为字符串传给 `key-pressed`：Shift 是 `U+0010`，
ShiftR 是 `U+0015`，CapsLock 是 `U+0014`，F1–F24 等是 `U+F700..=U+F748`。
`handle_key` 的文本回退分支只要 `text` 非空且有选区就调用 `insert_text`，
于是 Shift 被当作普通文本替换了选区；`U+0010` 在 UI 中显示为控制字符方框。

修复：回退插入前新增 `is_text_input` 检查，拒绝空串、控制字符和 Slint 私有键码
（`U+F700..=U+F748`）；可打印字符、空格、中文和 emoji 仍正常替换选区。

回归测试：`ui_bridge::wysiwyg::tests::named_keys_are_not_inserted_as_text`。

当前平台 GUI 复核（隔离 `APPDATA`）：`shift-key-box-before.png`（Shift 后选区被
`U+0010` 替换、文档变脏）、`shift-key-box-after.png`（Shift 后选区保持 `Sel 21`，
文档不变脏）。

> 真实微软拼音复核仍未完成；W2 继续保持“待验收”。

## 4.7 2026-11-10 点击光标就近字形边界

项目所有者反馈：点击字符右半部分时，光标仍落在该字符左侧；只有点击位置
接近字符末端时才落到右侧。预期按点击位置就近吸附：左半部分 → 字符左侧，
右半部分 → 字符右侧。

根因：`core::wysiwyg::local_at_column` 命中字形内部时始终返回字形起点，只有
距离末端 0.01 列以内才返回终点，右半部分点击因此全部左偏。

修复：按字形（grapheme）中点吸附；ASCII 快路径与非 ASCII 字形路径共用
`is_right_half` 判定；非 ASCII 统一按 grapheme 迭代，组合字符和 emoji 序列
不会被拆开；隐藏 Markdown 标记的 `local_at_display_column` 同步改为按可视
字形中点吸附。表格单元格点击复用同一命中函数，因此单元格内同样生效。

回归测试：`core::wysiwyg::tests::click_rounds_to_the_nearest_grapheme_boundary`、
`table_cell_click_rounds_to_the_nearest_character_boundary`、
`hidden_marker_click_rounds_to_the_nearest_visible_boundary`。

> 当前平台 GUI 手工复核（点击字符左/右半部分）已于 2026-11-22 通过项目所有者确认。

## 4.8 2026-11-12 IME 候选窗跟随真实行高

项目所有者反馈：光标行越靠下，中文输入法候选窗/预编辑框离可见光标越远。

根因：`ListView` 按真实行高摆放可视行（`actual-y`），但隐藏 `TextInput` 使用
`caret-y + content-y`；`caret-y` 来自平均行高（`content-height / visual-line-count`）。
标题、表格、图片与正文行高不同时，平均锚点到光标行的累计偏差会随行号增大，而
候选窗跟随隐藏输入，所以偏离可见光标。

修复：光标行把真实视口 y（`self.y + editor-view.content-y` 加行内偏移）上报到
`caret-viewport-y`，隐藏输入绑定该值；新行先以行内偏移作种子，滚动/重排后由
行内 `changed` 更新。隐藏输入移动本身不会触发 Slint 的 IME 更新，因此
`changed caret-viewport-y` 会重新 `set-selection-offsets` 发送光标区域。
诊断：`CHAINNOTE_IME_ANCHOR_TRACE=1` 写入 `target/ime-anchor.log`。

证据：`doc/evidence/W2/README.md` 第 15 节与 `ime-anchor-trace.txt`（顶层行
偏差 0，表格区行 23/37 修复前分别约 61/107 px）。

> GUI/IME 手工复核已于 2026-11-22 在当前平台通过（Microsoft 拼音历史证据见
> `doc/evidence/W2/`）。

## 4.9 2026-11-13 CJK hinting 可见字高差异（未修复）

项目所有者反馈：默认 JetBrains Mono 16 px 下，`没有` 的 `没` 明显比 `有` 矮，
`**正确做法**` 的 `做` 中心偏高。

复核确认不是 advance、行盒或 span 拆分问题：所有汉字仍占 1em（16 px）列宽和
24 px 行盒，光标/选区几何不受影响；差异来自默认 `renderer-femtovg` 的
`.hint(true)` 与整像素 y 取整，同一文本在不同行 y 位置也会出现不同结果。

本轮只记录，不修改字体或渲染路径；复现夹具为
`fixtures/markdown/cjk-hinting.md`。像素测量、根因和候选方案（software 渲染器、
patch femtovg、换 CJK 等宽字体）见 `doc/evidence/W2/README.md` 7.5，归入
roadmap P5/渲染器后续，未排期。W2 仍待真实微软拼音复核。

## 4.10 2026-11-13 CJK 避头尾（局部规则，UAX #14 暂缓）

项目所有者反馈：开启自动换行后，中文闭标点可能出现在新可视行的第一个位置；
英文 `.` `,` 因单词边界通常仍粘在前一个单词上。根因是 `wrap_ranges` 把所有
宽字符都当作断点候选，未区分开/闭标点；ASCII 标点窄且靠空白断点粘附。

修复（`core::wysiwyg.rs`，Source/Wysiwyg 共用 `apply_wrap`）：

- 行首禁则：`。，、；：？！）》」』】”’…—` 等不得开始可视行；
- 行尾禁则：`（《「『【“‘` 等不得结束可视行；
- 断点候选先于溢出判断记录，允许在闭标点后断行；
- 闭标点本身放不下且没有更早候选时采用标点悬挂，避免下一行以标点开头；
- 代码块仍按字素强制换行；ASCII 标点与 Markdown 标记内部不新增断点，
  仅允许在闭标点之后断行。

自动化：

- `core::wysiwyg::tests::soft_wrap_keeps_cjk_closing_punctuation_off_line_start`；
- `core::wysiwyg::tests::soft_wrap_keeps_cjk_opening_punctuation_off_line_end`；
- `core::wysiwyg::tests::soft_wrap_keeps_ascii_words_and_hangs_an_unplaceable_closing_mark`；
- `core::wysiwyg::tests::source_soft_wrap_applies_the_same_cjk_prohibitions`；
- `scripts/check.ps1` 通过；release `rewrap_1mb` p95 19.0 ms（目标 < 50 ms）。

未采用完整 UAX #14：它会在 URL、`C++` 等 ASCII 符号或 Markdown 标记附近新增
断点，改变 W2 既有 URL/ASCII 断行规则；迁移条件和回归范围记录在 ADR-0007 第 3 节。
当前平台 GUI 手工复核已于 2026-11-22 通过；W2-AC7 已于 2026-11-26 复测达标
（换行全量重建 p95 43.10 ms、rewrap 4.30 ms、10 MB 打开 643.6 ms），详见
[`PERF-phase4`](../evidence/PERF-phase4/README.md)。

## 4.11 2026-11-13 按可见标记动态换行

项目所有者反馈：打开 `fixtures/markdown/kitchen-sink.md` 后，首段行内链接
`[示例链接](https://example.com/docs)` 被拆开，`接` 单独落到下一可视行；
目标效果：非活动行整行显示可见文本，活动行显示
`[示例链接](https://...)` 并在 URL 内部按视口断行。

根因：

- 旧 `wrap_ranges` 按含 Markdown 标记的原始列宽计算，隐藏目标 URL 仍占用
  换行宽度，导致非活动行提前换行；
- 活动行也不会在 URL 内部断行，链接放不下时只能整体下移或拆开标签。

修复（`core::wysiwyg.rs` + `src/ui_bridge/wysiwyg.rs`）：

- `WysiwygLayout` 保存当前活动 caret；非活动行把隐藏的 marker span 视为
  0 宽，活动行计入 `visible_markers_for_caret` 返回的标记；
- `Row::apply_wrap` 接收当前可见标记，`wrap_ranges` 跳过隐藏 marker 的宽度
  和断点，并在行首用可见列宽做早退判断；
- 行内链接标签 `[text](` 作为原子范围；活动行可见的 URL 记录为
  `break_anywhere`，在每个字素边界产生候选，长 URL 在视口边缘断行；
- `set_active_caret` 只重排活动/失活源行并重算后续 `top`/`visual_start`；
  `sync_caret` 在标记显隐变化时重置行模型并保持视口锚点；
- Source 模式无 marker span，行为不变；表格、图片、分隔线仍不换行。

自动化：

- `core::wysiwyg::tests::soft_wrap_uses_rendered_width_and_reveals_the_link_on_the_active_row`；
- `core::wysiwyg::tests::inactive_rows_ignore_hidden_inline_marker_widths`；
- `core::wysiwyg::tests::active_row_rewraps_when_markers_are_revealed_and_restores_when_inactive`；
- `core::wysiwyg::tests::rewrap_preserves_the_active_rows_revealed_markers`；
- `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过；release `rewrap_1mb` median 12.3 ms、
  p95 13.8 ms（目标 < 50 ms）。
- Windows GUI 冒烟（隔离 `APPDATA`/`LOCALAPPDATA`）：非活动首段一行；
  光标在链接内时源码 URL 在视口边缘断行。

项目所有者复核与真实微软拼音续行复核待完成；W2 仍保持“待验收”。

## 4.12 2026-11-16 IME 长拼音在行尾溢出（覆盖层回退，待真实 IME 复核）

> 普通行的组合输入已在 4.13 改为行内布局；本节覆盖层仍用于选区替换、表格
> 单元格和无法增量应用的组合。

项目所有者反馈：在自动换行的一行末尾用中文输入法连续输入较长拼音时，越靠后的
拼音越靠右，最终跑出显示区，用户看不到正在输入的完整拼音；随后又反馈在行首
输入长拼音时，预编辑框会把正文向右挤，正文尾部同样被裁到显示区之外。

根因：旧实现把预编辑框作为行内布局的一部分插在前缀/后缀之间。框从光标开始
向右排：在行尾会把后续拼音裁掉，在行首则把整行正文向右推，正文尾部同样被裁切。
隐藏 `TextInput` 的 IME 光标区域以同一光标 x 为锚点，原生组合/候选窗也会
向右溢出。

修复（`ui/app-window.slint`）：

- 新增离屏 `Text` 探针，用隐藏输入的字号测量当前预编辑宽度；
- 预编辑框改为覆盖层，不参与行内布局：正文始终按原位置绘制，组合文本只覆盖
  光标下方的文字，行首长拼音不再推动正文，后缀也不会在组合期间跳动；
- 仅在“光标 x + 预编辑宽度”超过编辑列右缘（预留 20 px）时整体左移覆盖层；
  短拼音和行首位置不变，行尾仍能看到完整组合文本；
- 隐藏输入按同一左移量平移，原生 IME 组合/候选窗跟随；下界仍保留 2 px
  在窗格内，避免 Slint 因完全裁剪而丢失键盘焦点；
- `changed ime-preedit-shift` 重新发送 IME 光标区域，组合增长时窗口跟随移动；
- Source/Wysiwyg 共用同一分支；表格单元格仍按单元格裁剪（不在本轮范围）。

> M5.5 曾因旧覆盖层使用隐藏输入整行宽度、遮住后缀而改为行内插槽。本轮覆盖层
> 宽度只等于当前预编辑文本，并且只在行尾溢出时左移，因此不会再把正文推出
> 显示区；代价是组合期间光标右侧同宽的正文会被预编辑背景暂时遮住，提交/取消
> 后立即恢复。

自动化与 GUI 证据：

- `tests/wysiwyg_editing.rs::ime_preedit_uses_inline_layout_with_an_overflow_fallback`；
- `CHAINNOTE_WYSIWYG_PREEDIT` 探针（Windows，debug）：1100×760 行尾修复前只
  显示 `ni`，修复后显示完整 43 字符拼音；行首修复前正文被右推、第一可视行尾部
  被裁切，修复后正文保持原位且剩余文字可见；800×600 与 150% 下同样完整；
  长拼音在行首/行中不再移动正文，短拼音不左移；
- 截图见 `doc/evidence/W2/ime-preedit-start-*.png` 与
  `doc/evidence/W2/ime-preedit-overflow-*.png`；
- `cargo fmt --all -- --check`、clippy、`cargo test --all-targets`、release
  构建通过。

真实微软拼音的组合窗位移仍需项目所有者复核；W2 保持“待验收”。

## 4.13 2026-11-16 行内 IME 组合输入（预编辑参与布局）

项目所有者希望拼音在组合期间像正文一样占据实际位置，而不是覆盖在文字上。

实现（`src/ui_bridge/wysiwyg.rs`、`ui/app-window.slint`）：

- 首次收到非空 preedit 且没有选区时，把 preedit 通过已有的单行增量
  `WysiwygLayout::apply_local_edit` 临时插入 caret 处；当前行重新换行，
  后续行的 `visual_start`/`top` 同步移动，效果与真实文本插入一致。
- 后续每个字母用 UTF-8 公共前后缀做一次局部 diff 编辑（追加、退格、
  候选整体替换），提交/取消时反向删除；`Document`/controller、撤销历史、
  脏状态和会话全程不变。
- 渲染仍使用 `row.spans`；`RichRow` 新增 `preedit-x1/x2/visible`，UI 在文字
  背后按可视行画 `Theme.color.preedit-background`，跨行组合每行都有自己的
  高亮段。
- `sync_caret` 在预览期间继续把隐藏 `TextInput` 的原文/光标/宽度发给 Slint；
  行模型的可见标记按 preedit 末尾作为活动 caret 计算，保证换行点与渲染一致。
- 宽度变化（首次布局/rewrap）时先移除 preview、重排真实文本，再按新宽度
  重新捕获隐藏行并重新插入；避免提交时隐藏行与布局行边界失配。
- 记录组合开始时的隐藏行文本/光标；提交前先静默还原真实布局，再走既有
  `handle_hidden_edited`。取消、指针操作、只读切换和重建也走同一还原路径；
  指针命中使用预览偏移映射回真实文档偏移。
- 选区替换、表格单元格、以及 `apply_local_edit` 拒绝的组合（例如含 Markdown
  结构字符）回退到 4.12 的覆盖层。2026-11-18 起，同一可视行内的纯文本选区
  也走行内预览，见 4.14。

限制：

- 行尾组合如果换行到下一可视行，原生 IME 候选窗仍锚定隐藏输入的组合起点；
  app 内组合文本与高亮在换行后的可视行上。真实微软拼音仍需项目所有者
  手工复核。
- 选区替换和表格单元格暂不参与真实行内布局，仍使用覆盖层。
  （2026-11-18 已补同一可视行纯文本选区的行内预览；表格、跨可视行和含
  Markdown 结构的选区仍回退。）

自动化与 GUI 证据：

- `ui_bridge::wysiwyg::tests::preedit_diff_handles_append_delete_and_candidate_replacement`；
- `ui_bridge::wysiwyg::tests::inline_preedit_insertion_rewraps_and_reverses`；
- `ui_bridge::wysiwyg::tests::inline_preedit_marks_the_inserted_range_for_backgrounds`；
- `ui_bridge::wysiwyg::tests::preedit_reversal_restores_wrap_boundaries`；
- `tests/wysiwyg_editing.rs::ime_preedit_uses_inline_layout_with_an_overflow_fallback`；
- `CHAINNOTE_WYSIWYG_PREEDIT` 探针：行首 1100×760/800×600/150% 下组合文本
  占据首行并推动正文换行；行尾探针显示组合文本换到下一可视行且完整可见；
  `CHAINNOTE_WYSIWYG_PREEDIT_COMMIT_MS` 探针提交一个字符，确认预览被移除、
  文档只增加 1 字符且不残留拼音；
- 截图见 `doc/evidence/W2/ime-preedit-inline-*.png`。

**真实微软拼音组合/提交/取消仍需项目所有者手工复核**；W2 保持“待验收”。

## 4.14 2026-11-18 选区 IME 行内预编辑

项目所有者反馈：选中文本后用输入法输入，预编辑框会遮住选区后面的正文。

实现（`src/core/wysiwyg.rs`、`src/ui_bridge/wysiwyg.rs`）：

- 新增 `WysiwygLayout::supports_preview_replacement`：只对同一可视行、非表格、
  普通输入字符组成的选区启用临时行内替换。
- 首次非空 preedit 遇到可替换选区时，先把 controller caret 折叠到选区起点，
  用 `apply_local_edit(selection, preedit)` 移除选区并插入组合文本；后续字母
  继续做局部 diff，后续正文随组合宽度移动/换行。
- `PreeditPreview` 保存原始选区、原文和 caret/anchor；取消、指针、只读、
  重建和 rewrap 先恢复原文/选区；提交仍走 `handle_hidden_edited`。直接提交
  非空 preedit 的平台路径按折叠点的插入文本处理，再一次性替换原选区。
- 表格单元格、跨可视行/含 Markdown 标记的选区继续使用覆盖层。

自动化：

- `core::wysiwyg::tests::preview_replacement_supports_single_visual_line_selections`；
- `ui_bridge::wysiwyg::tests::selection_preedit_replaces_and_restores_the_document_layout`；
- `ui_bridge::wysiwyg::tests::ime_commit_handles_the_collapsed_pending_composition`
  新增选区折叠提交用例；
- `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets` 通过。

真实微软拼音的选区组合/提交/取消仍需项目所有者手工复核；W2 保持“待验收”。

## 4.15 2026-11-19 鼠标跨行拖选卡死修复

项目所有者反馈：鼠标长按拖动连续多行文本时，选区可能在选中途中卡住、无法
继续移动；`Shift+方向键` 选择同一范围正常。

根因：拖选由被按下那一行的 `TouchArea` 持有鼠标抓取。拖动经过活动行时，
`refresh_active_wrap` 为按光标附近可见标记重新换行会重置行模型；自动滚动
也会在指针越过视口边缘后把被按下的行移出虚拟化视口。两者都会销毁持有抓取
的行项，后续 Move/Up 事件不再送达，选区停在半途。

实现（`src/core/wysiwyg.rs`、`src/ui_bridge/wysiwyg.rs`、`ui/app-window.slint`）：

- 行的按下/拖动走 `finish_pointer_selection` / `sync_caret_for_pointer`：
  手势期间不重置行模型、不自动滚动；`handle_row_release` 在释放后调用正常
  `sync_caret`，应用活动行标记换行并把最终光标滚入视口。只有真正改变选区的
  按下才在释放时回滚（`pointer_selection_active`）；任务复选框、Ctrl+链接
  等点击保持视口。
- 保留 `WysiwygLayout::visual_for_drag` 的按下行相对偏移映射：把偏移加到
  按下可视行的真实布局 top，再经 `visual_at_content_y` 按真实行高解析；
  `ListView` 的 `content-y`/`row.y` 是平均行高虚拟空间，绝对内容坐标在标题/
  换行行高不一致时会漂移。
- `row-drag` 传原始行内 x，bridge 按目标行所属表格的 `table-scroll-offsets`
  补上横向平移，跨表格拖选不会误用按下行的偏移。
- Pointer Cancel 与 Up 一样结束手势。

自动化：`core::wysiwyg::tests::drag_offsets_cross_visual_lines_in_both_directions`、
`core::wysiwyg::tests::drag_offsets_use_real_visual_heights_for_mixed_rows`、
`tests/wysiwyg_editing.rs::multi_line_mouse_drag_keeps_the_pressed_row_alive`；
fmt/clippy/test/release 通过，项目所有者于 2026-11-19 手工复核通过；
拖选期间不再自动滚动，越过视口继续拖动会选中屏外行并在释放时滚到最终光标。

## 4.16 2026-11-22 默认字体缺失时的等宽回退

项目所有者反馈：鼠标长按框选文本时，光标位置与高亮背景不一致，长行可相差
数个字符。

根因：默认字体 `Maple Mono Normal NL NF CN` 在部分系统未安装，Slint 回退到
平台 UI 字体（Linux 实测为 Noto Sans CJK，比例宽度）。选区端点和鼠标命中仍按
`FontMetrics` 等宽网格估算，而实际绘制的光标使用可见行前缀的 Slint 实测宽度；
两者沿长行累计漂移。默认字体缺失时顶部会出现非等宽警告，但回退本身仍使
拖选错位。

实现（`src/app/platform/fonts.rs`、`src/ui_bridge/mod.rs`、`ui/theme.slint`）：

- 平台模块提供系统等宽回退族：Windows `Consolas`、macOS `Menlo`、Linux
  `DejaVu Sans Mono`；
- 桥接层复用既有字体度量探针：仅当配置仍为默认字体、实测 `looks_monospace()`
  为假且尚未回退时，设置 `Theme.editor-font-fallback`；绘制、前缀测量和全部
  隐藏探针都经 `Theme.font.editor-family`（`effective-editor-family`）取得同一
  字体，下一次探针按新字体重新测量并重建布局；
- 用户在设置中更换字体时清空回退并重新探测；显式选择的非默认比例字体仍保持
  原行为（警告，不强制替换）；
- 设置面板的占位文本使用 `Theme.configured-font-family`；字体输入下方新增
  “当前生效”行。打开设置时通过与渲染器共享的 fontique 集合解析请求族，请求族
  不存在时显示 Slint 实际选中的 SansSerif/SystemUi 回退族；默认字体回退到平台
  等宽族时显示该族并标注已自动回退；
- `Cargo.toml` 启用 Slint `unstable-fontique-011`，仅用于读取渲染器使用的同一
  fontique 集合，不新增 crate，也不维护第二套系统字体扫描。

自动化与手工验证：

- `app::platform::fonts::tests::the_default_fallback_is_a_concrete_family_name`；
- `ui_bridge::font_fallback_tests::only_the_shipped_default_switches_to_the_platform_fallback`；
- `tests/m9_theme.rs` 静态检查回退属性和 `effective-editor-family` 接线；
- 设置解析复用渲染器的共享 fontique 集合：Linux 上把默认族改为
  `Maple Mono Normal NL NF CN1` 时解析为 `Noto Sans CJK SC` 并标记回退；
  `CHAINNOTE_FONT_TRACE=1` 打开设置会输出 requested/actual/substituted；
- Linux GUI 默认配置下拖选长行：回退前光标在高亮末端左侧约 7 个字符，回退后
  光标与高亮端点一致；显式选择 `Noto Sans CJK SC` 时仍显示非等宽警告并保留用户
  选择。

限制：当前版本仍要求字体等宽或网格兼容；显式选择的非等宽字体只保证显示与
编辑，不保证点击、拖选和选区高亮位置。P5（完整比例字体排版，统一布局源）仍未
排期；本项只保证默认配置不被比例回退破坏。

## 5. 完成定义

- [x] W2-AC1–W2-AC13 通过（Windows 历史证据 + 2026-11-22 当前平台 GUI/IME 复核；UAX #14 暂缓）；
- [x] W2-AC2 的真实微软拼音续行复核通过（2026-11-22 当前平台）；
- [x] W2-AC12 的当前平台 GUI 手工复核通过（2026-11-22；自动化已通过，UAX #14 暂缓）；
- [x] W2-AC13 按可见标记动态换行与活动链接 URL 断行（自动化 + Windows GUI 冒烟；2026-11-22 项目所有者复核通过）；
- [x] `scripts/check.ps1` 通过（Windows 历史）；2026-11-26 当前平台 `fmt`/`clippy`/`test`/`release` 门禁通过；
- [x] 性能/内存数据记录到 `doc/evidence/W2/` 与 `doc/evidence/PERF-phase4/`；
- [x] roadmap/M9/README/CHANGELOG 状态更新；
- [x] W2 作为 M9 已验收前置（W2-AC7 于 2026-11-26 达标）。
