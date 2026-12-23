# P23 图片插入入口与位图剪贴板

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-23；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（v1.0 之后；不改变 v1.0 范围与发布门禁） |
| 依赖 | M3、M4、M8、P7、P11、P22 |
| 关联决策 | [ADR-0032](../decisions/ADR-0032-image-insertion.md) |

## 1. 目标

补全图片插入体验的两个阶段：提供显式“插入 → 图片…”多选文件入口并让未保存文档先走另存为再继续插入；支持从系统剪贴板的截图/位图粘贴为 PNG，复用既有 `assets/` 写入、命名、安全限制与 Markdown 插入管线。

## 2. 范围

包含：

- `app::image_paste` 统一 `ImageSource::{File, Bytes}`、`paste_image_sources`、`encode_png_rgba` 与 `clipboard_image_name`；文件复制与字节写入共用校验、命名、Markdown 转义和失败回滚；
- `app::file_service::write_bytes_to_new` 以 `create_new` 写入新图片资产，不覆盖已有文件，失败删除部分目标；
- `app::platform::file_dialog::pick_images` 多选图片文件对话框，复用打开对话框的图片扩展名过滤器；
- 编辑器右键“插入 → 图片…”菜单项（`Icons.image`、回调与翻译），选中文件后与粘贴图片共用插入路径；
- 插入或粘贴图片时未保存文档复用正常另存为流程，保存成功再继续；取消或失败不写入资产、不修改 Markdown；
- `app::platform::clipboard` 读取剪贴板 RGBA 位图；`Ctrl+V` 顺序为图片文件 → 位图 → 文本；位图编码 PNG（`image-YYYYMMDD-HHMMSS.png`，UTC）并受 16 MB / 32 MP 限制；
- 只读块与表格单元格继续拒绝；Wysiwyg 与 Source 均支持；用户指南、已知限制、README、roadmap、CHANGELOG 与中文文案同步。

不包含：

- 从文件管理器拖放图片到编辑区；
- 可配置 `assets/` 目录、项目级图片目录、图片重命名/迁移或孤儿资产清理；
- 撤销时删除已写入 `assets/` 的文件；
- 表格单元格内行内图片渲染、跨多行图片或链接标签内图片；
- 远程 URL、`data:`/`file:`、UNC 与设备路径加载（继续拒绝）；
- 截图编辑、缩放/自然尺寸、动画播放与文件监视/后台轮询。

## 3. 验收项

验收项由自动化测试与质量门禁覆盖；每个验收项对应下表的测试或命令。

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P23-AC1 | 右键“插入”菜单出现“图片…”项与图标，回调/桥接/文件多选对话框已接线，英文源与中文翻译进入目录 | `cargo test --test p23_image_insert insert_image_menu_entry_is_wired_to_the_picker_and_translated`；`cargo test --lib app::platform::file_dialog::tests::image_dialog_filter_matches_the_supported_extensions`；`cargo test --test i18n_catalog` |
| P23-AC2 | 图片写入管线统一支持文件与字节源：字节源创建新文件、碰撞后缀、校验失败不创建 `assets/`、回滚删除本次创建文件；RGBA 编码 PNG 且拒绝非法尺寸/像素超限；UTC 文件名可复现 | `cargo test --lib app::image_paste`；`cargo test --lib app::file_service::tests::write_bytes_to_new_writes_once_and_never_overwrites` |
| P23-AC3 | 插入文件图片复制到 `assets/` 并插入独立图片行、可一次撤销；表格单元格内拒绝且不写盘；位图剪贴板编码为 PNG 并写入独立图片行 | `cargo test --bin chainnote inserting_image_file_copies_to_assets_and_is_one_undo`；`cargo test --bin chainnote inserting_image_file_into_a_table_cell_is_rejected_without_writing`；`cargo test --bin chainnote inserting_clipboard_bitmap_encodes_png_and_inserts_image_row` |
| P23-AC4 | 未保存文档插入图片先复用另存为，保存成功后返回路径并落盘；取消另存为返回无路径且保留草稿；`Ctrl+V` 优先级为图片文件 → 位图 → 文本 | `cargo test --bin chainnote unsaved_document_saves_as_before_image_insert_continues`；`cargo test --bin chainnote cancelled_save_as_aborts_image_insert_without_changes`；`cargo test --test p23_image_insert clipboard_paste_order_is_files_then_bitmap_then_text`；`cargo test --lib app::platform::clipboard` |
| P23-AC5 | 新增用户可见文案在 Rust 翻译与 `zh_CN` 目录均有非空条目；打包文档清单与链接检查通过 | `cargo test --test p23_image_insert new_image_messages_have_zh_cn_catalog_entries`；`cargo test --test i18n_catalog`；`cargo test --test m9_package_docs` |
| P23-AC6 | 既有图片、刷新、剪贴板、设置与编辑回归保持，通用门禁通过（命令与口径见 `doc/verification.md` 第 1 节） | `cargo test --test p7_image_refresh`；`cargo test --test p7_inline_images`；`cargo test --test p11_image_tabs`；`cargo test --test p18_system_clipboard_paste`；`cargo test --test p22_refresh_document`；`cargo test --all-targets`；`scripts/check.sh` / `scripts/check.ps1` |

## 4. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试：

```bash
cargo test --lib image_paste
cargo test --lib app::platform::clipboard
cargo test --lib app::platform::file_dialog
cargo test --bin chainnote image_insert
cargo test --test p23_image_insert
cargo test --test i18n_catalog
cargo test --test m9_package_docs
cargo test --all-targets
```

## 5. 边界记录

- 位图剪贴板仅把系统剪贴板提供的 RGBA 位图编码为 PNG 并写入文档同目录 `assets/`；文件名使用 UTC 时间 `image-YYYYMMDD-HHMMSS.png`，同一秒重名追加 `-2`/`-3`。
- 粘贴顺序为图片文件 → 位图 → 文本；位图读取失败且剪贴板没有文本时显示类型化错误，有文本时回退文本。
- 未保存文档会先进入现有另存为流程（包括取消与冲突处理）；保存成功后插入图片，取消或失败不产生 `assets/` 与 Markdown 修改。
- 只读块与表格单元格内拒绝插入/粘贴图片；图片仍受单文件 16 MB、解码后 32 MP 与本地路径安全限制；撤销只恢复 Markdown，不删除已写入的资产。
- 完整行为边界见 `doc/known-limitations.md` 第 4 节，操作说明见 `doc/user-guide.md` 第 6 节。
