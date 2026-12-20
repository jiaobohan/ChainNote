# P22 工具栏刷新当前文档

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-20；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（v1.0 之后；不改变 v1.0 范围与发布门禁） |
| 依赖 | M3、M4、M8、M10.8、P15、P16、P11 |
| 关联决策 | 无新增 ADR（复用既有 `reload_from_disk`/`reload_active_from_disk` 与 M10.8 未保存/外部修改保护） |

## 1. 目标

在工具栏“保存文档”按钮旁提供刷新按钮，点击后重新从磁盘加载当前已保存文本标签的内容；干净文档直接重载，脏文档先经既有未保存修改对话框确认，不引入文件监视、后台轮询或新的保存/重载算法。

## 2. 范围

包含：

- 工具栏在保存按钮右侧相邻位置新增 `Icons.refresh` 刷新按钮，悬停提示 `Refresh document`（zh_CN：`刷新文档`），回调 `refresh-document-requested` 经 `ui_bridge::refresh_active_document` 转发；新增 `can-refresh-document` 属性由 `EditorController::can_refresh_document` 驱动启用状态。
- 启用范围：仅已保存文本标签（含非 UTF-8 只读文本）。未保存的 `Untitled` 标签与只读图片页签禁用；只读预览与编码只读文本仍可刷新。
- 干净文档：直接调用既有 `reload_from_disk` 无条件读取磁盘当前内容，经 `reload_active_from_disk` 与 `reload_active_tab_keep_layout` 保持光标/选区（按新文本钳制）、滚动视口、模式与只读状态；复用已有重载重置撤销/重做历史、查找状态与手动显示编码，非 UTF-8 文本重新识别编码，图片缓存按既有激活复核更新。
- 脏文档：新增 `PendingAction::Reload`，复用既有 `request_action`/未保存修改对话框（保存 / 放弃修改 / 取消）；取消保留本地内容与脏状态，放弃修改后执行重载并替换为磁盘内容，保存成功后继续重载（保存遇外部修改继续走既有覆盖保存 / 另存为 / 取消流程，确认后继续待执行的重载），未保存文档保存为另存为后同样继续重载新路径。
- 读取失败/文件缺失：沿用 `reload_active_from_disk` 错误处理，保留当前缓冲区、显示类型化错误并同步本地磁盘状态，不崩溃、不清空文本。
- 不改变其他标签、文件树、最近文件、会话或设置；按钮不占用新快捷键，不引入文件监视或后台轮询。

不包含：

- 图片页签刷新（继续由 WYSIWYG 图片行右键“刷新图片”与文档重载复核覆盖，P11 页签保持禁用）；
- 未保存 `Untitled` 文档或无路径标签的刷新；
- `F5`/自定义快捷键、批量刷新所有标签、自动刷新/文件监视/轮询；
- 修改 Markdown 解析、文档模型、保存原子替换、版本演进或撤销/重做算法；
- 文件树/子节点面板/最近文件列表的手动刷新（继续使用各自既有入口）。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P22-AC1 | 刷新按钮紧邻保存按钮右侧，使用 `Icons.refresh`，提示文案进入 zh_CN 翻译；`can-refresh-document` 属性、回调、桥接与控制器判定已接线 | `cargo test --test p22_refresh_document refresh_button_is_wired_next_to_save_and_translated`；`cargo test --test i18n_catalog` |
| P22-AC2 | 干净已保存文本标签直接重载磁盘当前内容（不依赖时间戳变化），保持模式与光标、清理历史且保持干净 | `cargo test --test p22_refresh_document clean_document_refresh_reloads_disk_content_and_preserves_view` |
| P22-AC3 | 脏文档点击刷新复用未保存修改决定：取消保留本地修改与脏状态；放弃修改后继续重载并替换为磁盘内容；保存成功后继续重载 | `cargo test --test p22_refresh_document dirty_document_refresh_reuses_unsaved_decision_and_reloads_after_discard` |
| P22-AC4 | 脏文档刷新选择保存时继续受外部修改保护，确认覆盖后保留待执行重载并重载已保存内容 | `cargo test --test p22_refresh_document dirty_refresh_save_keeps_external_change_guard_before_reload` |
| P22-AC5 | 文件缺失/读取失败保留当前缓冲区与脏状态并返回类型化错误；未保存 `Untitled` 与图片页签禁用刷新，非 UTF-8 只读文本仍可刷新 | `cargo test --test p22_refresh_document missing_file_refresh_keeps_buffer_and_reports_typed_error`；`cargo test --test p22_refresh_document refresh_is_disabled_for_untitled_and_image_tabs_but_available_for_readonly_text`；`cargo test --test p15_non_utf8_readonly`；`cargo test --test p16_encoding_switch reload_clears_manual_display_encoding_and_restores_auto_metadata` |
| P22-AC6 | 既有图片查看页签、图片刷新、外部修改保护、布局/编辑与通用门禁无回归 | `cargo test --test p11_image_tabs`；`cargo test --test p7_image_refresh`；`cargo test --test m10_8_external_change`；`cargo test --all-targets`；`scripts/check.sh` / `scripts/check.ps1` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --test p22_refresh_document
cargo test --test p15_non_utf8_readonly
cargo test --test p16_encoding_switch
cargo test --test p11_image_tabs
cargo test --test p7_image_refresh
cargo test --test m10_8_external_change
cargo test --test i18n_catalog
cargo test --all-targets
```

## 5. 边界记录

- 刷新按钮仅重新读取当前活动文本标签的磁盘内容；不会切换标签、重扫文件树、刷新其他标签或修改会话/最近文件。
- 脏文档不会静默丢弃修改：必须先选择保存、放弃修改或取消；保存路径可能进入既有外部修改冲突流程。放弃修改后的重载会按既有重载规则清空撤销/重做历史、查找状态与临时链接输入，并恢复自动识别编码。
- 未保存的 `Untitled` 标签与独立图片查看页签禁用刷新；图片行刷新与文档重载图片元数据复核仍走既有入口。
- 没有文件监视或后台轮询，停留在当前标签时不交互的外部修改仍需点击刷新或重新激活标签；刷新失败保留原缓冲区并在错误条提示。
- 完整行为边界见 `doc/known-limitations.md` 第 5 节，操作说明见 `doc/user-guide.md` 第 9 节。
