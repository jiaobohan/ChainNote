# AGENTS.md

本文件是 ChainNote 仓库的 AI/自动化代理与贡献者约定，只写可执行规则和稳定事实。

开工前按顺序阅读：

1. `doc/README.md`（产品范围与架构）
2. `doc/roadmap.md`（路标顺序、状态、待验收项与证据入口）
3. `doc/verification.md`（质量门禁与证据规范）
4. 当前进行中的 `doc/milestones/M9-release-hardening.md`；已交付路标见 `doc/history/delivered.md`
5. `doc/user-guide.md` 与 `doc/known-limitations.md`（用户可见行为）

## 单一事实来源

| 内容 | 唯一来源 |
| --- | --- |
| 路标状态、待验收项、证据 | `doc/roadmap.md` |
| 功能、快捷键、用户操作 | `doc/user-guide.md` |
| 已知限制 | `doc/known-limitations.md` |
| 门禁、证据格式、性能口径 | `doc/verification.md` |
| 构建环境与仓库结构 | `doc/development.md` |
| 打包、图标与发布步骤 | `doc/release.md` |
| 版本号与依赖版本 | `Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml` |
| 变更历史 | `CHANGELOG.md` 与 roadmap 变更记录 |

逐项状态、日期、性能数字和验收结论不要复制到 README/AGENTS；README 最多保留
版本切片摘要和链接。

## 1. 项目与硬约束

ChainNote 是本地优先的 Markdown 桌面编辑器：直接编辑 UTF-8 源文件；单窗口多标签；
WYSIWYG 为主、每个标签可切换 `Wysiwyg`/`Source`；不依赖云服务，不上传文档，
不采集遥测。

硬约束：

- 禁止 WebView；WYSIWYG 使用自定义富文本，预览/编辑优先使用 Slint 原生元素
  （ADR-0006）。
- 目标平台（v1.0 发布与验收范围）：Windows 11 x86_64（amd64）与 Debian 13
  x86_64（amd64，KDE Plasma 6 / Wayland）；macOS、Windows 10、Ubuntu/其他 Linux
  发行版与非 amd64 架构不在 v1.0 范围。开发期 UI 手工验收在当前开发平台进行
  （2026-11-22 起为 Debian 13 x86_64 / KDE Wayland），M9 做 Windows 11 amd64 与
  Debian 13 amd64 双平台完整验收（ADR-0017）。当前正式支持范围见
  `doc/README.md` 3.5。

技术栈（版本以清单文件为准）：

| 项目 | 当前选择 |
| --- | --- |
| 语言 | Rust 1.99.1 工具链，MSRV 1.92，edition 2024 |
| UI | Slint 1.18.1 |
| 错误类型 | `thiserror` 2.x |
| Windows 原子替换 | `windows-sys` 的 `MoveFileExW` |
| 工程形态 | lib + bin |

## 2. 分层与依赖方向

架构背景与产品范围见 `doc/README.md` 第 3 节；本节只列强制规则。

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

## 3. 数据归属

禁止把持久化结构、UI 结构与领域模型混在一起。本项目没有数据库；如未来引入
SQLite 等存储，表结构和外键只属于 repository 层，必须映射为共享实体/DTO，
不得反向污染 `core`。

### 3.1 共享实体（`src/core/`）

跨层复用的纯数据/纯逻辑对象：

- 不含数据库外键字段或外键约束；
- 不含 Slint 控件、文件句柄、窗口句柄、网络连接；
- 不依赖 JSON、配置文件等具体存储格式；
- 关系由 app 层按路径或业务标识解析，不把关系约束塞进实体；
- 不变量由实体自身维护，例如 `Document::replace_all` 只在实际变化时递增 revision。

示例：`Document`、`LineIndex`、`LineCol`、`LineEnding`；`FileContent`、`SaveContent`
（纯数据，由 `app::file_service` 重新导出）。

新增共享实体时必须：说明跨层共享理由；确认不携带外键/存储约束；在最低层写单元
测试；更新相关文档。

### 3.2 应用层状态（`src/app/`）

应用层负责编排，不把存储细节泄漏给 core：

- 控制器状态、打开文档、标签、会话、设置、最近文件、文件夹树、图片缓存；
- 通过 `PathBuf`/`OsStr` 保留路径，不丢失非 UTF-8 路径；
- 引用其他实体时按路径或业务 ID 解析，不引入数据库外键；
- 引用缺失、会话损坏、路径失效时必须降级处理，不得 panic；
- 持久化必须通过 DTO，不直接序列化 core 实体；
- 保存必须走 `file_service::write_atomic` 或已封装的 `save_document*`。

### 3.3 对外 DTO（边界层）

用于 UI 桥接、设置/会话/最近文件持久化，以及未来的导入导出或进程边界：

- 只描述数据结构，不承载业务行为和外键约束；
- 使用拥有所有权的字段，避免把借用生命周期泄漏到 UI/存储边界；
- 跨版本保存使用 `serde` + 版本字段 + 默认值/可选字段，保证旧数据可降级；
- 字段命名稳定，修改必须考虑向后兼容；
- 不包含 Slint 类型、`File`、窗口句柄等不可序列化对象；
- core 不依赖 DTO；DTO ↔ 实体的转换写成显式映射函数，放在边界层；
- UI 展示需要的字段可以裁剪/扁平化，但不能复制算法。

命名示例：`DocumentEntity`、`DocumentSnapshotDto`、`UiDocumentState`、
`SessionDocumentDto`。

## 4. 相同算法只写一个

**一个算法只能有一个生产实现。**

- 纯算法放 `core`（行列换算、换行归一化、Markdown 解析、搜索匹配、脏状态规则）；
- 文件读写和原子替换放 `app`；操作系统差异放 `app::platform`；
- UI/Slint 层只调用已有函数，不重新实现转换或校验；
- 发现两处相似逻辑时，先提取共享函数，再合并调用点；
- 平台差异使用一个公共接口 + `cfg` 内部实现，不为每个平台复制上层流程；
- 性能优化也必须修改唯一实现，不能为某个调用方保留第二份逻辑。

例外：测试中的独立参考实现（用于交叉验证）必须明确注释且尽量小；第三方 crate
内部实现不算本仓库算法。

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
| 平台替换差异 | `src/app/platform/fs.rs` |

## 5. 编码与数据安全约定

- 错误使用 `thiserror` 类型化，不把底层错误字符串当作唯一信息；
- 生产代码避免无条件 `unwrap`/`expect`；测试可以；
- 保存失败不得改变原文件字节、文档 revision 或路径；
- 原子保存必须“同目录临时文件 → 写入 → sync → 替换”，禁止直接
  `File::create(target)`；失败必须清理临时文件；
- 内部文本统一 LF；保存时按原换行风格写回，混合换行归一化为 LF 并在 UI 提示；
- 只支持 UTF-8；非法 UTF-8 返回字节偏移，不做 lossy 替换；
- 路径使用 `PathBuf`/`OsStr`，core/逻辑层不得 lossy 丢路径；UI 展示可 lossy；
- 测试使用 `tempfile::tempdir`，不得依赖网络、真实用户目录或仓库外文件；
- fixtures 是字节精确输入，不得被编辑器或 Git 换行转换破坏；
- 文档、证据、代码注释与提交信息不得引用仓库外的文件或本机绝对路径；截图等
  证据必须归档到仓库内，并用仓库相对路径或通用占位符描述；逐字捕获的命令
  输出可保留原始路径，但不得借此新增指向仓库外文件的说明性引用。

## 6. 修改流程与完成定义

修改前：

1. 确认对应路标和验收标准；不提前实现后续路标；
2. 搜索是否已有相同算法/类型；
3. 明确数据属于 core 实体、app 状态还是对外 DTO。

修改中：

1. 先写/更新失败测试，再实现；
2. 只改与当前路标相关的文件，保持提交聚焦；
3. 新增依赖必须说明理由，并更新 `Cargo.lock`；
4. 不把 `.github/` 或其他 CI 配置重新加入，除非用户明确要求（双平台 CI 门禁
   当前已暂缓）。

修改后：

1. 运行门禁：

   ```bash
   cargo fmt --all -- --check
   cargo clippy --all-targets --all-features -- -D warnings
   cargo test --all-targets
   cargo build --release
   ```

2. 检查是否引入前一路标回归；
3. 更新对应路标文档、状态和证据；没有证据不得把状态改为“已完成”；
4. 用户可见行为变化同步 `doc/user-guide.md` 和 `doc/known-limitations.md`；
5. 状态只改 `doc/roadmap.md`，不复制到 README/AGENTS；
6. 检查改动、证据与提交信息未引用仓库外文件或本机绝对路径（见第 5 节）。

## 7. 当前范围与不做

- 协同编辑、云同步、插件市场；
- WebView、远程图片、HTML 脚本；WYSIWYG 使用自定义富文本（ADR-0006）；
- 多窗口、移动端、PDF/Word 导出；
- 文件监视或后台轮询；外部修改只在交互节点检查；
- Windows 11 amd64 / Debian 13 amd64 双平台 CI 流水线与 M9 打包/验收暂缓，除非
  用户明确要求恢复；
- 用 UI 占位控件伪造后续路标验收。

如需求与上述约束冲突，先更新文档并说明范围变化，再改代码。

## 8. 当前状态

状态、待验收项、证据与更新规则统一在 `doc/roadmap.md`；本文不复制。

开工前确认当前路标；不提前实现 roadmap 中“未开始”的路标。

文档默认中文；`README.md` 为中文默认入口，`README.en.md` 为英文参考。
