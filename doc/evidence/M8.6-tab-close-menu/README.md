# M8.6 标签页关闭右键菜单 — 证据

> 日期：2026-11-15
>
> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。
>
> 规范：[`doc/milestones/M8.6-tab-close-menu.md`](../../milestones/M8.6-tab-close-menu.md)

## 1. 交付摘要

> 后续变更（2026-12-02）：标签右键菜单新增第一项“重命名…”；以下记录保留
> 2026-11-15 验收时的关闭菜单状态。

- 顶部标签页与标签关闭按钮支持右键菜单；
- 菜单只包含：关闭、关闭其他标签页、关闭左侧标签页、关闭右侧标签页、关闭所有标签页；
- 右键只记录目标 `TabId`，不切换活动标签、不改变光标/滚动；
- 菜单在窗口内夹紧；`Esc` 或点击外部关闭并恢复编辑器焦点；
- 五个命令始终显示；单标签时“关闭其他”为空操作，“关闭全部”保留窗口并新建空白 Untitled；左/右方向没有标签时为空操作；
- 批量关闭复用 M8 未保存保护：逐个 Save/Discard/Cancel，全部决策完成后统一移除；
- Cancel 或 Save 失败中止整个批量关闭；
- 关闭左侧/右侧只移除对应方向上的标签，目标标签与另一侧标签保持；
- “关闭所有标签页”保留窗口并留下一个空白 Untitled；
- 单个“关闭”关闭最后一个标签时仍按 M8 语义关闭窗口；
- 批量关闭完成后清理被关闭标签的恢复快照。

## 2. 自动化门禁（Windows 11 x64）

| 命令 | 退出码 |
| --- | --- |
| `cargo fmt --all -- --check` | 0 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 0 |
| `cargo test --all-targets` | 0 |
| `cargo build --release` | 0 |

`cargo test --all-targets` 汇总：**34 个测试套件，570 passed，0 failed，13 ignored**
（ignored 为既有 release 性能/手工基准）。

原始日志：

- [`logs/fmt.txt`](logs/fmt.txt)
- [`logs/clippy.txt`](logs/clippy.txt)
- [`logs/test.txt`](logs/test.txt)
- [`logs/release.txt`](logs/release.txt)

## 3. 新增自动化覆盖

`tests/m8_6_tab_close_menu.rs`（16 项）：

| 测试 | 覆盖 |
| --- | --- |
| `close_others_keeps_target_and_prompts_dirty_tab` | 关闭其他保留目标；脏标签按顺序提示；完成后目标成为活动标签 |
| `close_others_on_single_tab_is_a_noop` | 单标签时“关闭其他”保持可见且点击无变化 |
| `close_all_on_single_tab_leaves_a_blank_tab` | 单标签时“关闭全部”保留窗口并新建空白标签 |
| `close_others_keeps_a_dirty_target_open` | 目标标签本身脏时不提示/不保存，保持打开与脏状态 |
| `close_others_cancel_keeps_every_tab` | Cancel 中止批量关闭，不丢任何标签/脏状态 |
| `close_to_left_removes_only_earlier_tabs_and_preserves_active_right` | 只移除左侧标签；右侧活动标签身份保持 |
| `close_to_left_prompts_dirty_tab_and_cancel_keeps_tabs` | 左侧脏标签提示 Cancel 后全部保留 |
| `close_to_left_on_first_tab_is_a_noop` | 第一个标签左侧为空时保持可见且点击为空操作 |
| `close_to_right_removes_only_later_tabs_and_preserves_active_left` | 只移除右侧标签；左侧活动标签身份保持 |
| `close_to_right_prompts_dirty_tab_and_cancel_keeps_tabs` | 右侧脏标签提示 Cancel 后全部保留 |
| `close_to_right_on_last_tab_is_a_noop` | 最右标签空批次不改变状态 |
| `close_all_leaves_one_untitled_and_keeps_window_open` | 关闭全部返回 `CloseScope::Tabs`，留下空白且未修改的标签 |
| `close_all_uses_save_as_for_an_untitled_tab` | 批量关闭中的 Untitled 走 Save As，完成后留下空白标签 |
| `batch_close_save_failure_aborts_the_whole_batch` | 批量 Save 失败中止且标签保持脏 |
| `close_others_with_unknown_target_is_a_noop` | 失效目标不会误关全部标签 |
| `tab_close_menu_is_wired_in_the_ui_source` | Slint 回调、可用项、右键命中和焦点回调接线检查 |

核心逻辑位于 `src/app/tab_manager.rs`：

- 新增 `CloseScope::Tabs(Vec<TabId>)`；
- 新增 `begin_close_others`、`begin_close_to_left`、`begin_close_to_right`、`begin_close_all`；
- `finalize_close` 在批量关闭后保证至少一个 Untitled 标签；
- 活动标签被移除时按旧位置选择邻近标签，未被移除时保持文档身份。

UI 桥接位于 `src/ui_bridge/mod.rs`：

- `Shared::tab_menu_target` 保存右键目标，独立于 `active`；
- 菜单动作统一清理目标并调用批量关闭状态机；
- `CloseScope::Tabs` 完成后逐个清理恢复快照并重新加载活动标签；未关闭标签不在此列表中，
  因此其恢复快照保留（对应 M8.6-AC7 的代码检查）；
- 打开菜单前关闭编辑器右键菜单/文件树菜单/更多菜单，保持互斥。

## 4. 手工验收状态

> 2026-12-03 补充：本节保留 2026-11-15 交付时的“尚未执行”记录；路标已于
> 2026-11-22 由项目所有者验收通过。2026-12-02 的标签重命名 follow-up 已在
> Windows 11 amd64 上做自动化 UI 探针：右键菜单第一项为“重命名…”，文件实际
> 改名且标签/路径同步，`Untitled` 的第一项禁用。截图见
> [`windows-11-review-2026-12-03/`](../windows-11-review-2026-12-03/README.md)。

当前平台 GUI 手工脚本见路标文档第 5 节，当前**尚未执行**项目所有者复核。
待确认项：

- 标签空白区域与 `×` 区域的右键命中；
- 菜单在窗口左右边缘、800×600 与 150%/200% 缩放下不越界；
- 右键不切换活动标签，菜单关闭后编辑器焦点恢复；
- 五个关闭命令始终显示；空方向/单标签点击行为与实际剩余标签、活动标签；
- 多脏标签 Save/Discard/Cancel、Untitled Save As 取消、Save 失败；
- “关闭所有标签页”窗口保持打开并留下空白 Untitled；
- 关闭脏标签后恢复快照清理、未关闭标签快照保留。

在完成上述复核前，本路标保持“实现完成、待验收”，不改为“已完成”。

## 5. 已知限制

- 菜单只支持鼠标右键；不提供 `Shift+F10`/方向键导航；
- 右键不切换活动标签；关闭后台脏标签时，M8 关闭流程仍会临时激活该标签以显示提示；
- 五个命令始终显示；关闭左/右在空方向、关闭其他在单标签时为空操作；
- 批量关闭中的 Save As 仍按 M8 单路径冲突规则处理，不等待同批次标签关闭后复用路径；
- “关闭所有标签页”保留窗口并新建 Untitled；关闭最后一个标签仍会关闭窗口；
- 本机只完成 Windows x64 自动化验证，macOS/Linux GUI 验证随 M9 收尾计划执行。
