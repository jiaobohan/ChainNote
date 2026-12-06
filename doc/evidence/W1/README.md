# W1 证据：WYSIWYG MVP

- 状态：**已完成**（2026-11-04 项目所有者确认；自动化、Windows GUI 冒烟与真实微软拼音复核通过）
- 实现日期：2026-11-04
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1
- 主要实现：
  - `src/core/wysiwyg.rs`：行级布局、隐藏/显示标记映射、命中/选择、格式化与链接编辑
  - `src/app/editor_controller.rs`：每文档 `ViewMode`、格式化/链接事务、只读块保护
  - `src/ui_bridge/wysiwyg.rs`：Markdown → 富文本行 DTO、光标/选择/滚动、隐藏 IME 输入桥
  - `ui/app-window.slint`：Wysiwyg/Source 单页切换、格式化工具栏、链接对话框、只读占位
- 运行：

```bash
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

## 1. 已实现范围

- 每页 `Wysiwyg`/`Source` 切换，不并排；模式切换不修改文本、光标、脏状态或历史；
- 标题 H1–H6、段落、软/硬换行、粗体/斜体/删除线/行内代码、有序/无序/任务列表、
  引用（含嵌套）、围栏/缩进代码块、链接、分隔线；
- 光标附近显示 Markdown 标记，其余标记隐藏；列表显示项目符号/序号，任务显示复选框；
  （2026-11-08 后续增强：复选框可点击切换，复制/剪切输出 Markdown 源文本
  （2026-11-12 起；此前为可见文本；2026-11-15 起只补全行内标记，不携带
  标题/列表/引用/任务前缀），右键菜单提供常用编辑命令并按链接/
  表格/任务目标显示上下文命令（2026-11-13），列表/引用 Enter 续写）
- 表格、图片、原始 HTML 在 Wysiwyg 中只读占位，点击时提示切到 Source；Source 可完整编辑；
  （2026-11-08 W3 后续增强：表格改为网格渲染、单元格内联编辑并提供快速增行/增列；
  本文件下方截图保留 W1 历史状态）
- 光标/鼠标命中/拖拽选择/跨行选择、方向键/Home/End/PageUp/PageDown、Ctrl+A/C/X/V；
- 微软拼音输入桥（隐藏原生 `TextInput`，当前行）；预编辑使用前缀/预编辑框/后缀布局；
- 撤销/重做、查找/替换、保存/另存/未保存保护沿用控制器；
- 格式化（`Ctrl+B/I`、`Ctrl+Shift+X`、`` Ctrl+` ``、工具栏）与链接（`Ctrl+K`、确认打开）走单次事务；
- Markdown 往返与表格/HTML/图片字节保留测试。

## 2. 产物索引

| 产物 | 说明 |
| --- | --- |
| [`wysiwyg.png`](wysiwyg.png) | 1200×800：Wysiwyg 默认视图，光标附近显示标记，其余隐藏 |
| [`source-mode.png`](source-mode.png) | 同一页切换到 Source，完整 Markdown 可编辑 |
| [`800x600.png`](800x600.png) | 最小窗口：工具栏自适应，模式切换与格式化按钮可见 |
| [`150pct.png`](150pct.png) | `SLINT_SCALE_FACTOR=1.5`，物理 1800×1200 / 逻辑 1200×800 |
| [`cjk-emoji.png`](cjk-emoji.png) | 中文、emoji、组合字符、韩文/日文、长英文单词 |
| [`selection.png`](selection.png) | 鼠标拖拽跨行选择，`Sel 20` |
| [`markers-near-caret.png`](markers-near-caret.png) | 光标在 `~~删除线~~` 内部时完整显示这一对 `~~`，其他行的标记仍隐藏 |
| [`markers-left.png`](markers-left.png) | 光标在 `~~删除线~~` 最左侧（开头 `~~`）时显示完整一对标记 |
| [`markers-close.png`](markers-close.png) | 光标在 `~~删除线~~` 最右侧（结尾 `~~`）时显示完整一对标记 |
| [`caret-same-line.png`](caret-same-line.png) | 同一行内连续点击两次，光标跟随到第二次点击位置 |
| [`caret-stability.txt`](caret-stability.txt) | 同一标题内 4 个点击位置的字列稳定探针（修复前后对比） |
| [`title-select-all.png`](title-select-all.png) | 标题整行选中时末尾 `k` 完整高亮 |
| [`title-caret.png`](title-caret.png) | 点击 `Markdown` 附近，光标落在字符边界而非字母内部 |
| [`heading-click.png`](heading-click.png) | 点击标题文字内部时仍显示 `#` 前缀 |
| [`list-enter.png`](list-enter.png) | 无序列表项末尾回车，新行保留相同缩进/项目符号 |
| [`task-enter.png`](task-enter.png) | 任务项末尾回车，新行生成对齐的复选框（2026-11-08 起可点击切换） |
| [`task-start.png`](task-start.png) | 任务行开头显示 `- [ ]` 时不同时显示复选框 |
| [`list-backspace.png`](list-backspace.png) | 列表新行按一次 Backspace，整个标记被移除且空白行回到左边距 |
| [`list-backspace-second.png`](list-backspace-second.png) | 再按一次 Backspace 合并空行，不再出现残留编号字符 |
| [`undo.png`](undo.png) | 输入后 `Ctrl+Z`，恢复原文与保存点 |
| [`cut.png`](cut.png) | 选中后 `Ctrl+X`，文档变脏且选区文本被删除 |
| [`find-wysiwyg.png`](find-wysiwyg.png) | Wysiwyg 查找 `code`，1/1 命中并滚动到代码块 |
| [`find-source.png`](find-source.png) | Source 查找 `code`，命中与选区正确 |
| [`link-confirm.png`](link-confirm.png) | `Ctrl+Click` 链接，协议白名单确认框 |
| [`link-insert.png`](link-insert.png) | `Ctrl+K` 插入 `[url](url)`，渲染为链接文本 |
| [`readonly.png`](readonly.png) | 表格只读占位 + 点击提示；Source 可编辑 |
| [`source-bottom.png`](source-bottom.png) | Source 底部：表格/HTML/图片原文可见 |
| [`preedit.png`](preedit.png) | `CHAINNOTE_WYSIWYG_PREEDIT` 调试预览：预编辑文本从光标起点开始，不遮挡后续字符 |
| [`1mb.png`](1mb.png) | 1 MB / 13,063 行 Wysiwyg 输入 10 字符后仍可编辑 |
| [`performance.txt`](performance.txt) | 核心/GUI 重建 p95 与内存 |
| [`ui-rebuild-trace.txt`](ui-rebuild-trace.txt) | GUI 每次编辑后的 `rebuild_ms` 原始记录 |
| [`quality-gate.txt`](quality-gate.txt) | `scripts/check.ps1` 全部通过 |
| [`quote-fix-active-nested.png`](quote-fix-active-nested.png) | 2026-11-08：三层引用中光标在正文，隐藏 `>`，按层级显示竖线且正文不位移 |
| [`quote-fix-prefix-visible.png`](quote-fix-prefix-visible.png) | 2026-11-08：同一行光标到达前缀，显示 `> > ` 并隐藏该行竖线 |
| [`quote-fixes.txt`](quote-fixes.txt) | 2026-11-08：引用修复的针对性测试输出与 GUI 证据索引 |
| [`ordered-list-renumber.txt`](ordered-list-renumber.txt) | 2026-11-08：有序列表结构改动自动重排的针对性测试输出 |
| [`prefix-and-list-reset.txt`](prefix-and-list-reset.txt) | 2026-11-08：前导空格/列表内引用与首项重置的针对性测试输出 |
| [`code-block-search-nested.txt`](code-block-search-nested.txt) | 2026-11-08：代码块前缀屏蔽、查找替换编号与深层 list/quote 续行的针对性测试输出 |
| [`quote-prefix-and-list.png`](quote-prefix-and-list.png) | 2026-11-08：前导空格引用、列表内引用和引用内有序列表的 Windows GUI 渲染 |

## 3. 自动化验收

命令：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release large_file
cargo test --release --test wysiwyg_performance -- --ignored --nocapture
```

结果：

- `scripts/check.ps1` 全部通过（见 `quality-gate.txt`）；
- 新增 `tests/wysiwyg_editing.rs` 7 项：
  - 模式切换保持文本/光标/历史/脏状态；
  - 粗体 toggle 单次撤销并恢复选区；
  - 只读表格拒绝格式化，Source 允许；
  - 链接插入/编辑/非法协议拒绝；
  - 格式化后 Markdown 可重新解析；
  - 连续输入合并为一次撤销；
  - 查找/替换不修改 Wysiwyg 只读占位；
- 既有 `wysiwyg_roundtrip` 5 项继续覆盖表格/HTML/图片字节保留与保存→重开；
- 1 MB GUI 重建 p95 约 30.9 ms，内存约 103 MB（见 `performance.txt`）。

## 4. 手工冒烟结果（Windows）

| 场景 | 结果 | 证据 |
| --- | --- | --- |
| 打开 kitchen-sink，标题/强调/列表/引用/代码/链接渲染 | 通过 | `wysiwyg.png` |
| Wysiwyg → Source → Wysiwyg，文本/脏状态/历史保持 | 通过 | `source-mode.png` + 控制器测试 |
| 点击段落输入 ASCII，光标/脏状态/字符数更新 | 通过 | `1mb.png`、`cut.png` 等 |
| 拖拽选择、跨行选择、`Ctrl+C/X/V` | 通过 | `selection.png`、`cut.png` |
| `Ctrl+Z`/`Ctrl+Y` 恢复/重做 | 通过 | `undo.png` + 控制器测试 |
| Wysiwyg/Source 查找与命中滚动 | 通过 | `find-wysiwyg.png`、`find-source.png` |
| `Ctrl+K` 插入链接、`Ctrl+Click` 确认 | 通过 | `link-insert.png`、`link-confirm.png` |
| 表格/HTML/图片只读占位，Source 可编辑 | 通过 | `readonly.png`、`source-bottom.png` |
| 800×600、150% 缩放 | 通过 | `800x600.png`、`150pct.png` |
| 中文/emoji/组合字符布局 | 通过 | `cjk-emoji.png` |
| 预编辑前缀/后缀布局（调试预览） | 通过 | `preedit.png` |
| 1 MB 输入/滚动 | 通过 | `1mb.png`、`performance.txt` |

### 4.1 真实 IME（已通过）

W1 使用与 M5.5 相同的“隐藏当前行 `TextInput` + 自定义布局”输入桥，但本里程碑是
新的主应用集成。**项目所有者于 2026-11-04 使用真实微软拼音确认通过**：

1. 标题开头/中间输入 `nihao`，组合文本、候选窗跟随、提交不丢字；
2. 在代码块、引用、列表、表格旁的段落中重复；
3. 提交 `Ctrl+Z`、保存、重新打开，内容一致；
4. 800×600 与 150% 缩放下关键步骤通过；
5. 预编辑字母与 ASCII 插入起点一致。

自动化 `SendKeys`/`keybd_event` 不能进入真实 IME 组合路径，因此不作为 IME 证据；
本结论以项目所有者真实键盘复核为准。

## 4.2 本轮问题修复（2026-11-04）

- **标题中的 `M` 显示异常**：原因是 Wysiwyg 标题使用 `NSimSun` 大字号渲染，
  Slint 在部分拉丁字形上产生异常竖线；改为 `Cascadia Mono` 并同步布局字宽比例
  （0.571 em），中文/emoji 由系统字体回退。
- **选中一行后整行按源码展示**：标记可见性从“活动行全部显示”改为“只显示
  光标所在/紧邻的完整标记对”；同时修复非活动行转为活动行时的陈旧 spans，以及
  行内代码反引号未隐藏的问题。
- **同一行内再次点击光标不跟随**：隐藏 IME `TextInput` 原本覆盖在 `ListView`
  之上并拦截鼠标；现已移到 `ListView` 之下，仍通过 `focus_hidden()` 接收键盘/
  IME，行 `TouchArea` 可正常命中。

## 4.3 第二轮问题修复（2026-11-04）

- **标题 `#` 显示**：光标位于标题任意位置时都显示块级 `#` 前缀；行内强调/链接
  仍只在光标进入对应样式或标记时显示完整标记对。
- **列表/任务回车缩进**：`Enter` 通过 `core::wysiwyg::list_continuation` 生成
  `
` + 引用前缀 + 原缩进 + 同级标记；任务新行固定为未勾选 `[ ]`；
  有序列表递增当前编号。
- **任务行标记与复选框互斥**：光标在 `- [ ]` 内时显示源码前缀并隐藏复选框；
  光标进入任务文字后隐藏源码前缀并显示复选框。列表项目符号同理，避免
  `- ` 与 `•` 同时出现。

## 4.4 第三轮问题修复（2026-11-04）

- **光标点击时字母抖动**：根因是每次光标移动都把活动行重新拆成
  `prefix-spans` + `suffix-spans` 两组 `Text`，不同切分点导致字体塑形/布局
  出现 1–3 px 位移。现在无预编辑时活动行直接渲染完整的 `spans`，只有 IME
  预编辑激活时才使用前缀/预编辑/后缀三段布局。稳定性探针见
  [`caret-stability.txt`](caret-stability.txt)：修复前后同一标题 4 个点击位置
  的字列从 564/564/567/567 变为 564/565/566。
- **列表新行 Backspace 异常**：新增 `core::wysiwyg::list_prefix_removal`；当光标
  位于列表/任务内容起点时，一次 Backspace 删除整个缩进+标记（引用前缀保留），
  不再逐字符删除被隐藏的 `4.`/`- [ ]`。
- **空白行缩进**：空白分隔行不再继承列表/引用缩进，因此退出列表后光标回到
  左边距，而不是留在列表缩进位置。

## 4.5 字宽标定与选择/光标对齐（2026-11-04）

- **现象**：标题整行选中时末尾 `k` 背景缺失；点击 `Markdown` 附近时光标落在
  字母内部。
- **根因**：Slint 在 Windows 上实际把 Cascadia Mono 28 px 的字宽栅格化为
  约 16.33 px（7/12 em），而布局仍使用标称 16.0 px（4/7 em）。标题 31 个字符
  累计误差约 10 px，导致选区终点和光标 x 偏移。
- **修复**：`CHAR_WIDTH_RATIO` 从 4/7 调整为 **7/12**；CJK/emoji 的 cell 数
  同步从 1.75 调整为 **12/7**，保持 CJK 约 1 em。
- **验证**：`title-select-all.png` 末尾 `k` 完整高亮；`title-caret.png` 光标
  落在 `Markdown`/`kitchen` 字符边界。Windows 上以实测字宽为准，其他平台字体
  度量留到 M9。

## 4.6 IME 预编辑起点对齐（2026-11-04）

- **现象**：拼音输入法打出的预编辑字母比同位置直接输入 ASCII 时向右偏约 5 px。
- **根因**：预编辑框宽度使用 `preferred-width + 8px`，内部 `Text` 又有 `x: 4px`
  和 1 px 边框；字母实际从光标右侧约 5 px 开始。
- **修复**：预编辑 `Text` 改为 `x: 0`，黄色背景宽度等于
  `preedit-text.preferred-width`，去掉边框；预编辑字母与 ASCII 都从同一个
  光标起点开始。
- **验证**：`preedit.png` 中 “nihao” 首字母 ink 从行内容起点（截图像素 28）
  开始；修复前约 33。真实微软拼音已由项目所有者确认通过（W1-AC5）。

## 5. 已知限制

> 2026-11-07：CJK/emoji 的 `12/7` cell 近似已被 W2 的实测 glyph-class 度量替代；
> 本节及下方“emoji 1–2 px”保留为 W1 历史记录。见 `doc/evidence/W2/README.md` 第 7 节。

> 快捷键后续变更（M7，2026-11-04）：`Ctrl+E` 改为行内代码，`Ctrl+Shift+E` 切换
> `Wysiwyg`/`Source`；本文件其余 W1 时代的快捷键记录保留为当时证据。

- 语法标记采用 **光标附近显示、其余隐藏** 策略：标题/列表/引用前缀只在光标
  仍位于前缀时显示，强调/链接/行内代码在光标位于其文本或标记内时显示完整标记对；
- Wysiwyg 使用 `Cascadia Mono`（ASCII 0.571 em）；CJK/emoji 由系统字体回退，
  布局按 ASCII 1 cell、CJK 1.75 cell 近似；
- 此前 `NSimSun` 在大字号标题上会把 `M` 等拉丁字母画成异常竖线，已改用
  Cascadia Mono；
- 自动折行已由 W2 实现；关闭自动换行时仍恢复单行 + 横向滚动；
- 删除线自 2026-11-08 起绘制贯穿线（Slint `Text` 无删除线属性，按 span 几何叠加）；
  无斜体字形的 CJK 使用 `text-muted` 色调辅助区分斜体；真正倾斜列为 roadmap P6（未排期）；
- 宽代码行可能超出视口；可切到 Source 查看/编辑；
- 代码围栏行在 Wysiwyg 中隐藏为空白行；
- 任务复选框自 2026-11-08 起可点击切换（本节其余 W1 时代限制保留为历史记录）；
- 有序列表回车自 2026-11-08 起自动递增；删除/插入/粘贴项、行合并和格式化/
  缩进等结构改动后从首项编号重排后续同级项；删除首项重置为 1，lazy continuation
  参与扫描（同一撤销事务，跳过代码块/只读占位）；
- 空列表项回车自 2026-11-08 起移除标记并退出列表；空引用行再次回车退出引用；
- 引用竖线按嵌套层级生成；光标在正文时隐藏 `>` 并保持内容缩进，光标到达
  前缀或空引用行时显示 `>` 并隐藏该行竖线，避免重复显示；引用前缀支持 1–3 个
  前导空格和列表项内引用，4 空格缩进仍按代码块处理；
- YAML front matter、引用式链接/脚注定义行以只读原文占位显示，不再整行隐藏；
  行内脚注引用 `[^1]` 保持可见；行内图片仍是原始 Markdown，独立图片仍是只读
  占位（本地图片显示列为 roadmap P7，未排期）；HTML 实体不还原；
- 复制/剪切产生选区对应的 Markdown 纯文本（保留语法标记；完整可见片段补全
  周边标记，部分选区保留精确源字节；2026-11-08 曾短暂采用可见文本，
  2026-11-12 改为当前行为），不提供富文本/HTML 剪贴板；
  表格/图片占位仍按原文复制；
- emoji ZWJ/肤色序列的列宽为近似值，可能有 1–2 px 误差；
- Source 模式仍是 500 行窗口化编辑器，不是 1 MB 性能目标；
- 三平台 IME/字体/可访问性留到 M9。

## 6. W1-AC 对照

| ID | 状态 | 说明 |
| --- | --- | --- |
| W1-AC1 | 通过（自动化） | `ViewMode` 切换保持文本/脏状态/历史/光标 |
| W1-AC2 | 通过（截图 + 夹具） | 支持矩阵各块渲染/编辑；`wysiwyg.png` |
| W1-AC3 | 通过（截图） | 中文/emoji/组合字符/150%：`cjk-emoji.png`、`150pct.png` |
| W1-AC4 | 通过（截图 + 项目所有者确认） | 光标/命中/选择/跨行：`selection.png` |
| W1-AC5 | 通过（项目所有者确认） | 真实微软拼音；见 4.1 |
| W1-AC6 | 通过（自动化 + 截图） | 撤销/重做/复制/粘贴/剪切；`undo.png`、`cut.png` |
| W1-AC7 | 通过（自动化） | `wysiwyg_roundtrip` + 格式化/链接事务测试 |
| W1-AC8 | 通过（截图） | `readonly.png`、`source-bottom.png` |
| W1-AC9 | 通过（截图） | `find-wysiwyg.png`、`find-source.png` |
| W1-AC10 | 通过（基准） | p95 30.9 ms、WS 102.9 MB；`performance.txt` |
| W1-AC11 | 通过 | `quality-gate.txt` |
| W1-AC12 | 通过（项目所有者确认） | Windows GUI 冒烟与真实 IME 复核通过 |

## 12. 2026-11-08 Wysiwyg 交互增强（W1 follow-up）

本轮在不改变 Markdown 单一事实来源和 W1 范围的前提下，补充三项交互：

| 增强 | 实现 | 测试 |
| --- | --- | --- |
| 任务复选框点击切换 | `core::wysiwyg::task_toggle` + `EditorController::toggle_task_at` + 行内命中区域 | `tests/wysiwyg_editing.rs::task_checkboxes_toggle_without_moving_the_caret` |
| 复制/剪切 Markdown 源文本 | `WysiwygLayout::markdown_text_for_range`；补全完整行内结构（`core::markdown::inline_construct_ranges`），不携带块级前缀，部分选区与只读占位保留原文 | `markdown_text_for_range_keeps_markers_and_completes_whole_runs`、`markdown_text_for_range_does_not_borrow_adjacent_inline_markers`、`markdown_text_for_range_completes_nested_and_multiline_runs` |
| 引用 Enter 续写 | `core::wysiwyg::quote_continuation`，保留嵌套 `>` 前缀 | `core_quote_continuation_preserves_nested_prefixes_and_skips_empty_quotes` |

复制/剪切仍输出纯文本而非富文本；切到 Source 后仍复制精确源码字节。
2026-11-12 起 Wysiwyg 剪贴板改为 Markdown 源文本，下列 2026-11-08 的
`copy-visible-text.png` 仅记录当时行为；新行为的当前平台 GUI 剪贴板复核
待项目所有者补充。

自动化覆盖核心事务、可见文本布局与 UI 回调静态接线；Windows GUI 冒烟
（隔离 `APPDATA`，release）补充验证如下：

| 场景 | 结果 | 证据 |
| --- | --- | --- |
| 点击未完成任务复选框 | 变为 `[x]`，状态栏仍为 `Ln 1, Col 1`，文档变脏 | [`task-toggle-before.png`](task-toggle-before.png)、[`task-toggle-after.png`](task-toggle-after.png) |
| 点击后 `Ctrl+Z` | 恢复 `[ ]`，状态栏回到“已保存” | [`task-toggle-undo.png`](task-toggle-undo.png) |
| 选中活动行的粗体/链接后复制 | 2026-11-08 记录：界面显示 `**`/`[](url)` 标记，剪贴板为 `bold and link`；2026-11-12 起应包含 Markdown 标记，待复核 | [`copy-visible-text.png`](copy-visible-text.png)（历史） |
| 引用段末按 Enter | 新行立即显示 `>` 和引用竖线，状态栏 `Ln 2, Col 3` | [`quote-continuation.png`](quote-continuation.png) |

嵌套引用、表格/图片占位复制和 Source 精确复制由 core/控制器测试覆盖，
本轮未单独重复 GUI 截图。

验证命令：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

本轮证据：`wysiwyg_editing` 当时 12 项测试全部通过（第 14 节当时累计 16 项；
第 16 节当时累计 18 项；第 17 节当时累计 20 项；第 18 节累计 22 项）；完整门禁输出见
[`wysiwyg-enhancements.txt`](wysiwyg-enhancements.txt)。

## 13. 2026-11-08 引用渲染修复

复现：打开 `> quote`（或 `> > nested`），Wysiwyg 中只有普通缩进文本，没有引用
竖线/背景；`> - item` 也没有列表项目符号。按 Enter 续行后，空白引用行只显示
光标，看不到 `>`。

根因：`WysiwygLayout` 用“当前源行首字节上活跃的 block span”选择行 context。
引用子块（Paragraph/Heading/List/CodeBlock）的 span 从 `>` 前缀之后开始，行首
只看得到外层 `BlockQuote`（`quote=0`），于是 `quote_depth` 被记成 0；单条列表也
可能只选中外层 `List` 而丢失 `list_depth`。

修复：

- 从源行的实际 `>` 前缀恢复 quote depth（支持嵌套 `> >`），与解析得到的
  `context.quote` 取最大值；
- 引用内标题/列表/代码/表格/HTML 使用行前缀恢复嵌套视觉 kind；
- 单条列表或引用内列表在 context list 为 0 时补回 `list_depth = 1`；
- 仅有 `>` 前缀的空引用行始终显示 `>` 标记；非空引用行只在光标到达前缀
  时显示 `>`，光标在正文时隐藏前缀并保留竖线；
- 不在引用中的代码/表格/HTML/图片行即使文本以 `>` 开头也不会误加引用缩进。

自动化覆盖：`tests/wysiwyg_editing.rs::block_quotes_keep_depth_and_render_nested_blocks`
（简单/嵌套引用、引用内标题/列表、单条列表、代码块不误判、空引用前缀）。

GUI 证据：[`quote-continuation.png`](quote-continuation.png)（历史记录：续行后
新空行显示 `>` 和引用竖线）、[`quote-fixed.png`](quote-fixed.png)（历史记录：
非空引用行的竖线/缩进）。2026-11-08 后续修复改变了活动行 `>`/竖线的互斥
策略，见第 15 节。

## 14. 2026-11-08 样式/元数据/列表增强

本轮完成五项增强：

| 项目 | 实现 | 证据/测试 |
| --- | --- | --- |
| 斜体展示 | 保留 `font-italic`；无斜体字形的 CJK 增加 `text-muted` 色调区分 | [`italic-strike.png`](italic-strike.png) |
| 删除线展示 | `RichRow.strike-segments` 按可见 span 几何叠加 1 px 贯穿线；`strike-offset` 用 Slint 实测的 ascent 与 cap-height 让线穿过 `abcABC中文` 的视觉中部（2026-11-12 修复偏高；2026-12-06 起绘制原点改用 `row.text-top`，不再叠加 0.15 em） | `ui_bridge::wysiwyg::tests::strike_segments_cover_only_the_styled_run`、`strike_offset_follows_the_measured_vertical_metrics`、[`italic-strike.png`](italic-strike.png) |
| 真实性/数据安全 | front matter、引用式链接/脚注定义行改为可见只读占位；行内 `[^1]` 不再隐藏 | `front_matter_and_reference_definitions_are_visible_readonly_placeholders`、`inline_footnote_reference_stays_visible`、[`metadata-placeholders.png`](metadata-placeholders.png) |
| `>` 显示 | 光标在正文时隐藏 `>`、保留竖线；光标到达前缀或空引用行时显示 `>` 并隐藏该行竖线；竖线按层级生成 | `block_quotes_keep_depth_and_render_nested_blocks`、`quote_bars_follow_depth_and_hide_when_the_prefix_is_visible` |
| 有序列表自动编号 | Enter 插入新项并把后续同级有序项重排；结构改动后同一层级从首项编号重排，删除首项重置为 1，lazy continuation 参与扫描（同一撤销事务、跳过代码块/只读占位） | `ordered_list_enter_renumbers_following_siblings`、`ordered_lists_renumber_after_structural_edits`、`controller_renumbers_ordered_lists_as_one_undoable_edit`、[`ordered-list-autonumber.png`](ordered-list-autonumber.png) |
| 空列表项退出 | Enter 移除列表标记，保留引用前缀 | `ordered_list_enter_renumbers_following_siblings`（`empty_list_exit` 部分）、[`empty-list-exit.png`](empty-list-exit.png) |

CJK 真正倾斜（合成 skew）列为 `doc/roadmap.md` P6 候选任务，未排期；
本地图片显示列为 `doc/roadmap.md` P7 候选任务，未排期；
`wysiwyg_editing` 现有 22 项测试；完整门禁输出见
[`wysiwyg-enhancements.txt`](wysiwyg-enhancements.txt) 与
[`ordered-list-renumber.txt`](ordered-list-renumber.txt)。引用列表、front matter
定义续行和行内图片/实体仍是后续候选；本轮没有把表格/图片富文本编辑纳入 W1。

## 15. 2026-11-08 引用标记/竖线/空引用回车修复

> **2026-11-09 更新**：按参考 `o1/o2`，光标所在行（包括引用正文光标）
> 始终在纯文本列显示真实 `>` 前缀，后续文本按 Source 缩进，竖线隐藏；
> 非活动行保持富文本缩进与竖线。以下 2026-11-08 记录保留为历史，
> 最新行为见第 19 节。

复现：

1. 光标放入 `> > nested` 或更深的引用行后，整条 `>` 前缀显示并把正文向右
   推移，缩进与只有一层 `>` 的行不一致；
2. 同一行同时画出引用竖线和字面 `>`，同一层级出现两套标识；
3. 在 `> quote` 末尾回车生成 `> ` 后再次回车，`> ` 空引用行仍然保留。

根因与修复：

- `visible_markers_for_caret` 把 `BlockQuote` 放进 "活动行始终显示" 集，
  导致光标在正文时仍显示全部 `>` 前缀；去掉该特例，引用前缀改为普通
  "光标到达前缀才显示"规则，空引用行例外保留 `>`。
- Slint 行模板固定只画两层竖线；改为 Rust 按 `quote_depth` 生成
  `quote-bars` 位置（每层间距与 `QUOTE_INDENT` 一致），并在
  `quote_prefix_visible` 为真时返回空列表，保证 `>` 与竖线互斥。
- 新增 `empty_quote_exit`：空引用行回车移除完整 `> > ` 前缀，回到普通空行；
  `insert_newline` 在空列表退出之后调用它。

自动化覆盖：

- `tests/wysiwyg_editing.rs::block_quotes_keep_depth_and_render_nested_blocks`
  （前缀在正文光标也可见、非活动行 1/2/3 层竖线数量、前缀可见时竖线为空）；
- `tests/wysiwyg_editing.rs::core_quote_continuation_preserves_nested_prefixes_and_skips_empty_quotes`
  （第一次回车续写 `> `，第二次回车退出引用；嵌套空引用退出）；
- `ui_bridge::wysiwyg::tests::quote_bars_follow_depth_and_hide_when_the_prefix_is_visible`
  （竖线随层级生成，`>` 可见时竖线为空）。

针对性测试输出见 [`quote-fixes.txt`](quote-fixes.txt)。

GUI 证据（Windows 11 x64，release，隔离 `APPDATA`）：
[`quote-fix-active-nested.png`](quote-fix-active-nested.png) 为三层引用正文光标，
前缀隐藏、逐层竖线可见、正文未右移；
[`quote-fix-prefix-visible.png`](quote-fix-prefix-visible.png) 为同一行光标到达
前缀，`> > ` 显示且该行竖线消失。`quote-continuation.png` / `quote-prefix-active.png`
记录的是修复前行为，保留为历史证据。空引用行第二次回车退出引用由
`core_quote_continuation_preserves_nested_prefixes_and_skips_empty_quotes`
覆盖；本轮未单独截取该步 GUI 图。

## 16. 2026-11-08 有序列表结构改动自动重排

复现：`1. one / 2. two / 3. three` 中删除第二项后，第三项仍显示 `3.`；在两项
之间粘贴新项后，后续编号不递增。此前只有 Enter 路径（`ordered_list_enter`）
会重排。

实现：

- `core::wysiwyg::renumber_ordered_lists_after_edit` 接收编辑前源码、替换范围和
  归一化后的插入文本，返回**编辑后坐标**的数字区间编辑；
- 只处理结构改动：包含换行、行首/块前缀内的编辑；正文纯输入不扫描列表；
- 以受影响的同一层级列表首项编号为起点递增；删除首项时重置为 1。保留嵌套层级、
  引用前缀、缩进和 `.`/`)` 分隔符；松散列表的空行不断开同一层级；lazy
  continuation 段落参与扫描，空行后的独立段落/标题会停止；
- 若检测到真实编号变化，才用 Markdown 解析器的字面/只读块 range 过滤，确保
  围栏/缩进代码块、原始 HTML、表格和图片占位中的 `1.` 字面内容不被改写；
- `EditorController::replace_source_range_applied` 把用户编辑与编号编辑合成
  一个最小 Edit，仍是一次撤销；`Source` 模式不自动重排；
- Wysiwyg 桥使用返回的实际范围/替换文本刷新布局；跨行重排自然回退到全量重建，
  不会把编号变化漏在增量布局之外。

自动化覆盖：

- `tests/wysiwyg_editing.rs::ordered_lists_renumber_after_structural_edits`
  （删除中间项/首项重置、插入错号项、lazy continuation、段落分隔、嵌套层级独立、
  `3)` 分隔符、正文输入不触发、代码块跳过）；
- `tests/wysiwyg_editing.rs::controller_renumbers_ordered_lists_as_one_undoable_edit`
  （控制器同一事务、撤销/重做、光标保持在结构边界）；
- 全量门禁：`cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、
  `cargo test --all-targets`、`cargo build --release`。

针对性测试输出见 [`ordered-list-renumber.txt`](ordered-list-renumber.txt)。
本轮未新增 GUI 截图；删除/粘贴列表项后的视觉编号由同一布局路径刷新，
自动化覆盖了字节结果、光标和撤销事务。

## 17. 2026-11-08 前导空格引用、列表内引用与首项重置

复现与修复：

- `  > quote`（1–3 个前导空格）此前只画引用竖线，行类型仍是普通段落，Enter、
  空引用退出、标记显示和列表编号都不识别。现在 `line_layout`、
  `parse_list_prefix` 和 `scan_block_prefix` 统一允许最多三个前导空格；布局从
  源前缀恢复 `BlockQuote` kind，4 空格缩进仍按代码块处理。
- `- > quote` / `1. > quote` 此前不显示引用竖线/缩进，Enter 只续写列表。
  现在行保留列表项目符号，同时生成引用层级：`quote_depth=1`、`list_depth=1`、
  `content_x=PADDING_X+QUOTE_INDENT+LIST_INDENT`（2026-11-09 起设计值
  18+16+30=64）；Enter 续写 `- > ` / `1. > `，
  空引用行按一次 Enter 只移除内层
  `> `（`- > ` → `- `），再按一次退出列表。
- 有序列表结构扫描现在会把 CommonMark lazy continuation 段落当作列表项内容
  继续寻找同级项，但遇到空行后的独立段落仍停止，避免合并两个列表。
- 删除有序列表首项时，剩余项从 1 重新编号；删除前有独立标题/段落的分隔时不会
  误重置。

自动化覆盖：

- `leading_space_quotes_use_the_same_quote_rules`
  （1–3 空格引用、4 空格代码、续行/退出/竖线互斥、引用内有序列表重排）；
- `quotes_inside_list_items_render_and_continue`
  （列表内引用 kind/depth/缩进/竖线、无序号与有序列表续行、空引用退出）；
- `ordered_lists_renumber_after_structural_edits`
  （lazy continuation、首项重置、列表从 5 开始也重置、标题/段落分隔不误合并）；
- `controller_renumbers_ordered_lists_as_one_undoable_edit`
  （删除首项仍是一次撤销事务）。

完整门禁：`cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、
`cargo test --all-targets`、`cargo build --release`。
针对性测试输出见 [`prefix-and-list-reset.txt`](prefix-and-list-reset.txt)。
GUI 证据：[`quote-prefix-and-list.png`](quote-prefix-and-list.png)（Windows 11 x64，
release，隔离 `APPDATA`）显示 `  > indented quote`、`- > quote in list`、
`1. > ordered quote` 和引用内有序列表；活动行前缀可编辑，其余行显示竖线/项目符号。


## 18. 2026-11-08 代码块屏蔽、查找替换编号与深层嵌套续行

复现与修复：

- 代码块行（围栏或缩进）按 Enter 会被当成列表/引用并插入 `1. ` / `> `；
  内容起点 Backspace 会删除代码里的列表标记；块级列表/引用命令也能改写代码。
  现在 Wysiwyg 的 Enter、Backspace 和块级格式先检查当前布局行类型：代码块行
  只做普通换行/删除，块级格式给出提示且不修改代码。
- Wysiwyg 查找替换 current/all 之前直接写历史，替换 `1.` 等编号后不会重排后续
  项。现在两条路径都经过编号重排；替换被首项序列抵消时返回未修改，不记录空事务，
  仍保持一次撤销。
- `- > - item` / `1. > 2. item` 的 Enter 只续写最外层列表，丢失内层 quote/list
  前缀。现在 `innermost_list_prefix` 保留完整前缀链；嵌套有序列表后续项也参与
  自动编号。

自动化覆盖：

- `ui_bridge::wysiwyg::tests::code_block_rows_are_detected_for_prefix_command_guards`
  （围栏代码块与普通段落的行类型判断）；
- `tests/wysiwyg_editing.rs::find_replace_renumbers_ordered_lists`
  （replace current/all 重排、首项改号、被抵消替换不产生空事务、撤销）；
- `tests/wysiwyg_editing.rs::nested_list_quote_list_continuation_preserves_the_chain`
  （list→quote→list、有序内层续行与后续编号）；
- `tests/wysiwyg_editing.rs::ordered_lists_renumber_after_structural_edits`
  （lazy continuation、首项重置、段落分隔等回归）。

完整门禁：`cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、
`cargo test --all-targets`、`cargo build --release`。
针对性测试输出见 [`code-block-search-nested.txt`](code-block-search-nested.txt)。
本轮未新增 GUI 截图；代码块行类型由现有 Wysiwyg 布局提供，查找替换/续行由
控制器与核心测试覆盖。

## 19. 2026-11-09 块级左缘 + 活动行 inline 前缀（参考 o1/o2/o3）

参考图 `o1.png`、`o2.png`、`o3.png` 均为正常状态：

- `o1`：光标不在 H1 行，`#` 隐藏，H1 文本与正文/其它标题同在左缘 X。
- `o2`：光标在 H1 行，该行在 X 显示真实 `# `，标题文本右移到
  X + 前缀宽度；只有这一行偏移，文档其它标题/正文仍在 X；光标可进入前缀。
- 静态块左缘（o1/o3）：正文/标题文本、代码卡背景、引用竖线/底色同在 X；
  代码正文、引用正文约 X+16；列表符号约 X+11、列表正文约 X+30。

实现：

- 去掉 marker gutter / `lead-shift`。`content_x = PADDING_X +
  quote*QUOTE_INDENT + list*LIST_INDENT + code*CODE_INDENT`。
  `visible_markers_for_caret` 对光标行的**块级前缀**（标题/列表/引用/
  代码围栏/分隔线）始终返回，并在 `ui_spans_for_range` 中 inline 渲染；
  任务列表例外：复选框保留，真实 `- [ ] ` 仍只在光标到达前缀时显示。
  行内样式标记（加粗/链接/行内代码）也只在光标附近显示。
- 新增 `Row::visible_text_start(visible, line)`：非活动行使用富文本
  `content_x`；活动**标题/列表/引用**的第 0 条可视行从纯文本列 `PADDING_X`
  开始 inline 渲染前缀，后续文本按原始 Markdown 前缀单元格推进，与 Source
  模式一致；此时软换行续行从前缀后的文本列开始，与首行正文左对齐；前缀隐藏
  后整行回到富文本缩进。代码围栏/分隔线保持代码卡/规则的内容缩进；任务前缀
  仅在光标到达标记时使用纯文本列；非活动行的续行保持富文本缩进。
  2026-11-10 补充：点击软换行列表项的任意一行都会激活整个列表项的前缀
  布局，续行与首行正文对齐并整体缩进；活动源行切换时刷新旧/新列表项的
  所有可视行；Up/Down 跨可视行时按行首差异补偿列偏移。
- `QUOTE_INDENT=16`、`LIST_INDENT=30`、`CODE_INDENT=16`；新增
  `WysiwygLayout::block_left()`（`PADDING_X * font_scale`）作为可视写作栏
  左缘。UI 的 `ListView` 恢复居中 860 px（不再向左加宽）；行背景、代码卡、
  引用底色/竖线、只读条从 `editor-block-left` 开始。
- 引用竖线从 `block_left` 起逐层内缩；代码正文在卡内 +`CODE_INDENT`；
  列表 `bullet-offset` / 任务复选框随字体缩放；表格头线从表格左缘开始。
- 前缀可见时保留原有互斥规则：引用隐藏竖线，普通列表隐藏圆点；
  任务列表保留复选框（真实 `- [ ] ` 只在光标到达前缀时显示）；代码围栏
  是整行标记，显示时不推动其它行；换行点仍按原始列宽计算（W2-AC4）。

验收（隔离 `APPDATA`，Windows 11 x64，debug/release，1216×839）：

- 自动化：
  `core::wysiwyg::tests::reference_block_left_edges_share_one_text_column`
  （X / 代码卡 / 引用竖线 / 列表 / 代码常量）、
  `active_block_prefix_is_inline_and_shifts_only_the_active_line`
  （前缀在纯文本列、后续文本按源前缀推进、隐藏时回富文本 `content_x`、
  命中）、
  `ui_bridge::wysiwyg::tests::caret_row_inline_prefix_spans_follow_the_active_line`
  （活动行 inline span、`prefix-start`、列表圆点/前缀互斥、bullet offset）、
  `ui_bridge::wysiwyg::tests::clicking_any_wrapped_list_line_indents_the_whole_item`
  （点击任意软换行行整体缩进、离开后全部可视行一起恢复）、
  `tests/wysiwyg_editing.rs::block_quotes_keep_depth_and_render_nested_blocks`
  与 `quotes_inside_list_items_render_and_continue`。
- GUI 像素扫描（X 为正文/标题文本左缘，约 219）：
  - [`active-heading-inline.png`](active-heading-inline.png)：光标在 H1
    正文内（o2 状态），`#` 从 x≈219 开始，H1 文本右移到 x≈251；
    H2/H3 仍在 x≈219。
  - [`inactive-left-edges.png`](inactive-left-edges.png)：光标在空行
    （所有块非活动，o1 状态），H1 文本回到 x≈219；代码卡/引用竖线
    左缘 x≈219，代码/引用正文 x≈235，列表符号 x≈230、正文 x≈249。
  - [`active-h6-inline.png`](active-h6-inline.png)：光标在 H6 正文内，
    `######` 从 x≈219 inline 显示，文本右移到 x≈277；其它标题仍在
    x≈219。
  - [`active-quote-inline.png`](active-quote-inline.png)：光标在引用正文内
    （不必到达前缀），`>` 从纯文本列 x≈219 开始，正文 x≈235（与 Source
    模式一致）；非活动时竖线 x≈219、正文 x≈235。显示前缀不改变正文缩进。
  - [`active-list-inline.png`](active-list-inline.png)：光标在列表正文内
    （不必到达前缀），`- ` 从纯文本列 x≈219 开始，正文 x≈235（与 Source
    模式一致）；非活动时圆点 x≈230、正文 x≈249。活动行回到纯文本缩进。
  - [`active-code-fence.png`](active-code-fence.png)：代码围栏光标行，
    代码卡左缘 x≈219，围栏/代码正文从 x≈235 开始；围栏显示不推动
    其它代码行。
  - [`left-edges-release.png`](left-edges-release.png)（release，1216×839）
    与 [`left-edges-800.png`](left-edges-800.png)（release，800×600）：
    静态左缘和活动行纯文本缩进关系与 debug 一致；16 px 字号按 `font_scale`
    缩放（见第 19 节说明与 `block_left`/`bullet-offset`）。

已知边界：点击软换行的任意一行都会激活整个列表项。活动标题/列表/引用行
的第 0 条可视行按纯文本列 `PADDING_X` 起始，后续文本按原始 Markdown 前缀
推进，软换行续行从前缀后的文本列开始（与首行正文左对齐），因此整个列表项
作为一块整体缩进。非活动行使用富文本缩进（列表/引用正文比 Source 更靠右），
所以活动行显示前缀时仍可能与富文本缩进不同——这正是“显示时与纯文本
一致”的目标。代码围栏/规则保留各自内容缩进；极深嵌套时前缀可能超过写作
栏左缘，但不会影响其它行。

## 20. 2026-11-11 引用 lazy continuation 普通行不再按引用渲染

复现与修复：

- `> 引用\n普通文本` 两行之间没有空行时，CommonMark 把第二行折叠为引用内的
  lazy continuation。布局此前使用 `context.quote.max(line_quote)`，第二行虽然
  没有 `>` 标记，仍获得 `quote_depth=1`，显示引用竖线、底色和缩进。
- 现在视觉 quote depth 只取源行实际存在的 `>` 标记：无标记行回到正文列；
  嵌套引用的续行只显示本行显式写出的层级；带 `>` 的引用/代码行保持原层级。

自动化覆盖：

- `core::wysiwyg::tests::lazy_quote_continuations_without_markers_use_the_text_column`
  （顶级 lazy 续行、嵌套续行、带标记续行与引用内代码块、列表内引用）。
- 完整门禁 `cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、
  `cargo test --all-targets`、`cargo build --release` 通过。本轮未新增 GUI 截图；
  布局深度、`content_x` 和引用竖线位置均由核心测试覆盖。

## 21. 2026-11-11 IME 组合输入替换选中文本

复现与修复：

- 选中一段文本后直接用中文输入法打拼音时，隐藏 `TextInput` 的预编辑只插入在
  光标（选区活动端）处，活动布局仍绘制选区文字，因此拼音框出现在选中文本之后；
  只有提交后才由提交文本替换选区。
- 现在 `ui/app-window.slint` 把隐藏输入框的 `preedit-text` 变化通过
  `hidden-preedit-changed` 上报。桥接层在预编辑从空变为非空且存在可编辑选区时：
  1. 记录原始 `cursor/anchor` 与选区，把控制器光标折叠到选区起点；
  2. 让行模型在组合期间从渲染 spans 中剔除该选区文字，`prefix-spans` 结束于
     选区起点，`suffix-spans` 从选区终点开始，使预编辑框占据选区位置；
  3. 预编辑结束（Esc 取消或平台先发空预编辑）时恢复原选区；
  4. 提交时按原选区做一次替换（撤销恢复原选区），Windows 正常路径复用既有
     非空选区提交分支；直接从非空预编辑提交的平台由待处理选区分支处理；
  5. 点击/拖拽/双击会丢弃待处理选区，避免之后误恢复。
- 表格活动单元格走同一套行内偏移逻辑，选中单元格文字后组合输入同样隐藏旧文字。

自动化覆盖：

- `ui_bridge::wysiwyg::tests::ime_composition_hides_the_text_it_replaces`
  （普通行：preedit 前缀/后缀切分、隐藏 spans、结束组合后恢复）；
- `ui_bridge::wysiwyg::tests::reset_clears_a_pending_ime_replacement`
  （重建行模型清除待处理选区）；
- `ui_bridge::wysiwyg::tests::ime_composition_hides_the_selected_cell_text`
  （表格单元格活动格的预编辑前后缀）。
- 完整门禁 `cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、
  `cargo test --all-targets` 通过。真实微软拼音的“选中→拼音→候选→提交/取消”
  手工复核仍待项目所有者执行；本轮未新增 GUI 截图。

## 22. 2026-11-12 IME 提交与选区重合字符不再丢失

复现与修复：

- 选中 `间` 后用微软拼音提交 `时间`，文本只变成 `时`。提交文本与原选区
  存在相同字符时，`line_diff` 会把提交尾部与即将删除的选中文本当成公共后缀，
  只报告插入 `时`；随后按整个选区替换就删掉了提交里的 `间`。
- `handle_hidden_edited` 不再用最小 diff 的替换片段覆盖整个选区。提交前隐藏
  `TextInput` 的文本是 `line_text`，选区为 `start..end`；提交后文本必须保留
  该选区前后未改动的字节。桥接层用这两个边界直接截取提交文本，再以原选区做
  一次替换事务。Windows 先发空预编辑、恢复选区后提交的路径与直接从非空预编辑
  提交的待处理选区路径共用该逻辑；表格单元格的待处理提交同样覆盖。
- 若隐藏文本没有保留选区前后的行上下文（平台异常顺序），仍回退到原有 diff
  路径，避免提交丢失。

自动化覆盖：

- `ui_bridge::wysiwyg::tests::ime_commit_keeps_characters_shared_with_the_selection`
  （选中 `间` 提交 `时间`、`时间` 内选中 `间` 提交 `时间`）；
- `ui_bridge::wysiwyg::tests::ime_commit_handles_the_collapsed_pending_composition`
  （待处理选区折叠光标时提交插入在选中文本之前、跨行选区边界收窄）；
- `ui_bridge::wysiwyg::tests::ime_commit_rejects_text_that_dropped_the_line_context`
  （隐藏文本上下文变化时回退）。
- 完整门禁 `cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、
  `cargo test --all-targets` 通过。真实微软拼音“选中含提交子串→提交”复核仍待
  项目所有者执行；本轮未新增 GUI 截图。

## 23. 2026-11-12 Wysiwyg 复制/剪切输出 Markdown 源文本

变更：

- Wysiwyg 的 `Ctrl+C`/`Ctrl+X` 不再使用 `visible_text_for_range` 跳过语法标记，
  改为 `WysiwygLayout::markdown_text_for_range`：写入选区对应的 Markdown 源字节，
  并仅在选区两端都落在 span 边界时补全相邻 marker group，避免复制渲染后的
  `**bold**`、`[link](url)` 或标题/列表前缀时只得到半对标记。
  （2026-11-15 修复：块级前缀不再补全，见第 28 节。）
- 部分选区（起点或终点落在普通文本内部）保持精确源字节；表格矩形选区继续复制
  原始表格字节，只读占位仍复制原文；Source 模式路径不变。
- 查找框的初始查询仍使用 `selected_display_text` 的可见文本，避免把标记带进
  搜索词。

自动化覆盖：

- `core::wysiwyg::tests::markdown_text_for_range_keeps_markers_and_completes_whole_runs`
  （粗体/链接补全、纯文本不吸收前一段 closing marker、部分选区保持精确）；
- `core::wysiwyg::tests::markdown_text_for_range_spans_rows_and_keeps_intermediate_markers`
  （跨行选区保留中间行 Markdown）；
- `ui_bridge::wysiwyg::tests::clipboard_text_uses_markdown_source_only_in_wysiwyg_mode`
  （bridge 在 Wysiwyg 走 Markdown 源文本、Source 保持精确选区）；
- 表格复制路径由既有 `table_cell_raw_text_and_links_are_available_for_editing`
  增加 `markdown_text_for_range` 原文断言。

Windows GUI 冒烟（隔离 `APPDATA`，release）：用 `Ctrl+Home`、右箭头和
`Shift+右箭头` 选中渲染粗体 `粗体` 后按 `Ctrl+C`，剪贴板为 `**粗体**`；
全选复制也得到完整 Markdown 源文本。证据见
[`copy-markdown-source.png`](copy-markdown-source.png) 与
[`copy-markdown-source.txt`](copy-markdown-source.txt)。本节暂不改变 W1
已完成状态；项目所有者仍可做一次手工复核。

## 24. 2026-11-12 Wysiwyg 选区右键复制菜单

变更：

- 在 Wysiwyg 的当前选区内右键弹出上下文菜单，提供“复制”和“以纯文本复制”；
  右键本身不移动光标或破坏选区。
- “复制”沿用第 23 节的 `selected_clipboard_text`；“以纯文本复制”
  复用 `selected_display_text`，跳过隐藏语法标记；表格按可见单元格输出 Tab
  分隔文本并跳过对齐行，只读占位沿用原文路径。
- 菜单在选区外点击或 `Esc` 时关闭；复制后恢复隐藏输入焦点。选区清空、切换
  Source 模式或加载其他标签时由状态刷新关闭菜单。
- UI 使用全窗口透明遮罩 + 定位卡片，位置按窗口边界夹取；卡片高度直接取
  `context-menu-content.preferred-height`，顶部/底部内边距一致；菜单位于普通
  编辑层之上、设置/未保存等对话框之下。

自动化覆盖：

- `ui_bridge::wysiwyg::tests::clipboard_text_uses_markdown_source_only_in_wysiwyg_mode`
  增加 `selected_display_text` 的纯文本断言（Wysiwyg 为 `bold`，Source 为精确源）；
- `core::wysiwyg::tests::visible_text_renders_table_cells_as_tab_separated_rows`
  与 `ui_bridge::wysiwyg::tests::selected_display_text_renders_table_cells_without_markup`
  覆盖整表纯文本复制（单元格 Tab 分隔、跳过对齐行、不含管道/行内标记）；
- `tests/wysiwyg_editing.rs::plain_text_copy_context_menu_is_wired_in_the_ui`
  检查右键 callback、菜单开关、“复制”/“以纯文本复制”文本、`Icons.copy` 和
  复制 callback 接线。

Windows GUI 冒烟（隔离 `APPDATA`，release）：选中渲染粗体 `粗体`，在选区内
右键打开菜单并点击“以纯文本复制”，剪贴板为 `粗体`（不含 `**`），菜单关闭且
选区/光标保持不变。证据见
[`copy-plain-text-context-menu.png`](copy-plain-text-context-menu.png) 与
[`copy-plain-text-clipboard.txt`](copy-plain-text-clipboard.txt)。

本节暂不改变 W1 已完成状态。

## 25. 2026-11-13 编辑区右键菜单扩展

变更：

- 右键菜单从“选区内复制”扩展为完整行菜单：剪切、复制、以纯文本复制、粘贴、
  撤销、重做、全选、查找所选与“格式”二级菜单（仅 Wysiwyg；行内/段落格式）。
- “格式”菜单展开单列二级菜单：行内格式（加粗/斜体/删除线/行内代码）与
  段落格式（无序/有序/任务列表、引用）；复用格式栏的
  `format-requested`/`block-format-requested` 回调。标题 H1–H6 不在右键菜单中，
  仍通过格式栏和 `Primary+1…6` 提供。
- “插入”菜单独立提供链接、代码块与表格；链接编辑仍使用 `link-edit-requested`。
- 右键在选区外时先把光标折叠到点击处，再打开菜单；右键仍在选区内时保留原
  选区。菜单位置与 Esc/外部点击关闭逻辑沿用第 24 节。
- 链接目标增加“打开链接 / 编辑链接… / 复制链接地址 / 移除链接”。打开链接
  复用 Ctrl+Click 的协议白名单与确认框；移除链接调用新增的
  `core::wysiwyg::remove_link`，保留链接文字并作为一个撤销事务。
- 表格目标增加“在下方插入行 / 在右侧插入列 / 删除当前行 / 删除当前列 /
  选中整表”。插列按点击列插入；删除行列沿用表头/分隔行/仅剩一列保护；
  全选在表格内选择整表，在普通文本处选择全文。
- 任务行首条可视行增加“标记为已完成/未完成”，沿用复选框的
  `toggle_task_at_visual` 事务。
- 桥接层保存命中目标的 offset/visual/列号，命令不对当前选区起点误操作；
  Source 模式不显示富文本格式、链接、表格与任务命令。
- 任何文档重建（编辑、切标签、切模式）都会关闭菜单并清除命中目标。

自动化覆盖：

- `core::wysiwyg::tests::remove_link_keeps_link_text_and_ignores_rejected_destinations`
  覆盖链接移除、文字保留、拒绝非白名单目标；
- `ui_bridge::wysiwyg::tests::context_target_exposes_link_table_and_task_actions`
  覆盖链接/表格/任务命中、表头行禁止删除、Source 不暴露任务命令；
- `tests/wysiwyg_editing.rs::context_menu_exposes_editing_and_context_actions`
  检查 15 个新 callback、菜单文案、条件分组与“格式/插入”二级菜单接线。

质量门禁：`fmt`、`clippy -D warnings`、`test --all-targets`、`build --release`
通过，完整输出见 [`context-menu-quality-gate.txt`](context-menu-quality-gate.txt)。

Windows GUI 冒烟（release，1200×800，显式打开 fixture）：

- 用 `fixtures/markdown/context-menu.md` 在标题文字上拉选后右击，菜单保留选区并
  显示剪切/复制/以纯文本复制/粘贴、撤销/重做/全选/查找所选/格式，见
  [`context-menu-selection.png`](context-menu-selection.png)；
- 右击 `示例链接`，菜单追加打开/编辑/复制地址/移除链接，见
  [`context-menu-link.png`](context-menu-link.png)；
- 右击任务行，菜单追加“标记为已完成”，见
  [`context-menu-task.png`](context-menu-task.png)；
- 右击表格表体单元格，菜单追加下方插行/右侧插列/删除当前行/删除当前列/选中
  整表，见 [`context-menu-table.png`](context-menu-table.png)；
- 点击“格式”展开单列二级菜单，父菜单保留在旁；1200×800 见
  [`context-format-submenu.png`](context-format-submenu.png)，800×600 见
  [`context-format-submenu-800.png`](context-format-submenu-800.png)；
- 点击“插入”展开链接/代码块/表格二级菜单，见
  [`context-insert-menu.png`](context-insert-menu.png)；
- 从二级菜单选择“行内代码”，选区变为 `` `右键` `` 风格并出现未保存标记，
  菜单关闭，见 [`context-format-action.png`](context-format-action.png)。

菜单命令的业务事务由上述自动化测试覆盖；真实微软拼音复核与项目所有者手工
确认仍待完成。

本节不改变 W1 已完成状态。

## 26. 2026-11-14 行内格式包含 Markdown 标记

问题：选区包含 Markdown 标记、或边界落在标记组内部时，删除线/斜体/加粗可能
只在可见文字两侧插入标记，留下另一侧的旧标记，产生
`**~~bold** and *italic*~~`、`~~~~a~~ ~~b~~~~` 等断裂或重复输出；选中整行
`# 标题` 时块级前缀 `# ` 也没有进入新标记。

变更：

- 非空选区先按 `StyledRun` 的强调范围扩展：边界切到标记组、或只把一对标记的
  一侧纳入选区时，扩展到完整 run/标记对；严格位于长样式 run 内部的选区保持
  精确范围，仍允许嵌套。
- 在最外层添加目标标记前，移除选区内已有的同风格标记，保证只有一个外层标记
  对，并保留其他行内样式；例如 `~~a~~ ~~b~~` 应用删除线得到 `~~a b~~`。
- 选区从块级前缀（`# `、`- `、`> `、任务标记）开始或包含前缀时，按原始选区
  起点格式化，前缀进入新标记；只选正文时前缀仍在标记外。例如整行
  `# 标题` 应用删除线得到 `~~# 标题~~`。
- 代码样式保持原路径；链接编辑、块级格式和表格不受影响。

自动化覆盖：

- `core::wysiwyg::tests::emphasis_style_wraps_a_selection_that_includes_markers`
  覆盖包含完整标记、以及只包含闭合标记时的扩展；
- `core::wysiwyg::tests::emphasis_style_normalizes_existing_markers_when_wrapping`
  覆盖多段同风格标记归一化；
- `core::wysiwyg::tests::emphasis_style_keeps_nested_formatting_inside_a_long_run`
  确认长粗体 run 内部选词仍生成嵌套斜体；
- `core::wysiwyg::tests::inline_formatting_includes_selected_block_prefixes` 以及
  `tests/m7_navigation_formatting.rs::inline_formatting_a_whole_heading_includes_the_heading_prefix`
  覆盖 `#` 标题整行/正文选区的差异与撤销往返。

质量门禁：`fmt`、`clippy -D warnings`、`test --all-targets`、`build --release`
通过，见 [`inline-format-markers-quality-gate.txt`](inline-format-markers-quality-gate.txt)。

本节不改变 W1 已完成状态。


## 27. 2026-11-14 “格式/插入”二级菜单拆分与插入表格

变更：

- 主右键菜单的“格式”保留行内、列表、引用格式命令；新增独立“插入”二级菜单，
  包含“链接…”“代码块”与“表格”。
- `core::markdown::insert_table` 生成 2 列表头 + 分隔行 + 1 行表体的空表格：
  空行原位替换，非空行后插入并补空行；若光标在已有表格内，则移到该表格块
  之后插入，避免拆断现有表格行；光标落在首个表头单元格；整次插入通过
  `TableEdit` 进入同一撤销历史。
- 插入菜单与格式菜单互斥；`Esc` 先关闭任一二级菜单，再关闭主菜单；切标签/
  模式/编辑重建时统一关闭。
- 新增 Icons.table；插入菜单复用 252 px 单列布局，避免遮挡父菜单。

自动化覆盖：

- `core::markdown::table::tests::insert_empty_table_at_blank_and_nonempty_lines`
  覆盖空行/非空行插入、列数/行数、光标位置与拒绝 0 维；
- `tests/table_rendering.rs::inserting_a_table_from_the_menu_is_one_undoable_edit`
  覆盖控制器一次撤销往返；
- `tests/wysiwyg_editing.rs::context_menu_exposes_editing_and_context_actions`
  增加“插入”菜单、`context-insert-table-requested`、`Icons.table` 接线检查。

Windows GUI 冒烟（release，1200×800，隔离 `APPDATA`/`LOCALAPPDATA`）：
点击“插入”→“表格”后，标题下方出现 2×2 空表格且光标位于首个表头单元格；
见 [`context-insert-menu.png`](context-insert-menu.png) 与
[`context-insert-table.png`](context-insert-table.png)。

质量门禁：`fmt`、`clippy -D warnings`、`test --all-targets`、`build --release`
通过，见 [`context-menu-quality-gate.txt`](context-menu-quality-gate.txt)。

本节不改变 W1 已完成状态。

## 28. 2026-11-15 Wysiwyg 复制不再带入块级前缀

问题：在 `# title` 行选中 `title` 后复制，剪贴板得到 `# title`；粘贴到新行会
多出一个标题。原因是 `markdown_text_for_range` 在选区边界落在 span 边界时，
把行首连续 marker group 一并补全，而标题/列表/引用/任务前缀都是这样的组。

修复：

- `markdown_text_for_range` 只为带行内样式、且可见内容已全部选中的 run
  补全行内标记（`**bold**`、`` `code` ``、`[link](url)`）；无样式文本保持
  选区精确字节，块级前缀不再进入剪贴板。
- 标题内选中粗体得到 `**bold**` 而不是 `# **bold**`；尾随 ATX 结束标记
  （`##`）也不会混入。
- 选中整行源码（例如三击或从行首开始选择）仍得到 `# title`，块级 Markdown
  不会丢失；表格与只读占位复制路径不变。
- 同日后续审计修正了相邻/嵌套行内标记的边界，见第 29 节。

自动化覆盖：

- 新增 `core::wysiwyg::tests::markdown_text_for_range_omits_block_prefixes_from_partial_blocks`
  （标题/列表/引用正文不含前缀、整行选择保留 `# title`、标题内粗体与尾随
  `##`）；
- 更新 `markdown_text_for_range_keeps_markers_and_completes_whole_runs`
  （标题内粗体由 `# **bold**` 改为 `**bold**`）；
- 更新 `markdown_text_for_range_spans_rows_and_keeps_intermediate_markers`
  （跨行选区起始行不再补全 `# `，中间行标记保持不变）；
- 新增 `ui_bridge::wysiwyg::tests::clipboard_text_omits_heading_prefix_for_word_selection`
  （控制器选区 → 桥接剪贴板路径，`# title` 的 `title` 选中复制为 `title`）。

质量门禁：`cargo fmt --all -- --check`、`cargo clippy --all-targets
--all-features -- -D warnings`、`cargo test --all-targets` 通过。本轮未启动
当前平台 GUI 手工复核，等待项目所有者按“选中 `title` 复制 → 新行粘贴得到
`title`”复核。

本节不改变 W1 已完成状态。

## 29. 2026-11-15 行内结构复制边界审计

问题（承接第 28 节）：

- 原补全逻辑按“连续 marker group”向外扩展。相邻行内结构共用边界时，选中一个
  结构会连带复制邻居的一侧标记：`[a](u)[b](v)` 复制 `a` 得到 `[a](u)[`，
  `**bold**` + `` `code` `` 复制粗体多带一个反引号，`~~a~~**b**` 复制删除线多带
  `**`。
- 嵌套强调只扩展一侧会生成不配对源码：`**hello *world***` 只选 `world` 得到
  `*world***`；`*a***b**` 只选 `a` 得到 `*a***`。
- 选区从隐藏的转义反斜杠后的 ASCII 标点开始时，复制丢失反斜杠，粘贴会把字面标点
  重新变成 Markdown 语法。
- 引用式链接（`[text][ref]`）和跨行强调无法只靠单行 span 判断完整结构。

修复：

- `core::markdown::inline_construct_ranges` 使用与布局相同的 pulldown-cmark
  options 流式提取“跨越选区”的 `Emphasis`/`Strong`/`Strikethrough`/`Link`/
  `Image`/`Code` 完整源码范围；引用式链接和跨行强调由整文档解析得到。已完全包含
  在选区内的结构不会重复收集。
- `WysiwygLayout::clipboard_bounds` 只为“结构内所有非 marker span 都已被选中”的
  结构扩大选区，迭代到稳定。部分内容未选中的结构保持精确选区，避免把未复制的
  相邻文字或标记带入剪贴板；块级前缀不在行内结构范围内，因此继续被排除。
- `clipboard_escape_start` 在选区从隐藏反斜杠后的 ASCII 标点开始时纳入该反斜杠；
  `clipboard_escape_end` 在选区结束于该标点之前时排除孤立反斜杠；
  `WysiwygLayout::cut_range` 同步把剪切删除边界调整为相同语义，避免文档残留孤立 `\`。
- 选中整行/全文仍直接返回原始字节；表格继续复制原始表格源码；只读图片/HTML/
  分隔线/代码块路径不变。
- 补全需要额外解析源文档，但只在选区边界带行内样式且未覆盖整行时触发；普通文本
  复制不会解析。本轮未把复制路径加入性能门禁，10 MB 文档的样式选区复制开销
  待当前平台 GUI 复核时记录。

审计结果：

| 元素 / 选区 | 结果 |
| --- | --- |
| ATX/Setext 标题正文、列表/引用/任务正文 | 不含块级前缀；整行选择保留前缀 |
| 粗体、斜体、删除线、行内代码、链接、自动链接 | 补全为完整且配对的结构 |
| 引用式链接、跨行强调 | 由整文档结构补全 |
| 相邻链接/粗体+代码/删除线+粗体/嵌套强调 | 只取当前结构，不借用邻居标记 |
| 转义标点（`\*`、`\[` 等） | 从转义标点开始复制时保留隐藏反斜杠 |
| 表格单元格 | 保持原始表格源码复制路径 |
| 图片、HTML、分隔线、围栏/缩进代码块 | 只读原文/原文路径，不增加标记 |
| 脚注引用、硬换行、front matter | 精确选区字节，未发现额外标记 |

自动化覆盖：

- `core::markdown::tests::inline_construct_ranges_only_return_selected_or_crossing_constructs`
  （相邻粗体/代码只返回当前结构、引用式链接返回完整范围）；
- `markdown_text_for_range_does_not_borrow_adjacent_inline_markers`
  （相邻链接、粗体/代码、删除线/粗体）；
- `markdown_text_for_range_completes_nested_and_multiline_runs`
  （嵌套强调、`*a***b**`、跨行强调与部分选择）；
- `markdown_text_for_range_resolves_references_and_escaped_punctuation`
  （引用式链接、转义反斜杠、自动链接）；
- `cut_range_removes_the_hidden_escape_backslash`（剪切删除范围与复制一致，
  含选区结束在转义标点之前的情况）；
- 第 28 节已有块级前缀测试与 bridge 选区测试继续覆盖标题/列表/引用/任务正文。

质量门禁：`cargo fmt --all -- --check`、`cargo clippy --all-targets
--all-features -- -D warnings`、`cargo test --all-targets`、`cargo build --release`
通过。当前平台 GUI 手工复核仍待项目所有者（重点：`# title` 选中 `title`、
相邻粗体/代码复制、转义标点复制与剪切）。

本节不改变 W1 已完成状态。

## 30. 2026-11-18 front matter 边界修复（列 0 围栏 / 块标量 / 大纲统计）

复现（W1 follow-up 审计，release 版 `cargo run --release --` 临时样例）：

1. YAML 注释 `# comment` 被 Markdown 解析为 H1，出现在大纲；
2. 闭合围栏 `---` 紧跟 YAML 最后一行时形成 Setext H2，大纲出现
   `title: Demo` 一类元数据标题；
3. 字数/阅读时间包含 YAML（8 词 vs 正文 2 词），`preview_text` 也带元数据；
4. YAML 块标量（`desc: |`）中的缩进 `  ---` 被当成闭合围栏，之后的
   `  line2` 与真正的闭合 `---` 组成可编辑的 Setext 标题，元数据中段变成正文；
5. 首行缩进的 `  ---` 也被当成 front matter，整块变只读；
6. YAML 的 `- item` 继承 Markdown 列表缩进（`content_x` 48 而非 18），
   YAML 块标量里的 `| x | y |` + `| - | - |` 被渲染成表格网格；
7. 只读占位的错误文案只提“表格、图片或 HTML”，未覆盖 front matter/引用定义。

根因：

- `core::wysiwyg` 自带一份 `front_matter_range`，用 `trim()` 判断首尾围栏，
  因此接受缩进围栏、拒绝 `...` 的真实列位语义；该识别只作用于布局层；
- `core::analysis` 只吃 `MarkdownDoc`，没有元数据概念，大纲/字数按解析器
  的普通段落/标题统计；
- 布局层虽然把行 kind 强制成 `RawHtml`，但仍沿用解析器的列表/引用/表格
  上下文，出现缩进和网格。

修复：

- 新增 `core::markdown::front_matter_range`（`src/core/markdown/front_matter.rs`）
  作为唯一实现：首行与闭合围栏都必须在列 0（允许行尾空格/Tab），接受
  `---`/`...` 闭合；未闭合块返回 `None`，按普通 Markdown 渲染；
- `MarkdownDoc` 在 `parse()` 时记录该范围，暴露 `front_matter()` 与
  `body_start()`，避免 Wysiwyg/分析两处重复扫描；
- `WysiwygLayout::from_parts` 使用文档记录的 range：元数据行保持
  `RawHtml` 只读原文，`quote_depth`/`list_depth` 归零（不继承缩进、不画竖线），
  不挂载表格网格；
- `analysis::outline` 与 `analysis::preview_text`/`stats` 跳过
  `block.range().start < body_start` 的块；
- 只读占位文案统一为 `app::editor_controller::READONLY_BLOCK_ERROR`
  （controller 两处、`ui_bridge` 三处），内容补充 front matter/引用定义；
- 新增 `fixtures/markdown/front-matter.md` 与夹具索引说明。

行为表格（修复后实测）：

| 输入 | front matter | 行 kind | 大纲 | 字数 |
| --- | --- | --- | --- | --- |
| `--- title/tags/- 项 ---` + `# Heading` | `Some(0..37)` | 元数据全部 `raw-html`，`content_x=18`、`list/quote=0` | 仅 `Heading` | 2（只算正文） |
| YAML 内 `# not a heading` + 正文 `# Real` | 有 | 元数据 `raw-html` | 仅 `Real` | 2 |
| 块标量内缩进 `---` | 有，闭合到列 0 围栏 | 全部 `raw-html` | 空 | 1（仅 body） |
| YAML 内表格样内容 | 有 | 无 `table`、无缩进 | 空 | 1 |
| 未闭合 `---` | 无 | 首行 `rule`、其余 `paragraph`，可编辑 | 按普通 Markdown | 3 |
| 缩进开头 `  ---` | 无 | 普通 Markdown（rule/Setext） | 按普通 Markdown | 3 |

自动化覆盖：

- `core::markdown::front_matter::tests`（4 项：列 0/行尾空格/`...`、未闭合与
  缩进围栏、块标量、`parse()` 记录）；
- `core::analysis::tests::front_matter_is_not_prose_or_outline`、
  `closing_fence_setext_candidate_stays_metadata`；
- `core::wysiwyg::tests::front_matter_rows_stay_literal_without_indent_or_tables`、
  `block_scalar_dashes_keep_the_whole_front_matter_readonly`、
  `unterminated_or_indented_fences_are_not_front_matter`；
- `tests/wysiwyg_editing.rs::front_matter_and_reference_definitions_are_visible_readonly_placeholders`
  （原有）、`front_matter_detection_requires_column_zero_fences`、
  `front_matter_rows_keep_column_zero_indent_and_no_table_grid`、
  `front_matter_is_excluded_from_outline_and_word_count`、
  `front_matter_fixture_stays_metadata`（读取提交的夹具）。

质量门禁（Windows 11 x64，debug 测试 + release 构建）：

- `cargo fmt --all -- --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets` 通过（40 个测试二进制/全部用例 0 失败）；
- `cargo build --release` 通过。

手工复核（待项目所有者）：

```bash
cargo run --release -- fixtures/markdown/front-matter.md
```

预期：整块 YAML 为琥珀色只读占位、首行右侧“只读占位 · 切到 Source 编辑”；
`  - markdown` 等行不再额外缩进；块标量里的 `  ---` 与表格样内容保持原文；
大纲只有“正文标题”，字数不含 YAML；切到 Source 可编辑全部字节；
`[ref]:` 定义行仍为只读占位。

本节不改变 W1 已完成状态；未闭合块按普通 Markdown 渲染是本轮明确的降级行为。

## 31. 2026-11-18 front matter 折叠面板（标题 + chevron / 默认折叠）

背景：第 30 节修正了元数据识别，但长 YAML 仍以琥珀色“只读占位 + 警告竖条”
占据页面。按项目所有者 2026-11-18 的参考图（`close.png`/`open.png`）与方向，
本轮把元数据改成类似折叠面板的样式：**默认全部折叠，标题在左、chevron 在右，
整行点击展开/折叠，不提供编辑按钮**。

面板结构：

- 头部行（30 px，设计基线）：
  - 左侧标题 `Front Matter · N 行`，UI 字体 14 px、600 字重、`Theme.color.text`；
  - 右侧 chevron：折叠时 `Icons.chevron-right`，展开时 `Icons.chevron-down`，
    14 px、`text-subtle`，悬停升为 `text-muted`；
  - 整行可点击（整行悬停使用 `surface-muted` 底色），没有独立按钮命中区；
- 分割线：头部行顶部、最后可见行底部各 1 px `Theme.color.border`，左右不画边框、
  不画左侧强调条、不使用面板底色；不再是琥珀色“警告”观感；
- 正文：展开后显示 YAML 行（20 px 紧凑行高、透明背景），保留原有缩进/超长行换行；
- YAML 围栏不绘制：开头 `---` 行由标题行代表，闭合 `---` 行只保留 20 px 底部留白
  与底部分割线；围栏字节仍在布局中，复制/选区/映射不受影响；
- 默认折叠：所有 front matter（≥2 行）只显示头部行；点标题行或 chevron 展开，
  再点折叠；
- **不提供编辑按钮**：编辑统一走现有 Wysiwyg/Source 切换；W4 只读预览下仍可
  展开/折叠（纯展示）；
- 主题不新增 token（面板使用 `text`/`text-subtle`/`text-muted`/`border`/
  `surface-muted`），浅/深色 token 数量仍为 42。

折叠的字节安全约束保持不变：

- 隐藏行保留 `text`、`spans`、`source_start/end`、`visual_lines` 与只读区间，
  仅绘制高度为 0；
- `move_caret` 的水平移动在隐藏边界回退，上下移动把折叠块当作单个视觉停靠点；
- 折叠时若光标在隐藏区，先移到面板头末尾（选区随之收起）；会话恢复/撤销落在
  隐藏区时构建期把光标移到面板头并保持折叠（默认不展开）；查找命中隐藏区时先
  展开再定位；
- 折叠后重算 `content_width`，隐藏的长 YAML 行不产生横向滚动；`rewrap` 保留
  `hidden`；
- 展开状态按文档 serial 记忆，切换标签/重新打开回到默认折叠。

行为矩阵（实测）：

| 场景 | 行为 |
| --- | --- |
| 任意长度（≥2 行） | 只显示一行面板头：`Front Matter · N 行` + `>` |
| 点击头部任意位置 | 展开全部 YAML 正文与底部留白，chevron 变 `v` |
| 展开后再点头部 | 回到单行面板；若光标在隐藏区则移到面板头末尾 |
| 头部悬停 | 整行 `surface-muted`，chevron 颜色加深 |
| 光标在隐藏区（恢复/撤销） | 构建时折叠，并把光标移到面板头可见行 |
| 查找命中隐藏区 | 自动展开后选中并滚动 |
| 左右移到隐藏边界 | 光标保持原位，不进入零高度行 |
| 上下越过面板 | 折叠块作为单个视觉停靠点 |
| W4 只读预览 | 头部仍可展开/折叠；没有编辑入口 |
| 折叠 + 窗口变宽/换行 | `rewrap` 保留 `hidden`，仍为 0 高度 |
| Source 模式 | 无面板，原始 YAML 与围栏全部可编辑 |

自动化覆盖：

- `core::wysiwyg::tests::metadata_card_collapse_hides_only_painted_height`
  （核心布局构造后为展开态；折叠为单行、隐藏行 0 高度、visible/visible_end/
  collapse_end、只读区间、rewrap 保留 hidden、展开恢复）；
- `core::wysiwyg::tests::metadata_cards_collapse_by_default_even_when_short`
  （3 行块也默认折叠为单行）；
- `core::wysiwyg::tests::caret_motion_skips_collapsed_metadata_rows`
  （左右/按词越界回退、上下跳过、折叠面板按单个视觉停靠点处理）；
- `core::wysiwyg::tests::collapsing_metadata_drops_hidden_lines_from_the_content_width`
  （隐藏的长 YAML 行不再撑出横向滚动）；
- `ui_bridge::wysiwyg::tests::metadata_panel_dto_is_one_header_row_plus_zero_height_body`
  （折叠为单行、头部 30 px 高于正文、头部/闭合围栏不绘制 span、展开后正文绘制、
  隐藏行 DTO 高度 0）；
- `ui_bridge::wysiwyg::tests::metadata_panel_defaults_to_collapsed_and_keeps_the_caret_visible`
  （默认折叠、展开标记、隐藏尾光标/选区移到面板头、短块也折叠）；
- `tests/wysiwyg_editing.rs::metadata_card_is_wired_in_the_ui`
  （Slint 标题/`metadata-first`/chevron 图标/主题 token、bridge 整行点击入口与 core
  折叠 API）；
- 第 30 节的 front matter 边界测试；theme 测试仍为 42 个 token（本轮不新增）。

质量门禁（Windows 11 x64）：

- `cargo fmt --all -- --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets` 通过（lib/bin/集成测试 0 失败）；
- `cargo build --release` 通过。

手工复核（待项目所有者，重点是 0 高度行与 30 px 头部在真实 ListView 中的
滚动/点击）：

```bash
cargo run --release -- fixtures/markdown/front-matter.md
```

预期：14 行 YAML 默认显示为一行面板头：左侧 `Front Matter · 14 行`，右侧 `>`，
上下各一条浅灰分割线，无琥珀底色、无左侧色条；点击头部任意位置展开，显示 YAML
正文（`title`/`tags`/`description` 等），右侧变 `v`，底部保留一条分割线；再点
折叠。头部悬停整行浅灰、chevron 加深；面板没有编辑按钮，编辑通过 Wysiwyg/Source
切换。再检查 150%/200% 缩放、深色主题、开启自动换行、搜索
`仍在 front matter 内`（自动展开并命中）、W4 只读预览（仍可展开/折叠）。

已知限制（本轮范围）：

- 聚焦编辑（P1，光标进入即原文编辑）未实现；面板按方向不提供编辑入口；
- 折叠阈值固定为“只保留头部行”，不做每文档记忆或手工调整；
- 面板展开状态按文档 serial 保存，切换标签后回到折叠；未写入会话/恢复快照；
- 恢复/撤销的光标若落在隐藏区会移到面板头，不保留原光标位置；
- 支持按 key 过滤/类型化属性仍不在范围；YAML 语义、注释与未知键原样显示。
