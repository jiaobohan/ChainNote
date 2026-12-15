# ChainNote 开发说明

> 本文件收录从 README 下沉的开发者内容：环境依赖、构建运行、质量门禁、仓库结构。打包与版本发布见 [release.md](release.md)；门禁口径与证据规范见 [verification.md](verification.md)；贡献规则见 [AGENTS.md](../AGENTS.md)。

## 1. 环境要求

通用要求：

- Rust **1.99.1** 工具链（由 `rust-toolchain.toml` 固定），MSRV 1.92，edition 2024
- `rustfmt` 与 `clippy` 组件（`rustup component add rustfmt clippy`）
- Git（发布打包用 HEAD 的 committer date 作为归档时间戳；缺失或读取失败时回退到当前时间，此时不再保证可复现）
- 可访问 crates.io 的网络，或已配置的 Cargo 镜像/vendor 目录

**Windows 11 x86_64（amd64）**：安装 Visual Studio Build Tools 2019/2022 的“使用 C++ 的桌面开发”工作负载（MSVC 工具链与 Windows SDK）；目标三元组为 `x86_64-pc-windows-msvc`。

**Debian 13 x86_64（amd64）**：安装 Slint 后端需要的系统库：

```bash
sudo apt-get update
sudo apt-get install -y \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libfontconfig1-dev libfreetype6-dev \
  libx11-dev libxcb1-dev libxi-dev libxcursor-dev \
  libxrandr-dev libxinerama-dev \
  libgl1-mesa-dev libegl1-mesa-dev libwayland-dev \
  pkg-config
```

> macOS、Windows 10、Ubuntu/其他 Linux 发行版与非 amd64 架构不在 v1.0 支持范围（ADR-0017）；它们可能仍能构建，但不在验收与发布承诺内。

## 2. 构建与运行

```bash
cargo build
cargo run

# 打开文件；性能/手工验收必须使用 release（debug 下 Slint 布局明显更慢）
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

### Linux 开发期图标

Dock/任务栏图标由桌面环境按 `.desktop` 与图标主题解析，`cargo run` 本身不安装它们（Wayland 没有窗口图标协议）。一次性安装到用户目录后，之后的 `cargo run` 就会显示正确图标：

```bash
scripts/install-linux-dev.sh              # 桌面条目指向 target/debug/chainnote
scripts/install-linux-dev.sh --release    # 指向 target/release/chainnote
scripts/install-linux-dev.sh --uninstall  # 移除用户级条目和图标
```

脚本只写入 `${XDG_DATA_HOME:-~/.local/share}`，不会覆盖系统安装；移动仓库后需重跑。

### 示例与原型入口

```bash
# WYSIWYG 编辑器原型
cargo run --release --example spike_wysiwyg_editor -- fixtures/markdown/kitchen-sink.md

# 主应用打开 Markdown 夹具（性能/手工验收请使用 release）
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

`examples/` 与 `spikes/` 是手工验收工具，不进入正式构建。

## 3. 质量门禁

四个门禁命令与判定口径以 [verification.md](verification.md) 第 1 节为准；本地可用脚本一次跑完：

```bash
./scripts/check.sh        # Windows: .\scripts\check.ps1
```

UI 手工验收由项目所有者按路标脚本执行，并在 `doc/evidence/` 记录平台、逐项结果与确认日期；本仓库不保存验收截图/录屏。测试分层、证据格式与性能口径见 [verification.md](verification.md)。

### GitHub Actions（2026-12-15 恢复）

- `.github/workflows/release.yml`：仅推送 `v*` tag（例如 `v1.0.0`，须等于 `v` + `Cargo.toml` 版本）时触发；`check-tag` job 先校验 tag 与版本一致，通过后 Windows 在 `windows-latest` 跑 `scripts/package-windows.ps1`，Debian 13 容器在 `ubuntu-24.04` 上装第 1 节依赖后跑 `SKIP_APPIMAGE=1 scripts/package-linux.sh`；打包脚本内部先跑各自门禁，`publish` 汇总 `SHA256SUMS.txt` 并创建 GitHub Release；普通 push 与 PR 不构建。
- `.github/workflows/sync-from-gitee.yml`：每天一次（UTC 01:17）与手动触发，镜像 Gitee 的全部分支与 tag（含删除清理；GitHub 默认分支受保护，缺失时告警跳过；不清理 GitHub Release）；需 GitHub secret `SYNC_TOKEN`（fine-grained PAT，Contents 与 Workflows 均需 Read and write；同步修改 `.github/workflows/` 时缺 Workflows 权限会被拒），默认 `GITHUB_TOKEN` 推送的 tag 不触发 `release.yml`；Gitee 地址可用仓库变量 `GITEE_REPO` 覆盖；定时任务只从默认分支运行，首次须先把 `main` 推到 GitHub，仓库 60 天无活动后会被 GitHub 停用。
- 工作流不替代真实 GUI/IME 验收；首次实跑日志归档到 `doc/evidence/`，作为 M9-AC11 证据。

### 离线或镜像环境

无法访问 crates.io 时，可在 `~/.cargo/config.toml` 配置 Cargo 镜像，或使用 `cargo vendor` 离线构建。Cargo 可能继承失效的系统代理（例如 Git 的 `http.proxy=localhost:...`）；遇到网络错误时清除 Cargo 代理或显式指定可用代理。本地镜像配置不要提交到仓库。

## 4. 仓库结构

```text
.github/workflows/        GitHub Actions tag 触发的门禁与发布工作流
build.rs                  slint-build 入口 + Windows 图标/版本资源嵌入
packaging/                Windows ico/rc 与 Linux desktop 文件
scripts/                  门禁、打包、版本、图标、第三方 notices
ui/                       app-window.slint、theme.slint、controls.slint、图标
src/main.rs               Slint 窗口启动与命令行入口
src/lib.rs                无 UI 库入口，供 headless 测试使用
src/core/                 文档、行索引、历史、搜索、Markdown 解析、WYSIWYG 模型
src/app/                  控制器、标签、文件服务、文件夹树、会话、设置、平台适配
src/ui_bridge/            Slint 桥接、WYSIWYG 布局与输入处理
tests/                    核心、控制器、文件、性能与 GUI 冒烟测试
fixtures/                 字节精确文件与 Markdown 夹具
examples/、spikes/        手工验收工具与原型入口（spikes 不进入正式构建）
doc/                      路标、验收规范、ADR、用户文档与证据
```

分层、数据归属与算法唯一实现等强制规则见 [AGENTS.md](../AGENTS.md)。

## 5. 相关文档

- [验证与验收规范](verification.md)
- [发布说明](release.md)
- [路标总表](roadmap.md)
- [已交付路标索引](history/delivered.md)
- [验收证据索引](evidence/README.md)
- [使用指南](user-guide.md)
- [已知限制](known-limitations.md)
- [WYSIWYG 增量方案（候选）](design/wysiwyg-incremental.md)
