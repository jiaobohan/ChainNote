# 文件结构逐级折叠当前标签目录（M10 follow-up）

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 日期：2026-11-18
>
> 平台：Windows 11 x64（开发机，100% 缩放）

## 1. 范围

在文件结构侧边栏根目录标题右侧、定位按钮与刷新按钮之间新增
**折叠当前标签目录** 按钮（`Icons.chevrons-up`）：

- 第一次点击折叠当前标签所在目录；该目录已经折叠时跳过，直接折叠最近一个
  仍展开的上级目录；
- 连续点击逐级向上折叠，直到顶层目录被折叠；
- 工作区根目录标题不是树行且始终展开，因此不会把它当作可折叠目录；没有可折叠
  目录时在窗口级错误条提示原因；
- 文档节点模式下，文件夹笔记从自己的文件夹行开始折叠（笔记文件本身隐藏）；
- 当前标签未保存、不在已打开工作区或没有打开工作区时，分别在错误条提示；
- 折叠后重建 `FolderEntry` 模型，活动文件被隐藏时不误高亮其他行；展开状态仍由
  `app::folder_tree` 单一维护，UI 不复制祖先查找算法。

未改动：目录扫描/排序、点击行展开/折叠、拖拽、右键菜单、会话/设置持久化格式。

## 2. 截图

使用 [`spikes/capture-window.ps1`](../../../spikes/capture-window.ps1) 捕获
（新增 `-ClickX/-ClickY/-ClickCount` 支持），窗口 1200×800，隔离的
`APPDATA`/`LOCALAPPDATA` 不读写真实用户配置。

| 截图 | 内容 |
| --- | --- |
| [`fixtures-markdown-collapsed.png`](fixtures-markdown-collapsed.png) | 真实 `fixtures/` 工作区：活跃文件 `markdown/kitchen-sink.md`，点击一次后 `markdown/` 折叠，按钮提示“折叠当前标签所在目录（连续点击折叠上级目录）” |
| [`collapse-before.png`](collapse-before.png) | 临时两级工作区 `alpha/beta/note.md`：`alpha` 与 `beta` 均展开 |
| [`collapse-first.png`](collapse-first.png) | 第一次点击后折叠 `beta`，`alpha` 仍展开 |
| [`collapse-parent.png`](collapse-parent.png) | 同一窗口内连续第二次点击后折叠 `alpha`；活动文件被隐藏且没有误高亮其他行 |

两级截图使用临时工作区 `%TEMP%\chainnote-collapse-fixtures\alpha\beta\note.md`，
用于覆盖固定 `fixtures/` 中不存在的连续上级折叠路径；固定夹具截图另外提供。

## 3. 自动化证据

已执行（结果见 [`automated.txt`](automated.txt)）：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

新增/更新测试：

- `src/app/folder_tree.rs` 单元测试 4 项：
  `collapse_active_directory_walks_up_one_expanded_ancestor_at_a_time`、
  `collapse_active_directory_skips_an_already_collapsed_parent`、
  `collapse_active_directory_maps_a_folder_note_to_its_folder`、
  `collapse_active_directory_reports_missing_workspace_and_outside_paths`；
- `src/ui_bridge/mod.rs` 桥接测试：
  `collapse_action_walks_up_the_active_file_ancestors`、
  `collapse_action_reports_untitled_and_outside_workspace_tabs`；
- `tests/m10_folder_sidebar.rs`：UI 接线断言新增
  `folder-collapse-requested`、`Icons.chevrons-up` 与中文提示文案。

门禁摘要：40 个测试套件，691 passed，0 failed，19 ignored；release
`large_file` 1 passed。

## 4. 复现

```powershell
$env:APPDATA = "<temp>\appdata"
$env:LOCALAPPDATA = "<temp>\localappdata"
# 在 <temp>\appdata\ChainNote\session.json 中指向工作区与活动文件
spikes/capture-window.ps1 `
  -Executable target\release\chainnote.exe `
  -Output doc\evidence\UI-folder-collapse\collapse-parent.png `
  -Width 1200 -Height 800 `
  -ClickX 241 -ClickY 137 -ClickCount 2
```

按钮坐标以 240 px 默认侧边栏、100% 缩放为准；点击后工具提示会留在指针下方，
不影响截图中树状态。

## 5. 待补手工证据

按 [M10 第 6 节](../../milestones/M10-folder-sidebar.md#6-windows-gui-手工验收脚本)
执行后补充：

- 真实工作区中连续点击到顶层目录、再次点击的错误条截图；
- 150%/200% 与 800×600 下的按钮命中区域与标题省略；
- 文档节点模式下点击文件夹笔记时的折叠层级；
- 项目所有者对 GUI 交互的验收确认。

在手工证据和项目所有者确认前，M10 状态保持“待验收”。
