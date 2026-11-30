# P1 相对路径 / 本地 Markdown 链接证据

> 状态：**验收通过**（2026-11-30，项目所有者当前平台 GUI 手工验收，未附截图）。

- 日期：2026-11-28
- 平台：Debian 13 x86_64（linux）
- 构建：debug（测试）、release（`cargo build --release`）
- 范围：Wysiwyg 中相对/绝对本地 Markdown 链接的分类、解析、命中、Ctrl/Cmd+Click/
  右键/中键打开、插入编码与链接文字下划线；不含 `#` 锚点、非 Markdown 文件打开、
  缺失文件创建
- 关联：[ADR-0015](../../decisions/ADR-0015-local-file-links.md)、
  [P1 里程碑](../../milestones/P1-local-file-links.md)

## 1. 自动化门禁

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo test --all-targets` | 通过（818 passed，0 failed；含既有 ignored 用例） |
| `cargo build --release` | 通过 |

完整输出见 [`quality-gate.txt`](quality-gate.txt)。

## 2. 新增/相关测试

- `src/core/markdown/model.rs`
  - `link_classification_separates_external_local_and_unsafe`
  - `link_whitelist_accepts_only_safe_schemes`
  - `styled_markdown_preserves_existing_percent_escapes`
- `src/core/markdown/mod.rs`
  - `links_are_classified_and_invalid_links_are_plain_text`（相对链接现为 `Local`）
- `src/core/wysiwyg.rs`
  - `link_offsets_expose_local_targets_too`
  - `remove_link_keeps_link_text_and_ignores_rejected_destinations`（本地链接可移除）
- `src/app/local_path.rs`
  - `percent_encoding_and_decoding_round_trip`
  - `invalid_percent_escapes_stay_literal`
  - `lexical_normalization_keeps_roots_and_leading_parents`
  - `schemes_allow_drive_paths_but_reject_file_and_unc`
- `src/app/link_service.rs`
  - `relative_and_parent_links_resolve_against_the_document`
  - `absolute_and_percent_encoded_links_are_supported`
  - `fragments_are_decoded_and_opening_the_file_keeps_them_for_the_jump`（P2 起保留 fragment）
  - `relative_links_need_a_saved_document`
  - `missing_directories_and_non_markdown_files_are_typed_errors`
  - `unsafe_schemes_unc_and_control_bytes_are_rejected`
  - `prepare_encodes_unsafe_destination_bytes_and_keeps_fragments`
  - `supported_local_links_require_a_markdown_extension`
  - `error_messages_are_user_facing`
- `tests/p1_local_links.rs`
  - `parser_classifies_relative_paths_as_local_targets`
  - `relative_links_open_the_markdown_target_once`
  - `unsaved_documents_and_existing_non_markdown_targets_are_handled`
  - `controller_inserts_local_links_as_bare_destinations`
  - `link_dialog_destinations_are_bare_markdown_paths`
  - `only_existing_regular_markdown_files_are_opened`
  - `ui_bridge_routes_local_links_without_the_external_confirmation`
  - `middle_click_is_wired_to_link_opening`
  - `link_underline_is_drawn_for_rows_and_table_cells`
  - `opened_paths_are_stable_across_relative_spellings`
- `src/ui_bridge/wysiwyg.rs`
  - `link_segments_cover_only_openable_link_text`
  - `link_segments_follow_wrapped_visual_lines`
  - `link_offset_sits_below_the_baseline_inside_the_row`
  - `table_link_segments_cover_only_link_text`
- `tests/wysiwyg_editing.rs`
  - `rejected_links_stay_styled_but_only_classified_targets_are_openable`
- `tests/markdown_model.rs`
  - `fixtures_never_emit_unsafe_links`（本地链接按 `Local` 校验，不当作外链）

## 3. 手工验收

脚本见 [P1 里程碑第 4 节](../../milestones/P1-local-file-links.md#4-手工验收脚本当前平台-debian-13--kde-wayland)，
使用固定夹具：

- `fixtures/markdown/local-links.md`
- `fixtures/markdown/local-link-target.md`
- `fixtures/markdown/headings.md`
- `fixtures/files/plain.txt`

待记录项：P1-AC1…AC8 的逐项“通过/失败/不适用”。无肉眼可见回归时不要求截图。

## 3.1 当前平台 GUI 验收（2026-11-30）

项目所有者在 Debian 13 x86_64 / KDE Wayland 按 P1 里程碑第 4 节脚本完成 GUI
手工验收，P1-AC1–AC10 判定通过；按约定未附截图。P1 状态改为
“已完成”，关闭记录见 `doc/roadmap.md` 第 6 节变更记录与第 8 节候选表。

## 4. 已知限制

见 `doc/known-limitations.md` 第 3 节“本地 Markdown 链接（P1）”；本路标不处理
`#` 锚点、非 Markdown 文件、缺失文件创建和 Windows 反斜杠 raw destination。
