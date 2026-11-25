# 文件结构树行移除类型图标（M10 follow-up）

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 日期：2026-11-16
>
> 平台：Windows 11 x64（开发机，100% 缩放）

## 1. 范围

只修改 `ui/app-window.slint` 中 M10 文件夹树的行渲染：

- 删除每行的 `AppIcon`（树形模式下为 `Icons.folder` / `Icons.file`，文档节点模式下为
  统一 `Icons.file`）；
- 名称从原图标列（`26px + depth * 12px`）开始，不再固定缩进到 44 px；
- chevron 展开/折叠列、30 px 行高、12 px 层级缩进、活动卡片、拖拽落点、
  右键菜单与展开状态均不变；
- 不改 `core`/`app`、文件扫描、会话、设置或持久化格式。

不在本次范围：拖拽时跟随指针的浮动卡片仍保留临时 folder/file 图标；页面底部
“子节点”面板与活动栏图标不属于文件结构树行。

## 2. 截图

使用 `spikes/capture-window.ps1` 捕获，窗口 1200×800；通过临时
`APPDATA`/`LOCALAPPDATA` 指向隔离会话，工作区为 `fixtures/`，未读写真实用户配置。

| 截图 | 内容 |
| --- | --- |
| [`folder-tree-light.png`](folder-tree-light.png) | 浅色主题、根目录与折叠的 `files/`、`markdown/`；行内只有 chevron 与名称 |
| [`folder-tree-files-light.png`](folder-tree-files-light.png) | 展开 `markdown/` 并高亮 `kitchen-sink.md`；文件行同样无类型图标，活动行仍为浮起卡片 |

## 3. 自动化证据

已执行（结果见 [`automated.txt`](automated.txt)）：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

`tests/m10_folder_sidebar.rs::folder_rows_follow_the_outline_metrics` 已更新：

- 继续断言 30 px 行高、12 px 缩进、chevron 与活动/拖拽样式；
- 新增反向断言，禁止行内出现
  `entry.is-dir ? Icons.folder : Icons.file` 与旧的 44 px 文本起点。

## 4. 复现截图

```powershell
# 临时配置目录中的 ChainNote/session.json 指向 fixtures/，并带一个活动文件
$env:APPDATA = "<temp>"
$env:LOCALAPPDATA = "<temp>"
spikes/capture-window.ps1 `
  -Executable target/release/chainnote.exe `
  -Output doc/evidence/UI-folder-tree-plain-labels/folder-tree-files-light.png `
  -Width 1200 -Height 800
```

## 5. 待补手工证据

按 [M10 第 6 节](../../milestones/M10-folder-sidebar.md#6-windows-gui-手工验收脚本)
复核交互项，并补 150%/200% 与 800×600 截图；在项目所有者确认前，M10 状态保持
“待验收”。
