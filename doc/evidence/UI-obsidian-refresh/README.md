# Obsidian 风格 UI 刷新

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。

| 项目 | 内容 |
| --- | --- |
| 日期 | 2026-11-08 |
| 类型 | UI 视觉与交互优化（不改变文档、文件、标签、会话等业务行为） |
| 质量门禁 | `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`、`cargo build --release` |
| 截图 | 1200×800 浅色/深色、800×600、溢出菜单、格式栏、Source、设置对话框 |

> 后续调整（2026-11-09）：活动栏把“打开文件夹”和“显示文件结构”拆为两个独立按钮；
> 打开文件夹按钮始终打开系统选择器，文件结构按钮只在已有工作区时显示/隐藏侧边栏。
> 同日修复：原生打开/保存对话框以主窗口为 owner，且同一时刻只允许一个对话框；
> 连续点击打开文件夹不再叠加对话框或落到主界面之后。

## 1. 范围

本轮只重做外壳视觉与命令入口，不增加云服务、WebView、文件监视或新的编辑事务：

- 用左侧活动栏 + 文件树侧栏 + 中央文档区 + 右侧大纲替代原先的两条文字工具栏；
- 页签、文件路径/面包屑、状态栏、格式命令、最近文件和文件夹操作重新分组；
- 浅色/深色 token 调整为 Obsidian 风格的白色编辑画布、低对比灰色侧栏和紫色强调色；
- 统一图标、菜单项、按钮 hover/pressed/focus/checked 状态和圆角；
- Wysiwyg 与 Source 默认使用约 860 px 的居中写作栏（窗口较窄时自适应收缩）。

原有快捷键、控制器状态、文件服务、会话、最近文件、恢复快照和 WYSIWYG 字节/光标模型不变。

## 2. 结构与交互变化

- **活动栏**：新建、打开、文件侧栏、查找、大纲、设置。查找按钮在查找栏打开时显示活动卡片，
  再次点击关闭并回到编辑器；未打开文件夹时点击文件图标直接打开文件夹；关闭文件夹后，活动栏底部
  出现重新打开上次文件夹的入口。
- **页签**：去掉顶部 New/Open/Save 文字工具栏；页签改为轻量卡片，活动页签使用白色浮起卡片
  + 细边框/阴影（不再使用紫色下划线），脏状态使用圆点，标题本身不再带 `* ` 前缀
  （`EditorController::tab_title`）。
- **面包屑行**：显示当前文件路径，右侧集中撤销、重做、保存、格式栏开关、Wysiwyg/Source 切换和溢出菜单。
- **查找/替换面板**：只占用中央编辑区顶部，打开/关闭时仅收缩文本视口，不移动活动栏、
  文件侧栏、大纲或其拖拽手柄；替换模式使用同一位置的双行面板。中央编辑区宽度小于
  620 px 时自动切换为紧凑布局：搜索选项移到第二行，替换模式使用三行，避免控件被裁切
  或覆盖侧栏。
- **上下文格式栏**：默认隐藏，由面包屑行的 `T` 按钮打开；使用图标按钮减少常驻视觉噪声。
- **溢出菜单**：另存为、查找与替换、打开文件夹、最近文件、清除最近文件、关闭标签和设置；
  带快捷键提示和 drop shadow，风格接近 Obsidian 的浮层菜单。菜单始终锚定在右上角 `⋯`
  按钮下方、右边缘与 header 内边距对齐；大纲打开时作为普通下拉层覆盖在右侧，不再因为
  `outline-offset` 被推到编辑区中部。
- **文件树/大纲**：采用参考图中的侧栏语言：
  - 根目录使用 home 图标；目录使用 chevron + folder 图标，文件使用 file 图标；
  - hover 使用中性灰底，活动行/当前标题改为 **白色浮起卡片 + 细边框 + 极轻阴影**，
    与参考图中选中的「大纲」行一致；
  - 与目录树/大纲标题共享图标基线：header 图标与 chevron 同列，标题与 folder/file 图标同列；
  - 移除无交互的 logo、重复的新建按钮、底部静态提示胶囊和顶部快速查找行；未使用的图标定义一并清理；
  - 保留原有展开/折叠、12 px 层级缩进、拖拽调宽、活动文件祖先展开和点击跳转行为。
- **高亮状态**：活动页签、活动侧栏行、活动栏当前按钮、格式/更多开关统一使用中性白色卡片 +
  细边框 + 微阴影；原本的紫色 `accent-subtle` 高亮只保留给 primary 按钮、链接和脏状态圆点。
- **切换标签保留侧栏状态**：文件侧栏和大纲可见性属于窗口级控件；切换/打开/关闭标签时
  `load_active_tab_keep_layout` 会恢复切换前的两个可见性值，因此活动栏的文件侧栏按钮和大纲按钮
  不会因目标标签的旧快照而闪烁或关闭。
- **滚动条位置**：Wysiwyg 与 Source 的纵向滚动条改为 `AppScrollBar` 覆盖层，位于编辑区
  右边缘、紧邻大纲侧栏；原生 ScrollView/ListView 纵向滚动条关闭。支持点击轨道跳转、
  拖动滑块、滚轮/键盘滚动同步，内容不溢出时自动隐藏。
- **图标对齐**：面包屑、文件树/大纲 header、格式栏、查找栏、状态栏和菜单项统一设置
  `cross-axis-alignment: center`，固定尺寸图标与文字按同一垂直中心线排列；文件树 header 图标与
  chevron 同列、标题与 folder/file 图标同列，大纲 header 与行文本同列，页签 `+` 与页签卡片同高。
- **状态栏**：改为浅色 24 px 状态行，左侧显示保存状态和路径，右侧保留行列、选区、词数、字符数、
  编码和换行符。

## 3. Token 与控件

- `ui/theme.slint` 增加 `shadow` 语义 token（浅色 `#00000012`、深色 `#00000066`），共 40 个颜色 token；
  `tests/m9_theme.rs` 的浅/深色 token 数量断言同步更新为 40：
  - 浅色：`#ffffff` 编辑画布、`#f2f2f4` 侧栏/页签底、`#7c3aed` 强调色；
  - 深色：`#1e1e1e` 画布、`#262626` 侧栏、`#2b2b2b` 浮起表面、`#a78bfa` 强调色。

> 2026-11-15 更新：本节描述的紫色强调调色板已被
> [`UI-crimson-palette`](../UI-crimson-palette/README.md) 的黑红调色板取代；
> token 名称/数量（42）与控件绑定未变，本文件其余结论仍适用。
- 新增 `Theme.metrics.rail-width`、`icon-button-size`、`breadcrumb-height`；圆角调为 3/4/6/10 px。
- `ui/controls.slint` 新增：
  - `Icons`：24×24 viewbox 的内置矢量路径，不引入第三方图标字体或图片；
  - `AppIcon`：可配置颜色/线宽的 Path 图标；
  - `IconButton`：活动栏、页签加号、侧栏头部和格式栏使用；
  - `MenuItem`：溢出菜单条目，带图标、快捷键和 hover 背景；
  - `AppButton` 新增 `ghost` 变体，保留 primary/danger/checkable 和键盘 Tab 焦点。
- `tests/m8_5_ui_theme.rs`、`tests/m9_theme.rs`、`tests/m10_folder_sidebar.rs` 的静态约束保持；
  M10 的行指标断言同步改为 chevron + folder/file 图标与白色活动卡片。

## 4. 验证

### 4.1 自动化

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

结果：全部通过。新增 `tests/editor_controller.rs` 断言，确认页签标题在脏状态下不带 `* `，
圆点脏标记与窗口标题各自独立。

### 4.2 手工检查

使用临时 `APPDATA`/`LOCALAPPDATA`，通过会话恢复同时打开 `fixtures` 文件树和 `kitchen-sink.md`：

- 1200×800 浅色/深色：活动栏、文件树、居中写作栏、页签、面包屑、大纲、状态栏均正确布局；
- 800×600：两侧栏同时打开时中央写作栏可读，页签/状态栏/菜单不裁切；
- 溢出菜单、格式栏、Source 模式和设置对话框可正常打开/关闭；
- 在 WYSIWYG 标题末尾点击后输入 `ABC`：光标位置、标题文本、右侧大纲和状态栏同步更新；
- 活动栏查找按钮第一次点击打开查找栏并聚焦输入框，再次点击关闭查找栏并把焦点还给编辑器；
  原有查找/替换交互未受影响；
- 用两个标签复测：第二个标签的会话快照 `outline_visible=false`，切换到它后大纲面板和活动栏
  大纲按钮仍保持打开；文件侧栏按钮同样保持原状态；
- 活动页签/文件行/大纲行/活动栏按钮/格式开关在浅色和深色下均为白色浮起卡片，不依赖紫色填充；
- 800×600 下图标树、活动卡片和查找栏切换均未裁切。

### 4.3 已知限制

- 深色主题下原生 Windows 标题栏仍由系统绘制，可能保持浅色；不使用自定义标题栏。
- 标准 `LineEdit`（查找、设置、链接对话框）沿用 Slint Fluent 风格，聚焦边框可能显示系统蓝色，
  未替换为自绘输入框以避免影响 IME/剪贴板行为。
- 本轮未把侧栏提升到页签/面包屑行之上；侧栏仍位于文档区两侧，状态栏横跨整个窗口。
- 未新增右键上下文菜单；格式命令通过顶部格式栏、溢出菜单和既有快捷键提供。
- 真实微软拼音 IME 复核仍应由项目所有者按 W2/W1 脚本执行；本轮只验证了鼠标点击、输入、
  光标/大纲同步和既有自动化门禁。

## 5. 截图

| 文件 | 内容 |
| --- | --- |
| `light-workspace.png` | 1200×800 浅色工作区：活动栏、文件树、页签、面包屑、居中 Wysiwyg、大纲、状态栏 |
| `dark-workspace.png` | 同一布局的深色主题 |
| `overflow-menu.png` | 大纲打开时 `⋯` 菜单仍锚定在右上角按钮下方（最近文件、另存为、设置等） |
| `format-bar.png` | 打开 `T` 后的上下文格式栏 |
| `source-mode.png` | Source 模式下的居中源码栏 |
| `settings-dialog.png` | 设置对话框（主题、字体、字号、自动换行、恢复开关） |
| `dirty-tab.png` | 输入后：页签圆点/窗口标题/状态栏脏标记、光标与大纲同步 |
| `tab-switch-preserve.png` | 切到第二个标签后，文件侧栏与大纲按钮/面板保持切换前状态 |
| `scrollbar-near-outline.png` | Wysiwyg 纵向滚动条位于编辑区右边缘、靠近大纲侧栏 |
| `scrollbar-source.png` | Source 模式使用同一位置的滚动条 |
| `search-open.png` | 查找面板限制在中央编辑区上方，侧栏/大纲/活动栏不移动 |
| `search-closed.png` | 再次点击查找按钮关闭面板，文本视口恢复，侧栏保持原位 |
| `search-replace.png` | 替换模式的双行面板同样只占用中央编辑区 |
| `search-compact.png` | 800×600、两侧栏同时打开时的紧凑查找布局：选项换行，不裁切、不覆盖侧栏 |
| `compact-800x600.png` | 800×600 最小窗口，两侧栏同时可见 |
| `sidebar-detail.png` | 侧栏细节：chevron/folder/file 图标、白色活动行、图标与标题列对齐 |

截图由 `PrintWindow` 捕获完整窗口，使用临时配置目录，不写入真实用户配置。

## 6. 涉及文件

| 文件 | 变化 |
| --- | --- |
| `ui/theme.slint` | Obsidian 风格浅/深色调色板、`shadow` token、圆角与活动栏/面包屑/图标尺寸 token |
| `ui/controls.slint` | `Icons`、`AppIcon`、`IconButton`、`MenuItem`、`AppButton.ghost`、中性白色 checked 卡片、`AppScrollBar` |
| `ui/app-window.slint` | 活动栏（查找可切换）、页签、面包屑、上下文格式栏、溢出菜单、图标树/大纲、白色活动卡片与图标基线对齐 |
| `src/app/editor_controller.rs` | 新增 `tab_title()`，页签标题不带 `* ` |
| `src/ui_bridge/mod.rs` | 页签模型使用 `tab_title()` |
| `tests/editor_controller.rs` | 页签标题/窗口标题分离断言 |
| `tests/m9_theme.rs` | 浅/深色 token 数量更新为 40（新增 `shadow`） |
| `tests/m10_folder_sidebar.rs` | 文件树 chevron/folder/file 图标与白色活动卡片断言 |

## 7. 复现

```powershell
# 质量门禁
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release

# 临时配置运行（示例：打开 fixtures 中的 kitchen-sink）
$env:APPDATA = "$PWD/target/ui-preview-appdata"
$env:LOCALAPPDATA = "$PWD/target/ui-preview-localappdata"
./target/debug/chainnote.exe fixtures/markdown/kitchen-sink.md
```

深色主题可在设置对话框中切换，或写入临时 `config.json` 的 `"theme": "dark"` 后重启。
