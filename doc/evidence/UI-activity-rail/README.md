# 活动栏与文件夹头部按钮优化

> 状态：**验收通过**（2026-11-26，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。

范围：`ui/app-window.slint` 的左侧活动栏与文件夹侧边栏头部，
`ui/controls.slint` 的共享 `IconButton` 命中区、焦点提示与选中指示。只影响
界面布局/交互，不改变文档、文件夹树、会话或保存行为。

## 1. 活动栏

- 顺序调整为三组：
  1. 文档命令：新建、打开、查找；
  2. 工作区/面板：打开文件夹、文件结构、大纲、子节点（仅可用时显示）；
  3. 底部工具：Reopen（无工作区时）、设置。
- 文档命令与工作区/面板之间使用 24×1 px 分隔线，组内 4 px 间距；底部工具由
  spacer 固定到栏底。用 `VerticalLayout` + spacer 替代原来的
  `41/77/117/153/189/225` 绝对 y 坐标。
- 按钮命中区为 44×36 px，视觉方块仍为 30 px；图标 18 px。选中面板在活动栏
  左缘显示 2 px accent 竖条，保留原有抬升底色和边框。
- “打开文档”改用“文件 + 上箭头”图标，与“打开文件夹”的文件夹图标区分；
  Reopen 改用 history 图标，避免与文件夹头部的 Refresh 混淆。
- 无工作区时点击“文件结构”直接打开文件夹选择器，不再保留灰色死按钮；
  子节点按钮只在文档节点模式且存在可用子节点时渲染。
- `IconButton` 的禁用态增加透明 hover 层，使禁用按钮的 tooltip 仍可显示；
  键盘焦点也会触发 tooltip。

## 2. 文件夹头部

- 定位/折叠/刷新按钮从 24 px 提升到 28 px（图标 15 px）。
- 根标题（home 图标 + 名称）成为独立布局单元和命中区，去掉
  `parent.width - 124px` 的硬编码，并增加 hover 背景。
- 右键根标题仍打开文件夹空白区菜单；定位/折叠/刷新按钮不再被根标题
  命中区覆盖。

## 3. 截图

Linux / KDE Wayland，1200×800（2× 缩放截图后缩放到 1200 px 宽）：

| 截图 | 内容 |
| --- | --- |
| [`activity-rail-workspace.png`](activity-rail-workspace.png) | 文件夹 + 大纲打开：三组顺序、分隔线、文件树/大纲选中竖条、文件夹头部 28 px 按钮 |
| [`activity-rail-no-workspace.png`](activity-rail-no-workspace.png) | 无工作区：文件结构可点击、底部 history 图标的 Reopen |
| [`activity-rail-detail.png`](activity-rail-detail.png) | 活动栏局部放大：文件/文件夹图标区分、选中竖条与分隔线 |

## 4. 手工检查项

- [x] 截图复核：工作区打开时文件树/大纲选中态可辨，竖条与抬升底色一致；
- [x] 截图复核：无工作区时 Reopen 使用 history 图标；
- [x] 截图复核：浅色主题下分隔线、分组顺序和文件/文件夹图标可辨；
- [x] 点击文件结构按钮打开文件夹选择器；
- [x] 文件夹头部三个操作按钮不触发根标题打开；
- [x] 根标题 hover 背景出现并在移出后消失；
- [x] 项目所有者当前平台 GUI 手工验收（2026-11-26）。

深色主题和 150% 缩放已于 2026-11-26 一并复核通过。

## 5. 自动化门禁

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

新增 `tests/ui_activity_rail.rs`，锁定活动栏顺序、分组、命中区属性、
无工作区回退和文件夹头部无硬编码宽度。

## 6. 验收记录

- 2026-11-26：项目所有者当前平台（Debian 13 x86_64 / KDE Wayland）GUI 手工验收
  通过，覆盖文件结构按钮打开文件夹选择器、文件夹头部按钮与根标题命中区、根标题
  hover、深色主题和 150% 缩放；无肉眼可见回归，未附截图
  （`verification.md` 第 5 节按需）。
