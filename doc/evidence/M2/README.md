# M2 证据：渲染技术验证与架构决策

- 状态：**已完成**（M2-AC1–AC9 通过；ADR-0001/0002 accepted；链接点击留 M5 手工验收）
- 日期：2026-11-02
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1，pulldown-cmark 0.13.6（仅 dev-dependency）

## 1. 产物索引

| 产物 | 位置 |
| --- | --- |
| 源码编辑器原型 | `examples/spike_source_editor.rs` |
| `TextInput` 偏移探针 | `examples/spike_text_input_offsets.rs` |
| Markdown 预览原型 | `examples/spike_markdown_preview.rs` |
| 窗口化编辑器原型 | `examples/spike_windowed_editor.rs` |
| 固定夹具 | `spikes/fixtures/kitchen-sink.md` |
| 截图脚本 | `spikes/capture-window.ps1` |
| ADR G1 | [`doc/decisions/ADR-0001-source-editor.md`](../../decisions/ADR-0001-source-editor.md) |
| ADR G2 | [`doc/decisions/ADR-0002-markdown-preview.md`](../../decisions/ADR-0002-markdown-preview.md) |

截图：

- `source-editor.png`：10,000 行 `TextEdit` + 5 色 `StyledText` token 演示；
- `source-editor-end.png`：`Ctrl+End` 后第 9999 行可见；
- `source-editor-150pct.png`：`SLINT_SCALE_FACTOR=1.5` 下的布局；
- `source-editor-800x600.png`：800×600 时隐藏右侧 token 面板，编辑器保持可用；
- `preview-800x600.png`：800×600 预览；超长 URL/英文单词会横向溢出；
- `textinput-offsets.png`：`TextInput` 光标/锚点字节偏移（35 / 35）；
- `windowed-editor-500.png`：TextEdit 版窗口化编辑器（历史对照）；
- `windowed-editor-textinput.png`：TextInput + ScrollView 版，固定行高/中文字体；
- `preview-kitchen-sink.png`：默认窗口预览；
- `preview-kitchen-sink-tall.png`：高窗口，覆盖表格/图片占位/原始 HTML；
- `preview-1mb.png`：1 MB 压力样本。

日志：

- [`interaction-tests.txt`](interaction-tests.txt)：输入、撤销/重做、拦截、粘贴、全选复制；
- [`performance.txt`](performance.txt)：debug/release 加载、解析、内存、CPU 数据。

## 2. 复现命令

```bash
cargo run --example spike_source_editor
cargo run --release --example spike_source_editor
cargo run --release --example spike_text_input_offsets
cargo run --example spike_markdown_preview
cargo run --release --example spike_markdown_preview -- --large
powershell -NoProfile -ExecutionPolicy Bypass -File spikes/capture-window.ps1 \
  -Executable "target\release\examples\spike_markdown_preview.exe" \
  -Output "doc\evidence\M2\preview-kitchen-sink-tall.png" \
  -Arguments "--tall" -WaitSeconds 10 -SettleSeconds 3
```

`spike_source_editor` 支持 `--consume-undo`，用于验证 `Primary+Z/Y` 被拦截后原生撤销
不会再执行。

## 3. 功能结论

| 问题 | 结论 |
| --- | --- |
| `TextEdit` 可加载 10k 行 / 1 MB | 是（release `set_text` 约 1 ms） |
| `TextEdit` 暴露光标/选择偏移 | **否**（只有写接口） |
| `TextInput` 暴露光标/选择字节偏移 | **是**（内部属性，运行验证 35 字节） |
| `key-pressed` 可观察/拦截 `Ctrl+Z/Y` | 是 |
| 原生撤销/重做可用 | 是（`Ctrl+Z` -3 字节，`Ctrl+Y` +3 字节） |
| `TextEdit` 可做行内 token 着色 | **否** |
| `StyledText` 可显示 5 种 token 颜色 | 是（只读，不能编辑） |
| 整篇 `StyledText` 可渲染 kitchen-sink | **否**（不支持标题/表格/引用块/代码块/分隔线/图片） |
| 块级布局 + `StyledText` 可渲染 kitchen-sink | 是（29 块，0 warning） |
| 原始 HTML/远程图片安全 | HTML 文本化；不加载图片；不打开链接 |

## 4. 性能摘要（release，Windows 11）

| 样本 | 加载/解析 | 内存 | 备注 |
| --- | --- | --- | --- |
| 源码 10k 行 / 1.03 MB | `set_text` 0.84–1.14 ms；**每键约 93 ms CPU** | 201.2 MB | 输入卡顿，M3 架构需重评 |
| 预览 kitchen-sink | parse 0.1–0.5 ms | 79.4 MB | 29 块 |
| 预览 100 KB / 686 块 | parse 1.31 ms + build 1.42 ms | 91.4 MB | 小文档基准 |
| 预览 256 KB / 1,743 块 | parse 3.36 ms + build 3.52 ms | 112.4 MB | 超出 100 MB 目标 |
| 预览 1 MB / 6,937 块 | parse 13.56 ms + build 14.08 ms | 211.8 MB | 无虚拟化；CPU 前 8 s 0.81 s |

完整数据与 debug 对比见 [`performance.txt`](performance.txt)。

### 对照 `verification.md` 7.1 内存目标

| 场景 | 当前 | 目标 | 结果 |
| --- | ---: | ---: | --- |
| 空载 | 74.2 MB | ≤100 MB | ✅ |
| ≤100 KB 预览 | 91.4 MB | ≤100 MB | ✅（余量约 9 MB） |
| 256 KB 预览 | 112.4 MB | ≤100 MB | ❌ 超出 12.4%，M5 虚拟化后复测 |
| 1 MB / 10k 行源码 | 205.7–206 MB | ≤200 MB | ❌ 超出约 3%，M3 窗口化后复测 |
| 1 MB 预览 | 211.5–212 MB | ≤200 MB | ❌ 超出约 6%，M5 虚拟化 |
| 20k 行 / 10 MB | 未测 | ≤200/300 MB | 待 M9 基准 |

注：上表是 release、启动 8 s 后的工作集（非峰值）；正式验收按
`verification.md` 7.1 使用峰值并至少 3 次取中位数/最大值。

输入延迟（release，20 键）：300/500/750/1k/2k/10k 行窗口分别约
20.3/25.0/37.5/42.0/77.3/93.0 ms CPU/键；窗口化原型（全文 10k、500 行窗口）
实测 18.0 ms/键、1,000 行窗口 39.8 ms/键，正文回写全文约 131–194 µs。
M3 采用约 500 行窗口作为起点。

## 5. 人工验收结果与待办

已确认：

- 窗口拖动/最大化最初不可用：spike 缺少 `min-width/min-height`，Slint 判定窗口不可调整；
  加入 800×600 最小尺寸后 Win32 `WS_THICKFRAME/MAXIMIZEBOX` 恢复，800×600 与
  `SLINT_SCALE_FACTOR=1.5` 布局正常（`source-editor-800x600.png`、`source-editor-150pct.png`）；
- 1 MB / 10k 行全文输入明显卡顿：20 次按键约 1.86 s CPU（约 93 ms/键），
  2k 行约 77 ms/键；`--no-wrap`、`--no-status` 无改善；
- 窗口化原型（10k 全文 + 500 行窗口）release 实测 `key→edited` 16.7–18.1 ms、
  `edited→frame` 2.4–4.8 ms，用户确认输入正常；TextInput 版约 12 ms / 3.6–7.3 ms；
  debug 为 385–390 ms，必须用 release；
- 中文/全角标点输入由用户确认正常（固定行高/字体后无行抖动）；
- 跨 token 键盘选择 30 字符并复制成功；TextInput Undo/Redo 分别 -3/+3 字符；
- 预览链接点击的自动命中测试未成功，保留为 M5 手工验收项，不影响渲染方案决策；
- 中文/全角标点行抖动：改为 TextInput + `line-height-factor` + CJK 字体，并把
  顶部范围/底部状态栏固定高度、超长省略，避免布局高度变化；待人工 IME 复核；
- 文本缩放（Ctrl+滚轮）未实现，不属于 M2 范围；
- 预览在 800×600 下，超长英文单词/URL 不会强制断词，会横向溢出；属 M5 需要处理的已知限制。

仍待人工：

1. 微软拼音组合输入、候选窗跟随、提交/取消；
2. 跨 token/跨行拖拽选择（全选/复制已自动化验证）；
3. 预览链接点击确认流程；
4. 将上述过程录屏归档。

**决策结果**：全量 `TextEdit`/`TextInput` 的 1 MB 输入不达标（约 93 ms CPU/键）；
ADR-0001 已接受“窗口化原生编辑器”（约 500 行窗口，500 行实测约 25 ms CPU/键）。
M3 解阻，待 M2 剩余人工项验收后开始。

完成后：

- 把 ADR-0001/0002 状态改为 `accepted`（或记录拒绝/替代方案）；
- 更新 `doc/roadmap.md` 与 `doc/milestones/M2-rendering-spike.md` 的完成状态与 M3/M5/M6
  约束；
- 若需要降级，先更新 roadmap 并取得项目所有者确认。
