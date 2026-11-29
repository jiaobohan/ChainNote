# ADR-0016：文档内标题锚点

- 状态：已接受（2026-11-29 项目所有者确认实现，采用 GitHub 风格并支持跨文件）
- 日期：2026-11-29
- 依据：P1 已完成链接分类与本地 Markdown 打开；P2 复用同一 `LinkTarget` 流程，
  增加标题 ID、`#fragment` 解析和跳转。
- 关联：[roadmap P2](../roadmap.md#8-后续候选需求未排期)、
  [P2 里程碑](../milestones/P2-in-document-anchors.md)、
  [P1 里程碑](../milestones/P1-local-file-links.md)、
  [ADR-0015](ADR-0015-local-file-links.md)

## 1. 背景

P1 已把 `http`/`https`/`mailto`、本地 Markdown 路径和不安全协议分开，并在 Wysiwyg
中提供链接命中、Ctrl/Cmd+Click、中键和右键打开。`a.md#fragment` 在打开文件时被
忽略，纯 `#fragment` 不分类为链接，因此文档内导航仍不可用。

P2 需要同时解决两件事：

1. 为标题生成稳定、可跨工具使用的 ID；
2. 在同文档和跨文件链接中解析 fragment，并在目标标签加载后滚动到标题。

## 2. 决策

### 2.1 锚点集合与 ID

- 锚点来自 Markdown 模型的标题块，文本使用 `plain_text(runs)`，即去掉内联
  Markdown 标记后的纯文本。
- 引用块中的标题**生成锚点**；M7 大纲仍保持原有过滤（引用块标题不进大纲）。
  两者共用同一标题遍历实现，只是遍历参数不同。这样以后把引用标题加入大纲时，
  重复标题的 `-1`/`-2` 后缀不会整体漂移。
- front matter 内的伪标题不生成锚点。
- ID 采用 GitHub 风格 slug：
  - 去首尾空白并小写；
  - 每个空白字符转为 `-`；
  - 保留 Unicode 字母、数字、CJK、`_`、`-`；
  - 删除其他标点/符号；
  - 空 slug 的标题跳过，不生成锚点；
  - 重复标题按文档顺序追加 `-1`、`-2`，并用全局已用集合避免与字面后缀碰撞。
- 不实现 `{#custom-id}`、HTML `<a name>`、脚注/Wiki 链接或显式 ID 属性。

### 2.2 fragment 解析

- `core::markdown::classify_link` 先把 destination 在第一个字面 `#` 处切分：
  - 路径为空 → `LinkKind::Anchor`；
  - 路径非空且无 URI scheme → `LinkKind::Local`，保留 fragment；
  - 外部链接保持 `External`，fragment 继续交给系统浏览器。
- `LinkTarget` 新增 `fragment: Option<Arc<str>>`，保存原始 fragment；`destination`
  仍是用户书写的完整 destination，供复制、编辑和显示使用。
- app 层先 percent-decode fragment，再调用 `analysis::slugify_heading` 归一化后
  匹配。因此 `#Hello%20World`、`#hello-world`、`#Hello World` 命中同一标题。
- 单独的 `#` 表示目标文档顶部；非空但归一化为空（例如 `#!!!`）视为找不到。
- 路径中的 `%23` 仍是文件名的一部分；只有字面 `#` 才切分 fragment。

### 2.3 跳转与跨文件

- 同文档锚点直接在当前标签内跳转；找不到时只在状态栏提示，不改变光标、选区、
  视口或文档字节。
- 跨文件锚点复用 P1 的 `open_node_path`：已打开目标则激活，否则新建标签，然后
  跳转。
- 目标标签的跳转通过一次性 `pending_anchor` 传给 UI 加载流程。`load_active_tab`
  消费它并**跳过保存滚动位置恢复**，在 0 ms 后执行标题跳转。不能采用“打开后立即
  跳转”：`load_active_tab` 原有的 0 ms 滚动恢复定时器会覆盖跳转。
- 如果检测到外部修改冲突，不设置 pending anchor；先让用户处理冲突，避免跳到旧
  内容上。
- 跳转逻辑与大纲跳转共用 `jump_to_source_offset`，Source 模式复用现有 caret
  滚动路径。
- 链接插入对话框接受 `#标题`，写入前归一化为 `#slug`；本地链接的 fragment 同样
  归一化，避免空格破坏 bare Markdown destination。
- 地址框包含 `#` 时，对话框按 `#` 前的目标前缀列出标题：空前缀使用当前文档，
  `notes/a.md#` 读取目标 Markdown 文件。目标已在标签中打开时使用内存内容，未打开
  时通过 `file_service` 读取磁盘；不存在/不可读/非 Markdown 时不显示建议。标题表
  按目标缓存，后续按键只做标题/锚点过滤。选择行或 `↑`/`↓` + `Enter` 填入
  `前缀#slug`。
- Wysiwyg 正文输入 `[text](` 后，源文本扫描识别未闭合的链接目标；目标含 `#` 时
  使用同一目标解析和缓存规则于光标附近显示标题列表。选择只替换目标 token，保留
  `[text](`、`)`、标题和路径前缀；代码块/代码 span、只读预览和 Source 模式不显示。
  扫描不做完整 Markdown 上下文分析，未闭合但包含 `](` 的普通文本可能被识别。
- 已存在的目录链接映射到 `<folder>/.<folder-name>.md`，因此 `(folder)` 与
  `(folder/.folder.md)` 使用同一打开和锚点跳转路径；隐藏笔记缺失时两者都返回
  Missing，不创建文件。目录名以文件系统实际类型判断；其他已存在文件也作为本地
  链接目标，打开时强制 Source，二进制/非法 UTF-8 报错。
- 本地路径没有 `#` 时显示文件建议：工作区递归索引（2000 条目上限）、无工作区时
  当前文档目录、打开标签与最近文件合并去重。建议包含已存在、可读且文件名为 UTF-8
  的文件与目录；路径相对当前文档计算，必要时用 `..` 或绝对路径，并按 Markdown
  destination 编码。选择目录追加 `/` 并刷新为该目录内容，目录本身不作为最终链接
  目标；选择非 Markdown 文件时插入路径，打开时强制 Source，二进制/非法 UTF-8 报错。
  输入以 `/` 结尾时只列该目录直接项（`../` 为父目录直接项），不自动展开子目录；
  隐藏目录跳过，保留文件夹笔记默认隐藏。设置“显示文件夹笔记”可同时让文件树和
  文件建议显示 `.<folder>.md`，默认关闭。链接对话框每次打开重建索引，正文补全会话
  内缓存候选。

### 2.4 分层

| 层 | 职责 |
| --- | --- |
| `core::markdown` | destination 切分、`LinkKind`/`LinkTarget` 分类，不含 I/O |
| `core::analysis` | 标题遍历、GitHub slug、重复后缀、fragment 查找；无文件系统访问 |
| `app::link_service` | fragment percent-decode、路径解析、插入 destination 归一化、类型化错误 |
| `app::tab_manager` | 标签级一次性 `pending_anchor`，不进入会话 DTO |
| `ui_bridge` | 同文档跳转、跨文件打开后跳转、状态栏错误、复用大纲滚动逻辑 |

## 3. 备选方案

| 方案 | 结论 |
| --- | --- |
| 直接用原始标题文本做 ID | 空格、标点和大小写会导致链接无法书写，也不兼容 GitHub/Obsidian |
| 只支持同文档 `#标题` | 跨文件链接仍会“打开但不跳转”，与 P1 的 fragment 保留不一致 |
| 把锚点表直接复用 M7 大纲 | 引用块标题无法定位，且以后扩展会改变重复后缀 |
| 使用显式 `{#id}` | CommonMark 无标准语义，需要新增解析和 UI，超出 P2 |
| 打开后立即跳转 | 被 `load_active_tab` 的 0 ms 滚动恢复覆盖，实际会跳回顶部/旧位置 |

## 4. 后果

- 标题文本改变会使旧链接失效；这是基于文本生成 ID 的固有限制。
- Unicode 组合字符未做 NFC/NFD 归一化；组合标记可能被 slug 规则删除。
- 只有 Markdown 标题可被锚定；HTML、脚注、图片标题和显式 ID 不在范围。
- 标题中的行内 HTML 标签作为纯文本参与 slug，可能与 GitHub 的渲染结果不同。
- Source 模式仍不提供链接命中，与 P1 一致。
- 锚点计算在点击时基于当前文档内容；不会缓存过期的大纲数据。
