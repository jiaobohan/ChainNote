# ADR-0018：脚注渲染、HTML 作为纯文本、引用定义行模型化

| 项目 | 内容 |
| --- | --- |
| 状态 | 已接受（2026-12-09 项目所有者确认进入 v1.0） |
| 日期 | 2026-12-09 |
| 决策门 | 重开 G4 Markdown 子集 |
| 关联路标 | W5、M9 |
| 关联决策 | ADR-0006（WYSIWYG 架构）、ADR-0007（软换行）、ADR-0015（本地链接）、ADR-0016（标题锚点） |

## 1. 背景

项目所有者要求 Wysiwyg 支持原始 HTML、引用式链接、脚注定义行和脚注，并确认：

1. 目标版本为 **v1.0**；
2. 脚注定义正文必须能在 Wysiwyg 中直接书写；
3. 脚注定义在**原地**渲染，不采用 GitHub 式文档末尾脚注区；
4. **HTML 作为文本处理**，不做渲染。

当前状态：原始 HTML、引用/脚注定义行都是 `RowKind::RawHtml` 只读占位；脚注语法未启用（`Options::ENABLE_FOOTNOTES` 关闭）；引用式链接的**链接本体**已被 `pulldown-cmark` 解析并可打开，但定义行靠行首字符串启发式判定（`is_reference_definition_line`），会把段落续行 `foo\n[bar]: baz` 误判成只读块。

`doc/README.md` 3.4 原先把脚注列为 v1.0 非目标，本 ADR 是将其移出非目标的依据。

## 2. 决策

### 2.1 HTML 作为纯文本

- 原始 HTML **不渲染**：不解析标签、不解析属性、不解码实体、不执行脚本、不加载任何资源（`img`/`link`/`style`/`script` 一视同仁）。
- HTML 块与行内 HTML 都按源码文本显示，**可编辑**（`RowKind::RawHtml` 从只读集合移除）。HTML 是文档字节的一部分，不是只读占位。
- 不新增 HTML 解析依赖。`pulldown-cmark` 继续只负责识别 HTML 块/行内 HTML 的边界，文本原样进入模型。
- HTML 行与正文使用相同的背景、字号和行高，不显示“只读”警示条；标签始终以源码文本出现，因此不会被误认为已生效。

### 2.2 脚注

- 打开 `Options::ENABLE_FOOTNOTES`，模型新增：

  ```rust
  Block::FootnoteDefinition {
      label: String,
      number: Option<usize>,   // 未被引用时 None
      prefix: Range<usize>,    // 含缩进的 `[^label]: `
      blocks: Vec<Block>,      // 正文，可含列表/代码/引用
      range: Range<usize>,
  }
  ```

  行内 `StyledRun` 增加 `footnote: Option<Arc<FootnoteRef>>`（label、number）。
- **编号唯一实现放在 `core::markdown`**：按引用在文档中首次出现顺序编号；重复引用同号；未被引用的定义不编号。编号在解析后的单次回填中完成，布局与统计只读取。
- **未定义 label 必须回退为普通文本**：`Event::FootnoteReference` 对未定义 label 也会发出事件；回退保证旧文档里手写的 `[^1]` 不会被静默隐藏或改写。
- **定义原地渲染，不重排到文末**：Wysiwyg 的一行对应源码一行，`row_for_offset`、选区、IME、查找、撤销都依赖这个不变量；文末脚注区会破坏映射，否决。
- **正文可编辑**：`[^label]: ` 作为 marker 前缀（与 `- `、`> ` 同机制），正文首行、续行、嵌套块均可编辑。**2026-12-10 修订：前缀本身也改为可编辑**，光标行显示完整 `[^label]:` 源码，可修改 label 或前缀语法；编辑由整篇重建重新解析定义与引用（见第 6 节）。
- 修改 label 不会联动改写引用（写入已知限制）；整行/整块删除按普通结构编辑处理。
- 脚注引用在非光标行渲染为**上标编号**（按 span 小字号、弱化正文色），`Primary+Click` 或鼠标中键跳转到定义行，定义行编号单击、`Primary+Click` 或定义内容中键提供跳回；光标靠近引用时显示该引用的完整 `[^label]` 源码，便于编辑；光标行的 `[^label]` 源码使用 `footnote-reference` 弱化色，与上标编号一致，不用红色高亮。布局把引用当作**原子 chip**：按上标字号预留宽度，参与换行、光标、选区与命中；`[^label]` 的源码字节保持不变，chip 不跨行。表格单元格内仍按源码显示。
- **2026-12-10 视觉调整**：脚注保持与窗口一致的黑/红主题。定义正文使用 `footnote-surface` 中性卡片底色与首末行 `footnote-border` 发丝线，左侧编号改为 `footnote-badge` 中性圆角徽标；引用在非光标行渲染为 `footnote-reference` 色的上标编号（原子 chip），光标靠近引用时显示该引用 `[^label]` 源码并使用 `footnote-reference` 弱化色（与上标编号一致，不用红色高亮），链接仍保持 accent 色 + 实线下划线。光标在定义行时显示 `[^label]:` 源码（同样使用脚注弱化色）并隐藏编号徽标（2026-12-10 起该源码可编辑）。

### 2.3 引用式链接定义行

- 定义行由模型驱动，不再用行首字符串猜：`MarkdownDoc` 新增 `reference_definitions: Vec<ReferenceDefinition { label, destination, title, range }>`，在解析后用 `Parser::reference_definitions()` 校验 label，避免把段落续行、代码块、表格单元格里的 `[x]:` 误判为定义。
- 新增 `RowKind::ReferenceDefinition`：默认只绘制 label 文本（accent 色；目标可分类时由 bridge 画下划线），方括号与 `]: destination "title"` 作为隐藏 marker；光标进入该行时完整显示源码，可直接编辑，不再要求切到 Source。`Primary+Click` 走现有链接打开规则。
- 定义 span 覆盖解析器给出的完整范围（含换行到下一行的 title），因此续行同样按链接行显示并可编辑；更复杂的跨行 destination 不作为定义行识别。

## 3. 分层

| 层 | 职责 |
| --- | --- |
| `core::markdown` | 脚注块/引用/编号、定义行扫描与校验、`Block`/`StyledRun` 扩展 |
| `core::wysiwyg` | `RowKind` 扩展、前缀光标行显源码、HTML 行纯文本化、`style_line` 的 literal 分支 |
| `app::editor_controller` | 只读缓存按字节范围工作，错误文案复用 `readonly_block_error()` |
| `ui_bridge` | 定义行/脚注行 badge、脚注引用上标 chip 与命中/跳转、HTML 行配色 |
| `ui/app-window.slint` | `RichRow` 展示字段（仅视觉，不承载业务状态） |

## 4. 备选方案

| 方案 | 结论 |
| --- | --- |
| 渲染 HTML（标签/属性/CSS 子集） | 需要 HTML5 解析 + UA 样式 + 布局引擎，量级约 4–6 个 W3；与“无 WebView、一行一源码行”冲突，否决 |
| 用 `html5ever`/`html5gum` 解析 HTML | HTML 已按文本处理，解析结果无处可用；新增依赖无收益，否决 |
| GitHub 式文末脚注区 | 打乱行↔源码一一映射，破坏选区/IME/查找/撤销，否决 |
| 脚注定义整行只读 | 不满足“正文必须可写”，否决 |
| 脚注引用渲染为上标数字 | 2026-12-10 已实现：按 span 小字号渲染为原子 chip，光标靠近引用时显示该引用源码；表格单元格保持源码 |
| 引用定义行可编辑 | 与脚注正文性质不同，且会引入“编辑 URL 是否需要校验”的新问题，v1 不做 |

## 5. 后果

- v1.0 范围扩大：W5 必须早于 M9 发布收尾，Windows 11 amd64 与 Debian 13 amd64 发布包需在 W5 完成后重跑。
- 与既有约束一致：仍无 WebView、无 HTML 执行、无远程资源、无实体解码；安全面不变。
- 脚注编号、HTML 文本化会改变部分旧文档的 Wysiwyg 外观（`[^1]` 从纯文本变为脚注引用、HTML 块从只读警示条变为普通 HTML 文本），但**不改字节、不改保存结果**。
- 已知限制需同步：未定义 label 保持原文、改 label 不联动、多行链接定义只读、HTML 不渲染/CSS 不生效、表格单元格内的脚注引用仍是源码 `[^1]`。

## 6. 修订记录

- 2026-12-21：脚注正文按 Enter 自动补 4 空格续行（引用块/列表内同时保留外层容器前缀），自动补出的空续行仍保持脚注卡片背景；在该空续行再按 Enter 会移除当前行开头的续行空格并退出卡片（不新增换行）。脚注正文为空时按 Enter 不补缩进，未缩进或不足 4 空格的续行按普通段落显示、不进入脚注卡片；空行分隔的后续段落仅当中间每个空行都带有预期续行前缀（顶层 4 空格；引用/列表为外层前缀后加 4 空格）时保持同一脚注卡片，任一空行缺少该前缀后后续缩进行按普通段落显示、不再归入脚注卡片（GFM 解析器仍保留原脚注定义范围）。普通续行段落必需的 4 空格结构缩进在非光标行隐藏、光标行显示，额外缩进仍可见。嵌套列表、引用、代码块与表格仍遵循各自 Enter 规则，不新增解析器或依赖。
- 2026-12-16：脚注定义内容也接受 `Primary+Click` 跳回首个引用，与编号徽标单击和定义内容中键一致；定义内容中嵌套的脚注引用仍优先跳转到对应定义，普通单击仍定位光标并展开前缀以便编辑。
- 2026-12-10：脚注定义前缀由只读标记改为可编辑源码。项目所有者要求支持修改前缀；原“前缀不可落光标”的决定作废。非光标行仍隐藏 `[^label]:` 并显示编号徽标，光标行显示完整源码且可编辑。前缀内的编辑不在增量布局路径，回落整篇解析重建，因此 label 改名后引用按解析器规则重新判定（旧 label 回退为普通文本），不做联动重命名。`core::wysiwyg` 的绝对 `footnote_prefixes` 索引与只读范围随之移除；front matter 与表格仍是只读占位。空 label 期间 pulldown-cmark 会把 `[^]:` 解析为 label 为 `^` 的链接定义，布局检测该形状并继续按脚注卡片显示，补全 label 后恢复为真实脚注。
- 文档同步：`doc/README.md` 3.4 移除脚注非目标并显式声明“HTML/CSS 渲染”为非目标；`doc/user-guide.md`、`doc/known-limitations.md` 在交付时更新。
