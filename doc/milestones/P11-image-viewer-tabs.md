# P11 图片查看页签

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-16；自动化测试通过） |
| 目标版本 | v1.0 后候选（不阻塞当前 v1.0 发布收尾） |
| 依赖 | P7（本地图片校验/格式白名单）、M8（标签/会话）、M10（文件夹树） |
| 关联决策 | [ADR-0019](../decisions/ADR-0019-image-viewer-tabs.md) |

## 1. 目标

把本地图片文件作为独立、只读的标签页打开，复用现有标签、文件夹树、最近路径和会话恢复，而不是要求用户先写 Markdown 才能看图。

支持扩展名（大小写不敏感）：`png`、`jpg`、`jpeg`、`gif`、`webp`、`bmp`、`ico`、`svg`、`svgz`。GIF/WebP 只显示第一帧。单文件编码上限 16 MB，解码后像素上限 32 MP。

## 2. 范围

包含：

- 文件对话框图片过滤器、文件夹树点击、命令行与会话恢复打开图片；
- 独立只读页签，按窗口适配显示，底部显示文件名、像素尺寸和编码大小；
- 标签切换/关闭/锁定/重命名文件、文件夹定位、外部修改检测、会话恢复；
- 文件移动/重命名/删除时同步或关闭图片页签；
- 缺失、超限、解码失败的类型化错误占位；
- 图片页签禁用保存、另存为、查找、格式化、模式切换和粘贴；
- 用户文档与已知限制同步。

不包含：

- 缩放、平移、旋转、幻灯片、自然尺寸切换；
- 图片编辑、裁剪、格式转换；
- 动画播放；
- 远程 URL、`data:`、`file:`、UNC/设备路径；
- 行内图片、WYSIWYG 图片行的自然尺寸/刷新（仍属 P7 剩余项）。

## 3. 验收项

验收项由自动化测试与质量门禁覆盖；每个验收项对应下表的测试或命令。

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P11-AC1 | 文件对话框可选图片并在新页签打开；文件夹树点击图片同样打开 | `p11_image_tabs` 的 `image_dialog_and_folder_tree_open_paths_are_wired` |
| P11-AC2 | 页签标题为图片文件名；切换/关闭/锁定/重命名与文本页签一致 | `p11_image_tabs` |
| P11-AC3 | 图片按窗口适配显示，GIF/WebP 显示第一帧，SVG/SVGZ 正常渲染 | `p11_image_tabs` 的 `image_dialog_and_folder_tree_open_paths_are_wired`、`enabled_decoders_cover_png_and_svg_without_a_window`、`enabled_decoders_cover_the_paste_whitelist` |
| P11-AC4 | 图片页签只读：保存/另存为/查找/格式化/模式切换/粘贴均无效果，状态栏显示只读 | `p11_image_tabs` 的 `image_tab_ui_is_read_only_and_keeps_global_shortcuts`、`opening_an_image_creates_a_read_only_image_controller` |
| P11-AC5 | `Ctrl+Tab`、`Ctrl+W`、`Ctrl+O`、`Ctrl+Q` 在图片页签仍可用 | `p11_image_tabs` 的 `image_tab_ui_is_read_only_and_keeps_global_shortcuts` |
| P11-AC6 | 缺失、>16 MB、>32 MP、损坏文件显示错误占位且不崩溃、不写盘 | `image_service`、`p11_image_tabs` 的 `missing_image_is_a_typed_error_instead_of_a_virtual_text_note` |
| P11-AC7 | 会话恢复图片页签；重启后路径、锁定和激活顺序保留 | `p11_image_tabs` |
| P11-AC8 | 应用内重命名/移动/删除文件后图片页签路径同步或关闭 | `p11_image_tabs` |
| P11-AC9 | 中文/英文界面中的新提示均已翻译 | `i18n_catalog` |
| P11-AC10 | `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`、`cargo build --release` 通过 | `scripts/check.ps1`、`scripts/check.sh` |

## 4. 验证命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

定向测试：

```bash
cargo test --test p11_image_tabs
cargo test --lib image_service
```

## 5. 相关文档

- 已知限制：[`doc/known-limitations.md`](../known-limitations.md) 第 4 节
- 用户操作：[`doc/user-guide.md`](../user-guide.md) 第 6 节
