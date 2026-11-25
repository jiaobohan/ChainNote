# M10.9 文件节点与子节点创建 — 证据

> 日期：2026-11-17
>
> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 规范：[`doc/milestones/M10.9-file-node-children.md`](../../milestones/M10.9-file-node-children.md)
>
> 决策：[`ADR-0013`](../../decisions/ADR-0013-file-node-children.md)

## 1. 交付摘要

- 文件与文件夹行共用一套节点右键菜单（打开、新建子节点、新建同级节点、默认应用、
  文件管理器、复制、刷新、重命名、删除、关闭标签页）；
- 文件结构空白区同步节点菜单动作，根节点不显示重命名/删除/新建同级节点；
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
| `src/ui_bridge/mod.rs` | 统一节点菜单与空白区菜单、子节点/同级节点入口、创建确认、标签/最近文件/树刷新、目标标签冲突检查 |
| `ui/app-window.slint` | 统一节点菜单、新建子节点、子节点面板 `+`、可创建状态属性 |
| `tests/m10_9_file_node_children.rs` | 文件提升与已有文件夹采用 |
| `tests/m10_5_folder_operations.rs` | 统一节点菜单、同级节点与空白区菜单 UI 接线 |
| `tests/m10_7_folder_notes.rs` | 子节点面板 UI 接线 |

## 3. 自动化门禁

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

上述命令均通过。当前平台 GUI 手工验收尚未执行，步骤见里程碑第 5 节。
