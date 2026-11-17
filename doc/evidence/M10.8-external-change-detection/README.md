# M10.8 外部修改检测与保存保护 — 证据

> 日期：2026-11-20
>
> 状态：实现与自动化验证完成；Windows GUI 手工验收待项目所有者。
>
> 规范：[`doc/milestones/M10.8-external-change-detection.md`](../../milestones/M10.8-external-change-detection.md)

## 1. 交付摘要

- 标签切换、点击当前标签、打开已打开路径时检查 `mtime + len`；
- 干净文档自动重载，保留光标/滚动/`Wysiwyg`/`Source`/只读状态；
- 脏文档弹窗选择“重新加载 / 保留本地修改 / 取消”；
- 普通保存、关闭流程保存、待执行动作保存统一经过保存前检查；
- 保存冲突提供“覆盖保存 / 另存为… / 取消”；
- 文件删除/metadata 不可读时保留缓冲区并显示提示；
- 重载或丢弃本地修改后删除该标签的恢复快照；
- 外部修改对话框显示期间拒绝标签切换、关闭和新建/打开命令。

## 2. 代码位置

| 文件 | 改动 |
| --- | --- |
| `src/app/file_service.rs` | `FileStamp`、`DiskVersion`、`read_with_stamp`、`disk_version`、`SaveError::ExternalChange` |
| `src/app/editor_controller.rs` | 磁盘基线、`check_external_change`、`reload_from_disk`、`keep_local_changes`、保存保护/强制保存 |
| `src/app/tab_manager.rs` | `save_active_force`、`close_save_force`、`CloseStep::ExternalChange` |
| `src/ui_bridge/mod.rs` | 激活时检测、外部修改/保存冲突对话框状态与回调、重载后重建、关闭流程接入 |
| `ui/app-window.slint` | 外部修改对话框与动态按钮标签 |
| `tests/editor_controller.rs` | 检测/重载/保存保护/删除/虚拟笔记 6 项 |
| `tests/m8_tab_manager.rs` | 标签保存与关闭流程 3 项 |
| `tests/m10_8_external_change.rs` | 外部修改对话框与桥接/控制器/标签层接线 |
| `examples/spike_wysiwyg_editor.rs` | 适配新增的 `UnsavedResolution` 分支 |

## 3. 自动化门禁（Windows 11 x64）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo test --all-targets` | 通过：**38 个测试套件，665 passed，0 failed，19 ignored**（ignored 为既有 release 性能/手工基准） |
| `cargo build --release` | 通过 |

测试日志：[`target/m10.8-test.log`](../../../target/m10.8-test.log)（本地产物，不提交）。
Clippy 日志：[`target/m10.8-clippy.log`](../../../target/m10.8-clippy.log)。

## 4. 手工验收状态

Windows GUI 手工脚本见路标文档第 5 节，当前**尚未执行**项目所有者复核。
`target/release/chainnote.exe fixtures/files/lf.md` 已启动并保持运行 8 秒，无启动 panic；
涉及外部修改、对话框和 IME 的交互步骤仍需项目所有者手工复核。
在完成复核前，本路标保持“实现完成、待 Windows GUI 手工验收”。

## 5. 已知限制

- 无文件监视/定时轮询：停留在当前标签且不点击、不保存时不会自动刷新；
- 只比较 `mtime + len`，不计算内容哈希；
- 不做差异合并；
- 文件夹树、子节点摘要和图片缓存仍按原策略手动刷新；
- 保存检查与原子替换之间仍存在极小 TOCTOU 窗口。
