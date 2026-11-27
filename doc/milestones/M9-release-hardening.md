# M9 性能、可靠性与发布

| 项目 | 内容 |
| --- | --- |
| 状态 | 进行中（设置/性能/可靠性/可访问性/文档完成；Linux 便携包构建与解压冒烟、发布说明/升级回滚已补；当前正式支持 Debian 13；打包三平台、CI、干净环境验收暂缓） |
| 阶段 | v1.0 |
| 依赖 | M8.5、W2（WYSIWYG 目标版本由 M5.5 决定） |
| 验收方式 | 三平台基准 + 干净环境安装 + 发布检查表 |
| 关联决策 | G6 发布平台/安装包、ADR-0005（WYSIWYG 主目标） |

> **范围提示（2026-11-02）**：WYSIWYG 已提升为主要目标，但其目标版本和 v1.0 切片
> 需在 M5.5 决策后重新基线化；本路标不假设发布时仍是“源码 + 预览”形态。
> M6 源码高亮已取消，不再作为 M9 的前置。
>
> **W2 前置（2026-11-06）**：项目所有者确认“Wysiwyg 自动换行”为 v1.0 必须项，
> 新增 [W2](W2-wysiwyg-word-wrap.md) 与 ADR-0007；W2 已于 2026-11-22 通过当前平台
> GUI/IME 手工验收（无肉眼可见回归，未附截图），并于 2026-11-26 完成 W2-AC7
> 复测后关闭。2026-11-13 W2 增加局部 CJK 避头尾（闭标点不开始可视行、开标点不
> 结束可视行）；完整 UAX #14 暂缓，迁移条件见 ADR-0007 第 3 节。
>
> **UI 变更（2026-11-07）**：M5 分栏预览面板已移除，发布形态为
> Wysiwyg/Source 单页；下方与预览相关的性能/验收项保留为历史范围，M9 发布收尾
> 以 W2/字体度量证据为准。非等宽字体会显示可关闭警告；完整比例字体排序列入
> `roadmap.md` 后续候选 P5（未排期）。

> **范围变更（2026-11-06）**：项目所有者要求本轮实现 M9 时**不包含打包与 CI**。
> 因此本轮完成设置/主题/字体、性能、可靠性、可访问性与用户文档；Windows/macOS/Linux
> 打包、签名/公证、干净环境安装验收、三平台自动化与 LICENSE/第三方声明决策保留为
> **发布收尾项**，在恢复打包/CI 工作时继续，不在本轮声明 v1.0 已发布。
>
> **打包范围收敛（2026-11-15）**：项目所有者确认许可证为 **GPL-3.0-only**，发布形态
> 只做便携版：Windows x64 ZIP + Linux x64 tar.gz（可选 AppImage）。安装包、代码签名/
> 公证、macOS 包与 CI 矩阵仍暂缓。实现与校验见
> [ADR-0009](../decisions/ADR-0009-license-and-portable-packages.md) 与
> `doc/evidence/M9-portable-packages/`：Windows 包已构建、校验并在解压后的独立目录启动
> 验证；Linux 脚本只有语法检查，未在 Linux 环境执行；W2 已于 2026-11-26 关闭
> （W2-AC7 达标，见 `doc/evidence/PERF-phase4/`）。

## 1. 目标

把功能完整的应用收敛为可发布的 v1.0：

- 设置与主题可用；
- 大文件/多标签性能达标；
- 可靠性、错误处理、恢复流程经过系统验证；
- 基本可访问性与高 DPI 在 Windows/macOS/Linux 可用；
- Windows/macOS/Linux 发布包可安装/解压、运行、卸载/清理；
- 文档、许可证、第三方声明、发布流程齐全。

## 2. 独立验收边界

- 只依赖：M0–M8.5；
- 不依赖：后续版本；
- 可单独演示：在干净的 Windows、macOS、Linux 环境分别安装/解压 → 启动 → 打开/编辑/预览/多标签/恢复 → 卸载/清理；
- 不验收：roadmap 第 8 节未排期候选的新功能。

## 3. 范围

### 3.1 包含

- 设置文件与最小设置界面；
- 浅色/深色/跟随系统主题；
- 字体、字号、自动换行、预览默认、会话/恢复开关；
- 性能基准与优化；
- 可靠性/模糊/属性测试；
- 键盘可访问性、焦点、缩放、对比度；
- Windows 便携 ZIP + 安装包；
- macOS Universal `.app` + `.dmg`；
- Linux tar.gz（可选 AppImage）；`.deb` 不在当前范围；
- 三平台自动化验证（CI 或手工/VM）、版本号、变更日志、许可证与第三方声明；
- 用户文档与已知限制。

### 3.2 不包含

- 自动更新器；
- 代码签名/公证证书采购（可选；无签名需分别说明 SmartScreen/Gatekeeper 提示）；
- 多窗口/单实例；
- Windows ARM64 / Linux ARM64 官方包（Tier 2）；
- 插件系统、云同步、协同编辑。

## 4. 设置与主题

### 4.1 设置文件

位置由 `directories` 或等价抽象决定：

- Windows：`%APPDATA%\ChainNote\config.json`
- macOS：`~/Library/Application Support/ChainNote/config.json`
- Linux：`$XDG_CONFIG_HOME/chainnote/config.json`（未设置时 `~/.config/chainnote/config.json`）

要求：版本化 schema、原子写、损坏时回退默认值并提示。

建议字段：

```text
{
  "version": 1,
  "theme": "light" | "dark" | "system",
  "editor": {
    "font_family": "monospace",
    "font_size": 14,
    "word_wrap": true
  },
  "preview": {
    "visible": true,
    "ratio": 0.5
  },
  "session": {
    "restore": true
  },
  "recovery": {
    "enabled": true,
    "interval_secs": 5
  },
  "recent": {
    "max": 10
  }
}
```

规则：

- 非法值（负数、超大字号、比例越界）回退默认值并提示；
- 设置修改即时生效（字体/主题/换行）；
- 恢复默认值不删除用户文档；
- 设置写入失败不阻塞应用运行，显示错误；
- 设置不记录文档正文、完整路径日志。

### 4.2 主题

- 浅色、深色、跟随系统；
- 若目标 Slint 版本/平台无法可靠检测系统主题，允许“跟随系统”退化为浅色，并在文档说明；
- 所有颜色集中到主题模块，编辑器 token、预览、工具栏、状态栏、对话框统一；
- 对比度目标：正文/背景 ≥ 4.5:1；关键控件/焦点可见；
- 主题切换不改变文档内容、不产生脏状态；
- 主题在重启后保留。

### 4.3 字体与换行

- 字体族可配置，默认等宽；必须验证中文/emoji 回退；
- 字号范围限制（如 10–32），非法值回退；
- 自动换行开关影响 Source 与 Wysiwyg（W2）；预览始终按块宽换行；
- 切换换行后光标/滚动位置尽量保持；
- 大文档切换换行不得长时间冻结。

## 5. 性能

### 5.1 基准场景

- 冷启动到可输入；
- 打开 1 MB / 10 MB Markdown；
- 输入到屏幕更新（1 MB，含高亮/预览）；
- 查找 1 MB；
- 全量/增量高亮 1 MB；
- 多标签（10 个 1 MB 文档）内存；
- 空载/Untitled、≤256 KB 小文档内存；
- 10,000/20,000 行源码内存（预览关闭）；
- 1 MB/10 MB 预览内存（块级虚拟化）；
- 空闲 CPU/内存；
- 会话/恢复快照写入耗时。

### 5.2 目标

在固定参考机器、release 构建、至少 5 次测量下：

| 指标 | 目标 |
| --- | --- |
| 冷启动到可输入 | < 1.5 s |
| 打开 1 MB | < 500 ms |
| 打开 10 MB | < 3 s |
| 1 MB Markdown 解析 | < 300 ms |
| 按键到编辑器屏幕更新 p95（1 MB，不含预览防抖） | < 50 ms |
| 预览更新（150 ms 防抖后） | < 300 ms |
| 查找 1 MB | < 200 ms |
| 1 MB 增量高亮 p95 | < 50 ms |
| 空闲 CPU | 接近 0% |
| 空载/Untitled 工作集峰值 | ≤ 100 MB |
| ≤256 KB 文档预览峰值 | ≤ 100 MB |
| 1 MB / 10k 行源码峰值（预览关） | ≤ 200 MB |
| 1 MB 预览峰值（虚拟化） | ≤ 200 MB |
| 20k 行源码峰值（预览关） | ≤ 200 MB |
| 10 MB 文档峰值（预览开/关） | ≤ 300 MB |

> 超过 20,000 行或 10 MB 的文档不承诺固定内存上限；需记录实测并在 UI/文档提示。

若未达标：

- 记录原因、影响、临时缓解；
- 决定是否阻塞发布；
- 不允许静默降低目标。

### 5.3 优化手段（按需）

- 编辑器视口化/分段布局，避免为全文创建布局对象；
- 预览块级虚拟化，限制同时存在的块元素数量；
- 合并全文副本（`Arc<str>`/共享缓冲），设置历史/缓存/字体缓存上限；
- 文本同步从整文本改为增量编辑；
- Markdown 解析/高亮移入工作线程，generation 丢弃过期结果；
- 会话/恢复写入异步化；
- 启动延迟加载非活动标签的预览/大纲；
- 内存回归超过目标 10% 必须阻断合并或记录例外。

## 6. 可靠性

### 6.1 错误处理审计

- 生产路径禁止 `unwrap()`/`expect()` 处理用户可触发错误；
- 文件、设置、会话、恢复、链接打开失败均有用户可见提示；
- 日志使用 `tracing`，不记录正文/敏感路径；
- 安装 panic hook：写日志、尽量保留恢复快照、提示重启；
- 磁盘满/只读/权限错误不损坏原文件。

### 6.2 模糊/属性测试

- 文档编辑 + 撤销/重做：任意操作序列后文本可恢复，不 panic；
- 查找/替换：偏移合法、无重叠、全部替换可撤销；
- Markdown 解析：任意输入不 panic，范围合法；
- 高亮：增量 == 全量，任意输入不越界；
- 会话/恢复 JSON：损坏输入安全降级；
- 可选 `cargo-fuzz`，至少 `proptest` 覆盖核心不变量。

### 6.3 恢复与故障演练

- 编辑中强杀进程 → 恢复草稿；
- 保存时模拟只读/目录不存在 → 原文件完好；
- 会话文件损坏 → 正常启动；
- 恢复目录损坏/权限不足 → 不阻塞启动；
- 磁盘空间不足（可模拟）→ 错误提示、原文件完好。

## 7. 可访问性

- 所有主要操作可仅用键盘完成；
- 焦点顺序合理，焦点指示可见；
- 按钮/输入框有 accessible label/role（按 Slint 能力）；
- 支持 100%/150%/200% 缩放，不裁切关键控件；
- 浅色/深色/高对比度下文字可读；
- 不只用颜色表达脏状态/错误；
- 三平台辅助技术冒烟：
  - Windows：Narrator；
  - macOS：VoiceOver；
  - Linux：Orca（若测试环境可用；不可用则记录限制）；
- 记录 Slint/平台能力限制，不做“完全 WCAG 合规”的未经验证声明。

## 8. 打包与发布

### 8.1 Windows

> 状态（2026-11-15）：便携 ZIP 已实现（`scripts/package-windows.ps1`，静态 CRT、GUI
> 子系统、图标与 `VERSIONINFO`、SHA-256）；安装包未做。

- `cargo build --release` 产物可独立运行；
- 便携 ZIP：exe + 必要资源 + LICENSE + 第三方声明 + README；
- 安装包：Inno Setup 或 WiX（M9 开始时二选一，记录 ADR）；
- 安装包要求：
  - 非管理员安装/用户目录安装优先；
  - 创建开始菜单快捷方式，可选桌面快捷方式；
  - 卸载不删除用户文档/配置（可选询问）；
  - 文件关联 `.md` 为可选项，默认不强制；
  - 版本号/图标/产品名正确；
- 代码签名可选；无签名需在 README 说明 SmartScreen 提示；
- 发布产物附 SHA-256 校验和。

### 8.2 macOS

> 状态（2026-11-15）：按 ADR-0009 暂不产出 macOS 包；本节保留为恢复发布时的要求。

- 构建 Universal `.app`（x86_64 + Apple Silicon arm64）；
- 发布 `.dmg`（拖拽安装到 Applications）或 `.app.zip`；
- `Info.plist`：Bundle ID、版本号、图标、最低系统版本、可选 `.md` 文档类型；
- 签名/公证：
  - Developer ID 签名与 notarization 可选；若未签名/未公证，必须在 README 说明 Gatekeeper 的“右键打开/仍要打开”流程；
  - 不允许把未签名包描述为“无提示安装”；
- 在 macOS 14+ Apple Silicon 与可用的 macOS 13 x86_64 环境验证；
- 安装不需要管理员权限；
- 发布产物附 SHA-256 校验和。

### 8.3 Linux

> 状态（2026-11-20）：`scripts/package-linux.sh` 已提供（tar.gz + 可选 AppImage），
> 携带 `.desktop` 与 16–256 px hicolor 图标，启动时设置 `chainnote` app id；
> 已在 Debian 上完成 tar.gz 构建与暂存验证；AppImage 为可选增强，未做；`.deb` 不在当前范围。
>
> 状态（2026-11-25）：tar.gz 条目按名称排序并统一为 root 属主/2000-01-01 UTC，
> 同一提交连续打包 SHA-256 一致；release 二进制启用 `strip = true`。
>
> 状态（2026-11-27）：Linux tar.gz 从当前工作树重新构建
> （SHA-256 见 `doc/evidence/M9-portable-packages/logs/linux-package.txt`）并完成
> 解压启动冒烟；发布说明、升级/回滚与发布检查进度已补。当前 Debian 13 构建要求
> 硬性要求
> glibc 2.35+（`GLIBC_2.39` 仅为弱符号）；Ubuntu 22.04 加载器级验证通过，完整
> GUI 实跑仍未做。
>
> 状态（2026-11-21）：KDE Wayland 下的 fcitx5 输入改由应用内 D-Bus 桥接提供
> （仅在 KWin 未配置虚拟键盘后端时启用），候选面板在编辑器内绘制；Debian 13 +
> Plasma 6 + fcitx5 5.1.12 本地烟测通过。Linux 正式 IME 验收仍需在 Ubuntu
> 22.04/24.04 及 fcitx5/ibus 环境按手工脚本执行。

- 主发布包为 Linux x64 tar.gz；AppImage 为可选增强，不阻塞发布；`.deb` 不在当前范围；
- 提供 `.desktop` 文件、图标、可选 `.md` MIME 关联；
- glibc 基线 2.35+；2026-11-27 的 Debian 13 产物硬性要求 2.35+，`GLIBC_2.39` 仅为
  可选弱符号；已用 Ubuntu 22.04 的 glibc 2.35 做加载器级验证，完整 GUI 实跑仍待
  做；若提供 AppImage，至少在 Ubuntu 与一个非 Ubuntu 发行版（如 Fedora）冒烟；
- 不要求 root/管理员权限；AppImage 需要可执行权限；
- 无代码签名机制；发布产物附 SHA-256 校验和；
- 文档说明 tar.gz 解压运行与可选 AppImage 的桌面集成/依赖限制。

### 8.4 许可证合规

> 决策（2026-11-15）：项目采用 **GPL-3.0-only**，Slint 按其 GPLv3 分支使用，
> 不采购商业许可；`LICENSE`、`Cargo.toml` 的 `license` 字段、`VERSIONINFO`
> 与 `THIRD_PARTY_NOTICES.md` 已一致落地，详见
> [ADR-0009](../decisions/ADR-0009-license-and-portable-packages.md)。

- **Slint 采用 GPLv3/商业双许可证（以锁定版本的 LICENSE 为准）**；发布前必须明确本项目许可证：
  - 若项目开源且与 GPLv3 兼容，按 GPLv3 发布并满足源码提供义务；
  - 若计划闭源分发，必须取得 Slint 商业许可证；
- 审计所有依赖许可证（`cargo-license`/`cargo-deny`），生成第三方声明；
- 仓库包含 `LICENSE`、`THIRD_PARTY_NOTICES`；
- 未完成许可证决策不得发布。

### 8.5 三平台自动化验证

- CI 门禁在 M0–M8 已暂缓，M9 前必须重新评估：恢复 Windows/macOS/Ubuntu 三平台矩阵
  （fmt、clippy、test、release build），或改用手工/VM 流程并记录证据；
- 缓存依赖；失败阻断合并；
- 发布工作流：版本标签 → 三平台构建 → 测试 → 打包 → 校验和 → 发布说明；
- macOS 产物需覆盖 x86_64 + arm64（Universal 或分别构建后合并）；
- 需要真实 GUI/IME 的验收由手工发布检查表覆盖。

## 9. 文档

发布前必须包含：

- 用户 README：三平台安装/解压、打开/保存、预览、快捷键、恢复位置；
- Markdown 支持矩阵与已知限制（HTML/图片/相对链接/脚注等）；
- 设置说明；
- 三平台故障排查：
  - Windows：SmartScreen；
  - macOS：Gatekeeper/公证状态；
  - Linux：AppImage 可执行权限、桌面集成；
- 三平台配置/会话/恢复目录路径；
- 隐私说明：无遥测、无自动网络请求、恢复文件仅本地；
- `CHANGELOG.md`；
- 许可证与第三方声明；
- 开发者构建/测试说明（三平台）。

## 10. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| M9-AC1 | 设置文件/设置界面/非法值回退正确（三平台路径） | 单元 + 手工 |
| M9-AC2 | 浅色/深色/跟随系统主题在三平台可用，重启保留 | 手工 + 截图 |
| M9-AC3 | 字体/字号/换行设置生效且不破坏光标/滚动；Wysiwyg 软换行见 W2（三平台） | 手工 |
| M9-AC4 | 第 5.2 节性能目标在三平台达标，或逐平台记录例外 | 基准报告 |
| M9-AC5 | 属性/模糊测试覆盖核心不变量，无 panic | 测试输出 |
| M9-AC6 | 恢复/保存/会话故障演练在三平台通过 | 手工 + 日志 |
| M9-AC7 | Windows Narrator、macOS VoiceOver 冒烟；Linux Orca 可用时冒烟（否则记录限制）；键盘/缩放/对比度通过 | 检查表 + 录屏 |
| M9-AC8 | 干净 Windows、macOS、Linux 环境安装/解压、启动、卸载/清理成功 | 手工检查表 |
| M9-AC9 | Windows ZIP/安装包、macOS `.app`/`.dmg`、Linux tar.gz 均可运行；可选 AppImage 若产出也需可运行，校验和正确 | 手工 + 哈希 |
| M9-AC10 | 许可证/第三方声明/三平台用户文档齐全 | 文档审查 |
| M9-AC11 | 三平台自动化验证通过（CI 或手工/VM），无 P0/P1 未解决缺陷 | 验证日志 + 缺陷列表 |
| M9-AC12 | 发布检查表全部完成 | 发布记录 |
| M9-AC13 | 三平台系统拦截提示（SmartScreen/Gatekeeper/可选 AppImage 权限）已实测并写入文档 | 手工 + 文档 |

## 11. 发布检查表

- [ ] 版本号更新（Cargo.toml/安装包/关于对话框一致）；
- [ ] `CHANGELOG.md` 完成；
- [x] `LICENSE`、`THIRD_PARTY_NOTICES` 完成且与 Slint 许可决策一致；
- [x] 全部自动化测试/质量门禁通过（Linux 2026-11-27）；
- [x] 性能与内存基准报告归档（口径见 `verification.md` 7.1）；
- [ ] 干净 Windows VM 安装/卸载/文件关联测试；
- [ ] 干净 macOS（Apple Silicon + 可用的 Intel）`.dmg` 安装/Gatekeeper/卸载测试；
- [ ] 干净 Linux（Ubuntu 22.04/24.04 + 一个非 Ubuntu 发行版）tar.gz 运行/清理测试；可选 AppImage 首次运行测试；
- [ ] 三平台便携包在无开发环境机器运行；
- [ ] 恢复/崩溃演练在三平台通过；
- [ ] 三平台可访问性冒烟；
- [x] 用户文档/已知限制/隐私说明/平台安装说明；
- [ ] 三平台安装包与便携包的 SHA-256；
- [x] 发布说明与升级/回滚说明（按平台）；
- [ ] 标记 Git tag 并归档产物。

### 11.1 收尾进度（2026-11-27）

| 检查项 | 状态 | 说明 |
| --- | --- | --- |
| 支持范围 | 已收窄 | 正式支持仅 Debian 13 x86_64 / KDE Wayland；Windows 11 x64 历史验证；Ubuntu 22.04/24.04、Debian 12 best-effort；macOS、glibc < 2.35、非 x86_64 不支持；矩阵见 `doc/README.md` 3.5 |
| 质量门禁 | 完成 | Debian 13 运行 `bash scripts/check.sh`：46 套件 789 passed / 0 failed / 19 ignored，fmt/clippy/release/large_file 均通过；日志见 `doc/evidence/M9-portable-packages/logs/linux-gates.txt` |
| 性能/内存报告 | 完成 | M9、W2/PERF-phase4 证据已归档；1 MB 软换行 p95 43.10 ms、10 MB 打开 643.6 ms |
| 许可证/第三方声明 | 完成 | GPL-3.0-only、`LICENSE`、`THIRD_PARTY_NOTICES.md`；`cargo-deny` 随 CI 恢复 |
| Linux 便携包 | 部分完成 | 2026-11-27 从当前工作树重建，连续打包 SHA-256 一致（见证据日志），解压启动冒烟通过；Debian 13 产物硬性要求 glibc 2.35+（2.39 为弱符号），Ubuntu 22.04 加载器级验证通过；Ubuntu 22.04/24.04 完整 GUI 实跑未做 |
| 发布说明/升级回滚 | 完成 | `doc/release.md` 第 7、8 节；README 中英文入口已链接升级/回滚说明 |
| Windows 便携包 | 部分完成 | 2026-11-15 历史构建已冒烟；发布前需从同一 release commit 在 Windows 重建并复核 SHA-256 |
| macOS 包 | 暂缓 | 按 ADR-0009 当前不产出 |
| 安装包/签名/公证 | 暂缓 | 不在当前发布形态 |
| 三平台干净环境/CI | 暂缓 | 见 roadmap 范围变更；Ubuntu 22.04/24.04 与 Windows/macOS 验收未做 |
| 版本号/CHANGELOG/Git tag | 未完成 | 0.1.0 保持未发布；打 tag 前合并 `[Unreleased]` 并重建全部平台包 |

## 12. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| Slint 许可证与项目分发方式冲突 | 发布前明确开源/商业许可；必要时购买商业许可证；不绕过 |
| 10 MB/多标签/大文档内存不达标 | 提前基准；视口化 + 预览虚拟化 + 去重；按 `verification.md` 7.1 记录；必要时调整目标并取得确认 |
| 可访问性能力受 Slint 限制 | 做能力范围内的键盘/对比度/缩放；明确限制，不虚假声明 |
| 三平台打包/签名/公证复杂 | 先发便携包（Windows ZIP、macOS `.app.zip`、Linux AppImage）；安装包按平台逐步补齐；签名/公证可选并文档说明 |
| macOS Gatekeeper/公证 | 先发未公证 `.dmg` 并说明右键打开流程；条件允许时做 Developer ID 签名/公证 |
| Linux glibc/AppImage 依赖 | 以 Ubuntu 22.04/24.04 为基线；AppImage 在非 Ubuntu 发行版冒烟；`.deb` 标注依赖 |
| 恢复文件泄露正文 | 用户目录、权限、清理、隐私说明；不写日志 |
| 磁盘满/权限错误损坏文件 | M1 原子写 + M9 故障演练；保留原文件 |
| 三平台环境差异（CI 暂缓） | Windows/macOS/Ubuntu 三平台；锁定依赖；发布前干净环境/VM；M9 前补齐三平台自动化验证 |
| Tier 1 平台功能缺口 | 开发期当前平台 + M9 三平台完整验收；三平台构建须在 M9 前补齐；不允许“Windows 通过即发布” |
| 发布前范围膨胀 | 冻结 v1.0 功能；新需求进入 roadmap 第 8 节未排期候选 |

## 13. 完成定义

- [x] 设置/主题/字体/自动换行（W2：Wysiwyg 软换行）、性能优化、可靠性属性测试与 Windows 性能报告归档；
- [x] 用户文档、设置说明与已知限制；
- [x] 本轮新增自动化与 Windows 手工/截图证据（`doc/evidence/M9/`）；
- [ ] 所有 M9-AC 验收项通过；
- [ ] 发布检查表全部完成；
- [x] W2 Wysiwyg 软换行 GUI/IME 复核通过（2026-11-22 当前平台，无肉眼可见回归，未附截图；Windows 微软拼音历史证据见 `doc/evidence/W2/`）；
- [x] W2-AC7 性能目标通过（2026-11-26 复测：1 MB 无换行 p95 36.96 ms、换行 43.10 ms、rewrap 4.30 ms、10 MB 打开 643.6 ms；证据见 `doc/evidence/PERF-phase4/`）；
- [ ] 三平台 W2 软换行验证随发布收尾；
- [x] 许可证合规确认（GPL-3.0-only + `LICENSE` + `THIRD_PARTY_NOTICES.md`；`cargo-deny` 审计随 CI 恢复补齐）；
- [ ] Windows/macOS/Linux 干净环境安装/运行/卸载证据；
- [ ] 三平台发布包与校验和；
- [ ] 性能/可靠性/可访问性报告按平台归档；
- [ ] roadmap 状态更新为 v1.0 完成。

## 15. 本轮完成情况（2026-11-06）

| AC | 本轮结果 | 证据/说明 |
| --- | --- | --- |
| M9-AC1 | 部分通过（Windows） | `tests/m9_settings.rs`：原子保存、损坏 JSON、未来版本、非法值回退、只读/写失败；`config.json` 路径名；设置界面截图；macOS/Linux 路径待三平台环境 |
| M9-AC2 | 部分通过（Windows） | 浅色/深色截图；跟随系统使用 Slint `Palette.color-scheme`；macOS/Linux 待三平台环境 |
| M9-AC3 | 部分通过（Windows；三平台待发布收尾） | 字号 14→20 与字体 Cascadia Mono→Consolas 运行中生效，中文回退可读；Source 自动换行截图；Wysiwyg 软换行由 W2 实现并归档（ADR-0007） |
| M9-AC4 | 通过（Windows 开发机） | 10 MB 打开约 480–490 ms、工作集峰值约 265 MB；20k 行 24.1 MB；10×1 MB 22.4 MB；1 MB 解析 21 ms |
| M9-AC5 | 通过（本机） | `tests/m9_reliability.rs`：编辑/撤销/重做、replace-all、Markdown/layout 范围、随机设置 JSON |
| M9-AC6 | 部分通过（Windows） | 设置只读/损坏/写失败演练；会话/恢复演练沿用 M8 证据；三平台待补 |
| M9-AC7 | 部分通过（Windows） | 键盘快捷键、Tab 焦点、`SLINT_SCALE_FACTOR=2` 设置对话框截图、浅/深色 WCAG AA 静态检查；Narrator/VoiceOver/Orca 待三平台手工 |
| M9-AC8 | 暂缓 | 打包不在本轮范围 |
| M9-AC9 | 部分通过（Windows） | `dist/ChainNote-0.1.0-win-x64.zip` 构建、SHA-256、PE 子系统/版本资源/无 CRT 依赖校验、解压后启动冒烟均通过；Linux 脚本未在 Linux 环境执行；安装包/签名未做 |
| M9-AC10 | 部分通过 | `LICENSE`（GPL-3.0-only）、`THIRD_PARTY_NOTICES.md`（478 个 crate）、README 分发/安装/许可说明已补齐；发布说明与升级/回滚说明待补 |
| M9-AC11 | 暂缓 | CI 与三平台自动化不在本轮范围 |
| M9-AC12 | 未完成 | 发布检查表依赖打包收尾 |
| M9-AC13 | 暂缓 | 包已产出，但 SmartScreen（带 MOTW）/AppImage 权限提示仍需在干净环境实测 |

> 2026-11-27 支持范围收窄：正式支持仅 Debian 13 x86_64 / KDE Wayland；Windows 11 x64 为历史验证，Ubuntu 22.04/24.04 与 Debian 12 为 best-effort，macOS、glibc < 2.35、非 x86_64 不支持。未勾选的三平台/干净环境项按此范围暂缓，不作为当前 Debian 13 支持的前置条件；矩阵见 `doc/README.md` 3.5。

### 15.1 2026-11-27 发布收尾更新

| AC | 当前结果 | 证据/说明 |
| --- | --- | --- |
| M9-AC9 | 部分通过 | Windows ZIP 为 2026-11-15 历史构建；Linux tar.gz 于 2026-11-27 从当前工作树重建、连续打包可复现并解压启动冒烟通过（Debian 13；硬性 glibc 2.35+，Ubuntu 22.04 加载器级验证通过）；macOS 包、安装包与签名未做 |
| M9-AC10 | 通过（文档审查） | 许可证/第三方声明齐全；README 中英文含下载、安装、数据位置、隐私与升级/回滚入口；`doc/release.md` 第 7 节发布说明、第 8 节升级与回滚 |
| M9-AC12 | 部分完成 | 检查表进度见 11.1；剩余版本号/CHANGELOG/Git tag、三平台干净环境、同 commit 三平台包与 SHA-256 |
| M9-AC4/AC5 | 通过 | Linux 门禁 46 套件 789 passed/0 failed；性能证据沿用 M9/PERF-phase4 |

## 16. 发布收尾项（本轮不做）

- Windows 安装包、macOS Universal `.app`/`.dmg`、Linux `.deb`（便携 ZIP/tar.gz/AppImage
  已按 ADR-0009 收敛实现；Linux tar.gz 已完成 Debian 13 解压运行验证）；
- Ubuntu 22.04/24.04 完整 GUI 实跑；当前 Debian 13 产物硬性要求 glibc 2.35+，
  已做加载器级验证；
- 三平台干净环境安装/卸载、文件关联、系统拦截提示；
- 恢复 Windows/macOS/Ubuntu 三平台 CI 或手工/VM 验证矩阵；
- `cargo-deny` 许可证审计（`LICENSE`、`THIRD_PARTY_NOTICES.md` 与 GPLv3 决策已落地）；
- macOS/Linux 的 IME、光标映射、200% 缩放与 Narrator/VoiceOver/Orca 冒烟；
- 最终版本号、Git tag、同 commit 三平台包与 SHA-256。

## 14. v1.0 之后（不在本路标）

- 自动更新器；
- 单实例/文件关联转发；
- Windows ARM64 / Linux ARM64 官方包（Tier 2 转正）；
- macOS 原生应用生命周期（关闭窗口驻留/Dock 重新打开）；
- 本地图片、滚动同步、脚注/数学；
- 相对路径/本地文件链接、文档内锚点（roadmap P1/P2）；
- 源码语法高亮实验（roadmap P4）；
- 插件/主题市场；
- 尚未完成的代码签名/公证。
