# ChainNote 发布说明

> 打包、图标资源与版本管理。构建环境与门禁见 `doc/development.md`；发布状态与验收证据见 `doc/roadmap.md`。

## 1. 发布形态

当前发布形态是**无需安装的便携包**：Windows 11 x86_64（amd64）的 ZIP 与 Debian 13 x86_64（amd64）的 tar.gz（Debian 另外可选 AppImage）。没有安装程序、文件关联、自动更新和代码签名。

当前正式支持的系统与版本（ADR-0017）：**Windows 11 amd64** 与 **Debian 13 amd64 / KDE Wayland**（当前构建、GUI/IME 与便携包冒烟平台）。macOS、Windows 10、Ubuntu 与其他 Linux 发行版、glibc < 2.35 与非 x86_64 均不在 v1.0 范围，不产出发布包。完整矩阵见 `doc/README.md` 3.5。

Debian 13 包在 Debian 13 x86_64 上构建，二进制硬性要求 glibc 2.35+；产物中的 `GLIBC_2.39` 是可选弱符号，2.35 加载器只报警告。这个 glibc 下限不表示支持 Ubuntu 或其他发行版，详见第 2 节与 M9 证据。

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

2026-11-27 的 Debian 13 包曾在当前平台从提交 `928831f` 重建并解压启动冒烟通过，SHA-256 见 `doc/evidence/release/linux-package.txt`；该产物当前不在 `dist/`。`dist/` 现有的 Windows 11 amd64 ZIP 是 2026-12-11 工作树（含未提交改动）构建，SHA-256 写入 `dist/SHA256SUMS.txt`，但不是 release commit 产物；发布前必须在同一 release commit 上重建两个包并记录 SHA-256。Debian 13 产物硬性要求 glibc 2.35+，`GLIBC_2.39` 只是弱符号。详细证据见 `doc/evidence/release/README.md`，打包脚本加固见 `doc/evidence/README.md`。

两个脚本都会先跑 `scripts/check.*`，再按 `packaging/docs.txt` 把 `chainnote(.exe)` 与包内用户文档放进按版本命名的目录，压缩后输出 SHA-256。该清单是包内文档的唯一来源，两个脚本与 `tests/m9_package_docs.rs` 共用；包内只附带用户文档，开发者文档留在仓库。Windows 包使用静态 MSVC CRT，不需要安装 Visual C++ 运行库。

暂存与归档自检：

- Linux 在 `dist/.staging.XXXXXX` 里暂存整棵树，tar 完成后逐项校验归档内容（二进制、`packaging/docs.txt` 里的每个文档、`install-desktop.sh`/`uninstall-desktop.sh`/`desktop-integration.sh`、`.desktop`、每个尺寸的 PNG 与 scalable SVG），并对比归档内的 `doc/` 条目与该清单：多带文件（例如旧的完整 `doc/` 树或 `AGENTS.md`）直接失败。校验通过才把目录移入 `dist/`；任何一步失败都会删除本次产物，`dist/` 里不会出现“半成品目录 + 旧压缩包 + 旧校验和”同时可用的状态。
- Windows 在暂存前删除旧 zip 与 `SHA256SUMS.txt`，压缩后同样校验归档内容与清单，失败时删除 zip 与暂存目录。归档由脚本用 `System.IO.Compression.ZipArchive` 逐条写入（条目名用 `/`、按序数排序、每条时间戳取自 HEAD）：Windows PowerShell 5.1 的 `Compress-Archive` 会把条目名写成 `\` 分隔，既不符合 ZIP 规范（APPNOTE 4.4.17），又会让 Linux 上的 `unzip` 解出单个带反斜杠的文件名，因此不再使用；自检也会直接拒绝带 `\` 的条目。判断打包是否成功只看两点：`dist/` 里有没有压缩包和 `SHA256SUMS.txt`；缺任何一个说明本次打包未完成，不可发布。

两个脚本都用 HEAD 的 committer date 作为归档时间戳（Windows 取 `git log -1 --format=%cI`，Linux 取 `--format=%ct`），因此同一提交重复打包得到相同的 SHA-256。Windows 的 ZIP 条目使用 commit 记录的时区墙钟并截断到 DOS 的 2 秒精度；Linux 对 tar 条目排序、把属主写成 `0/0`（`--sort=name --mtime=... --owner=0 --group=0 --numeric-owner`），并让 gzip 头不写 mtime，压缩包也不会带出构建用户名。暂存目录中的文件也写入同一时间；ZIP 本身不保存“创建时间”，解压后的创建时间仍由解压工具决定。工作区有未提交改动时脚本打印警告并继续使用 HEAD；没有 Git、无法读取 HEAD 或工作区状态、提交时间超出 ZIP 支持的 1980–2107 范围时回退到当前时间，此时同一内容的重复打包不再保证相同 SHA-256。release 构建由 `Cargo.toml` 的 `[profile.release] strip = true` 剥离符号表和调试信息。

`dist/` 是构建产物，不进入版本库；发布时把压缩包、`SHA256SUMS.txt` 与发布说明一起上传，并写清版本号与对应提交。

### GitHub Release（2026-12-15 起）

推送 `v<version>` tag（如 `v1.0.0`，须等于 `v` + `Cargo.toml` 的 `version`；普通 push 与 PR 不触发）触发 `.github/workflows/release.yml`：`check-tag` job 先校验 tag 与 `Cargo.toml` 版本，不匹配则在构建前失败；通过后 Windows 与 Debian 13 容器分别运行打包脚本（内部重跑门禁与归档自检），`publish` 合并 `SHA256SUMS.txt`、`sha256sum -c` 后创建 GitHub Release，上传 ZIP、tar.gz 与校验和；说明取 `CHANGELOG.md` 中标题以 `## [<version>]` 开头的段落（可后接空格与日期，如 `## [1.0.0] — 2026-12-31`）；标题格式写错不会报错，只会回退到 GitHub 自动生成说明，因此打 tag 前必须把 `[Unreleased]` 改成该格式的版本标题。不含 AppImage，也不替代第 7 节与 M9 的人工验收。也可只在 Gitee 打 tag，由 `.github/workflows/sync-from-gitee.yml` 定时同步后触发（`SYNC_TOKEN` 需 Contents 与 Workflows: Read and write）。

## 3. 图标与桌面集成

图标源是 `ui/icon.svg`，尺寸清单的唯一来源是 `packaging/icons/sizes.txt`（当前 16/24/32/48/64/128/256，一行一个、升序）：`scripts/gen-icon.ps1`（Windows）或 `scripts/gen-icon.sh`（Linux）按清单逐尺寸渲染到 `packaging/icons/`，PS1 再把同一批位图打包成 `chainnote.ico`；`ui/icon.png` 与 256 档必须字节一致。新增或删除尺寸只需改这个清单并重跑生成脚本，`build.rs`、`tests/m9_icons.rs`、`scripts/package-linux.sh`、`scripts/install-linux-dev.sh` 都读同一份清单。

- Windows 图标与版本资源由 `build.rs` 通过 `packaging/windows/chainnote.rc` 嵌入。
- `build.rs` 会校验各档尺寸、`.ico` 条目、这两个 256 文件，并拒绝清单外的多余 `packaging/icons/<n>.png`；缺少 Windows SDK 的 `rc.exe` 时构建降级为无图标并警告，打包脚本则把它当作错误。
- Linux 包在 `share/applications` 与 `share/icons/hicolor` 下携带完整尺寸，并附带 `install-desktop.sh`、`uninstall-desktop.sh` 与两者共用的 `desktop-integration.sh`：安装脚本按自身位置找到解压后的 `chainnote`，把入口和图标安装到 `${XDG_DATA_HOME:-~/.local/share}`，再把 `.desktop` 的 `Exec`/`TryExec` 改写为绝对路径。运行后 Dock/任务栏即可解析 `Icon=chainnote`，不要求二进制在 `PATH` 中；卸载脚本等价于 `install-desktop.sh --uninstall`，只移除用户级入口与图标。移动解压目录后需重跑安装脚本。
- 安装脚本镜像包内 `share/icons/hicolor` 的实际文件，不再内嵌尺寸表：包里有什么就装什么，`--uninstall` 会清理用户目录下所有 `chainnote.png`/`chainnote.svg`，因此新增尺寸或残留旧尺寸都不会漏装/漏删。`scripts/install-linux-dev.sh` 同样读尺寸清单，并用 `packaging/linux/chainnote.desktop` 模板改写 `Name`/`Exec`，开发安装与便携包不再各写一份 Desktop Entry。
- 重复、并发运行是安全的：两个安装脚本（便携包与开发安装）和卸载共用 `desktop-integration.sh` 里的同一把 `flock`（`${XDG_DATA_HOME:-~/.local/share}/.chainnote-desktop.lock`）。默认**不排队**：发现另一个安装/卸载正在运行就提示后直接退出（退出码 75，不写任何文件），避免同一次安装被重复执行；需要等前者完成再继续时显式传 `--wait`（等待上限 30 秒，超时同样退出码 75）。每个文件先写到目标目录内的隐藏临时文件再 `mv` 替换，因此面板/图标缓存永远读不到被截断的入口，被打断的运行也不会留下半截文件；下次持锁时清理上次（如 `SIGKILL`）残留的临时文件。并发/锁行为证据见 `doc/evidence/README.md`。锁文件本身是 0 字节隐藏文件，`--uninstall` 不删除它（删掉会让后续进程锁到新 inode）。

README 的相对路径链接只指向包内用户文档，因此文档可离线查看；包内附带内容见第 6 节。

## 4. 版本管理

- **单一事实来源**：`Cargo.toml` 的 `version`（SemVer）。它自动流入 exe 的 `VERSIONINFO`（`FileVersion`/`ProductVersion`）、便携包目录名与压缩包名；打包脚本还会校验 exe 的 `ProductVersion` 与之一致。
- **0.x 语义**：1.0 之前不承诺兼容；功能或行为变化升 MINOR，修复升 PATCH。路线图里的 v1.0 是**发布切片标签**（M0–M10.9 全部能力并入），与 crate 版本号不是同一概念。

### 改版本

```powershell
powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 <version>
```

脚本会改写 `Cargo.toml`、用 `cargo update --workspace` 刷新 `Cargo.lock`，并打印后续发布步骤。预发布版本（如 `0.2.0-rc.1`）可用：`VERSIONINFO` 的字符串字段保留后缀，数字字段取 `0,2,0,0`。

### 发布步骤

1. 运行上面的 bump 脚本；
2. 把 `CHANGELOG.md` 的 `[Unreleased]` 段改成 `## [<version>] — YYYY-MM-DD`；
3. 跑 `scripts/check.sh`/`scripts/check.ps1` 过门禁，再跑 Windows/Linux 打包脚本；
4. 对 Linux tar.gz 做解压启动冒烟并记录 SHA-256；Windows ZIP 从同一 release commit 重新构建（不得复用旧提交产物）；
5. 提交后打 tag 并推送：`git tag -a v<version> -m "ChainNote <version>"`、`git push <remote> v<version>`；推送到 GitHub（或 Gitee 后等同步）会触发 `release.yml` 重建双平台包、合并 `SHA256SUMS.txt` 并创建 GitHub Release；
6. 核对 Release 产物与说明，把压缩包、`SHA256SUMS.txt` 与证据一起归档。

### 自检

`scripts/bump-version.ps1 -Check` 对比 `Cargo.toml`、`Cargo.lock` 与 `CHANGELOG.md`；锁文件不一致时返回非零退出码。

## 5. 许可与第三方声明

ChainNote 以 **GPL-3.0-only** 发布（见 `LICENSE`）。分发二进制时必须同时提供对应源码，并保留 `THIRD_PARTY_NOTICES.md`；该文件由 `scripts/gen-notices.ps1` 从 `Cargo.lock` 生成，覆盖 Windows 11 amd64 与 Debian 13 amd64 的构建输入。Slint 采用 GPLv3/商业双许可，本项目按 GPLv3 使用。

## 6. 包内附带内容

包内文档的唯一清单是 `packaging/docs.txt`（两个打包脚本与 `tests/m9_package_docs.rs` 共用）。清单包含 `README.md`、`LICENSE`、`CHANGELOG.md`、`THIRD_PARTY_NOTICES.md`、`doc/user-guide.md`、`doc/known-limitations.md`、`doc/release.md` 与 `doc/assets/` 下的两张截图，共 9 个文件；其中 `doc/` 下 5 个文件约 275 KB。README 的相对链接只指向这些文件，因此可以离线打开；完整 `doc/` 树（122 个文件、约 918 KB）不随包分发。

`AGENTS.md`、`doc/README.md`、`doc/roadmap.md`、`doc/verification.md`、`doc/development.md`、`doc/decisions/`、`doc/milestones/`、`doc/evidence/` 与 `doc/history/` 属于开发者文档，不随包分发；包内 README 只用纯文本路径说明它们在源码仓库，不使用外部链接。打包脚本在归档自检时拒绝清单之外的 `doc/` 文件与 `AGENTS.md`，避免新增开发者文档被静默打进包里。

Debian 13 包另带 `install-desktop.sh`、`uninstall-desktop.sh`、`desktop-integration.sh`、`share/applications/chainnote.desktop` 与 16–256 px hicolor 图标；Windows 的图标与版本资源嵌在 exe 内。AppImage 保持精简，只带桌面集成，不附文档。包内二进制来自 release 配置（`strip = true`，无符号表）。启动方式、数据位置与平台差异以包内 README 为准。

## 7. 发布说明（0.1.0）

> 状态：0.1.0 发布说明（2026-11-27 起；2026-11-30 按 ADR-0017 收窄支持平台；2026-12-07 校正产物状态）。`CHANGELOG.md` 的 `## [0.1.0] — 2026-11-27` 之后仍有 `[Unreleased]`，打 tag 前必须合入并更新日期。Debian 13 便携包于 2026-11-27 从工作树（提交 `928831f`）重建并在 Debian 13 解压冒烟，该产物当前不在 `dist/`；`dist/` 现有 Windows 11 amd64 ZIP 为 2026-12-11 工作树（含未提交改动）构建，哈希已写入 `dist/SHA256SUMS.txt`，发布前仍需从同一 release commit 重建双平台包。Windows 11 amd64 人工 GUI 验收已于 2026-12-07 通过（无截图）。安装程序、签名、双平台干净环境与可访问性验收仍按 M9 范围暂缓。

0.1.0 的交付范围见 [`CHANGELOG.md`](../CHANGELOG.md)；支持平台与矩阵见第 1 节。

发布产物与校验：

- Windows 11 amd64 ZIP：`dist/` 现有 2026-12-11 工作树（含未提交改动）构建，SHA-256 见 `dist/SHA256SUMS.txt`，发布前需从 release commit 重建；
- Debian 13 amd64 tar.gz：2026-11-27 从工作树（提交 `928831f`）在 Debian 13 重建、连续两次打包哈希一致并解压启动冒烟；该产物当前不在 `dist/`，SHA-256 见 `doc/evidence/release/README.md`，发布时与 Windows 包一起重建并写入 `dist/SHA256SUMS.txt`；
- AppImage 为可选增强，当前未产出。

完整变更见 [`CHANGELOG.md`](../CHANGELOG.md)，已知限制见 [`known-limitations.md`](known-limitations.md)。

## 8. 升级与回滚

便携包没有安装器、自动更新或数据迁移。升级/回滚都是替换程序目录；文档、`config.json`、`session.json` 与恢复草稿在用户目录，不在程序目录内。

### 8.1 升级

1. 关闭 ChainNote（确认没有未保存标签；正常退出会写会话并清理恢复草稿）。
2. 备份用户数据：Windows 11 `%APPDATA%\ChainNote\`，Debian 13 `${XDG_CONFIG_HOME:-~/.config}/chainnote/`；至少保留 `config.json`、`session.json`，需要保留崩溃草稿时一并备份 recovery 目录。
3. 解压新包到新目录，先不要覆盖旧目录；用新包打开几个文档确认可用。
4. 确认后删除旧程序目录（或保留为回滚副本）。Debian 13 若运行过 `install-desktop.sh`，移动/更换目录后重跑新包里的 `install-desktop.sh`。
5. 设置 schema 向后兼容：旧 `config.json` 缺失字段用默认值；未来版本会回退默认值并在错误条提示，不会静默破坏文件。会话/恢复 DTO 忽略未知字段、缺失字段降级。

### 8.2 回滚

1. 关闭应用；把新程序目录移走，解压上一版压缩包到原路径（或直接启动保留的旧目录）。
2. 如升级后改过设置/会话，先备份当前用户数据再回滚；旧版本可能不认识新版本写入的字段或更高 schema 的 `config.json`，会回退默认值。文档文件本身不受程序版本影响。
3. Linux 若已重跑 `install-desktop.sh`，回滚后需对旧目录再跑一次，或运行 `uninstall-desktop.sh` 清理用户级入口；卸载脚本不会删除用户数据目录。
4. 回滚后如需保留升级期间的会话，重新打开相关文件；崩溃恢复草稿只在本地用户目录，不写入文档。

### 8.3 校验下载

`SHA256SUMS.txt` 记录发布包 SHA-256；Windows 用 `Get-FileHash`，Linux 用 `sha256sum -c` 校验。校验失败不要运行。
