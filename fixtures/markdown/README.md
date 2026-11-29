# Markdown fixtures（M5）

这些夹具用于解析模型快照、预览手工验收和安全策略测试。快照位于
`tests/snapshots/markdown_model__*.snap`；修改夹具后必须同步更新快照并解释差异。

| 夹具 | 验证内容 |
| --- | --- |
| `kitchen-sink.md` | 支持矩阵的综合样例：标题、段落、强调、列表、引用、代码、表格、图片、HTML |
| `headings.md` | ATX H1–H6、Setext H1/H2、标题中的强调/代码 |
| `emphasis.md` | 粗体、斜体、粗斜体、删除线、行内代码、转义、多行强调 |
| `lists.md` | 紧凑/宽松列表、嵌套、有序起始、任务列表、列表内引用与代码 |
| `tables.md` | 对齐、转义管道、两列窄表、六列宽表 |
| `table-wide.md` | 自动换行时两张宽表的独立底部横向滚动条、单表平移与普通段落软换行（800×600） |
| `code.md` | 围栏/缩进代码块、语言标签、长行、嵌套反引号围栏 |
| `links-images.md` | 行内/引用/自动/裸 URL、图片占位、危险协议、相对链接 |
| `local-links.md` | P1 GUI 手工验收：同目录/上级/`%2F` 编码/片段/缺失/非 Markdown/危险协议/外部链接 |
| `local-link-target.md` | P1 本地链接跳转目标，验证标签激活与新标签 |
| `anchors.md` | P2 GUI 手工验收：同文档/重复标题/编码 fragment/引用块标题/跨文件/缺失锚点 |
| `anchors-target.md` | P2 跨文件锚点目标与返回链接 |
| `html-raw.md` | 块级/行内 HTML、script、img onerror、注释、自定义标签 |
| `cjk-emoji.md` | 中文断行、emoji、ZWJ、组合字符、全角标点、中英混排 |
| `malformed.md` | 未闭合强调/代码/链接/围栏、坏表格，确认不 panic |
| `front-matter.md` | 列 0 的 YAML front matter：YAML 注释/缩进 `---`/表格样内容/引用定义；只读占位、大纲与字数忽略元数据 |

1 MB / 256 KB 性能样本由临时脚本生成，不提交大文件。
