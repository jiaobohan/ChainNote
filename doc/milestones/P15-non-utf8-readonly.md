# P15 非 UTF-8 文本只读显示

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-19；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（v1.0 之后；不改变 v1.0 范围与发布门禁） |
| 依赖 | M1、M3、M4、M8、M10.8、P11 |
| 关联决策 | [ADR-0027](../decisions/ADR-0027-non-utf8-readonly-display.md)；手动显示编码切换见 [P16](P16-encoding-switch.md) 与 [ADR-0028](../decisions/ADR-0028-manual-display-encoding.md) |

## 1. 目标

打开并显示受支持的遗留编码文本文件，固定为 Source 只读，保持原始字节绝不被改写；正常 UTF-8 文件的编辑、保存、性能与既有严格读取路径不回归。

## 2. 范围

- 编码范围：UTF-16LE/BE（BOM 或明确 NUL 模式的无 BOM ASCII 型文本）、GBK/GB18030、Big5、Shift_JIS、EUC-JP、EUC-KR、常用 Windows-125x、ISO-8859、IBM866、KOI8-U；UTF-32、EBCDIC、ISO-2022-JP 与二进制拒绝，不提供手动编码选择器。
- 算法唯一位置：`core::encoding` 负责检测、二进制筛查与解码；`app::file_service` 负责字节读取、时间戳、BOM 剥离、换行归一化与类型化错误；`app::editor_controller` 负责编码只读、Source 强制、保存拒绝、重载/重命名/会话边界。
- 只读行为：编码只读不可解除；所有编辑、撤销/重做、格式化、表格/任务/链接编辑、图片粘贴、查找替换与模式切换被拒绝；查找、选择、复制可用；保存/另存为/强制保存在控制器与文件服务两层拒绝；不进入脏状态、不写恢复草稿、关闭不提示。
- 解码错误策略：非法序列少于 4 KiB 最多 1 处；其余最多 16 处且非法源字节不超过 0.1%；允许范围内替换为 U+FFFD 并在错误条给出非阻塞警告，超出则类型化拒绝。
- 生命周期：重载重新识别（非 UTF-8 锁定、合法 UTF-8 恢复编辑、不支持的编码保留旧内容报错）；重命名保留锁定并跳过引用同步；会话恢复重新识别；命中非 UTF-8 路径的旧恢复草稿转为未命名脏文档并提示。
- 严格读取不变：`file_service::read` 保持严格 UTF-8，供引用同步、文件节点提升/还原、隐藏笔记判断、标题建议、子节点预览与辅助 JSON 使用。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P15-AC1 | 支持编码可检测/解码；UTF-16 BOM 与无 BOM NUL 模式、GBK、windows-1252 等夹具解码正确；严格 `read` 仍拒绝非 UTF-8；二进制与 UTF-32 返回类型化错误 | `cargo test --lib core::encoding`；`cargo test --test p15_non_utf8_readonly document_read_decodes_supported_non_utf8_fixtures`、`strict_read_and_binary_open_errors_remain_typed`、`bom_utf16_with_too_many_errors_and_utf32_are_typed_open_errors`、`bom_less_utf16_file_opens_read_only_as_utf16` |
| P15-AC2 | 非 UTF-8 文档固定 Source 只读；编辑/撤销/重做/模式切换/解除只读失败；保存、另存为、强制保存返回 `ReadOnlyEncoding` 且原文件字节不变；文件服务层同样拒绝；重命名保留锁定并跳过引用改写 | `cargo test --test p15_non_utf8_readonly opening_non_utf8_is_source_read_only_and_cannot_write`、`restore_view_mode_cannot_unlock_or_switch_a_locked_document`、`rename_keeps_encoding_lock_and_skips_reference_rewrites` |
| P15-AC3 | 少量非法字节按阈值替换并显示警告；重载清除/重建警告；超过阈值按 `EncodingErrors` 拒绝；合法 U+FFFD 不被计为解码错误 | `cargo test --lib core::encoding`；`cargo test --test p15_non_utf8_readonly lossy_decode_shows_a_warning_and_reload_clears_it` |
| P15-AC4 | 重载重新计算编码锁定与模式：非 UTF-8→UTF-8 恢复可编辑，UTF-8→非 UTF-8 锁定 Source；会话恢复重新识别且强制 Source 不写成手动模式；旧草稿命中非 UTF-8 路径转为未命名文档且不覆盖原文件 | `cargo test --test p15_non_utf8_readonly reload_recomputes_encoding_lock_both_ways`、`session_restore_redetects_encoding_and_forced_source_does_not_become_manual`、`recovery_draft_for_a_now_non_utf8_path_opens_untitled_and_leaves_the_file_alone` |
| P15-AC5 | 状态栏显示源编码与只读；UI 暴露 `encoding-read-only`，保存/锁/模式控件禁用并说明原因；新增文案被翻译目录覆盖 | `cargo test --test p15_non_utf8_readonly non_utf8_ui_locks_controls_and_exposes_encoding_state`、`cargo test --test i18n_catalog` |
| P15-AC6 | 既有 UTF-8 快速路径、文件操作、图片页签、外部修改、会话与恢复测试不回归；质量门禁通过 | `cargo test --all-targets`、`scripts/check.ps1`、`scripts/check.sh` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib core::encoding
cargo test --test p15_non_utf8_readonly
cargo test --test file_service --test editor_controller --test i18n_catalog
cargo test --all-targets
```

## 5. 夹具与性能记录

- 新增字节精确夹具：`fixtures/files/gbk.md`、`fixtures/files/utf16le.md`、`fixtures/files/utf16le-lossy.md`、`fixtures/files/windows1252.txt`、`fixtures/files/binary.bin`；均位于 `.gitattributes` 的 `fixtures/files/** -text -eol` 范围。
- 正常 UTF-8 打开路径仅在严格 UTF-8 验证前增加一次有界 64 KiB 前缀的 NUL 模式扫描（无 BOM 且长度为偶数时才进入计数），不分配额外缓冲区，不改变保存、行模型或内存结构；1 MB/10 MB 打开目标与 before/after 记录见 `doc/verification.md` 7.2。当前实现未改 `Document` 文本缓冲与 Source/Wysiwyg 布局路径，`tests/large_file.rs` 与发布门禁继续验证 UTF-8 往返开销。
