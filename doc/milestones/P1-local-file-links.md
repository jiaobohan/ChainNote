# P1 相对路径 / 本地 Markdown 链接

| 项目 | 内容 |
| --- | --- |
| 状态 | **已完成**（2026-11-30 项目所有者当前平台 GUI 手工验收通过；无截图，证据见 [`doc/evidence/P1-local-file-links/`](../evidence/P1-local-file-links/README.md)） |
| 阶段 | v1.0 候选任务（项目所有者 2026-11-28 确认进入实现） |
| 依赖 | M5 Markdown 模型、M8 多标签路径上下文、P7 本地路径解析经验、W4 只读预览 |
| 验收方式 | core/app 单元与集成测试 + 源码静态检查 + 当前平台 GUI 手工脚本 |
| 关联决策 | [ADR-0015](../decisions/ADR-0015-local-file-links.md) |

> 目标：让 Wysiwyg 中的 `[其它笔记](notes/a.md)`、`../notes/a.md` 和绝对 Markdown
> 路径在应用内打开；缺失文件、危险协议给出类型化提示。P1 只覆盖 Markdown；
> P2 扩展目录映射和其他已有文件 Source 打开，不做锚点或缺失文件自动创建。

## 1. 范围

### 1.1 本路标交付

- `core::markdown::classify_link`：把链接分为 `External`（http/https/mailto）和
  `Local`（无 URI scheme 的路径）；`#标题`、`file:`、`javascript:`、`data:`、
  UNC/协议相对路径继续拒绝。
- `StyledRun.link`、`StyleSpan.url`、`WysiwygLayout::link_at` 携带
  `LinkTarget { destination, kind }`；Wysiwyg 的命中、hover、右键菜单和链接编辑
  对本地链接生效。
- `app::link_service`：
  - 按文档目录解析相对路径，绝对路径直接使用；
  - 允许 `..` 越出文档目录/工作区；
  - 只接受已存在的普通 `.md`/`.markdown`/`.mdown`（大小写不敏感）；P2 起目录
    映射到隐藏文件夹笔记，见 P2 里程碑；
  - 支持 `%20`/CJK/`%23` 解码，`#fragment` 在 P1 打开文件时不影响路径；P2 起
    保留并跳到对应标题；
  - 拒绝 `file:`、其他 scheme、UNC/设备路径、NUL/控制字符；
  - 相对链接要求文档已保存。
- `app::local_path`：图片与链接共用的 percent 编解码、UNC/设备/URI scheme 检测、
  词法 `.`/`..` 归一化和 Markdown destination 编码；`image_service`/`image_paste`
  改为复用，避免第二份实现。
- `ui_bridge::wysiwyg::open_link`：外部链接保持确认对话框；本地 Markdown 链接直接
  调用 `open_node_path`，已打开目标激活标签，未打开目标新建标签，不弹确认。
- 中键：`row-middle-clicked` 回调与 `handle_row_middle_click` 只在链接上调用
  `open_link`；普通文本上的中键不粘贴、不移动光标。双击仍保持选词。
- `EditorController::apply_link`：插入/编辑链接时接受本地 Markdown 路径，生成
  percent-encoded bare destination；P1 仍拒绝非 Markdown 和危险协议，P2 扩展
  已存在文件。
- 中英文错误文案（`app::i18n`）；`tests/i18n_catalog.rs` 继续通过。
- 链接文字使用主题 accent 细下划线：普通行与表格单元格分别计算 `link-segments`，
  按 visible line/可见 span 拆分；跳过 marker、被拒绝的 destination 和 IME 替换区。
  下划线偏移按实测 ascent 推导，换字体/缩放不依赖固定像素。

### 1.2 明确不做

- `#标题` 锚点解析、滚动和标题 ID（P2）；目录链接映射到隐藏文件夹笔记也由 P2 扩展。
- 用系统默认程序打开 PDF、图片、脚本或其他非 Markdown 文件。
- 缺失文件自动创建、目录作为工作区打开。
- Source 模式的链接命中；Source 保持精确源码编辑。
- Windows 反斜杠绝对路径的 raw-destination 恢复（CommonMark 会解码 `\.` 等；
  P1 建议 `/` 或百分号编码）。
- 工作区边界限制、远程图片、HTML 脚本执行。

## 2. 数据流

```text
Markdown source
  -> core::markdown::classify_link
       External -> request_link -> 确认对话框 -> opener::open_external
       Local    -> app::link_service::resolve_local_link
                    -> 文档目录 join / 绝对路径
                    -> #fragment 与 %XX 解码（P1 只打开文件，P2 继续跳转标题）
                    -> UNC/设备/scheme/控制字符检查
                    -> Markdown 扩展名 + metadata.is_file()
                    -> ui_bridge::open_node_path
                         -> TabManager::open_node_in_new_tab
                         -> 已有标签激活 / 新标签打开 / 类型化错误
```

| 层 | 位置 | 职责 |
| --- | --- | --- |
| 分类 | `src/core/markdown/model.rs` | `LinkKind`/`LinkTarget`/`classify_link`，无 I/O |
| 模型透传 | `src/core/markdown/parse.rs`、`src/core/wysiwyg.rs` | run/span/link_at 携带分类目标 |
| 路径解析 | `src/app/link_service.rs` | 唯一本地链接解析实现 |
| 共享路径工具 | `src/app/local_path.rs` | 图片/链接共用编解码与安全检查 |
| 插入链接 | `src/app/editor_controller.rs` | 本地 Markdown destination 校验与编码 |
| UI 分流 | `src/ui_bridge/wysiwyg.rs` | 外链确认 vs 本地直接打开 |
| 打开标签 | `src/ui_bridge/mod.rs::open_node_path` | 复用外部修改检查、最近文件、焦点与布局刷新 |

## 3. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| P1-AC1 | Wysiwyg 中 Ctrl/Cmd+Click、右键“打开链接”或鼠标中键可打开 `a.md`、`./a.md`、`../notes/a.md`；已打开目标激活已有标签，未打开目标新建标签，不重复标签 | `tests/p1_local_links.rs` + `core::wysiwyg` 单元测试 + GUI |
| P1-AC2 | 绝对路径和 `..` 越出当前工作区仍可打开；路径词法归一化后用于显示和去重 | `link_service`/`local_path` 单元测试 + GUI |
| P1-AC3 | P1 只打开已存在的普通 `.md`/`.markdown`/`.mdown`；缺失、权限失败给出类型化提示，不创建文件、不调用系统 opener；P2 起目录映射隐藏笔记、其他已有文件按 Source 打开，见 P2-AC15/AC17 | `link_service` 单元测试 + `tests/p1_local_links.rs` |
| P1-AC4 | 未保存文档中的相对链接提示先保存；绝对链接不要求文档已保存 | `link_service` 单元测试 + GUI |
| P1-AC5 | `%20`/CJK/`%23` 可解析；`#fragment` 只影响 P2 的标题跳转，不改变文件目标；`file:`、`javascript:`、`data:`、编码后的 scheme、UNC/设备/NUL 被拒绝 | `link_service`/`local_path` 单元测试 |
| P1-AC6 | 链接对话框接受本地 Markdown 路径并把空格等编码为 bare destination；外部链接行为不变；危险协议拒绝；P2 起已存在非 Markdown 文件也接受 | `editor_controller` 测试 + `tests/p1_local_links.rs` + GUI |
| P1-AC7 | Wysiwyg 链接命中、hover、右键打开/复制/编辑/移除对本地链接生效；只读预览中仍可跳转；Source 不提供链接命中（记录为限制） | `core::wysiwyg`/`ui_bridge` 测试 + GUI |
| P1-AC8 | 外部链接确认、P7 图片解析、M10 标签打开/外部修改保护无回归；fmt/clippy/test/release 通过 | 现有测试套件 + 通用门禁 |
| P1-AC9 | 鼠标中键在链接上打开目标，普通文本上无操作；双击仍选词，不打开链接 | `tests/p1_local_links.rs` 静态接线 + GUI |
| P1-AC10 | 可打开链接文字下方显示 1 px accent 下划线；普通行与表格单元格均覆盖，跨行链接每行一段；marker、危险协议链接和 IME 替换区不画线；字体/缩放变化不产生明显偏移 | `ui_bridge` 单元测试 + 静态接线 + GUI 浅/深色检查 |

## 4. 手工验收脚本（当前平台 Debian 13 / KDE Wayland）

准备：打开 `fixtures/markdown/local-links.md`，保持 Wysiwyg 模式。

1. Ctrl+Click “目标”→ 新标签打开 `local-link-target.md`；再次 Ctrl+Click → 激活已有
   标签，标签数不增加。确认链接文字下方有 1 px accent 下划线，普通文本没有；
   跨行链接每行都有下划线。
2. 在“目标”上单击鼠标中键 → 与 Ctrl+Click 相同打开/激活；在普通文字上中键 → 不粘
   贴、不移动光标。双击链接文字或普通文字 → 仍选择单词，不打开。
3. Ctrl+Click “上级写法”/“编码写法”→ 打开 `headings.md`（`..` 和 `%2F` 均可用）。
4. Ctrl+Click “片段”→ 打开 `local-link-target.md`；P2 起继续滚动到对应标题。
   P1 验收只要求文件/标签正确，不要求停在顶部。
5. Ctrl+Click “不存在”→ 状态栏显示“链接目标不存在”与实际绝对路径，标签数不变。
6. Ctrl+Click “纯文本”→ 显示“链接只能打开 Markdown 文件或文档文件夹”，不启动外部程序。
7. 右键本地链接 → 菜单出现打开/复制地址/编辑/移除；“复制地址”得到原始
   Markdown destination；“编辑”预填链接对话框。
8. 在未保存的 `Untitled` 中输入相对链接并 Ctrl+Click / 中键 → 提示先保存。
9. 打开只读预览后 Ctrl+Click / 中键本地链接 → 仍可打开目标，文档内容不变。
10. 切换 Source 模式 → 链接按源码显示，不触发打开（记录为 P1 限制）。
11. 插入/编辑链接对话框输入 `local-link-target.md` 和 `my note.md` →
    文档写入 bare/`%20` destination，保存后重开仍可点击。
12. 外部 `https://example.com` 链接 → Ctrl+Click / 中键保持原有确认对话框。

结果逐项记录为通过/失败/不适用；无肉眼可见回归时不要求截图。

## 5. 自动化测试清单

- `src/core/markdown/model.rs`：`link_classification_separates_external_local_and_unsafe`。
- `src/core/markdown/mod.rs`：相对链接分类为 `Local`，危险协议仍为普通源文本。
- `src/core/wysiwyg.rs`：`link_offsets_expose_local_targets_too`。
- `src/app/local_path.rs`：percent 编解码往返、词法归一化、drive/URI/UNC 检测。
- `src/app/link_service.rs`：相对/上级/绝对/编码/片段、缺失/目录/非 Markdown、未保存、
  危险协议、插入编码。
- `tests/p1_local_links.rs`：分类、标签去重打开、未保存/非 Markdown、插入 destination、
  词法归一化、中键与下划线接线。
- `ui_bridge::wysiwyg`：`link_segments_cover_only_openable_link_text`、
  `link_segments_follow_wrapped_visual_lines`、
  `link_offset_sits_below_the_baseline_inside_the_row`、
  `table_link_segments_cover_only_link_text`。
- `tests/wysiwyg_editing.rs`：本地链接在布局中可命中，危险协议仍不可打开。
- `tests/markdown_model.rs`：fixture 中的相对链接分类为 `Local`，不视为不安全外链。

## 6. 证据与限制

- 自动化证据：`doc/evidence/P1-local-file-links/`。
- 状态与验收记录只维护在 `doc/roadmap.md`。
- 已知限制同步到 `doc/known-limitations.md` 第 3 节；用户操作同步到
  `doc/user-guide.md` 第 3 节与快捷键说明。
