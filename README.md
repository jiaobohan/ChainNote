# ChainNote

[English](README.en.md) | 简体中文

ChainNote 是一个使用 Rust + Slint 编写的本地优先 Markdown 桌面编辑器：直接编辑
UTF-8 源文件，不依赖云服务，不上传文档，不采集遥测。

## 当前状态

| 切片 | 范围 | 状态 |
| --- | --- | --- |
| v0.1 | M0–M5：单文档编辑、文档/文件层、Markdown 解析 | 已完成 |
| v0.2 | M5.5–M7：WYSIWYG MVP、导航与写作辅助 | 已完成 |
| v1.0 | M8–M10.9、W2/W3/W4/S1：多标签、文件夹、表格、只读、发布加固 | 进行中，部分待当前平台 GUI/IME 复核 |

逐项状态、待验收项与证据见 [路标总表](doc/roadmap.md)；P7 本地图片（第一阶段
缩略图与源码编辑、第二阶段粘贴文件到 `assets/`）已实现、待验收，归入 v0.3+
候选。最近变更见 [CHANGELOG.md](CHANGELOG.md)。
三平台 CI 与 M9 打包/验收暂缓，详见 [已知限制](doc/known-limitations.md)。

## 功能

- **编辑**：每个标签可在 `Wysiwyg`/`Source` 间切换；WYSIWYG 光标附近显示 Markdown
  标记、其余隐藏；支持粗体/斜体/删除线/行内代码/链接、标题、列表、任务、引用、
  代码围栏、Tab 缩进、撤销/重做、查找/替换与 Markdown 源码剪贴板。
- **Markdown**：CommonMark/GFM 子集；表格按网格渲染并支持单元格内联编辑、增删行/列、
  矩形框选与整表操作；任务复选框、删除线、front matter 折叠面板、HTML 只读占位。
- **本地图片**：独立成行的本地图片按文档目录或绝对路径显示缩略图，点击可编辑源码；
  从文件管理器复制图片文件后粘贴会复制到同目录 `assets/` 并插入相对路径；
  远程/不支持协议与缺失图片降级为占位。
- **工作区**：多标签、标签拖拽重排与批量关闭、最近文件夹、会话与崩溃恢复；
  文件夹懒加载树、节点右键菜单、拖拽移动、隐藏文件夹笔记、底部子节点面板。
- **写作辅助**：大纲跳转与当前章节高亮、字数/阅读时间、只读预览、浅色/深色/跟随
  系统主题、字体/字号/自动换行、状态栏。
- **大文件**：WYSIWYG 与 Source 使用虚拟化行模型，覆盖 1 MB/10 MB 文档的编辑与
  布局路径。

操作与快捷键见 [使用指南](doc/user-guide.md)。

## 快速开始

### 环境要求

通用要求：

- Rust **1.99.1** 工具链（由 `rust-toolchain.toml` 固定），MSRV 1.92，edition 2024
- `rustfmt` 与 `clippy` 组件（`rustup component add rustfmt clippy`）
- 可访问 crates.io 的网络，或已配置的 Cargo 镜像/vendor 目录

**Windows 10/11 x64**：安装 Visual Studio Build Tools 2019/2022 的
“使用 C++ 的桌面开发”工作负载（MSVC 工具链与 Windows SDK）；目标三元组为
`x86_64-pc-windows-msvc`。

**macOS 13+**：安装 Xcode Command Line Tools（`xcode-select --install`）；
Intel 或 Apple Silicon 使用对应 Rust 目标三元组。

**Ubuntu 22.04/24.04**：安装 Slint 后端需要的系统库：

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

### 构建与运行

```bash
cargo build
cargo run

# 打开文件；性能/手工验收必须使用 release（debug 下 Slint 布局明显更慢）
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

Linux 开发时，Dock/任务栏图标由桌面环境按 `.desktop` 与图标主题解析，`cargo run`
本身不安装它们（Wayland 没有窗口图标协议）。一次性安装到用户目录后，之后的
`cargo run` 就会显示正确图标：

```bash
scripts/install-linux-dev.sh              # 桌面条目指向 target/debug/chainnote
scripts/install-linux-dev.sh --release    # 指向 target/release/chainnote
scripts/install-linux-dev.sh --uninstall  # 移除用户级条目和图标
```

脚本只写入 `${XDG_DATA_HOME:-~/.local/share}`，不会覆盖系统安装；移动仓库后需重跑。

开发者示例与原型入口：

```bash
cargo run --release --example spike_wysiwyg_editor -- fixtures/markdown/kitchen-sink.md
```

## 分发与安装（便携版）

当前发布形态是**无需安装的便携包**：Windows x64 的 ZIP 与 Linux x64 的 tar.gz
（Linux 另外可选 AppImage）。没有安装程序、文件关联、自动更新和代码签名；
macOS 包暂不产出（见 [M9 发布收尾](doc/milestones/M9-release-hardening.md)）。

### 生成发布包

```powershell
# Windows：dist/ChainNote-<version>-win-x64/ 与同名 .zip + dist/SHA256SUMS.txt
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -SkipChecks  # 跳过质量门禁
```

```bash
# Linux（建议在 Ubuntu 22.04 上构建，与声明的 glibc 基线一致）
scripts/package-linux.sh              # 需要 appimagetool 才会额外产出 AppImage
SKIP_APPIMAGE=1 scripts/package-linux.sh
```

两个脚本都会先跑 `scripts/check.*`，再把 `chainnote(.exe)`、`README.md`、`LICENSE`、
`CHANGELOG.md`、`THIRD_PARTY_NOTICES.md` 放进按版本命名的目录，压缩后输出
SHA-256。Windows 包使用静态 MSVC CRT，不需要安装 Visual C++ 运行库；图标与版本
资源由 `build.rs` 通过 `packaging/windows/chainnote.rc` 嵌入。图标源是
`ui/icon.svg`：`scripts/gen-icon.ps1`（Windows）或 `scripts/gen-icon.sh`
（Linux/macOS）按 16/24/32/48/64/128/256 逐尺寸渲染到 `packaging/icons/`，PS1
再把同一批位图打包成 `chainnote.ico`；`ui/icon.png` 与 256 档必须字节一致。
`build.rs` 会校验各档尺寸、`.ico` 条目和这两个 256 文件，缺少 Windows SDK 的
`rc.exe` 时构建降级为无图标并警告，打包脚本则把它当作错误。Linux 包在
`share/applications` 与 `share/icons/hicolor` 下携带完整尺寸，复制到
`~/.local/share` 后 Dock/任务栏即可解析 `Icon=chainnote`。

`dist/` 是构建产物，不进入版本库；发布时把压缩包、`SHA256SUMS.txt` 与发布说明
一起上传，并写清版本号与对应提交。便携包只附带本 README、`LICENSE`、`CHANGELOG.md`
与 `THIRD_PARTY_NOTICES.md`；`doc/` 下的完整文档需从源码仓库获取。

### 使用方式

- Windows：解压后直接运行 `chainnote.exe`，可把任意 `.md` 文件路径作为参数；
  从网络下载的未签名程序首次运行会出现 SmartScreen 提示（“更多信息 → 仍要运行”）。
- Linux：解压后运行 `./chainnote`，或给 AppImage `chmod +x` 后直接执行；
  文件对话框走 xdg-desktop-portal，缺少 portal 的桌面环境下打开/另存对话框会失败。
  便携包里的 `share/` 是桌面集成目录：`cp -r share/* ~/.local/share/` 后，
  Wayland/X11 的 Dock 与任务栏才能通过 `chainnote.desktop` 显示应用图标。
- 配置、会话、恢复草稿与 `panic.log` 写在本机用户目录（见下文），卸载只需删除
  程序目录，不会自动删除这些数据。

### 许可

ChainNote 以 **GPL-3.0-only** 发布（见 `LICENSE`）。分发二进制时必须同时提供对应
源码，并保留 `THIRD_PARTY_NOTICES.md`；该文件由 `scripts/gen-notices.ps1` 从
`Cargo.lock` 生成，覆盖 Windows x64 与 Linux x64 的构建输入。Slint 采用
GPLv3/商业双许可，本项目按 GPLv3 使用。

## 设置与数据位置

设置保存为 `config.json`，不包含文档正文或完整文档路径：

| 平台 | 路径 |
| --- | --- |
| Windows | `%APPDATA%\ChainNote\config.json` |
| macOS | `~/Library/Application Support/ChainNote/config.json` |
| Linux | `$XDG_CONFIG_HOME/chainnote/config.json`（未设置时为 `~/.config/chainnote/config.json`） |

点击工具栏“设置”或 `Primary+,` 打开设置界面，可配置主题、字体/字号、自动换行、
按原边距居中、切换标签展开、会话恢复、崩溃草稿恢复等。非法值、损坏 JSON 或未来
版本会回退默认值并在错误条提示；设置写入失败不会阻塞编辑。应用不发送遥测，也不
自动发起网络请求；崩溃时写入 `panic.log`（只含 panic 位置和消息，不记录正文）。
完整说明见 [使用指南](doc/user-guide.md#10-设置与数据位置)。

## 已知限制

- 只支持 UTF-8；非法 UTF-8 返回字节偏移；混合换行/孤立 CR 保存为 LF；非 UTF-8
  路径的 UI 展示可能 lossy。
- 精确光标/选区要求等宽（网格兼容）字体；比例字体可显示和编辑，但点击/拖选
  位置不保证，非等宽字体会警告。CJK 标点仅局部避头尾（完整 UAX #14 暂缓）；
  无斜体字形的 CJK 仅用色调区分。
- 本地图片仅支持独立成行的图片；行内图片仍显示原始 Markdown；图片刷新/自然尺寸、
  剪贴板位图/截图粘贴与拖放插入尚未实现；文件粘贴固定复制到文档同目录 `assets/`。
- 文件夹没有文件监视，外部新增/删除需手动刷新；外部修改只在标签切换、再次打开与
  保存前检查。
- 符号链接不列出；文件夹自身隐藏笔记不显示；文件树不提供键盘 `F2`/`Delete`、
  批量多选；文件操作不可撤销。
- HTML 实体不还原；复制/剪切输出 Markdown 纯文本，不提供富文本/HTML 剪贴板。
- 窗口宽度变化后的重新换行按视口锚点恢复，极端情况下可能有一行以内偏差。
- macOS/Linux 的 GUI 验收尚未完成；安装包、签名/公证与 macOS 包暂缓。

完整清单见 [已知限制](doc/known-limitations.md)。

## 开发与质量门禁

在仓库根目录运行：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

使用脚本一次跑完全部门禁：

```powershell
# Windows PowerShell
.\scripts\check.ps1

# M9 发布基准（release，手动；包含 10 MB/20k 行/10 标签）
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

```bash
# macOS / Linux
./scripts/check.sh
```

UI 手工验收截图（当前开发平台为 Debian 13 / KDE Wayland）：

```bash
# 延迟 2 秒后截取活动窗口
./scripts/capture-window.sh doc/evidence/<milestone>/window.png 2000
```

Windows 仍可使用 `spikes/capture-window.ps1`。

门禁与证据规范见 [验证规范](doc/verification.md)。CI 门禁按 2026-11-02 范围变更
暂缓，开发期只在本机运行；贡献约定见 [AGENTS.md](AGENTS.md)。

### 离线或镜像环境

无法访问 crates.io 时，可在 `~/.cargo/config.toml` 配置 Cargo 镜像，或使用
`cargo vendor` 离线构建。Cargo 可能继承失效的系统代理（例如 Git 的
`http.proxy=localhost:...`）；遇到网络错误时清除 Cargo 代理或显式指定可用代理。
本地镜像配置不要提交到仓库。

## 版本管理

- **单一事实来源**：`Cargo.toml` 的 `version`（SemVer）。它自动流入 exe 的
  `VERSIONINFO`（`FileVersion`/`ProductVersion`）、便携包目录名与压缩包名；打包
  脚本还会校验 exe 的 `ProductVersion` 与之一致。
- **改版本**：

  ```powershell
  powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 0.2.0
  ```

  脚本会改写 `Cargo.toml`、用 `cargo update --workspace` 刷新 `Cargo.lock`，并打印
  后续发布步骤。预发布版本（如 `0.2.0-rc.1`）可用：`VERSIONINFO` 的字符串字段保留
  后缀，数字字段取 `0,2,0,0`。
- **发布步骤**：

  1. 运行上面的 bump 脚本；
  2. 把 `CHANGELOG.md` 的 `[Unreleased]` 段改成 `## [0.2.0] — YYYY-MM-DD`；
  3. 跑 `scripts/check.ps1` 过门禁，再跑打包脚本；
  4. 提交后打标签：`git tag -a v0.2.0 -m "ChainNote 0.2.0"`，并附对应源码归档；
  5. 把压缩包、`SHA256SUMS.txt` 与证据一起归档。

- **自检**：`scripts/bump-version.ps1 -Check` 对比 `Cargo.toml`、`Cargo.lock` 与
  `CHANGELOG.md`；锁文件不一致时返回非零退出码。
- **0.x 语义**：1.0 之前不承诺兼容；功能或行为变化升 MINOR，修复升 PATCH。

## 仓库结构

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

## 相关文档

- [路标总表](doc/roadmap.md)
- [使用指南](doc/user-guide.md)
- [已知限制](doc/known-limitations.md)
- [验证与验收规范](doc/verification.md)
- [贡献与代理约定](AGENTS.md)
- [变更记录](CHANGELOG.md)
- [M1 文档核心与文件读写](doc/milestones/M1-document-core.md)
- [ADR-0003 原子保存策略](doc/decisions/ADR-0003-atomic-save.md)
