# 便携包与发布证据

> 历史发布证据索引：当前版本号、发布历史与发布产物分别以 `Cargo.toml`、`CHANGELOG.md` 与 GitHub Releases 为准。原始逐项记录见 Git 历史，这里只保留发布相关结论与日志。

- Debian 13 amd64 tar.gz：2026-11-27 从提交 `928831f` 构建，连续两次打包字节级一致，SHA-256 `e3e11e61…`；解压到隔离 XDG/HOME 后启动、打开 kitchen-sink、8 秒存活、SIGTERM 正常退出。见 `linux-package.txt`、`linux-smoke.txt`。
- 产物硬性要求 glibc 2.35+；`GLIBC_2.39` 只是弱符号。见 `linux-glibc-2.35.txt`。
- 包内 `ui/icon.png` 与 `chainnote.ico` 的 256 px 渲染一致；见 `icon-match.txt`、`window-icon.txt`、`verify-exe.txt`。
- Windows 11 amd64 ZIP：2026-11-15 历史构建与 2026-12-11 工作树重打包记录仅作历史证据；发布包由 `v*` tag 触发的 CI 从 release commit 构建。见 `package-windows.txt`、`smoke-extracted.txt`。
- 发布产物与校验和以 tag 触发的 CI 发布结果为准；本地 `dist/` 不进入版本库。
