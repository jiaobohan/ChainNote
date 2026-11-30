# P2 文档内标题锚点

| 项目 | 内容 |
| --- | --- |
| 状态 | **已完成**（2026-11-30 项目所有者当前平台 GUI 手工验收通过；无截图，证据见 [`doc/evidence/P2-in-document-anchors/`](../evidence/P2-in-document-anchors/README.md)） |
| 阶段 | v1.0 候选任务（项目所有者 2026-11-29 确认 GitHub 风格并支持跨文件） |
| 依赖 | P1 本地 Markdown 链接、M7 标题/源范围、M8 多标签路径上下文 |
| 验收方式 | core/app 单元与集成测试 + UI 桥接静态接线 + 当前平台 GUI 手工脚本 |
| 关联决策 | [ADR-0016](../decisions/ADR-0016-heading-anchors.md) |

> 目标：让 `[标题](#section)` 和 `[标题](notes/a.md#section)` 在 Wysiwyg 中滚动到
> 对应标题；标题 ID 采用 GitHub 风格 slug，重复标题使用 `-1`/`-2`。P2 不实现显式
> ID、HTML 锚点、脚注/Wiki 链接或 Source 模式链接命中。

## 1. 范围

### 1.1 本路标交付

- `core::analysis`：
  - 共享标题遍历；大纲继续排除引用块标题，锚点包含引用块标题；
  - `HeadingAnchor { id, text, level, source_start }`；
  - GitHub 风格 `slugify_heading`，小写、空白转 `-`、保留 Unicode 字母/数字/
    CJK/`_`/`-`、删除其他标点；
  - 重复标题按文档顺序追加 `-1`、`-2`，空标题跳过；
  - `resolve_anchor` 归一化 fragment 并返回源偏移，`#` 返回文档顶部；
  - `anchor_offset` 在点击时按需解析当前文档，不把 slug 生成加入防抖的大纲/字数
    刷新。
- `core::markdown`：
  - `LinkKind::Anchor`；
  - `LinkTarget.fragment` 保存原始 fragment；
  - `split_fragment` 成为唯一的字面 `#` 切分实现；
  - `#heading`/`#` 分类为 Anchor，`a.md#heading` 保持 Local 并保留 fragment。
- `app::link_service`：
  - `ResolvedLocalLink { path, fragment }`；
  - fragment percent-decode、控制字符校验与类型化错误；
  - 本地链接与纯锚点的插入 destination 都归一化为 GitHub slug；
  - 路径中的 `%23` 不被当作 fragment。
- `app::tab_manager`：
  - 标签级一次性 `pending_anchor`，不进入会话/恢复 DTO；
  - `set_pending_anchor` / `take_active_pending_anchor`。
- `ui_bridge`：
  - `jump_to_anchor` 与大纲跳转共用 `jump_to_source_offset`；
  - `load_active_tab` 优先消费 pending anchor，跳过保存滚动位置恢复；
  - `open_node_path_at` 支持打开/激活目标后跳转；外部修改冲突时不跳转；
  - Wysiwyg 的 Ctrl/Cmd+Click、右键打开、鼠标中键自动支持 Anchor；
  - 缺失锚点只在状态栏提示，不改变选区/视口/文档；
  - 链接地址框包含 `#` 时列出标题与 `#锚点`，支持点击、`↑`/`↓`、`Enter` 填入，
    并按标题文字或锚点过滤；空前缀使用当前文档，`notes/a.md#` 读取目标 Markdown
    文件（已打开标签优先，否则磁盘）。
  - Wysiwyg 正文输入 `[文字](` 后输入 `#` 时，在光标附近显示同一标题建议；选择
    只替换目标 token，保留路径前缀；代码块/代码 span、只读预览和 Source 模式不显示。
  - 标题表按目标在首次需要时生成并缓存，不随每个按键重新解析文档。
  - 设置“显示文件夹笔记”默认关闭；开启后文件树和文件建议显示保留笔记
    `.<folder>.md`，关闭后隐藏；修改立即刷新文件树。
  - 本地路径没有 `#` 时提示可选文件：工作区递归扫描（上限 2000）、
    当前文档目录（无工作区时）、打开标签和最近文件；选择后插入相对当前文档的
    编码路径，正文和链接对话框共用同一候选过滤。建议列表包含目录和非 Markdown
    文件；目录追加 `/` 并刷新内容，非 Markdown 文件可选中并在打开时强制 Source。
    输入以 `/` 结尾的目录时只列该目录的直接项，`../` 只显示父目录直接项。
- 中英文错误文案；`tests/i18n_catalog.rs` 继续通过。
- 固定夹具 `fixtures/markdown/anchors.md` 与 `anchors-target.md`。

### 1.2 明确不做

- `{#custom-id}`、HTML `<a name>`、Pandoc/kramdown 显式 ID。
- 脚注、Wiki 链接、块引用以外的自定义锚点。
- 外部 URL fragment 的校验或应用内跳转；仍交给系统浏览器。
- Source 模式链接命中。
- Unicode NFC/NFD 归一化；标题文本改变后的旧链接迁移。
- 缺失文件创建或跨文件非标题锚点；目录作为文档链接只映射到隐藏文件夹笔记，不把
  目录本身交给系统程序。非 Markdown 文件只打开 UTF-8 内容，二进制/非法编码报错。
- 非 Markdown 文件可在建议中选择并在打开时强制 Source；非 UTF-8 文件名跳过。目录
  仅用于浏览，不插入为链接目标。隐藏目录跳过；保留文件夹笔记 `.<folder>.md` 默认
  隐藏，可在设置开启；不递归跟随符号链接。
- 正文补全不做完整 Markdown 上下文解析；未闭合但包含 `](` 的普通文本可能被识别。

## 2. 数据流

```text
Markdown source
  -> core::markdown::classify_link
       #heading            -> Anchor + raw fragment
       a.md#heading        -> Local + raw fragment
       https://x#fragment  -> External（fragment 交给浏览器）
       unsafe              -> 拒绝，保留源码
  -> app::link_service
       percent-decode fragment + 路径解析
       -> ResolvedLocalLink { path, fragment }
  -> ui_bridge::wysiwyg::open_link
       Anchor -> decode + analysis::anchor_offset -> jump_to_source_offset
       Local  -> open_node_path_at(path, fragment)
                    -> Tab.pending_anchor
                    -> load_active_tab 消费 pending
                    -> 0 ms 后 jump_to_source_offset
                         -> heading row + scroll_top_for_row
```

| 层 | 位置 | 职责 |
| --- | --- | --- |
| 分类 | `src/core/markdown/model.rs` | `LinkKind`/`LinkTarget`/`split_fragment`，无 I/O |
| 锚点 | `src/core/analysis.rs` | 标题遍历、slug、重复后缀、fragment 查找 |
| 解析 | `src/app/link_service.rs` | percent-decode、路径解析、插入归一化、错误 |
| 标签 | `src/app/tab_manager.rs` | 一次性 pending anchor |
| UI 跳转 | `src/ui_bridge/mod.rs` | `jump_to_source_offset`、`load_active_tab`、`open_node_path_at` |
| UI 分流 | `src/ui_bridge/wysiwyg.rs` | Anchor/Local/External 分流与状态栏错误 |

## 3. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| P2-AC1 | 标题锚点使用 GitHub 风格 slug：小写、空白转 `-`、保留 CJK/字母/数字/`_`/`-`、删除标点；重复标题按文档顺序得到 `-1`/`-2`；空标题跳过 | `core::analysis` 单元测试 |
| P2-AC2 | 引用块标题生成锚点，front matter 伪标题不生成；M7 大纲仍排除引用块标题；锚点源偏移有效 | `core::analysis` 单元测试 |
| P2-AC3 | `#heading`/`#` 分类为 `Anchor`；`a.md#heading` 为 `Local` 且保留完整 destination 与 raw fragment；危险协议/UNC 继续拒绝 | `core::markdown` 单元测试 + `tests/p2_in_document_anchors.rs` |
| P2-AC4 | fragment 先 percent-decode，再用同一 slug 规则归一化；`#Hello%20World`、`#hello-world` 命中同一标题；非空但归一化为空的 fragment 找不到 | `core::analysis`/`app::link_service` 测试 |
| P2-AC5 | 跨文件链接返回目标路径和解码后的 fragment；目标必须是已存在的 Markdown 文件；未保存相对链接保持 P1 提示 | `app::link_service` + `tests/p2_in_document_anchors.rs` |
| P2-AC6 | 链接插入对话框接受 `#标题`，写入 `#slug`；本地链接 fragment 同样归一化；空格/标点不会破坏 bare destination | `editor_controller` + `tests/p2_in_document_anchors.rs` |
| P2-AC7 | 同文档 Ctrl/Cmd+Click、右键打开、中键跳转到标题；找不到锚点时状态栏提示且选区/视口/文档不变 | `tests/p2_in_document_anchors.rs` 静态接线 + GUI |
| P2-AC8 | 跨文件链接打开/激活目标标签后跳转；已打开标签不重复；外部修改冲突时不跳到旧内容 | `TabManager` pending 测试 + UI 静态接线 + GUI |
| P2-AC9 | `load_active_tab` 在 pending anchor 时跳过保存滚动恢复，使用 0 ms 后跳转；大纲跳转复用同一滚动实现 | UI 静态接线 + GUI |
| P2-AC10 | 只读预览仍可跳转；Source 模式保持源码显示且不命中链接；P1 外部链接确认、本地打开、图片解析无回归 | 现有测试套件 + GUI |
| P2-AC11 | 链接地址框输入 `#` 显示当前文档标题列表（标题 + `#锚点`），继续输入按标题/锚点过滤；点击或 `↑`/`↓` + `Enter` 填入 `#slug`；非 `#` 开头地址隐藏列表；标题表在首次需要时生成并缓存 | `core::analysis::heading_matches` 单元测试 + UI 静态接线 + GUI |
| P2-AC12 | Wysiwyg 正文输入 `[文字](` 后输入 `#`，在光标附近显示标题；空目标前缀使用当前文档，`notes/a.md#` 读取目标 Markdown（打开标签优先，其次磁盘）；点击/`↑`/`↓`/`Enter` 替换目标，`Esc` 关闭；代码块/代码 span、只读预览和 Source 模式不显示 | `core::markdown::link_destination_at` 单元测试 + UI 静态接线 + GUI |
| P2-AC13 | 标题建议列表较长时，`↑`/`↓` 切换选中项会把该行完整滚入可视区域；当前滚动位置已能完整显示时不改变滚动 | 共享 `LinkHeadingList` 组件静态接线 + GUI |
| P2-AC14 | 链接地址/正文输入本地路径（无 `#`）时提示可选文件、非 Markdown 文件和目录；来源为工作区/当前目录、打开标签和最近文件；目录选中后追加 `/` 并刷新内容，文件选中后插入相对路径并编码；过滤支持相对路径、文件名和绝对路径；以 `/` 结尾时只列该目录直接项（`../` 为父目录直接项） | `folder_tree::collect_link_entries`/`collect_link_entries_in_dir`、`local_path::relative_path_text`、`filter_file_candidates`、`link_candidate_for_path` 单元测试 + UI 静态接线 + GUI |
| P2-AC15 | `(folder)`/`(folder/)` 与 `(folder/.folder.md)` 打开同一隐藏文件夹笔记；fragment 可继续跳转；隐藏笔记缺失时两者都返回 Missing；普通非 Markdown 文件按 P2-AC17 打开；链接插入接受已存在目录 | `link_service` 单元测试 + `editor_controller`/`tests/p2_in_document_anchors.rs` + GUI |
| P2-AC17 | 链接对话框和正文建议可选择任意已存在文件；非 Markdown 文件打开时强制 Source；二进制/非法 UTF-8 返回类型化错误；非 Markdown 文件插入编码路径 | `link_service`/`editor_controller` 测试 + `ui_bridge` 静态接线 + GUI |
| P2-AC16 | 设置“显示文件夹笔记”默认关闭，可持久化；开启后文件树和文件建议显示 `.<folder>.md`，关闭后隐藏；切换后文件树立即刷新 | `FolderTree::show_folder_notes`、设置 DTO/往返、UI 静态接线 + GUI |

## 4. 手工验收脚本（当前平台 Debian 13 / KDE Wayland）

准备：打开 `fixtures/markdown/anchors.md`，保持 Wysiwyg 模式；`anchors-target.md`
与它位于同一目录。

1. Ctrl+Click “同文档” → 滚动到 `# P2 锚点示例`，光标位于该标题；状态栏无错误。
2. Ctrl+Click “编码标题” → 滚动到 `## Hello, World!`；Ctrl+Click “重复标题”
   和“第二个重复” → 分别到第 1、2 个重复标题。
3. Ctrl+Click “跨文件” → 新标签打开 `anchors-target.md` 并滚动到“目标章节”；
   再次点击 → 激活已有标签，标签数不增加。
4. Ctrl+Click “跨文件编码” → 打开目标文件并滚动到 `## Hello, World!`。
5. Ctrl+Click “缺失锚点” → 状态栏显示找不到标题锚点；当前选区、滚动位置和文档
   内容不变。
6. 在目标文档点击“返回示例” → 激活 `anchors.md` 并回到 `# P2 锚点示例`。
7. 打开链接对话框，在地址框输入 `#` → 列出当前文档标题和 `#锚点`；点击第 2 个
   “重复标题”项（或继续输入 `#重复` 后按 `↓`、`Enter`）→ 地址变为
   `#重复标题-1`；再按 `Enter` 确认，保存重开后仍可跳到第 2 个重复标题。继续
   输入 `#hello` → 列表只剩 `#hello-world`；输入 `anchors-target.md#` → 列出目标
   文件标题；输入 `missing.md#` → 列表隐藏。
8. 在正文末尾输入 `[标题](` 后输入 `#` → 光标附近列出当前文档标题；点击或
   `↓` + `Enter` 选择 `#hello-world` → 目标 token 变为 `#hello-world`，列表关闭；
   删除回 `#` 后可再次打开列表。
9. 输入 `[目标](anchors-target.md#` → 列出 `anchors-target.md` 的标题；选择
   `#目标章节` 后目标变为 `anchors-target.md#目标章节`，路径前缀保留。
10. 在正文输入 `[文件](anchors` → 提示 `anchors-target` 等 Markdown 文件；
    选择后插入相对路径。链接对话框输入同一路径 → 出现相同文件建议。
11. 在子目录文档中输入 `../` → 显示父目录直接文件和目录；选择 `other` 目录后
    地址变为 `../other/`，列表刷新为其中的 `note.md`；输入 `./` → 只显示当前目录
    直接项，不显示子目录中的文件。
12. 在标题多于 4 行的服务/文件中连续按 `↓` → 选中行始终完整可见，列表自动
    向下滚动；再按 `↑` → 选中行回到视口内，列表随之上滚。
13. 在 `anchors.md` 中点击 `> ## Quoted Heading` 的锚点 → 能跳到引用块标题；
    大纲面板不显示该引用标题（M7 行为不变）。
14. 开启只读预览后点击锚点 → 仍可跳转，文档不变。
15. Ctrl+Click “文件夹文档” → 打开 `folder-doc/.folder-doc.md`；等价于直接链接
    `folder-doc/.folder-doc.md`。缺失笔记的两个写法都提示目标不存在。
16. 设置开启“显示文件夹笔记” → 文件树和链接文件建议出现 `.<folder>.md`；
    关闭后消失。文档节点模式仍可用文件夹行打开同一笔记。
17. 链接对话框/正文输入 `notes.txt` → 文件建议可选择；选中后链接可点击，目标在
    新标签以 Source 打开；二进制或非法 UTF-8 文件提示错误。
18. 切换到 Source 模式 → 锚点按源码显示，不触发打开或滚动；外部链接确认、
    缺失文件提示保持 P1 行为。

结果逐项记录为通过/失败/不适用；无肉眼可见回归时不要求截图。

## 5. 自动化测试清单

- `src/core/analysis.rs`：
  - `heading_anchors_use_github_style_slugs_and_duplicate_suffixes`
  - `heading_anchors_include_quoted_and_nested_headings_but_skip_front_matter`
  - `resolve_anchor_normalizes_fragments_and_handles_the_top`
- `src/core/markdown/model.rs`：
  - `link_classification_separates_external_local_and_unsafe`
  - `link_destination_at_recognizes_incomplete_and_complete_anchor_links`
  - `link_destination_at_handles_escapes_images_and_plain_text`
- `src/app/folder_tree.rs`：
  - `collect_markdown_files_finds_nested_notes_and_skips_other_files`
  - `collect_markdown_files_in_dir_lists_only_direct_children`
  - `show_folder_notes_lists_the_reserved_root_note`
- `src/app/local_path.rs`：
  - `relative_path_text_handles_same_parent_and_above`
- `src/ui_bridge/wysiwyg.rs`：
  - `suggestion_target_resolves_current_and_cross_file_markdown`
  - `file_candidates_filter_relative_and_absolute_queries`
  - `directory_candidates_keep_a_trailing_slash`（含非 Markdown 文件可链接）
- `ui/app-window.slint`：共享 `LinkHeadingList` 的选中行滚动跟随静态接线。
- `src/app/link_service.rs`：
  - `folder_links_map_to_the_hidden_folder_note_and_keep_fragments`
  - `folder_destinations_are_accepted_when_the_directory_exists`
  - `non_markdown_files_are_valid_link_targets`
  - `fragments_are_decoded_and_opening_the_file_keeps_them_for_the_jump`
  - `prepare_encodes_unsafe_destination_bytes_and_keeps_fragments`
  - `error_messages_are_user_facing`
- `tests/p2_in_document_anchors.rs`：
  - `github_style_slugs_cover_cjk_emphasis_duplicates_and_empty_headings`
  - `anchors_include_quoted_headings_but_skip_front_matter`
  - `fragment_lookup_decodes_percent_escapes_and_normalizes_case`（含 `heading_matches`）
  - `anchor_and_cross_file_fragments_are_classified_without_losing_the_destination`
  - `cross_file_fragment_resolution_returns_path_and_decoded_fragment`
  - `link_dialog_accepts_anchor_only_and_normalizes_local_fragments`
  - `link_dialog_accepts_existing_folder_document_targets`
  - `wysiwyg_exposes_anchor_links_and_cross_file_fragments`
  - `pending_anchor_is_one_shot_and_follows_the_target_tab`
  - `ui_bridge_routes_anchor_jumps_after_the_tab_loads`
  - `link_dialog_heading_suggestions_are_wired`
  - `inline_link_destination_recognizes_incomplete_anchor_syntax`
  - `editor_inline_link_suggestions_are_wired`
- `tests/p1_local_links.rs`：anchor 分类、`ResolvedLocalLink.path` 与 UI 接线更新。
- `tests/markdown_model.rs`：fixture 安全性覆盖 `LinkKind::Anchor`。

## 6. 证据与限制

- 自动化证据：`doc/evidence/P2-in-document-anchors/`。
- 状态与验收记录只维护在 `doc/roadmap.md`。
- 已知限制同步到 `doc/known-limitations.md` 第 3 节；用户操作同步到
  `doc/user-guide.md` 第 3、4 节。
- 文本生成 ID 的固有限制：改标题会使旧链接失效；不做显式 ID、Unicode 归一化
  或非 Markdown 目标锚点。
