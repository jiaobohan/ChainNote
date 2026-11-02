# ADR-0001：源码编辑器方案

| 项目 | 内容 |
| --- | --- |
| 状态 | **proposed**（待 M2 人工 IME/跨 token 选择验收后转 accepted） |
| 日期 | 2026-11-02 |
| 决策门 | G1：源码编辑器方案 |
| 关联路标 | M2、M3、M4、M6 |
| 原型 | `examples/spike_source_editor.rs`、`examples/spike_text_input_offsets.rs` |
| 证据 | `doc/evidence/M2/` |

## 1. 背景与约束

ChainNote 需要源码编辑区支持：光标/选择、中文 IME、复制/粘贴、撤销/重做、滚动、
10,000 行 / 1 MB 文档，并在 M3 状态栏显示 `Ln/Col`、选区字符数。项目约束：

- Slint 锁定 1.18.1，不假设未来版本 API；
- v0.1 不要求源码语法高亮，但 M6 需要知道高亮是否可行；
- 不嵌入 WebView，不引入第三方编辑器控件；
- 开发期只在 Windows 11 上做 UI/IME 验收，macOS/Linux 差异留到 M9。

## 2. 候选方案

| 方案 | 描述 | 结论 |
| --- | --- | --- |
| A. 原生 `TextEdit` | 直接用 Slint 多行编辑控件 | 编辑能力成熟，但**不暴露光标/选择偏移**，M3 状态栏无法实现；无行内着色 |
| A'. `TextInput` + 自绘滚动容器 | 用原生 `TextInput` 保留编辑/IME/撤销，自己处理滚动与状态读取 | **推荐**：可读取 UTF-8 字节偏移；工作量小于完整自绘 |
| B. `TextEdit` + 着色覆盖层 | 透明文本 + 自定义着色层对齐 | 需要像素级同步字体/换行/滚动；本次未取得可行证据，拒绝 |
| C. 完整自定义编辑器 | 自绘文本、光标、选择、滚动 | IME、选择、可访问性成本高；无必要，拒绝 |
| D. 第三方编辑器 | Scintilla 等 | 与 Slint 集成复杂，违背依赖最小化；拒绝 |

## 3. 原型实测

### 3.1 环境与运行方式

- Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD；
- rustc/cargo 1.99.1，Slint 1.18.1；
- 命令：`cargo run --example spike_source_editor`、`cargo run --release --example spike_source_editor`；
- 偏移探针：`cargo run --release --example spike_text_input_offsets`。

### 3.2 功能矩阵

| 能力 | `TextEdit` | `TextInput`（A'） | `StyledText` |
| --- | --- | --- | --- |
| 文本编辑 / 选择 / 剪贴板 | 支持 | 支持 | 只读 |
| 中文 IME | 原生（本次未人工验收） | 原生（本次未人工验收） | 不适用 |
| 原生撤销/重做 | 支持 | 支持 | 不适用 |
| 读取光标字节偏移 | **不支持** | **支持**（内部属性） | 不适用 |
| 读取选区字节偏移 | **不支持** | **支持**（内部属性） | 不适用 |
| 写入选区 | 支持 `set-selection-offsets` | 支持 `set-selection-offsets` | 不适用 |
| 拦截 `Primary+Z/Y` | 支持（`key-pressed` 返回 `accept`） | 支持 | 不适用 |
| 行内 token 着色 | **不支持** | **不支持** | 支持 5 色演示 |
| 大文本滚动 | 支持（内部 ScrollView） | 需自绘滚动跟随 | 不适用 |

关键限制：

- `TextEdit` 只有写接口，没有 `cursor-position-byte-offset` /
  `anchor-position-byte-offset` 的读取入口；`cursor-position-changed` 也没有转发给用户。
  因此只靠 `TextEdit` 无法实现 M3 的 `Ln/Col` 与选区字符数。
- `TextInput` 的 `cursor-position-byte-offset` / `anchor-position-byte-offset` 在 Slint
  1.18.1 中标记为“internal, undocumented, only exposed for tests”，但可编译、可运行；
  探针在 `Ctrl+End` 后得到 `cursor=35, anchor=35`，与样例 35 字节完全一致。
- 这是**未承诺 API**，升级 Slint 时必须回归验证；这是 A' 的主要风险。

### 3.3 性能与内存（release，Windows 11）

源码样例：10,000 行 / 757,780 字符 / 1,077,780 字节。

| 指标 | debug | release |
| --- | --- | --- |
| `set_text` 加载 | 20.88 ms | 0.84–1.14 ms |
| 单字符编辑回调 | — | 5–13 µs |
| 进程内存（启动 8 s 后） | 159.5 MB（16 s 后 209.2 MB） | 201.2 MB |
| CPU（前 8 s / 后 4 s） | 7.89 s / 0.95 s（后 8 s） | 0.66 s / 0 s |

说明：

- debug 下首次布局 CPU 很高，说明大文本布局对构建类型敏感；性能结论以 release 为准。
- 内存包含 Slint 运行时、字体缓存和编辑控件；10,000 行文本本身只占约 1 MB。
- 输入延迟目前只测到“按键 → `edited` 回调”，没有测到屏幕更新；真实延迟需人工观察/录屏。

### 3.4 交互验证（release，自动化按键）

| 场景 | 结果 | 证据 |
| --- | --- | --- |
| 输入 `abc` | 3 次 `edited`，每次 +1 字节，回调 6–13 µs | 运行日志 |
| 原生 `Ctrl+Z` | 文本 -3 字节；`key-pressed` 先观察到按键 | 运行日志 |
| 原生 `Ctrl+Y` | 文本 +3 字节 | 运行日志 |
| 勾选“consume undo”后 `Ctrl+Z/Y` | 按键被消费，文本不变 | 运行日志 |
| 粘贴 `中文😀` | +10 字节（UTF-8），回调 5 µs | 运行日志 |
| `Ctrl+A` + `Ctrl+C` | 剪贴板得到 757,780 字符 | 运行日志 |
| `Ctrl+End` 滚动到末尾 | 第 9999 行可见 | `source-editor-end.png` |

未验证（需要人工）：微软拼音候选窗定位、跨 token 拖拽选择、真实按键到屏幕延迟、
150% 缩放、macOS/Linux 差异。

### 3.5 截图

- `doc/evidence/M2/source-editor.png`：`TextEdit` 10k 行 + 右侧 5 色 `StyledText` token 演示；
- `doc/evidence/M2/source-editor-end.png`：滚动到第 9999 行；
- `doc/evidence/M2/textinput-offsets.png`：`TextInput` 字节偏移探针（光标 35 / 锚点 35）。

## 4. 决策

**M3 主编辑器采用 A'：基于原生 `TextInput` 的薄封装编辑器。**

- 保留原生编辑、选择、IME、剪贴板、撤销/重做；
- 用 `TextInput` 的内部字节偏移属性驱动 `Ln/Col` 与选区字符数；
- 自绘滚动跟随（参考 `cursor-position-changed` 的像素位置），不复制 Slint 控件源码；
- **v0.1 不做行内语法高亮**；源码区使用单一字体/颜色；
- 若后续 Slint 移除内部偏移属性，回退方案见第 7 节。

不选 `TextEdit` 作为主编辑器，因为缺少光标/选择读取能力，会直接阻塞 M3 验收。
`TextEdit` 仍可在原型/降级模式中使用。

## 5. 被拒绝方案

- **A（纯 `TextEdit`）**：编辑能力可行，但无法读取光标/选区，且无法行内着色；作为 v0.1
  主编辑器不满足 M3 状态栏要求。
- **B（透明 TextEdit + 着色层）**：没有字体度量/换行/滚动像素同步证据，风险高于收益。
- **C（完整自定义编辑器）**：IME、选择、可访问性成本高，本次时间盒内无法证明可控。
- **D（第三方编辑器）**：依赖与平台集成风险高，且不必要。

## 6. 对后续路标的影响

- **M3**：新增“编辑器薄封装 + 滚动跟随 + 偏移读取”工作，约 0.5–1 人日；`EditorController`
  可以把字节偏移直接映射到 M1 的 `LineIndex`。
- **M4**：`key-pressed` 可在 `TextInput` 之前拦截 `Primary+Z/Y`，由控制器统一历史；
  必须保证不出现原生/控制器双撤销。M2 已验证拦截与原生两种路径。
- **M6**：`TextInput` 不支持行内着色；M6 仍需自定义渲染或覆盖层。G5 仍为未决，
  v0.1 不含高亮。
- **M9**：需在三平台复测 IME、字体回退、内存与真实输入延迟。

## 7. 降级/回退

1. 若内部字节偏移在后续 Slint 版本不可用：
   - 回退到 `TextEdit`，状态栏 Ln/Col 改为“编辑后推断”并在已知限制中记录（不推荐）；
   - 或锁定 Slint 1.18.1 并在 M9 前完成自定义编辑器评估。
2. 若 A' 滚动/IME 行为不达标：优先修复滚动跟随；仍不达标时重新评估 C，而不是悄悄降级。
3. 大文本内存超标：M9 前引入虚拟化/分块或限制单文档大小，并更新产品限制。

## 8. 未解决问题

- 微软拼音组合输入时候选框是否跟随光标（需人工录屏）；
- 跨 token 拖拽选择、双击选词、三击选段（需人工）；
- 真实按键到屏幕更新延迟（本 ADR 只有 `edited` 回调耗时）；
- 150% 缩放下的字体度量与滚动跟随；
- 内部偏移属性在 Slint 升级后的稳定性。
