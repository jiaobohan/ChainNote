# P7 图片刷新

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-18；归档快照，状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | v1.0 后候选（不改变已发布的 v1.0 范围） |
| 依赖 | P7 本地图片第一/二阶段 |
| 关联决策 | [ADR-0022](../decisions/ADR-0022-image-refresh.md) |

## 1. 目标

外部修改、替换、删除或新增本地图片文件后，用户可以在不重启、不改变 Markdown 源文本和编辑状态的前提下重新读取并显示最新图片；标签激活时以元数据复核自动发现已缓存图片的变化，同时保持本地优先，不引入文件监视或后台轮询。

## 2. 范围

包含：

- WYSIWYG 独立图片行右键菜单“刷新图片”：强制重新解析、读取并解码，覆盖缺失、错误占位恢复以及同元数据（修改时间与大小未变）的强制重载；
- 标签激活、点击当前标签或文档重载时，对当前文档已缓存的图片做一次元数据（修改时间 + 文件大小）复核，变化项只移除缓存并在对应行下次绘制时按需解码；
- 缺失文件出现、存在文件删除或修改、权限等未知元数据失效重试；解析到同一本地路径的多个 destination 同步失效；
- 刷新只影响图片显示，不改变 Markdown 文本、revision、脏状态、撤销/重做、光标、选区或滚动位置；只读预览允许刷新；
- 图片解码从新读取的字节完成，绕过 Slint 的进程级路径缓存；
- 中英文文案、用户文档与已知限制同步。

不包含：

- 文件监视、后台轮询或停留在当前标签时的自动刷新；
- 行内图片、自然尺寸渲染；
- P11 独立图片页签的显式刷新命令；
- 修改路径安全策略、格式白名单、16 MB 文件上限、32 MP 像素上限或 8 项 / 128 MiB 缓存上限。

## 3. 验收项

验收项由自动化测试与质量门禁覆盖；每个验收项对应下表的测试或命令。

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P7R-AC1 | 独立图片行右键菜单提供“刷新图片”，其他行不显示，中英文文案覆盖 | `tests/p7_image_refresh.rs` 的 `refresh_command_is_wired_to_standalone_image_rows`、`refresh_menu_copy_is_translated`；`tests/i18n_catalog.rs` |
| P7R-AC2 | 手动刷新强制重新读取并解码，同元数据仍重载；缺失→出现、存在→删除、错误占位与未知元数据可恢复；同一本地路径别名同步失效 | `src/ui_bridge/wysiwyg.rs` 的 `forced_image_refresh_reloads_without_a_metadata_change`、`forced_image_refresh_invalidates_aliases_to_the_same_local_file`、`image_cache_revalidation_recovers_missing_and_marks_deleted_images`、`image_cache_revalidation_retries_unknown_metadata_failures`；`src/app/image_service.rs` 的 `probe_reports_missing_present_and_modified_metadata`、`probe_keeps_candidate_paths_for_failed_files_but_not_unresolvable_destinations`、`image_bytes_reader_enforces_limits_and_format_hints_are_shared` |
| P7R-AC3 | 文档激活在重建前执行元数据-only 复核；未变化保留缓存，变化项移除缓存且不预解码，仅通知受影响的图片行 | `tests/p7_image_refresh.rs` 的 `activation_revalidation_runs_before_the_document_rebuild`、`refresh_decodes_fresh_bytes_and_revalidates_from_metadata`；`src/ui_bridge/wysiwyg.rs` 的 `image_cache_revalidation_reloads_changed_images_and_keeps_unchanged_entries`、`model_revalidation_drops_changed_images_lazily_and_refresh_notifies_rows` |
| P7R-AC4 | 刷新前后文档文本、revision、脏状态、撤销/重做、光标、选区与滚动位置不变；只读预览可刷新 | `src/ui_bridge/wysiwyg.rs` 的 `image_refresh_leaves_document_state_and_history_unchanged`、`model_revalidation_drops_changed_images_lazily_and_refresh_notifies_rows`、`read_only_preview_refreshes_image_rows` |
| P7R-AC5 | 路径安全、格式白名单、16 MB/32 MP 与缓存上限保持，既有图片行为无回归 | `src/app/image_service.rs` 的 `unsafe_destinations_are_rejected_before_filesystem_access`、`missing_directory_and_oversize_files_are_typed_errors`、`image_bytes_reader_enforces_limits_and_format_hints_are_shared`；`tests/p11_image_tabs.rs`；`src/ui_bridge/wysiwyg.rs` 的 `image_cache_loads_relative_png_and_clears_on_document_switch`、`missing_and_remote_images_degrade_to_placeholders` |
| P7R-AC6 | 通用质量门禁通过（口径与命令见 `doc/verification.md` 第 1 节） | `scripts/check.ps1`、`scripts/check.sh` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --test p7_image_refresh
cargo test --lib image_service
cargo test --bin chainnote image
```

## 5. 相关文档

- 已知限制：[`doc/known-limitations.md`](../known-limitations.md) 第 4 节
- 用户操作：[`doc/user-guide.md`](../user-guide.md) 第 6 节
- 决策记录：[`doc/decisions/ADR-0022-image-refresh.md`](../decisions/ADR-0022-image-refresh.md)
