# ChainNote

**本地优先的 Markdown 桌面编辑器，文件始终是磁盘上的 `.md`。**
渲染与源码随标签一键切换，界面由原生控件绘制、不嵌入浏览器；没有云同步、上传和遥测。

[下载便携包](https://gitee.com/jiaobohan/chain-note/releases) ·
[使用指南](doc/user-guide.md) · [从源码运行](#从源码运行) ｜ 许可 GPL-3.0-only

| 渲染视图 | 源码视图 |
| --- | --- |
| ![渲染视图](doc/assets/screenshot-wysiwyg.png) | ![源码视图](doc/assets/screenshot-source.png) |

## 为什么用它

- **文件始终是普通 `.md`**：打开即编辑原始 UTF-8 文件，保存为同目录原子替换，没有导入导出和私有格式。
- **渲染与源码一键切换**：光标附近显示 Markdown 标记，需要精确控制时切到源码模式。
- **原生渲染，不是 WebView**：界面由 Slint 原生控件绘制，不依赖浏览器内核。
- **便携即用**：解压运行，配置与会话在用户目录，删掉程序目录即卸载。

## 30 秒上手

1. 解压运行：Windows 双击 `chainnote.exe`，Debian 13 执行 `./chainnote`；也可把 `.md` 路径作为参数。
2. 直接打字就是 Markdown：光标所在行显示标记，移开即渲染。
3. `Ctrl+Shift+E` 在渲染/源码间切换，每个标签各自保留视图。
4. `Ctrl+S` 原子保存：保留原换行风格，失败不改动原文件。

完整快捷键见[使用指南 §4](doc/user-guide.md#4-快捷键)。

## 功能

- **两种视图**：每个标签独立切换；粗体、斜体、删除线、行内代码、链接、标题、列表、任务、引用、代码围栏、Tab 缩进、撤销/重做、查找替换。
- **表格**：按网格编辑，可增删行列。→ [表格说明](doc/user-guide.md#5-表格)
- **本地链接**：相对路径、文档内锚点、跨文件 `a.md#标题` 直接跳转，输入目标时补全标题与文件路径。
- **本地图片**：独立成行的图片显示缩略图；粘贴文件管理器中的图片会复制到同目录 `assets/` 并插入相对路径。→ [图片说明](doc/user-guide.md#6-图片)
- **工作区**：多标签拖拽重排、批量关闭、锁定与堆叠；文件夹懒加载树、右键菜单、拖拽移动；最近文件夹、会话与崩溃恢复。
- **写作辅助**：大纲跳转与当前章节高亮、字数与阅读时间、只读预览、浅色/深色/跟随系统主题、字体字号与自动换行。
- **大文件**：两种视图都使用虚拟化行模型，1 MB/10 MB 文档可正常编辑。
- **界面语言**：简体中文与英文，默认跟随系统，设置中切换后重启生效。

Markdown 覆盖 CommonMark/GFM 子集，含任务复选框、删除线、front matter 折叠面板与 `.<folder>.md` 文件夹笔记；HTML 以只读占位呈现，不执行脚本。

## 下载与运行

便携包，无需安装；不提供安装程序、文件关联、自动更新与代码签名。

- **Windows 11 amd64**：从 [Releases](https://gitee.com/jiaobohan/chain-note/releases) 下载 ZIP，解压运行 `chainnote.exe`。未签名程序首次运行会触发 SmartScreen 提示（“更多信息 → 仍要运行”）。
- **Debian 13 amd64**：下载 tar.gz 解压运行 `./chainnote`，或使用 AppImage（`chmod +x` 后直接执行）。

Debian 包要求 glibc 2.35+，并依赖系统提供 fontconfig/freetype；文件对话框走 xdg-desktop-portal，缺少 portal 的桌面环境下打开/另存会失败。要让 Dock 与任务栏显示图标，运行一次 `./install-desktop.sh`（移动目录后需重跑，`./uninstall-desktop.sh` 移除），详见[使用指南 §12](doc/user-guide.md#12-debian-13-桌面集成)。

配置、会话、恢复草稿与 `panic.log` 写在用户目录，见[设置与数据位置](#设置与数据位置)；Windows 卸载只需删除程序目录。升级时先关闭应用，用新包替换程序目录并保留旧目录，步骤见[发布说明 §8](doc/release.md#8-升级与回滚)。

## 支持的系统与版本

| 平台 | 版本 | 状态 |
| --- | --- | --- |
| Debian Linux | 13 (trixie) x86_64（amd64）/ KDE Plasma 6 Wayland | 支持 |
| Windows | 11 x86_64（amd64） | 支持 |

正式支持范围只有 Windows 11 amd64 与 Debian 13 amd64（[ADR-0017](doc/decisions/ADR-0017-supported-platforms.md)），其他平台与架构不产出发布包。v1.0 功能范围已完成，发布收尾进行中；逐项状态与验收证据见[路标总表](doc/roadmap.md)。

## 设置与数据位置

设置保存为 `config.json`，不含文档正文或完整文档路径：

| 平台 | 路径 |
| --- | --- |
| Windows | `%APPDATA%\ChainNote\config.json` |
| Debian 13 | `$XDG_CONFIG_HOME/chainnote/config.json`（默认 `~/.config/chainnote/config.json`） |

工具栏“设置”或 `Ctrl+,` 可配置主题、字体/字号、自动换行、写作栏居中、切换标签展开、标签页堆叠、会话恢复、崩溃草稿恢复与界面语言。非法值、损坏 JSON 或未来版本会回退默认值并在错误条提示，设置写入失败不阻塞编辑。应用不发送遥测，不自动发起网络请求；崩溃时写入 `panic.log`（只含 panic 位置和消息）。

## 已知限制

- 只支持 UTF-8；混合换行保存为 LF。
- 精确光标与选区要求等宽字体；比例字体可显示和编辑，但点击与拖选位置不保证。
- 没有文件监视：外部改动只在切换/打开标签与保存前检查。
- 链接在本应用内打开，不交给系统默认程序；不支持显式 `{#id}` 与 HTML 锚点，只识别标题生成的锚点。
- 本地图片只支持独立成行，行内图片仍显示原始 Markdown。
- 不提供安装程序、文件关联、自动更新与代码签名；界面语言只有简体中文与英文。

完整清单见[已知限制](doc/known-limitations.md)。

## 从源码运行

需要 Rust **1.99.1**（`rust-toolchain.toml` 已固定，MSRV 1.92）。Windows 11 需要 MSVC Build Tools，Debian 13 需要 Slint 的系统库。

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

构建环境、质量门禁与仓库结构见[开发说明](doc/development.md)，分层规则与完成定义见 [AGENTS.md](AGENTS.md)。

## 反馈与贡献

- 问题与建议：[Gitee Issues](https://gitee.com/jiaobohan/chain-note/issues)
- 变更历史：[CHANGELOG.md](CHANGELOG.md)
- 贡献约定与分层规则：[AGENTS.md](AGENTS.md)

## 许可

ChainNote 以 **GPL-3.0-only** 发布（见 [LICENSE](LICENSE)）。分发二进制时必须同时提供对应源码并保留 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
Slint 采用 GPLv3/商业双许可，本项目按 GPLv3 使用。

## 文档地图

| 想了解 | 文档 |
| --- | --- |
| 功能操作与快捷键 | [使用指南](doc/user-guide.md) |
| 已知限制 | [已知限制](doc/known-limitations.md) |
| 打包、桌面集成、升级与回滚 | [发布说明](doc/release.md) |

开发者入口：架构决策 [ADR 索引](doc/decisions/README.md) ｜ 路标与验收证据 [路标总表](doc/roadmap.md)、[证据索引](doc/evidence/README.md) ｜ 已交付路标 [历史索引](doc/history/delivered.md) ｜ 质量门禁 [验证规范](doc/verification.md)

便携包附带完整的 `doc/`、`AGENTS.md`、本 README、`LICENSE`、`CHANGELOG.md` 与 `THIRD_PARTY_NOTICES.md`。
