# M10.9 文件节点与子节点创建 — 证据

> 日期：2026-11-17
>
> 状态：实现完成，自动化门禁通过；Windows GUI 手工验收待项目所有者。
>
> 规范：[`doc/milestones/M10.9-file-node-children.md`](../../milestones/M10.9-file-node-children.md)
>
> 决策：[`ADR-0013`](../../decisions/ADR-0013-file-node-children.md)

## 1. 交付摘要

- 普通 Markdown 文件首次创建子节点时提升：

```text
foo.md  ->  foo/.foo.md + foo/bar.md
```

- 文件右键“新建子节点…”与子节点面板 `+` 均可触发；
- 第一次创建只使用现有名称对话框，不额外显示路径转换说明；
- 目标文件夹已存在且没有隐藏笔记时直接采用，保留已有子节点；
- 已有 `foo/.foo.md` 或同名子节点时拒绝，源文件保持原位；
- 附件保持叶子节点；`.markdown` 源文件提升为规范隐藏 `.md` 笔记；
- 提升与创建在 `app::file_ops::create_child_note` 中完成，失败回滚源文件和新目录；
- 标签、最近文件、会话和文件夹树路径同步。

## 2. 代码位置

| 文件 | 改动 |
| --- | --- |
| `src/app/file_ops.rs` | `create_child_note`、`note_folder_path`、提升/回滚、名称预校验、子节点创建 |
| `src/ui_bridge/mod.rs` | 文件菜单与子节点面板入口、创建确认、标签/最近文件/树刷新、目标标签冲突检查 |
| `ui/app-window.slint` | “新建子节点…”菜单项、子节点面板 `+`、可创建状态属性 |
| `tests/m10_9_file_node_children.rs` | 文件提升与已有文件夹采用 |
| `tests/m10_5_folder_operations.rs` | 文件树菜单 UI 接线 |
| `tests/m10_7_folder_notes.rs` | 子节点面板 UI 接线 |

## 3. 自动化门禁

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

上述命令均通过。Windows GUI 手工验收尚未执行，步骤见里程碑第 5 节。
