# P2 文档内标题锚点证据

> 状态：**验收通过**（2026-11-30，项目所有者当前平台 GUI 手工验收，未附截图）。

- 日期：2026-11-29
- 平台：Debian 13 x86_64（linux）
- 构建：debug（测试）、release（`cargo build --release`）
- 范围：GitHub 风格标题 slug、同文档/跨文件 `#fragment` 跳转、链接插入归一化、
  链接地址框与 Wysiwyg 正文 `[text](` 目标的标题建议（当前文档或目标 Markdown
  文件）、本地文件/目录建议（工作区/当前目录、打开标签、最近文件；非 Markdown 文件
  可选择并强制 Source）、目录链接映射隐藏文件夹笔记、缺失锚点提示；不含显式 ID、
  HTML 锚点、Source 模式链接命中和 Unicode 归一化
- 关联：[ADR-0016](../../decisions/ADR-0016-heading-anchors.md)、
  [P2 里程碑](../../milestones/P2-in-document-anchors.md)

## 1. 自动化门禁

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo test --all-targets` | 通过（846 passed，0 failed；19 ignored 为既有手工基准） |
| `cargo build --release` | 通过 |

完整输出见 [`quality-gate.txt`](quality-gate.txt)。

## 2. 新增/相关测试

- `src/core/analysis.rs`
  - `heading_anchors_use_github_style_slugs_and_duplicate_suffixes`
  - `heading_anchors_include_quoted_and_nested_headings_but_skip_front_matter`
  - `resolve_anchor_normalizes_fragments_and_handles_the_top`
  - `outline_covers_atx_setext_and_ignores_code_and_quotes`（大纲仍排除引用块标题）
- `src/app/folder_tree.rs`
  - `collect_markdown_files_finds_nested_notes_and_skips_other_files`
  - `collect_markdown_files_in_dir_lists_only_direct_children`
  - `show_folder_notes_lists_the_reserved_root_note`
- `src/app/local_path.rs`
  - `relative_path_text_handles_same_parent_and_above`
- `src/ui_bridge/wysiwyg.rs`
  - `suggestion_target_resolves_current_and_cross_file_markdown`
  - `file_candidates_filter_relative_and_absolute_queries`
  - `directory_candidates_keep_a_trailing_slash`（含非 Markdown 文件可链接）
- `src/core/markdown/model.rs`
  - `link_classification_separates_external_local_and_unsafe`（Anchor/Local 与
    fragment 保留）
  - `link_destination_at_recognizes_incomplete_and_complete_anchor_links`
  - `link_destination_at_handles_escapes_images_and_plain_text`
- `src/app/link_service.rs`
  - `folder_links_map_to_the_hidden_folder_note_and_keep_fragments`
  - `folder_destinations_are_accepted_when_the_directory_exists`
  - `non_markdown_files_are_valid_link_targets`
  - `fragments_are_decoded_and_opening_the_file_keeps_them_for_the_jump`
  - `prepare_encodes_unsafe_destination_bytes_and_keeps_fragments`
  - `error_messages_are_user_facing`
- `tests/p2_in_document_anchors.rs`
  - `github_style_slugs_cover_cjk_emphasis_duplicates_and_empty_headings`
  - `anchors_include_quoted_headings_but_skip_front_matter`
  - `fragment_lookup_decodes_percent_escapes_and_normalizes_case`（含 `heading_matches`）
  - `anchor_and_cross_file_fragments_are_classified_without_losing_the_destination`
  - `cross_file_fragment_resolution_returns_path_and_decoded_fragment`
  - `link_dialog_accepts_anchor_only_and_normalizes_local_fragments`
  - `link_dialog_accepts_existing_folder_document_targets`
  - `wysiwyg_exposes_anchor_links_and_cross_file_fragments`
  - `pending_anchor_is_one_shot_and_follows_the_target_tab`
  - `ui_bridge_routes_anchor_jumps_after_the_tab_loads`
  - `link_dialog_heading_suggestions_are_wired`
  - `inline_link_destination_recognizes_incomplete_anchor_syntax`
  - `editor_inline_link_suggestions_are_wired`
- `tests/p1_local_links.rs`
  - `parser_classifies_relative_paths_as_local_targets`（`#heading` 现为 Anchor）
  - `ui_bridge_routes_local_links_without_the_external_confirmation`（Anchor 分支与
    `open_node_path_at` 接线）
- `tests/markdown_model.rs`
  - `fixtures_never_emit_unsafe_links`（覆盖 `LinkKind::Anchor`）

## 3. 手工验收

脚本见 [P2 里程碑第 4 节](../../milestones/P2-in-document-anchors.md#4-手工验收脚本当前平台-debian-13--kde-wayland)，
使用固定夹具：

- `fixtures/markdown/anchors.md`
- `fixtures/markdown/anchors-target.md`

待记录项：P2-AC1…AC16 的逐项“通过/失败/不适用”。无肉眼可见回归时不要求截图。

### 3.1 开发机交互冒烟（2026-11-29）

用 `fixtures/markdown/anchors.md` 在 Debian 13 / X11（XWayland）窗口执行：

| 操作 | 结果 |
| --- | --- |
| 链接地址框输入 `#` | 列出当前文档 6 个标题及 `#锚点`，首行高亮 |
| 继续输入 `hello` | 列表过滤为 `Hello, World!` / `#hello-world` |
| `↓` 后 `Enter` | 地址变为 `#hello-world`，列表关闭 |
| 鼠标点击标题行 | 地址填入对应 `#slug`，列表关闭 |
| 点击“确定” | 链接按归一化后的 `#slug` 写入 |
| 正文末尾输入 `[x](#` | 光标附近列出同一标题列表；`↓` + `Enter` 后目标变为 `#hello-world`，列表关闭 |
| 正文输入 `[y](anchors-target.md#` | 列出目标文件标题（`跨文件锚点目标`、`目标章节`、`hello-world`…）；`↓` + `Enter` 后前缀保留，目标变为 `anchors-target.md#目标章节` |
| `#` 列表连续按 `↓` 5 次 | 选中行随列表滚动保持完整可见；最后一行 `标题 A` 显示在底部，列表顶部内容被滚出 |
| 正文输入 `[f](anchors` | 列出当前目录/工作区中以 `anchors` 开头的 Markdown 文件；`Enter` 后插入相对路径 |
| 链接对话框地址输入 `anchors` | 列出同一 `anchors-target` 文件建议；标题与相对路径两行显示 |
| 子目录文档输入 `../` | 列出父目录直接文件和目录；父目录子目录中的文件不出现 |
| 选择目录 `other` | 地址变为 `../other/`，列表刷新为其中的 `note.md` |
| `[文件夹文档](folder-doc)` | 打开 `folder-doc/.folder-doc.md`，与直接隐藏笔记路径一致 |
| 设置开启“显示文件夹笔记” | 文件树和链接文件建议出现 `folder-doc/.folder-doc.md`；关闭后隐藏 |
| 链接建议中的 `notes.txt` | 可选择并插入路径；打开时强制 Source 由自动化/静态接线覆盖，二进制/非法 UTF-8 文件由 `file_service` 报错 |

结果：通过。该冒烟只验证前端交互接线，不替代项目所有者的当前平台 GUI 验收；
无肉眼可见回归，未提交截图。

### 3.2 当前平台 GUI 验收（2026-11-30）

项目所有者在 Debian 13 x86_64 / KDE Wayland 按 P2 里程碑第 4 节脚本完成 GUI
手工验收，P2-AC1–P2-AC17 判定通过；按约定未附截图。P2 状态改为
“已完成”，关闭记录见 `doc/roadmap.md` 第 6 节变更记录与第 8 节候选表。

## 4. 已知限制

见 `doc/known-limitations.md` 第 3 节“文档内标题锚点（P2）”：文本生成 ID、无显式
ID、无 Unicode 归一化、Source 模式无链接命中。
