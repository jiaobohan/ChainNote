# M10.7 follow-up — 隐藏文件夹笔记证据

> 日期：2026-11-17
>
> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 规范：[`doc/milestones/M10.7-folder-documents.md`](../../milestones/M10.7-folder-documents.md)
>
> 决策：[`ADR-0012`](../../decisions/ADR-0012-hidden-folder-notes.md)

## 1. 变更

- 普通子文件夹与工作区根目录统一使用 `<folder>/.<folder-name>.md`；
- 扫描器按 `.` 前缀跳过隐藏文件夹笔记，文档节点模式和树形模式都不再把它显示为子项；
- `folder_note_path`、`root_note_path`、`folder_node_for_document` 共用同一隐藏路径规则；
- 文件夹重命名同步隐藏笔记、标签和最近文件路径；
- 树形模式文件夹右键新增“打开”，避免隐藏笔记不可达；
- 旧可见路径 `<folder>/<folder-name>.md` 不再识别为文件夹笔记。

## 2. 覆盖

- `src/app/folder_tree.rs`：隐藏路径、根目录复用、路径映射、扫描跳过、文档模式与树形模式；
- `src/app/file_ops.rs`：隐藏文件夹笔记事务式重命名；
- `tests/m10_7_folder_notes.rs`：隐藏笔记在两种模式均不出现在直接子节点；
- `tests/m8_tab_manager.rs`：缺失隐藏笔记的虚拟文档与首次保存；
- `tests/m10_5_folder_operations.rs`：树形模式“打开”UI 接线；
- 文档：ADR-0012、ADR-0010/0011 后续说明、M10.7、README、roadmap、CHANGELOG。

## 3. 自动化门禁

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

上述命令均通过。当前平台 GUI 手工验收尚未执行，包括：

1. `notes/.notes.md` 在树形和文档节点模式下均不出现在子节点；
2. 文档节点模式点击 `notes` 打开 `notes/.notes.md`；
3. 树形模式右键 `notes` 选择“打开”；
4. 新建缺失笔记、删除后恢复、重命名 `notes` → `notes2` 时路径同步；
5. 800×600、150%/200% 与微软拼音输入回归。
