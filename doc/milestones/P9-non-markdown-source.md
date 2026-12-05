# P9 非 Markdown 文件默认 Source 模式

| 项目 | 内容 |
| --- | --- |
| 状态 | **已完成**（2026-11-22 项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图） |
| 完成日期 | 2026-11-22（实现与自动化验证） |
| 阶段 | v1.0 follow-up（项目所有者 2026-11-22 指定） |
| 依赖 | W1/S1 每标签 `Wysiwyg`/`Source` 切换、M8 会话/崩溃恢复、M9 设置 |
| 验收方式 | `app` 单元/集成测试 + Slint 源静态检查 + 当前平台 GUI 手工脚本 |
| 关联决策 | 扩展名决定默认模式；Auto/Manual 区分默认值与用户显式选择 |

## 1. 目标

- 打开非 Markdown 的 UTF-8 文本文件（`.txt`、`.json`、无扩展名等）时默认进入
  `Source`，避免 Wysiwyg 把普通文本按 Markdown 渲染或做列表重排等结构编辑。
- Markdown 文件（`.md`/`.markdown`/`.mdown`，扩展名大小写不敏感）仍默认 `Wysiwyg`。
- 用户手动切换后，该标签的模式是显式选择，不再被文件类型改写。
- 设置中可关闭“非 Markdown 默认 Source”，关闭后所有新打开的文件默认 `Wysiwyg`。

## 2. 范围

### 2.1 本路标交付

- `app::node_title::is_markdown_path`：大小写不敏感匹配 `md`/`markdown`/`mdown`，
  与原生打开/保存对话框的过滤器一致。
- `EditorController` 记录模式来源：
  - `Auto`：打开文档时按扩展名推导；
  - `Manual`：用户按 `Primary+Shift+E` 或点击模式按钮后固定。
- 打开文档（含 `Ctrl+O`、命令行、文件树、最近文件）按文件类型给默认模式；
  无路径 `Untitled` 始终默认 `Wysiwyg`。`Ctrl+O` 从 M8 起在新标签打开，不替换
  当前标签。
- 另存为/应用内重命名/移动后：
  - `Auto` 且路径在 Markdown↔非 Markdown 之间变化时，按新类型的默认模式切换；
  - 同类型改名/移动保持当前模式，不让视口因无关路径变化跳动；
  - `Manual` 始终保留。
- `Untitled` 首次另存为 `.txt` 等非 Markdown 路径时应用 Source 默认。
- 会话与崩溃快照按标签保存 `view_mode_manual`；旧文件缺少该字段时按 `Auto` 处理。
- 外部修改重载保持当前模式与来源。
- 设置项 `editor.source_for_non_markdown`（默认 `true`）及设置界面开关。
- 设置修改只影响之后的打开和自动模式的类型变化，不切换已打开标签。

### 2.2 明确不做

- 按文件持久化“每个文件的模式”；关闭标签后重新打开仍按扩展名默认。
- 非 Markdown 文件的语法高亮（M6 已取消）。
- 禁止在非 Markdown 文件上手动切到 Wysiwyg。
- 按内容探测文件是否为 Markdown；只使用扩展名。
- 二进制文件读取：仍按 UTF-8 校验失败并报错。

## 3. 交互与数据流

| 层 | 位置 | 职责 |
| --- | --- | --- |
| 文件类型判定 | `src/app/node_title.rs` | `is_markdown_path` 单一实现 |
| 模式默认与来源 | `src/app/editor_controller.rs` | `Auto`/`Manual`、打开/重载/另存为/重命名 |
| 多标签 | `src/app/tab_manager.rs` | 新标签默认值、路径同步、恢复草稿 |
| 会话 | `src/app/session.rs` | `view_mode_manual` DTO 与恢复 |
| 崩溃恢复 | `src/app/recovery.rs` | 快照字段与恢复 |
| 设置 | `src/app/settings.rs` | `editor.source_for_non_markdown` |
| UI 桥接 | `src/ui_bridge/mod.rs` | 启动、设置对话框、运行时生效 |
| Slint | `ui/app-window.slint` | 设置开关 |

默认规则：

```text
path 无扩展名/非 md、markdown、mdown 且设置开启 → Source
md / markdown / mdown（大小写不敏感）          → Wysiwyg
Untitled                                        → Wysiwyg
```

## 4. 验收标准

- **P9-AC1**：`.md`、`.markdown`、`.mdown`、`.MD` 打开为 `Wysiwyg`；`.txt`、`.json`、
  无扩展名打开为 `Source`；`Untitled` 为 `Wysiwyg`。
- **P9-AC2**：设置开启（默认）时按 AC1；关闭后新打开的所有文件为 `Wysiwyg`；
  切换设置不改变已打开标签的当前模式。
- **P9-AC3**：手动切换后 `view_mode_is_manual` 为真；另存为/重命名在
  Markdown↔非 Markdown 之间变化时，Auto 跟随新类型、Manual 保持不变；
  同类型改名/移动不改变模式。
- **P9-AC4**：`Untitled` 另存为 `.txt` 后为 `Source`，另存为 `.md` 后为 `Wysiwyg`。
- **P9-AC5**：会话和崩溃快照恢复 `view_mode` 与 `view_mode_manual`；旧会话/
  快照缺少字段时按 Auto 恢复；外部修改重载保持模式和来源。
- **P9-AC6**：`fmt`/`clippy -D warnings`/`test --all-targets`/`build --release` 通过。
- **P9-AC7**：当前平台 GUI 手工验证打开 `.txt`、手动切换、另存为 `.md`、关闭设置
  后重新打开文件、重启恢复；证据归档到 `doc/evidence/P9-non-markdown-source/`。

## 5. 自动化覆盖

`tests/p9_non_markdown_source.rs`：

- 扩展名矩阵与 `Untitled`；
- 设置开/关及“不切换已打开标签”行为；
- Auto 在重命名/另存为的 Markdown↔非 Markdown 切换；
- Manual 在类型变化中保持；
- `TabManager` 的 `Ctrl+O` 新标签打开、重复打开、运行时默认值；
- 会话 roundtrip、旧 DTO 缺省、崩溃快照和外部重载。

`src/app/node_title.rs` 单元测试覆盖扩展名大小写与 dotfile/无扩展名；
`src/app/settings.rs`、`tests/m9_settings.rs` 覆盖新字段默认值和持久化；
`tests/m9_theme.rs` 静态检查设置开关接线。

## 6. 证据

- `doc/evidence/P9-non-markdown-source/quality-gate.txt`：fmt/clippy/test/release 输出；
- `doc/evidence/P9-non-markdown-source/README.md`：范围、自动化结果与待执行的 GUI 脚本；
- GUI 验收完成后补充截图/记录并把状态改为“已完成”。
