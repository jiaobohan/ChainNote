# M10.6 文件夹拖拽移动 — 证据

> 日期：2026-11-15
>
> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 规范：[`doc/milestones/M10.6-folder-drag-move.md`](../../milestones/M10.6-folder-drag-move.md)

## 1. 交付摘要

- 文件树行支持 6 px 阈值的左键拖拽；浮动卡片显示源名称/图标，源行变暗；
- 合法目录目标使用强调色背景与焦点边框；工作区根目录通过标题栏和行下方空白接收；
- 松开后先弹出移动确认对话框，显示源名称、目标相对路径、“移动/取消”，`Esc` 取消；
- 取消/`Esc` 不改变文件系统；确认后才调用 `file_ops::move_entry`；
- 校验与执行共用 `file_ops::check_move`：拒绝移动到自己/子文件夹、同父目录、
  同名冲突、非目录、源不存在；悬停校验按目标路径缓存；
- 移动后同步标签与最近文件路径，保留文本/脏状态/历史；目录展开状态迁移，
  目标目录自动展开；会话保存；Wysiwyg 活动文档路径变化后重建；
- 跨卷移动直接报错，不产生部分复制；文件内容不变。

## 2. 自动化验证

### 2.1 新增/更新的测试

| 测试 | 覆盖 |
| --- | --- |
| `app::file_ops` 单元测试（新增 4 个） | 文件/目录移动、内容保留、自身/子目录/同父/非目录/同名冲突拒绝、缺失源、Windows 大小写冲突 |
| `tests/m10_6_folder_drag_move.rs`（4 个） | 文件移动后标签/最近文件/树位置、目录移动后嵌套展开与标签路径、拖拽安全校验、Slint 拖拽/对话框接线静态检查 |
| `tests/m10_folder_sidebar.rs` | 更新活动行背景断言，保留行高/缩进/图标度量检查 |

### 2.2 质量门禁（Windows 11 x64）

| 命令 | 退出码 |
| --- | --- |
| `cargo fmt --all -- --check` | 0 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 0 |
| `cargo test --all-targets` | 0 |
| `cargo build --release` | 0 |

`cargo test --all-targets` 汇总：**36 个测试套件，591 passed，0 failed，19 ignored**
（ignored 为既有 release 性能/手工基准）。

原始日志：

- [`logs/fmt.txt`](logs/fmt.txt)
- [`logs/clippy.txt`](logs/clippy.txt)
- [`logs/test.txt`](logs/test.txt)
- [`logs/release.txt`](logs/release.txt)

## 3. 手工验收状态

当前平台 GUI 手工脚本见规范第 5 节，当前待项目所有者执行。自动化环境无法覆盖真实
鼠标拖拽手感、浮动卡片视觉、目标高亮和确认对话框的实际布局。

## 4. 已知限制

- 拖拽时不自动滚动长列表；
- 跨文件系统移动失败，不做复制+删除降级；
- 拖拽只支持工作区内调整位置，不接收操作系统或其他应用的文件拖放。
