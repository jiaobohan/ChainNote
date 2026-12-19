# P16 非 UTF-8 文本手动切换显示编码

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-19；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（v1.0 之后；不改变 v1.0 范围与发布门禁） |
| 依赖 | M1、M3、M4、M8、M10.8、P11、P15 |
| 关联决策 | [ADR-0028](../decisions/ADR-0028-manual-display-encoding.md)、[ADR-0027](../decisions/ADR-0027-non-utf8-readonly-display.md) |

## 1. 目标

非 UTF-8 只读文本页签按自动识别编码展示的同时，允许用户在状态栏手动切换受支持的显示编码并恢复自动识别；切换不修改源文件字节、BOM、换行风格或只读边界，切换标签、重新打开、重载与会话恢复时恢复自动识别编码。

## 2. 范围

- 编码列表复用 P15 支持的遗留编码集合与规范名称，不包含 UTF-8、UTF-32、EBCDIC、ISO-2022-JP；打开即失败或二进制文件不提供手动选择。
- 手动覆盖只改变显示解码与状态栏元数据；文档保持 Source 只读、干净、无撤销历史、不写恢复草稿，编辑/保存/另存为/强制保存/模式切换继续拒绝。
- 自动识别打开/重载继续沿用既有二进制筛查与非法字节阈值；手动显式选择编码时始终允许显示，不设非法序列数量或控制字符比例门槛，非法序列以 `U+FFFD` 替代并计数，存在替换时显示可关闭警告。
- 文件缺失、读取失败或外部同步失败时保留原显示与原编码并返回类型化错误；成功时一次性替换显示与元数据。
- 生命周期：切换标签、点击当前标签刷新、重新打开、重载、恢复自动识别与会话恢复恢复自动识别编码；重命名/移动保留当前显示，下次激活或重载恢复自动识别；不持久化到会话、最近文件或设置。
- 切换前同步外部修改；文件变为合法 UTF-8 时按重载规则恢复可编辑并退出选择场景，变为不支持或二进制时保留旧内容并报错。
- 状态栏编码项可点击并支持键盘操作，菜单含“使用自动识别编码”与受支持编码列表；手动覆盖在状态栏可见；“更多操作”菜单提供同一入口；界面文案进入翻译清单。
- 算法与归属：`core::encoding` 继续是编码列表、筛查、阈值与解码的唯一实现；`app::file_service` 负责按明确编码读取与 BOM/换行处理；`app::editor_controller` 负责只读边界、原子切换、状态与生命周期；`app::tab_manager` 在激活时恢复自动识别；`ui_bridge` 与 Slint 只做展示与事件转发。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P16-AC1 | 受支持列表覆盖全部遗留编码且不含 UTF-8；按明确编码解码成功并返回元数据，UTF-16 BOM 按所选编码剥离；手动解码超阈值非法序列与控制字符仍显示并计数，自动解码仍按阈值/二进制筛查拒绝；UTF-8 选择被拒绝，源字节不变 | `cargo test --lib core::encoding`；`cargo test --test p16_encoding_switch explicit_display_read_uses_chosen_encoding_and_preserves_source_bytes` |
| P16-AC2 | 手动切换改变显示文本、状态栏编码与手动标记，保留源编码；同样编码重复选择无操作；仍固定 Source 只读，编辑/模式切换/保存/另存为/强制保存被拒绝且文件字节不变；还原自动识别还原显示；解码警告随切换重新计算并在复位后恢复 | `cargo test --test p16_encoding_switch manual_display_encoding_switches_text_without_writing`、`manual_switch_recomputes_decode_warning_and_reset_restores_auto` |
| P16-AC3 | 手动选择错误编码时始终显示解码结果：超过自动阈值与二进制样解码不被拒绝，非法字节替换为 `U+FFFD` 并显示警告，源文件与只读边界不变；文件缺失/读取失败时保留原显示并返回类型化错误 | `cargo test --test p16_encoding_switch manual_encoding_always_displays_lossy_candidates`、`manual_switch_missing_file_keeps_display_and_reports_not_found` |
| P16-AC4 | 重载清除手动覆盖并恢复自动识别文本与元数据，保持只读 Source；切换前同步外部修改，文件变为合法 UTF-8 时退出只读并按重载规则恢复可编辑；文件缺失时保留原显示并报错 | `cargo test --test p16_encoding_switch reload_clears_manual_display_encoding_and_restores_auto_metadata`、`manual_switch_syncs_external_change_and_exits_when_file_becomes_utf8`、`manual_switch_missing_file_keeps_display_and_reports_not_found` |
| P16-AC5 | 标签激活、重新打开同路径、前后切换标签均恢复自动识别编码与文本 | `cargo test --test p16_encoding_switch tab_activation_and_reopen_restore_detected_encoding` |
| P16-AC6 | 会话 DTO 不包含显示编码；会话恢复重新识别并显示自动识别编码，保持只读 Source | `cargo test --test p16_encoding_switch session_restore_does_not_persist_manual_display_encoding` |
| P16-AC7 | 状态栏编码项、手动标记、菜单、更多操作入口、桥接回调与模型绑定已接线；新增文案被翻译目录覆盖 | `cargo test --test p16_encoding_switch non_utf8_encoding_ui_is_wired_and_translated`；`cargo test --test i18n_catalog` |
| P16-AC8 | P15 只读边界、UTF-8 快速路径、文件操作、图片、会话恢复不回归；通用质量门禁通过 | `cargo test --all-targets`；`scripts/check.sh` / `scripts/check.ps1` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib core::encoding
cargo test --test p16_encoding_switch
cargo test --test p15_non_utf8_readonly
cargo test --test i18n_catalog
cargo test --all-targets
```

## 5. 性能与边界记录

- 手动切换仅在用户显式选择编码或恢复自动识别时读取一次源文件并解码，不缓存原始字节或双份解码文本；未手动覆盖的标签切换不增加磁盘读取或检测。
- UTF-8 严格读取、编辑、保存与布局路径未改动；性能口径见 `doc/verification.md` 7.2。
- 已知边界见 `doc/known-limitations.md` 第 1 节：手动覆盖不持久化，切换标签/重新打开/重载/会话恢复恢复自动识别；错误编码可能显示乱码、控制字符或大量替代字符；读取失败保留原视图；打开失败文件不支持手动选择。
