# P7 Wysiwyg 本地图片显示（第一/第二阶段）

| 项目 | 内容 |
| --- | --- |
| 状态 | 第一阶段**实现完成、待验收**（历史 Windows GUI 截图冒烟完成，项目所有者视觉/交互复核待定）；第二阶段（粘贴图片文件到 `assets/`，2026-11-22）**实现完成、待验收**（自动化门禁通过，当前平台 GUI 手工验收待定） |
| 阶段 | v0.3+ 候选任务（不阻塞 v1.0） |
| 依赖 | W1/W2/W3、M5 Markdown 模型、M8 标签路径上下文 |
| 验收方式 | 核心/服务/bridge 测试 + 当前平台 GUI 截图与手工脚本 |
| 关联决策 | ADR-0006（自定义富文本、无 WebView） |

> 目标：把独立图片块 `![alt](local.png)` 从“只读 Markdown 源文本占位”
> 升级为按文档目录解析的本地缩略图；缩略图是未激活渲染，光标进入图片行后
> 显示并可编辑原始 Markdown，离开后恢复缩略图。行内图片、自然尺寸、刷新、
> 插入/拖放和远程图片不在第一阶段范围内。第二阶段（2026-11-22）增加从
> 文件管理器复制图片文件后粘贴到 `assets/` 的插入路径（方案 B）。

## 1. 实现结果

- `core::markdown::Block::Image` 保留 `alt`、`destination`、`title`、
  `raw_destination` 和源范围；core 只保存字符串，不访问文件系统。
  `raw_destination` 用于 CommonMark 解码改变 Windows 反斜杠路径时回退，
  例如 `C:\tmp\.hidden\a.png` 中的 `\.` 会被解码成 `.`。
- 新增 `app::image_service`：
  - 相对路径按当前 `.md` 文件目录解析，绝对本地路径也允许；绝对路径不要求
    Markdown 文件已保存；
  - 绝对 Windows drive 路径先尝试 CommonMark 解码结果，缺失时按原始 source
    路径重试，修复 `\.`/`\#` 等被当作 Markdown 转义的分隔符；
  - 拒绝 `http(s)`、`data:`、`file:` 等 URI scheme、UNC/设备路径和 NUL；
  - 解码 Markdown 的 `%XX` 路径字节（空格/CJK）；
  - 仅接受普通文件，单文件上限 16 MB；
  - 返回类型化错误，不读取或改写 Markdown。
- `WysiwygLayout::Row` 携带 `ImageInfo` 纯数据；独立图片行固定 180 px 高，
  不随编辑器字号缩放，不把 Markdown 目标路径计入横向内容宽度。
  当 CommonMark 把 image-only 行折叠进相邻段落（例如链接行下一行直接写
  `![alt](path)`、中间没有空行）时，`StyledRun` 的 inline image 信息仍让该行
  按本地图片行显示；正文中与文字混排的图片仍保持 Markdown 源文本。
- `ui_bridge` 按文档作用域缓存解码后的 `slint::Image`：
  - 最多 8 项、32 MB 编码字节、32 MP 解码像素；
  - 文档路径变化（切换标签、Save As）时清空，避免跨文档缩略图泄漏；
  - 解析/解码失败缓存为占位错误，不反复访问磁盘。
- Slint 行 UI 使用 `ImageFit.contain` 显示本地图片；图片行背景与编辑器一致，
  不再显示只读底色和左侧警告条；缺失、远程、损坏、超大文件降级为带 alt、
  错误原因和“点击此行编辑 Markdown”提示的占位卡片。
- 图片行不是只读占位：未激活时显示缩略图/占位卡片；点击或光标进入后显示原始
  Markdown 源码，可直接输入、删除、Enter、Backspace、格式化、链接和查找替换，
  离开后若仍解析为独立图片则恢复缩略图。图片源编辑触发完整 Markdown 重解析，
  表格/HTML/front matter 仍保持只读。2026-11-19 follow-up：从图片下一行按
  Backspace 跨过图片行结尾不再弹出只读错误；图片字节只在用户实际编辑时改变。

## 2. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| P7-AC1 | 独立图片块按相对文档目录显示本地图片；绝对路径（`C:/...`、`C:\...`、尖括号空格、百分比编码）也可显示；列表/引用内的独立图片使用相同行高和缩进；紧跟链接行、无空行的 image-only 行同样显示为本地图片 | 布局/bridge 测试 + GUI 截图 |
| P7-AC2 | 远程 URL、`data:`、`file:`、UNC/设备路径不加载；缺失/损坏/超大文件显示 alt 占位和错误提示 | `image_service` + bridge 测试 + GUI |
| P7-AC3 | 切换文档或 Save As 后不显示上一个文档的图片缓存 | bridge 缓存测试 + 手工 |
| P7-AC4 | 图片行可在 Wysiwyg 直接编辑，Source 仍可编辑；保存/重开 Markdown 字节与结构符合编辑结果 | 控制器/往返测试 |
| P7-AC5 | 固定 180 px 图片行不破坏光标、选区、滚动锚点和 IME 几何 | 布局测试 + 手工复核 |
| P7-AC6 | 图片按可见行懒加载；缓存上限为 8 项/32 MB 编码/32 MP 解码；1 MB 文档滚动无明显卡顿 | host 测试 + 手工性能记录 |
| P7-AC7 | Windows/macOS/Linux 路径、大小写和 scheme 规则一致；非 UTF-8 路径留待后续 | `image_service` 测试 + 三平台复核 |
| P7-AC8 | 图片行背景与编辑器一致、无左侧只读警告条；点击图片行显示原始 Markdown 源码（居中显示）并可直接编辑，离开后恢复缩略图 | bridge 测试 + GUI 截图 |
| P7-AC9 | 图片下一行按 Backspace 可删除行边界并进入/合并图片行，不再出现只读占位错误；输入、删除、Enter、格式化和查找替换对图片行生效 | core/控制器测试 + GUI 手工 |

## 3. 手工验收脚本

1. 准备 `note.md` 与同目录 `image.png`，内容包含 `![图片](image.png)`；
   打开后在 Wysiwyg 中看到缩略图，切换 Source 看到原始 Markdown。
2. 在同一文档加入 `![缺失](missing.png)`、`![远程](https://example.com/a.png)`；
   两者显示占位而非空白图片，错误原因可读。
3. 点击图片行，确认显示原始 Markdown；输入、删除、格式化、Enter 和从下一行
   Backspace 都能修改图片行，且不再出现“只读占位”错误；离开后缩略图恢复。
4. 保存、关闭、重开：图片再次显示，`git diff`/字节比较无变化。
5. 打开另一个目录中的文档，确认不显示上一个文档的同名相对图片。
6. 在 1 MB Markdown 中滚动、打开含普通 PNG 的文档，记录滚动/首次加载耗时。
7. 使用当前平台截图脚本（Debian/KDE Wayland：`scripts/capture-window.sh <输出> [延迟毫秒]`；
   Windows：`spikes/capture-window.ps1`）截图，并按 M8.5 基线检查
   800×600/150%/200% 下的行高、滚动和占位布局。

## 4. 不包含（第一阶段）

- 行内图片 `text ![alt](a.png) text`；仍为可编辑的普通 Markdown 源文本；
- 自然尺寸、缩放、拖放、图片刷新（粘贴已在第二阶段支持，仅限文件管理器复制的
  图片文件）；
- 远程图片、`data:` URI、HTML `<img>`、WebView；
- 非 UTF-8 路径、图片标题的专门 UI；
- 该任务不改变 W1/W2/W3/M9 的已完成/待验收状态，也不进入 v1.0 发布门禁。

## 5. 第二阶段：粘贴图片文件到 `assets/`（2026-11-22 实现完成、待验收）

> 方案 B：从文件管理器复制图片文件后，在 Wysiwyg/Source 中粘贴，图片复制到
> 文档同目录的 `assets/`，插入相对路径 `![文件名](assets/文件名.png)`。

### 5.1 实现结果

- 剪贴板读取仍只在 `ui_bridge::wysiwyg::paste`：先读 `arboard` 文件列表，
  有受支持图片时走图片粘贴，否则回退原有文本粘贴（`get_text`）。
- 新增 `app::image_paste`（唯一实现）：
  - `split_image_files` 按扩展名（大小写不敏感）分出图片与被忽略文件；
  - 支持 `png/jpg/jpeg/gif/webp/bmp/ico/svg`；
  - 校验存在、普通文件、单文件 ≤16 MB（复用
    `image_service::MAX_IMAGE_FILE_BYTES`）、文件名 UTF-8；
  - 所有源先校验，再创建 `assets/` 并逐个复制；任一复制失败删除本次已复制
    文件（空 `assets/` 一并删除），不修改 Markdown；
  - 重名生成 `photo-2.png`、`photo-3.png`；已在 `assets/` 内的图片直接复用；
  - Markdown 目标对空格、括号、`#`、`%`、`:`、反斜杠等 ASCII 特殊字符做
    百分号编码，非 ASCII 文件名保持可读；`image_service` 解码回同一路径；
  - alt 取文件名 stem，转义 `\`/`[`/`]`；
  - 多张图片按剪贴板顺序生成独立图片块，中间空一行；
  - `isolate_block` 在插入点与文字同处一行时自动补 `\n\n`，保证图片独立成段
    （图片缩略图只对独立行渲染）。
- `file_service::copy_file_to_new` 使用 `create_new`，绝不覆盖既有文件；
  失败时删除半成品。
- 未保存文档、只读块、表格单元格在复制前拒绝并给出提示；非图片文件忽略，
  有忽略项时在状态栏提示“已粘贴 N 张图片，已忽略 M 个非图片文件”。
- 整段 Markdown 一次插入，沿用 `EditKind::Paste`，一次撤销；撤销不删除
  `assets/` 中的文件。
- 粘贴成功后清空文档作用域图片缓存；已按缺失缓存过的 destination 在文件复制
  完成后会重新加载，而不是继续显示旧占位。
- core 修复：空白行首次插入 `![` 文本时不再走本地增量编辑（该路径只重建
  plain spans，会丢失图片元数据），改为全量解析重建。

### 5.2 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| P7P-AC1 | 已保存文档中粘贴一张文件管理器复制的 PNG：图片复制到同目录 `assets/`，Wysiwyg 显示缩略图，Source 显示 `![photo](assets/photo.png)`；在文字中间粘贴时会自动补空行并独立成段 | 单元/解析测试 + GUI 手动 |
| P7P-AC2 | 复制多张图片后粘贴：按顺序插入多个独立图片行，中间空行，一次撤销全部移除 | 单元测试 + GUI 手动 |
| P7P-AC3 | 同名图片再次粘贴：新文件为 `photo-2.png`，不覆盖既有 `assets/photo.png` | 单元测试 + GUI 手动 |
| P7P-AC4 | 文件名含空格/中文/括号/`#`/`%`：插入的百分号编码 destination 能被 `image_service` 解析回复制后的文件 | 单元测试 + GUI 手动 |
| P7P-AC5 | 未保存文档粘贴图片：提示“请先保存文档”，不创建 `assets/`、不修改文档 | 单元/桥接提示 + GUI 手动 |
| P7P-AC6 | 图片粘贴在只读块或表格单元格：分别给出只读/表格提示；文档与 `assets/` 不变 | 单元/手动 |
| P7P-AC7 | 粘贴失败（超 16 MB、缺失、`assets` 是文件、非 UTF-8 文件名）：类型化提示，无部分文件，无文档改动 | 单元测试 + GUI 手动 |
| P7P-AC8 | 剪贴板同时含图片文件与非图片文件：只粘贴图片，忽略项有提示；纯文本剪贴板粘贴行为不变 | 单元测试 + GUI 手动 |
| P7P-AC9 | 已在 `assets/` 中的图片直接粘贴：不产生 `-2` 副本，插入相对路径 | 单元测试 |
| P7P-AC10 | 粘贴后的 Markdown 可往返保存/重开；再次打开文档图片仍显示；删除原始来源不影响 `assets/` 副本 | 往返测试 + GUI 手动 |

### 5.3 手工验收脚本

1. 新建并保存 `note.md`；在文件管理器中复制 `photo.png`，在 Wysiwyg 中粘贴；
   确认出现缩略图，且 `note.md` 同目录新增 `assets/photo.png`。
2. 切到 Source：内容只有 `![photo](assets/photo.png)`；保存、关闭、重开，
   缩略图与源文本保持。
3. 再次粘贴 `photo.png`：生成 `assets/photo-2.png`，原文件字节不变。
4. 复制名称为 `我的 图片 (1).png` 的图片粘贴：确认 Source 为百分号编码路径，
   Wysiwyg 正常显示。
5. 一次复制两张图片和一个 `.txt`：确认插入两张图片、状态栏提示忽略了非图片；
   按一次 `Primary+Z` 全部撤销，`assets/` 中文件保留。
6. 在未保存的 `Untitled` 中粘贴图片：确认提示先保存，且磁盘上不出现 `assets/`。
7. 在表格单元格、raw HTML 只读块、只读标签中粘贴图片文件：确认分别被拒绝，
   文档未改变。
8. 复制普通文本后 `Primary+V`：确认文本粘贴、撤销、表格单元格粘贴行为与之前一致。
9. 用 `scripts/capture-window.sh` 截取粘贴后的缩略图、占位和拒绝提示，证据注明
   Debian 13 / KDE Wayland。

### 5.4 不包含（第二阶段）

- 剪贴板位图/截图直接粘贴（需要位图编码与落盘策略）、拖放插入、远程图片；
- 表格单元格内图片、图片尺寸/缩放、refresh；
- `assets/` 目录重命名/移动后的引用迁移、孤儿图片自动清理；
- 非 UTF-8 文件名；
- 撤销时删除已复制的 `assets/` 文件；
- 项目级/可配置的 assets 目录名（固定 `assets`）。
