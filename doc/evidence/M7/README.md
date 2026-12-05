# M7 证据：导航与写作辅助

- 状态：**已完成**（2026-11-05 项目所有者验收通过，含真实微软拼音复核）
- 实现日期：2026-11-04
- 验收日期：2026-11-05
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1
- 主要实现：
  - `src/core/analysis.rs`：大纲提取、当前章节、预览纯文本、词数/阅读时间
  - `src/core/wysiwyg.rs`：多行行内格式、行内代码反引号选择、块级格式、缩进
  - `src/app/editor_controller.rs`：`jump_to`、块级格式/缩进事务、文档分析
  - `src/ui_bridge/mod.rs`：大纲模型与 200 ms 防抖、点击跳转、块级快捷键、词数状态
  - `ui/app-window.slint`：右侧可折叠/可分级折叠大纲、块级工具栏、词数/阅读时间状态栏

运行：

```bash
cargo run --release -- fixtures/markdown/headings.md
```

## 1. 已实现范围

- 大纲：ATX/Setext 标题、去行内标记、空标题 `(无标题)`、代码块/引用块排除；
- 大纲面板：位于右侧，可折叠/拖动宽度（最小 180 px）、按标题层级折叠、独立滚动、空状态；左侧内容边缘为后续项目结构预留；
- 点击跳转不修改文本、不标脏、不产生历史；滚到底部后首次点击也能回到目标，
  下级标题保持完整可见；
- 光标移动时高亮当前章节；
- 行内格式：粗体、斜体、删除线、行内代码、链接；多行选区按非空行分别包裹；
- 结构前缀保护：格式化整行标题/列表时不会把 `## `、`- ` 包进行内标记；
- 块级格式：无序/有序/任务列表、引用、代码围栏、H1–H6；完整行、一次撤销；
- `Tab`/`Shift+Tab` 缩进/反缩进；行内代码/围栏反引号长度大于内容最大连续反引号；
- 链接 `]`/`)` 最小转义；空 URL 取消；无选区时插入并选中占位文字；
- 状态栏词数与预计阅读时间，200 ms 防抖；1 MB 文档分析 p95 约 38 ms。

## 2. 产物索引

| 产物 | 说明 |
| --- | --- |
| [`outline.png`](outline.png) | 1200×800：右侧大纲展开，当前章节高亮，状态栏词数/阅读时间 |
| [`outline-jump.png`](outline-jump.png) | 右侧点击“ATX 二级标题”：光标跳到标题，文档未标脏 |
| [`outline-fold.png`](outline-fold.png) | 折叠 H1：隐藏其下 H2–H6，当前章节回退高亮到父 H1 |
| [`outline-jump-kitchen.png`](outline-jump-kitchen.png) | 修复前的 kitchen-sink 首标题跳转记录（对比用） |
| [`outline-jump-lower.png`](outline-jump-lower.png) | 从底部点击四级标题：目标标题完整进入视口，当前章节高亮正确 |
| [`outline-jump-keyboard.png`](outline-jump-keyboard.png) | 大纲跳转后立即回车/输入：焦点已回到编辑器，按键生效 |
| [`outline-jump-first.png`](outline-jump-first.png) | 从文末点击第一个标题：H1 完整回到视口顶部 |
| [`outline-jump-six.png`](outline-jump-six.png) | 从文末点击“六级标题”：目标完整可见并保留上下文 |
| [`end-before-keys.png`](end-before-keys.png) | `Ctrl+End` 定位到文末空行（Ln 59） |
| [`end-key-up.png`](end-key-up.png) | 文末按 `↑` 后光标回到最后一段（Ln 58），方向键生效 |
| [`end-key-enter.png`](end-key-enter.png) | 文末按 `Enter` 后标题出现 `*` 标脏，回车生效 |
| [`heading-space-before.png`](heading-space-before.png) | 标题末尾输入空格前：光标位于最后一个字之后 |
| [`heading-space-after.png`](heading-space-after.png) | 标题末尾输入空格后：光标右移，空格成为可见内容 |
| [`outline-new-heading.png`](outline-new-heading.png) | 输入 `## New Heading` 后 200 ms 内新标题出现在大纲 |
| [`table-click.png`](table-click.png) | 滑到底部点击表格只读占位：不弹出错误条、内容不位移 |
| [`bold-heading.png`](bold-heading.png) | 选中中文/行内代码标题内容后 `Ctrl+B`：`## **带 强调 和 代码 的标题**`，标题结构保持 |
| [`undo.png`](undo.png) | `Ctrl+Z` 恢复加粗，状态回到“已保存” |
| [`block-list.png`](block-list.png) | `Ctrl+Shift+8` 把中文段落转为无序列表，一次事务 |
| [`block-task.png`](block-task.png) | `Ctrl+Shift+T` 转为任务列表，复选框正确 |
| [`800x600.png`](800x600.png) | 最小窗口：大纲、块级工具栏、状态栏词数仍可见 |
| [`150pct.png`](150pct.png) | `SLINT_SCALE_FACTOR=1.5`，右侧大纲/块级工具栏可用 |
| [`cjk-selection-fixed.png`](cjk-selection-fixed.png) | 中文/强调/行内代码标题整行选中，末尾高亮与光标落在最后一个字之后 |
| [`setext-underline.png`](setext-underline.png) | 选中 Setext 标题文字时显示下方 `=`/`-` 下划线；未选中时隐藏 |
| [`link-dialog.png`](link-dialog.png) | `Ctrl+K` 无选区：占位文字“链接文字”被选中 |
| [`link-insert.png`](link-insert.png) | 输入 URL 后插入链接，标题 `#` 前缀保持，文本/URL 正确 |
| [`1mb.png`](1mb.png) | 1 MB / 803,666 字符，状态栏 `167040 词 · 约 836 分钟` |
| [`performance.txt`](performance.txt) | 1 MB 大纲 + 词数分析 release 数据 |
| [`quality-gate.txt`](quality-gate.txt) | 原始 M7 的 `scripts/check.ps1` 输出 |
| [`quality-gate-final.txt`](quality-gate-final.txt) | 2026-11-05 修复后的 canonical `scripts/check.ps1` 输出（120 项 lib） |

## 3. 自动化验收

命令：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release large_file
cargo test --release --test m7_performance -- --ignored --nocapture
```

结果：

- 原始 M7 门禁：`scripts/check.ps1` 全部通过（见 [`quality-gate.txt`](quality-gate.txt)）；
- 2026-11-05 修复后复跑 canonical 门禁：fmt/clippy/test --all-targets/`cargo build
  --release`/`cargo test --release large_file` 全部通过（21 个测试套件，120 项 lib
  测试），见 [`quality-gate-final.txt`](quality-gate-final.txt)；
- 修复迭代期间使用 `target/release-gate` 的等价结果保留在
  [`quality-gate-fix.txt`](quality-gate-fix.txt)；
- 新增 `tests/m7_navigation_formatting.rs` 14 项，覆盖：
  - 大纲 ATX/Setext、空标题、重复标题、引用/代码块排除；
  - 点击跳转不标脏、不产生历史；
  - 多行行内格式一次撤销；
  - 整行标题格式不破坏 `##` 前缀；
  - 块级命令（列表/任务/引用/围栏/H1–H6）一次撤销；
  - 中文多字节行不被块级命令截断（回归测试）；
  - 中文/行内代码混合标题的选区/光标按渲染 span 取整宽度对齐（回归测试）；
  - Setext 下划线行识别与标题行选中时显示（核心测试 + 手工截图）；
  - 只读占位拒绝与 Source 允许；
  - 链接 `]`/`)` 转义、空操作不产生事务；
  - Tab/Shift+Tab、空行块命令；
  - 词数/阅读时间（CJK/Unicode/emoji）；
- 1 MB 分析（release）：

```text
m7_analysis_initial_1mb: bytes=1048658 headings=3712 words=167040 elapsed_ms=35.870
m7_analysis_1mb: samples=12 median_ms=34.526 p95_ms=37.588
```

## 4. 手工冒烟结果（Windows）

| 场景 | 结果 | 证据 |
| --- | --- | --- |
| 打开 `headings.md`，`Ctrl+Shift+O`/工具栏展开右侧大纲 | 通过 | `outline.png` |
| 点击大纲条目跳转，光标/滚动正确且不标脏 | 通过 | `outline-jump.png` |
| 滚到底部后单击第一个标题 | 通过：H1 完整回到视口顶部 | `outline-jump-first.png` |
| 从底部点击更深下级标题，目标标题完整可见 | 通过 | `outline-jump-lower.png` |
| 大纲跳转后方向键/回车/输入立即可用 | 通过 | `outline-jump-keyboard.png`、`outline-jump-six.png` |
| 输入新标题后大纲自动更新 | 通过 | `outline-new-heading.png` |
| 点击表格只读占位不滚动/不位移 | 通过 | `table-click.png` |
| 光标移动后当前章节高亮 | 通过 | `outline-jump.png` |
| 点击 `−/+` 折叠/展开标题层级 | 通过 | `outline-fold.png` |
| 中文/行内代码混合标题整行选择 | 通过 | `cjk-selection-fixed.png` |
| Setext 标题选中时显示下划线标记 | 通过 | `setext-underline.png` |
| 选中标题内容 `Ctrl+B`，标题结构保持 | 通过 | `bold-heading.png` |
| `Ctrl+Z` 一次恢复并回到“已保存” | 通过 | `undo.png` |
| `Ctrl+Shift+8`/`Ctrl+Shift+T` 中文段落列表/任务列表 | 通过 | `block-list.png`、`block-task.png` |
| 800×600 下大纲/块级工具栏/状态栏可用 | 通过 | `800x600.png` |
| 150% 缩放下关键布局可用 | 通过 | `150pct.png` |
| 标题末尾输入空格时光标右移、空格可见 | 通过 | `heading-space-before.png`、`heading-space-after.png` |
| `Ctrl+K` 无选区占位文字、URL 插入且标题前缀保持 | 通过 | `link-dialog.png`、`link-insert.png` |
| 1 MB 文档打开后词数/阅读时间显示 | 通过 | `1mb.png` |

## 5. 2026-11-05 跳转、焦点与尾随空格修复

项目所有者复核时发现三个阻塞验收的问题：

1. 点击大纲跳转标题时滚动抖动，目标标题定位不准；
2. 在 `kitchen-sink.md` 定位到最后一行后，方向键和回车均不起作用；
3. 在标题末尾输入空格时，空格已插入但光标没有右移，继续输入其他字符才能看到空格。

原因与修复：

- 原跳转重建全部行模型，并在 120 ms 后做第二次滚动；两次布局可见为抖动。
  现在只更新旧/新光标行的选择与标记，立即按目标滚动，不再延迟跳动。
- 目标滚动不再使用“平均行高 × 目标行 − 固定边距”：先按真实行高选出上下文
  锚点，再换算到 Slint `ListView` 的平均行高坐标系，避免标题与正文混排时的
  累计误差。
- `ListView` 的 `content-y` 是平均行高坐标系，而 `caret-y` 原先使用布局的绝对
  `row.top`；文档末尾两者可相差数百像素。隐藏 IME 输入被裁出编辑区后 Slint 会
  丢弃键盘焦点。现在 `caret-y` 使用同一平均行高坐标系，并把隐藏输入的位置夹在
  编辑区内，保证焦点不丢。
- 标题/段落末尾的空格曾被 Markdown 解析器标为隐藏语法标记，光标因此停在空格
  之前。现在 `style_line` 把行尾空白从隐藏标记中拆出作为正文内容，光标和选区
  几何会包含该空格；关闭 `##` 等真正的语法标记仍保持隐藏。
- 跳转到第一个标题时，`ListView` 不允许正 `content-y`，单次滚动会把前几行留在
  视口上方。现在从文末跳首标题改用 16 ms、最小 120 px 的分步滚动（长距离按剩余
  距离减半），模拟滚轮逐行回填，最终 offset 0，H1 完整可见；其他标题仍是单次
  锚点滚动。
- 新增 `WysiwygLayout::anchor_row_for_context`、行尾空格 2 项测试；lib 测试共 120。

复测（Windows 11 x64，debug 构建）：

- `Ctrl+End` → `↑`：状态从 Ln 59 到 Ln 58，方向键生效；
  `Enter` 使标题标脏，`Ctrl+Z` 恢复；见 `end-before-keys.png`、`end-key-up.png`、
  `end-key-enter.png`。
- 从文末点击第一个标题：H1 完整回到视口顶部，见 `outline-jump-first.png`。
- 从文末点击“六级标题”：目标完整可见并保留上下文，跳转后方向键/回车立即生效；
  见 `outline-jump-six.png`。
- `headings.md` 的 H1 末尾按 `End` 后输入空格：光标右移，空格可见；见
  `heading-space-before.png`、`heading-space-after.png`。
- `cargo fmt --check`、`cargo clippy -D warnings`、`cargo test --all-targets`
  通过（120 项 lib）；canonical release 构建与 `large_file` 通过，见
  `quality-gate-final.txt`。

剩余限制：

- 短距离（<1.5 屏）平滑跳转的上下文与 120 px 目标最多相差约一行；目标标题始终
  进入视口。
- 第一个标题的跳转含约 4–12 个 16 ms 分步滚动（短文档约 60–80 ms），这是为了
  让 `ListView` 正确回填到 offset 0；不是额外的延迟第二次跳动。

### 2026-12-05 回归：跳转后视口被布局恢复拉回旧章节

- W2 动态标记换行加入后，跳到标题会显示目标行标记并重新换行；`sync_caret`
  安排一次 0 ms 的旧视口恢复，定时器在目标滚动后执行，把视口拉回点击前章节。
  现象为大纲跳转位置错误（光标已到目标，可见区域仍在旧章节）。
- 大纲与标题锚点在计算目标滚动前显式接管视口并作废待执行的布局滚动恢复；
  首个标题分步回顶与 Source 模式路径不变。新增 bridge 单元测试覆盖恢复代次。
- `fmt`/`clippy`/`test --all-targets`/`build --release` 通过；GUI 手工复核待
  项目所有者，本次不新增截图。

## 6. 已知限制

- 引用块内的标题按 v0.2 规则不进入大纲；列表内标题会收录；
- 原始 HTML 块与分隔线不计入词数，图片 alt 计入；
- CJK 连续文本按字符近似计数，emoji/标点不计；
- 列表智能缩进（与父列表对齐）仍不在 v0.2 范围；
- Wysiwyg 删除线仍为灰色文本而不是贯穿线（W1 遗留）；
- 选区/光标按 Windows/Cascadia Mono 的 span 取整宽度校准；macOS/Linux 字体度量
  差异留到 M9 复核；
- 大纲折叠状态按标题源起点保存；在标题前插入/删除大段内容导致起点变化时，
  折叠状态可能重置；
- 点击表格/图片/HTML 只读占位只保留常驻只读标记，不弹出改变布局高度的错误条；
- 短距离大纲跳转的上下文可能相差 ≤1 行；目标标题始终进入视口；
- 真实微软拼音已由项目所有者于 2026-11-05 确认；三平台验证留待 M9。

## 7. 验收结论

- 2026-11-05：项目所有者确认 M7 验收通过；真实微软拼音复核通过（M7-AC11），
  标题/列表/引用/代码附近格式化与撤销时候选窗、组合输入、选区与滚动无异常。
- 自动化（120 项 lib、14 项 M7 测试）、Windows GUI 冒烟、1 MB 分析性能与
  canonical `scripts/check.ps1`（含 release build、`large_file`）通过。
- 三平台验证按 2026-11-02 范围变更留到 M9；录屏作为后续可选补充。
- M7 状态更新为“已完成”，roadmap 释放 [M8](../../milestones/M8-tabs-session.md)。
