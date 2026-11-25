# M10 文件夹侧边栏证据

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 日期：2026-11-08
>
> 平台：Windows 11 x64（开发机）

## 1. 自动化证据

已执行（结果见 `automated.txt`）：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```


新增/修改测试：

- `src/app/folder_tree.rs` 单元测试 8 项：目录优先排序、所有可见文件（含无扩展名/
  图片/压缩包）、隐藏项跳过、嵌套展开/折叠、刷新保留展开状态、显式打开时活动文件
  祖先展开、文件行返回路径、打开失败保留旧树与关闭释放；
- `tests/m10_folder_sidebar.rs` 集成测试 6 项：树中文件通过 `TabManager` 打开、
  会话工作区往返、关闭文件夹不持久化打开状态、上次文件夹保留供 Reopen、UI 钩子
  存在、左侧行与大纲度量一致；
- `tests/m8_session.rs` 补充断言：旧会话缺少工作区字段时默认关闭。

## 2. 待补手工证据

按 [M10 第 6 节](../../milestones/M10-folder-sidebar.md#6-windows-gui-手工验收脚本)
执行后补充：

- 侧边栏总览截图（含根目录、目录/文件、活动高亮）；
- 展开嵌套目录、空文件夹、刷新后的截图；
- 800×600、150%、200% 缩放截图；
- 会话恢复与根目录失效警告截图；
- 项目所有者对 GUI 交互的验收确认。

在手工证据补齐前，M10 状态保持“待验收”，不标记“已完成”。
