# UI tooltip placement evidence

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。

范围：活动栏按钮、工具栏/对话框按钮、表格新增行/列条带的 tooltip 位置与
窗口边缘处理。实现位于 `ui/controls.slint` 的 `TooltipSource` /
`TooltipOverlay`，`AppWindow` 只负责渲染唯一的窗口级浮层。

## 1. 行为

- `IconButton` 默认在控件下方显示；活动栏按钮通过
  `tooltip-placement: TooltipPlacement.right` 显示在按钮右侧并垂直居中，
  不再出现在鼠标指针下方。
- `AppButton` 默认在控件下方显示；靠近窗口右侧时由浮层 clamp 到窗口内，
  文字不会被裁切。
- 表格右侧新增列使用 `left` + `pointer` 锚点，显示在指针左侧并垂直居中；
  表格下方新增行使用 `above` + `pointer` 锚点，显示在指针上方并水平居中。
- tooltip 宽度上限为窗口宽度减 16 px，超长文本自动换行；高度随行数增长，
  并始终 clamp 在窗口内（上下左右各 8 px）。
- 延迟 500 ms；新控件进入 hover 时会先清理其他控件遗留的 tooltip，避免旧
  tooltip 阻塞新 tooltip。
- 标签卡片不显示 tooltip：标题已经在标签上可见，无需重复提示。
- 浮层没有 `TouchArea`，不参与点击命中，也不抢焦点。

## 2. 截图

使用与 `spikes/capture-window.ps1` 相同的 `PrintWindow` 窗口捕获方式，窗口
1000×700，`fixtures/markdown/tables.md`。

| 截图 | 内容 |
| --- | --- |
| [`rail-tooltip.png`](rail-tooltip.png) | 悬停活动栏“新建文档”：tooltip 出现在按钮右侧，完整显示“新建文档 (Ctrl+N)”，不遮挡按钮与指针 |
| [`rail-outline-tooltip.png`](rail-outline-tooltip.png) | 悬停活动栏“大纲”：tooltip 在右侧垂直居中，不覆盖按钮图标 |
| [`toolbar-tooltip-clamped.png`](toolbar-tooltip-clamped.png) | 悬停右上角“更多操作”：tooltip 在按钮下方，靠右时自动左移 clamp，文字完整 |

## 3. 手工压力检查

- 临时把活动栏按钮 tooltip 换成约 100 个汉字的文本：浮层自动换成两行，
  宽度停在窗口右侧 8 px 边距内，文字完整；恢复原文本后重新构建。
- 鼠标从活动栏顶部依次滑到“打开/文件夹/查找/大纲”时，旧 tooltip 会在新
  控件进入后隐藏，新 tooltip 按 500 ms 延迟出现。

## 4. 已知限制

- 表格新增行/列条带的 tooltip 与活动栏/工具栏共用 `HoverAction` +
  `TooltipSource` 路径；条带 hover 交互已有 W3 证据，本次截图未单独捕获
  条带 tooltip，位置参数为 `left`/`above` + pointer 锚点。
- 标签不再显示 tooltip；状态栏路径等非按钮文本仍使用 Slint 内置 `Tooltip`。
  文件夹侧边栏根标题与行不再显示绝对路径 tooltip（2026-11-16：长路径浮层会
  遮挡相邻按钮的 tooltip；名称已在树中可见，复制路径保留在右键菜单），本次
  改动聚焦按钮与表格边缘操作条带。

## 5. 自动化门禁

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

本次修改只涉及 `ui/controls.slint` 与 `ui/app-window.slint`，上述门禁均通过。

## 6. 归属与消失修复（2026-12-02 follow-up）

> 状态：**实现完成，待当前平台 GUI 复核**（项目所有者验收前不改变第 1 节验收结论）。

问题（用户报告）：点击按钮后移开鼠标，提示语有时仍留在屏幕上，直到悬停
另一个带 tooltip 的控件才消失。

根因：`TooltipSource` 用“文案 + 四个锚点”的相等性反推自己是不是 tooltip 的
主人，而点击会立刻改写这些值——格式栏开关、Wysiwyg/Source、只读开关在点击后
换文案，布局重排改锚点，表格新增行/列的 pointer 锚点随鼠标移动就变。归属丢失
后，悬停结束时 `changed hovered` 里的 `!hovered && owns-tooltip` 分支不成立，
tooltip 再没有人隐藏；若点击直接销毁控件（对话框/菜单按钮、重建的表格条带），
连 hover 退出事件都不会到达。

修复：

- `TooltipHost` 新增 `owner` 与 `next-owner`；每个 `TooltipSource` 在 `init` 里
  领一个稳定 id，归属只比较 `TooltipHost.owner == root.id`，与文案、几何无关。
- 文案与 placement 变化时，仍持有归属的 source 直接更新宿主，不再重新发布。
  保留 tooltip 定位与边缘 clamp 行为（锚点在发布时捕获）。
- 离开控件且仍持有归属时调用 `TooltipHost.dismiss()`（同时清 `owner` 与
  `text`）；新控件进入 hover 仍会先清掉别人的遗留 tooltip。
- `AppButton`、`IconButton`、`ToggleSwitch`、`SelectButton`、`HoverAction` 在
  `clicked` 里先 dismiss：点击可能关闭对话框/菜单或重建条带，等不到 hover 退出。
- 发布前额外要求 `TooltipHost.owner == 0`：键盘焦点让某个按钮的 `hovered` 长期
  为 true，不能让它每 500 ms 从鼠标下的控件手里抢回 tooltip（修复前两个定时器
  会无限交替发布）。owner 清空后该控件仍会在下一次 tick 恢复自己的 tooltip。
- 点击后在控件上继续悬停超过 500 ms，会用新文案重新显示——与点击前一致的
  “悬停即显示”语义。

手工复核脚本（Debian 13 x86_64 / KDE Wayland，窗口 1000×700，
`fixtures/markdown/tables.md`）：

1. 悬停工具栏“格式栏”图标 ≥1 s，等 tooltip 出现；点击后立刻移开鼠标：
   tooltip 必须立即消失（旧实现会留下 “Hide formatting toolbar”）。
2. 同样步骤测 Wysiwyg/Source 按钮（`Switch to Markdown source`）与只读模式
   按钮；点击并停留 >1 s 时 tooltip 应更新为新文案，再移开必须消失。
3. 打开设置对话框，悬停“取消/保存”≥1 s 后点击关闭对话框：tooltip 不得残留
   在编辑器上（对话框按钮被销毁）。
4. 打开“更多操作”菜单，悬停任一菜单入口后点击打开子菜单或关闭菜单：
   不得残留。
5. 悬停表格右侧/下方 `+` 条带 ≥1 s 后移开（不点击）：tooltip 必须消失；
   点击新增行/列后条带重建，tooltip 不得残留。
6. 活动栏用 Tab 聚焦按钮仍显示 tooltip（键盘焦点路径不变），焦点移走后消失。

自动化：`tests/ui_tooltip.rs` 静态断言主人 id、悬停退出与点击 dismiss 接线；
`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D
warnings`、`cargo test --all-targets`、`cargo build --release` 均通过
（2026-12-02，Debian 13 x86_64）。

2026-12-03 补充：在 Windows 11 24H2 amd64 上用隔离配置的 release 构建复跑上述
第 1、2、3、5 项（格式栏、只读、Wysiwyg/Source、设置关闭、表格右侧/下方条带），
点击后 tooltip 都会更新为新文案，移开或控件销毁后均无残留；截图与命令见
[`windows-11-review-2026-12-03/`](../windows-11-review-2026-12-03/README.md)。
这是自动化 UI 探针复核，项目所有者最终目视确认仍待补。
