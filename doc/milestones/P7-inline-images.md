# P7 行内图片

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-18；归档快照，状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | v1.0 后候选（不改变已发布的 v1.0 范围） |
| 依赖 | P7 本地图片第一/二阶段、P7 图片刷新 |
| 关联决策 | [ADR-0023](../decisions/ADR-0023-inline-images.md) |

## 1. 目标

让与文字同行的单行本地图片在 WYSIWYG 中显示为有界行内缩略图，同时保留 Markdown 源文本为唯一事实来源：光标进入源码范围或点击图片即可直接编辑，离开后恢复图片；加载、占位、缓存与刷新沿用本地图片现有安全边界。

## 2. 范围

包含：

- 段落、标题、列表项、引用和脚注正文中的单行本地行内图片 `![alt](本地路径)` 显示为 1.5 em × 1.25 em 有界行内槽，保持纵横比；
- 行内图片槽参与软换行、行高、光标、选区与命中测试，作为原子单元不跨可视行拆分；
- 非活动态显示图片或 alt/错误占位；光标接触源码范围或点击槽进入原始 Markdown 编辑，离开恢复图片；只读预览不显示源码；
- 复用本地图片路径安全、格式白名单、16 MB/32 MP 限制、文档级缓存与按需要解码；
- 行内图片右键“刷新图片”、标签激活元数据复核与同一本地路径别名同步失效；
- 加载、显隐、刷新只改变视图，不改变 Markdown 文本、revision、脏状态、撤销/重做、光标、选区与滚动；
- 用户指南、已知限制、README、路标与 CHANGELOG 同步。

不包含：

- 表格单元格内的行内图片；
- 跨多行的图片语法；
- 位于链接标签内的图片（例如徽章式嵌套图片链接）；
- 图片固有尺寸排版、自然尺寸切换、缩放/平移/旋转、动画播放、图文环绕；
- 远程 URL、`data:`、`file:`、UNC/设备路径与 HTML 资源加载；
- 文件监视、后台轮询、P11 图片页签刷新与 P5 完整比例字体排版。

## 3. 验收项

验收项由自动化测试与质量门禁覆盖；每个验收项对应下表的测试或命令。

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P7I-AC1 | 行内图片按有界原子槽渲染，参与软换行且不拆分源码范围；光标接触源码范围显示原文，离开恢复槽宽 | `tests/p7_inline_images.rs` 的 `inline_image_occupies_a_bounded_slot_and_reveals_at_the_caret`；`src/core/wysiwyg.rs` 的 `inline_images_use_atomic_slots_and_reveal_source_at_the_caret`、`inline_images_stay_atomic_when_soft_wrapping`、`inline_image_at_a_lazy_quote_continuation_start_is_not_a_block_prefix` |
| P7I-AC2 | 表格单元格、跨行语法与链接标签内图片保持原有源文本/排除行为 | `tests/p7_inline_images.rs` 的 `inline_images_are_excluded_from_tables_and_nested_links`；`src/core/wysiwyg.rs` 的 `table_and_nested_link_images_stay_source_text` |
| P7I-AC3 | 行内图片按可见行加载并复用缓存；缺失与远程目标显示 alt/错误占位；右键刷新、激活复核与受影响行通知覆盖行内图片 | `src/ui_bridge/wysiwyg.rs` 的 `inline_images_render_in_the_text_flow_and_reveal_source_at_the_caret`、`inline_images_degrade_to_placeholders_for_missing_and_remote_targets`、`context_target_marks_inline_image_spans`、`inline_image_refresh_notifies_and_reloads_the_affected_row`；`src/ui_bridge/wysiwyg.rs` 的现有缓存复核与强制刷新测试 |
| P7I-AC4 | Slint 渲染槽宽度与叠加图片/占位，布局不重复计算；既有基线 sentinel、主题字体与只读回归保持 | `tests/p7_inline_images.rs` 的 `inline_image_slot_and_overlay_are_wired`、`inline_image_constant_matches_the_bounded_slot`；`tests/m8_5_ui_theme.rs`；`tests/p7_image_refresh.rs` |
| P7I-AC5 | 用户文档、已知限制与界面文案同步 | `tests/i18n_catalog.rs`、`tests/m9_package_docs.rs` |
| P7I-AC6 | 通用质量门禁通过（口径与命令见 `doc/verification.md` 第 1 节） | `scripts/check.ps1`、`scripts/check.sh` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --test p7_inline_images
cargo test --lib inline_image
cargo test --bin chainnote inline_image
```

## 5. 相关文档

- 已知限制：[`doc/known-limitations.md`](../known-limitations.md) 第 3–4 节
- 用户操作：[`doc/user-guide.md`](../user-guide.md) 第 3、6 节
- 决策记录：[`doc/decisions/ADR-0023-inline-images.md`](../decisions/ADR-0023-inline-images.md)
