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
