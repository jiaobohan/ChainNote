# W5 脚注、HTML 文本化与引用定义行

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-16；2026-12-09 立项，ADR-0018；W5.1–W5.5 与 W5-AC1–W5-AC12 通过） |
| 阶段 | v1.0 |
| 依赖 | W1、W2、W3 |
| 验收方式 | `cargo fmt/clippy/test/build --release` 门禁、单元测试与 `wysiwyg_performance` 性能基准；每个验收项绑定具体测试或命令 |
| 关联决策 | [ADR-0018](../decisions/ADR-0018-footnotes-and-html-as-text.md)、ADR-0006、ADR-0007 |

> **范围变更（2026-12-09）**：项目所有者要求 Wysiwyg 支持原始 HTML、引用式链接、脚注定义行与脚注，并确认 HTML 按文本处理、脚注定义原地渲染且正文可编辑、目标版本 v1.0。本路标是 M9 发布收尾之前的新增前置；完成后 M9 的双平台发布包需重跑。**范围变更（2026-12-10）**：项目所有者要求支持修改脚注定义前缀。`[^label]:` 不再是只读标记：光标行显示完整源码，label 与前后缀语法都可直接编辑；编辑走整篇重建，由解析器重新判定定义与引用。修改 label 不联动改写引用，旧 label 的引用按既有规则回退为普通文本。

## 1. 目标

在 Wysiwyg 中：

- 脚注可读、可跳转，定义**原地**显示且前缀与正文可直接编辑；
- 引用式链接的定义行显示为元数据行，不再靠行首字符串启发式猜测；
- 原始 HTML 作为可编辑纯文本显示，不渲染、不执行、不加载资源。

## 2. 独立验收边界

- 只依赖 W1/W2/W3 的现有行模型、虚拟化、表格与图片路径；
- 不依赖新的渲染内核或 HTML 解析依赖；
- 可独立验证：脚注、引用式链接与 HTML 文本化的解析、布局、编辑与字节往返由第 5 节列出的自动化测试覆盖；
- 不验收：HTML 渲染、CSS、实体解码、文末脚注区、表格单元格内的脚注上标（仍按源码）。

## 3. 范围

### 3.1 包含

- `core::markdown`：`Block::FootnoteDefinition`、`StyledRun.footnote`、`MarkdownDoc.reference_definitions`、脚注编号、未定义 label 回退；
- `core::wysiwyg`：`RowKind::{FootnoteDefinition, ReferenceDefinition}`、前缀光标行显源码且可编辑、HTML 行纯文本化、`style_line` literal 分支；
- `app::editor_controller`：只读缓存按字节范围工作（`readonly_ranges`）；
- `ui_bridge` + Slint：定义行/脚注行 badge、脚注引用命中与跳转、HTML 行配色；
- 脚注展示与链接区分：定义卡片底色/发丝线 + 编号徽标，引用在光标未接触时显示上标编号、光标靠近引用时显示该引用源码；
- 性能记录与发布包重跑。

### 3.2 不包含

- HTML 渲染、HTML/CSS 解析依赖、实体解码、远程资源；
- GitHub 式文末脚注区、表格单元格内的脚注上标（仍按源码）；
- 脚注 label 重命名自动改写引用（修改前缀本身已包含）；
- 在脚注正文按 Enter 自动补 4 空格缩进（续行仍可手动缩进或切到 Source）；
- 多行链接定义（title 换行）的识别。

## 4. 任务拆分

| 切片 | 内容 | 粗略量级（W3 = 1） |
| --- | --- | --- |
| W5.1 | 引用定义行模型化 + `RowKind::ReferenceDefinition` + 段落续行回归 | 0.2 |
| W5.2 | 脚注解析、模型、编号回填、未定义 label 回退 | 0.3 |
| W5.3 | 脚注定义原地渲染 + 前缀与正文（含续行/嵌套块/空正文首字符）可编辑 | 0.5 |
| W5.4 | 脚注引用命中、跳转到定义、定义行编号跳回首个引用 | 0.2 |
| W5.5 | HTML 行纯文本化（去掉只读、行首 `<` 分类修正、与正文同背景/行高） | 0.3 |
| W5.6 | 门禁、性能与自动化测试 | 0.5 |

> 进度（2026-12-10）：W5.1–W5.5 已实现；`cargo fmt`/`clippy`/`test --all-targets`/ `build --release` 在当前开发平台通过。脚注定义前缀与正文均可编辑：非光标行隐藏 `[^label]:` 并显示编号徽标，光标行显示完整源码；前缀编辑由整篇重建重新解析 label/引用，绝对只读索引与增量平移逻辑已移除；清空 label 的 `[^]:` 行继续按脚注卡片显示，补全后恢复。引用 `Primary+Click`/中键跳定义；定义行左侧编号点击、`Primary+Click` 或定义内容中键跳回首个引用（W5-AC7 双向）；引用定义行按链接样式显示并可编辑；HTML 已改为可编辑纯文本。空定义正文的首字符走增量路径。脚注定义使用与窗口一致的中性卡片与中性编号徽标。引用在非光标行渲染为弱化正文色的上标编号（原子 chip，预留宽度参与换行/光标/选区/命中），光标移到某个引用附近时只显示该引用的完整 `[^label]` 源码（脚注弱化色，不用红色高亮），其他引用保持上标；表格单元格内保持源码。光标在定义行时仍显示只读源码（脚注弱化色）并隐藏编号徽标。W5-AC10 已测：1 MB 脚注/HTML 样本 rewrap p95 6.343 ms（100 samples，release，Windows 11 amd64 开发机，阈值 50 ms）。W5-AC11 与 W5-AC12 由自动化测试与门禁覆盖（见第 5 节）。

### 4.1 必须同步的改动点

新增 `Block`/`RowKind` 时按此清单逐项核对，漏一处就会出现“能显示但不可编辑/ 只读漏判/统计不对”：

- `core/markdown/model.rs`：`Block` 变体、`range()`、`label()`、`styled_markdown()`、遍历与块计数；
- `core/markdown/parse.rs`：新 tag/事件、编号回填；
- `core/analysis.rs`：字数、大纲的块遍历；
- `core/wysiwyg.rs`：`collect_block_spans`、`RowKind::{label,is_readonly}`、`literal_block_ranges`、`block_inline_runs`、`style_line`、`row_kind_compatible`、测试参考实现 `reference_style_line`；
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
| 脚注前缀编辑改变 label 或定义语法 | 前缀与正文一样按源码编辑；marker 内的普通编辑不在增量路径，回落整篇重建，由解析器重新判定定义与引用 |
| 清空脚注 label 后 pulldown-cmark 把 `[^]:` 当成 label `^` 的链接定义 | 布局识别空 label 前缀并继续渲染脚注卡片；编辑走整篇重建，补全 label 后恢复为真实脚注 |
| 空定义 `[^a]:` 末尾插入首字符 | `plan_insert_spans` 在 marker-only 行末尾创建 plain span，避免整篇重建 |
| 引用变成上标 chip 后仍按源码宽度排版 | 隐藏引用按 chip 宽度参与 `x_at_local_*`、`display_columns_up_to` 和 wrap mask；光标行改用源码宽度 |
| chip 被跨行拆分 | `WrapMask.chips` 同时加入 `atomic`，只允许在 chip 前后断行 |

## 5. 验收标准

| 编号 | 验收项 | 验证方式 |
| --- | --- | --- |
| W5-AC1 | 引用定义行默认折叠为 label 文本（链接样式）；光标进入时显示完整源码并可编辑；目标按现有链接规则打开 | `core::markdown`、`wysiwyg_editing` |
| W5-AC2 | 段落续行 `foo\n[bar]: baz` 保持可编辑；代码块/表格/引用内的 `[x]:` 不误判 | `wysiwyg_editing` |
| W5-AC3 | `[^1]` 与 `[^1]: note` 成对解析；未定义 label 保持原文；定义在引用之后编号正确 | `core::markdown` |
| W5-AC4 | 脚注编号按首次引用顺序，重复引用同号，未被引用的定义不编号 | `core::markdown` |
| W5-AC5 | 脚注定义原地显示；光标行显示 `[^label]: ` 源码，前缀（含 label）与正文首行/续行/嵌套列表/代码均可编辑；修改 label 不联动改写引用；临时空 label 仍按脚注卡片显示 | `core::wysiwyg`、`wysiwyg_editing` |
| W5-AC6 | 脚注正文编辑走同一撤销/重做事务，保存只改正文字节 | `wysiwyg_editing`、`wysiwyg_roundtrip` |
| W5-AC7 | `Primary+Click` 或中键点击脚注引用滚动到定义；定义行编号单击、`Primary+Click` 或定义内容中键跳回首个引用；找不到定义时只提示 | `wysiwyg_editing` 的 `footnote_definition_badge_jumps_back_to_the_first_citation`、`footnote_middle_click_jumps_references_and_definitions`、`footnote_primary_click_on_definition_content_jumps_back_to_citation`；`chainnote` 的 `footnote_definition_target` |
| W5-AC8 | HTML 块与行内 HTML 可编辑；不渲染、不执行、不加载资源、不解码实体；行首 `<span>` 段落可编辑 | `core::wysiwyg`、`wysiwyg_editing` |
| W5-AC9 | 含脚注/HTML 的文档打开→不编辑→保存字节一致；跨引用/HTML 的选区复制返回精确源字节 | `wysiwyg_roundtrip` |
| W5-AC10 | 1 MB（含 2000 脚注引用 + 2000 行 HTML）换行 p95 不劣于 W2 基线，10 MB 内存门禁不变 | `cargo test --release --test wysiwyg_performance rewrap_1mb_footnotes_and_html -- --ignored` |
| W5-AC11 | Windows 11 amd64 + Debian 13 amd64 跨平台编辑交互 | 双平台门禁：`scripts/check.ps1`、`scripts/check.sh` |
| W5-AC12 | 非光标行 `[^label]` 渲染为上标编号（弱化正文色、原子 chip）；光标靠近引用时显示该引用 `[^label]` 源码（脚注弱化色，与其他灰色 marker 区分但不用红色高亮），其他引用保持上标；表格单元格内保持源码；点击/命中按引用起点处理 | `wysiwyg_editing::inline_footnote_reference_is_a_superscript_on_inactive_rows`、`core::wysiwyg` 的 `footnote_citations_use_an_atomic_superscript_chip` 与 `footnote_references_in_table_cells_stay_source_text` |

## 6. 自动化测试

自动化测试与性能命令在本地或 CI 执行并保留运行记录；每个验收项对应第 5 节的测试或命令。覆盖范围包括：

- W5-AC10 的机器、口径与数字；上标 chip 的 x/wrap/命中回归；
- 前缀编辑回归（光标行显源码、前缀可编辑、label 改名后的引用回退）；
- 字节往返 fixture 路径与 diff 结论。

## 7. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| 前缀可编辑后误改 label/语法，引用回退为普通文本 | 编辑走整篇重建；单元覆盖前缀可编辑、定义重新解析与旧引用回退；文档写明不做联动重命名 |
| 脚注编号/回退改变旧文档外观 | 只改渲染，不改字节；模型快照测试覆盖无脚注文档输出不变 |
| HTML 文本化后误以为标签生效 | 与正文同背景/行高 + 已知限制说明；不显示“只读”警示条 |
| 软换行在脚注引用处性能退化 | 引用按原子 chip 预留宽度参与换行；chip 不跨行；基准覆盖 |
| 上标 chip 改变光标/选区/命中几何 | chip 作为原子宽度进入 `x_at_local_*`、wrap mask 与命中；补跨行/选区/点击回归 |
| 范围再次扩张（HTML 渲染、表格单元格上标） | 明确列为不包含；需要时另立路标与 ADR |

## 8. 发布影响

W5 完成前 M9 不进入版本号/tag 与双平台打包。W5 已于 2026-12-16 完成；M9 按 `doc/roadmap.md` 第 5 节顺序完成发布收尾，双平台发布包由 tag CI 从包含 W5 的 release commit 构建。
