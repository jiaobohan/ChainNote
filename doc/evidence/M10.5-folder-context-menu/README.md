# M10.5 文件夹右键菜单与文件操作 — 证据

> 日期：2026-11-15
>
> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 规范：[`doc/milestones/M10.5-folder-context-menu.md`](../../milestones/M10.5-folder-context-menu.md)

## 1. 交付摘要

- 文件/目录/空白区三类右键菜单；右键只设置上下文高亮，不打开文件、不切换活动标签；
- 文件：打开、默认应用打开、文件管理器定位、复制路径/相对路径、重命名、回收站删除、
  关闭已打开标签；
- 目录：新建文件/文件夹、文件管理器打开、复制路径/相对路径、重命名、
  回收站删除；
- 空白区：根目录新建文件/文件夹、刷新、文件管理器打开根目录、复制根路径、关闭文件夹；
- 新建/重命名对话框预填名称并全选，带操作图标、目标位置、名称提示、焦点环、
  Enter/Esc 提示和错误提示卡片；删除确认按钮为“删除”，并明确目标会移入回收站；
- 重命名同步所有受影响标签、最近文件、会话；脏状态与文本不变；
- 删除前阻止受影响的脏标签；删除成功后关闭受影响的干净标签并清理恢复快照；
- 名称校验、大小写冲突、平台回收站/定位/默认应用差异分别集中在
  `app::file_ops` 与 `app::platform`。

## 2. 自动化门禁（Windows 11 x64）

命令与退出码：

| 命令 | 退出码 |
| --- | --- |
| `cargo fmt --all -- --check` | 0 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 0 |
| `cargo test --all-targets` | 0 |
| `cargo build --release` | 0 |

`cargo test --all-targets` 汇总：**33 个测试套件，554 passed，0 failed，13 ignored**
（ignored 为既有 release 性能/手工基准）。

原始日志：

- [`logs/fmt.txt`](logs/fmt.txt)
- [`logs/clippy.txt`](logs/clippy.txt)
- [`logs/test.txt`](logs/test.txt)
- [`logs/release.txt`](logs/release.txt)

## 3. 新增/更新的自动化覆盖

| 测试 | 覆盖 |
| --- | --- |
| `app::file_ops`（8 个单元测试） | 新建 `.md`/显式扩展名、文件夹创建、冲突、非法/保留/隐藏名称、文件与目录重命名、Windows 大小写冲突与仅大小写重命名 |
| `tests/m10_5_folder_operations.rs`（8 个） | 新建/重命名后树可见、目录展开、目录重命名同步标签/最近文件且保留脏状态、删除关闭干净标签并保留外部标签、脏标签阻止删除、展开状态迁移、UI 接线 |
| `tests/m10_folder_sidebar.rs` | 既有 M10 树/会话/UI 度量回归（更新活动行背景断言） |
| `app::platform::paths` | `is_within` / `rebase_path` 组件边界与后代映射 |
| `app::platform::trash` | 回收站重名目标生成（`note (2).md`、无扩展名） |
| `app::platform::reveal` | Windows `/select,` 参数构造 |

平台回收站 Windows 路径另做了一次临时文件冒烟（临时测试已删除）：调用
`platform::trash::trash` 后临时文件从原目录消失，系统未报错。

## 4. 手工验收状态

当前平台 GUI 手工脚本见路标文档第 5 节，当前**尚未执行**项目所有者复核。
待确认项：

- 右键行/空白区的命中与菜单位置（含 800×600、150%/200%）；
- 默认应用打开、Explorer 定位、复制路径/相对路径；
- 新建/重命名对话框的 IME、焦点、位置/提示文案与 800×600/150%/200% 布局；
- 删除确认、回收站实际内容、脏标签阻止；
- 重命名后标签标题/路径、最近文件与恢复快照更新。

在完成上述复核前，本路标状态保持“实现完成、待验收”，不改为“已完成”。

## 5. 已知限制

- 不提供键盘 `F2`/`Delete`/`Shift+F10`；菜单为鼠标右键入口；
- 不做批量多选、拖拽移动、文件操作撤销；
- 非 UTF-8 路径在菜单/复制路径中允许 lossy 展示；
- Linux/macOS 平台回收站与文件管理器代码未在本机运行（CI 暂缓），本机只验证 Windows；
  macOS 外部卷/Linux 跨文件系统的回收站移动可能因 rename 失败而报错并保留原文件。

## 6. 后续 UI 调整

- 2026-11-18：删除确认面板与新建/重命名/移动对话框统一为
  “图标徽标 + 标题/副标题 + 目标提示卡片 + 错误卡片 + Esc 提示”布局，
  新增右上角关闭按钮、内容分隔线和浮层阴影；删除按钮文案改为“删除”，
  通过更大的内边距、区块间距和底部操作区分隔线加高面板，避免元素拥挤；
  删除行为、回收站路径与既有自动化断言不变。
- 调整后重新运行 `cargo fmt --all -- --check`、`cargo clippy --all-targets
  --all-features -- -D warnings`、`cargo test --all-targets`、`cargo build --release`，均通过。
