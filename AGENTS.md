# AGENTS.md

本文件是 ChainNote 仓库的 AI/自动化代理与贡献者约定。开始修改前，先阅读：

1. `doc/README.md`（范围与架构约束）
2. `doc/roadmap.md`（路标顺序与状态）
3. `doc/verification.md`（质量门禁与证据规范）
4. 当前路标对应的 `doc/milestones/Mx-*.md`

## 1. 项目速览

ChainNote 是一个本地优先的 Markdown 桌面编辑器：

- 直接编辑 UTF-8 Markdown 源文件；
- 单文档优先，后续增加多标签、大纲、语法高亮和会话恢复；
- 不依赖云服务，不上传文档，不采集遥测；
- 禁止 WebView；WYSIWYG 使用自定义富文本，预览/编辑优先使用 Slint 原生元素。

### 技术栈

| 项目 | 当前选择 |
| --- | --- |
| 语言 | Rust 1.99.1，edition 2024 |
| UI | Slint 1.18.1 |
| 错误类型 | `thiserror` 2.x |
| Windows 原子替换 | `windows-sys` 的 `MoveFileExW` |
| 测试临时目录 | `tempfile` 3.x（dev） |
| 工程形态 | 单 Cargo package，同时提供 lib 与 bin |
| 目标平台 | Windows 10/11 x64、macOS 13+、Linux x86_64 |

当前实现状态：M0 静态 Slint 外壳与 M1 文档/文件层已完成本地 Windows 验收；M2 已完成（ADR-0001 窗口化编辑器、ADR-0002 块级预览）；M3 单文档编辑器、M4 编辑命令层、M5 Markdown 解析与实时预览均已完成（证据 `doc/evidence/M5/`；分栏预览面板已移除，解析模型保留）；WYSIWYG 为主要产品目标（ADR-0005）；架构为自定义富文本、禁止 WebView、目标 v0.2、每页 Wysiwyg/Source 切换（ADR-0006）。M6 源码高亮取消；M5.5 WYSIWYG 原型已完成并通过项目所有者真实微软拼音手工复核（证据 `doc/evidence/M5.5/`）；W1 WYSIWYG MVP 已完成并验收通过（每页 Wysiwyg/Source、光标附近标记显示、格式化/链接事务、HTML 只读占位（图片行后由 P7 升级为可编辑缩略图）、front matter 默认折叠面板（标题 + chevron）、隐藏 IME 输入桥、1 MB 性能），自动化、Windows GUI 冒烟与真实微软拼音复核均通过（证据 `doc/evidence/W1/`）；M7 导航与写作辅助已完成并验收通过（含项目所有者真实微软拼音复核；2026-11-05 修复大纲跳转抖动/定位、首个标题定位、文末方向键/回车失效与标题尾部空格光标），自动化/Windows GUI 冒烟/1 MB 分析性能通过（证据 `doc/evidence/M7/`）；M8 多标签、最近文件、会话/崩溃恢复已完成（每标签独立状态、标签栏/快捷键、原子会话、恢复快照、命令行多文件；Windows 强杀恢复冒烟通过，证据 `doc/evidence/M8/`）；M8.5 UI 打磨与鼠标光标已完成并验收通过（`ui/theme.slint`/`ui/controls.slint`、统一组件状态、鼠标光标矩阵、标签拖拽重排、800×600/150%/200% 截图与 1 MB 性能记录；证据 `doc/evidence/M8.5/`）；W2 Wysiwyg 软换行实现完成、2026-11-07 修复 IME 行抖动与字体度量近似（CJK/emoji/space 实测）、新增非等宽字体警告、修复英文行插入/删除中文的行抖动并移除 M5 分栏预览面板、待真实微软拼音续行复核（按视口宽度软换行、光标/选区/IME/大纲字节精确、宽度变化保持视口锚点、关闭后单行横向滚动；ADR-0007；证据 `doc/evidence/W2/`）；W3 Wysiwyg 表格渲染与单元格编辑实现完成、待验收（GFM 浅灰网格/透明表头/30 px 行高/列对齐/行内样式；表格右侧 16 px hover 条带居中 `+` 增列、下方 16 px 条带居中 `+` 增行，边缘不显示 `−` 删除按钮，深色圆角 tooltip；`⋯` 菜单/`Ctrl+Shift+Backspace`/`Ctrl+Shift+Delete` 删除当前行/列（hover/菜单的表头行、分隔行、仅剩一列受保护）；拖拽/Shift+点击框选矩形单元格后 `Delete`/`Backspace` 对部分选区清空选中格内容、对覆盖全部列的整行或覆盖全部非分隔行的整列删除结构，表头整行提升下一表体行为新表头、整表框选或表格内 `Ctrl+A` 选中整表后删除整表（一次撤销，保留管道/padding/对齐行/未选中字节；分隔行/仅剩一列时退化为清空）；单元格可直接点击编辑，活动单元格显示原始标记、点击可见文字跳过标记，支持光标/选区/IME/Tab/Enter/箭头、`|` 转义、行内格式/链接/查找替换/撤销/保存；跨格选区支持复制；部分选区 `Delete` 清空，整表体行/整列 `Delete` 删除结构；2026-11-11 自动换行开启时每张表维护独立底部横向滚动条与偏移（拖动/横向滚轮/`Shift+滚轮` 只平移当前表、光标自动滚入可视区、行模型重建保留、切换标签重置，关闭自动换行恢复编辑区横向滚动）；真实微软拼音复核待项目所有者；证据 `doc/evidence/W3-table-rendering/`）；W4 只读预览实现完成、待 Windows GUI 验收（每标签独立锁形按钮；只读时 Wysiwyg 普通行不显示 Markdown 标记、点击/选择不切换原文，图片保持缩略图/占位、表格单元格保持渲染样式、增行/增列 `+` 隐藏；输入/格式化/链接/任务/表格结构/撤销/重做被拒绝，关闭后恢复编辑、标记显隐与原历史；状态栏显示“只读”；证据 `doc/evidence/W4-read-only-preview/`）；S1 Source 模式复用 Wysiwyg 虚拟化行模型实现完成、待验收（`WysiwygLayout::build_source` + `WysiwygRowsModel` + 共享 `ListView`/隐藏 IME；移除 500 行窗口提示与旧原生 pane；全文选择/复制、跨行拖选、软换行、查找/撤销/模式切换通过 Windows GUI 冒烟；字体度量变化同时重建 Source，plain 行 `text-top=0`、光标高 `1.2×font-size`、宽度 1 px；带圈数字按实测 CJK fallback（2 cell）计算；非表格行光标 x 使用可见行前缀的 Slint 实测宽度（方案 A），方案 C 统一布局源记录于 ADR-0008 第 6 节；1 MB/55,291 行构建 12.1 ms、增量 p95 0.284 ms；真实微软拼音待复核；ADR-0008；证据 `doc/evidence/S1-virtual-source/`）；P7 Wysiwyg 本地图片显示第一阶段实现完成、待验收（`Block::Image` 保留 destination/title、`app::image_service` 文档目录/绝对路径解析、Windows 反斜杠原始路径回退与远程/`data:`/`file:`/UNC/设备路径拒绝、独立图片行固定 180 px + `ImageFit.contain`、文档作用域缓存 8 项/32 MB 编码/32 MP 解码、缺失/损坏/远程降级为 alt 占位；2026-11-19 图片行可在 Wysiwyg 直接编辑（未激活保留缩略图，输入/删除/Enter/Backspace/格式化和查找替换生效，不再提示只读占位）；行内图片/自然尺寸/刷新/插入不在第一阶段；证据 `doc/evidence/P7-local-images/`）；M9 设置、浅色/深色/跟随系统主题、字体/字号/自动换行、10 MB WYSIWYG 内存优化（延迟行模型）、proptest 与设置故障演练已完成（证据 `doc/evidence/M9/`）；M10 文件夹侧边栏实现完成、待 Windows GUI 验收（`app::folder_tree` 懒加载树、左侧可调宽侧边栏并沿用大纲行高/缩进/展开标记、打开/刷新文件夹、展示所有可见文件、点击文件按 UTF-8 文本打开、活动文件高亮、切换标签默认保持树展开状态（设置可开启自动展开祖先并定位活动节点）、标题栏定位按钮可手动展开并滚动到当前标签节点（不在文件结构时错误条提示）、显式打开时展开祖先目录、**Reopen** 恢复上次文件夹、会话恢复根路径/可见性（不提供关闭文件夹）；证据 `doc/evidence/M10/`）；M10.5 文件夹右键菜单与文件操作实现完成、待 Windows GUI 验收（文件/目录/空白区菜单、默认应用/文件管理器/复制路径、新建/重命名/回收站删除、标签与最近文件路径同步；证据 `doc/evidence/M10.5-folder-context-menu/`）；M10.6 文件夹拖拽移动实现完成、待 Windows GUI 验收（拖动文件/文件夹到目录行、6 px 阈值、源行变暗与浮动卡片、合法目标高亮、松开后先确认再移动、自身/子目录/同父/同名冲突校验、标签与最近文件/会话/展开状态同步；证据 `doc/evidence/M10.6-folder-drag-move/`）；M10.7 文件夹文档与底部子节点面板实现完成、待 Windows GUI 验收（设置新增树形/文档节点模式；文件夹内容为隐藏笔记 `<folder>/.<folder-name>.md`，扫描器按点前缀跳过；主行打开、chevron 展开；缺失笔记打开 clean 路径绑定空文档、首次保存原子创建；页面底部直接子节点只读面板、左侧活动栏“子节点”按钮开关（图标与大纲区分）、普通文件/无子节点显示空状态、每行左侧名称右侧前 50 个可见字符、中间可拖动分割线默认居中；根目录笔记同样使用 `.<根目录名>.md`；树形模式右键“打开”；重命名文件夹同步隐藏笔记与标签；节点标题隐藏小写 `.md`/`.markdown`、冲突时文件保留完整名（ADR-0011）；ADR-0010、ADR-0012；证据 `doc/evidence/M10.7-folder-notes/`、`doc/evidence/UI-node-titles/`）；M10.8 标签切换/保存前外部修改检测与保存保护实现完成、待 Windows GUI 验收（`FileStamp`/`DiskVersion`、切换/点击标签与再次打开已打开路径时检查、干净文档自动重载、脏文档重载/保留、保存前覆盖/另存为/取消、关闭保存复用同一保护；证据 `doc/evidence/M10.8-external-change-detection/`）；M10.9 文件节点与子节点创建实现完成、待 Windows GUI 验收（文件、文件夹及空白区共用节点右键菜单（支持新建同级节点）；普通 Markdown 文件首次创建子节点时提升为文件夹节点：`foo.md` → `foo/.foo.md` + `foo/bar.md`；子节点面板 `+`；已有文件夹无隐藏笔记时采用，冲突时拒绝；首次创建不额外显示转换说明；附件保持叶子节点；ADR-0013；证据 `doc/evidence/M10.9-file-node-children/`）；M10 follow-up 最近文件夹已完成并验收通过（`更多操作`记录最近打开的文件夹、点击切换文件结构、会话持久化与缺失清理；证据 `doc/evidence/UI-recent-folders/`）；M8.6 标签页关闭右键菜单实现完成、待 Windows GUI 验收（标签页/关闭按钮右键关闭、关闭其他/左侧/右侧/全部（五项始终显示）；右键不切换活动标签；批量 Save/Discard/Cancel，关闭全部保留窗口并留下空白 Untitled；证据 `doc/evidence/M8.6-tab-close-menu/`）；2026-11-08 完成 Obsidian 风格 UI 刷新（活动栏、居中写作栏、默认隐藏的上下文格式栏、溢出让位菜单、图标树/白色浮起选中卡片与浅/深色调色板；活动栏查找支持再次点击关闭；证据 `doc/evidence/UI-obsidian-refresh/`）；2026-11-15 浅/深色调色板改为黑红两套（Ember Light / Crimson Noir，近黑画布 + 血红强调，`on-accent` 深色改为近墨黑，证据 `doc/evidence/UI-crimson-palette/`）；2026-11-15 打包范围收敛（ADR-0009）：LICENSE 定为 GPL-3.0-only，Windows x64 便携 ZIP 已构建/校验/冒烟，Linux x64 tar.gz+AppImage 脚本已提供但未在 Linux 验证；安装包、签名/公证、macOS 包、CI 与三平台验收仍暂缓，M9 整体为“进行中”。
CI 门禁**已暂缓**（2026-11-02 范围变更）：开发期只在本机运行质量门禁；2026-11-06 起 M9 打包/CI 也暂缓，三平台验证随发布收尾项重新评估并补齐。
文档默认中文；`README.md` 为中文默认入口，`README.en.md` 为英文参考。

常用命令：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

## 2. 分层与依赖方向

```text
ui/ (Slint .slint + ui_bridge)
        ↓
app/ (控制器、文件服务、会话、设置、platform)
        ↓
core/ (文档模型、编辑历史、搜索、Markdown 解析、纯算法)
```

强制规则：

- `core` 不得依赖 `slint`、`rfd`，不得访问文件系统；
- `app` 可以依赖 `core`，公开 API 尽量不出现 Slint 类型；
- `ui` 依赖 `app`/`core`，只做展示、输入事件和属性绑定；
- 文件读写集中在 `app::file_service`；
- 平台差异集中在 `app::platform`，禁止把 `cfg(windows)` 散落到 UI 或 core；
- 文档文本与脏状态以控制器为单一事实来源，Slint 控件不能成为唯一业务状态。

## 3. 数据分层设计

本项目**没有数据库外键模型**。数据按以下三层组织，禁止把持久化结构、UI 结构和领域模型混在一起。

### 3.1 共享实体（Shared Entity）

位置：`src/core/`，必要时由 `src/app/` 只读复用或重新导出。

共享实体是跨层使用的纯数据/纯逻辑对象：

- 不含数据库外键字段或外键约束；
- 不包含 Slint 控件、文件句柄、窗口句柄、网络连接；
- 不依赖具体存储格式（JSON、SQLite、配置文件等）；
- 关系通过 app 层的业务标识（如路径、文档 ID）解析，不把关系约束塞进实体；
- 不变量由实体自身的方法维护，例如 `Document::replace_all` 只在实际变化时递增 revision。

现有示例：

- `Document`、`LineIndex`、`LineCol`、`LineEnding`
- `FileContent`、`SaveContent`（纯数据，由 `app::file_service` 重新导出）

新增共享实体时必须：

1. 说明它为什么需要跨层共享；
2. 确认它不携带外键/存储约束；
3. 在最低层写单元测试；
4. 更新相关文档。

### 3.2 应用层数据

位置：`src/app/`。

应用层负责编排，不把存储细节泄漏给 core：

- 控制器状态、打开文档、会话、设置、最近文件；
- 通过 `PathBuf`/`OsStr` 保留路径，不丢失非 UTF-8 路径；
- 引用其他实体时按路径或业务 ID 解析，不引入数据库外键；
- 引用缺失、会话损坏、路径失效时必须降级处理，不得 panic；
- 持久化必须通过 DTO，不直接序列化 core 实体；
- 保存必须走 `file_service::write_atomic` 或已封装的 `save_document*`。

### 3.3 对外 DTO（External DTO）

位置：边界层，例如未来的 `src/ui_bridge/`、会话/设置序列化模块、导入导出模块。

“对外”在本项目中指：

- UI 桥接层；
- 设置/会话/最近文件的持久化格式；
- 未来的进程间通信、导出或插件边界；
- 不包含远程网络 API（当前没有服务端）。

DTO 规则：

- 只描述数据结构，不承载业务行为和外键约束；
- 使用拥有所有权的字段，避免把借用生命周期泄漏到 UI/存储边界；
- 需要跨版本保存时使用 `serde` + 版本字段 + 默认值/可选字段，保证旧数据可降级；
- 字段命名稳定，修改必须考虑向后兼容；
- 不包含 Slint 类型、`File`、窗口句柄等不可序列化对象；
- 不把 DTO 当作内部领域模型使用，也不让 core 依赖 DTO；
- DTO ↔ 实体的转换写成显式映射函数，放在边界层；
- UI 展示需要的字段可以在 DTO 中裁剪/扁平化，但不能复制算法。

推荐命名：

```text
DocumentEntity        core 内部实体
DocumentSnapshotDto   对外/持久化 DTO
UiDocumentState        UI 桥接 DTO
SessionDocumentDto    会话文件 DTO
```

### 3.4 无外键关系的处理

- 共享实体不写 `xxx_id` 数据库外键字段；需要关联时，由 app 层使用路径、文档标识或索引解析；
- 会话/设置中的文档引用只保存路径或稳定标识，不保存实体对象指针；
- 解析失败时跳过/降级并记录错误，不因一个失效引用破坏整个会话；
- 将来若引入 SQLite 等存储，表结构和外键属于 repository 层，必须映射为共享实体/DTO，不得反向污染 core。

## 4. 相同算法只写一个

**一个算法只能有一个生产实现。**

原则：

- 纯算法放 `core`，例如行列换算、换行归一化、Markdown 解析、搜索匹配、脏状态规则；
- 文件读写和原子替换放 `app`；
- 操作系统差异放 `app::platform`；
- UI/Slint 层只调用已有函数，不重新实现转换或校验；
- 发现两处相似逻辑时，先提取共享函数，再合并调用点，禁止复制粘贴后各自演化；
- 平台差异使用一个公共接口 + `cfg` 内部实现，不为每个平台复制一份上层流程；
- 性能优化也必须修改唯一实现，不能为某个调用方保留第二份逻辑。

可以保留的例外：

- 测试中的独立参考实现（用于交叉验证）必须明确注释，且尽量小；
- 第三方 crate 内部实现不算本仓库算法。

典型唯一实现位置：

| 算法/规则 | 唯一位置 |
| --- | --- |
| 字节偏移 ↔ 行列 | `src/core/document.rs::LineIndex` |
| 换行归一化/BOM | `src/app/file_service.rs` |
| 脏状态/revision | `src/core/document.rs::Document` |
| 原子保存流程 | `src/app/file_service.rs` |
| 文件夹扫描/排序/展开 | `src/app/folder_tree.rs` |
| 平台替换差异 | `src/app/platform/fs.rs` |
| 未来 Markdown 解析 | `src/core/markdown/`（按路标） |
| 未来搜索匹配 | `src/core/search/`（按路标） |

## 5. 编码与数据安全约定

- 错误使用 `thiserror` 类型化，不把底层错误字符串当作唯一信息；
- 生产代码避免无条件 `unwrap`/`expect`；测试可以；
- 保存失败不得改变原文件字节、文档 revision 或路径；
- 原子保存必须“同目录临时文件 → 写入 → sync → 替换”，禁止直接 `File::create(target)`；
- 失败必须清理临时文件；
- 内部文本统一 LF；保存时按原换行风格写回，混合换行归一化为 LF 并在 UI 提示；
- 只支持 UTF-8；非法 UTF-8 返回字节偏移，不做 lossy 替换；
- 路径使用 `PathBuf`/`OsStr`，core/逻辑层不得 lossy 丢路径；UI 展示可 lossy；
- 测试使用 `tempfile::tempdir`，不得依赖网络、真实用户目录或仓库外文件；
- fixtures 是字节精确输入，不得被编辑器或 Git 换行转换破坏。

## 6. 修改流程与完成定义

修改前：

1. 确认对应路标和验收标准；不提前实现后续路标；
2. 搜索是否已有相同算法/类型；
3. 明确数据属于 core 实体、app 状态还是对外 DTO。

修改中：

1. 先写/更新失败测试，再实现；
2. 只改与当前路标相关的文件，保持提交聚焦；
3. 新增依赖必须说明理由，并更新 `Cargo.lock`；
4. 不把 `.github/` 或其他 CI 配置重新加入，除非用户明确要求（三平台 CI 门禁当前已暂缓）。

修改后：

1. 运行 fmt/clippy/test/release 门禁；
2. 检查是否引入前一路标回归；
3. 更新对应路标文档、状态和证据；
4. 没有证据不得把状态改为“已完成”；
5. 文档默认中文，英文 README 仅作参考。

## 7. 当前明确不做

- 协同编辑、云同步、插件市场；
- 禁止 WebView、不加载远程图片、不执行 HTML 脚本；WYSIWYG 使用自定义富文本（ADR-0006）；
- 多窗口、移动端、PDF/Word 导出；
- 在 M1 引入撤销历史、Markdown 预览或文件监视；
- 三平台 CI 流水线（2026-11-02 起暂缓；2026-11-06 起 M9 打包/CI 亦暂缓，恢复时间待定）；
- 用 UI 占位控件伪造后续路标验收。

如需求与上述约束冲突，先更新文档并说明范围变化，再改代码。
