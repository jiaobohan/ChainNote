# W5 脚注、HTML 文本化与引用定义行

| 项目 | 内容 |
| --- | --- |
| 状态 | 进行中（2026-12-09 立项；W5.1–W5.5 已实现，自动化门禁通过；W5-AC10 已测，W5-AC11 双平台人工验收待做） |
| 阶段 | v1.0 |
| 依赖 | W1、W2、W3 |
| 验收方式 | `cargo fmt/clippy/test/build --release` 门禁 + 双平台人工 GUI 验收 + 性能证据 |
| 关联决策 | [ADR-0018](../decisions/ADR-0018-footnotes-and-html-as-text.md)、ADR-0006、ADR-0007 |

> **范围变更（2026-12-09）**：项目所有者要求 Wysiwyg 支持原始 HTML、引用式链接、
> 脚注定义行与脚注，并确认 HTML 按文本处理、脚注定义原地渲染且正文可编辑、
> 目标版本 v1.0。本路标是 M9 发布收尾之前的新增前置；完成后 M9 的双平台人工
> 验收与发布包必须重跑。

## 1. 目标

在 Wysiwyg 中：

- 脚注可读、可跳转，定义**原地**显示且正文可直接编辑；
- 引用式链接的定义行显示为元数据行，不再靠行首字符串启发式猜测；
- 原始 HTML 作为可编辑纯文本显示，不渲染、不执行、不加载资源。

## 2. 独立验收边界

- 只依赖 W1/W2/W3 的现有行模型、虚拟化、表格与图片路径；
- 不依赖新的渲染内核或 HTML 解析依赖；
- 可单独演示：打开含脚注、引用式链接、HTML 的文档，在 Wysiwyg 中阅读、编辑脚注
  正文、跳转、保存，字节往返一致；
- 不验收：HTML 渲染、CSS、实体解码、文末脚注区、脚注上标数字。

## 3. 范围

### 3.1 包含

- `core::markdown`：`Block::FootnoteDefinition`、`StyledRun.footnote`、
  `MarkdownDoc.reference_definitions`、脚注编号、未定义 label 回退；
- `core::wysiwyg`：`RowKind::{FootnoteDefinition, ReferenceDefinition}`、
  前缀字节范围只读、HTML 行纯文本化、`style_line` literal 分支；
- `app::editor_controller`：只读缓存按字节范围工作（`readonly_ranges`）；
- `ui_bridge` + Slint：定义行/脚注行 badge、脚注引用命中与跳转、HTML 行配色；
- 双平台人工验收与性能证据。

### 3.2 不包含

- HTML 渲染、HTML/CSS 解析依赖、实体解码、远程资源；
- GitHub 式文末脚注区、脚注上标数字 overlay；
- 引用定义行在 Wysiwyg 内编辑；
- 脚注 label 重命名联动引用；
- 多行链接定义（title 换行）的识别。

## 4. 任务拆分

| 切片 | 内容 | 粗略量级（W3 = 1） |
| --- | --- | --- |
| W5.1 | 引用定义行模型化 + `RowKind::ReferenceDefinition` + 段落续行回归 | 0.2 |
| W5.2 | 脚注解析、模型、编号回填、未定义 label 回退 | 0.3 |
| W5.3 | 脚注定义原地渲染 + 前缀只读 + 正文（含续行/嵌套块）可编辑 | 0.5 |
| W5.4 | 脚注引用命中、跳转到定义、定义行返回 | 0.2 |
| W5.5 | HTML 行纯文本化（去掉只读、行首 `<` 分类修正、与正文同背景/行高） | 0.3 |
| W5.6 | 门禁、性能、双平台人工验收与证据归档 | 0.5 |

> 进度（2026-12-09）：W5.1–W5.5 已实现；`cargo fmt`/`clippy`/`test --all-targets`/
> `build --release` 在当前开发平台通过。脚注定义正文可编辑、`[^label]:` 前缀按字节
> 范围保护，引用 `Primary+Click` 跳定义；引用定义行按链接样式显示并可编辑；HTML 已改为
> 可编辑纯文本。W5-AC10 已测：
> 1 MB 脚注/HTML 样本 rewrap p95 5.918 ms（100 samples，release，当前开发平台，
> 阈值 50 ms）。待做：W5-AC11 双平台人工 GUI/IME 验收，以及验证 `Primary+Click`
> 在真实 GUI 中的滚动定位；“定义行返回”与末项可编辑性仍为 follow-up。

### 4.1 必须同步的改动点

新增 `Block`/`RowKind` 时按此清单逐项核对，漏一处就会出现“能显示但不可编辑/
只读漏判/统计不对”：

- `core/markdown/model.rs`：`Block` 变体、`range()`、`label()`、`styled_markdown()`、
  遍历与块计数；
- `core/markdown/parse.rs`：新 tag/事件、编号回填；
- `core/analysis.rs`：字数、大纲的块遍历；
- `core/wysiwyg.rs`：`collect_block_spans`、`RowKind::{label,is_readonly}`、
  `literal_block_ranges`、`block_inline_runs`、`style_line`、`row_kind_compatible`、
  测试参考实现 `reference_style_line`；
- `app/editor_controller.rs`：`readonly_block_error()` 语义、只读缓存；
- `ui_bridge/wysiwyg.rs`：`RichRow` 展示字段、badge 文案、命中测试；
- `ui/app-window.slint`：`RichRow` 字段与绘制；
- `translations/zh_CN` + `tests/i18n_catalog.rs`；
- 文档：`user-guide.md`、`known-limitations.md`、`README.md` 3.2/3.4。

### 4.2 已知实现陷阱

| 陷阱 | 处理 |
| --- | --- |
| `RowKind::RawHtml` 的 `BlockSpan.runs = None`，去掉只读后 `style_line` 会把整行当 marker 隐藏 | 为 literal 行加 plain span 早退分支 |
| `content_block_prefix()` 把任意 `<` 行判成 HTML 块，行首 `<span>` 段落不可编辑 | 只对真实块级 HTML 起始（块级标签、注释、PI、CDATA）返回 HTML |
| `is_readonly_at`/`readonly_ranges` 当前按整行 | 增加字节范围保护，前缀之外的正文可编辑 |
| 未定义 `[^x]` 也会收到 `FootnoteReference` | 解析后回填，只对已定义 label 建引用 |
| 脚注定义在引用之后 | 编号在整棵树构建后一次回填 |
| 定义体内 `<pre>` 含空行 | 空行仍属 RawHtml 范围，不降级为 Blank |
| 脚注/HTML 出现在表格单元格 | 单元格编辑已有 full-parse 回退，补回归测试 |
| `styled_markdown()` 按 runs 重建 | 编辑范围与 marker gap 相交时只用源字节 |

## 5. 验收标准

| 编号 | 验收项 | 方式 |
| --- | --- | --- |
| W5-AC1 | 引用定义行默认折叠为 label 文本（链接样式）；光标进入时显示完整源码并可编辑；目标按现有链接规则打开 | 单元 + 手工 |
| W5-AC2 | 段落续行 `foo\n[bar]: baz` 保持可编辑；代码块/表格/引用内的 `[x]:` 不误判 | 单元 |
| W5-AC3 | `[^1]` 与 `[^1]: note` 成对解析；未定义 label 保持原文；定义在引用之后编号正确 | 单元 |
| W5-AC4 | 脚注编号按首次引用顺序，重复引用同号，未被引用的定义不编号 | 单元 |
| W5-AC5 | 脚注定义原地显示；`[^label]: ` 前缀不可落光标；正文首行/续行/嵌套列表/代码可编辑 | 单元 + 手工 |
| W5-AC6 | 脚注正文编辑走同一撤销/重做事务，保存只改正文字节 | 单元 + 手工 |
| W5-AC7 | 点击脚注引用滚动到定义，定义行可跳回；找不到定义时只提示 | 手工 |
| W5-AC8 | HTML 块与行内 HTML 可编辑；不渲染、不执行、不加载资源、不解码实体；行首 `<span>` 段落可编辑 | 单元 + 手工 |
| W5-AC9 | 含脚注/HTML 的文档打开→不编辑→保存字节一致；跨引用/HTML 的选区复制返回精确源字节 | 单元 |
| W5-AC10 | 1 MB（含 2000 脚注引用 + 2000 行 HTML）换行 p95 不劣于 W2 基线，10 MB 内存门禁不变 | 基准 |
| W5-AC11 | Windows 11 amd64 + Debian 13 amd64 人工 GUI 验收，含真实 IME 在脚注正文与 HTML 行输入 | 人工验收 |

## 6. 证据

交付时在 `doc/evidence/README.md` 增加 `#w5` 小节，记录：

- 门禁命令与输出摘要；
- W5-AC10 的机器、口径与数字；
- 双平台人工验收清单与结论（无截图，按 2026-12-07 起的证据规范）；
- 字节往返 fixture 路径与 diff 结论。

## 7. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| 只读范围从行改为字节，可能漏判并允许改前缀 | 前缀保护加单元测试；`readonly_ranges` 与 `is_readonly_at` 共用同一范围集合 |
| 脚注编号/回退改变旧文档外观 | 只改渲染，不改字节；模型快照测试覆盖无脚注文档输出不变 |
| HTML 文本化后误以为标签生效 | 与正文同背景/行高 + 已知限制说明；不显示“只读”警示条 |
| 软换行在脚注引用处性能退化 | 引用不引入 overlay，零宽 marker 不参与换行；基准覆盖 |
| 范围再次扩张（HTML 渲染、上标数字） | 明确列为不包含；需要时另立路标与 ADR |

## 8. 发布影响

W5 完成前 M9 不进入版本号/tag 与双平台打包。W5 验收通过后按
`doc/roadmap.md` 第 5 节顺序重跑 M9 收尾；Windows 11 amd64 与 Debian 13 amd64
的人工验收结论需在 W5 之后重新确认。
