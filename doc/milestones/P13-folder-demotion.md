# P13/P21 删除或移出最后子节点时还原文件节点

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（P13 2026-12-16；P21 移动扩展 2026-12-20；归档快照，状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | v1.0 后候选（P13 已并入；P21 不阻塞当前 v1.0 发布收尾） |
| 依赖 | M10.9（文件节点提升）、P12（节点变更引用同步与旧路径回退）、P17（剪切/粘贴移动）、ADR-0013/ADR-0020/ADR-0021 |
| 关联决策 | [ADR-0021](../decisions/ADR-0021-folder-demotion.md) |

## 1. 目标

删除文件夹节点的最后一个直接子节点，或把唯一子节点剪切/粘贴或拖拽移出文件夹节点后，自动把文件夹的隐藏笔记 `foo/.foo.md` 还原为同级 `foo.md` 并删除空目录 `foo/`；同时同步文档内相对引用、打开标签、最近文件/会话、目录树、快捷键选择目标与旧目录链接的兼容解析。

## 2. 范围

包含：

- **P13 删除还原**：删除节点确认后对父目录尝试还原：工作区内非根目录、目录内只剩隐藏文件夹笔记、隐藏笔记为普通文件、同级 `<folder>.md` 不存在。
- **P21 移动还原**：文件移动成功后由 `apply_moved_entry`（剪切到目录/工作区根、拖拽移动）和 `apply_pasted_note_paths`（剪切到 Markdown 文件节点子目录）调用同一还原规则；父目录仍含其他子节点/附件/目录或目标冲突时保持文件夹；复制/粘贴不移除源不还原。
- **文件系统与回滚**：隐藏笔记路径改为 `<folder>.md`，相对引用按新目录重写（提升逆过程），保留 BOM/原换行风格；非法 UTF-8/读取失败保持原字节；原子写失败回滚移动；还原目标扩展名固定 `.md`。
- **标签与界面同步**：打开标签同步（干净保持干净与历史、脏保持脏并重写未保存文本、只读标签路径同步、磁盘版本戳刷新）；最近文件、会话/恢复快照、树展开/刷新、快捷键目标更新；活动还原笔记保留源锚点重建布局；移动还原失败不回滚移动。
- **旧链接回退解析**：`foo`、`foo/`、`foo/.foo.md` 在直接路径缺失时解析到 `foo.md` 保留 fragment；直接路径优先；链接对话框、打开链接与标题建议共用。
- **失败提示**：删除还原失败显示 `Deleted, but could not restore the parent note: {error}` 并保留删除；移动还原失败显示 `Moved, but could not restore the parent note: {error}` 并保留移动；文案进入 zh_CN 翻译目录。

不包含：

- 目录内仍有附件/子目录/其他文件或同级 `foo.md` 冲突时的递归合并/清理；
- 工作区根节点还原、`.markdown` 扩展名恢复、空白隐藏笔记恢复；
- 重命名或外部工具造成的目录变化、全工作区其他文档源码改写；
- 系统回收站恢复时的自动合并或应用级撤销删除/移动。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P13-AC1 | 目录仅剩隐藏笔记时还原为 `<folder>.md` 并删除目录；相对链接/图片/引用式定义按父目录重写，BOM/CRLF 保持 | `cargo test --lib file_ops`；`cargo test --test p13_folder_demotion demoting_after_last_child_restores_file_rewrites_refs_and_keeps_fallbacks` |
| P13-AC2 | 工作区根、目录内仍有其他节点/附件/隐藏文件、隐藏笔记缺失、同级 `foo.md` 冲突时保持文件夹不变 | `cargo test --lib file_ops` |
| P13-AC3 | 非法 UTF-8 隐藏笔记保持原字节；干净/脏打开标签路径与引用同步且状态/历史保持 | `cargo test --test p13_folder_demotion demotion_syncs_a_clean_open_hidden_note_tab_and_keeps_history`、`demotion_syncs_a_dirty_hidden_note_buffer_and_saves_without_conflict` |
| P13-AC4 | 旧链接 `foo`、`foo/`、`foo/.foo.md` 直接路径缺失时回退 `foo.md` 并保留 fragment；直接路径优先、扩展名不匹配不回退 | `cargo test --lib link_service`；`cargo test --test p13_folder_demotion` |
| P13-AC5 | 删除流程接入还原同步（`rename_paths`+`sync_node_move_references`、树刷新、活动标签、恢复/会话、失败警告） | `cargo test --test p13_folder_demotion delete_flow_wires_demotion_and_restore_warning` |
| P21-AC1 | 将文件夹节点唯一子节点移出后，父隐藏笔记还原为同级 `<folder>.md`、空目录删除、相对引用恢复，文档模式树显示文件节点 | `cargo test --test p21_move_last_child_demotion moving_the_last_child_away_allows_parent_demotion_with_references_and_tree` |
| P21-AC2 | 移动唯一子节点后桥接辅助函数同步标签路径/引用、快捷键选择目标更新为还原文件、树刷新可找到文件行；仍有第二子节点时保持文件夹且无警告 | `cargo test --bin chainnote ui_bridge::folder_clipboard_tests` |
| P21-AC3 | 目录/根与 Markdown 文件节点子目录剪切粘贴路径都接入移动后还原，新增警告文案有 zh_CN 翻译 | `cargo test --test p21_move_last_child_demotion move_demotion_is_wired_for_directory_and_file_node_pastes`；`cargo test --test i18n_catalog` |
| P21-AC4 | 移动还原失败保留移动并只显示类型化警告；复制不触发还原；既有 P13 删除还原、P17–P20 剪贴板/快捷键不回归 | `cargo test --test p13_folder_demotion`；`cargo test --test p17_folder_clipboard`；`cargo test --test p20_folder_shortcuts`；`cargo test --all-targets` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib file_ops
cargo test --lib link_service
cargo test --lib reference_sync
cargo test --test p12_node_reference_sync
cargo test --test p13_folder_demotion
cargo test --test p21_move_last_child_demotion
cargo test --bin chainnote ui_bridge::folder_clipboard_tests
cargo test --test i18n_catalog
cargo test --all-targets
```

## 5. 自动化测试与边界

- 测试与门禁需执行通过；自动化测试覆盖 P13/P21 验收项。
- 删除/移动最后子节点后的还原条件与失败警告见 `doc/known-limitations.md` 第 5 节与 `doc/user-guide.md` 第 8 节。
- 文件结构剪贴板与快捷键范围见同目录 [P17–P20 文件结构剪贴板、系统剪贴板互通与快捷键](P17-folder-clipboard.md)。
