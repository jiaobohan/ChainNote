# ChainNote 发布说明

> 打包、图标资源与版本管理。构建环境与门禁见 [development.md](development.md)；
> 发布状态与验收证据见 [roadmap.md](roadmap.md)。

## 1. 发布形态

当前发布形态是**无需安装的便携包**：Windows x64 的 ZIP 与 Linux x64 的 tar.gz
（Linux 另外可选 AppImage）。没有安装程序、文件关联、自动更新和代码签名；
macOS 包暂不产出（见 [M9 发布收尾](milestones/M9-release-hardening.md)）。

## 2. 生成发布包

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
`CHANGELOG.md`、`THIRD_PARTY_NOTICES.md`、`AGENTS.md` 与完整 `doc/` 树放进按版本
命名的目录，压缩后输出 SHA-256。Windows 包使用静态 MSVC CRT，不需要安装 Visual C++ 运行库。

两个脚本都把压缩包内条目的时间戳固定为 2000-01-01 UTC；Linux 另外对 tar 条目排序、
把属主写成 `0/0`（`--sort=name --mtime=... --owner=0 --group=0 --numeric-owner`），
并让 gzip 头不写 mtime。因此同一提交重复打包得到相同的 SHA-256，压缩包也不会
带出构建用户名。release 构建由 `Cargo.toml` 的 `[profile.release] strip = true`
剥离符号表和调试信息。

`dist/` 是构建产物，不进入版本库；发布时把压缩包、`SHA256SUMS.txt` 与发布说明
一起上传，并写清版本号与对应提交。

## 3. 图标与桌面集成

图标源是 `ui/icon.svg`：`scripts/gen-icon.ps1`（Windows）或 `scripts/gen-icon.sh`
（Linux/macOS）按 16/24/32/48/64/128/256 逐尺寸渲染到 `packaging/icons/`，PS1
再把同一批位图打包成 `chainnote.ico`；`ui/icon.png` 与 256 档必须字节一致。

- Windows 图标与版本资源由 `build.rs` 通过 `packaging/windows/chainnote.rc` 嵌入。
- `build.rs` 会校验各档尺寸、`.ico` 条目和这两个 256 文件；缺少 Windows SDK 的
  `rc.exe` 时构建降级为无图标并警告，打包脚本则把它当作错误。
- Linux 包在 `share/applications` 与 `share/icons/hicolor` 下携带完整尺寸，并附带
  `install-desktop.sh` 与 `uninstall-desktop.sh`：安装脚本按自身位置找到解压后的
  `chainnote`，把两者安装到 `${XDG_DATA_HOME:-~/.local/share}`，再把 `.desktop`
  的 `Exec`/`TryExec` 改写为绝对路径。运行后 Dock/任务栏即可解析
  `Icon=chainnote`，不要求二进制在 `PATH` 中；卸载脚本等价于
  `install-desktop.sh --uninstall`，只移除用户级入口与图标。移动解压目录后需重跑
  安装脚本。

README 的截图路径指向 `doc/evidence/`，该目录随 `doc/` 一并打包，因此截图和
文档可离线查看；包内附带内容见第 6 节。

## 4. 版本管理

- **单一事实来源**：`Cargo.toml` 的 `version`（SemVer）。它自动流入 exe 的
  `VERSIONINFO`（`FileVersion`/`ProductVersion`）、便携包目录名与压缩包名；打包
  脚本还会校验 exe 的 `ProductVersion` 与之一致。
- **0.x 语义**：1.0 之前不承诺兼容；功能或行为变化升 MINOR，修复升 PATCH。
  路线图里的 v0.1/v0.2/v1.0 是**切片标签**，与 crate 版本号不是同一概念。

### 改版本

```powershell
powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 <version>
```

脚本会改写 `Cargo.toml`、用 `cargo update --workspace` 刷新 `Cargo.lock`，并打印
后续发布步骤。预发布版本（如 `0.2.0-rc.1`）可用：`VERSIONINFO` 的字符串字段保留
后缀，数字字段取 `0,2,0,0`。

### 发布步骤

1. 运行上面的 bump 脚本；
2. 把 `CHANGELOG.md` 的 `[Unreleased]` 段改成 `## [<version>] — YYYY-MM-DD`；
3. 跑 `scripts/check.ps1` 过门禁，再跑打包脚本；
4. 提交后打标签：`git tag -a v<version> -m "ChainNote <version>"`，并附对应源码归档；
5. 把压缩包、`SHA256SUMS.txt` 与证据一起归档。

### 自检

`scripts/bump-version.ps1 -Check` 对比 `Cargo.toml`、`Cargo.lock` 与
`CHANGELOG.md`；锁文件不一致时返回非零退出码。

## 5. 许可与第三方声明

ChainNote 以 **GPL-3.0-only** 发布（见 `LICENSE`）。分发二进制时必须同时提供对应
源码，并保留 `THIRD_PARTY_NOTICES.md`；该文件由 `scripts/gen-notices.ps1` 从
`Cargo.lock` 生成，覆盖 Windows x64 与 Linux x64 的构建输入。Slint 采用
GPLv3/商业双许可，本项目按 GPLv3 使用。

## 6. 包内附带内容

便携包附带 `chainnote(.exe)`、`README.md`、`LICENSE`、`CHANGELOG.md`、
`THIRD_PARTY_NOTICES.md`、`AGENTS.md` 与完整 `doc/` 树（包括 evidence 截图和
日志），因此 README 的相对链接可离线打开。Linux 包另带 `install-desktop.sh`、
`uninstall-desktop.sh`、`share/applications/chainnote.desktop` 与 16–256 px
hicolor 图标；Windows 的图标与版本资源嵌在 exe 内。AppImage 保持精简，只带
桌面集成，不附 `doc/` 与 `AGENTS.md`。包内二进制来自 release 配置
（`strip = true`，无符号表）。启动方式、数据位置与平台差异以包内 README 为准。
