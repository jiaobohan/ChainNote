# 架构决策索引

| ADR | 标题 |
| --- | --- |
| [ADR-0001](ADR-0001-source-editor.md) | 源码编辑器方案 |
| [ADR-0002](ADR-0002-markdown-preview.md) | Markdown 预览方案 |
| [ADR-0003](ADR-0003-atomic-save.md) | 原子保存策略 |
| [ADR-0004](ADR-0004-g5-highlighting.md) | G5 语法高亮可行性与 M6 降级建议 |
| [ADR-0005](ADR-0005-wysiwyg-primary.md) | WYSIWYG 作为主要产品目标 |
| [ADR-0006](ADR-0006-wysiwyg-architecture.md) | WYSIWYG 架构选择 |
| [ADR-0007](ADR-0007-wysiwyg-word-wrap.md) | Wysiwyg 软换行 |
| [ADR-0008](ADR-0008-virtualized-source.md) | Source 模式复用 Wysiwyg 虚拟化行模型 |
| [ADR-0009](ADR-0009-license-and-portable-packages.md) | 许可证与便携版分发 |
| [ADR-0010](ADR-0010-folder-documents.md) | 文件夹文档与底部子节点面板 |
| [ADR-0011](ADR-0011-node-titles.md) | 节点标题与物理文件名分离 |
| [ADR-0012](ADR-0012-hidden-folder-notes.md) | 文件夹笔记统一使用点前缀隐藏名 |
| [ADR-0013](ADR-0013-file-node-children.md) | 文件节点首次创建子节点时提升为文件夹节点 |
| [ADR-0014](ADR-0014-i18n.md) | 界面多语言（英文源 + zh_CN 翻译） |
| [ADR-0015](ADR-0015-local-file-links.md) | 相对路径 / 本地 Markdown 链接 |
| [ADR-0016](ADR-0016-heading-anchors.md) | 文档内标题锚点 |
| [ADR-0017](ADR-0017-supported-platforms.md) | v1.0 支持平台收窄为 Windows 11 amd64 与 Debian 13 amd64 |
| [ADR-0018](ADR-0018-footnotes-and-html-as-text.md) | 脚注渲染、HTML 作为纯文本、引用定义行模型化 |
| [ADR-0019](ADR-0019-image-viewer-tabs.md) | 独立图片查看页签 |
| [ADR-0020](ADR-0020-node-reference-sync.md) | 节点提升时的文档内相对引用同步与旧路径回退解析 |
| [ADR-0021](ADR-0021-folder-demotion.md) | 删除或移出最后子节点时还原文件节点（P13、P21） |
| [ADR-0022](ADR-0022-image-refresh.md) | 本地图片刷新（手动强制刷新与激活元数据复核） |
| [ADR-0023](ADR-0023-inline-images.md) | 行内本地图片（有界行内槽与源码显隐） |
| [ADR-0024](ADR-0024-incremental-block-reparse.md) | WYSIWYG 块级增量重解析（P8.1） |
| [ADR-0025](ADR-0025-incremental-containers-analysis.md) | WYSIWYG 容器/表格增量与块级分析缓存（P8.2–P8.4） |
| [ADR-0026](ADR-0026-chunked-row-storage.md) | WYSIWYG 分块行存储与块相对坐标（P14） |
| [ADR-0027](ADR-0027-non-utf8-readonly-display.md) | 非 UTF-8 文本只读显示（P15） |
| [ADR-0028](ADR-0028-manual-display-encoding.md) | 非 UTF-8 文本手动切换显示编码（P16） |
| [ADR-0029](ADR-0029-folder-clipboard.md) | 工作区文件剪贴板、系统剪贴板互通与快捷键（P17–P20） |
| [ADR-0030](ADR-0030-code-syntax-highlighting.md) | 代码文件 Source 模式行内语法高亮（P4） |
| [ADR-0031](ADR-0031-code-syntax-highlighting-grammar.md) | 代码文件 Source 模式 VS Code 默认基础高亮（P4 扩展） |
| [ADR-0032](ADR-0032-image-insertion.md) | 图片插入入口与位图剪贴板（P23） |
| [ADR-0033](ADR-0033-selection-markers.md) | 选区 Markdown 标记显隐与布局重排（P24） |

各 ADR 的状态（accepted / superseded 等）以对应 ADR 文首为准；本索引只维护链接与标题。
