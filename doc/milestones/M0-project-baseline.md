# M0 项目基线与可运行窗口

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成 |
| 阶段 | v0.1 / MVP |
| 依赖 | 无 |
| 规模 | S/M（3–4 人日） |
| 验收方式 | 自动化命令 + 手工启动（三平台 CI 暂缓） |
| 关联决策 | 无 |

> 完成日期：2026-11-02。本地 Windows 构建、窗口冒烟和门禁证据见
> [../evidence/M0/README.md](../evidence/M0/README.md)。
> 三平台 CI 已按 2026-11-02 范围变更暂缓（M0-AC11/AC12），M9 前补齐。

## 1. 目标

建立一个可重复构建、可启动、可通过质量门禁的 Rust + Slint 项目骨架。此路标只证明“工程能跑起来”，不实现文件读写、编辑逻辑或 Markdown 功能。三平台 CI 门禁已暂缓，跨平台构建在 M9 前补齐。

完成后，后续所有路标都可以在这个骨架上增量开发，而不必再讨论构建方式或平台支持范围。

## 2. 独立验收边界

- 只依赖：无；
- 不依赖：M1 及以后；
- 可单独演示：`cargo run` 打开一个静态窗口，窗口内有编辑器/预览/状态栏的占位布局；关闭窗口正常退出；
- 不验收：打开文件、输入文本、Markdown 渲染、保存。

## 3. 交付物

- `Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`.gitignore`；
- `build.rs`：使用 `slint-build` 编译 `ui/` 下的 `.slint` 文件；
- `ui/app-window.slint`：静态应用外壳；
- `src/main.rs`：启动 Slint 窗口、设置标题与初始尺寸；
- `src/lib.rs`：为后续 `core`/`app` 测试预留库入口；
- `README.md`：开发环境、构建、运行、测试说明；
- `scripts/check.ps1`（Windows）与 `scripts/check.sh`（macOS/Linux），二者同等重要；
- CI 配置：暂缓（2026-11-02 范围变更），不新增流水线；`scripts/check.*` 作为本地门禁入口；
- 本路标要求的截图与命令输出证据；
- 更新 `doc/roadmap.md` 的状态。

### 3.1 静态外壳内容

窗口默认约 1200×800，最小 800×600，标题 `ChainNote`，包含：

- 顶部工具栏：New / Open / Save / 预览开关（本路标全部禁用或仅视觉占位）；
- 中部左右分栏：左侧源码编辑区占位、右侧 Markdown 预览区占位；
- 底部状态栏：Ln/Col、字符数、编码、换行符、脏状态占位；
- 关闭按钮走系统窗口行为，退出码为 0。

占位控件不得绑定任何伪造的业务状态；后续路标会替换它们。

## 4. 工程约束

- Rust stable，edition 2024；具体版本写入 `rust-toolchain.toml`；
- Slint 使用当前稳定版，版本在 `Cargo.toml` 中显式声明，`Cargo.lock` 提交；
- 二进制项目提交 lockfile；
- 默认使用 Slint 默认后端；若目标机器 GPU/驱动不兼容，在 M2 评估 `renderer-software`，本路标不提前优化；
- 不在 M0 引入 `pulldown-cmark`、`rfd` 等业务依赖；
- 不创建 workspace，保持单 package + lib/bin；
- 不在 UI 中写业务逻辑，所有占位控件保持无状态；
- 不写 Windows-only 启动逻辑；平台相关代码从 M1/M3 起进入 `app::platform`；
- CI 门禁暂缓：开发期只跑本机门禁；三平台构建/测试必须在 M9 前补齐，不能拖到发布当天。

## 5. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| M0-AC1 | `cargo build` 成功 | 命令退出码 0 |
| M0-AC2 | `cargo run` 打开窗口，标题、尺寸、三栏占位符合预期 | 手工观察 + 截图 |
| M0-AC3 | 关闭窗口进程正常退出，无 panic | 手工关闭 + 终端退出码 |
| M0-AC4 | `cargo fmt --all --check` 通过 | 命令 |
| M0-AC5 | `cargo clippy --all-targets --all-features -- -D warnings` 通过 | 命令 |
| M0-AC6 | `cargo test --all-targets` 通过，至少有一个冒烟测试 | 命令 |
| M0-AC7 | `cargo build --release` 成功 | 命令 |
| M0-AC8 | `Cargo.lock` 已提交，Slint/Rust 版本可复现 | 检查文件 + 重新构建 |
| M0-AC9 | `README.md` 包含 Windows/macOS/Linux 三平台构建前提，新开发者可按文档完成构建/运行 | 按文档走一遍 |
| M0-AC10 | `doc/roadmap.md` 中 M0 状态更新为“待验收/已完成” | 文档检查 |
| M0-AC11 | **暂缓**：CI 在 Windows、macOS、Ubuntu 三平台构建并通过冒烟测试 | 2026-11-02 变更，M9 前补齐 |
| M0-AC12 | **暂缓**：三平台构建产物使用同一 Rust/Slint 版本，无平台专属补丁 | 2026-11-02 变更，M9 前补齐 |

## 6. 验证步骤

在项目根目录执行：

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo run
```

暂缓项（CI，M9 前补齐）：

1. 三平台 job 均成功；
2. fmt/clippy/test/release build 在三个平台均通过；
3. 失败日志可定位到平台/步骤。

手工检查（开发机，Windows 或任一 Tier 1 平台）：

1. 窗口标题为 `ChainNote`；
2. 默认尺寸约 1200×800，缩小到 800×600 时布局不重叠、不崩溃；
3. 能看到工具栏、左侧编辑占位、右侧预览占位、底部状态栏；
4. 点击关闭，进程退出码为 0；
5. 重新 `cargo run`，行为一致。

## 7. 证据

- 上述四条命令的输出摘要；
- 三平台 CI 日志：暂缓（2026-11-02 变更，M9 前补齐）；
- 窗口截图（默认尺寸 + 最小尺寸）；
- `cargo run` 启动/关闭的终端记录；
- `Cargo.toml` 中 Rust/Slint 版本说明；
- `doc/roadmap.md` 状态变更。

## 8. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| 当前环境无法访问 crates.io（代理/离线） | 先配置可用的 Cargo 镜像/代理；或在有网络环境 `cargo fetch` 后 vendor；将方案写入 README |
| Windows 缺少 MSVC/Windows SDK | README 明确安装 Visual Studio Build Tools 的组件；M9 三平台验证时在干净 Windows 环境复核 |
| macOS 缺少 Xcode Command Line Tools | README 说明 `xcode-select --install`；M9 前在 macOS 手工/VM 验证 |
| Linux 缺少构建依赖（X11/Wayland、fontconfig 等） | README 列出 Ubuntu 依赖；M9 用 AppImage 降低用户依赖，并在干净环境验证 |
| Slint 默认渲染后端在虚拟机/远程桌面不可用 | 记录平台/驱动；M2 评估 software renderer，不阻塞 M0 |
| 过早设计业务 UI | 本路标只做静态占位，禁止加入文件/文本逻辑 |

## 9. 完成定义

- [x] M0-AC1–M0-AC10 本地检查通过；
- [x] 干净 checkout 能按 README 在当前平台构建；
- [x] M0-AC11/M0-AC12 已按 2026-11-02 范围变更暂缓（三平台证据 M9 前补齐）；
- [x] 质量门禁脚本在 PowerShell 与 shell 下均已提供；
- [x] 截图和命令输出已归档（`doc/evidence/M0/`）；
- [x] M0 文档与 roadmap 状态已更新。

## 10. 后续衔接

- M1 在 `core`/`app` 中实现文档与文件层，不依赖 UI；
- M2 在 `spikes/` 或 `examples/` 中验证编辑/预览方案，不改动 M0 的稳定外壳；
- M3 才把静态占位替换为真实编辑器与命令绑定。
