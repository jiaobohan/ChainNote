# ChainNote 开发说明

> 本文件收录从 README 下沉的开发者内容：环境依赖、构建运行、质量门禁、仓库结构。
> 打包与版本发布见 [release.md](release.md)；门禁口径与证据规范见
> [verification.md](verification.md)；贡献规则见 [AGENTS.md](../AGENTS.md)。

## 1. 环境要求

通用要求：

- Rust **1.99.1** 工具链（由 `rust-toolchain.toml` 固定），MSRV 1.92，edition 2024
- `rustfmt` 与 `clippy` 组件（`rustup component add rustfmt clippy`）
- 可访问 crates.io 的网络，或已配置的 Cargo 镜像/vendor 目录

**Windows 11 x86_64（amd64）**：安装 Visual Studio Build Tools 2019/2022 的
“使用 C++ 的桌面开发”工作负载（MSVC 工具链与 Windows SDK）；目标三元组为
`x86_64-pc-windows-msvc`。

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

> macOS、Windows 10、Ubuntu/其他 Linux 发行版与非 amd64 架构不在 v1.0 支持
> 范围（ADR-0017）；它们可能仍能构建，但不在验收与发布承诺内。

## 2. 构建与运行

```bash
cargo build
cargo run

# 打开文件；性能/手工验收必须使用 release（debug 下 Slint 布局明显更慢）
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

### Linux 开发期图标

Dock/任务栏图标由桌面环境按 `.desktop` 与图标主题解析，`cargo run` 本身不安装
它们（Wayland 没有窗口图标协议）。一次性安装到用户目录后，之后的 `cargo run`
就会显示正确图标：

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

四个门禁命令与判定口径以 [verification.md](verification.md) 第 1 节为准；本地可用
脚本一次跑完：

```bash
./scripts/check.sh        # Windows: .\scripts\check.ps1
```

M9 发布基准（release，手动；包含 10 MB/20k 行/10 标签）：

```bash
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

UI 手工验收截图（当前开发平台为 Debian 13 / KDE Wayland）：

```bash
# 延迟 2 秒后截取活动窗口
./scripts/capture-window.sh doc/evidence/<milestone>/window.png 2000
```

Windows 仍可使用 `spikes/capture-window.ps1`。测试分层、证据格式与性能口径见
[verification.md](verification.md)。CI 门禁按 2026-11-02 范围变更暂缓，开发期只在
本机运行。

### 离线或镜像环境

无法访问 crates.io 时，可在 `~/.cargo/config.toml` 配置 Cargo 镜像，或使用
`cargo vendor` 离线构建。Cargo 可能继承失效的系统代理（例如 Git 的
`http.proxy=localhost:...`）；遇到网络错误时清除 Cargo 代理或显式指定可用代理。
本地镜像配置不要提交到仓库。

## 4. 仓库结构

```text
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
- [使用指南](user-guide.md)
- [已知限制](known-limitations.md)
