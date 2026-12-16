# ADR-0020：节点提升时的文档内相对引用同步与旧路径回退解析

| 项目 | 内容 |
| --- | --- |
| 状态 | accepted |
| 日期 | 2026-12-16 |
| 关联 | [ADR-0013](ADR-0013-file-node-children.md)（文件节点提升）、[ADR-0015](ADR-0015-local-file-links.md)（本地链接解析）、[ADR-0016](ADR-0016-heading-anchors.md)（标题锚点）、P12 |

## 1. 背景

ADR-0013 将文件节点首次创建子节点实现为物理提升：`<parent>/<stem>.md` 变为 `<parent>/<stem>/.<stem>.md` 并创建子节点。文档自身的位置从 `<parent>` 移到 `<parent>/<stem>` 后，正文和引用定义中原本相对 `<parent>` 解析的链接与图片全部指向错误位置；其他文档指向旧 `foo.md` 的链接也因文件改名而断开。ADR-0013 §2.4 明确不改写其他 Markdown 文件，但未覆盖被提升文档自身的相对引用。

用户要求实现两个相互配合的行为：节点提升时同步文档内相对引用，以及在其他文档点击旧 `foo.md` 链接时回退兼容解析到 `foo/.foo.md`。全工作区批量改写会引入扫描、多文件事务和打开标签一致性问题，不在本次范围。

## 2. 决策

### 2.1 提升时同步被提升文档自身的相对引用

1. **核心解析提供唯一 destination token 定位**：`core::markdown::rewrite_destinations` 使用与主解析相同的 `options()` 与 `pulldown-cmark` 偏移迭代，定位内联链接 `[text](dest)`、内联图片 `![alt](dest)`、引用式定义 `[label]: dest` 的 raw destination token 字节范围；`apply_destination_edits` 按源顺序应用替换。只编辑 destination 内容，保留标题、尖括号包围、空白、换行与其余字节；代码块、行内代码、原始 HTML、front matter 与引用式链接本体不参与。
2. **app 层唯一重锚定算法**：`app::reference_sync` 以旧/新文档路径的父目录为基准，对相对本地目标做词法重锚定。先按 `local_path` 解码百分号转义并用 `normalize_lexical` 解析旧目标，再把旧自身文件路径映射到新隐藏笔记，最后以 `local_path::relative_path_text` 计算相对新文档目录的目标并用 `encode_destination` 写回。目标等于新文档目录时写 `.`/`./`，尾部斜杠保持。外部 URL、纯锚点、绝对路径、Windows 驱动器路径、UNC/设备路径、scheme 路径、非法 UTF-8/控制字符以及无法可靠保留 raw fragment 的写法保持原样。
3. **磁盘写入与回滚**：`app::file_ops::create_child_note` 在提升并创建子节点后调用 `file_service::read` + `reference_sync::apply_document_move_edits`；仅在确有目标变化时用 `file_service::write_atomic` 写回，沿用原 BOM/行尾风格（混合行尾按现有保存规则归一化）。读取失败或非法 UTF-8 的文件保持原字节并继续完成提升，不因无法解析而阻塞文件操作；原子写失败时移除本次子节点、把隐藏笔记移回原路径并清理本次创建的空文件夹，返回类型化 `FileOpError::Rewrite`。
4. **打开标签同步**：`TabManager::sync_node_move_references` 在 `rename_paths` 之后找到提升后的标签，由 `EditorController::sync_node_move_references` 对当前内存文本计算同一组编辑并记录为一个历史事务。干净标签保持干净并刷新磁盘版本戳；脏标签把重写叠加在未保存文本之上并保持脏状态，随后保存不会误报外部修改；已有撤销历史保持可回退，只读状态不阻止内部结构同步。新路径移动或改写后磁盘版本戳统一刷新。

### 2.2 其他文档指向旧文件路径时的回退解析

`app::link_service::resolve_local_link` 在直接候选路径返回 `NotFound` 后，若候选符合可提升笔记规则（小写 `.md`/`.markdown`、非点前缀 stem，复用 `file_ops::note_folder_path` 与 `folder_tree::folder_note_path`），再尝试同目录的 `<stem>/.<stem>.md`；仅当回退目标是普通文件时返回该路径并保留 fragment。直接路径存在时始终优先，权限与其他元数据错误不触发回退，回退也用于标题建议目标解析。

### 2.3 明确不做

- 不扫描或改写工作区内其他 Markdown 文件的源码；其他文档的旧 `foo.md` 链接仅在 ChainNote 解析时回退到隐藏文件夹笔记，源码保持原样。
- 不改写被提升文档中的绝对路径、外部 URL、纯锚点、代码块、行内代码、原始 HTML 与 front matter。
- 不处理重命名、拖拽移动的引用同步；2026-12-16 修订：删除最后子节点时的自动还原、反向引用同步与旧目录链接回退见 [ADR-0021](ADR-0021-folder-demotion.md)。
- 回退不是跨工具兼容：其他 Markdown 编辑器、GitHub 与脚本仍看到旧链接文本；若旧路径后来被新文件占用，直接路径优先，旧链接会指向新文件。
- 不新增工作区级事务、恢复日志或文件监视。

## 3. 备选方案

| 方案 | 结论 |
| --- | --- |
| 全工作区扫描并改写所有指向旧路径的文档 | 拒绝：需要多文件事务、打开标签/脏缓冲同步、扫描上限与失败报告，且改动用户未请求的其他文件；先用回退覆盖兼容读取，批量改写留待独立需求 |
| 只在点击链接时选择隐藏笔记，不修改被提升文档 | 拒绝：被提升文档自身的图片、链接和引用定义仍相对旧目录，源文本在 ChainNote 内继续断裂 |
| 通过解析器整篇重排或重新渲染写回 | 拒绝：无法保证只改 destination token，容易改写标题、编码与无关字节，违背精确编辑约束 |
| 回退解析放在 core 或 UI 层 | 拒绝：需要文件系统元数据与 `app::platform` 路径规则，且会与唯一 `resolve_local_link` 实现分叉 |

## 4. 后果与限制

- 被提升文档的相对引用在磁盘上变为新位置写法；其他工具与外部脚本读取该文档时目标保持有效。
- 其他文档中的旧路径仍在源码中显示为 `foo.md`，只在 ChainNote 内打开/补全时回退到 `foo/.foo.md`；新创建同名 `foo.md` 会遮蔽回退。
- 无法解析或保持精确 token 的 destination 保持原样；非 UTF-8 文件提升后仍不重写，需由外部工具修正。
- 自动改写是标签历史中的一个事务：干净标签撤销后变为脏状态，重做后恢复干净。
- 相关的已知限制与用户说明同步更新于 `doc/known-limitations.md` 与 `doc/user-guide.md`。
