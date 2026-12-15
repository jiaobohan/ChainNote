# ChainNote 路标文档

> 状态与更新日期以 [roadmap.md](roadmap.md) 的状态表和第 7 节为准。目标平台：Windows 11 x86_64（amd64）与 Debian 13 x86_64（amd64），见 3.5 当前正式支持：Windows 11 amd64 与 Debian 13 amd64（2026-11-30 起；见 3.5）技术栈：Rust + Slint

## 1. 文档目的

本文档把一个目标拆成多个**可独立验证**的路标（Milestone）：

> 用 Rust + Slint 编写一个本地优先、支持 Markdown 的桌面文本编辑器。

每个路标都满足以下条件：

1. 有明确的、用户可见或库可见的产出；
2. 有可复现的验收命令或手工验收脚本；
3. 验收只依赖已完成的前置路标，不依赖后续功能；
4. 有证据要求，避免“代码写完但无法证明可用”；
5. 明确不做什么，防止范围悄悄膨胀。

各里程碑的完成状态、待验收项、证据与更新规则统一见 [roadmap.md](roadmap.md) 第 1、7 节和 [`evidence/README.md`](evidence/README.md)；本目录不再重复逐项状态。

## 2. 产品定义

**ChainNote** 是一个本地优先的 Markdown 文本编辑器：

- 直接编辑 UTF-8 Markdown 源文件；
- Wysiwyg 富文本内联编辑/预览，或切换到 Source 直接编辑 Markdown；
- 提供可靠的打开、保存、未保存保护和撤销/重做；
- 提供本地文件夹侧边栏、大纲、格式化快捷键、多标签与会话恢复；
- 不依赖云服务，不上传文档，不采集遥测。

### 2.1 目标用户与场景

- 写技术笔记、项目文档、README 的个人开发者；
- 需要快速打开本地 `.md` 文件并预览的写作者；
- 希望使用原生桌面应用、而不是浏览器或 Electron 编辑器的用户。

### 2.2 关键约束

- WYSIWYG 是主要目标，Source 为每页可切换模式；v1.0 是唯一发布切片。
- 只支持 UTF-8，不提供编码选择器。
- 正式支持 Windows 11 amd64 与 Debian 13 amd64；开发期在当前平台验收，M9 做双平台发布验收（ADR-0017）。
- 禁止 WebView；WYSIWYG 使用自定义富文本编辑器。
- 不实现协同编辑、插件系统、云同步。
- 平台差异集中在 `app::platform`；双平台门禁与打包仅由 `.github/workflows/release.yml` 在 `v*` tag 上触发，`.github/workflows/sync-from-gitee.yml` 定时从 Gitee 同步分支与 tag。

## 3. 范围

v1.0 是唯一发布版本，M0–M10.9 的能力全部并入。当前已交付范围：

### 3.1 文档与编辑

- 打开/新建/保存/另存为 Markdown；UTF-8、LF/CRLF/BOM 策略、原子保存、未保存保护；
- 撤销/重做、查找/替换、状态栏（行列/字符/编码/换行/脏状态）与错误提示；
- 多标签、最近文件/文件夹、会话恢复、崩溃草稿恢复；标签重命名/锁定/堆叠/批量关闭；
- Source 模式复用虚拟化行模型，移除 500 行窗口；内存目标见 `verification.md` 7.1。

### 3.2 WYSIWYG 与 Markdown

- 每标签 `Wysiwyg`/`Source` 切换，不并排；标题/强调/列表/任务/引用/代码/链接可编辑，原始 HTML 作为可编辑纯文本（不渲染/不执行/不加载资源）；
- 脚注定义原地渲染（独立卡片 + 编号徽标）、前缀与正文可编辑、引用 `Primary+Click` 跳转；引用显示为上标编号（光标行显源码），和链接区分；引用式链接定义行按链接样式显示并可编辑；
- 软换行、表格网格与单元格内联编辑/增删行列、只读预览、大纲/格式化/字数；
- 本地 Markdown 链接与文档内标题锚点；独立本地图片缩略图与粘贴图片到 `assets/`。

### 3.3 工作区、设置与发布

- 文件夹侧边栏、右键文件操作、拖拽移动、文件夹笔记、子节点面板与外部修改检测；
- 文件节点提升、节点标题规则、设置/主题/字体/换行、中英文界面；
- 性能/可靠性/可访问性加固；Windows 11 amd64 ZIP 与 Debian 13 amd64 tar.gz 便携包。

### 3.4 明确非目标（不进入 v1.0）

- 显式锚点 ID（`{#custom-id}`）、HTML 锚点、Wiki 链接；
- 协同编辑、账号、云同步；
- 插件/扩展市场；
- 移动端；
- PDF/Word 导出；
- 数学公式（KaTeX）、Mermaid、Wiki 链接；
- 远程图片加载、HTML/CSS 渲染与 HTML 脚本执行；
- 行号栏、代码折叠、多光标；
- 外部文件修改监视/冲突合并（v1.0 前作为已知限制）；
- 完整 IDE 能力（LSP、调试、Git 集成）。

### 3.5 跨平台支持策略

**当前支持状态（2026-11-30，[ADR-0017](decisions/ADR-0017-supported-platforms.md)）**

| 平台 | 版本/架构 | 状态 | 说明 |
| --- | --- | --- | --- |
| Windows | 11 x86_64（amd64） | 正式支持 | 便携 ZIP；需从同一 release commit 重建并在干净 Windows 11 amd64 环境复验 |
| Debian Linux | 13 (trixie) x86_64（amd64）；KDE Plasma 6 / Wayland / fcitx5 | 正式支持 | 当前构建、门禁、GUI/IME 与便携包冒烟均在此平台完成 |
| 其他平台 | macOS 所有版本、Windows 10、Ubuntu/其他 Linux 发行版、Debian 12、glibc < 2.35、非 x86_64 | 不支持 | 不产出发布包，不作为 v1.0 发布阻塞项 |

说明：v1.0 只承诺 **Windows 11 amd64** 与 **Debian 13 amd64**。macOS、Windows 10、Ubuntu 与其他 Linux 发行版曾经出现在早期目标或 best-effort 说明中，现均被本表取代；历史证据保留在 `doc/evidence/`，不代表当前支持承诺。

#### 发布与验收范围

- Windows 11 amd64：`ChainNote-<version>-win-x64.zip`，干净环境解压/启动与恢复演练；
- Debian 13 amd64：`ChainNote-<version>-linux-x86_64.tar.gz`；AppImage 为可选增强，不改变支持范围；
- 两个平台都需通过功能、IME、可访问性、恢复演练与 SHA-256 校验；macOS/Ubuntu 不再作为发布目标。

跨平台规则：

- 双平台 CI 已于 2026-12-15 通过 GitHub Actions 恢复：`release.yml` 仅 `v*` tag 触发（先跑 `scripts/check.*` 门禁，再打包并创建 GitHub Release），`sync-from-gitee.yml` 每天从 Gitee 同步分支与 tag（含删除清理，`SYNC_TOKEN` 需 Contents 与 Workflows: Read and write）；普通 push 与 PR 不构建，真实 GUI/IME 仍人工验收；
- 平台相关代码集中在 `app::platform`，禁止在 UI 层直接调用 Windows-only API；
- 快捷键统一写作 `Primary`：Windows 11 与 Debian 13 均为 `Ctrl`；
- 配置/数据/恢复目录使用 `directories` 或等价抽象，不硬编码 `%APPDATA%`；
- 路径一律使用 `PathBuf`；Windows 大小写不敏感与 Linux 非 UTF-8 路径都要有明确策略；
- 文件对话框使用 `rfd`，外链使用跨平台 opener，字体使用系统字体并验证 CJK/emoji 回退；
- 内部换行统一 LF，保留原文件风格；新文件默认 LF（M9 可配置）；
- **验证节奏**：开发期只在当前平台（2026-11-22 起 Debian 13 amd64 / KDE Wayland）做门禁、手工/UI/IME/性能验收；Windows 11 amd64 验收在 M9 收尾完成；
- 原子保存等 headless 行为由 M1 的自动化测试覆盖（本机）；Windows 11 amd64 复跑与关闭行为、IME、字体、渲染等 UI 行为属 M9 收尾项；
- v1.0 只要求两个平台的产物与干净环境验收；不再以 macOS/Ubuntu 作为发布目标。

## 4. 架构约束

分层、依赖方向、数据归属、算法唯一实现与平台差异等强制规则见 [`AGENTS.md`](../AGENTS.md)；本文只描述产品范围与路标。

## 5. 路标索引

完整路标列表、状态、依赖、发布切片与执行顺序见 [roadmap.md](roadmap.md)；已交付路标见 [history/delivered.md](history/delivered.md)，架构决策见 [decisions/README.md](decisions/README.md)；进行中的 M9 见 `milestones/`。

## 6. 路标依赖关系

依赖图、关键路径与并行关系见 [roadmap.md](roadmap.md) 第 2 节，本文不再重复维护。

## 7. 验证原则

1. **核心逻辑先于 UI**：能在 `core`/`app` 层验证的行为，不依赖 GUI 自动化。
2. **每个路标有独立演示**：只使用已完成路标的功能，就能演示该路标的验收项。
3. **测试分层**：单元测试、控制器集成测试、Markdown 快照测试、手工 UI 脚本、性能基准。
4. **手工验收必须有脚本**：写明前置条件、步骤、预期结果和证据形式。
5. **数据安全优先**：保存失败、非法编码、关闭提示等场景必须有测试或手工验收。
6. **不做“假验收”**：后续路标的占位控件不能作为当前路标的验收依据。

统一门禁、证据规范和手工验收模板见 [verification.md](verification.md)；当前性能基线与剩余瓶颈见 [verification.md 7.2](verification.md)；10 MB 结构化编辑毫秒级增量方案（候选，未排期）见 [design/wysiwyg-incremental.md](design/wysiwyg-incremental.md)。

## 8. 主要风险

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| Slint 文本编辑/富文本能力不确定 | 语法高亮或 Markdown 预览可能无法按预期实现 | M2 先做原型与 ADR；明确降级/替代方案 |
| 自定义编辑器复杂度高 | 光标、选择、IME、剪贴板、滚动、可访问性都要自己实现 | 优先复用 Slint `TextEdit`；M2 评估后再决定 |
| 大文件性能 | 1–10 MB 文档卡顿 | 先设基准，M9 优化；必要时引入 rope/增量解析/虚拟化 |
| 双平台原子保存差异 | 保存失败可能损坏原文件 | M1 做临时文件 + 替换测试，保留原文件；Windows 11 amd64 复跑暂缓，M9 前补齐 |
| Linux 非 UTF-8 路径/桌面依赖 | 文件打不开或会话无法恢复 | 路径使用 `OsStr`；非 UTF-8 路径记录为已知限制；Debian 13 桌面依赖写入文档 |
| 双平台快捷键/IME/字体差异 | 交互不一致或输入异常 | `Primary` 抽象；开发期 Debian 13 冒烟；M9 双平台完整验收 |
| 双平台打包/签名 | 发布包无法启动或被系统拦截 | M9 分别验证 Windows SmartScreen 与 Debian tar.gz；签名可选并文档化 |
| 支持平台功能缺口 | 某平台在 M9 才发现不可用 | 开发期 Debian 13 + M9 双平台完整验收；双平台构建/headless 测试须在 M9 前补齐 |
| 中文输入法/emoji/组合字符 | 光标、选择、搜索偏移错误 | M1 定义字节/字符列语义；M3 手工 IME 验收 |
| Markdown 规范范围膨胀 | 预览实现无限扩张 | 明确 CommonMark + GFM 子集，非目标写死 |
| 关闭/恢复流程复杂 | 丢失未保存内容 | M3 未保存保护；M8 恢复文件；M9 故障测试 |

## 9. 下一步

当前顺序、待验收项与下一步以 [roadmap.md](roadmap.md) 第 7 节为准。

## 10. 文档维护

- 路标文档是活文档；范围变化必须同时更新验收标准与依赖关系；
- 状态图例：`未开始` / `进行中` / `待验收` / `已完成` / `阻塞` / `已取消`；
- 已完成路标尽量只保留目标、验收标准、结论与证据索引，并在文首记录完成日期和证据位置；逐日实现与验收过程由 Git 历史、`CHANGELOG.md` 与 `doc/evidence/` 保存，不重复维护（存量历史文档不追溯改写）；
- 架构决策写入 `doc/decisions/ADR-XXXX-*.md`（由 M2 创建），不要只留在聊天记录里；
- 用户操作与快捷键维护在 `user-guide.md`，已知限制维护在 `known-limitations.md`；
- 构建环境与仓库结构维护在 `development.md`，打包/图标/版本发布维护在 `release.md`；根 `README.md` 只做应用介绍与链接，不再放构建、打包与版本细节；
- 状态只维护在 `roadmap.md` 的状态表与第 7 节，README/AGENTS 只保留摘要和链接。
- 已交付路标索引在 `history/delivered.md`，验收索引在 `evidence/README.md`；不再按路标新建文档。
