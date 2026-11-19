# P7 Wysiwyg 本地图片显示（第一阶段）

| 项目 | 内容 |
| --- | --- |
| 状态 | **实现完成、待验收**（自动化门禁与 Windows GUI 截图冒烟完成；项目所有者视觉/交互复核待定） |
| 阶段 | v0.3+ 候选任务（不阻塞 v1.0） |
| 依赖 | W1/W2/W3、M5 Markdown 模型、M8 标签路径上下文 |
| 验收方式 | 核心/服务/bridge 测试 + Windows GUI 截图与手工脚本 |
| 关联决策 | ADR-0006（自定义富文本、无 WebView） |

> 目标：把独立图片块 `![alt](local.png)` 从“只读 Markdown 源文本占位”
> 升级为按文档目录解析的本地缩略图；缩略图是未激活渲染，光标进入图片行后
> 显示并可编辑原始 Markdown，离开后恢复缩略图。行内图片、自然尺寸、刷新、
> 插入/拖放和远程图片不在第一阶段范围内。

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
7. 使用 `spikes/capture-window.ps1` 截图，并按 M8.5 基线检查 800×600/150%/200%
   下的行高、滚动和占位布局。

## 4. 不包含（第一阶段）

- 行内图片 `text ![alt](a.png) text`；仍为可编辑的普通 Markdown 源文本；
- 自然尺寸、缩放、拖放/粘贴插入、图片刷新；
- 远程图片、`data:` URI、HTML `<img>`、WebView；
- 非 UTF-8 路径、图片标题的专门 UI；
- 该任务不改变 W1/W2/W3/M9 的已完成/待验收状态，也不进入 v1.0 发布门禁。
