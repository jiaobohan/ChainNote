# M9 便携版分发 — 证据

> 日期：2026-11-15（2026-11-27 更新）
>
> 状态：Windows x64 便携包已构建、校验并在解压后的独立目录中启动验证（2026-11-15
> 历史构建）；Linux x64 tar.gz 已于 2026-11-27 从 0.1.0 release commit 在
> Debian 13 x86_64 重建、连续两次打包字节级一致并完成解压启动冒烟（SHA-256
> `e3e11e61…`，见 §3.1），当前二进制硬性要求 glibc 2.35+（`GLIBC_2.39` 为弱符号）；
> Ubuntu 22.04 已完成加载器级验证；AppImage 为可选增强、未产出；Ubuntu
> 22.04/24.04 完整 GUI 实跑、安装包、代码签名、macOS 包与 CI 未做。
>
> 规范：[`doc/milestones/M9-release-hardening.md`](../../milestones/M9-release-hardening.md) §8、
> 决策：[ADR-0009](../../decisions/ADR-0009-license-and-portable-packages.md)

## 1. 交付摘要

| 项 | 内容 |
| --- | --- |
| 许可证 | `GPL-3.0-only`（`LICENSE`、`Cargo.toml`、`VERSIONINFO`、`THIRD_PARTY_NOTICES.md` 一致） |
| 第三方声明 | `THIRD_PARTY_NOTICES.md`，478 个 crate，覆盖 Windows x64 与 Linux x64 构建输入 |
| Windows 打包 | `scripts/package-windows.ps1`（静态 CRT、GUI 子系统、图标/版本资源、ZIP、SHA-256） |
| Linux 打包 | `scripts/package-linux.sh`（tar.gz，可选 AppImage、SHA-256） |
| 资源 | `packaging/windows/chainnote.ico` + `chainnote.rc`，`packaging/linux/chainnote.{desktop,png,svg}` |
| 版本管理 | `scripts/bump-version.ps1`：`Cargo.toml` 为单一来源，`-Check` 校验 `Cargo.lock`/`CHANGELOG` 一致性；支持 `0.2.0-rc.1` 形式的预发布版本 |
| 图标源 | `ui/icon.svg`（项目所有者维护的墨竹卷轴插画，**原样使用**，脚本不修改/不简化）：sha256 `592ca2d8…`（1,008,354 B 的 LF 提交版本，1933 条路径，`viewBox="0 0 1254 1254"`，透明背景）。`scripts/gen-icon.ps1` 用本机 Chromium 无头渲染，按目标尺寸生成 `packaging/windows/chainnote.ico`（142,645 B，sha256 `bd5aacb5…`）与 `ui/icon.png`（40,495 B，sha256 `35d6e03c…`） |
| 资源生成 | `scripts/gen-icon.ps1`、`scripts/gen-notices.ps1` |

## 2. 自动化门禁（Windows 11 x64，2026-11-15）

| 命令 | 退出码 | 日志 |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | [`logs/fmt.txt`](logs/fmt.txt) |
| `cargo clippy --all-targets --all-features -- -D warnings` | 0 | [`logs/clippy.txt`](logs/clippy.txt) |
| `cargo test --all-targets` | 0 | [`logs/test.txt`](logs/test.txt) |
| `cargo build --release` | 0 | [`logs/release.txt`](logs/release.txt) |

`cargo test --all-targets` 汇总：**36 个测试套件，591 passed，0 failed，19 ignored**
（ignored 为既有 release 性能/手工基准）。

### 2.1 Linux 门禁（2026-11-27）

Debian 13 x86_64 / KDE Wayland，命令 `bash scripts/check.sh`，退出码 0。

| 命令 | 退出码 | 日志 |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | [`logs/linux-gates.txt`](logs/linux-gates.txt) |
| `cargo clippy --all-targets --all-features -- -D warnings` | 0 | 同上 |
| `cargo test --all-targets` | 0 | 同上 |
| `cargo build --release` | 0 | 同上 |
| `cargo test --release --test large_file` | 0 | 同上 |

`cargo test --all-targets` 汇总：**46 个测试套件，789 passed，0 failed，19 ignored**
（ignored 为 release 性能/手工基准）。2026-11-27 在 0.1.0 release commit 的
CHANGELOG/发布说明内容上复跑 `bash scripts/check.sh`，汇总相同，日志覆盖至
[`logs/linux-gates.txt`](logs/linux-gates.txt)。

## 3. Windows 便携包（2026-11-15）

构建命令（`-SkipChecks` 表示门禁已在上一节单独执行）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -SkipChecks
```

日志：[`logs/package-windows.txt`](logs/package-windows.txt)

产物：

| 文件 | 大小 |
| --- | --- |
| `dist/ChainNote-0.1.0-win-x64/chainnote.exe` | 24,367,616 B |
| `dist/ChainNote-0.1.0-win-x64/README.md` | 29,859 B |
| `dist/ChainNote-0.1.0-win-x64/LICENSE` | 35,823 B（GPLv3 全文） |
| `dist/ChainNote-0.1.0-win-x64/CHANGELOG.md` | 52,584 B |
| `dist/ChainNote-0.1.0-win-x64/THIRD_PARTY_NOTICES.md` | 46,636 B |
| `dist/ChainNote-0.1.0-win-x64.zip` | 9,741,882 B |

SHA-256（`dist/SHA256SUMS.txt`）：

```text
f2ca9219a3696d464ce091c267d5e12407c4910367a59fc9bb9ba2563be1448a  ChainNote-0.1.0-win-x64.zip
```

ZIP 内顶层目录为 `ChainNote-0.1.0-win-x64\`，条目与上表一致（5 个文件）。

可复现性：链接使用 `/Brepro`，暂存文件的修改时间统一为 2000-01-01 UTC，因此
**同一 commit 重复打包、以及强制重建源码后重新打包，exe 与 ZIP 的 SHA-256 均不变**
（本轮连续打包 + `touch src/main.rs` 重建实测：exe 恒为 `5d0be6d1…`，
ZIP 恒为 `f2ca9219…`）。暂存的 4 份文档会统一转成 CRLF，避免 clone 的
`core.autocrlf` 设置影响压缩包哈希。

## 3.1 Linux 便携包（2026-11-27，release commit 重建）

构建命令（Debian 13 x86_64，`appimagetool` 未安装；release commit
`928831fb4c395874c1dd191456fd10def2fc2ff1`）：

```bash
SKIP_APPIMAGE=1 scripts/package-linux.sh --skip-checks
```

日志：[`logs/linux-package.txt`](logs/linux-package.txt)

产物：

| 文件 | 大小 |
| --- | --- |
| `dist/ChainNote-0.1.0-linux-x86_64/chainnote` | 33,748,928 B（`file` 标记 `stripped`） |
| `dist/ChainNote-0.1.0-linux-x86_64.tar.gz` | 39,463,142 B |

release commit 连续两次构建均得 `e3e11e61…`；二进制 SHA-256 仍为
`2ae31d52…`，与 pre-release 构建一致（该提交只改 `CHANGELOG.md` 与
`doc/release.md`，所以只有压缩包哈希变化）。SHA-256 以 `dist/SHA256SUMS.txt` 与
[`logs/linux-package.txt`](logs/linux-package.txt) 为准。

> 包内 `doc/` 是构建时的文档快照；包内 evidence 日志可能记录上一轮构建的哈希。
> 权威校验和以包外 `dist/SHA256SUMS.txt` 和本节日志为准。

包内顶层目录为 `ChainNote-0.1.0-linux-x86_64/`，共 599 个文件（其中 `doc/` 582
个，tar 条目含目录共 671 个）：`chainnote`、`install-desktop.sh`、
`uninstall-desktop.sh`、`AGENTS.md`、`README.md`、`LICENSE`、`CHANGELOG.md`、
`THIRD_PARTY_NOTICES.md`、完整 `doc/` 树（含 evidence 截图与日志）、
`share/applications/chainnote.desktop`、`share/icons/hicolor/scalable/apps/chainnote.svg`
与 16/24/32/48/64/128/256 px 的 `chainnote.png`。README 不删除截图行；构建时
`doc/` 与源码树逐字节一致（打包后新增的 evidence 日志不会回写已构建包）。

可复现性：tar 使用 `--format=gnu --sort=name --mtime='2000-01-01 00:00:00 UTC'
--owner=0 --group=0 --numeric-owner`，gzip 输入为管道（MTIME=0）；暂存目录用
`install -d` 固定为 0755，不受 umask 影响。2026-11-27 连续两次打包字节级一致
（两次哈希相同）；`tar -tvzf` 的属主均为 `0/0`，时间均为 2000-01-01 UTC。
release 二进制由 `[profile.release] strip = true` 剥离符号表。

**glibc 基线**：当前二进制在 Debian 13（glibc 2.41）上构建。`objdump -T` 会列出
`GLIBC_2.39`，但 `readelf -V` 显示该版本需求是 `WEAK`，只对应 Rust std 的可选
`pidfd_spawnp`/`pidfd_getpid`；最高硬性需求是 `GLIBC_2.35`（`hypotf`）。用 Ubuntu
22.04 的 glibc 2.35 与原生运行库做加载器级检查，只输出 weak version 警告，全部
NEEDED 库解析成功（退出码 0），详见 §3.3。因此 Ubuntu 22.04 不是被硬性排除；
完整 GUI 实跑仍未做。glibc < 2.35（Ubuntu 20.04、Debian 11、RHEL/Rocky 9）
无法运行。

桌面集成脚本已在解压目录含空格与 `$` 的临时路径下实测：生成的 `.desktop` 把
`Exec` 写成带引号、转义 `$` 的绝对路径，`TryExec` 写成绝对路径；16–256 px PNG
与 SVG 安装到 `$XDG_DATA_HOME/icons/hicolor` 且与包内字节一致；
`install-desktop.sh --uninstall` 与独立的 `uninstall-desktop.sh` 都会删除用户级
desktop 项与全部图标，后者还会打印程序目录与用户数据位置，但不删除它们。
AppImage 为可选增强，本轮未产出。

## 3.2 解压后启动冒烟（2026-11-27，release commit 重建）

把 tar.gz 解压到仓库外的临时目录（`/var/tmp/chainnote-linux-smoke-release`），用
隔离的 `XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_CACHE_HOME`/`HOME` 启动包内
`chainnote`，打开源码树里的 `fixtures/markdown/kitchen-sink.md`。命令与完整输出见
[`logs/linux-smoke.txt`](logs/linux-smoke.txt)，截图见
[`linux-smoke.png`](linux-smoke.png)（与 pre-release 截图字节一致，无可见 UI 变化）。

进程 8 秒后仍保持运行（`STAT=Sl`，RSS 162,596 KB），窗口已渲染 Wysiwyg，标题为
`kitchen-sink — ChainNote`，状态栏显示已保存
`…/fixtures/markdown/kitchen-sink.md`、第 1 行第 1 列、248 词 / 845 字符、UTF-8 / LF。
stderr/stdout 为空，没有 `panic.log`，未写入设置/会话文件；SIGTERM 后正常退出
（状态 143）。说明包内不依赖仓库或开发环境（无 DLL/`target/` 资源），且启动路径
不会污染真实用户目录。

## 3.3 glibc 2.35 兼容性检查（2026-11-27）

下载 Ubuntu 22.04 的 libc6 2.35-0ubuntu3.18 及其原生
libfontconfig1/freetype6/expat1/zlib1g/libbz2/libpng/libbrotli/libgcc-s1/libuuid1
等库，用 2.35 的 `ld-linux-x86-64.so.2 --list` 检查包内二进制：

```text
weak version `GLIBC_2.39' not found (required by .../chainnote)
    ... 全部 NEEDED 库解析到 /tmp/glibc-test/root/...
EXIT=0
```

`readelf -V` 显示 `GLIBC_2.39` 为 `WEAK`；`objdump -T` 显示只有
`pidfd_spawnp`/`pidfd_getpid` 两个弱符号。最高非弱版本需求是 `GLIBC_2.35`。
完整命令与输出见 [`logs/linux-glibc-2.35.txt`](logs/linux-glibc-2.35.txt)。

未覆盖：真实 Ubuntu 22.04/24.04 桌面上的完整 GUI 启动、输入法、文件对话框与
桌面集成；这些仍留给干净环境验收。

## 4. 可执行文件校验

命令与输出：[`logs/verify-exe.txt`](logs/verify-exe.txt)

| 检查项 | 结果 |
| --- | --- |
| PE 子系统 | `2`（WINDOWS GUI）→ 双击不弹控制台窗口 |
| `ProductName` / `FileDescription` | `ChainNote` / `ChainNote - local-first Markdown editor` |
| `FileVersion` / `ProductVersion` | `0.1.0` / `0.1.0`（与 `Cargo.toml` 一致） |
| `LegalCopyright` | `Copyright (C) 2026 ChainNote contributors. Licensed under GPL-3.0-only.` |
| 嵌入图标 | 存在（`ExtractAssociatedIcon` 32×32，来自 `ui/icon.svg` 的竹简标记） |
| 窗口/任务栏图标 | 由 `app::platform::window_icon` 按 DPI 从 exe 资源加载：`ICON_SMALL`/`ICON_SMALL2` = 16×16、`ICON_BIG` = 32×32（96 DPI），均与 ICO 条目逐像素一致；日志 [`logs/window-icon.txt`](logs/window-icon.txt) |
| 图标保真 | `ui/icon.png` 与本机 Chromium 对 `ui/icon.svg` 的 256 px 渲染逐像素一致（最大通道差 0），日志 [`logs/icon-match.txt`](logs/icon-match.txt) |
| 导入 `VCRUNTIME140.dll` | 否（静态 CRT 生效） |
| 导入 `api-ms-win-crt-*.dll` | 否 |

## 5. 解压后启动冒烟

把 ZIP 解压到仓库外的独立目录（`C:\tmp\cn-smoke2`），用该目录下的 `chainnote.exe`
打开同目录的 `smoke.md`：

```text
chainnote.exe  24367616 bytes
CHANGELOG.md  52584 bytes
LICENSE  35823 bytes
README.md  29859 bytes
THIRD_PARTY_NOTICES.md  46636 bytes
SMOKE RUNNING pid=14140
window  : smoke.md — ChainNote
WM_GETICON(ICON_SMALL) = 26280255  (non-zero means the icon is set on the window)
```

日志：[`logs/smoke-extracted.txt`](logs/smoke-extracted.txt)。进程保持运行并加载了传入的
文件，说明包内不依赖开发环境（无 DLL、无 `target/` 资源）。

资源嵌入的降级路径也已实测：`CHAINNOTE_SKIP_WINDOWS_RESOURCES=1 cargo build --release`
输出 `warning: chainnote@0.1.0: CHAINNOTE_SKIP_WINDOWS_RESOURCES set: building without
icon/version resources` 且构建成功；打包脚本依赖版本资源，会拒绝这种产物。

## 5.1 图标备注

- 图标是项目所有者提供的墨竹卷轴插画（Inkscape/VTracer 描摹，1933 条路径，
  1254×1254，透明背景）；脚本原样读入，不做任何编辑。
- 插画细节在 16 px 只剩深色剪影 + 红色点缀；24 px 起能分辨卷轴、红绳与流苏。
  标题栏/任务栏因此使用 ICO 中按该尺寸原生渲染的条目，而不是缩放后的位图。
- 透明背景在深色标题栏下对比度较低（设计使然，未做外发光或底板）。
- `ui/icon.svg` 已补 `viewBox="0 0 1254 1254"`（2026-11-15，唯一的文件改动）：
  渲染结果逐像素不变，`chainnote.ico` / `ui/icon.png` 哈希不变，但任何只认
  `viewBox` 的工具现在都能正确缩放。

## 6. Linux 便携包验证范围

`scripts/package-linux.sh` 已提供，内容包括：`cargo build --release --target
x86_64-unknown-linux-gnu`、暂存 `chainnote` + 文档、`tar.gz`、可选 AppImage（AppDir +
`.desktop` + 图标 + `AppRun`）与 `sha256sum`。

已在 Debian 13 x86_64 验证：

- [x] 完整 release 构建与 tar.gz 打包；
- [x] `SHA256SUMS.txt` 生成与校验；
- [x] 连续打包可复现（字节级一致）；
- [x] tar.gz 解压后启动、加载 Markdown、无错误输出；
- [x] 桌面集成安装/卸载（2026-11-25，含空格与 `$` 路径）；
- [x] 非 Ubuntu 发行版（Debian 13）冒烟。

仍未验证：

- [ ] Ubuntu 22.04/24.04 上完整 GUI 运行；
- [x] Ubuntu 22.04 glibc 2.35 加载器级依赖解析（弱符号警告，全部库解析成功，
  退出码 0）；
- [ ] 可选 AppImage 首次运行与 `chmod +x` 说明；
- [ ] xdg-desktop-portal 缺失时的文件对话框降级行为。

## 7. 未覆盖项

- 干净环境（无开发工具）VM 安装/运行与 SmartScreen（下载后带 MOTW）实测；
- Windows ZIP 为 2026-11-15 历史构建，发布前需从同一 release commit 在 Windows
  重新构建并复核 SHA-256；
- 代码签名、安装包、文件关联；
- macOS 包（按 ADR-0009 暂不产出）；
- 三平台 CI 矩阵（仍暂缓）；
- Ubuntu 22.04/24.04 完整 GUI 实跑、AppImage、portal 缺失时的降级；
- Linux 与 macOS 上的 IME/可访问性复核（沿用 M9 既有“待三平台”状态）。

## 8. 复现

```powershell
# 门禁
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release

# 资质文件（依赖升级后重跑）
powershell -ExecutionPolicy Bypass -File scripts/gen-notices.ps1

# Windows 便携包
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -SkipChecks
Get-FileHash dist\ChainNote-0.1.0-win-x64.zip -Algorithm SHA256
```

```bash
# Linux 门禁与便携包（在 Linux 上执行）
bash scripts/check.sh
SKIP_APPIMAGE=1 scripts/package-linux.sh --skip-checks
(cd dist && sha256sum -c SHA256SUMS.txt)

# Linux 解压冒烟（需要 GUI 会话；使用隔离的用户目录）
tmp=$(mktemp -d)
tar -xzf dist/ChainNote-0.1.0-linux-x86_64.tar.gz -C "$tmp"
cd "$tmp/ChainNote-0.1.0-linux-x86_64"
XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" \
  XDG_CACHE_HOME="$tmp/cache" HOME="$tmp/home" \
  ./chainnote /path/to/chain-note/fixtures/markdown/kitchen-sink.md
# 需要证据截图时，在进程仍运行时另开终端执行：
# scripts/capture-window.sh "$tmp/linux-smoke.png" 500
```
