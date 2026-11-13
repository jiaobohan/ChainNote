# ADR-0001：源码编辑器方案

| 项目 | 内容 |
| --- | --- |
| 状态 | **accepted**（2026-11-02 选定窗口化原生编辑器；M3 验证换窗/IME/选择细节） |

> **2026-11-12 更新**：Source 模式已由 [ADR-0008](ADR-0008-virtualized-source.md)
> 改为复用 Wysiwyg 的虚拟化行模型，不再使用 500 行窗口；本 ADR 保留为历史决策，
> 控制器窗口代码仅用于 headless 测试/旧会话兼容。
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
| A'. `TextInput` + 自绘滚动容器 | 用原生 `TextInput` 保留编辑/IME/撤销，自己处理滚动与状态读取 | **推荐**：可读取 UTF-8 字节偏移；风险低于完整自绘 |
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

### 3.5 人工验收补充（2026-11-02）

- 窗口拖动/最大化最初不可用：spike 未设置 `min-width/min-height`，Slint 将窗口判定为
  不可调整；补最小尺寸后 `WS_THICKFRAME/MAXIMIZEBOX` 恢复，800×600 与 150% DPI 均正常。
  这说明缩放问题不是文本布局，但 1 MB 输入卡顿仍独立存在。
- 1 MB / 10k 行输入明显卡顿：20 键约 1.86 s CPU（约 93 ms/键）；2k 行约 77 ms/键，
  5k/10k 都接近 UI 线程饱和。
- `--no-wrap` 与 `--no-status` 均无改善，说明瓶颈是 `TextEdit` 的全量文本布局/重排，
  不是换行或状态栏更新。
- 结论：`TextEdit`/`TextInput` 的全量布局无法满足 M3-AC11 的 1 MB 编辑体验；
  项目所有者已选定“窗口化原生编辑器”方案，见第 4 节。

### 3.6 截图

- `doc/evidence/M2/source-editor.png`：`TextEdit` 10k 行 + 右侧 5 色 `StyledText` token 演示；
- `doc/evidence/M2/source-editor-end.png`：滚动到第 9999 行；
- `doc/evidence/M2/source-editor-800x600.png`：最小尺寸下的编辑器布局；
- `doc/evidence/M2/source-editor-150pct.png`：150% DPI 布局；
- `doc/evidence/M2/textinput-offsets.png`：`TextInput` 字节偏移探针（光标 35 / 锚点 35）。

## 4. 决策

**（2026-11-02，项目所有者确认）M3 采用方案 1：窗口化原生编辑器。**

实现形态：

- `EditorController` 持有完整 `Document` 与全局 UTF-8 偏移；
- Slint 编辑区只加载光标附近约 500 行（含少量重叠行），不再把全文交给
  `TextEdit`/`TextInput`；
- 光标/滚动接近窗口边界时换窗，保持光标、选区和滚动锚点；
- 状态栏用全局偏移 + M1 `LineIndex` 计算 `Ln/Col/Sel`；
- `TextInput` 内部字节偏移作为光标来源；`TextEdit` 仅作小文档备选；
- 使用 CJK 覆盖字体与固定 `line-height-factor`，避免中文/全角标点触发行高抖动；
- v0.1 仍不做行内高亮。

窗口行数的依据（release，Windows 11，20 键/50 ms 间隔）：

| 窗口行数 | CPU/键 |
| ---: | ---: |
| 300 | 20.3 ms |
| 500 | 25.0 ms |
| 750 | 37.5 ms |
| 1,000 | 42.0 ms |
| 2,000 | 77.3 ms |
| 10,000 | 93.0 ms |

500 行作为默认起点；`examples/spike_windowed_editor.rs`（全文 10k 行、500 行窗口）
release 实测 `key→edited` 16.7–18.1 ms、`edited→frame` 2.4–4.8 ms、回写全文约 131–194 µs
（2026-11-02 用户确认输入正常）；TextInput + 固定行高版本约 12 ms / 3.6–7.3 ms；
debug 下 `key→edited` 约 385–390 ms（约 0.5 s），因此所有验收必须使用 release。
1k 行窗口 release 约 40 ms CPU/键。
M3 根据输入 p95、内存和滚动体验调整，但不得回到全文加载。

### 4.1 M3 必须验证

- 换窗时无丢字、无重复、光标/滚动不跳；
- 跨窗选择、复制/粘贴、跨窗撤销的边界行为；若无法支持，必须明确限制并在 UI 提示；
- 中文 IME 组合输入在窗口边界/换窗时的行为；中文/全角标点不得引起行高抖动；
- 500 行窗口下 1 MB 文档输入 p95 <100 ms，内存峰值 ≤200 MB；
- 换窗边界计算、偏移映射、越界 clamp 的控制器测试。

### 4.2 不选方案 2/3 的理由

- 方案 2（规模上限）会改变 v0.1 的 1 MB 编辑承诺，项目所有者已拒绝；
- 方案 3（双路径）增加两套编辑器与测试成本，暂无必要。

## 5. 被拒绝方案

- **A（纯 `TextEdit`）**：编辑能力可行，但无法读取光标/选区，且无法行内着色；作为 v0.1
  主编辑器不满足 M3 状态栏要求。
- **B（透明 TextEdit + 着色层）**：没有字体度量/换行/滚动像素同步证据，风险高于收益。
- **C（完整自定义编辑器）**：IME、选择、可访问性成本高，本次原型未证明可控。
- **D（第三方编辑器）**：依赖与平台集成风险高，且不必要。

## 6. 对后续路标的影响

- **M3（解阻）**：新增窗口化编辑器（约 500 行窗口、换窗、全局偏移映射）；
  IME/选择/换窗需重新验收。
- **M4**：`key-pressed` 可在 `TextInput` 之前拦截 `Primary+Z/Y`，由控制器统一历史；
  必须保证不出现原生/控制器双撤销。M2 已验证拦截与原生两种路径。
- **M6**：`TextInput` 不支持行内着色；M6 仍需自定义渲染或覆盖层。G5 仍为未决，
  v0.1 不含高亮。
- **M9**：需在三平台复测 IME、字体回退、内存与真实输入延迟。

### 6.1 M4 撤销/重做接管记录（2026-11-02）

- `ui/app-window.slint` 在 `TextInput.key-pressed` 中优先调用 `root.shortcut(...)`，命中
  `Primary+Z`、`Primary+Shift+Z`、`Primary+Y` 时返回 `accept`，原生控件不会执行自己的
  撤销/重做；文档文本只由 `EditorController` + `core::history::EditHistory` 变化。
- 查找/替换输入框使用 `LineEdit`（原生行内撤销），其 `Primary+Z` 不转发给控制器；
  焦点在输入框时撤销的是查询文本，焦点回到编辑器后撤销的是文档。该差异在 M4 验收
  记录中明确为“可解释的单历史边界”，不存在两套文档历史。
- M4 手工验证：输入 `abc` 后 `Primary+Z` 一次清空、`Primary+Y` 恢复；替换后 `Esc`
  回到编辑器再 `Primary+Z` 可撤销替换，Redo 可用。
- Slint 1.18.1 的 `TextInput` 只把 `Primary+C/V/X/A` 映射为 `StandardShortcut`，不识别
  `Ctrl+Insert`/`Shift+Insert`。M5 在 `TextInput.key-pressed` 中识别 `Key.Insert`，分别
  调用 `TextInput.copy()`/`paste()`；复制/粘贴仍由控件处理，不新增第二套剪贴板状态。

## 7. 降级/回退

1. 若内部字节偏移在后续 Slint 版本不可用：
   - 回退到 `TextEdit`，状态栏 Ln/Col 改为“编辑后推断”并在已知限制中记录（不推荐）；
   - 或锁定 Slint 1.18.1 并在 M9 前完成自定义编辑器评估。
2. 若换窗过程中出现丢字/光标跳动：先增加重叠行和换窗测试；仍不可靠时重新评估
   自定义编辑器，不得悄悄退回全文加载。
3. 若跨窗选择无法实现：限制选择范围并在 UI 提示，或扩大活动窗口；需项目所有者确认。
4. 大文本内存超标：M9 前引入更强的分块/虚拟化或限制单文档大小，并更新产品限制。

## 8. 未解决问题

- 微软拼音组合输入时候选框是否跟随光标（需人工录屏）；
- 跨 token 拖拽选择、双击选词、三击选段（需人工）；
- 真实按键到屏幕更新延迟（本 ADR 只有 `edited` 回调耗时）；
- 150% 缩放下的字体度量与滚动跟随；
- 内部偏移属性在 Slint 升级后的稳定性；
- 跨窗选择/复制/撤销是否可做到无感（撤销已由 M4 控制器历史覆盖；
  选择/复制未列入后续路标；WYSIWYG 主目标确定后，由 [M5.5](../milestones/M5.5-wysiwyg-feasibility.md)/ADR-0006 重新定义）；
- 换窗时中文 IME 候选窗与组合输入的行为；
- 500 行窗口在 150% 缩放、不同字体/字号下的滚动锚点；
- 窗口大小/重叠行数的最终取值。
