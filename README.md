# ChainNote

**本地优先的 Markdown 桌面编辑器。**
直接编辑磁盘上的 UTF-8 源文件，所见即所得与源码模式随标签切换，单窗口多标签，没有云同步、上传和遥测。

[下载便携包](https://gitee.com/jiaobohan/chain-note/releases) ·
[使用指南](doc/user-guide.md) · [从源码运行](#从源码运行) ｜ 许可 GPL-3.0-only

![ChainNote 工作区：多标签、WYSIWYG 渲染与底部状态栏](doc/evidence/UI-crimson-palette/light-workspace.png)

## 为什么用它

- **文件始终是普通 `.md`**：打开即编辑原始 UTF-8 文件。
- **渲染与源码随时切换**：光标附近显示 Markdown 标记，需要精确控制时一个按钮切到源码模式。
- **原生渲染，不是 WebView**：界面由 Slint 原生控件绘制，不依赖浏览器内核。
- **便携包即用**：Windows/Linux 解压即运行，配置与会话写在用户目录；删除程序目录即可卸载，Linux 的桌面集成可用 `uninstall-desktop.sh` 移除。

## 当前状态

| 版本 | 范围 | 状态 |
| --- | --- | --- |
| v1.0 | M0–M10.9（含 M8.5、W1–W4、S1、P7/P9/P10）及 P1/P2（待验收）：单文档编辑、WYSIWYG/表格/只读、多标签/会话、文件夹工作区、设置与发布加固 | 功能完成；M9 发布收尾进行中 |

逐项状态与验收证据见[路标总表](doc/roadmap.md)。

## 功能

- **两种视图**：每个标签可在 `渲染`/`源码` 间切换；支持粗体、斜体、删除线、行内代码、链接、标题、列表、任务、引用、代码围栏、Tab 缩进、撤销/重做与查找替换。
- **Markdown**：CommonMark/GFM 子集；表格按网格编辑，可增删行列；任务复选框、删除线、front matter 折叠面板，HTML 以只读占位呈现。链接支持相对路径、文档内标题锚点与跨文件 `a.md#标题` 跳转；链接对话框或正文中的链接目标 `[文字]` 后键入 `(#` 可补全标题；`notes/a.md#` 会读取目标 Markdown 文件；`(folder)` 映射到隐藏文件夹笔记；设置可显示 `.<folder>.md`。输入本地路径时会提示工作区/当前目录中的文件、非 Markdown 文件和目录；非 Markdown 文件选择后按 Source 打开。
- **本地图片**：独立成行的本地图片直接显示缩略图，点击可编辑源码；粘贴文件管理器复制的图片会复制到同目录 `assets/` 下并插入相对路径。
- **工作区**：多标签、拖拽重排与批量关闭、最近文件夹、会话与崩溃恢复；文件夹懒加载树、右键菜单、拖拽移动与底部子节点面板。
- **写作辅助**：大纲跳转与当前章节高亮、字数与阅读时间、只读预览、浅色/深色/跟随系统主题、字体字号与自动换行设置。
- **大文件**：WYSIWYG 与 Source 都使用虚拟化行模型，1 MB/10 MB 文档可正常编辑。
- **界面语言**：简体中文与英文，默认跟随系统，在设置中切换后重启生效。

界面与快捷键见[使用指南](doc/user-guide.md)。

## 下载与运行

当前发布形态是**无需安装的便携包**：Windows x64 的 ZIP 与 Linux x64 的 tar.gz（Linux 另可选 AppImage）。没有安装程序、文件关联、自动更新和代码签名。

从 [Releases](https://gitee.com/jiaobohan/chain-note/releases) 下载后：

- **Windows**：解压运行 `chainnote.exe`，可把任意 `.md` 文件路径作为参数。从网络下载的未签名程序首次运行会触发 SmartScreen 提示（“更多信息 → 仍要运行”）。
- **Linux**：解压运行 `./chainnote`，或给 AppImage `chmod +x` 后直接执行。当前 Linux 包在 Debian 13 构建，硬性要求 glibc 2.35+（Ubuntu 22.04 基线）；产物里的 `GLIBC_2.39` 只是可选弱符号，2.35 加载器会警告后继续。Ubuntu 22.04/24.04 尚未完整 GUI 实跑；便携包依赖系统提供 fontconfig/freetype 等运行库（桌面版通常已预装）。文件对话框走 xdg-desktop-portal，缺少 portal 的桌面环境下打开/另存会失败。便携包里的 `install-desktop.sh` 会把桌面项与图标装到用户数据目录，并把启动器指向解压后的二进制；运行后 Dock 与任务栏才能显示应用图标（`uninstall-desktop.sh` 可移除，移动目录后需重跑）。

配置、会话、恢复草稿与 `panic.log` 写在用户目录（见[设置与数据位置](#设置与数据位置)）；Windows 卸载只需删除程序目录，Linux 若运行过 `install-desktop.sh` 需先执行 `./uninstall-desktop.sh`。

升级时先关闭应用，用新包替换程序目录并保留旧目录；设置/会话在用户目录，升级前建议备份 `config.json` 与 `session.json`。回滚用上一版压缩包覆盖程序目录，详见[发布说明的升级与回滚](doc/release.md#8-升级与回滚)。

## 支持的系统与版本

| 平台 | 版本 | 状态 |
| --- | --- | --- |
| Debian Linux | 13 (trixie) x86_64 / KDE Plasma 6 Wayland | 正式支持（当前开发与验收平台） |
| Windows | 11 x64（Windows 10 未单独验证） | 历史验证；便携 ZIP 可用，当前未持续复验 |
| Ubuntu Linux | 22.04/24.04 x86_64（glibc ≥ 2.35） | 尽力支持，未完整 GUI 验证 |
| Debian Linux | 12 (bookworm) x86_64 | 尽力支持，未验证 |
| macOS | 13+ | 暂不支持（无发布包） |
| 其他 Linux | glibc < 2.35、非 x86_64 | 不支持 |

正式支持以当前开发平台 Debian 13 为准；其他平台按 best-effort 处理，不阻塞发布。完整矩阵与依据见[平台支持策略](doc/README.md#35-跨平台支持策略)。

## 从源码运行

需要 Rust **1.99.1**（`rust-toolchain.toml` 已固定，MSRV 1.92）。Windows 需要MSVC Build Tools，Linux 需要 Slint 的系统库，详见[开发说明](doc/development.md)。

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

改代码、跑门禁、离线构建与仓库结构同样见[开发说明](doc/development.md)。

## 设置与数据位置

设置保存为 `config.json`，不含文档正文或完整文档路径：

| 平台 | 路径 |
| --- | --- |
| Windows | `%APPDATA%\ChainNote\config.json` |
| macOS | `~/Library/Application Support/ChainNote/config.json` |
| Linux | `$XDG_CONFIG_HOME/chainnote/config.json`（默认 `~/.config/chainnote/config.json`） |

点击工具栏“设置”或 `Primary+,` 可配置主题、字体/字号、自动换行、按原边距居中、切换标签展开、会话恢复、崩溃草稿恢复与界面语言。非法值、损坏 JSON 或未来版本会回退默认值并在错误条提示；设置写入失败不会阻塞编辑。应用不发送遥测，也不自动发起网络请求；崩溃时写入 `panic.log`（只含 panic 位置和消息）。

## 已知限制

- 只支持 UTF-8；非法编码返回字节偏移；混合换行保存为 LF。
- 精确光标/选区要求等宽字体；比例字体可显示和编辑，但点击与拖选位置不保证。
- 本地图片只支持独立成行的图片，行内图片仍显示原始 Markdown。
- 没有文件监视：外部改动只在切换标签、重新打开与保存前检查。
- 界面语言只有简体中文与英文。
- Linux 当前包硬性要求 glibc 2.35+；Ubuntu 22.04/24.04 尚未完整 GUI 实跑。
- macOS 暂无发布包；不提供安装程序与代码签名。

完整清单见[已知限制](doc/known-limitations.md)。

## 反馈与贡献

- 问题与建议：[Gitee Issues](https://gitee.com/jiaobohan/chain-note/issues)
- 贡献约定、分层规则与完成定义：[AGENTS.md](AGENTS.md)
- 变更历史：[CHANGELOG.md](CHANGELOG.md)

## 许可

ChainNote 以 **GPL-3.0-only** 发布（见 [LICENSE](LICENSE)）。分发二进制时必须同时提供对应源码并保留 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
Slint 采用 GPLv3/商业双许可，本项目按 GPLv3 使用。

## 文档地图

| 想了解 | 文档 |
| --- | --- |
| 功能操作与快捷键 | [使用指南](doc/user-guide.md) |
| 项目进度与验收证据 | [路标总表](doc/roadmap.md) |
| 已知限制 | [已知限制](doc/known-limitations.md) |
| 构建环境、命令与仓库结构 | [开发说明](doc/development.md) |
| 打包、发布说明、升级/回滚与版本发布 | [发布说明](doc/release.md) |
| 质量门禁与证据规范 | [验证规范](doc/verification.md) |

便携包附带完整的 `doc/`、`AGENTS.md`、本 README、`LICENSE`、`CHANGELOG.md` 与 `THIRD_PARTY_NOTICES.md`；截图与文档可离线阅读。
