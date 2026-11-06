# M8 证据：多标签、最近文件、会话与崩溃恢复

- 日期：2026-11-05
- 平台：Windows 11 x64（开发机）
- 构建：`cargo build` / `cargo build --release`
- 结论：M8-AC1–M8-AC13 通过；三平台验证按计划推迟到 M9 前。
- 对应路标：[`doc/milestones/M8-tabs-session.md`](../../milestones/M8-tabs-session.md)

## 1. 自动化证据

| 证据 | 内容 |
| --- | --- |
| `quality-gate.txt` | `scripts/check.ps1`：fmt、clippy `-D warnings`、`cargo test --all-targets`、release build、release large_file；最后输出 `All quality gates passed.` |
| `tests/m8_tab_manager.rs` | 17 项：标签独立文档/历史/模式、重复路径、命令行顺序/去重/缺失、单标签与窗口关闭的 Save/Discard/Cancel、保存失败中止、Save As 冲突、最近文件上限/去重/缺失清理、视图状态与空管理器不变量 |
| `tests/m8_session.rs` | 8 项：会话往返（标签/活动索引/光标/滚动/模式）、缺失/重复路径降级、损坏/未知版本、窗口边界、未保存正文不进入会话、最近文件可单独恢复 |
| `tests/m8_recovery.rs` | 9 项：仅脏标签快照、恢复为脏标签并删除旧快照、同路径替换、磁盘冲突提示、7 天清理且不动无关文件、清理仅限 `recovery-*`、时间格式化、BOM/换行元数据 |

本次门禁结果（摘录）：

```text
cargo test --all-targets
  lib: 129 passed
  main/preview: 10 passed
  editing_commands: 26 passed
  editor_controller: 20 passed
  file_service: 24 passed
  large_file: 1 passed
  m7_navigation_formatting: 14 passed
  m8_recovery: 9 passed
  m8_session: 8 passed
  m8_tab_manager: 17 passed
  markdown_model: 7 passed
  markdown_preview: 7 passed
  wysiwyg_editing: 7 passed
  wysiwyg_roundtrip: 5 passed
All quality gates passed.
```

`m7_performance`、`markdown_performance`、`search_performance`、`wysiwyg_performance`
仍按既有约定只作为手动 release 基准，不在默认门禁中运行。

## 2. 验收项映射

| 验收项 | 证据 |
| --- | --- |
| M8-AC1 标签状态互不串扰 | `tests/m8_tab_manager.rs` 的独立文档/历史/模式测试；`tab-state-independent.png` |
| M8-AC2 每标签独立历史/光标/滚动/模式 | `tabs_keep_independent_documents_history_and_mode`、`view_state_is_stored_per_tab`、会话往返测试 |
| M8-AC3 重复路径切到已有标签 | `duplicate_paths_activate_the_existing_tab` |
| M8-AC4 关闭 Save/Discard/Cancel | `close_single_tab_honors_cancel_discard_and_save`、`window_close_prompts_each_dirty_tab_and_keeps_tabs`；`close-prompt.png` |
| M8-AC5 Save 失败中止 | `close_window_cancel_and_save_failure_abort_the_whole_flow` |
| M8-AC6 最近文件去重/上限/缺失 | `recent_files_record_and_limit`、`missing_recent_files_are_removed_and_returned` |
| M8-AC7 会话路径/活动标签/光标/滚动/模式 | `session_roundtrip_preserves_tabs_cursor_mode_and_view`、`session.json`、`session-restored.png` |
| M8-AC8 会话损坏/版本/缺失降级 | `corrupt_and_unknown_sessions_are_reported_without_deleting_the_file`、`session_restore_skips_missing_and_duplicate_paths_with_warnings` |
| M8-AC9 强杀恢复且不覆盖原文件 | `recovery-dialog.png`、`recovery-restored.png`；正文校验见第 3 节 |
| M8-AC10 快照清理与 7 天清理 | `restore_opens_a_dirty_tab_and_removes_the_snapshot`、`scan_cleans_expired_snapshots_but_keeps_unrelated_files`、`clear_all_only_removes_recovery_files` |
| M8-AC11 命令行多文件/去重/错误 | `command_line_paths_open_in_order_and_skip_missing`、`tabs-multi-file.png` |
| M8-AC12 通用质量门禁 | `quality-gate.txt` |
| M8-AC13 Windows 冒烟 | `tabs-multi-file.png`、`tab-state-independent.png`、`close-prompt.png`、`session-restored.png`、`recovery-*.png` |

## 3. Windows GUI 冒烟

使用临时 `APPDATA`/`LOCALAPPDATA` 和 `target/m8-evidence/docs/` 下的 fixture 副本，
避免读写真实用户配置。

| 步骤 | 结果 | 证据 |
| --- | --- | --- |
| `chainnote a.md b.md c.md` | 3 个标签按参数顺序打开，第一个为活动标签 | `tabs-multi-file.png` |
| 点击 `b.md` 输入 `ZZZ`，再点击 `a.md` | `b.md` 显示 `* b.md` 脏标记；`a.md` 保持干净且内容不变；撤销/编辑状态未串扰 | `tab-state-independent.png` |
| 点击脏标签 `b.md` 的关闭按钮 | 弹出 Save / Discard / Cancel；磁盘 `b.md` 未变化 | `close-prompt.png` |
| 3 个干净标签退出后重启 | 会话恢复 3 个标签、活动标签与窗口尺寸 | `session-restored.png` |
| 在 `b.md` 输入 `ZZZ`，等待 1 s 后用 `Stop-Process -Force` 强杀 | 重启显示恢复对话框（路径、时间、预览片段） | `recovery-dialog.png` |
| 点击“恢复” | 打开 `* b.md` 脏标签，内容包含 `ZZZ`；磁盘 `b.md` 未被自动覆盖；旧快照被删除并按新标签重新生成 | `recovery-restored.png` |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Linux/Windows 风格的固定标签切换快捷键在 Wysiwyg 与 Source 都可到达；标签点击同样可用 | `tab-state-independent.png`（点击路径）；快捷键手工冒烟确认 |
| 800×600、8 个标签、连续 `Ctrl+Tab` 到最后一个 | 标签栏横向滚动，活动标签 `n8.md` 保持可见 | `tab-overflow.png` |

强杀后原文件校验：

```text
a.md = first line | second line
b.md = 标题 Title | 中文 line with emoji 😀 and é | 组合 é
c.md = first line | second line
```

即恢复只打开草稿标签，不写回原文件；需要用户显式保存。

## 4. 会话与恢复文件结构

### 4.1 会话

平台路径由 `app::platform::paths` 决定：

| 平台 | 会话文件 | 恢复目录 |
| --- | --- | --- |
| Windows | `%APPDATA%\ChainNote\session.json` | `%LOCALAPPDATA%\ChainNote\recovery\` |
| macOS | `~/Library/Application Support/ChainNote/session.json` | `~/Library/Application Support/ChainNote/recovery/` |
| Linux | `$XDG_CONFIG_HOME/chainnote/session.json`（回退 `~/.config/chainnote/`） | `$XDG_DATA_HOME/chainnote/recovery/`（回退 `~/.local/share/chainnote/`） |

示例见 `session.json`（路径已替换为 `<workspace>`）。字段包括：

- `version`、`window`（宽/高/位置）、`active_tab`；
> 2026-11-07：M5 分栏预览面板移除后，session 中的 `preview_*` 字段不再写入；
> 旧 session 的未知字段由 serde 忽略。下方归档的 `session.json` 保留为历史样本。

- 每个标签的 `path`、`cursor`/`anchor`、`editor_scroll`/`wysiwyg_scroll`/`preview_scroll`、
  `preview_visible`/`preview_ratio`/`outline_visible`、`view_mode`；
- `recent_files`（只存路径，不存正文）。

会话不包含未保存正文和撤销历史。未知版本或损坏 JSON 只降级启动、不删除原文件；
窗口尺寸/位置越界时回退到默认值。

### 4.2 崩溃恢复

示例见 `recovery.json`。文件名为 `recovery-<tab-id>.json`，只写
`recovery-` 前缀的文件：

- 仅脏标签；
- 文本、原路径、光标/锚点、换行/BOM、时间戳、原文件 mtime、`view_mode`；
- 文本变化后 1 s 防抖写入，仍脏时每 5 s 更新；
- 启动时清理超过 7 天的快照；
- 恢复后打开为脏标签，不自动保存；
- 原文件 mtime 与快照记录不同则提示“磁盘文件已变化”；
- 保存/关闭标签删除对应快照；正常退出清理全部快照；恢复目录中的非
  `recovery-*.json` 文件不会被删除；
- 正文只写用户数据目录，不写日志。

## 5. 依赖与实现说明

- 新增 `serde`（derive）和 `serde_json`：仅用于 `SessionDto` / `RecoverySnapshot`
  持久化 DTO，避免直接把 `Document` 序列化；`Cargo.lock` 已更新。
- 未引入 `directories`：`app::platform::paths` 通过平台环境变量定位
  APPDATA/LOCALAPPDATA、XDG 和 Application Support，减少新增依赖。
- 多标签状态在 `app::tab_manager`；会话/恢复持久化在 `app::session` / `app::recovery`；
  UI 只负责标签栏、对话框和视图状态采集。

## 6. 已知限制

- 不支持多窗口、单实例转发、标签拖拽排序/分组；
- 会话不保存撤销历史，重启后历史为空；
- Linux 非 UTF-8 路径在会话中无法保存为 UTF-8 字符串（当前进程内仍可用）；
- macOS 路径去重未做 Unicode 规范化，仅做大小写不敏感比较；
- 窗口位置只做数值范围校验，没有读取显示器可见区域做完全离屏回退；
- 三平台构建/运行/光标验证留给 M9（CI 门禁仍暂缓）。
