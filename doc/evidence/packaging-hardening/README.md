# 打包脚本加固

> 状态：2026-12-01 完成自动化验证与打包/安装/卸载冒烟（Debian 13 x86_64）。
> 不改变应用功能、平台范围或 M9 路标状态；Windows 打包脚本未在本机执行。

## 1. 问题

用户在 `dist/ChainNote-0.1.0-linux-x86_64/` 里运行 `install-desktop.sh` 时报：

```text
missing desktop integration files under /home/jiaobohan/code/chain-note/dist/ChainNote-0.1.0-linux-x86_64/share
```

现场检查（详见本次提交前的 `dist/` 状态）：

| 观察 | 含义 |
| --- | --- |
| 目录只有 `chainnote`、两个脚本与 `README.md` | 上次打包在“二进制 → 脚本 → 文档循环”中途中断 |
| `dist/*.tar.gz`、`SHA256SUMS.txt` 仍是上一版（11-27） | 本次打包没有走到归档步骤 |
| 目录里的二进制与压缩包内的二进制 md5 不同 | 目录是新构建，压缩包是旧构建 |
| `sha256sum -c SHA256SUMS.txt` 仍通过 | 校验和只覆盖旧压缩包，看不出目录残缺 |

根因不是 `install-desktop.sh` 的缺陷，而是打包脚本的设计问题：整棵树原地暂存，
旧压缩包与旧校验和直到最后才被替换，因此“中断的打包”会留下一个**看起来能用**
的目录，旁边还躺着一个校验通过的旧包。

## 2. 变更

- 图标尺寸清单收敛到 `packaging/icons/sizes.txt`（一行一个、升序）。`build.rs`、
  `tests/m9_icons.rs`、`scripts/gen-icon.sh`、`scripts/gen-icon.ps1`、
  `scripts/package-linux.sh`、`scripts/install-linux-dev.sh` 共用这份清单；
  `build.rs` 另外拒绝清单外的多余 `packaging/icons/<n>.png`。
- `packaging/linux/install-desktop.sh` 改为镜像包内 `share/icons/hicolor` 的实际
  文件，`--uninstall` 清理用户目录下所有 `chainnote.png`/`chainnote.svg`；缺
  `share/` 时提示“这是残缺副本，请用打包脚本重建”。
- `scripts/package-linux.sh` 在 `dist/.staging.XXXXXX` 暂存，归档后逐项校验 20 个
  必需条目（二进制、发布文档、`AGENTS.md`、`doc/` 关键文档、两个安装脚本、
  `.desktop`、7 个尺寸 PNG 与 scalable SVG）才把目录移入 `dist/`；任何一步失败
  都会删除本次产物。
- `scripts/package-windows.ps1` 暂存前删除旧 zip 与 `SHA256SUMS.txt`，压缩后校验
  归档内容，失败时删除 zip 与暂存目录。
- `scripts/install-linux-dev.sh` 用 `packaging/linux/chainnote.desktop` 模板生成
  开发桌面项，不再内嵌第二份 Desktop Entry。
- `scripts/check.sh` 增加 `scripts/*.sh`、`packaging/linux/*.sh` 的 `bash -n`；
  `scripts/check.ps1` 增加 `scripts/*.ps1` 的 PowerShell 语法解析。

## 3. 验证

平台：Debian 13 x86_64（当前开发平台，KDE Wayland）。全部日志在本目录 `logs/`。

| 验证项 | 命令 | 结果 | 日志 |
| --- | --- | --- | --- |
| 通用门禁 | `scripts/check.sh` | 通过（含新增 `bash -n` 段落） | `logs/gates.txt` |
| 清单守卫 | 清单加入 `512` / 放入清单外 `512.png` 后 `cargo build --release` | 两次均按预期失败并给出可执行提示，撤销后构建成功 | `logs/icon-manifest-guards.txt` |
| 可复现打包 | `scripts/package-linux.sh --skip-checks` 连续两次 | 两次 SHA-256 相同，`sha256sum -c` 通过 | `logs/determinism.txt` |
| 安装 / 卸载 | 空 HOME 下 `./install-desktop.sh`、`./uninstall-desktop.sh` | 安装 8 个图标文件并改写 `Exec`/`TryExec`；卸载后（含预置的 512×512 残留）无 `chainnote.*` 剩余 | `logs/install-uninstall.txt` |
| 开发安装脚本 | `scripts/install-linux-dev.sh`（空 HOME） | 由 `.desktop` 模板生成 `Name=ChainNote (dev)` 与绝对 `Exec`/`TryExec`，安装 8 个图标；`--uninstall` 后无残留 | `logs/dev-install.txt` |
| 残缺副本提示 | 删除副本的 `share/` 后运行安装脚本 | 退出码 1，提示 rebuilt 引导，不再只有一句 missing | `logs/partial-copy.txt` |
| 失败清理 | `APPIMAGETOOL=/bin/false scripts/package-linux.sh --skip-checks` | 退出码 1，`dist/` 不残留目录、压缩包或 `SHA256SUMS.txt` | `logs/failure-cleanup.txt` |
| 最终产物 | `scripts/package-linux.sh --skip-checks` + `sha256sum -c` | 20 条必需条目齐全，校验通过 | `logs/final-package.txt` |

## 4. 未覆盖

- `scripts/package-windows.ps1` 的改动（删除旧 zip/校验和、归档自检、失败清理）
  没有在 Windows 上执行：当前开发平台没有 PowerShell。本次只保证逻辑对称与
  `scripts/check.ps1` 的语法解析能覆盖语法；**发布前必须在 Windows 11 amd64 上
  真跑一次打包**，这也是 M9 双平台验收暂停项的一部分。
- 日志在最终打包之后写入，因此包内 `doc/` 携带的是上一轮日志（自引用无法避免，
  与既有 M9 证据目录的做法一致）；仓库里的 `logs/final-package.txt` 才对应
  `dist/` 当前产物，校验以 `dist/SHA256SUMS.txt` 为准。
