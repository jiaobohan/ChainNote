# AGENTS.md

ChainNote 仓库的 AI/自动化代理与贡献者约定。本文件只写可执行规则和稳定事实；状态、日期、性能数字与验证结果只写入“单一事实来源”表列出的文档。

修改本文件必须同步“单一事实来源”表。

## 0. 开工顺序

1. `doc/README.md`：产品范围、架构与平台支持矩阵。
2. `doc/roadmap.md`：当前路标、状态与后续候选。
3. `doc/verification.md`：门禁、测试分层与性能口径。
4. `doc/decisions/README.md`：架构决策记录。
5. `doc/user-guide.md` 与 `doc/known-limitations.md`：用户可见行为。

## 单一事实来源

| 内容 | 唯一来源 |
| --- | --- |
| 路标状态与后续候选 | `doc/roadmap.md` |
| 架构决策 | `doc/decisions/README.md` |
| 文档准入与生命周期 | `AGENTS.md` 第 6 节 |
| 产品范围与非目标 | `doc/README.md` 第 2–3 节 |
| 功能、快捷键、用户操作 | `doc/user-guide.md` |
| 已知限制与行为边界 | `doc/known-limitations.md` |
| 门禁、测试分层、性能口径与基线 | `doc/verification.md` |
| 构建环境与仓库结构 | `doc/development.md` |
| 打包、图标与发布流程 | `doc/release.md` |
| CI/CD 工作流 | `.github/workflows/` |
| 平台支持矩阵 | `doc/README.md` 3.5（ADR-0017 见架构决策记录） |
| 生成物：第三方声明、图标 | `scripts/gen-notices.ps1`、`packaging/icons/sizes.txt` |
| 包内文档清单 | `packaging/docs.txt` |
| 界面文案 | `translations/zh_CN/LC_MESSAGES/chainnote.po`（英文源） |
| 版本号与依赖版本 | `Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml` |
| 发布历史与发布说明 | `CHANGELOG.md` |
| 实际发布产物与发布状态 | GitHub Releases（`.github/workflows/release.yml` 产出） |

## 1. 项目与硬约束

ChainNote 是本地优先的 Markdown 桌面编辑器：直接编辑 UTF-8 源文件，可识别的非 UTF-8 文本以 Source 只读显示；单窗口多标签，每个标签可在 `Wysiwyg`/`Source` 间切换。

- 本地优先：不依赖云服务，不上传文档，不采集遥测，不发起后台网络请求。
- 禁止 WebView、远程图片与 HTML 脚本执行：WYSIWYG 使用自定义富文本，预览与编辑优先用 Slint 原生元素（ADR-0006，见 `doc/decisions/README.md`）。
- 目标平台：Windows 11 amd64 与 Debian 13 amd64（KDE Plasma 6 / Wayland）；其他平台与架构不产出发布包（ADR-0017、`doc/README.md` 3.5）。
- 技术栈：Rust（edition 2024）、Slint、thiserror、windows-sys；版本以清单文件为准。

## 2. 分层与依赖方向

```text
ui/*.slint
        ↓
src/ui_bridge/（DTO、属性绑定、事件转发）
        ↓
src/app/（控制器、文件服务、会话、设置、platform）
        ↓
src/core/（文档模型、编辑历史、搜索、Markdown 解析、纯算法）
```

强制规则：

- `core` 不得依赖 `slint`、`rfd`，不得访问文件系统或打开窗口。
- `app` 可依赖 `core`；`app` 的公开 API 不出现 Slint 类型，UI 所需数据经 `src/ui_bridge` 的 DTO 传递。
- `ui/*.slint` 只做展示、输入事件与属性绑定，不承载业务状态。
- 文档内容的读取与原子保存集中在 `app::file_service`；工作区文件操作（新建、重命名、回收站）集中在 `app::file_ops`；UI 不得直接调用 `std::fs`。
- 平台差异集中在 `app::platform`，禁止把 `cfg(windows)` 散落到 UI 或 core。
- 文件对话框、字体、路径、回收站、快捷键、窗口图标等平台能力只经 `app::platform` 暴露。
- 文档文本与脏状态以控制器为单一事实来源，Slint 控件不能成为唯一业务状态。

## 3. 数据归属

禁止把持久化结构、UI 结构与领域模型混在一起。当前没有数据库；未来若引入，表结构与外键只属于 repository 层，必须经 DTO 映射，不进入 `core`。

### 3.1 共享实体（`src/core/`）

- 纯数据/纯逻辑，不含 Slint 控件、文件句柄、窗口句柄、网络连接或具体存储格式。
- 不含外键或存储约束；关系由 app 按路径或业务标识解析。
- 不变量由实体自身维护，例如 `Document::replace_all` 只在实际变化时递增 revision。
- 新增共享实体必须说明跨层共享理由，并在最低层写单元测试。

### 3.2 应用层状态（`src/app/`）

- 编排状态：控制器、打开文档、标签、会话、设置、最近文件、文件夹树与图片缓存。
- 路径用 `PathBuf`/`OsStr` 保留，不丢非 UTF-8 路径。
- 缺失、损坏、失效数据必须降级处理，不得 panic。
- 持久化经 DTO，不直接序列化 core 实体。
- 保存必须走 `file_service::write_atomic` 或已封装的 `save_document*`。

### 3.3 对外 DTO（边界层）

- 只描述数据，不承载业务行为或外键约束；字段拥有所有权，不把借用生命周期泄漏到边界。
- 跨版本保存使用 `serde` + 版本字段 + 默认值/可选字段，旧数据可降级。
- 字段命名稳定，修改必须考虑向后兼容；不包含 Slint 类型、文件/窗口句柄等不可序列化对象。
- core 不依赖 DTO；DTO ↔ 实体转换写成显式映射函数，放在边界层。
- UI 可裁剪或扁平化字段，但不得复制算法。

## 4. 相同算法只写一个

**一个算法只能有一个生产实现。**

- 纯算法放 `core`：行列换算、Markdown 解析、搜索匹配、脏状态规则、撤销/重做历史。
- 文件读写、原子替换、行尾/BOM 归一化放 `app`；平台差异放 `app::platform`。
- UI/Slint 只调用已有函数，不重新实现转换或校验。
- 发现重复逻辑先提取共享函数，再合并调用点；性能优化也修改唯一实现。
- 平台差异用一个公共接口 + `cfg` 内部实现，不为每个平台复制上层流程。
- 例外：测试中用于交叉验证的独立参考实现必须注释说明且尽量小。

| 算法/规则 | 唯一位置 |
| --- | --- |
| 字节偏移 ↔ 行列 | `src/core/document.rs::LineIndex` |
| 换行归一化/BOM | `src/app/file_service.rs` |
| 脏状态/revision | `src/core/document.rs::Document` |
| 原子保存流程 | `src/app/file_service.rs` |
| 撤销/重做历史 | `src/core/history.rs` |
| Markdown 解析 | `src/core/markdown/` |
| 搜索/替换匹配 | `src/core/search.rs` |
| 文件夹扫描/排序/展开 | `src/app/folder_tree.rs` |
| 节点标题规则 | `src/app/node_title.rs` |
| 工作区文件操作 | `src/app/file_ops.rs` |
| 平台替换差异 | `src/app/platform/fs.rs` |
| 编码检测/解码与二进制筛查 | `src/core/encoding.rs` |

## 5. 代码、测试与依赖

- 错误用 `thiserror` 类型化，不把底层错误字符串当唯一信息。
- 生产代码避免无条件 `unwrap`/`expect`；测试可以。
- 内部文本统一 LF；保存按原换行风格写回，混合换行归一化为 LF 并在 UI 提示。
- UTF-8 按严格读取与字节往返编辑；严格解析路径遇到非法 UTF-8 返回字节偏移，不做 lossy 替换。非 UTF-8 文本只作 Source 只读显示，不保存、不转存。
- 默认禁止 `unsafe`；必须使用时写明不变量、边界与测试。
- 依赖优先标准库与已有 crate；新增依赖需说明用途、许可证兼容 GPL-3.0-only，并更新 `Cargo.lock`、`THIRD_PARTY_NOTICES.md`。
- 单元测试就近放模块内；集成测试放 `tests/`；默认测试不得依赖网络、真实用户目录或未提交文件。
- 需要真实 GUI/IME 的测试标 `#[ignore]`，并在文档写明自动化运行命令。
- 文件系统测试用 `tempfile::tempdir`；fixtures 字节精确，不得被换行转换破坏；行尾以 `.gitattributes` 为准。
- 影响打开、编辑、布局或内存的热路径改动必须附 before/after，口径见 `doc/verification.md` 第 7 节。
- 不提交 `dist/`、`target/`、日志或本地草稿。

## 6. 文档与验证

- 文档默认中文；`README.md` 为中文入口，`README.en.md` 为英文参考。
- 只引用项目内文档与仓库相对路径；禁止外部托管文档链接（许可证文本与项目自身的 GitHub Releases 链接除外）、仓库外文件与本机绝对路径。
- 文档只引用仓库内路径；逐字捕获的命令输出可保留原始路径，但不得新增指向仓库外的说明性引用。
- 长期文档只有：`README.md`、`README.en.md`、`CHANGELOG.md`、`AGENTS.md`、`doc/README.md`、`doc/roadmap.md`、`doc/verification.md`、`doc/development.md`、`doc/release.md`、`doc/user-guide.md`、`doc/known-limitations.md`、`doc/decisions/README.md` 与 `doc/design/`。
- 过程产物不进入仓库：里程碑文档、证据日志、性能原始输出、验收记录与已交付索引由 Git 历史、GitHub Releases 与 CI 产物保留；性能口径与最近基线只写 `doc/verification.md`。
- 新建文档准入：只有不可逆、跨层、依赖许可或平台支持等长期约束才在 `doc/decisions/README.md` 追加一条决策记录，不新建 ADR 文件；多阶段且跨版本的大型进行中工作可建临时 `doc/milestones/<ID>.md`，交付时把长期有效的行为并入 `doc/user-guide.md` / `doc/known-limitations.md`、把架构结论并入决策记录后删除该文件。其余情况不新建文档。
- 提交粒度：普通修复与内部重构不改文档；用户可见行为变化只改 `doc/user-guide.md` 与 `doc/known-limitations.md`（按需）以及 `CHANGELOG.md` 的 `## [Unreleased]`；路标状态在里程碑完成时一次性更新 `doc/roadmap.md`；发布时收口 `CHANGELOG.md` 与版本号。不要求每个提交同步全部文档。
- 验收项只存在于测试代码与（进行中的）里程碑文档：进行中的里程碑文档每个验收项只引用自动化测试、质量门禁或性能命令，并写明测试文件、测试名或命令；测试即文档，长期文档不复制测试名清单。无法自动化的行为记入 `doc/known-limitations.md` 或先补自动化测试。
- 一个段落或列表项占一行，禁止在连续文本中间手动换行；表格、代码块与逐字记录保持原样。
- 生成物禁止手改：`THIRD_PARTY_NOTICES.md` 由 `scripts/gen-notices.ps1` 生成；图标由 `packaging/icons/sizes.txt` 驱动 `scripts/gen-icon.*` 生成。
- 包内文档清单 `packaging/docs.txt` 是打包脚本与测试共用的唯一清单；增删包内文档只改这一处。
- 用户可见字符串走 `translations/zh_CN/LC_MESSAGES/chainnote.po`（英文源 + 中文翻译），改文案时同步更新，并由 `tests/i18n_catalog.rs` 覆盖。
- 同一易变事实只维护在“单一事实来源”表列出的位置；其他文档只引用或链接，不复制具体版本号、工具链号、CI 参数、性能数字、平台矩阵、包内文档或图标尺寸清单；不维护重复的状态清单、里程碑名单或“更新日期”字段。

## 7. 修改流程与完成定义

修改前：

1. 确认对应路标（`doc/roadmap.md`；进行中的大型工作见 `doc/milestones/`）与验收标准；不提前实现后续路标。
2. 搜索是否已有相同算法、类型或 DTO。
3. 确认数据属于 core 实体、app 状态还是对外 DTO。

修改中：

1. 先写/更新失败测试，再实现。
2. 一个路标一个变更；无关修复单独提交，保持提交聚焦。
3. CI 配置只放在 `.github/workflows/`；新增或修改工作流按范围变更处理，并同步 `doc/verification.md`、`doc/development.md` 与 `doc/release.md`。

修改后：

1. 跑门禁（命令、测试分层与口径以 `doc/verification.md` 第 1 节为准；本地可直接运行 `scripts/check.sh` / `scripts/check.ps1`）：

   `scripts/check.*` 串起格式化、clippy、全量测试、release 构建与平台附加检查。

2. 检查是否引入前一路标回归。
3. 用户可见行为变化同步 `doc/user-guide.md` 与 `doc/known-limitations.md`。
4. 检查第 6 节已满足：文档引用、生成物与界面文案均已同步；仅按准入与提交粒度规则更新长期文档，过程产物不入库。


如需求与上述约束冲突，先更新文档并说明范围变化，再改代码。
