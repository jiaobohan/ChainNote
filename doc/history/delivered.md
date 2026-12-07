# 已交付路标索引

> 2026-12-07 起，已完成路标不再单独维护文档；状态以 [roadmap](../roadmap.md) 为准，
> 设计、验收标准与逐次过程可从 Git 历史取回。证据入口见 [evidence](../evidence/README.md)。

## M0

项目基线与可运行窗口

- 结果：可构建、可启动的 Slint 窗口；fmt/clippy/test/release 门禁与 Windows 冒烟通过。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m0)

## M1

文档核心与文件读写

- 结果：Document/History/Search 与文件服务；UTF-8、换行/BOM、原子保存、字节级测试通过。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m1)
- 决策：[ADR-0003](../decisions/ADR-0003-atomic-save.md)

## M2

渲染技术验证与架构决策

- 结果：编辑器/预览原型与 ADR-0001/0002；确定窗口化原生编辑器与块级预览方向。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m2)
- 决策：[ADR-0001](../decisions/ADR-0001-source-editor.md)、[ADR-0002](../decisions/ADR-0002-markdown-preview.md)

## M3

单文档编辑器外壳

- 结果：打开/编辑/保存/另存为、未保存保护、状态栏与错误条；Windows UI 冒烟通过。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m3)
- 决策：[ADR-0001](../decisions/ADR-0001-source-editor.md)

## M4

编辑命令层

- 结果：撤销/重做、查找/替换、编辑事务与 1 MB 搜索性能记录。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m4)

## M5

Markdown 解析与实时预览

- 结果：CommonMark/GFM 子集解析模型与快照；分栏预览面板后来移除，解析模型保留。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m5)
- 决策：[ADR-0002](../decisions/ADR-0002-markdown-preview.md)

## M5.5

WYSIWYG 架构与可行性

- 结果：自定义富文本原型；IME/选择/撤销/往返验证；ADR-0006 接受。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m55)
- 决策：[ADR-0005](../decisions/ADR-0005-wysiwyg-primary.md)、[ADR-0006](../decisions/ADR-0006-wysiwyg-architecture.md)

## W1

WYSIWYG MVP

- 结果：每标签 Wysiwyg/Source 切换、格式化/链接事务、隐藏 IME 输入桥与 1 MB 性能路径。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#w1)
- 决策：[ADR-0005](../decisions/ADR-0005-wysiwyg-primary.md)、[ADR-0006](../decisions/ADR-0006-wysiwyg-architecture.md)

## M6

Markdown 源码语法高亮（已取消）

- 结果：2026-11-02 取消：WYSIWYG 提升为主线（ADR-0005），高亮降为 P4 实验。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m6)
- 决策：[ADR-0004](../decisions/ADR-0004-g5-highlighting.md)、[ADR-0005](../decisions/ADR-0005-wysiwyg-primary.md)

## M7

导航与写作辅助

- 结果：大纲/跳转/折叠、格式化快捷键、字数统计；真实微软拼音复核通过。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m7)

## M8

多标签与会话恢复

- 结果：多标签、最近文件、会话恢复、崩溃草稿恢复与命令行多文件打开。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m8)

## M8.5

UI 打磨与鼠标光标

- 结果：设计 token、统一组件状态、光标语义、标签拖拽与缩放视觉基线。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m85)

## M8.6

标签页关闭右键菜单

- 结果：关闭/其他/左侧/右侧/全部、批量未保存保护与保留窗口。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m86)

## M10

文件夹侧边栏

- 结果：打开本地文件夹、懒加载树、Reopen 与会话恢复。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m10)

## M10.5

文件夹右键菜单与文件操作

- 结果：打开/定位/复制、新建/重命名、回收站删除与标签路径同步。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m105)

## M10.6

文件夹拖拽移动

- 结果：拖动文件/文件夹到目录，确认后移动；标签/最近文件/展开状态同步。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m106)

## M10.7

文件夹文档与子节点面板

- 结果：隐藏同名笔记文档、直接子节点只读面板、树形/文档节点设置。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m107)
- 决策：[ADR-0010](../decisions/ADR-0010-folder-documents.md)、[ADR-0011](../decisions/ADR-0011-node-titles.md)、[ADR-0012](../decisions/ADR-0012-hidden-folder-notes.md)

## M10.8

外部修改检测与保存保护

- 结果：标签激活/保存前检查、干净文档重载、脏文档冲突与覆盖/另存为。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m108)

## M10.9

文件节点与子节点创建

- 结果：文件首次创建子节点时提升为文件夹节点；文件/文件夹共用节点菜单。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#m109)
- 决策：[ADR-0013](../decisions/ADR-0013-file-node-children.md)

## P1

相对路径 / 本地 Markdown 链接

- 结果：Wysiwyg 内打开本地 Markdown 链接；路径解析、标签去重与安全规则。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#p1)
- 决策：[ADR-0015](../decisions/ADR-0015-local-file-links.md)

## P2

文档内标题锚点

- 结果：GitHub 风格标题 slug、同文档/跨文件 fragment 跳转与链接建议。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#p2)
- 决策：[ADR-0016](../decisions/ADR-0016-heading-anchors.md)

## P7

WYSIWYG 本地图片显示

- 结果：独立本地图片缩略图、路径安全、缓存降级与粘贴图片到 assets/。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#p7)
- 决策：[ADR-0006](../decisions/ADR-0006-wysiwyg-architecture.md)

## P9

非 Markdown 文件默认 Source 模式

- 结果：扩展名矩阵、Auto/Manual 模式、会话恢复与外部重载。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#p9)

## S1

Source 模式虚拟化

- 结果：Source 复用 ListView/lazy 行模型，移除 500 行窗口与提示。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#s1)
- 决策：[ADR-0008](../decisions/ADR-0008-virtualized-source.md)

## W2

Wysiwyg 软换行

- 结果：按视口宽度软换行；光标/选区/IME/大纲字节精确；1 MB 换行 p95 43.10 ms。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#w2)
- 决策：[ADR-0007](../decisions/ADR-0007-wysiwyg-word-wrap.md)

## W3

Wysiwyg 表格渲染

- 结果：GFM 网格、单元格内联编辑、增删行列与每表独立滚动。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#w3)

## W4

只读预览

- 结果：每标签只读按钮；隐藏标记、保持图片/表格渲染、拒绝编辑与撤销。
- 证据：[`doc/evidence/README.md`](../evidence/README.md#w4)
