# ChainNote

ChainNote 是一款本地优先的 Markdown 桌面编辑器，直接编辑 UTF-8 Markdown 文件，在同一个标签内提供“渲染”（Wysiwyg）与“源码”（Source）两种模式；无需浏览器，也不依赖云服务。

- 本地优先：文档始终保存在本地，不上传文档、不采集遥测、不发起后台网络请求。
- 原生桌面：支持 Windows 11（amd64）与 Debian 13（amd64，KDE Plasma 6 / Wayland）。
- 安全默认：原始 HTML 只按可编辑纯文本显示，不渲染、不执行脚本，也不加载远程图片和其他资源。

## 界面截图

| 渲染视图 | 源码视图 |
| --- | --- |
| ![渲染视图](doc/assets/screenshot-wysiwyg.png) | ![源码视图](doc/assets/screenshot-source.png) |

## 核心特点

### 大文档可用

- 打开、浏览和编辑大文档依然流畅：渲染与源码模式都只加载当前屏幕附近的内容，长文档不会被截断，全文选择、复制、查找、撤销和重做都作用于完整文档。
- 查找与替换、大纲和标题锚点跳转会直接定位到目标并滚动到合适位置。
- 10 MB 级、约 2 万行的文档打开、编辑和滚动保持可用；更大的文件仍可尝试打开，但不承诺固定的性能上限。

### 节点模式：把文件和文件夹都当作笔记

- 文件与文件夹在文件树中都是可展开的节点，层级清晰；想按系统文件夹方式浏览时，可在设置中关闭。
- 每个文件夹本身也是一篇笔记：点击文件夹即可编辑它的内容；内容保存在该文件夹内一个默认不显示在文件树中的同名笔记里，不会和普通子文件混在一起。
- 普通 Markdown 文件也能直接添加子节点：第一次添加时会自动整理为文件夹节点，你看到的标题、正文、标签和编辑状态都不变，不需要手动迁移。
- 子节点面板展示当前笔记的直接子节点和开头内容摘要，可拖动分割线调整高度。

## 快速开始

1. 从 Releases 下载对应平台的便携包并解压；Debian 如需 Dock/任务栏图标，先运行包内 `./install-desktop.sh`。
2. 启动 `chainnote.exe`（Windows）或 `chainnote`（Debian），打开或新建 Markdown 文件；`Primary+O` 打开文件，`Primary+Shift+K` 打开文件夹。
3. 用 `Primary+Shift+E` 在 `Wysiwyg` 与 `Source` 之间切换；`Primary+F` / `Primary+H` 查找与替换；`Primary+,` 打开设置。
4. 完整操作说明、快捷键与界面元素见[使用指南](doc/user-guide.md)。

## 从源码运行

需要 Rust **1.99.1**（`rust-toolchain.toml` 已固定，MSRV 1.92）；Windows 11 需要 MSVC Build Tools，Debian 13 需要 Slint 的系统库。构建环境、质量门禁与仓库结构见 `doc/development.md`，分层规则见 `AGENTS.md`。

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

## 设置与数据

设置保存在用户配置目录，不包含文档正文或完整文档路径；会话与崩溃恢复草稿同样位于用户数据目录，不会写进程序目录。

可用设置包括界面语言、主题、编辑器字体与字号、自动换行、写作栏居中、标签页堆叠、节点模式、显示文件夹笔记、会话恢复与崩溃草稿恢复等。

各平台的具体路径、文件格式与异常处理见[使用指南](doc/user-guide.md)与[发布说明](doc/release.md)。

## 已知限制

- 仅支持 UTF-8 文本文件，不提供编码选择或自动转码。
- 换行风格会尽量保留；混合换行的文件保存时统一为 LF。
- 不监视文件系统的外部变化；外部新增或删除需手动刷新，外部修改在切换标签、重新打开文件或保存前检查。
- 原始 HTML 只按纯文本显示，不渲染、不执行脚本、不加载远程资源，也不还原 HTML 实体。
- 鼠标点击与选区定位需要等宽字体；比例字体可以显示和编辑，但交互定位不保证准确。
- 不提供协同编辑、账号、云同步、插件系统、移动端、PDF/Word 导出、数学公式、Mermaid、Wiki 链接、显式锚点 ID 或 Git 集成。
- 完整已知限制与行为边界见[已知限制](doc/known-limitations.md)。

## 文档入口

随便携包分发的用户文档（可离线阅读）：

- [使用指南](doc/user-guide.md)：界面、操作、快捷键、表格、图片、会话、文件夹与设置。
- [已知限制](doc/known-limitations.md)：行为边界与未实现能力。
- [发布说明](doc/release.md)：便携包、打包、图标、版本、许可、升级与回滚。
- [变更记录](CHANGELOG.md)、[第三方声明](THIRD_PARTY_NOTICES.md)、[许可证](LICENSE)。

## 反馈与许可

问题反馈请在源码仓库的 Issues 中提交，并注明操作系统版本、ChainNote 版本、复现步骤与可公开的样例文件；请勿附上敏感文档正文。

ChainNote 以 **GPL-3.0-only** 发布，详见[许可证](LICENSE)；第三方依赖声明见[第三方声明](THIRD_PARTY_NOTICES.md)。
