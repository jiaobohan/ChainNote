# ADR-0015：相对路径 / 本地 Markdown 链接

- 状态：已接受（2026-11-28 项目所有者确认范围并开始实现）
- 日期：2026-11-28
- 依据：项目所有者 2026-11-28 确认：只支持 Markdown 文件、允许 `..` 与绝对路径、本地链接不需要确认、暂不处理 `#` 锚点。
- 关联：[roadmap P1](../roadmap.md#8-后续候选需求未排期)、
  [P1 里程碑](../milestones/P1-local-file-links.md)、
  [P7 本地图片](../milestones/P7-local-images.md)

## 1. 背景

Markdown 链接此前只允许 `http`/`https`/`mailto`。`[其它笔记](notes/a.md)` 在 Wysiwyg
中虽然仍以链接颜色显示，但 `StyledRun.link` 为 `None`，Ctrl+Click 不会触发；把原始
destination 直接交给系统 opener 又会打开任意路径或协议，无法满足本地优先编辑器的
安全和导航需求。

P1 需要让相对路径和本地 Markdown 文件链接在应用内跳转，同时保持 M5 的链接白名单/
外链确认流程、M8 的多标签路径上下文、P7 的路径解析经验和 W4 只读预览的导航行为。

## 2. 决策

### 2.1 范围

- 支持相对路径（同目录、子目录、`..`）和绝对路径，目标必须是已存在的普通
  Markdown 文件：`.md`、`.markdown`、`.mdown`（大小写不敏感）。
- 目标文件在应用内打开：已打开则激活该标签，未打开则新建标签；不重复标签。
- 允许目标越出当前文档目录或工作区根目录；这是本地笔记互相引用的正常用法。
- 本地链接**不弹确认框**，直接打开。外部链接继续使用现有确认对话框。
- `Ctrl/Cmd+Click`、右键菜单和鼠标中键都可以打开链接；中键与 `Ctrl/Cmd+Click`
  行为一致。双击仍只选词，不打开链接；普通文本上的中键不粘贴、不移动光标。
- `#fragment` 暂时忽略，只打开文件；纯锚点 `#标题` 留给 P2，不分类为可打开链接
  （P2 已实现，见 [ADR-0016](ADR-0016-heading-anchors.md)）。
- 链接插入对话框接受本地 Markdown 路径，并把空格、`%`、括号等按 Markdown
  destination 规则百分号编码。
- 可打开的链接文字使用主题 accent 细下划线辅助识别；下划线按 visible line 和
  visible span 绘制，不覆盖 Markdown marker、危险协议或 IME 替换区。

明确不做：

- 不支持 `file://`、UNC、设备路径、`javascript:`、`data:` 等；继续拒绝。
- 不用系统默认程序打开 PDF、图片、脚本或其他非 Markdown 文件。
- 不为缺失文件自动创建笔记；缺失只提示。
- 不把目录作为工作区打开。
- 不在 P1 解析 `#` 锚点或滚动到标题。
- 不新增“工作区边界”限制；P1 允许 `..` 和绝对路径。

### 2.2 分层

| 层 | 职责 |
| --- | --- |
| `core::markdown` | `classify_link` 只做语法分类：`External` / `Local` / 拒绝；不访问文件系统 |
| `app::link_service` | 解码、校验、解析绝对路径、Markdown 扩展名检查、类型化错误 |
| `app::local_path` | 图片与链接共用的 percent 编解码、UNC/设备/URI 检测、词法归一化 |
| `app::editor_controller` | 插入链接时接受本地 Markdown 路径并生成 bare destination |
| `app::tab_manager` / `ui_bridge` | 复用 `open_node_path` / `open_node_in_new_tab` 打开或激活标签 |
| `ui_bridge::wysiwyg` | 按 `LinkTarget.kind` 分流：外链确认、本地直接打开、错误进状态栏 |

核心模型只保存 destination 与 kind；路径解析、存在性检查和文件类型判断全部在
点击时发生，避免每次击键访问磁盘，也避免缓存失效。

### 2.3 安全规则

- 本地 destination 先按字面 `#` 切分 fragment，再做 `%XX` 解码；解码后重新检查
  UNC/设备/URI scheme，防止 `%2F%2Fserver`、`%66ile:` 绕过。
- 拒绝 NUL、控制字符、`//server`、`\\server`、`file:`、`javascript:`、`data:` 等。
- 只接受 `metadata.is_file()`；目录、缺失、权限失败都返回类型化错误。
- 绝不把本地 destination 直接交给 `open::that`；非 Markdown 文件明确提示不支持。
- 外部链接仍由 `opener::open_external` 二次校验 http/https/mailto 白名单。
- 相对链接需要当前文档已保存；无路径文档提示先保存，不猜测工作目录。

### 2.4 路径显示与去重

- 解析结果先按文档目录拼接，再做词法 `.`/`..` 归一化，不 canonicalize，保留用户
  链接中的符号链接拼写。
- 标签去重使用现有 `platform::paths::path_key`，已有路径比较、大小写和分隔符规则
  不变。
- 缺失/错误消息显示解析后的绝对路径，便于用户定位实际目标。

## 3. 备选方案

| 方案 | 结论 |
| --- | --- |
| 所有本地文件交给系统默认程序打开 | 拒绝：会打开任意文件/脚本，超出 P1 安全边界 |
| 限制 `..` 不得越出工作区根目录 | 拒绝：用户明确允许；本地笔记常引用上级目录 |
| 每个本地链接都弹确认框 | 拒绝：本地 Markdown 打开是可逆的标签导航，用户明确要求不确认 |
| 只支持同目录相对路径 | 拒绝：无法表达 `../notes/a.md` 等常见结构 |
| 在 core 解析路径/检查文件 | 拒绝：违反 core 不访问文件系统和单一实现原则 |
| 复用 P7 的图片解析器直接打开图片 | 拒绝：非 Markdown 文件不在 P1 范围 |

## 4. 后果

- Wysiwyg 中本地 Markdown 链接与外部链接一样参与命中、hover、右键“打开/复制/
  编辑/移除”；本地链接点击后直接切换标签。
- Source 模式仍是精确源码编辑，不提供链接命中；这是现有 Source 布局的行为。
- 只读预览（W4）中本地链接仍可打开，因为导航不修改文档。
- 插入链接对话框不再拒绝相对 Markdown 路径，错误提示改为
  “http/https/mailto 或 Markdown 文件路径”。
- 已知限制：Windows 反斜杠绝对路径仍受 CommonMark 转义影响（例如 `\.`），P1 建议
  使用 `/` 或百分号编码；`#` 锚点、非 Markdown 文件、缺失文件自动创建不在 P1。
- 后续 P2 可以在现有 `LinkTarget` 的 fragment 上增加标题 ID 解析与滚动，不需要
  重新改链接分类。
