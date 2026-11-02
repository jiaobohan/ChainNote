# M3 单文档编辑器外壳

| 项目 | 内容 |
| --- | --- |
| 状态 | 未开始 |
| 阶段 | v0.1 / MVP |
| 依赖 | M1、M2 |
| 规模 | L（5–8 人日） |
| 验收方式 | 控制器测试 + 当前平台 UI 冒烟（三平台 CI 暂缓） |
| 关联决策 | ADR-0001 源码编辑器方案 |

## 1. 目标

交付第一个真正可用的单文档编辑器：

- 启动后能新建/打开 Markdown 文件；
- 能在编辑区输入、选择、复制/粘贴；
- 能保存/另存为，并正确维护脏状态；
- 新建/打开/关闭时保护未保存内容；
- 状态栏显示光标行列、字符数、编码、换行符和脏状态；
- 文件错误以非破坏性方式提示，不丢失当前文档；
- 在 Windows、macOS、Linux 上使用原生文件对话框和平台快捷键。

本路标不实现撤销/重做、查找/替换、Markdown 预览和语法高亮。

## 2. 独立验收边界

- 只依赖：M0、M1、M2；
- 不依赖：M4 及以后；
- 可单独演示：打开 fixture → 编辑 → 保存 → 关闭；触发未保存提示并选择取消/放弃/保存；
- 不验收：撤销、查找、预览、语法高亮、多标签、会话恢复。

## 3. 范围

### 3.1 包含

- 单窗口、单文档；
- 工具栏：New / Open / Save / Save As（预览开关占位）；
- 源码编辑区（按 ADR-0001）；
- 状态栏；
- 原生打开/保存对话框；
- 未保存保护；
- 命令行打开单个文件；
- 错误提示条；
- 控制器与 Slint 桥接；
- 光标/选择偏移与行列状态同步。

### 3.2 不包含

- 撤销/重做（M4）；
- 查找/替换（M4）；
- Markdown 预览（M5）；
- 语法高亮（M6）；
- 多标签/最近文件/会话（M8）；
- 自动保存/恢复（M8）；
- 主题/字体设置（M9）。

## 4. UI 与交互

### 4.1 布局

沿用 M0 的静态外壳并替换占位：

```text
+-------------------------------------------------------------+
| [New] [Open] [Save] [Save As]          [Preview: 占位/禁用] |
+---------------------------+---------------------------------+
|                           |                                 |
|   源码编辑区              |   预览区（M5 前隐藏/占位）       |
|   （ADR-0001 方案）       |                                 |
|                           |                                 |
+---------------------------+---------------------------------+
| path · Ln 1, Col 1 · Sel 0 · 123 chars · UTF-8 · LF · 已保存 |
+-------------------------------------------------------------+
```

- 窗口标题：`{*} {文件名} — ChainNote`，`*` 表示脏；
- 无路径时显示 `Untitled`；
- 预览区在 M5 前不参与验收，可以隐藏或显示“Preview (M5)”占位；
- 错误提示条位于编辑区上方，可关闭，不阻塞输入。

### 4.2 工具栏与快捷键

| 动作 | 快捷键 | 行为 |
| --- | --- | --- |
| 新建 | `Primary+N` | 有未保存修改时先询问 |
| 打开 | `Primary+O` | 有未保存修改时先询问；然后显示文件对话框 |
| 保存 | `Primary+S` | 无路径时转为另存为 |
| 另存为 | `Primary+Shift+S` | 选择新路径，成功后更新标题/路径 |
| 关闭 | `Primary+W` | 有未保存修改时询问；无修改直接关闭 |
| 关闭窗口 | 系统关闭按钮 | 同 `Primary+W` |
| 退出应用 | `Primary+Q`（macOS 必须有） | 走未保存保护后退出 |

`Primary` = macOS 的 `Cmd`，Windows/Linux 的 `Ctrl`；实现时集中在 `app::platform`，UI 不硬编码修饰键。

**关闭/退出行为**：v1.0 三平台统一为“关闭最后一个窗口即退出应用”，行为可预测、状态机简单；macOS 原生“关闭窗口但应用驻留、点击 Dock 重新打开”作为 post-v1.0 增强。`Primary+Q` 在任何平台都走退出保护。

### 4.3 文件对话框

- 使用 `rfd` 原生对话框（Windows/macOS/Linux）；
- 打开过滤器：Markdown（`.md`, `.markdown`, `.mdown`）、文本（`.txt`）、所有文件；
- 保存默认文件名：`Untitled.md`；
- 不静默改写用户输入的扩展名；
- 用户取消对话框时，不改变当前文档、不触发脏状态变化；
- 文件对话框阻塞 UI 期间，窗口不响应是允许的；M9 再评估异步化。

### 4.4 状态栏

显示：

- 文件路径或文件名（过长省略，tooltip 显示完整路径）；
- `Ln {line}, Col {column}`（1 基）；
- 选区字符数（无选区显示 0）；
- 文档字符数（Unicode 标量值）；
- `UTF-8`；
- `LF` / `CRLF`（混合换行显示 `Mixed→LF`）；
- 脏状态：`已修改` / `已保存`。

### 4.5 错误提示

| 场景 | 行为 |
| --- | --- |
| 打开不存在/无权限/目录 | 错误条显示可读信息；当前文档不变 |
| 非法 UTF-8 | 错误条说明编码问题；当前文档不变 |
| 保存失败 | 错误条显示原因；文档仍为脏；路径不更新 |
| 另存为失败 | 同上，原路径不变 |
| 命令行路径无效 | 启动为 Untitled，显示错误条 |

不得使用 `unwrap()`/`panic!` 处理用户可触发的文件错误。

## 5. 控制器设计

### 5.1 分层

```text
Slint UI
  --(命令/文本/光标事件)--> ui_bridge
  --(命令)----------------> EditorController
                              |-- Document (M1)
                              |-- file_service (M1)
                              |-- UiState
  <--(UiState 更新)---------- ui_bridge
```

`EditorController` 不依赖 Slint 类型，可在 `cargo test` 中直接驱动。

### 5.2 状态

```text
EditorController
├─ document: Document
├─ cursor: CursorState { byte_offset, selection }
├─ status: StatusState
├─ error: Option<UserFacingError>
└─ pending: Option<PendingAction>   // 等待未保存决策的动作
```

建议的公开操作（名称可调整）：

```rust
pub fn new() -> Self;
pub fn open_path(&mut self, path: &Path) -> Result<(), FileError>;
pub fn new_document(&mut self);
pub fn on_text_edited(&mut self, text: String) -> bool;
pub fn update_cursor(&mut self, byte_offset: usize, selection: Range<usize>);
pub fn save(&mut self) -> Result<(), FileError>;
pub fn save_as(&mut self, path: &Path) -> Result<(), FileError>;
pub fn request_action(&mut self, action: PendingAction) -> ActionDecision;
pub fn resolve_unsaved(&mut self, choice: UnsavedChoice) -> Result<(), FileError>;
pub fn close(&mut self) -> CloseDecision;
```

### 5.3 文本同步

单一事实来源是 `Document`：

1. 用户在 Slint 编辑区输入，触发 `edited(text)`；
2. 桥接层调用 `on_text_edited(text)`；
3. 控制器比较新旧文本：
   - 相同：忽略，不递增 revision；
   - 不同：`replace_all`，递增 revision，更新状态；
4. 只有打开/新建/撤销等“外部改变”才把文本写回 Slint 属性；
5. 写回时使用 generation/guard，防止 `edited` 再次触发形成死循环；
6. 文本写回后，按 ADR-0001 的能力恢复光标/选择/滚动（至少光标）。

M3 使用 ADR-0001 的 `TextInput` 薄封装，仍允许整文本回传；1 MB 文档的输入延迟必须记录。若超过目标，M9 再优化为增量编辑。

### 5.4 未保存保护

状态机：

```text
用户请求 New / Open / Close
        |
        v
  is_dirty()? --否--> 直接执行
        |
        是
        v
  显示 Save / Discard / Cancel
        |
   +----+----+----------------+
   |         |                |
 Save     Discard          Cancel
   |         |                |
 保存成功   放弃修改        中止动作
   |         |                |
 执行动作   执行动作        保持原状
```

要求：

- `Save` 失败时**不执行**原动作，窗口保持打开，错误条显示原因；
- `Discard` 只丢弃当前文档修改，不删除磁盘文件；
- `Cancel` 不改变任何状态；
- 打开文件时，先做未保存决策，再显示文件对话框；用户取消对话框则不改变文档；
- 关闭窗口时，若 `close-requested` 可拦截，使用它；若目标 Slint 版本不可用，必须在 M2 中记录并采用可验证的替代方案（例如自定义关闭按钮 + 平台钩子），不能静默丢失数据。

### 5.5 光标与状态栏

- ADR-0001 结论：`TextEdit` 不暴露光标/选区；M3 使用 `TextInput` 薄封装读取 UTF-8 字节偏移（内部 API，需回归测试）；
- 控制器用 M1 的 `LineIndex` 转换为 1 基行列；
- 选区字符数按 Unicode 标量值计算；
- 光标/选择变化时更新状态栏，不修改文档；
- 文本替换后若旧偏移越界，clamp 到合法字符边界。

## 6. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| M3-AC1 | 启动显示 Untitled，标题/状态栏正确 | 手工 + 截图 |
| M3-AC2 | 输入文本后脏标记出现，状态栏更新 | 手工 + 录屏 |
| M3-AC3 | Untitled 时 `Primary+S` 另存为 `.md`，内容字节正确，脏标记清除 | 手工 + 文件检查 |
| M3-AC4 | `Primary+O` 打开 LF/CRLF/BOM 文件，内容/换行/状态正确 | 手工 + fixture |
| M3-AC5 | 新建/打开/关闭的 Save/Discard/Cancel 三种路径正确 | 手工 + 控制器测试 |
| M3-AC6 | 保存失败时窗口不关闭、文档仍脏、错误可见 | 手工 + 控制器测试 |
| M3-AC7 | 打开非法 UTF-8/不存在文件不破坏当前文档 | 手工 + 测试 |
| M3-AC8 | 当前平台（Windows）的中文 IME、复制/粘贴、跨行选择不丢字符；其他平台列为 M9 待验证项 | 录屏 + 平台记录 |
| M3-AC9 | 文本回传无死循环，相同文本不递增 revision | 控制器测试 |
| M3-AC10 | 命令行传入路径可打开；无效路径显示错误 | 手工 |
| M3-AC11 | 1 MB 文件可打开/编辑，不崩溃/丢字；记录输入延迟（注明平台），超过 100 ms 需在 M9 前优化并记录风险 | 手工 + 性能记录 |
| M3-AC12 | 通用质量门禁通过 | `verification.md` 命令 |
| M3-AC13 | 当前平台（Windows）完成 UI 冒烟；三平台 CI 暂缓（M9 前补齐） | 手工记录 |
| M3-AC14 | release 下空载/Untitled 工作集峰值 ≤100 MB；10,000 行 / 1 MB 源码（预览关闭）峰值 ≤200 MB；测量口径见 `verification.md` 7.1 | 性能记录 |

## 7. 自动化测试

控制器测试至少覆盖：

1. 新建 → 不脏；输入 → 脏；保存 → 不脏；
2. 保存失败（目录/只读/不存在父目录）→ 仍脏，路径不变；
3. 另存为成功 → 路径/标题更新；
4. 打开合法文件 → 文本、换行、BOM、路径正确；
5. 打开非法文件 → 返回错误，原文档文本/路径/脏状态不变；
6. 相同文本 `on_text_edited` → 返回 false，revision 不变；
7. 未保存请求 New/Open/Close → 返回需要决策；
8. `Discard` → 动作继续；`Cancel` → 动作中止；`Save` 成功 → 动作继续；`Save` 失败 → 动作中止；
9. 光标偏移 → 行列/选区字符数；
10. 标题格式：Untitled、文件名、脏标记。

UI 自动化不作为阻塞条件；若 Slint 测试后端可用，可补充“启动 + 输入 + 保存”的冒烟测试。

## 8. 手工验收脚本

前置：M0–M2 已完成，使用 fixtures 中的 LF/CRLF/BOM/中文文件。

1. `cargo run`：出现 Untitled，状态栏 Ln 1, Col 1，字符 0，已保存。
2. 输入 `hello 世界`：标题出现 `*`，字符数正确，状态栏行列随光标变化。
3. `Primary+S`：弹出保存对话框，默认 `Untitled.md`；保存到临时目录；标题去掉 `*`；用文本编辑器/`Format-Hex` 检查内容。
4. 再输入一个字符，`Primary+W`：出现 Save/Discard/Cancel。
   - Cancel：窗口保持，内容不变；
   - Discard：窗口关闭，磁盘文件保持上次保存内容；
   - 重开后修改，选择 Save：保存成功后关闭。
5. `Primary+O` 打开 CRLF fixture：状态栏显示 CRLF；编辑并保存；用 `Format-Hex` 确认仍是 CRLF。
6. 打开 BOM fixture：正文首字符不是 BOM；保存后确认 BOM 仍在。
7. 打开非法 UTF-8 文件：错误条出现，当前文档仍可编辑。
8. 另存为到不存在的目录/只读位置：错误条出现，文档仍脏，窗口不关闭。
9. 用当前平台输入法（Windows 微软拼音）输入中文、emoji，跨行选择、复制/粘贴、全选；无丢字/乱码；macOS/Linux 输入法留到 M9。
10. 用命令行 `cargo run -- path/to/file.md` 打开文件；无效路径显示错误并回到 Untitled。
11. 打开 1 MB fixture，滚动、输入，记录明显卡顿。

## 9. 证据

- 控制器测试输出；
- 标题/状态栏/错误条/未保存对话框截图（注明平台）；
- IME 与跨行选择录屏（当前平台）；其他平台列为 M9 待验证项；
- LF/CRLF/BOM 保存后的字节检查；
- 1 MB 打开/输入耗时记录；
- 已知限制（如整文本回传、同步文件对话框）。

## 10. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| Slint 关闭钩子不可用 | M2 提前验证；备选：自定义关闭按钮 + 平台窗口事件；不得无提示退出 |
| `edited` 与属性写回形成死循环 | 单一事实来源 + generation guard + 相同文本忽略；控制器测试 |
| `TextInput` 内部偏移属性在 Slint 升级后失效 | 锁定 1.18.1；M3 增加偏移回归测试；失效时按 ADR-0001 回退/重评估 |
| 光标/选区字节偏移与 `LineIndex` 边界不一致 | 桥接层 clamp 到 UTF-8 字符边界；M3 单元测试 |
| 整文本回传在 1 MB 文档上卡顿/内存超标 | 记录数据；M5/M9 通过视口化、去重和缓存上限优化；未达标按 `verification.md` 7.1 记录 |
| 文件对话框阻塞/异步复杂 | MVP 使用同步 `rfd`；M9 评估异步 |
| 中文 IME 候选窗位置异常 | M2 仅完成原型，IME 待人工验收；M3 录屏验收；其他平台 M9 复核；必要时调整编辑区布局/缩放 |
| 平台快捷键/关闭行为不一致 | `Primary` 与 `app::platform` 集中实现；三平台冒烟；关闭行为写入文档 |
| macOS 原生应用生命周期差异 | v1.0 统一“关闭最后窗口即退出”；post-v1.0 再实现驻留/Dock 行为 |
| 保存失败后误关窗口 | 状态机明确“保存成功才继续”；测试覆盖 |

## 11. 完成定义

- [ ] 所有 M3-AC 验收项通过；
- [ ] 控制器测试覆盖脏状态与三种未保存决策；
- [ ] 手工脚本执行并留证；
- [ ] 当前平台（Windows）UI 冒烟通过；
- [ ] 没有把撤销/查找/预览作为验收前提；
- [ ] 已知限制记录在文档；
- [ ] roadmap 状态更新。

## 12. 后续衔接

- M4 在控制器上增加编辑历史与查找/替换；
- M5 在右侧预览区接入 Markdown 渲染；
- M8 把单文档控制器扩展为多标签；
- M9 根据 M3 的性能记录决定是否异步化文件 I/O 或改增量文本同步。
