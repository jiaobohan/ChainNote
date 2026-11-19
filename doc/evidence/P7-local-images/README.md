# P7 本地图片显示证据（第一阶段）

- 日期：2026-11-10（2026-11-19 图片行编辑 follow-up）
- 平台：Windows 11 x64（当前开发机）
- 构建：debug（GUI 截图）、release（门禁/构建）
- 范围：独立图片块 `![alt](local.png)` 的本地缩略图、固定 180 px 行高、
  文档目录解析、错误降级、图片行 Wysiwyg 编辑、文档作用域图片缓存；不含
  行内图片、自然尺寸、刷新、插入/拖放、远程/`data:`/HTML 图片

## 1. 自动化门禁

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo test --all-targets` | 通过 |
| `cargo build --release` | 通过 |

完整输出见 [`quality-gate.txt`](quality-gate.txt)；2026-11-19 图片行编辑 follow-up 的门禁输出见 [`image-editing-quality-gate.txt`](image-editing-quality-gate.txt)。

新增/相关测试：

- `src/app/image_service.rs`
  - `relative_destination_resolves_against_the_document_directory`
  - `absolute_destination_does_not_need_a_document_path`
  - `relative_destination_requires_a_saved_document`
  - `percent_encoded_destinations_are_decoded`
  - `unsafe_destinations_are_rejected_before_filesystem_access`
    （`http(s)`、`data:`、`file:`、`C:relative`、UNC、设备路径、编码后的
    UNC/`%00`）
  - `missing_directory_and_oversize_files_are_typed_errors`
- `src/core/markdown/mod.rs`
  - `standalone_image_keeps_alt_destination_and_title`
  - `windows_drive_image_keeps_the_raw_backslash_destination`
    （`C:\tmp\.hidden\a.png` 的 CommonMark 解码结果保留原始反斜杠，
    供绝对路径回退）
- `tests/wysiwyg_editing.rs`
  - `image_only_line_renders_as_an_editable_image_row_without_a_blank_line`
    （独立图片块、列表内图片行，以及被 CommonMark 折叠进段落的 image-only
    行携带 destination 和 180 px 行高；图片行仍可编辑，相邻正文不继承图片元数据）
  - `find_replace_edits_table_cells_and_images_but_skips_readonly_placeholders`
    （图片目标可查找替换，raw HTML 仍只读）
- `src/ui_bridge/wysiwyg.rs`
  - `image_cache_loads_relative_png_and_clears_on_document_switch`
    （真实 1×1 PNG 解码、文档切换清空缓存；未激活时 `show_image`，
    caret 进入图片行后 `image_source` 为真且隐藏缩略图）
  - `image_cache_loads_an_absolute_png_without_a_document_path`
    （带空格绝对路径、无文档路径也可显示）
  - `missing_and_remote_images_degrade_to_placeholders`
- `src/app/image_service.rs`
  - `raw_windows_drive_destination_recovers_an_escaped_separator`
    （CommonMark 吃掉 `\.` 的反斜杠后，按原始 source 路径回退成功）
- `tests/wysiwyg_roundtrip.rs`
  - `readonly_layout_blocks_table_chrome_and_html_edits_but_not_images`
    （表格/HTML 仍只读，图片行可编辑）
- 现有 Markdown 快照已更新 `Block::Image` 的 destination/title 输出。

## 2. Windows GUI 冒烟

用于截图的应用与样例：

- 应用：`target/debug/chainnote.exe`
- 样例：`target/p7-smoke/note.md`，引用同目录 `image.png`、缺失图片和
  远程 URL
- 样例 Markdown（放在临时目录，`image.png` 为同目录 PNG 副本）：

```markdown
# 本地图片渲染冒烟

独立图片块（相对路径）：

![表格展示](image.png)

缺失图片降级：

![不存在的图片](missing.png)

远程图片不加载：

![远程图片](https://example.com/a.png)

行内图片保持占位：文字 ![行内](image.png) 结束。
```

- 截图命令：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File spikes/capture-window.ps1 \
  -Executable target/debug/chainnote.exe \
  -Output doc/evidence/P7-local-images/local-image-and-fallback.png \
  -Arguments target/p7-smoke/note.md -WaitSeconds 10 -SettleSeconds 2 \
  -Width 1100 -Height 800

powershell -NoProfile -ExecutionPolicy Bypass -File spikes/capture-window.ps1 \
  -Executable target/debug/chainnote.exe \
  -Output doc/evidence/P7-local-images/remote-image-fallback.png \
  -Arguments target/p7-smoke/note.md -WaitSeconds 10 -SettleSeconds 2 \
  -Width 1100 -Height 800 -KeysToSend "{PGDN}"
```

结果：

- [`local-image-and-fallback.png`](local-image-and-fallback.png)：本地相对路径
  `image.png` 显示为缩略图；缺失图片显示 alt、错误原因和“点击此行编辑 Markdown”提示；
- [`remote-image-fallback.png`](remote-image-fallback.png)：远程 URL 不加载，
  显示“不支持远程地址、data: 或 file: 图片”；
- [`absolute-path-matrix.png`](absolute-path-matrix.png)：`C:/...`、`C:\...`
  绝对路径均显示；`file:///...` 按安全策略拒绝；带空格/百分号编码路径另行验证；
- [`absolute-backslash-dot-dir.png`](absolute-backslash-dot-dir.png)：反斜杠
  绝对路径包含 `\.hidden` 目录时，CommonMark 会把 `\.` 解码为 `.`；
  `image_service` 用原始 source 路径回退后仍能显示；
- [`image-only-line-without-blank.png`](image-only-line-without-blank.png)：
  `[链接](./picture.jpg)` 下一行直接写 `![图片](D:/.../image.png)`、中间没有
  空行时，图片仍按 180 px 本地图片行显示；这是用户报告中在图片上方插入空行
  后才正常的场景；
- [`image-row-background.png`](image-row-background.png)：图片行背景与编辑器
  一致，左侧不再绘制橙色只读警告条；
- [`image-row-active-source.png`](image-row-active-source.png)：点击图片行后，
  缩略图替换为居中的原始 Markdown 文本；该行可直接编辑；
- [`image-row-placeholder-background.png`](image-row-placeholder-background.png)：
  缺失/远程图片的占位卡片也使用编辑器背景，只保留边框和错误说明；
- 图片行未激活时保留缩略图/占位；激活后是可编辑的 Markdown 源行，输入/删除/
  格式化/Enter/Backspace/查找替换均生效，离开后恢复缩略图。

## 3. 缓存与性能

`ui_bridge::ImageCache` 的上限：

- 最多 8 个条目；
- 最多 128 MB 解码 RGBA 字节（`width * height * 4`；编码字节不再作为缓存预算，
  2026-11-15 性能第三阶段修正，避免多张 32 MP 图片接近 1 GB）；
- 单张解码像素上限 32 MP；
- 单文件编码上限 16 MB（`app::image_service`）；
- 文档路径变化时清空全部条目；
- 失败结果同样缓存，避免重复磁盘访问。

图片仅在 Slint `ListView` 请求可见行时解码，10 MB/大量图片文档不会在打开时
一次性加载全部图片。首次加载为同步解码；图片刷新、异步解码和自然尺寸在后续
阶段评估。

## 4. 无空行图片行检查结论

CommonMark 会把相邻行合并为一个段落，因此下面这种写法不会产生
`Block::Image`：

```markdown
[青子链接](./picture.jpg)
![青子图片](D:/LifeOS/human/picture.jpg)
```

修复前该行只有只读占位；修复后解析出的 inline image run 携带
`ImageInfo`，Wysiwyg 仍按本地图片行显示。只有“整行内容就是一张图片”时
才进入该路径；`see ![x](a.png)` 这类正文内图片仍保持 Markdown 源文本。

## 5. 绝对路径检查结论

| 输入 | 结果 |
| --- | --- |
| `D:/.../image.png` | 显示 |
| `D:\...\image.png` | 显示 |
| `<D:/.../absolute image.png>` | 显示（尖括号保留空格） |
| `D:/.../absolute%20image.png` | 显示（百分比解码） |
| `file:///D:/.../image.png` | 按 P7 安全规则拒绝，显示占位 |
| `C:\...\.hidden\a.png` | 显示；解码丢失 `\.` 时按 raw source 回退 |
| 不存在的绝对路径 | 显示 alt + “图片文件不存在” |

绝对路径不依赖 Markdown 文件是否已保存；相对路径仍必须能确定文档目录。

## 6. 待验收项

- 项目所有者视觉/交互复核；
- 800×600、150%/200% 缩放下的图片行/占位截图；
- 1 MB 文档含图片的滚动/首次加载耗时记录；
- Windows/macOS/Linux 路径与大小写行为复跑（开发期仅 Windows）。

## 7. 图片行直接编辑与 Backspace 修复（2026-11-19）

问题：图片行被整体视为只读占位，光标进入后只能查看源码；按 Enter 或从下一行
按 Backspace 跨过图片行结尾会触发 `READONLY_BLOCK_ERROR`，顶部错误条改变编辑区
高度，无法在图片附近继续写作。

修复：`RowKind::Image` 不再属于只读块，`Block::Image` 的布局 span 也改为可编辑。
未激活图片行仍渲染缩略图/占位卡片；光标进入后显示原始 Markdown 并可输入、删除、
Enter、Backspace、格式化、链接和查找替换。图片源编辑回退完整 Markdown 重解析，
离开后若仍解析为独立图片则恢复缩略图。Table/raw HTML/front matter/reference
定义仍只读，W4 每标签只读模式仍优先阻止所有编辑。

验证：

- `core::wysiwyg::tests::image_rows_are_editable_wysiwyg_lines`：图片源、行尾和
  图片后的换行均可编辑，图片不在 `readonly_ranges`；
- `app::editor_controller::tests::image_rows_and_the_newline_after_them_stay_editable`：
  从下一行 Backspace 删除图片行结尾的换行可提交到控制器；
- `tests/wysiwyg_editing.rs` 的图片行测试与 `tests/wysiwyg_roundtrip.rs` 的
  表格/HTML 只读、图片可编辑断言；
- Windows GUI：点击图片行后输入文字、Enter/Backspace 正常，无错误条；离开图片行
  后缩略图恢复；缺失图片占位卡片提示“点击此行编辑 Markdown”；
  [`image-row-editing.png`](image-row-editing.png)、
  [`image-row-leaves-thumbnail.png`](image-row-leaves-thumbnail.png)、
  [`image-row-placeholder-editable.png`](image-row-placeholder-editable.png)；
- 同一轮 `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets`、`cargo build --release` 通过。

图片行编辑使用完整重解析（尚未进入 P8 的毫秒级增量路径）；图片文件缓存/安全规则
不变，行内图片、自然尺寸、刷新与插入仍不在本阶段范围。
