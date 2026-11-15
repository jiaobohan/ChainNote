# W4 只读预览 — 证据

> 日期：2026-11-16
>
> 状态：实现与自动化验证完成；Windows GUI 手工验收待项目所有者。
>
> 规范：[`doc/milestones/W4-read-only-preview.md`](../../milestones/W4-read-only-preview.md)

## 1. 交付摘要

- 面包屑操作行新增锁形只读按钮；按钮状态跟随当前标签的 `EditorController::is_read_only`；
- `WysiwygLayout` 新增只读快照状态：进入只读时清除 active caret，并把原活动行按隐藏标记重新换行；
- 只读时普通行不再显示 `#`、`**`、反引号、链接语法、Setext 下划线等源标记；
- 只读时图片行保持缩略图/占位，不再因点击切换为 `![alt](path)`；
- 只读时表格活动单元格使用渲染后的行内样式，不显示 `**`/`|` 等源标记；右侧/下方增行/增列 `+` 条带隐藏；
- 隐藏 IME 输入在 Wysiwyg/Source 两种模式下都标记为 `read-only`；
- `EditorController` 在只读时拒绝文本编辑、格式化、链接、任务勾选、缩进、表格结构命令、撤销/重做和替换；
- 只读不禁用保存/另存为/关闭/查找/选择/复制；状态栏显示“只读”；
- 关闭只读后恢复光标附近标记显隐、编辑、右键菜单编辑项和原撤销历史。

## 2. 代码位置

| 文件 | 改动 |
| --- | --- |
| `src/core/wysiwyg.rs` | `WysiwygLayout::read_only`、`is_read_only`、`set_read_only`、`clear_active_caret`；只读时 `set_active_caret` 不清求标记，`rewrap` 忽略 active 标记 |
| `src/app/editor_controller.rs` | 每标签 `read_only`；`set_read_only`；编辑/撤销/重做/替换守卫；替换文档时重置 |
| `src/ui_bridge/mod.rs` | 只读锁按钮回调、`refresh_status` 同步 `read-only` |
| `src/ui_bridge/wysiwyg.rs` | 只读布局重建、标记显隐、表格单元格/图片预览、隐藏输入、菜单与编辑入口守卫、`apply_read_only` |
| `ui/app-window.slint` | `read-only` 属性/回调、锁形按钮、状态栏“只读”、只读时隐藏格式栏并禁用格式按钮 |
| `ui/controls.slint` | `Icons.lock`/`Icons.unlock` |

## 3. 新增自动化覆盖

| 测试 | 覆盖 |
| --- | --- |
| `core::wysiwyg::tests::read_only_layout_keeps_active_markers_hidden` | 只读清除 active、按隐藏标记换行、再次点击不显示标记、关闭后恢复 |
| `app::editor_controller::tests::read_only_blocks_edits_and_undo_but_keeps_history` | 只读拒绝编辑/全文替换/撤销/重做；取消后历史仍可撤销 |
| `app::editor_controller::tests::read_only_resets_when_a_different_document_is_adopted` | 替换文档恢复可编辑 |
| `ui_bridge::wysiwyg::tests::read_only_rows_hide_active_markers_and_keep_media_rendered` | 活动标题/粗体行隐藏标记；图片行点击仍保持占位 |
| `ui_bridge::wysiwyg::tests::read_only_table_cells_render_inline_styles_without_raw_markers` | 表格活动单元格只读时使用渲染行内样式 |
| `tests/wysiwyg_editing.rs::read_only_lock_button_and_status_are_wired_in_the_ui` | Slint 锁形按钮、只读属性/回调、状态栏“只读”、格式栏隐藏、隐藏输入只读绑定与锁图标 |

既有测试同时覆盖 W1 标记显隐、W3 表格、S1 Source 和 P7 图片，未出现回归。

## 4. 自动化门禁（Windows 11 x64）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo test --all-targets` | 通过：**36 个测试套件，597 passed，0 failed，19 ignored**（ignored 为既有 release 性能/手工基准） |
| `cargo build --release` | 通过 |

测试原始汇总日志：[`target/w4-test.log`](../../../target/w4-test.log)（本地产物，不提交）。
本次新增测试均包含在 `cargo test --all-targets` 中。

## 5. 手工验收状态

Windows GUI 手工脚本见路标文档第 5 节，当前**尚未执行**项目所有者复核。
待确认项：

- 锁形按钮勾选/取消、状态栏“只读”、800×600/150% 布局；
- 点击标题/粗体/链接/反引号不显示原文；
- 点击图片行仍显示缩略图/占位；
- 表格单元格保持行内样式，`+` 条带隐藏，表格结构命令无效；
- 输入/删除/格式化/链接/任务/撤销/重做全部不修改文档，关闭只读后恢复；
- Source 只读仍可移动光标/选择/复制/查找；
- 多标签只读状态独立，打开新文档恢复可编辑；
- 只读状态保存、另存为、关闭未保存保护正常。

在完成上述复核前，本路标保持“实现完成、待 Windows GUI 手工验收”，不改为“已完成”。

## 6. 已知限制

- 只读状态不持久化到会话/恢复快照；重启后恢复可编辑；
- 只读不锁定磁盘文件，保存/另存为仍可用；
- 不提供只读快捷键；
- 表格/图片/HTML 的既有只读占位仍显示其原文或占位徽标；
- 本机只完成 Windows x64 自动化验证，其他平台 GUI 验证随 M9 收尾计划执行。
