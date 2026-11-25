# 点前缀文件展示（M10.7 follow-up）

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 日期：2026-11-20
>
> 平台：Windows 11 x64（开发机）
>
> 决策：[ADR-0012 第 5 节修订](../../decisions/ADR-0012-hidden-folder-notes.md)

## 1. 范围

文件结构树与底部子节点面板不再隐藏所有 `.` 开头条目：

- 扫描器只跳过**当前文件夹自己的保留笔记** `<folder>/.<folder-name>.md`；
- 根目录同理，只隐藏 `<root>/.<root-name>.md`（盘符根没有文件名，也就没有笔记）；
- 其他点前缀文件/目录（`.gitignore`、`.draft.md`、`.config/` 等）按普通节点
  显示、排序、展开、打开和预览；
- 树形模式与文档节点模式行为一致；`children_of`（底部面板）复用同一扫描规则；
- 文件夹笔记的路径约定、打开/保存、重命名同步、标签/最近文件/会话映射不变；
- 右键菜单的“新建子节点”可用性改用 `file_ops::note_folder_path`，与
  `create_child_note` 使用同一规则：点前缀笔记和附件不再显示可用但点击失败；
- 新建/重命名/拖拽移动允许点前缀名称；`file_ops` 通过
  `folder_tree::is_folder_note_name` 拒绝占用当前文件夹自己的保留笔记名
  `.<folder-name>.md`（文件和目录同一规则）；

未改动：

- `normalize_name` 仍拒绝 `.` 与 `..`；
- 用户显式打开点文件一直允许（文件对话框、命令行、最近文件、会话恢复）；
- 会话、最近文件、查找、图片缓存和原子保存格式。

已知边界：

- 原子保存临时文件仍使用同目录 `.chainnote-tmp-*`。正常保存由
  `TemporaryFileGuard` 清理，保存过程不会触发目录重扫；崩溃残留会作为普通
  点文件显示；
- `.git` 等外部工具目录现在可见，展开后仍受单目录 2000 项上限约束；
- 点前缀文件和目录可以正常新建/重命名/移动；仅在目标父文件夹内拒绝占用
  `.<folder-name>.md`；
- 点前缀笔记不能通过“新建子节点”提升为文件夹节点（与附件一致）。

## 2. 自动化证据

完整输出见 [`automated.txt`](automated.txt)，执行：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

本次 `target/release/chainnote.exe` 被运行中的实例占用，release 门禁改用
`cargo build --release --target-dir target/gate-release` 完成，输出已记录在
`automated.txt` 末尾。

新增/更新测试：

- `src/app/folder_tree.rs`：
  - `rows_list_directories_first_and_include_every_visible_file`：`.hidden.md`
    现在作为普通文件显示；
  - `only_the_reserved_folder_note_is_hidden_from_the_tree`：根笔记与文件夹自身
    笔记隐藏，`.other.md`、`.draft.md`、`.gitignore`、`.trash/` 均可见，
    `children_of` 一致，点目录可展开；
  - `is_folder_note_name` 的正例/反例断言；
  - 原有文档节点模式/根笔记/大小写变体笔记测试保持通过；
- `src/app/file_ops.rs`：
  - `dot_prefixed_names_are_allowed_except_the_folder_note`：点文件/文件夹可建，
    `.notes.md`/`.notes`（补 `.md` 后）/点目录被拒，同名在别的文件夹可用；
  - `rename_allows_dot_names_but_not_the_folder_note`：点文件名/文件夹名可改，
    保留名与拖拽落入保留名被拒；
  - `creating_a_child_rejects_the_new_folder_note_name`：提升前拒绝子节点保留名；
  - 非法名称测试移除点前缀用例，保留 `.`/`..`、字符、保留名、结尾点；
- `src/app/node_title.rs`：`.`/`..` 标题不再拼接后缀，交给 `file_ops` 按
  相对名称拒绝；
- `tests/m10_7_folder_notes.rs`：文件夹自身笔记仍不出现在树与直接子节点，
  `.draft.md` 作为普通子节点显示；
- `src/ui_bridge/mod.rs`：定位按钮对隐藏文件夹笔记仍返回
  `NoVisibleRow`；文件夹菜单的子节点可用性使用统一路径规则。

## 3. 当前平台 GUI 手工验收脚本

1. 准备工作区：`notes/.notes.md`、`notes/.draft.md`、`notes/one.md`、
   `.gitignore`、`.config/a.md`、根目录 `.<根目录名>.md`；
2. 打开文件夹，确认树中只缺少 `.<根目录名>.md` 与 `notes/.notes.md`，其余
   点文件/目录正常显示；
3. 展开 `notes` 与 `.config`，确认排序、标题（`.draft`、`.gitignore`）和
   chevron 行为与普通节点一致；
4. 打开 `.draft.md`、`.gitignore`，确认标签标题、面包屑、保存与最近文件正常；
5. 在树形/文档节点两种模式下重复 2–4；
6. 右键 `notes` 行选择“打开”，确认仍打开隐藏文件夹笔记；
7. 右键 `.draft.md`，确认“新建子节点”不可用；将其重命名为 `.draft2.md`
   应成功；在 `notes` 内尝试新建/重命名为 `.notes.md`，应提示保留名称；
8. 新建 `.scratch` 文件应生成 `.scratch.md` 并正常显示；新建 `.cache` 文件夹
   应正常显示与展开。
