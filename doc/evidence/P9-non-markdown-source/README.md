# P9 非 Markdown 默认 Source — 证据

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
> 路标：[P9 非 Markdown 文件默认 Source 模式](../../milestones/P9-non-markdown-source.md)。

## 1. 自动化门禁

执行平台：Debian 13 x86_64 / KDE Wayland（开发机），release 构建与
`cargo test --all-targets` 均在本地完成。

| 门禁 | 结果 | 日志 |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 通过（exit 0） | `quality-gate.txt` |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过（exit 0） | `quality-gate.txt` |
| `cargo test --all-targets` | 通过（exit 0，含新增 13 项 P9 测试） | `quality-gate.txt` |
| `cargo build --release` | 通过（exit 0） | `quality-gate.txt` |

新增/更新测试：

- `tests/p9_non_markdown_source.rs`：13 项，覆盖扩展名矩阵、`Untitled`、设置开/关、
  Auto 在重命名/另存为时跟随 Markdown↔非 Markdown、Manual 保持、外部重载、
  `TabManager` 替换/重复打开、会话 roundtrip、旧 DTO 缺省、崩溃快照。
- `src/app/node_title.rs`：`is_markdown_path` 大小写、`.mdown`、无扩展名、dotfile。
- `src/app/settings.rs`、`tests/m9_settings.rs`：`source_for_non_markdown` 默认值与
  持久化；`tests/m9_theme.rs`：设置开关的 Slint 接线静态检查。

## 2. 行为矩阵

| 场景 | 结果 |
| --- | --- |
| `.md` / `.markdown` / `.mdown` / `.MD` | Wysiwyg |
| `.txt` / `.json` / 无扩展名 | Source |
| `Untitled` | Wysiwyg |
| 手动切换后再 Save As/rename 跨类型 | 保持手动模式 |
| 自动模式 Save As/rename 跨类型 | 跟随新类型默认 |
| 自动模式同类型改名/移动 | 保持当前模式 |
| 外部修改重载 | 保持模式与 Auto/Manual |
| 会话/崩溃恢复 | 恢复保存的模式与 Auto/Manual |
| 设置关闭 | 之后的新打开默认 Wysiwyg；已打开标签不变 |

## 3. 当前平台 GUI 验证

已执行（2026-11-22，Debian 13 x86_64 / KDE Wayland，Xvfb 不参与；使用
`scripts/capture-window.sh` 截取活动窗口）：

| 证据 | 结果 |
| --- | --- |
| `plain-txt-source.png` | `plain.txt` 启动后直接进入 `Source`；顶部模式按钮显示 `Source`，`#`/`-` 以原文显示，格式化按钮隐藏 |
| `markdown-wysiwyg.png` | `lf.md` 启动后进入 `Wysiwyg`；模式按钮显示 `Wysiwyg` |
| `plain-txt-setting-off.png` | 隔离的 `config.json` 设置 `source_for_non_markdown: false` 后，`plain.txt` 进入 `Wysiwyg`（标题/列表渲染） |
| `settings-dialog.png` | 设置对话框可见“非 MD 默认源码 / 仅影响之后打开的文件”开关且默认开启；对话框在 800×600 级别窗口内完整显示 |
| `plain-txt-manual-wysiwyg.png` | `plain.txt` 在 `Source` 下按 `Primary+Shift+E` 切到 `Wysiwyg`；随后 `Primary+Q` 的会话文件包含 `"view_mode": "wysiwyg"` 与 `"view_mode_manual": true` |
| `session-restore-manual-wysiwyg.png` | 会话中 `.txt` 保存为 `view_mode: "wysiwyg"`、`view_mode_manual: true` 时，启动按会话恢复为 `Wysiwyg`，不被扩展名默认覆盖 |

说明：截图使用隔离的 `XDG_CONFIG_HOME`/`XDG_DATA_HOME`，不影响用户配置与会话。

以下交互仍需完整人工验收（自动化测试已覆盖对应的 controller 行为）：

1. `Primary+Shift+E` 手动切换后，`Primary+Shift+S` 另存为跨类型路径；
   预期手动模式保持，自动模式跟随新类型。
2. 文件树/重命名/拖拽移动跨 Markdown 与非 Markdown 类型时的视图刷新。
3. 关闭设置后重启，已恢复标签保持会话模式，新打开文件使用新默认；
   打开设置开关的即时状态与持久化。

固定夹具：`fixtures/files/plain.txt`（含 `#`/`-` 等 Markdown 字形）与
`fixtures/files/lf.md`。操作前记录文件哈希，确认打开/切换不写盘。

完整手工脚本（待最终验收）：

1. `cargo run -- fixtures/files/plain.txt`：标签以 `Source` 打开，显示原始 `#`/`-`；
   文件哈希不变。
2. `Primary+O` 打开 `fixtures/files/lf.md`：替换当前标签并以 `Wysiwyg` 打开，
   标题/列表渲染。
3. `Primary+O` 再打开 `plain.txt`：按自动默认进入 `Source`。
4. 按 `Primary+Shift+E` 切到 `Wysiwyg`（手动）；`Primary+Shift+S` 另存为
   `plain.md`，模式保持 `Wysiwyg`（手动优先）。
5. `Primary+O` 重新打开 `plain.txt`：新文档按自动默认进入 `Source`；
   `Primary+Shift+S` 另存为 `plain.md` → 切到 `Wysiwyg`；再另存为 `plain.txt`
   → 切回 `Source`。
6. 设置 → 关闭“非 MD 默认源码” → 应用：当前标签模式不变；`Primary+O` 再打开
   `plain.txt`，新文档为 `Wysiwyg`。重新开启设置后再次打开 `plain.txt` 恢复
   `Source`。
7. 用命令行同时打开两个文件：`cargo run -- fixtures/files/plain.txt
   fixtures/files/lf.md`；把 `lf.md` 手动切到 `Source`。退出并重启：两个标签的
   模式、光标/滚动与会话一致；`plain.txt` 仍为自动 `Source`，`lf.md` 仍为手动
   `Source`。
8. 关闭“非 MD 默认源码”后重启：已恢复标签保持会话中的模式；新打开
   `plain.txt` 为 `Wysiwyg`。
9. 截图/记录放入本目录，并把 P9 状态改为“已完成”。

预期：以上 1–8 全部通过；无文件内容被打开/切换/设置修改。

## 4. 设计备注

- 模式按标签保存，不按文件路径保存；关闭标签后重新打开按扩展名重新决定。
- 扩展名规则大小写不敏感且包含 `.mdown`，与原生打开/保存对话框一致；节点标题
  的显示规则仍是大小写敏感的小写 `.md`/`.markdown`，两者用途不同。
- 非 Markdown 文件手动切到 Wysiwyg 后仍按 Markdown 解析，已记录到
  `doc/known-limitations.md`。
