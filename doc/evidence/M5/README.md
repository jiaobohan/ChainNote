# M5 证据：Markdown 解析与实时预览

> **2026-11-07 更新**：M5 分栏预览面板已移除；本文件的门禁/测试计数和截图保留为
> 历史证据。`core::markdown` 解析模型继续用于 WYSIWYG/统计；`tests/markdown_preview.rs`
> 的链接确认测试已迁移到 `tests/link_confirmation.rs`。


- 状态：**已完成（2026-11-02 项目所有者验收）**
- 实现日期：2026-11-02
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1，`pulldown-cmark 0.13.6`
- 质量门禁：`scripts/check.ps1` 全部通过，见 [`quality-gate.txt`](quality-gate.txt)
- 自动化测试：lib 81 + bin 10 + editing_commands 26 + editor_controller 20 +
  file_service 24 + large_file 1 + markdown_model 7 + markdown_preview 7 =
  **176 passed**；`search_performance` 与 `markdown_performance` 各 1 个 ignored
  基准单独运行

## 0. 最终复核记录（2026-11-02）

项目所有者完成 M5 最终人工复核，确认：

- kitchen-sink 支持矩阵、800×600、150%、分栏拖动与隐藏/显示正常；
- 预览滚动/虚拟化、1 MB 预览和 1 MB 内存目标通过；
- `Ctrl+C/V`、`Ctrl+Insert`/`Shift+Insert`、焦点恢复与粘贴后预览更新正常；
- 单换行显示为可见换行，双换行分段；
- 独立 `[]`/`[x]` 保持普通文本，只有 `- [ ]`/`- [x]` 显示复选框；
- 链接确认/取消流程正常，危险协议不打开；
- 已知限制（裸 URL、图片、HTML、标题行内样式、行高估算等）接受。

## 1. 产物索引

| 产物 | 说明 |
| --- | --- |
| [`preview-kitchen-sink.png`](preview-kitchen-sink.png) | `kitchen-sink.md`：标题、段落、强调、列表、引用、代码、表格、图片占位 |
| [`preview-headings.png`](preview-headings.png) | ATX/Setext 标题层级；标题中的链接 |
| [`preview-tables.png`](preview-tables.png) | 表格对齐、宽表固定列宽与横向滚动条 |
| [`preview-tables-800x600.png`](preview-tables-800x600.png) | 800×600 下表格横向滚动与单元格换行 |
| [`preview-code.png`](preview-code.png) | 围栏/缩进代码块、语言标签、长行水平滚动 |
| [`preview-cjk.png`](preview-cjk.png) | 中文断行、emoji、组合字符、全角标点 |
| [`preview-html.png`](preview-html.png) | 原始 HTML 只显示为文本（黄色块/行内文本） |
| [`preview-images.png`](preview-images.png) | 行内图片显示 `[图片: alt]`；独立远程图片只显示占位 |
| [`preview-links.png`](preview-links.png) | http/https/mailto 链接；javascript/file/data/相对链接不生成链接 |
| [`link-confirm.png`](link-confirm.png) | 点击链接后的确认对话框（显示 URL；取消/打开） |
| [`preview-live-update.png`](preview-live-update.png) | 在源码区输入后，预览在防抖后更新 |
| [`preview-softbreak.png`](preview-softbreak.png) | 单换行（软换行）在预览中显示为可见换行 |
| [`preview-task-empty.png`](preview-task-empty.png) | 只有任务标记、没有文字的列表项也显示复选框 |
| [`preview-brackets-literal.png`](preview-brackets-literal.png) | 独立 `[]`/`[x]` 保持普通文本；`- [ ]` 才显示复选框 |
| [`clipboard-copy.png`](clipboard-copy.png) | 启动后不点击编辑区，`Ctrl+A/C` 可复制当前窗口 |
| [`clipboard-paste.png`](clipboard-paste.png) | 启动后不点击编辑区，`Ctrl+V` 粘贴到编辑器并更新预览 |
| [`insert-copy.png`](insert-copy.png) | `Ctrl+Insert` 复制当前窗口（与 `Ctrl+C` 等价） |
| [`insert-paste.png`](insert-paste.png) | `Shift+Insert` 粘贴并更新预览（与 `Ctrl+V` 等价） |
| [`preview-split-drag.png`](preview-split-drag.png) | 拖动分隔条：编辑区缩到约 430 px，预览变宽并重新排版 |
| [`preview-hidden.png`](preview-hidden.png) | `Primary+Shift+V` 隐藏预览，编辑区占满窗口 |
| [`preview-800x600.png`](preview-800x600.png) | 800×600 最小窗口：换行行高正确，无重叠 |
| [`preview-find-800x600.png`](preview-find-800x600.png) | 窄窗口打开查找时自动隐藏预览，查找栏完整可用 |
| [`preview-search-restore-800.png`](preview-search-restore-800.png) | 关闭查找后自动恢复预览 |
| [`preview-find-1200.png`](preview-find-1200.png) | 1200 宽窗口下查找栏与预览同时可用 |
| [`preview-150pct.png`](preview-150pct.png) | `SLINT_SCALE_FACTOR=1.5`（1816×1239 物理像素） |
| [`preview-1mb.png`](preview-1mb.png) | 1 MB / 29,655 块：窗口化源码 + 虚拟化预览 |
| [`performance.txt`](performance.txt) | 1 MB 解析耗时、预览内存与块数 |
| [`quality-gate.txt`](quality-gate.txt) | fmt/clippy/test/release/large_file 门禁输出 |

快照位于 `tests/snapshots/markdown_model__*.snap`，每个夹具一份稳定模型快照。

## 2. 自动化验收

`tests/markdown_model.rs`：

- 10 个夹具的稳定模型快照；
- 块/行内 range 全部位于 UTF-8 字符边界；
- 链接协议白名单（拒绝 javascript/file/data/相对链接）；
- HTML 夹具只产生文本/`RawHtml`，不执行标签；
- `styled_markdown` 重建结果可被 Slint `StyledText::from_markdown` 解析。

`tests/markdown_preview.rs`（控制器）：

- 预览按 revision 缓存，内容不变不重建；
- 刷新预览不修改文档 revision、脏状态、光标或选区；
- 新建/打开清空预览；
- 撤销/重做后刷新到对应模型；
- 安全链接进入待确认状态，确认后只能取一次；
- 危险协议被拒绝并显示错误。

`src/ui_bridge/preview_model.rs`（二进制单元测试）：

- 标题/段落/列表/任务/引用/代码/图片/原始 HTML/表格的 Slint DTO；
- 表格为单个虚拟化行，内部保留表头与单元格对齐；
- 窄宽度下段落估算行高增长（防止换行重叠）。

`tests/markdown_performance.rs`：

- 1 MB、29,655 块解析 **23.247 ms**（release），满足 <300 ms。

## 3. 手工冒烟结果

| 场景 | 结果 |
| --- | --- |
| 启动后左右 50/50 分栏，编辑区与预览独立滚动 | 通过（`preview-kitchen-sink.png`） |
| 拖动分隔条，两侧最小 320 px，预览重新排版 | 通过（`preview-split-drag.png`） |
| 工具栏/`Primary+Shift+V` 隐藏与显示预览 | 通过（`preview-hidden.png`） |
| 800×600 下标题/中文/引用换行不重叠 | 通过（`preview-800x600.png`） |
| 800×600 下查找栏自动隐藏预览，Esc 后恢复 | 通过（`preview-find-800x600.png` / `preview-search-restore-800.png`） |
| 150% 缩放下布局与字体回退 | 通过（`preview-150pct.png`） |
| 输入 `# 新标题`、`**粗体**`、列表后预览更新 | 通过（`preview-live-update.png`） |
| 单换行后预览换行，双换行才分段 | 通过（`preview-softbreak.png`） |
| 独立 `[]`/`[x]` 保持普通文本；`- [ ]` 任务列表显示复选框 | 通过（`preview-brackets-literal.png` / `preview-task-empty.png`） |
| 启动后无需点击编辑区即可复制/粘贴（`Ctrl+C/V`） | 通过（`clipboard-copy.png` / `clipboard-paste.png`） |
| Windows 风格 `Ctrl+Insert` 复制、`Shift+Insert` 粘贴 | 通过（`insert-copy.png` / `insert-paste.png`） |
| 表格对齐；宽表出现水平滚动条 | 通过（`preview-tables.png` / `preview-tables-800x600.png`） |
| 围栏/缩进代码块、语言标签、长行水平滚动 | 通过（`preview-code.png`） |
| 中文、emoji、组合字符、全角标点 | 通过（`preview-cjk.png`） |
| 原始 HTML（script/img onerror）只显示文本 | 通过（`preview-html.png`） |
| 图片不加载远程资源，显示 alt/占位 | 通过（`preview-images.png`） |
| 链接确认对话框显示 URL；取消不产生副作用 | 通过（`link-confirm.png`） |
| 1 MB 文档：源码窗口 + 预览虚拟化 | 通过（`preview-1mb.png`） |
| 查找/替换后预览更新 | 通过（控制器测试 + 编辑路径统一刷新） |

## 4. 性能与内存

release，Windows 11 x64：

```text
markdown_parse_1mb: bytes=1048850 blocks=29655 elapsed_ms=23.247

256 KB / 7,506 blocks          WS 77.0 MB   peak 78.0 MB
1 MB typical / 1,949 blocks    WS 77.0 MB   peak 78.0 MB
1 MB many blocks / 29,655      WS 76.9 MB   peak 77.9 MB
1 MB typical + typing          WS 113.7 MB  peak 113.7 MB
```

- ≤256 KB 目标 ≤100 MB：PASS；
- 1 MB 目标 ≤200 MB：PASS；
- 预览使用 `ListView` 虚拟化，只实例化可视区行；行高按当前预览宽度估算并在
  resize 时重建，避免换行后行高失真；
- 1 MB 首次解析约 23 ms，但解析与行模型构建仍在 UI 线程（M5-AC4 允许 1 MB 例外；
  M9 再评估工作线程）。

## 5. 已知限制

1. **裸 GFM URL 不自动链接**：`pulldown-cmark 0.13` 只产出 CommonMark 尖括号自动链接；
   `https://example.com/bare` 保持纯文本。矩阵中该项标注为“视解析器能力”。
2. **图片不加载**：行内图片显示 `[图片: alt]`，独立图片显示占位块；远程/本地图片均不读取。
3. **原始 HTML 一律文本化**：块级 HTML 显示在黄色框中，行内 HTML 以普通文本显示；
   不执行脚本、不加载 `img`。
4. **单换行偏离 CommonMark**：ChainNote 将软换行渲染为可见换行（更符合写作预期），
   只有双换行才分段落；这已同步到 M5 支持矩阵。
5. **标题内行内代码/强调的视觉降级**：标题用 `StyledText` + 外层粗体保留链接与字号；
   嵌套行内代码/强调在部分组合下可能只显示为普通文字（模型仍保留 runs）。
6. **表格列宽固定 140 px**：宽表可水平滚动；窄表不会拉伸到预览全宽。
7. **超长无空格英文单词/URL 可能横向溢出**：Slint 文本换行不保证任意断词；当前不伪造断行，M9 评估断词/横向滚动策略。
8. **行高为估算值**：窄窗口/特殊字体下可能留出额外空白；不会重叠。M9 评估真实测量。
9. **预览滚动位置**：模型更新后尽量恢复 `content-y`；内容剧变时仍可能被钳制。
10. **无源码/预览滚动同步**：M5 明确不做。
11. **真实系统 opener 未在自动化中调用**：控制器与注入 opener 已测试；Windows 确认框已截图，
   实际浏览器/邮件客户端打开留最终人工复核。
12. **无网络监控截图**：代码审查确认没有图片下载或网络请求；仅用户在确认框点击“打开”后
    调用 `app::platform::opener`。
13. **窄窗口查找会临时隐藏预览**：编辑区宽度 <600 px 时打开查找/替换会自动隐藏预览，避免查找栏溢出；关闭查找后恢复。
14. **三平台 UI/字体/IME** 在 M9 复核；当前证据仅 Windows。

## 6. 复现命令

```powershell
cargo run -- fixtures/markdown/kitchen-sink.md
cargo test --test markdown_model
cargo test --test markdown_preview
cargo test --release --test markdown_performance -- --ignored --nocapture
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

截图使用 `spikes/capture-window.ps1`（必要时 `spikes/click-window.ps1` 模拟点击/拖动）。
1 MB 与 256 KB 样本在系统临时目录生成，未写入仓库。
