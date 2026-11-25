# 节点标题与物理文件名分离（M10.7 follow-up）

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 日期：2026-11-16
>
> 平台：Windows 11 x64（开发机，100% 缩放）
>
> 决策：[ADR-0011](../../decisions/ADR-0011-node-titles.md)

## 1. 范围

把“节点标题”作为显示层投影，路径仍是节点唯一身份：

- 文件结构树、底部子节点面板、标签页和窗口标题使用节点标题；
- 大小写敏感地隐藏小写 `.md`/`.markdown`：`todo.md` → `todo`，
  `README.MD` 保持 `README.MD`；
- 文件夹名、附件扩展名不变；
- 同级冲突时文件夹保留裸标题，冲突文件显示完整物理名称；
- 排序按节点标题、大小写敏感；树形模式保持目录优先；
- 新建/重命名笔记只编辑标题，后缀固定；文件夹/附件仍编辑完整名称；
- 面包屑、状态栏、最近文件、复制路径和文件操作继续使用完整物理名称。
- 同级冲突消歧只在文件树与子节点面板生效；标签页/窗口使用基础节点标题，
  完整路径在面包屑/状态栏，避免刷新标签时扫描目录。

未改动：文件扫描/隐藏规则、保存/session/最近文件格式、
`app::file_ops` 的平台冲突校验和 WYSIWYG 文档模型。

> 后续变更：2026-11-17 起文件夹笔记路径改为
> `<folder>/.<folder-name>.md`，见
> [`ADR-0012`](../../decisions/ADR-0012-hidden-folder-notes.md)。本证据保留
> 当时的路径描述。

## 2. 截图

使用 `spikes/capture-window.ps1` 捕获，窗口 1200×800；隔离的
`APPDATA`/`LOCALAPPDATA` 避免读写真实用户配置。

| 截图 | 内容 |
| --- | --- |
| [`tree-note-titles-light.png`](tree-note-titles-light.png) | `fixtures/` 工作区：`markdown/` 下的 `kitchen-sink`、`README` 等行不再显示 `.md`；标签页和窗口标题同步为 `kitchen-sink` |
| [`tree-title-collisions-light.png`](tree-title-collisions-light.png) | 临时工作区：文件夹 `docs` 与同级的 `docs.md`/`docs.markdown` 冲突，文件夹保留 `docs`，两个文件显示完整名；`README.MD` 因大小写敏感保留后缀；`todo.md` 显示为 `todo` |

## 3. 自动化证据

结果见 [`automated.txt`](automated.txt)，执行：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

新增/更新测试：

- `src/app/node_title.rs` 单元测试：大小写敏感后缀、多段点号、文件夹名、
  附件、同级冲突、大小写不冲突、标题→物理名幂等；
- `src/app/folder_tree.rs`：树行标题、冲突消歧、标签/子节点标题、排序；
- `tests/editor_controller.rs`：`note.md` 的标签/窗口标题为 `note`；
- `tests/m10_*`：UI 接线字段、子节点面板标题和固定后缀属性。

## 4. 复现

```powershell
# 临时 session 指向包含 docs/、docs.md、docs.markdown、README.MD、todo.md
# 的工作区，并用 docs/child.md 作为活动标签
$env:APPDATA = "<temp>"
$env:LOCALAPPDATA = "<temp>"
spikes/capture-window.ps1 `
  -Executable target/release/chainnote.exe `
  -Output doc/evidence/UI-node-titles/tree-title-collisions-light.png `
  -Width 1200 -Height 800
```

## 5. 待补手工证据

按 [M10.7 第 5 节](../../milestones/M10.7-folder-documents.md#5-windows-gui-手工验收脚本)
与 [M10.5 第 5 节](../../milestones/M10.5-folder-context-menu.md#5-windows-gui-手工验收脚本)
复核：

- 新建/重命名笔记对话框的固定后缀显示与 `Esc`/Enter 行为；
- 150%/200%、800×600 下的树与对话框；
- 真实微软拼音输入不受标题显示规则影响。

在这些证据和项目所有者确认前，M10.7 继续标记“待验收”。
