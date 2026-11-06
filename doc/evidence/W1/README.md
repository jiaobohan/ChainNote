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
- 光标附近显示 Markdown 标记，其余标记隐藏；列表显示项目符号/序号，任务显示只读复选框；
- 表格、图片、原始 HTML 在 Wysiwyg 中只读占位，点击时提示切到 Source；Source 可完整编辑；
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
| [`task-enter.png`](task-enter.png) | 任务项末尾回车，新行生成对齐的只读复选框 |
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
- 未实现自动折行：长行按源行水平延伸，超出窗口部分在 Wysiwyg 中不可见；
  W1 只记录该限制，折行/水平滚动留到后续；
- 删除线当前只使用灰色文本，没有绘制贯穿线（Slint `Text` 无删除线属性）；
- 宽代码行可能超出视口；可切到 Source 查看/编辑；
- 代码围栏行在 Wysiwyg 中隐藏为空白行；
- 任务复选框只读，W1 不支持点击切换；
- 有序列表回车只递增当前行编号，不自动重排后续行编号；
- 空列表项回车暂不自动退出列表；
- 复制/剪切使用 Markdown 源文本（含未隐藏语法的字节），不是渲染后的纯文本；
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
