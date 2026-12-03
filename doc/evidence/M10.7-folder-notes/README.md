# M10.7 文件夹文档与底部子节点面板 — 证据

> 2026-11-30 后续变更：默认文件夹显示已从树形改为文档节点；本文记录的是
> M10.7 交付时的证据，当时默认仍为树形。

> 日期：2026-11-16
>
> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 规范：[`doc/milestones/M10.7-folder-documents.md`](../../milestones/M10.7-folder-documents.md)
>
> 决策：[`ADR-0010`](../../decisions/ADR-0010-folder-documents.md)
>
> 后续变更：2026-11-17 起文件夹笔记统一为 `<folder>/.<folder-name>.md`，
> 见 [ADR-0012](../../decisions/ADR-0012-hidden-folder-notes.md)。本证据保留
> 当时实现记录；当前路径以 ADR-0012 为准。

## 1. 交付摘要

- 设置新增“文件夹显示：树形 / 文档节点”，默认树形；
- 文档节点模式：保留层级/chevron，主行打开同名笔记，chevron 只展开/折叠；
- `<folder>/<folder-name>.md` 从自身子节点隐藏；根目录使用隐藏笔记 `.<根目录名>.md`，根目录标题可打开；
- 缺失笔记打开 clean、路径绑定的空文档，首次保存才创建；
- 底部只读直接子节点面板：左侧活动栏“子节点”按钮开关（层叠节点图标，与大纲区分）、普通文件显示空状态、点击打开、可调高度；
  每行显示子节点名称（左）与内容前 50 个可见字符（右；4 KiB 有界读取、空白折叠、失败静默、
  按内容路径缓存）；名称/摘要之间默认居中的分割线可拖动调整，双击恢复居中；
- 文件夹重命名同步同名笔记、标签和最近文件路径；
- 旧 `config.json` 缺少新字段时降级为树形；会话恢复缺失文件夹笔记时恢复为空文档。

## 2. 代码位置

| 文件 | 改动 |
| --- | --- |
| `src/core/document.rs` | `Document::empty_at`；clean、路径绑定、无磁盘访问 |
| `src/app/file_service.rs` | `read_prefix`：有界 UTF-8 前缀读取，截断多字节字符时保留有效前缀 |
| `src/app/preview.rs` | 50 个可见字符、空白折叠、控制字符过滤、缺失/二进制静默降级 |
| `src/app/editor_controller.rs` | `open_empty_at`；文件夹笔记标签显示文件夹名 |
| `src/app/tab_manager.rs` | `open_node_in_new_tab`；仅 `NotFound` 回退虚拟文档；虚拟笔记不记录最近文件 |
| `src/app/folder_tree.rs` | `folder_note_path`、`folder_node_for_document`、文档模式隐藏/排序、`children_of`、`toggle`、reveal 映射、模式保留 |
| `src/app/settings.rs` | `FolderDisplayMode`、`WorkspaceSettings`、DTO 旧配置降级 |
| `src/app/session.rs` | 缺失文件夹笔记会话恢复为空文档 |
| `src/app/file_ops.rs` | `rename_folder_with_note` 事务式重命名及回滚 |
| `src/ui_bridge/mod.rs` | 活动文件夹解析、子节点 DTO、面板开关/点击/刷新、设置应用、保存后刷新 |
| `ui/app-window.slint` | 左侧活动栏“子节点”按钮、底部面板、主行/chevron 拆分、统一节点图标、设置行 |
| `ui/controls.slint` | `Icons.child-nodes` 独立图标 |
| `tests/m10_7_folder_notes.rs` | 路径/子节点/虚拟文档/会话/设置/UI 接线 |

## 3. 新增自动化覆盖

| 测试 | 覆盖 |
| --- | --- |
| `app::folder_tree::tests::document_mode_hides_the_folder_note_and_sorts_by_name` | 同名笔记隐藏、文档模式按名称排序、content_path |
| `app::folder_tree::tests::document_mode_children_of_is_direct_only_and_does_not_expand` | 直接子节点、不递归、不改变展开状态 |
| `app::folder_tree::tests::note_paths_recognise_existing_and_virtual_folder_documents` | 路径约定、缺失笔记虚拟路径 |
| `app::folder_tree::tests::reveal_maps_a_folder_note_to_its_folder_row` | 活动笔记映射到文件夹行 |
| `app::folder_tree::tests::document_mode_survives_refresh_and_open` | 模式跨刷新/打开保留 |
| `app::folder_tree::tests::close_releases_the_tree` | 模式跨关闭保留 |
| `core::document::tests::empty_at_is_clean_and_does_not_touch_disk` | 空文档 clean、不创建文件 |
| `app::file_ops::tests::renaming_a_folder_keeps_its_same_name_note_in_sync` | 文件夹+笔记同步重命名 |
| `app::file_ops::tests::renaming_a_folder_without_a_note_only_moves_the_folder` | 无笔记只移动目录 |
| `app::file_ops::tests::renaming_a_folder_note_does_not_overwrite_an_existing_target` | 目标冲突保护 |
| `tests/m8_tab_manager.rs` 虚拟文档 3 项 | 打开不落盘、保存创建、普通缺失文件拒绝、非法 UTF-8 不降级 |
| `tests/m10_7_folder_notes.rs` 6 项 | 文件夹文档/子节点、虚拟保存、设置往返、会话恢复、UI 接线；左侧活动栏“子节点”按钮与独立图标 |
| `tests/m9_settings.rs` | 新模式 DTO 往返与旧配置默认值 |
| `app::preview::tests` 5 项 | 50 字限制/空白折叠、BOM、缺失/二进制、截断多字节、4 KiB 前缀读取 |
| `ui_bridge::children_panel_tests` 4 项 | 普通文件/空文件夹/根隐藏笔记均有面板上下文；Untitled 无上下文 |

## 4. 自动化门禁（Windows 11 x64）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo test --all-targets` | 通过：**37 个测试套件，634 passed，0 failed，19 ignored**（ignored 为既有 release 性能/手工基准） |
| `cargo build --release` | 通过 |

测试原始日志：`target/m10.7-test.log`（本地产物，不提交，需本地复跑生成）。
Clippy 日志：`target/m10.7-clippy.log`（同上）。

## 5. 手工验收状态

> 2026-12-03 补充：本节保留 2026-11-16 交付时的“尚未执行”记录；路标已于
> 2026-11-22 由项目所有者验收通过。2026-12-01 的“空白文件夹笔记不落盘”
> follow-up 由 `m10_7_folder_notes`（8 passed）、`m10_9_file_node_children`
> （2 passed）与 `file_service`（30 passed）覆盖：缺失笔记空白保存不创建、已有
> 空笔记保存后删除、标签保持路径绑定虚拟文档、最近文件不记录、提升时空笔记
> 不落盘。子节点按钮的禁用 tooltip 见
> [`windows-11-review-2026-12-03/`](../windows-11-review-2026-12-03/README.md)。

当前平台 GUI 手工脚本见路标文档第 5 节，当前**尚未执行**项目所有者复核。
待确认项：

- 文档节点模式下树层级、chevron、主行打开和统一图标；
- 底部面板开关、普通文件空状态、无子节点文件夹空状态、直接子节点、点击导航、拖动高度；
- 文件夹同名笔记隐藏与根目录笔记；
- 缺失笔记打开不创建、保存创建、非法 UTF-8 保护；
- 文件夹重命名同步笔记/标签/最近文件；
- 设置切换即时生效、旧配置默认树形；
- 800×600、150%、200% 布局与微软拼音输入。

在完成上述复核前，本路标保持“实现完成、待当前平台 GUI 手工验收”，不改为“已完成”。

## 6. 已知限制

- 只列直接子节点，不递归；
- 标题使用文件夹/文件名，不读取 H1；
- 无文件监视，外部变更需刷新；
- 非 Markdown 文件仍按 UTF-8 文本尝试打开；
- 预览只读 4 KiB 前缀、不解析 Markdown；二进制/读取失败显示为空；
- 面板开关/高度/标题列宽度不跨启动持久化；
- 本机只完成 Windows x64 自动化验证，其他平台 GUI 验证随 M9 收尾计划执行。
