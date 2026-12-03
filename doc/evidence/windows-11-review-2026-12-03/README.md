# Windows 11 amd64 复核（2026-12-03）

> 状态：**自动化复核通过，项目所有者最终目视确认待补**。
> 本记录不替代 M9 要求的双平台干净环境验收，也不改变任何路标的“已完成”状态。

范围：2026-12-01/02 的 UI follow-up 与 Windows 11 质量门禁。复核平台为

- Windows 11 24H2 x86_64（`MINGW64_NT-10.0-26100`）；
- Rust 1.99.1；
- release 构建，窗口 1200×800；
- 测试文档 `fixtures/markdown/tables.md`，隔离 `APPDATA`/`LOCALAPPDATA`。

## 1. 质量门禁

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

结果：

```text
cargo fmt --all -- --check                  ok
cargo clippy --all-targets --all-features   ok
cargo test --all-targets                    48 suites, 884 passed, 0 failed, 19 ignored
cargo build --release                       ok
cargo test --release --test large_file      ok
PowerShell syntax check                     ok
```

## 2. UI 探针结果

| 复核项 | 操作 | 结果 | 截图 |
| --- | --- | --- | --- |
| 格式栏按钮 tooltip | 悬停 ≥1 s → 点击 → 继续悬停 → 移开 | 点击前显示“显示格式工具栏”；点击后更新为“隐藏格式工具栏”；移开立即消失 | [前](tooltip-format-reappears.png)、[后](tooltip-format-moved-away.png) |
| 只读按钮 tooltip | 同上 | 点击后状态栏显示“只读”，tooltip 更新为“关闭只读模式（恢复编辑并显示光标附近标记）”；移开消失 | [截图](tooltip-readonly-reappears.png) |
| Wysiwyg/Source 按钮 tooltip | 同上 | 点击后切到 Source，tooltip 更新为“切换到渲染模式”；移开消失 | [截图](tooltip-mode-reappears.png) |
| 设置对话框关闭按钮 | 悬停关闭按钮 ≥1 s → 点击关闭 → 移开 | 关闭前显示“取消 (Esc)”；对话框销毁后编辑器上无残留 | [前](settings-close-tooltip.png)、[后](settings-closed-no-tooltip.png) |
| 表格右侧 `+` 条带 | 光标进入表格 → 悬停右侧条带 → 点击增列 → 移开 | 显示“在右侧新增列”；点击后插入新列，条带重建后无残留 | [截图](table-column-tooltip.png) |
| 表格下方 `+` 条带 | 光标进入表格 → 悬停下方条带 → 点击增行 → 移开 | 显示“在下方新增行”；点击后插入新行，条带重建后无残留 | [前](table-row-tooltip.png)、[后](table-after-add-row-no-tooltip.png) |
| 标签右键重命名 | 右键标签 → 选择第一项“重命名…” → 输入新名称 → Enter | 菜单第一项为“重命名…”；`rename-me.md` 实际改名为 `renamed.md`，标签与路径同步 | [菜单](tab-rename-menu.png)、[结果](tab-rename-result.png) |
| `Untitled` 标签重命名 | 右键未保存标签 | 第一项“重命名…”显示为禁用 | [截图](untitled-tab-rename-disabled.png) |
| 子节点按钮 | 打开文件夹 + 文档节点模式 + 新建 Untitled 文档，悬停子节点按钮 | 按钮保留在活动栏并禁用，tooltip 为“保存文档后可查看子节点”；移开后消失 | [截图](child-nodes-disabled-tooltip.png) |
| 活动栏查找按钮 | 观察文件夹工作区活动栏 | 只有新建/打开、打开文件夹/文件结构/大纲/子节点、设置；无查找图标 | 见上方子节点截图 |

tooltip 第 4/6 步（“更多操作”菜单、键盘焦点）未单独截图；由
`tests/ui_tooltip.rs` 的 owner/dismiss 静态断言和 `IconButton` 的焦点 tooltip
接线覆盖，设置对话框关闭路径已实测。

空白文件夹笔记的行为由自动化测试覆盖并通过：

```text
cargo test --test m10_7_folder_notes   # 8 passed
cargo test --test m10_9_file_node_children  # 2 passed
cargo test --test file_service         # 30 passed
```

覆盖点：空白保存不创建 `.folder.md`；已有空笔记保存后删除；空白保存后标签保持
虚拟空文档且不污染最近文件；文件节点提升时空白笔记不落盘；只读/缺目录保存失败
仍保留原文件与脏状态。

## 3. 复核中发现并修复的 Windows 门禁问题

1. `app::local_path::normalize_lexical` 用 `Path::is_absolute()` 判断是否已到根。
   Windows 的 `\a\..\..\b` 是“有根但非绝对”，因此会保留 `..` 生成 `\..\b`。
   改为 `Path::has_root()`：有根路径不得越过根；Unix 行为不变。新增 Windows
   盘符绝对路径回归断言。
2. `.po` 文件在当前 Windows checkout 为 CRLF，`tests/i18n_catalog.rs` 的
   `^msgid "..."$` 与 `msgid ...\nmsgstr ...` 断言误报缺少翻译。测试解析前统一
   归一化为 LF；目录内容未变。

修复后上述 `scripts/check.ps1` 全量通过。

## 4. 未覆盖/未改变

- 本记录是自动化 UI 探针与截图检查，不是项目所有者的最终目视验收；
- 未在 Debian 13 重跑本轮 UI 探针；Debian 13 门禁沿用 2026-11-27 证据；
- 未执行 M9 的双平台干净环境、安装包/签名、CI 验收；
- 未改变 M8.6、M10.7、UI follow-up 或 M9 的路标状态。
