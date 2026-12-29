# ChainNote 发布说明

> 打包、图标资源与版本管理。构建环境与门禁见 `doc/development.md`；路标与验证记录见 `doc/roadmap.md`，发布历史见 `CHANGELOG.md`。

## 1. 发布形态

当前发布形态是**无需安装的便携包**：Windows 11 x86_64（amd64）的 ZIP 与 Debian 13 x86_64（amd64）的 tar.gz（Debian 另外可选 AppImage）。没有安装程序、文件关联、自动更新和代码签名。

当前正式支持的系统与版本见 `doc/README.md` 3.5（矩阵唯一来源）；以下只说明发布形态与约束。

Debian 13 包在 Debian 13 x86_64 上构建，二进制硬性要求 glibc 2.35+；产物中的 `GLIBC_2.39` 是可选弱符号，2.35 加载器只报警告。glibc 下限与系统兼容性边界见 `doc/known-limitations.md` 第 6 节。

## 2. 生成发布包

```powershell
# Windows：dist/ChainNote-<version>-win-x64/ 与同名 .zip + dist/SHA256SUMS.txt
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -SkipChecks  # 跳过质量门禁
```

```bash
# Debian 13（硬性 glibc 下限 2.35+；产物会带 GLIBC_2.39 弱符号警告）
scripts/package-linux.sh              # 需要 appimagetool 才会额外产出 AppImage
SKIP_APPIMAGE=1 scripts/package-linux.sh
```

发布产物由 `v*` tag 触发的 `.github/workflows/release.yml` 构建并发布：工作流先校验 tag 与 `Cargo.toml` 版本一致，再分别运行 `scripts/package-windows.ps1` 与 `scripts/package-linux.sh`（脚本内部先跑门禁、再打包并完成归档自检），最后合并并校验 `SHA256SUMS.txt` 并创建 GitHub Release。普通分支推送只由 `.github/workflows/ci.yml` 执行构建检查，不打包也不发布。上面的命令用于本地预检或复现打包结果；本地 `dist/` 是构建产物，不进入版本库，也不作为发布来源。Debian 13 产物二进制要求 glibc 2.35+，`GLIBC_2.39` 只是弱符号。

两个脚本都会先跑 `scripts/check.*`，再按 `packaging/docs.txt` 把 `chainnote(.exe)` 与包内用户文档放进按版本命名的目录，压缩后输出 SHA-256。该清单是包内文档的唯一来源，两个脚本与 `tests/m9_package_docs.rs` 共用；包内只附带用户文档，开发者文档留在仓库。Windows 包使用静态 MSVC CRT，不需要安装 Visual C++ 运行库。

暂存与归档自检：

- Linux 在 `dist/.staging.XXXXXX` 里暂存整棵树，tar 完成后逐项校验归档内容（二进制、`packaging/docs.txt` 里的每个文档、`install-desktop.sh`/`uninstall-desktop.sh`/`desktop-integration.sh`、`.desktop`、每个尺寸的 PNG 与 scalable SVG），并对比归档内的 `doc/` 条目与该清单：多带文件（例如旧的完整 `doc/` 树或 `AGENTS.md`）直接失败。校验通过才把目录移入 `dist/`；任何一步失败都会删除本次产物，`dist/` 里不会出现“半成品目录 + 旧压缩包 + 旧校验和”同时可用的状态。
- Windows 在暂存前删除旧 zip 与 `SHA256SUMS.txt`，压缩后同样校验归档内容与清单，失败时删除 zip 与暂存目录。归档由脚本用 `System.IO.Compression.ZipArchive` 逐条写入（条目名用 `/`、按序数排序、每条时间戳取自 HEAD）：Windows PowerShell 5.1 的 `Compress-Archive` 会把条目名写成 `\` 分隔，既不符合 ZIP 规范（APPNOTE 4.4.17），又会让 Linux 上的 `unzip` 解出单个带反斜杠的文件名，因此不再使用；自检也会直接拒绝带 `\` 的条目。判断打包是否成功只看两点：`dist/` 里有没有压缩包和 `SHA256SUMS.txt`；缺任何一个说明本次打包未完成，不可发布。

两个脚本都用 HEAD 的 committer date 作为归档时间戳（Windows 取 `git log -1 --format=%cI`，Linux 取 `--format=%ct`），因此同一提交重复打包得到相同的 SHA-256。Windows 的 ZIP 条目使用 commit 记录的时区墙钟并截断到 DOS 的 2 秒精度；Linux 对 tar 条目排序、把属主写成 `0/0`（`--sort=name --mtime=... --owner=0 --group=0 --numeric-owner`），并让 gzip 头不写 mtime，压缩包也不会带出构建用户名。暂存目录中的文件也写入同一时间；ZIP 本身不保存“创建时间”，解压后的创建时间仍由解压工具决定。工作区有未提交改动时脚本打印警告并继续使用 HEAD；没有 Git、无法读取 HEAD 或工作区状态、提交时间超出 ZIP 支持的 1980–2107 范围时回退到当前时间，此时同一内容的重复打包不再保证相同 SHA-256。release 构建由 `Cargo.toml` 的 `[profile.release] strip = true` 剥离符号表和调试信息。

`dist/` 是构建产物，不进入版本库；发布产物由 tag CI 附到 GitHub Release（两个平台的压缩包、合并后的 `SHA256SUMS.txt` 与从 `CHANGELOG.md` 提取的发布说明）。实际发布产物与发布状态以 GitHub Releases 为准，版本历史见 `CHANGELOG.md`。

## 3. 图标与桌面集成

图标源是 `ui/icon.svg`，尺寸清单的唯一来源是 `packaging/icons/sizes.txt`（一行一个、升序）：`scripts/gen-icon.ps1`（Windows）或 `scripts/gen-icon.sh`（Linux）按清单逐尺寸渲染到 `packaging/icons/`，PS1 再把同一批位图打包成 `chainnote.ico`；`ui/icon.png` 与清单最大档必须字节一致。新增或删除尺寸只需改这个清单并重跑生成脚本，`build.rs`、`tests/m9_icons.rs`、`scripts/package-linux.sh`、`scripts/install-linux-dev.sh` 都读同一份清单。

- Windows 图标与版本资源由 `build.rs` 通过 `packaging/windows/chainnote.rc` 嵌入。
- `build.rs` 会校验各档尺寸、`.ico` 条目、这两个 256 文件，并拒绝清单外的多余 `packaging/icons/<n>.png`；缺少 Windows SDK 的 `rc.exe` 时构建降级为无图标并警告，打包脚本则把它当作错误。
- Linux 包在 `share/applications` 与 `share/icons/hicolor` 下携带完整尺寸，并附带 `install-desktop.sh`、`uninstall-desktop.sh` 与两者共用的 `desktop-integration.sh`：安装脚本按自身位置找到解压后的 `chainnote`，把入口和图标安装到 `${XDG_DATA_HOME:-~/.local/share}`，再把 `.desktop` 的 `Exec`/`TryExec` 改写为绝对路径。运行后 Dock/任务栏即可解析 `Icon=chainnote`，不要求二进制在 `PATH` 中；卸载脚本等价于 `install-desktop.sh --uninstall`，只移除用户级入口与图标。移动解压目录后需重跑安装脚本。
- 安装脚本镜像包内 `share/icons/hicolor` 的实际文件，不再内嵌尺寸表：包里有什么就装什么，`--uninstall` 会清理用户目录下所有 `chainnote.png`/`chainnote.svg`，因此新增尺寸或残留旧尺寸都不会漏装/漏删。`scripts/install-linux-dev.sh` 同样读尺寸清单，并用 `packaging/linux/chainnote.desktop` 模板改写 `Name`/`Exec`，开发安装与便携包不再各写一份 Desktop Entry。
- 重复、并发运行是安全的：两个安装脚本（便携包与开发安装）和卸载共用 `desktop-integration.sh` 里的同一把 `flock`（`${XDG_DATA_HOME:-~/.local/share}/.chainnote-desktop.lock`）。默认**不排队**：发现另一个安装/卸载正在运行就提示后直接退出（退出码 75，不写任何文件），避免同一次安装被重复执行；需要等前者完成再继续时显式传 `--wait`（等待上限 30 秒，超时同样退出码 75）。每个文件先写到目标目录内的隐藏临时文件再 `mv` 替换，因此面板/图标缓存永远读不到被截断的入口，被打断的运行也不会留下半截文件；下次持锁时清理上次（如 `SIGKILL`）残留的临时文件。锁文件本身是 0 字节隐藏文件，`--uninstall` 不删除它（删掉会让后续进程锁到新 inode）。

README 与 README.en.md 的相对路径链接只指向包内用户文档，因此文档可离线查看；包内附带内容见第 6 节。

## 4. 版本管理

- **单一事实来源**：`Cargo.toml` 的 `version`（SemVer）。它自动流入 exe 的 `VERSIONINFO`（`FileVersion`/`ProductVersion`）、便携包目录名与压缩包名；打包脚本还会校验 exe 的 `ProductVersion` 与之一致。
- **1.0.0 语义**：1.0 之前不承诺兼容；从 `1.0.0` 起遵循 SemVer，功能或行为变化升 MINOR，修复升 PATCH。已推送的 tag 不移动；若该 tag 的发布未产出任何产物，保留该 tag，修复后按 PATCH 升版本重新发布。

### 改版本

```powershell
powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 <version>
```

脚本会改写 `Cargo.toml`、用 `cargo update --workspace` 刷新 `Cargo.lock`、把 `CHANGELOG.md` 的 `## [Unreleased]` 合并为 `## [<version>] — YYYY-MM-DD`，并打印后续发布步骤；若 `CHANGELOG.md` 既没有当前版本小节也没有 `## [Unreleased]`，脚本会报错退出，需先补 `## [Unreleased]` 发布说明。预发布版本（如 `0.2.0-rc.1`）可用：`VERSIONINFO` 的字符串字段保留后缀，数字字段取 `0,2,0,0`。

### 发布步骤

1. 在 `CHANGELOG.md` 顶部按 `## [Unreleased]` 小节写好本次发布变更；
2. 运行上面的 bump 脚本确定版本号、刷新 `Cargo.lock` 并自动把 `[Unreleased]` 合并为 `## [<version>] — YYYY-MM-DD`；
3. 提交 release commit，并在本地跑 `scripts/check.sh`/`scripts/check.ps1` 过门禁；可选再本地跑对应打包脚本预检归档自检与可复现性；
4. 在 Gitee（`origin`）打 tag 并推送：`git tag -a v<version> -m "ChainNote <version>"`、`git push origin v<version>`；tag 必须等于 `v` + `Cargo.toml` 版本；
5. 等待镜像同步工作流把 tag 同步到 GitHub；`.github/workflows/release.yml` 随后在两个平台跑门禁、构建便携包、合并并校验 `SHA256SUMS.txt`，并从 `CHANGELOG.md` 提取发布说明创建 GitHub Release。推送 tag 后发布流程即视为完成，无需额外验证产物或更新状态步骤。

已推送的 tag 若未成功发布任何产物，不移动该 tag：修复后按 PATCH 升版本并重新走上述步骤。

### 自检

`scripts/bump-version.ps1 -Check` 对比 `Cargo.toml`、`Cargo.lock` 与 `CHANGELOG.md`：锁文件版本不一致或 `CHANGELOG.md` 最新已发布小节不等于 `Cargo.toml` 版本时返回非零退出码；`tests/version_metadata.rs` 在 `cargo test --all-targets` 中执行同一组校验。版本号、发布历史与发布说明、实际发布产物与状态分别以 `Cargo.toml`、`CHANGELOG.md` 与 GitHub Releases 为准，版本变更与发布本身不需要修改 `doc/roadmap.md` 或本文档。

## 5. 许可与第三方声明

ChainNote 以 **GPL-3.0-only** 发布（见 `LICENSE`）。分发二进制时必须同时提供对应源码，并保留 `THIRD_PARTY_NOTICES.md`；该文件由 `scripts/gen-notices.ps1` 从 `Cargo.lock` 生成，覆盖 Windows 11 amd64 与 Debian 13 amd64 的构建输入。Slint 采用 GPLv3/商业双许可，本项目按 GPLv3 使用。

## 6. 包内附带内容

包内文档的唯一清单是 `packaging/docs.txt`（两个打包脚本与 `tests/m9_package_docs.rs` 共用）；清单内文件与数量以该文件为准，此处不再枚举。README 与 README.en.md 的相对链接只指向清单内的包内文档，因此可以离线打开；完整 `doc/` 树不随包分发。

`AGENTS.md`、`doc/README.md`、`doc/roadmap.md`、`doc/verification.md`、`doc/development.md`、`doc/decisions/README.md` 与 `doc/design/` 属于开发者文档，不随包分发；包内 README 与 README.en.md 只用纯文本路径说明它们在源码仓库，不使用外部链接。打包脚本在归档自检时拒绝清单之外的 `doc/` 文件与 `AGENTS.md`，避免新增开发者文档被静默打进包里。

Debian 13 包另带 `install-desktop.sh`、`uninstall-desktop.sh`、`desktop-integration.sh`、`share/applications/chainnote.desktop` 与 `packaging/icons/sizes.txt` 列出的 hicolor 图标；Windows 的图标与版本资源嵌在 exe 内。AppImage 保持精简，只带桌面集成，不附文档。包内二进制来自 release 配置（`strip = true`，无符号表）。启动方式、数据位置与平台差异以包内 README 为准。

## 7. 发布说明

> 发布信息：当前版本号见 `Cargo.toml`；发布说明为 `CHANGELOG.md` 中 `## [<version>]` 小节，由 `v*` tag 触发的 CI 从该小节提取并写入 GitHub Release；实际发布的产物与发布状态以 GitHub Releases 为准。`v<version>` tag 必须等于 `v` + `Cargo.toml` 的 `version`。安装程序与签名暂缓。

交付范围与完整变更见 [`CHANGELOG.md`](../CHANGELOG.md)；支持平台与矩阵见第 1 节；已知限制见 [`known-limitations.md`](known-limitations.md)。

发布产物与校验：

- 两个平台的便携包由同一个 `v*` tag 的 CI 构建，归档自检通过后合并为 `SHA256SUMS.txt` 并附到 GitHub Release；
- `SHA256SUMS.txt` 由 CI 在发布前用 `sha256sum -c` 校验；本地 `dist/` 仅用于预检，不进入版本库；
- AppImage 为可选增强，当前未产出。

校验方式见 8.3。

## 8. 升级与回滚

便携包没有安装器、自动更新或数据迁移。升级/回滚都是替换程序目录；文档、`config.json`、`session.json` 与恢复草稿在用户目录，不在程序目录内。

### 8.1 升级

1. 关闭 ChainNote（确认没有未保存标签；正常退出会写会话并清理恢复草稿）。
2. 备份用户数据目录：路径与文件说明见 [`user-guide.md`](user-guide.md) 第 10 节；至少保留 `config.json`、`session.json`，需要保留崩溃草稿时一并备份 recovery 目录。
3. 解压新包到新目录，先不要覆盖旧目录；用新包打开几个文档确认可用。
4. 确认后删除旧程序目录（或保留为回滚副本）。Debian 13 若运行过 `install-desktop.sh`，移动/更换目录后重跑新包里的 `install-desktop.sh`。
5. 设置 schema 向后兼容：缺失字段用默认值，未来版本字段回退默认值并在错误条提示（见 `user-guide.md` 第 10 节），不会静默破坏文件；会话/恢复 DTO 忽略未知字段、缺失字段降级。

### 8.2 回滚

1. 关闭应用；把新程序目录移走，解压上一版压缩包到原路径（或直接启动保留的旧目录）。
2. 如升级后改过设置/会话，先备份当前用户数据再回滚；旧版本可能不认识新版本写入的字段或更高 schema 的 `config.json`，会回退默认值（路径与数据说明见 `user-guide.md` 第 10 节）。文档文件本身不受程序版本影响。
3. Linux 若已重跑 `install-desktop.sh`，回滚后需对旧目录再跑一次，或运行 `uninstall-desktop.sh` 清理用户级入口；卸载脚本不会删除用户数据目录。
4. 回滚后如需保留升级期间的会话，重新打开相关文件；崩溃恢复草稿只在本地用户目录，不写入文档。

### 8.3 校验下载

`SHA256SUMS.txt` 记录发布包 SHA-256；Windows 用 `Get-FileHash`，Linux 用 `sha256sum -c` 校验。校验失败不要运行。
