# ChainNote

ChainNote 是一款本地优先的 Markdown 桌面编辑器，直接编辑 UTF-8 Markdown 文件，在同一个标签内提供“渲染”（Wysiwyg）与“源码”（Source）两种模式；无需浏览器，也不依赖云服务。

- 本地优先：文档始终保存在本地，不上传文档、不采集遥测、不发起后台网络请求。
- 原生桌面：支持 Windows 11（amd64）与 Debian 13（amd64，KDE Plasma 6 / Wayland）。
- 安全默认：原始 HTML 只按可编辑纯文本显示，不渲染、不执行脚本，也不加载远程图片和其他资源。

**简体中文** | [English](README.en.md)

## 界面截图

| 渲染视图 | 源码视图 |
| --- | --- |
| ![渲染视图](doc/assets/screenshot-wysiwyg.png) | ![源码视图](doc/assets/screenshot-source.png) |

## 核心特点

- 本地优先、原生渲染：直接编辑 Markdown，Wysiwyg/Source 同标签切换；原始 HTML 仅作可编辑纯文本，不渲染、不执行脚本，也不加载远程资源。
- 大文档可用：渲染与源码模式仅加载视口附近内容，长文档不会被截断，查找、复制、撤销和重做作用于完整文档。
- 遗留编码只读查看：可自动识别 UTF-16、GBK/GB18030、Big5、Shift_JIS 等文本编码并以源码只读显示，可在状态栏手动切换显示编码，不修改原文件字节。
- 节点模式：文件与文件夹都是可展开节点，文件夹本身可作为笔记；首次为普通文件添加子节点时自动整理为文件夹节点，子节点面板显示直接子节点与开头摘要。

完整功能与操作见[使用指南](doc/user-guide.md)，已知限制见[已知限制](doc/known-limitations.md)。

## 快速开始

1. 从 Releases 下载对应平台的便携包并解压；Debian 如需 Dock/任务栏图标，先运行包内 `./install-desktop.sh`。
2. 启动 `chainnote.exe`（Windows）或 `chainnote`（Debian），打开或新建 Markdown 文件，或打开本地文件夹。
3. 在标签内切换 `Wysiwyg`/`Source`，使用查找替换、格式快捷键或设置；完整操作、快捷键与界面元素见[使用指南](doc/user-guide.md)。

## 从源码运行

需要 Rust 工具链（版本由 `rust-toolchain.toml` 固定，MSRV 见 `Cargo.toml`）；Windows 11 需要 MSVC Build Tools，Debian 13 需要 Slint 的系统库。构建环境、质量门禁与仓库结构见 `doc/development.md`，分层规则见 `AGENTS.md`。

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

## 设置与数据

设置保存在用户配置目录，不包含文档正文或完整文档路径；会话与崩溃恢复草稿同样位于用户数据目录，不会写进程序目录。可用设置、各平台路径与异常处理见[使用指南](doc/user-guide.md)第 10 节。

## 已知限制

完整已知限制与行为边界见[已知限制](doc/known-limitations.md)。

## 文档入口

随便携包分发的用户文档：

- [使用指南](doc/user-guide.md)：界面、操作、快捷键、表格、图片、会话、文件夹与设置。
- [已知限制](doc/known-limitations.md)：行为边界与未实现能力。
- [发布说明](doc/release.md)：便携包、打包、图标、版本、许可、升级与回滚。
- [变更记录](CHANGELOG.md)、[第三方声明](THIRD_PARTY_NOTICES.md)、[许可证](LICENSE)。

## 反馈与许可

问题反馈请在源码仓库的 Issues 中提交，并注明操作系统版本、ChainNote 版本、复现步骤与可公开的样例文件；请勿附上敏感文档正文。

ChainNote 以 **GPL-3.0-only** 发布，详见[许可证](LICENSE)；第三方依赖声明见[第三方声明](THIRD_PARTY_NOTICES.md)。
