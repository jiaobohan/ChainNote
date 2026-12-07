# ADR-0003: 原子保存策略

| 项目 | 内容 |
| --- | --- |
| 状态 | 已接受 |
| 日期 | 2026-11-02 |
| 决策门 | G3 保存策略 |
| 关联 | M1 文档核心与文件读写 |

## 背景

ChainNote 直接编辑用户本地 Markdown 文件。保存过程中若崩溃、断电或替换失败，绝不能
把原文件截断成空文件或半截内容。必须同时覆盖 Windows、macOS、Linux，并能在
三平台 headless 测试中验证（三平台 CI 按 2026-11-02 变更暂缓，M9 前补齐）。

M1 的约束：

- 临时文件必须与目标在同一目录，保证替换不跨文件系统；
- 不允许 `File::create(target)` 直接截断写；
- 失败时删除临时文件，目标文件字节保持不变；
- 失败语义必须可测试，不能依赖“`rename` 通常可用”的假设。

## 决策

采用**同目录临时文件 + 同步 + 原子替换**：

1. `app::file_service::write_atomic` 先检查目标：
   - 目标是目录 → `FileError::IsDirectory`；
   - 目标只读 → `FileError::ReadOnly`；
   - 父目录不存在 → 由临时文件创建失败返回类型化错误，不自动建目录。
2. 使用 `create_new(true)` 在目标同目录创建唯一临时文件
   （`.chainnote-tmp-<文件名>-<pid>-<counter>-<nonce>`），避免覆盖已有临时文件。
3. 写入完整内容；若目标已存在，把原权限复制到临时文件；调用 `sync_all` 同步内容和
   元数据，然后关闭文件句柄。
4. 平台替换：
   - **Windows**：`MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`；
   - **macOS/Linux**：同目录 `std::fs::rename`，随后 best-effort 同步父目录；
   - 其他平台：同目录 `rename`。
5. 任一步失败：`TemporaryFileGuard` 删除临时文件并返回类型化 `FileError`；目标文件
   保持原字节。
6. 只有替换成功后，调用方（M3 的 `EditorController`）才执行
   `Document::mark_saved()` / `mark_saved_as()`。

## 失败与边界语义

- Windows 的只读目标会在临时文件创建前被拒绝，避免 `MoveFileExW` 失败后留下不确定
  状态；Unix 同样拒绝只读目标，保持三平台行为一致。
- macOS/Linux 的目录同步失败发生在替换成功之后，此时返回“保存失败”会与磁盘内容
  矛盾，因此目录同步为 best-effort，文件内容同步失败仍返回错误。
- 符号链接：替换的是链接路径本身（链接会被普通文件替换），v0.1 不保证跟随链接；
  作为已知限制记录。
- 临时文件命名保留原文件名，便于故障现场识别；成功/失败路径均由 guard 清理。

## 后果

正面：

- 保存失败不会破坏原文件，且测试可以注入替换失败验证清理路径；
- 三平台使用同一套文件服务 API，平台差异集中在 `app::platform::fs`；
- 权限位在 Unix 上得以保留。

代价：

- 保存需要一次完整复制 + fsync，1 MB 文件仍远低于性能目标；
- 只读文件在 Unix 上也会被拒绝，即使用户对目录有写权限；
- 极端情况下（进程被强杀）可能留下临时文件，M8/M9 可增加启动清理策略。

## 证据

- `tests/file_service.rs`：
  - `atomic_save_replaces_existing_file_without_leaving_temporaries`
  - `repeated_saves_do_not_leave_temporaries`
  - `save_to_read_only_file_fails_and_keeps_original_bytes`
  - `save_document_failure_keeps_path_and_dirty_state`
  - `save_document_as_failure_keeps_old_path_and_bytes`
  - `save_document_without_path_returns_no_path_and_keeps_dirty`
  - `save_document_as_updates_path_only_on_success`
  - `save_to_directory_fails_and_leaves_no_temporaries`
  - `document_state_is_unchanged_when_save_fails`
- `src/app/file_service.rs` 单元测试：
  - `injected_replace_failure_keeps_original_and_removes_temp`
  - `temporary_file_is_created_next_to_target_and_replaced`
- 字节级记录：`doc/evidence/fixtures/m1-byte-level.txt`
- 本地命令输出：`doc/evidence/behavior/m1-windows-local-verification.txt`
