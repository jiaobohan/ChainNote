# ADR-0008：Source 模式复用 Wysiwyg 虚拟化行模型

| 项目 | 内容 |
| --- | --- |
| 状态 | **accepted**（2026-11-12 实现完成；2026-11-22 项目所有者当前平台 GUI/IME 手工验收通过） |
| 日期 | 2026-11-12 |
| 决策门 | 无（性能/能力优化，不改变 WYSIWYG 主目标） |
| 关联路标 | S1、W1、W2、W3、M3、M9 |
| 关联决策 | ADR-0001、ADR-0006、ADR-0007 |
| 证据 | `doc/evidence/README.md#s1` |

## 1. 背景

ADR-0001 为保住 1 MB/10k 行的输入延迟，把 Source 模式限制为“约 500 行原生
`TextInput` 窗口”。这个方案稳定，但带来三个用户可见限制：

- 文档超过窗口就显示“窗口化编辑”提示，即使只多出一个空行；
- `Ctrl+A`/复制/跨行拖选只作用于当前 500 行；
- Source 与 Wysiwyg 的编辑面、滚动与选择模型不同，需要在两套代码之间切换。

Wysiwyg 已经交付了另一套布局：`WysiwygLayout` 持有全文档行几何，Slint
`ListView` 通过 lazy `Model<RichRow>` 只为视口附近的行创建组件，隐藏
`TextInput` 只承载当前可视行的 IME 文本。这个模型的渲染成本是
O(可见行)，而不是 O(文档行数)。

## 2. 决策

1. **Source 不再把 500 行字符串交给原生 `TextInput`。** 新增
   `WysiwygLayout::build_source`：每个源行生成一个 plain `Row`，复用同一个
   `WysiwygRowsModel`、`ListView`、隐藏 IME 输入、光标/选区/软换行/命中测试与
   滚动几何。
2. **Source 行保持原始 Markdown。** 每行只有一个非 marker `StyleSpan`，
   `kind = Paragraph`，没有表格、图片、只读块或富文本缩进；所有 `#`、`**`、
   连字符后带空格的 `-`、`[](...)` 原样显示。`row.plain` 标记用于跳过富文本布局的
   block-prefix/空行重建启发式。
3. **控制器仍是唯一事实来源。** 普通单行输入走
   `WysiwygLayout::apply_local_edit`；换行、跨行选择、删除/粘贴等结构编辑回退到
   全量重建。Source 与 Wysiwyg 共用 `EditorController` 的历史、脏状态、保存、
   查找替换和大纲。
4. **Source 键位保持原生语义。** `Enter` 插入字面换行；`Backspace`/`Delete`
   只删除字素或选区，不删除列表前缀；应用级快捷键通过共享的
   `handle_shortcut` 分派，保留 Ctrl+N/W/S/O、文件夹、格式化和查找等原有行为。
   `Ctrl+A`/复制/剪切/粘贴作用于完整文档。
5. **Source 的 `theme.word_wrap` 与 Wysiwyg 共用同一套可视行 rewrap。**
   开启时按编辑区宽度换行；关闭时 `ListView.content-width` 提供单行横向滚动。
   Source 行高沿用原生编辑器的 1.25 倍；制表符按 4 个空格绘制，文档字节仍是
   原始 `\t`。
6. **移除 Source 的窗口提示与原生 pane。** 控制器旧的 500 行窗口代码保留给
   headless 测试/旧会话兼容，但 UI 不再显示“上一窗/下一窗”或窗口化提示。

## 3. 后果

- 打开 20k 词/1 MB Source 文档不再出现窗口化提示；
- 全文选择、跨行拖选、复制/剪切/粘贴与查找替换不再受 500 行限制；
- Source 渲染只实例化可见行；release 下 1 MB / 55,291 行 plain layout
  构建约 12 ms，单行增量编辑 p95 约 0.28 ms（见证据）；
- Source 与 Wysiwyg 共用隐藏 IME 输入桥，真实微软拼音的组合/提交/取消仍需
  项目所有者手工复核；
- Source plain 行使用 `text-top = 0` 和 `caret_height = 1.2 × font-size`（跨行高、
  略高于字形），Source 光标宽度 1 px；字体度量变化会同时重建 Source，避免
  fallback advance 与实测字形沿长行累积错位；
- `FontMetrics` 增加带圈数字（East Asian Ambiguous）实测 advance；JetBrains Mono
  缺字时 Slint 用 CJK fallback 画成 2 cell，不能再按 `unicode-width` 的 1 cell
  计算，否则 `①` 之后的光标会累计左移并落进字符内部；
- 光标 x 已改用可见行前缀的 Slint 实测宽度（见第 5 节）；非表格行的光标不再依赖
  `FontMetrics` 的字符类别猜测。换行、选区、命中测试和表格单元格仍使用近似几何，
  比例字体/复杂 shaping 仍不能保证全部位置；
- 结构性 Source 编辑（Enter、跨行删除、粘贴多行）会重建全文 plain layout，
  与 Wysiwyg 的结构性编辑成本一致。

## 4. 被否决的替代方案

| 方案 | 结论 |
| --- | --- |
| 把窗口调大或全文加载到原生 `TextInput` | M2 实测 1,000 行约 42 ms/键、2,000 行约 77 ms/键；会重新引入输入卡顿，否决 |
| 保留 500 行窗口，仅修改提示文案 | 不能解决全选/复制/跨窗选择的限制，否决 |
| 用透明 `TextInput` + 自绘文本覆盖层 | 需要像素级同步字体、换行、IME、滚动；ADR-0001 已否决 |
| 为 Source 另写一套虚拟化编辑器 | 与 Wysiwyg 的几何/IME/选择逻辑重复；复用现有 `WysiwygLayout` + lazy model，否决重复实现 |

## 5. 光标 x：可见行前缀实测（方案 A，2026-11-13 实现）

此前光标 x 由 `Row::x_at_local_in_line_visible` 按 `FontMetrics` + Unicode
宽度估算。只要字体缺字、CJK fallback 或 East Asian Ambiguous 字符的实际
advance 与估算不同，长行上的 x 就会累计漂移（`①`、`★` 都验证过）。

现在对非表格行增加一条“同源测量”路径：

1. `sync_caret` 从当前光标可视行生成 `prefix-spans`：文本范围是
   `visual_line.start..caret_local`，复用行渲染的 `ui_spans_for_range`，
   因此 marker 显隐、tab 展开和样式切分与绘制一致；
2. Slint 在根组件放置一个移出屏幕的 `HorizontalLayout`
   （`measure-prefix-layout`），用与实际行相同的
   `font-family`、`font-size`、`font-weight`、`font-italic` 和
   `baseline-sentinel` 渲染这些 span；
3. `measured-caret-x = measure-prefix-start + preferred-width`；
4. 光标矩形和隐藏 IME 输入使用 `painted-caret-x`；表格单元格仍走 cell 几何，
   不启用该测量。

这样 `①`、`★`、比例字体缺字、粗体/斜体 fallback 的光标 x 都由 Slint 的实际
文本布局决定，不再需要为每种字体维护光标规则。前缀超过 8 KB（例如无换行的
超长代码行）时回退到 `FontMetrics` 几何，避免每键重排整行；代价是前缀子串
单独测量理论上仍可能与整行 shaping/连字有差异；换行、选区、命中测试和表格
单元格尚未全部迁移。

## 6. 方案 C：统一布局源（记录，未排期）

方案 C 是把“布局/换行/光标/选区/命中/IME 锚点”全部交给同一个与渲染一致的
文本布局源：

- 继续使用 Slint 的真实文本布局，但把前缀测量扩展到可见行的换行、选区端点
  和命中测试；
- 或引入 shaping/layout 引擎（例如 rustybuzz/parley/swash）并让它同时负责
  渲染与几何，替换当前的 `FontMetrics` 分类；
- 目标：比例字体、连字、组合字符、ZWJ、不同平台 fallback 和粗细斜体都由
  同一引擎决定，不需要逐字体验收。

未在 S1 实施的原因：需要改动 `WysiwygLayout`、虚拟行模型、换行、IME 和
表格单元格几何；跨平台字体/渲染一致性成本高，且 Slint 1.18 不提供公开的
完整逐字形布局 API。方案 C 记录为 roadmap P5 的候选路径，S1 只先解决用户
可见的光标 x。
