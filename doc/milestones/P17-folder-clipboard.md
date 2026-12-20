# P17–P20 文件结构剪贴板、系统剪贴板互通与快捷键

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（P17–P20，2026-12-20；P20 Delete 删除快捷键扩展 2026-12-20；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（v1.0 之后；不改变 v1.0 范围与发布门禁） |
| 依赖 | M10.5、M10.6、M10.9、ADR-0013、ADR-0029 |
| 关联决策 | [ADR-0029](../decisions/ADR-0029-folder-clipboard.md) |

## 1. 目标

为文件结构提供完整的本地文件剪贴板能力：进程内复制/剪切/粘贴、Markdown 文件节点子节点粘贴与节点提升、系统文件管理器复制 → 应用内粘贴（仅复制）、应用内复制 → 系统文件管理器粘贴（仅复制），以及文件结构 `Primary+C/X/V` 与 `Delete` 快捷键；所有操作复用统一校验、编号、回滚、删除确认与路径同步规则，不影响文本编辑器和 IME。

## 2. 范围

包含：

- **内部剪贴板与菜单（P17）**：`app::file_ops::FileClipboard`/`ClipboardAction` 保存源路径与复制/剪切意图，`ui_bridge::Shared` 持有进程内状态；节点右键菜单提供复制/剪切/粘贴，工作区根只提供粘贴；粘贴目标为文件夹、工作区根、Markdown 文件节点（子节点提升）或叶子文件所在父目录。
- **复制与剪切规则**：`copy_entry` 经 `file_service::copy_file_to_new` 逐字节复制，递归文件夹并保留空目录；同名自动 `stem-N.ext`/`name-N`；复制文件夹顶层改名时同步重命名自身隐藏笔记；拒绝符号链接/特殊条目、自身/子目录复制、目标保留笔记名；递归失败回滚新建目标。剪切复用 `check_move`/`move_entry` 规则且不覆盖，成功后清空内部剪贴板，复制保留以连续粘贴。
- **文件节点子节点粘贴**：`paste_into_note`/`paste_copies_into_note` 将可提升的 Markdown 文件节点（非点前缀 `.md`/`.markdown`）提升为 `<stem>/.<stem>.md` + `<stem>/`，粘贴项放入其子目录并重写目标笔记自身相对引用；粘自身/目标隐藏笔记冲突/后续失败回滚提升与已粘贴条目；空白隐藏笔记成功后清理。
- **系统 → 应用（仅复制，P18）**：`app::platform::clipboard::read_file_list` 统一读取系统文件列表（WYSIWYG 图片粘贴共用）；`paste_copies`/`paste_copies_into_note` 支持多文件/文件夹、去重、全部源预校验、同名编号、失败回滚与文件节点一次提升；系统剪切标记忽略，源文件不移动/删除。
- **内部/系统来源优先级**：应用内 Copy/Cut 记录系统文件列表快照 `os_file_clipboard_snapshot`；系统列表变化或无内部剪贴板时使用系统来源并清除旧内部剪贴板，相同快照保留内部 Cut，系统列表缺失时使用内部剪贴板；菜单在任一来来源有文件时显示粘贴。
- **应用 → 系统（仅复制，P19）**：`app::platform::clipboard::write_file_list` 通过 `arboard` 发布单个源路径，Windows 资源管理器/Debian 13 文件管理器可粘贴副本；仅 Copy 调用，Cut 不写入系统剪贴板/剪切标记；写入失败保留内部剪贴板并错误提示，写入后回读系统列表更新快照。
- **快捷键（P20）**：点击文件/文件夹行、展开箭头、根标题、文件结构下方空白处（选择工作区根）或打开节点右键菜单后激活树快捷键状态；`Primary+C/X/V`（无 Shift/Alt）复用菜单动作，根节点仅支持粘贴；`Delete`（无 Control/Shift/Alt）触发与右键“Delete…”共享的 `request_folder_delete` 确认流程（未保存修改拦截、回收站确认对话框、受影响干净标签关闭与父节点还原），根节点无操作且不修改编辑区；修饰键事件忽略，其他按键/编辑区点击/标签切换/大纲/子节点面板/文本编辑退出状态并恢复文本快捷键；菜单项显示 `Ctrl+C/X/V`/`Delete` 提示；选择路径随重命名/移动重绑定，删除/新工作区/关闭菜单清除。
- 统一抽取 `apply_moved_entry`、`apply_pasted_note_paths`、`apply_copied_paths` 同步标签、最近文件、树展开/刷新、布局重建、恢复与会话；错误文案、用户指南、已知限制、ADR 与路标同步。

不包含：

- 系统文件管理器剪切到应用内、或应用内 Cut 写入系统剪切标记/移动源文件；
- 系统剪贴板文件列表的未来版本格式扩展、覆盖确认/冲突对话框、进度条/取消、跨设备剪切复制+删除回退；
- 应用内多选/批量、拖拽复制、文件操作撤销、F2 或文件树方向键导航；
- 复制时重写文档内相对引用（仅文件节点提升时重写被提升目标笔记自身引用）；符号链接/特殊条目/UNC/设备/远程路径复制。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P17-AC1 | 复制文件保留字节（含 BOM/CRLF/非 UTF-8），同目录连续复制自动使用 `note-2.md`/`note-3.md`，空闲目录保留原名且源不变 | `cargo test --test p17_folder_clipboard copy_entry_preserves_bytes_and_uses_numbered_names` |
| P17-AC2 | 递归复制文件夹保留子目录/空目录/附件字节；顶层改名同步隐藏笔记；同目录同名使用 `docs-2` | `cargo test --test p17_folder_clipboard copying_a_folder_keeps_children_and_renames_the_top_level_folder_note` |
| P17-AC3 | 拒绝复制自身/子目录、缺失源、非目录目标、保留笔记名；符号链接拒绝并回滚部分副本 | `cargo test --test p17_folder_clipboard copy_rejects_invalid_targets_and_the_reserved_folder_note`；`cargo test --test p17_folder_clipboard copy_rolls_back_a_folder_when_a_nested_symlink_is_encountered`（Unix）/`cargo test --all-targets` |
| P17-AC4 | 复制剪贴板可连续粘贴并编号；剪切移动并移除源；同父目录/同名拒绝且不覆盖 | `cargo test --test p17_folder_clipboard paste_copy_reuses_the_clipboard_and_cut_moves_with_existing_move_rules` |
| P17-AC5 | 剪切文件夹后打开标签、最近文件、树展开/路径同步，正文与脏状态不变 | `cargo test --test p17_folder_clipboard cut_paste_syncs_open_tabs_recent_files_and_tree_like_drag_move` |
| P17-AC6 | 节点菜单含复制/剪切/粘贴，根菜单只含粘贴；文件行目标解析；桥接接线/翻译；文件节点粘贴提升/回滚/引用与标签同步；打开标签脏状态保持 | `cargo test --test p17_folder_clipboard folder_context_menu_exposes_copy_cut_paste_and_translations`、`pasting_into_a_note_file_promotes_it_and_places_the_entry_as_a_child`、`cutting_into_a_blank_note_promotes_it_without_keeping_a_blank_hidden_note`、`failed_child_paste_rolls_back_the_promotion_and_rejects_self_targets`、`child_paste_promotion_syncs_open_tabs_and_relative_references`；`cargo test --bin chainnote ui_bridge::folder_clipboard_tests`；`cargo test --test i18n_catalog` |
| P18-AC1 | 系统文件列表读取保留顺序、过滤空路径、错误类型化；实现集中在 `app::platform::clipboard` | `cargo test --lib app::platform::clipboard` |
| P18-AC2 | 多源 `paste_copies` 复制文件/目录到目标、源不动、重复源去重、同名 `-2`；全部源预校验与失败/符号链接回滚 | `cargo test --test p18_system_clipboard_paste paste_copies_copies_multiple_files_and_folders_without_touching_sources`、`paste_copies_validates_all_sources_before_copying_anything`、`paste_copies_rolls_back_earlier_copies_when_a_later_source_fails`（Unix）/`cargo test --all-targets` |
| P18-AC3 | `paste_copies_into_note` 多条目一次提升目标、重写引用、目录模式显示子节点；自身/冲突拒绝与失败回滚提升 | `cargo test --test p18_system_clipboard_paste paste_copies_into_note_promotes_once_and_rewrites_references`、`paste_copies_into_note_rejects_self_conflicts_without_changing_target`、`paste_copies_into_note_rolls_back_promotion_and_children_on_failure`（Unix）/`cargo test --all-targets` |
| P18-AC4 | 系统来源仅复制，不读取剪切标记，源文件不动；内部/系统快照优先级正确并清除旧内部剪贴板；系统→应用接线与翻译 | `cargo test --bin chainnote ui_bridge::folder_clipboard_tests newer_system_file_lists_override_internal_clipboard_but_same_snapshot_keeps_cut`；`cargo test --test p18_system_clipboard_paste system_clipboard_paste_is_wired_and_translated` |
| P19-AC1 | 平台写入接口传递路径、错误类型化、空列表返回 `NoFiles` 且不触碰剪贴板 | `cargo test --lib app::platform::clipboard` |
| P19-AC2 | 应用内 Copy 发布单个源路径并回读快照；Cut 不调用系统写入；写入失败保留内部 Copy；菜单/快捷入口与翻译接线 | `cargo test --bin chainnote ui_bridge::folder_clipboard_tests internal_copy_publishes_system_files_but_cut_does_not`；`cargo test --test p19_app_copy_to_system_clipboard` |
| P20-AC1 | 快捷键仅接受无 Shift/Alt 的 Primary+C/X/V；修饰键事件不清除选择；选择目标重命名/移动重绑定，删除/路径清除，空白处选择工作区根 | `cargo test --bin chainnote ui_bridge::folder_clipboard_tests` |
| P20-AC2 | 节点菜单显示 Ctrl+C/X/V/Delete 提示，根菜单只显示 Ctrl+V；快捷键处理早于 Linux IME；桥接目标/活跃状态/菜单动作复用接线存在 | `cargo test --test p20_folder_shortcuts` |
| P20-AC3 | 无 Control/Shift/Alt 的 Delete（Slint 文本 `\u{7f}`）映射为删除动作，Backspace 与含修饰键 Delete 不触发；选中节点后 Delete 复用右键删除确认入口，根节点无操作且不修改编辑区 | `cargo test --bin chainnote ui_bridge::folder_clipboard_tests`；`cargo test --test p20_folder_shortcuts` |
| 回归-AC3 | P13 删除/移动还原、P9 模式切换、编码、会话、恢复、图片与文件服务测试不回归；通用质量门禁通过 | `cargo test --test p13_folder_demotion`；`cargo test --test p9_non_markdown_source`；`cargo test --all-targets`；`scripts/check.sh` / `scripts/check.ps1` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib app::platform::clipboard
cargo test --bin chainnote ui_bridge::folder_clipboard_tests
cargo test --test p17_folder_clipboard
cargo test --test p18_system_clipboard_paste
cargo test --test p19_app_copy_to_system_clipboard
cargo test --test p20_folder_shortcuts
cargo test --test p13_folder_demotion
cargo test --test p9_non_markdown_source
cargo test --test i18n_catalog
cargo test --all-targets
```

## 5. 边界记录

- 内部剪贴板只保存路径与复制/剪切意图，不读取/缓存文件内容；复制按磁盘当前字节，源文件被外部重命名/移动/删除后粘贴返回类型化缺失/冲突错误；应用重启不保留内部剪贴板。
- 系统→应用仅复制，系统剪切标记忽略；系统→应用支持多文件/文件夹、去重、预校验、失败回滚，不提供进度/取消/大小上限/覆盖/UNC/设备/远程路径/符号链接；文件列表读取受桌面环境对 `arboard` 暴露情况约束。
- 应用→系统仅复制，Cut 不写入系统剪贴板或剪切标记；写入失败内部剪贴板仍可用并显示错误；快照采用系统回读列表，保证 P18 来源优先级；Windows `CF_HDROP` 仅复制语义，Debian 13 Wayland/KDE 需验证桌面剪贴板桥。
- 文件结构快捷键作用于最近点击/展开/右键节点（空白处选择根，根仅粘贴，Delete 对根无操作），无持久树焦点/方向键导航；点击编辑区、输入、切换标签、点击大纲/子节点面板后恢复文本快捷键；Delete 复用右键删除确认对话框，不跳过确认直接删除；不完全支持 F2/多选/批量/撤销。
- 完整限制见 `doc/known-limitations.md` 第 5 节。
