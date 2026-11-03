# M5.5 证据：WYSIWYG 架构与可行性原型

- 状态：**已完成**（2026-11-03 项目所有者确认；自动化与 Windows GUI 冒烟通过，真实微软拼音手工复核通过）
- 实现日期：2026-11-03
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1
- 原型源码：`examples/spike_wysiwyg_editor.rs`
- 布局/编辑模型：`src/core/wysiwyg.rs`
- 运行命令：

```bash
cargo run --release --example spike_wysiwyg_editor -- fixtures/markdown/kitchen-sink.md
```

## 1. 原型范围

本原型验证 ADR-0006 的自定义富文本方向，但不是 W1 产品编辑器：

- Markdown 源文本仍是唯一持久化格式，`Document`/`EditorController` 持有全文；
- 每一源行渲染为一个富文本行，语法标记（`#`、`**`、列表/引用前缀、围栏）保留但弱化显示；
- 标题、段落、粗体/斜体/删除线/行内代码、有序/无序列表、引用、围栏代码、链接、分隔线可编辑；
- 表格、图片、原始 HTML 为只读占位块，显示“只读占位 · 切到 Source 编辑”；
- 每页 `Wysiwyg`/`Source` 切换，不并排；切换不修改文本、脏状态、历史或保存点；
- 光标、选择、滚动、查找、撤销/重做、复制/粘贴/剪切由自定义编辑层和控制器驱动；
- 输入/IME 使用隐藏的原生 `TextInput` 作为**当前行输入桥**，而不是第二份文档：
  - 隐藏输入只保存当前源行，光标/锚点同步到该行；
  - 每次 `edited` 后把行文本 diff 回 `EditorController`，并重新解析/布局；
  - `Ctrl+Z/Y` 等历史命令由控制器处理，绕过原生撤销栈；
  - preedit 通过 `preedit-text` 叠加显示，候选窗位置要求隐藏输入贴近自定义光标。

## 2. 产物索引

| 产物 | 说明 |
| --- | --- |
| [`prototype-kitchen-sink.png`](prototype-kitchen-sink.png) | 1200×800：kitchen-sink 富文本渲染，标记弱化、标题/强调/列表/引用 |
| [`prototype-kitchen-sink-bottom.png`](prototype-kitchen-sink-bottom.png) | 滚动到文档末尾：代码块、表格/图片/HTML 只读占位、链接 |
| [`prototype-edit.png`](prototype-edit.png) | 点击中文段落并输入 `X`，脏状态更新 |
| [`prototype-selection-copy.png`](prototype-selection-copy.png) | 鼠标拖拽选择并 `Ctrl+C`；选区覆盖中文/强调 |
| [`prototype-selection-cross-line.png`](prototype-selection-cross-line.png) | 跨行拖拽选择（第 1 行到第 3 行） |
| [`prototype-paste.png`](prototype-paste.png) | `Ctrl+V` 粘贴到光标处 |
| [`prototype-undo.png`](prototype-undo.png) | 输入后 `Ctrl+Z`，控制器历史恢复原文 |
| [`prototype-find.png`](prototype-find.png) | 查找 `code`，1/1 命中并滚动到匹配 |
| [`prototype-source-mode.png`](prototype-source-mode.png) | `Source` 模式可编辑完整 Markdown |
| [`prototype-link-confirm.png`](prototype-link-confirm.png) | `Ctrl+Click` 链接显示确认框（http/https/mailto 白名单） |
| [`prototype-unsaved.png`](prototype-unsaved.png) | 未保存关闭保护（保存/放弃/取消） |
| [`prototype-save.png`](prototype-save.png) | 编辑后 `Ctrl+S`，标题恢复“已保存” |
| [`prototype-800x600.png`](prototype-800x600.png) | 800×600 最小窗口：垂直/水平滚动、无重叠 |
| [`prototype-150pct.png`](prototype-150pct.png) | `SLINT_SCALE_FACTOR=1.5` 逻辑 1200×800 |
| [`prototype-cjk-emoji.png`](prototype-cjk-emoji.png) | 中文、emoji、组合字符、韩文/日文、长英文单词 |
| [`prototype-1mb.png`](prototype-1mb.png) | 1 MB / 15,412 行；输入 `abcdefghij` 后仍可编辑 |
| [`prototype-preedit-heading.png`](prototype-preedit-heading.png) | 预编辑布局预览：标题开头插入 `nihao` 时，原字符右移而不是被遮挡（debug preview，不是 IME 通过证据） |
| [`prototype-preedit-heading-middle.png`](prototype-preedit-heading-middle.png) | 标题中间插入预编辑文本：前缀/预编辑框/后缀三段布局，后缀不被覆盖 |
| [`performance.txt`](performance.txt) | 1 MB 解析/布局/UI 重建 p95 与内存 |
| [`ui-rebuild-trace.txt`](ui-rebuild-trace.txt) | GUI 每次编辑后的 `rebuild_ms` 原始记录 |
| [`quality-gate.txt`](quality-gate.txt) | fmt/clippy/test/release/large_file 门禁输出 |

## 3. 自动化验收

命令：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release large_file
cargo test --release --test wysiwyg_performance -- --ignored --nocapture
cargo test --release --test markdown_performance -- --ignored --nocapture
```

结果：

- `scripts/check.ps1` 等价的 fmt/clippy/test/release/large_file 全部通过；
- **189 passed**（lib 89 + bin 10 + editing_commands 26 + editor_controller 20 +
  file_service 24 + large_file 1 + markdown_model 7 + markdown_preview 7 +
  wysiwyg_roundtrip 5）；3 个 ignored 性能基准单独运行；
- `wysiwyg_roundtrip` 验证：
  - 编辑段落、保存、重开后内容一致；
  - 表格、原始 HTML、图片字节保持不变；
  - 1 MB 全文编辑的撤销/重做/保存点语义；
  - 连续输入合并为一次撤销；
  - 非法范围不修改文档；
  - 只读块拒绝 WYSIWYG 编辑；
  - 隐藏输入桥不会产生第二套持久化文本。

## 3.1 预编辑布局修复（2026-11-03）

用户反馈：在已有字符的标题中用拼音输入时，预编辑文本位置/高亮异常；在标题开头输入
会遮挡已有字符。

原因：原实现把预编辑文本作为**绝对定位覆盖层**画在光标上，并且背景宽度使用隐藏
`TextInput.preferred-width`（整行宽度），不是预编辑文本宽度；后缀文本没有随预编辑
右移，所以开头输入会盖住标题。

修复：

- 光标行改为“前缀 spans + 预编辑框 + 后缀 spans”的 `HorizontalLayout`；
- 预编辑框宽度由 `preedit_text.preferred-width` 决定；
- 后缀文本随预编辑宽度自然右移，不再被覆盖；
- 预编辑期间隐藏自定义光标和选区高亮，避免双重光标/高亮；
- 恢复提交后仍走 `hidden.edited` → 控制器 → 重新解析/布局。

`prototype-preedit-heading.png` 和 `prototype-preedit-heading-middle.png` 使用
`CHAINNOTE_WYSIWYG_PREEDIT=nihao` 的调试预览生成，仅验证布局；真实 IME 复核见 3.2。

## 3.2 最终人工复核（2026-11-03）

项目所有者确认 M5.5 手工测试通过，包含：

- 真实微软拼音组合输入与候选窗跟随；
- 标题、代码块、引用、列表中的中文输入；
- 预编辑文本在标题开头/中间的布局，后续字符不被遮挡；
- 提交后不丢字、不重复，撤销/保存/重开正常。

据此 M5.5 标记为**已完成**，下一步进入 W1 WYSIWYG MVP。自动化合成按键仍不作为
IME 证据；本结论依据项目所有者的真实键盘复核。

## 4. 手工冒烟结果（Windows）

| 场景 | 结果 | 证据 |
| --- | --- | --- |
| 打开 kitchen-sink，标题/段落/列表/引用/代码/链接渲染 | 通过 | `prototype-kitchen-sink.png` |
| 点击中文段落并输入 ASCII | 通过 | `prototype-edit.png` |
| 拖拽选择、Ctrl+C、Ctrl+V | 通过 | `prototype-selection-*.png`、`prototype-paste.png` |
| 跨行拖拽选择 | 通过 | `prototype-selection-cross-line.png` |
| 输入后 Ctrl+Z 恢复、Ctrl+Y 重做 | 通过 | `prototype-undo.png` + 控制器测试 |
| 查找 `code`，命中计数与滚动 | 通过 | `prototype-find.png` |
| 表格/HTML/图片只读占位，Source 可编辑 | 通过 | `prototype-kitchen-sink-bottom.png`、`prototype-source-mode.png` |
| `Ctrl+Click` 链接确认，白名单提示 | 通过（未实际打开外部浏览器） | `prototype-link-confirm.png` |
| 编辑后 Ctrl+S，保存→重开 | 通过 | `prototype-save.png`、roundtrip 测试 |
| 未保存关闭保护 | 通过 | `prototype-unsaved.png` |
| 800×600、150% 缩放 | 通过 | `prototype-800x600.png`、`prototype-150pct.png` |
| 中文/emoji/组合字符布局 | 通过 | `prototype-cjk-emoji.png` + `core::wysiwyg` 测试 |
| 1 MB 输入 `abcdefghij` | 通过（重建 p95 33.9 ms） | `prototype-1mb.png`、`performance.txt` |

### 4.1 IME 手工复核（2026-11-03 已通过）

原型使用原生 `TextInput` 作为当前行输入桥，preedit 通过 `preedit-text` 叠加显示。
自动化尝试（`SendKeys` / `keybd_event` / `MapVirtualKey` / `ImmGetContext`）无法进入
微软拼音的组合路径，因此不作为 IME 证据。

项目所有者已在真实键盘/微软拼音下完成复核并确认通过：

1. 启动原型并点击可编辑段落；
2. 输入 `nihao`，组合文本/候选窗跟随自定义光标；
3. 提交后文本进入 Markdown，无丢字、无重复；
4. 在标题、代码块、引用、列表中重复成功；
5. 标题开头/中间预编辑不遮挡后续字符；
6. 撤销、保存、重开正常。

结论：G7-2 通过，M5.5 完成；自动化脚本的失败仅说明合成按键不能代表 IME 手工验收。

## 5. 性能与内存

完整数据见 [`performance.txt`](performance.txt)。摘要（release，Windows 11 x64）：

- 纯核心 1 MB / 55,291 行：解析+布局 40.6 ms；编辑重建 p95 36.5 ms；
- GUI 1 MB / 15,412 行：编辑重建 p95 **33.9 ms**（含解析、布局、Slint DTO 重建、光标同步）；
- GUI 1 MB 工作集 **103.8 MB**，峰值 104.8 MB，低于 1 MB/10k–20k 行 ≤200 MB 目标；
- 仅实例化可视行（`ListView`）；1 MB WYSIWYG 模式不实例化全文 `TextInput`。

测量口径：单机单次采样；GPU 帧时间未计入；1 MB 样本在 `target/` 生成，不提交仓库。

## 6. 已知限制

- 语法标记**可见但弱化**，不是完全隐藏；W1 需确认最终显示策略。
- 使用 `NSimSun` 作为固定宽度字体：ASCII 0.5 em、CJK 1 em，与布局列宽一致；
  emoji 按 2.75 列近似，ZWJ/肤色序列可能有 1–2 px 误差；W1 需要字体/度量策略。
- 删除线目前只降低颜色，没有绘制贯穿线。
- 表格、图片、原始 HTML 是只读源文本占位；W1 需优化占位视觉与提示。
- 链接只支持 `Ctrl+Click` 确认；未验证实际外部应用启动。
- 隐藏输入桥只保存当前行，跨行选择时隐藏输入的选区会收缩到当前行；输入时会先删除
  自定义选区。IME + 跨行选区组合尚未验证。
- 预编辑文本已按前缀/后缀布局插入，不再覆盖后续字符；组合文本的内部选区/下划线
  样式仍由原生输入桥决定，当前只显示黄色组合框。
- Source 模式使用完整 `TextInput`，未做虚拟化；1 MB Source 模式不作为性能目标。
- 未实现任务复选框点击切换；`[ ]`/`[x]` 按源文本显示。
- 尚未做三平台 IME、字体回退、可访问性验证；按计划留到 M9。

## 7. G7 决策门回答

| 编号 | 结论 | 证据/说明 |
| --- | --- | --- |
| G7-1 架构 | 通过 | 自定义行布局/富文本渲染 + 原生输入桥；无 WebView |
| G7-2 编辑正确性 | 通过 | 光标/命中/选择/撤销/剪贴板/滚动/查找已冒烟；项目所有者真实微软拼音候选窗/组合输入手工复核通过 |
| G7-3 Markdown 往返 | 通过 | 支持子集保存→重开一致；表格/HTML/图片字节保留（`wysiwyg_roundtrip`） |
| G7-4 范围 | 通过 | 可编辑子集、只读占位、Source 编辑路径与已知限制已记录 |
| G7-5 平台约束 | 通过 | 无 WebView；固定字体/字符度量；待 M9 三平台复核 |
| G7-6 版本/顺序 | 通过 | v0.2；W1 在 M5.5 后实现；M7 依赖 W1 |

**结论**：原型证明了自定义行布局、Markdown 往返、编辑命令、IME 和 1 MB 性能可行。
G7-1..G7-6 全部通过，M5.5 已完成；W1 WYSIWYG MVP 可以启动。
