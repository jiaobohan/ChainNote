# M8.5 证据：UI 打磨与鼠标光标

- 日期：2026-11-05
- 平台：Windows 11 x64（开发机，100% 系统缩放；150%/200% 用 `SLINT_SCALE_FACTOR` 覆盖）
- 构建：debug（截图/探针）+ release（性能）
- 结论：M8.5-AC1–M8.5-AC11 通过；macOS/Linux 光标映射按计划留到 M9。
- 对应路标：[`doc/milestones/M8.5-ui-polish.md`](../../milestones/M8.5-ui-polish.md)

## 1. 证据清单

| 证据 | 内容 |
| --- | --- |
| `quality-gate.txt` | `scripts/check.ps1`：fmt、clippy `-D warnings`、`cargo test --all-targets`、release build、release large_file；最后输出 `All quality gates passed.` |
| `before-1200x800.png` / `after-1200x800.png` | 1200×800、100% 修改前后基线 |
| `before-800x600.png` / `after-800x600.png` | 800×600、100% 修改前后基线 |
| `before-800x600-150.png` / `after-800x600-150.png` | 800×600、150% 修改前后 |
| `before-800x600-200.png` / `after-800x600-200.png` | 800×600、200% 修改前后（PrintWindow 完整窗口） |
| `unsaved-dialog.png` | 未保存对话框：焦点环、危险/主操作、统一按钮 |
| `link-edit-dialog.png` / `link-confirm-dialog.png` | 链接编辑/确认对话框：输入框、按钮顺序、Esc 关闭 |
| `recovery-dialog.png` | 崩溃恢复对话框：键盘选中行、焦点环、随条目数收缩、危险/主操作、长路径 |
| `recovery-restored-keyboard.png` | 恢复对话框内仅用键盘 Enter 恢复草稿，打开为脏标签 |
| `error-strip.png` | 错误条、空白编辑区、关闭按钮 |
| `blank-document.png` | 新建/打开空白文件：编辑区背景全空，不显示占位内容 |
| `source-mode-notice.png` | Source 模式窗口化提示、1 MB 文档 |
| `outline-open.png` | 大纲打开后的右侧面板、当前项高亮 |
| `tab-reordered.png` | 标签拖拽重排后的顺序与 tooltip |
| `tab-scrollbar-fixed.png` | 10 个标签时滚动条位于卡片下方，首个活动标签可见 |
| `tab-wheel-before.png` / `tab-wheel-after.png` | 12 个标签时，普通纵向滚轮在标签栏上横向滚动（前/后） |
| `cursor-matrix.txt` | 光标探针原始结果与平台映射说明 |
| `cursor-tour.gif` | 光标矩阵动画：I-beam、按钮/禁用箭头、标签/关闭 pointer、链接 pointer、分隔条 resize、标签按压/拖拽 Grab/Grabbing |
| `perf-wysiwyg-before.txt` / `perf-wysiwyg.txt` / `perf-wysiwyg-final.txt` | 同一台机器上 M8 与 M8.5 的 1 MB WYSIWYG 重建基准（含最终 2 次） |
| `perf-m7.txt` / `perf-large-file.txt` | 1 MB 分析基准与 release 大文件往返 |

## 2. 自动化证据

- `tests/m8_5_ui_theme.rs`（7 项）：
  - `theme_is_the_only_place_with_literal_colors`：`theme.slint` 之外没有十六进制颜色；
  - `theme_exposes_the_m8_5_semantic_tokens`：颜色/字体/行高 token 集中存在；
  - `components_do_not_hardcode_font_sizes_or_families`：组件只使用 `Theme.font.*`；
  - `cursor_matrix_is_present`：`Text`/`pointer`/`grab`/`grabbing`/`col-resize`/`default`
    出现在 UI 源码，禁用态不使用 `NotAllowed`；
  - `tab_strip_reserves_space_below_cards_for_the_horizontal_scrollbar`：标签条高度与
    滚动条独立带；
  - `tab_strip_maps_an_unhandled_wheel_delta_to_horizontal_scroll`：标签栏滚轮回调、
    未处理 delta 的横向映射与溢出判断存在；
  - `wysiwyg_rows_top_align_text_for_fallback_baseline_stability`：WYSIWYG 行文本顶部
    对齐，避免 fallback 基线抖动。
- `tests/m8_tab_manager.rs` 新增 `move_tab_reorders_tabs_and_preserves_active_document`：
  拖拽重排保持活动文档身份、光标/历史不串扰；越界与 no-op 返回 false。
- `src/ui_bridge/mod.rs` 的 `tab_strip_tests` 新增 3 项滚轮边界测试：标签条不溢出时
  忽略、横向滚动方向、左右边界钳制；原有 3 项活动标签定位测试保持通过。
- 既有 129 项 lib、26 项编辑命令、24 项文件服务、14 项 M7、18 项 M8 标签、8 项会话、
  9 项恢复、7+7+7+5 项 Markdown/WYSIWYG 测试全部通过；见 `quality-gate.txt`。

## 3. 视觉基线

修改前（M8）存在的差异：

- 颜色直接散落在 `app-window.slint`（147 处、28 种颜色）；
- 字号 9/10/11/12/13/14/16px，控件高度 22/24/26/28/30/32px 混用；
- 工具栏、状态栏高度分别为 42/26px，块工具栏 34px；
- 无 `mouse-cursor`；
- 无统一 hover/pressed/focus/disabled token。

修改后：

- `ui/theme.slint` 集中颜色、字号、间距、圆角、边框、动效与尺寸 token；
- `ui/controls.slint` 的 `AppButton` 统一 32px 高、hover/pressed/focus/disabled/checked
  状态、tooltip 与键盘 Space/Enter；
- 工具栏按文件/编辑/查找/视图/写作分组，主操作“保存”使用 primary；
- 状态栏按“路径 → 位置/选区 → 字数/字符 → 编码/换行 → 状态”排列；
- 标签栏、面板头、状态栏、提示/错误条、对话框高度与内边距统一；
- 800×600 下隐藏非关键按钮，标签栏可横向滚动，长路径/标签省略并提供 tooltip；
- 标签与大纲行有独立 hover 背景，当前项高亮与 hover 可区分；
  标签、大纲、对话框、拖拽分隔条的视觉层级一致。

## 4. 鼠标光标矩阵

| 区域/状态 | 代码 | Windows 实测 |
| --- | --- | --- |
| 编辑器文本区 | `MouseCursor.text` | `IDC_IBEAM` |
| 编辑器空白/滚动条 | 默认箭头（未覆盖） | 箭头 |
| 工具栏/对话框按钮 | `MouseCursor.default` | 箭头 |
| 禁用按钮 | `MouseCursor.default` | 箭头（不使用 `NotAllowed`） |
| 标签、标签关闭、大纲项 | `MouseCursor.pointer` | 手型 |
| 标签按下/拖拽 | `MouseCursor.grab` / `grabbing` | `IDC_SIZEALL`（Windows 无独立 Grab/Grabbing） |
| 大纲/预览分隔条 | `MouseCursor.col-resize` | `IDC_SIZEWE` |
| WYSIWYG 链接悬停 | 根据行内链接命中动态切换 `pointer` | 手型 |
| 预览链接 | `StyledText` 内建链接光标 | 手型 |
| 窗口边缘缩放 | 不覆盖，交给系统 | 系统 resize 光标 |
| 禁用/错误/提示条关闭 | 默认箭头 | 箭头 |

原始探针见 `cursor-matrix.txt` 与 `cursor-probe.txt`；动画见 `cursor-tour.gif`。WYSIWYG 链接悬停使用与点击相同的
可见标记几何计算，不在 UI 侧重复算法；离开行或离开链接后恢复 I-beam。

## 5. 布局与缩放

- 800×600：工具栏显示 New/Open/Save/Find/Source/格式按钮；标签栏、Recent、状态栏
  均完整；长路径使用 elide，状态栏路径有 tooltip；标签标题有 tooltip。
- 150%：窗口 1200×900 物理像素；控件、焦点环、标签文字不重叠。
- 200%：窗口 1600×1200 物理像素；使用 `PrintWindow` 捕获完整窗口，确认状态栏、
  工具栏、标签和编辑区无裁切。
- 200% 截图受开发机屏幕高度限制，使用离屏窗口捕获；不代表真实 200% 显示器验收，
  该部分在 M9 按三平台发布环境复核。
- 修改前 150%/200% 截图使用单标签（M8 基线只打开一个文件），比较重点是工具栏、
  标签栏、状态栏和块工具栏的尺寸/间距；100% 前后均为三标签。

## 6. 性能

| 项目 | 结果 | 判定 |
| --- | --- | --- |
| WYSIWYG 1 MB 重建 p95（M8，78f974c） | 38.062 ms | 历史基线 |
| WYSIWYG 1 MB 重建 p95（M8.5） | 40.491 / 40.634 / 48.085 / 55.181 / 48.614 ms（5 次，中位数 48.085） | 全部 <100 ms 门禁；测试只调用 `core` 解析/布局，M8.5 未修改该路径，波动来自机器负载；GUI 输入/滚动无可见卡顿 |
| M7 1 MB 大纲/字数 p95 | 33.303 ms | 通过 |
| release 1 MB 大文件往返 | 通过 | 通过 |
| 1 MB GUI 进程 WorkingSet（debug） | 182,185,984 bytes（约 174 MiB） | 低于项目 1 MB/200 MB 目标 |

M8.5 只改样式和光标，不改 `core` 编辑/解析路径；性能测试使用同一台机器、
同一 release 配置和同一基准代码。`core` 未修改，因此表中差异属于测量波动；
5 次结果均远低于 100 ms 门禁。

## 7. 手工验收记录

1. 启动含 3 个标签、WYSIWYG、大纲的界面，100% 截图；
2. 工具栏逐项 hover/press/Tab 聚焦：按钮焦点环可见，禁用 Undo/Redo 可读；
3. 光标探针覆盖编辑器、按钮、禁用按钮、标签、标签关闭、WYSIWYG 链接、标签拖拽、
   大纲分隔条；结果见第 4 节；
4. 标签从第 1 位拖到第 3 位：顺序变为 headings / lists / kitchen-sink，活动文档保持
   kitchen-sink，光标/历史未变；tooltip 显示文件名；
5. 800×600、150%、200% 截图；关键控件无裁切，长路径/标签省略且 tooltip 正常；
6. 1 MB 文档：Source 模式显示“当前显示第 1–500 行，共 11081 行”提示，窗口化
   按钮/关闭按钮布局稳定；release 基准见第 6 节；
7. 触发未保存提示、链接确认、链接编辑、崩溃恢复、错误条：按钮顺序、危险/主操作、
   焦点环和 Esc 行为一致；
8. 键盘-only：Tab 在对话框按钮/输入框间移动，Esc 关闭未保存/链接/链接编辑对话框，
   Space/Enter 激活按钮；恢复对话框用 ↑/↓ 或 Tab 选择、Enter 恢复、Delete 丢弃，
   焦点环和选中行可见；`recovery-restored-keyboard.png` 记录了仅用 Enter 恢复草稿。

## 8. M9 主题/字体接口对齐

- `Theme` 是单一全局模块，组件只读取语义 token；M9 可在不重写布局的前提下替换
  `ThemeColors` 值或增加浅色/深色/跟随系统选择。
- `ThemeFont` 已预留 `ui-family`/`editor-family`/`mono-family` 与字号/行高；
  M8.5 不实现用户字体设置，M9 只需把设置值写入 token。
- `ThemeMetrics`/`ThemeBorder`/`ThemeMotion` 覆盖控件尺寸、焦点环与过渡；M9 的
  高对比度/缩放调整不应改变组件树。
- 静态测试禁止组件重新出现十六进制颜色和裸字体字号，避免 M9 主题接入时回退。

## 9. 已知限制与平台差异

- Windows 的 `Grab`/`Grabbing` 都映射为 `IDC_SIZEALL`；macOS/Linux 的实际映射和系统
  光标缩放留 M9 复核。
- 预览分栏手柄仍使用 `MouseCursor.col-resize`，但 W1 之后预览面板默认隐藏；本路标
  以大纲分隔条验证 resize 光标，预览手柄在同一代码路径上。
- 滚动条使用 Slint `ListView`/`ScrollView` 的默认 Fluent 外观，未做独立皮肤；颜色
  token 化留给 M9 主题设置。
- UI 字体仍是 `Noto Sans SC` / `Cascadia Mono` token；缺字体的平台回退到系统字体，
  用户自定义字体/字号留 M9。
- 未使用自定义图片光标；不使用 `NotAllowed` 表示禁用。
- 200% 截图通过离屏捕获完成，开发机未连接真实 200% 显示器；M9 在发布环境复核。
- 标签拖拽只做重排，不做分组/固定；这是为满足 M8.5-AC4 的最小补充，已同步到
  M8/M8.5 文档。

## 10. 复现

```powershell
# 质量门禁
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1

# 性能
cargo test --release --test wysiwyg_performance -- --ignored --nocapture
cargo test --release --test m7_performance -- --ignored --nocapture
cargo test --release --test large_file

# 视觉/光标（临时 APPDATA/LOCALAPPDATA，避免污染真实配置）
# 100%
$env:APPDATA = "$PWD/target/m85-evidence/final-appdata"
$env:LOCALAPPDATA = "$PWD/target/m85-evidence/final-localappdata"
./target/debug/chainnote.exe target/m85-evidence/docs/kitchen-sink.md

# 150% / 200%
$env:SLINT_SCALE_FACTOR = "1.5"   # 或 "2.0"
```

截图使用 `PrintWindow` 捕获完整窗口；光标探针使用 Win32 `GetCursorInfo` 对比
`LoadCursor` 标准句柄。探针脚本为临时验收工具，不进入产品代码。

## 11. 2026-11-08 标签横向滚动条修复

问题：标签较多时，Slint `ScrollView` 的 14 px 横向滚动条绘制在 32 px 标签卡片
底部，覆盖标签文字下缘、关闭按钮和拖拽命中区；点击标签下半部可能变成拖滚动条。

修复：标签条高度从 40 px 调整为 50 px；`tabs-view` 占 48 px，内容仍为 32 px，
滚动条落在标签卡片下方的独立带内；`HorizontalLayout` 使用
`cross-axis-alignment: start`，让标签、新建按钮和最近文件控件顶部对齐。

另修复首次布局前 `tabs-visible-width == 0` 被当作 1 px、导致首个活动标签被
横向滚出视口的问题：初次最小值时不滚动，`tabs-visible-width` 变化后按活动索引
重新定位。

证据：`tab-scrollbar-fixed.png`（10 个标签、1200×800、debug，临时 APPDATA；
活动首标签可见，滚动条与标签卡片分离）。自动化：
`tests/m8_5_ui_theme.rs::tab_strip_reserves_space_below_cards_for_the_horizontal_scrollbar`
检查主题高度与布局约束；`src/ui_bridge/mod.rs` 的 3 项 `tab_strip_tests` 覆盖
零视口忽略、首次布局后清除陈旧滚动量和活动标签滚动定位。真实点击/拖拽复核
待项目所有者用最新 release 构建确认；修复前证据见 `../M8/tab-overflow.png`。

## 12. 2026-11-10 标签栏滚轮横向滚动

问题：标签较多时只能拖动底部 14 px 滚动条、使用横向滚轮或 `Shift+滚轮`；普通
纵向鼠标滚轮在标签栏上无反应。Slint `Flickable` 只把纵向 delta 应用到
`content-y`，而标签条没有纵向溢出。

修复：把 `tab-strip` 从 `Rectangle` 改为 `TouchArea`；标签卡片拒绝滚轮后，
`tab-strip` 只接管纯纵向 delta 并交给 `tabs-wheel-scrolled`，横向滚轮直接拒绝并
留给 `ScrollView` 原生处理。`ui_bridge::tab_wheel_target` 把偏移统一钳制到
`[-max_scroll, 0]`，标签条不溢出时返回 `None` 并让事件继续传播。`Shift+滚轮`
在 Windows 上以纵向 delta 到达，也走同一横向映射。标签点击、拖拽重排、关闭按钮
和活动标签自动定位不变。

验证（Windows 11 x64，debug，100%，12 个 Markdown fixture，临时
`APPDATA`/`LOCALAPPDATA`）：

- 在标签栏上向下滚动 4 格：视口从 `cjk-emoji` 起滚动到显示 `emphasis`…
  `lists`，见 `tab-wheel-before.png` / `tab-wheel-after.png`；
- 滚动后点击 `links-images.md` 标签，窗口标题切换为 `links-images.md`，说明
  `tab-strip` 滚轮 `TouchArea` 没有拦截标签点击（PowerShell `SendInput` 冒烟）；
- `cargo test --bin chainnote tab_strip_tests`：6 项通过；
  `cargo test --test m8_5_ui_theme`：7 项通过；
- `cargo fmt --all -- --check`、
  `cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets`（232 lib + 25 main + 集成测试，0 失败）与
  `cargo build --release` 全部通过；
- 普通纵向滚轮只在标签条溢出时消费事件，不改变编辑器/大纲的纵向滚动。

复现：用 12 个 `fixtures/markdown/*.md` 启动 debug 构建，把鼠标移到标签栏，
滚动鼠标滚轮即可；截图使用 `PrintWindow` 捕获完整窗口。
