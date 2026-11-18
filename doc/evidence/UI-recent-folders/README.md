# 更多操作：最近文件夹（M10 follow-up）

> 状态：已完成；项目所有者 Windows GUI 手工验收通过（2026-11-20）
>
> 日期：2026-11-20
>
> 平台：Windows 11 x64（开发机）

## 1. 范围

把 `更多操作` 溢出菜单中的“最近文件”分组改为“最近文件夹”：

- 成功打开文件夹（文件对话框、`Ctrl+Shift+K`、Reopen）后，把工作区根目录记录为
  最新条目；统一走 `app::recent_files::RecentFiles` 的平台感知去重，最多保留 10 条
  （受 `recent.max` 设置约束）；
- 菜单显示完整文件夹路径，点击后重新打开该工作区并展开文件结构；文件结构当前
  隐藏时自动显示；
- 启动时清理已不存在的文件夹条目，并在错误条提示清理数量；
- 重命名/移动目录时按路径前缀同步最近文件夹；删除目录时移除受影响的条目；
- `SessionDto` 新增 `recent_folders`（`#[serde(default)]`），旧会话缺少该字段时
  降级为空列表；最近文件字段继续保留以兼容旧会话，但不再出现在菜单中；
- 不支持网络路径、远程挂载或文件夹监视；最近文件夹只保存路径，不读取或缓存正文。

## 2. 交互与数据流

1. `open_workspace_folder` 成功打开目录后调用
   `TabManager::record_recent_folder`，随后 `refresh_recent` 更新 Slint
   `recent-folders` 模型；
2. 点击菜单条目触发 `recent-folder-selected(index)`；桥接层校验目标仍是目录，
   缺失时移除条目并提示“最近文件夹不存在”，否则复用 `open_workspace_folder`；
3. 菜单“清除最近文件夹”只清空文件夹列表，不删除磁盘目录；
4. 关闭窗口/`save_session` 把列表写入会话；下次启动通过
   `session::recent_folders_from` 恢复，再经 `remove_missing_recent_folders` 清理。

## 3. 自动化证据

已执行（结果见 [`automated.txt`](automated.txt)）：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release --test large_file
```

新增/更新测试：

- `src/app/recent_files.rs`：
  `missing_folders_are_removed_and_existing_folders_kept`，并让缺失清理通过唯一的
  `remove_missing_where` 路径实现；
- `tests/m8_tab_manager.rs`：`recent_folders_record_newest_first_with_limit`、
  `missing_recent_folders_are_removed_and_returned`；
- `tests/m8_session.rs`：`recent_folders_roundtrip_through_the_session_dto`；
- `tests/m10_folder_sidebar.rs`：`overflow_menu_lists_recent_folders_not_files`，
  静态锁定“最近文件夹”文案、回调/属性接线并反向禁止旧的 `recent-files` 钩子；
- `tests/m10_5_folder_operations.rs`、`tests/m10_6_folder_drag_move.rs` 继续覆盖
  文件夹重命名/移动/删除时的路径同步。

## 4. 手工验收清单（项目所有者已通过）

1. 打开文件夹 A、再打开文件夹 B，打开 `更多操作`：列表应依次显示 B、A；
2. 点击 A：文件结构切换为 A，侧边栏可见，菜单关闭；
3. 清除最近文件夹后重新打开菜单：显示“暂无最近文件夹”；
4. 在系统文件管理器中删除 A，重启应用后打开菜单：A 不再出现，错误条提示
   已移除 1 个不存在的路径；
5. 重命名 B 后打开菜单：条目显示新路径；点击仍能打开重命名后的工作区。
