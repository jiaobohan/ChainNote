# M1 证据：文档核心与文件读写

- 状态：**已完成**（Windows 本地全部通过；三平台 CI 按 2026-11-02 变更暂缓）
- 实现日期：2026-11-02
- 平台：Windows 11 Pro 10.0.26100 x64，NTFS，AMD Ryzen 5 7500F，32 GB RAM
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1（`Cargo.lock` 已提交）

## 1. 验收结果

| ID | 结果 | 证据 |
| --- | --- | --- |
| M1-AC1 文档模型/脏状态 | 通过 | `cargo test document`；`windows-local-verification.txt` |
| M1-AC2 UTF-8 校验/非法输入 | 通过 | `invalid_utf8_is_reported_with_byte_offset` |
| M1-AC3 LF/CRLF/BOM/混合换行 | 通过 | `byte-level.txt`；`round_trip_preserves_bytes_for_single_style_files`；`mixed_and_lone_cr_files_are_saved_as_lf` |
| M1-AC4 原子写/失败保护 | 通过 | 故障注入与只读/目录/缺失父目录测试，见下文 |
| M1-AC5 行列/字节换算 | 通过 | `core::document::tests::line_index_*`（空文件、末尾换行、中文、emoji、组合字符、非边界） |
| M1-AC6 1 MB 往返/性能 | 通过（本地） | 1,048,600 bytes，release 6.8418 ms，限值 500 ms |
| M1-AC7 临时目录清理 | 通过 | 所有文件测试使用 `tempfile::tempdir`；保存后扫描目录断言无临时文件 |
| M1-AC8 core 无 Slint/文件系统依赖 | 通过 | `core` 仅使用 `std::path`/`String`/`Vec`；`std::fs` 仅在 `app` |
| M1-AC9 通用质量门禁 | 通过（本地） | fmt/clippy/test/release build 全部退出码 0 |
| M1-AC10 三平台 CI | 暂缓 | 2026-11-02 范围变更；M9 前补齐 |

## 2. 证据文件

- `windows-local-verification.txt`：本机完整门禁、测试输出、机器信息。
- `byte-level.txt`：fixture 与 `write_atomic` 输出文件的 `xxd` 字节转储和 SHA-256。
- `roundtrip/`：保存回写后的 fixture 文件（用于人工 `xxd`/`Format-Hex` 复核）。
- 性能记录同时写入 `windows-local-verification.txt` 的
  `large_file_roundtrip` 行。

## 3. 字节级结果摘要

| Fixture | 输入→输出 | 结论 |
| --- | --- | --- |
| `lf.md` | 相同 SHA-256 | LF 精确保留 |
| `crlf.md` | 相同 SHA-256 | `0D 0A` 精确保留 |
| `bom.md` | 相同 SHA-256 | 前 3 字节仍为 `EF BB BF` |
| `empty.md` | 相同 SHA-256 | 0 字节保持 |
| `unicode.md` | 相同 SHA-256 | 中文/emoji/组合字符不变 |
| `no-newline.md` | 相同 SHA-256 | 不补换行 |
| `mixed-endings.md` | 21 → 19 字节，SHA 变化 | 按规范归一化为 LF，`mixed=true` |
| `lone-cr.md` | 13 → 13 字节，SHA 变化 | 孤立 CR 归一化为 LF，`mixed=true` |

## 4. 失败保护证据

- `injected_replace_failure_keeps_original_and_removes_temp`：注入替换失败后原文件字节
  不变、目录中无临时文件。
- `save_to_read_only_file_fails_and_keeps_original_bytes`：只读目标返回
  `FileError::ReadOnly`，原字节不变。
- `save_document_failure_keeps_path_and_dirty_state`：`save_document` 失败后仍为脏，
  path/revision 不变。
- `save_document_as_failure_keeps_old_path_and_bytes`：另存为失败后旧路径、旧文件
  字节不变，文档仍为脏。
- `save_document_without_path_returns_no_path_and_keeps_dirty`：无路径保存返回
  `SaveError::NoPath`。
- `document_state_is_unchanged_when_save_fails`：保存失败后 `Document` 仍为脏，
  `revision`/`saved_revision` 不变。
- `save_to_directory_fails_and_leaves_no_temporaries`、`repeated_saves_do_not_leave_temporaries`：
  失败/重复保存均无临时文件残留。

## 5. 复现命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test document
cargo test file_service
cargo test --release large_file -- --nocapture
cargo run --release --example roundtrip_fixtures -- doc/evidence/M1/roundtrip
```

字节级复核：

```bash
xxd fixtures/files/crlf.md
xxd doc/evidence/M1/roundtrip/crlf.md
xxd fixtures/files/bom.md
xxd doc/evidence/M1/roundtrip/bom.md
```

## 6. 已知限制

- 混合换行/孤立 CR 文件保存后统一为 LF，已在状态栏预留 `Mixed→LF` 提示位（M3）。
- v0.1 仅支持 UTF-8；非法 UTF-8 返回带偏移的错误，不做 lossy 替换。
- 只读文件保存会被拒绝；符号链接保存不保证跟随语义。
- 三平台 CI 已按 2026-11-02 范围变更暂缓；本机证据不能替代三平台复跑，M9 前补齐。
