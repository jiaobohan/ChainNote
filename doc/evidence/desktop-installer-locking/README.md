# 桌面集成安装脚本串行化

> 状态：2026-12-02 完成自动化验证与快速失败、并发、锁超时、安装/卸载冒烟
> （Debian 13 x86_64）。不改变应用功能、平台范围或 M9 路标状态。

## 1. 问题

`packaging/linux/install-desktop.sh` 与 `scripts/install-linux-dev.sh` 写同一批用户级
文件（`${XDG_DATA_HOME:-~/.local/share}/applications/chainnote.desktop` 与
`icons/hicolor/**/apps/chainnote.{png,svg}`），原来各自有一份 `refresh_caches`、
卸载清理逻辑，而且是“原地 truncate + 写入”：

- 同时启动两次（例如双击两次、或解压新目录后同时跑便携包与开发安装脚本）会交错
  写同一个 `.desktop`，读者可能看到半截文件、`Exec`/`TryExec` 指向不同包；重复的
  那次运行也只是把同样的活再做一遍；
- 安装与卸载并发时最终状态不确定；
- Ctrl-C / 崩溃中断会把入口留在半截状态（`>` 先截断再写）。

## 2. 变更

- 新增 `packaging/linux/desktop-integration.sh`，随便携包发布，两个安装脚本 source
  同一份实现：
  - `chainnote_acquire_lock [--wait]`：对
    `${XDG_DATA_HOME:-~/.local/share}/.chainnote-desktop.lock` 取独占 `flock`。
    **默认 `flock --nonblock`**：锁被占用时打印提示并立即退出 75，不写任何文件、
    不再重复执行同一份安装；`--wait` 改用 `flock --timeout 30` 排队，超时同样
    退出码 75。无 `flock`（非 Debian 主机）时退回单次运行行为。
  - `chainnote_atomic_write` / `chainnote_atomic_install`：先 `mktemp` 到目标目录、
    写入后 `mv -f` 原子替换；`chainnote_cleanup` + `chainnote_install_trap` 清理
    中断留下的临时文件。
  - `chainnote_remove_stale_temps`：持锁后清理上次（`SIGKILL` 无法运行 trap）残留的
    `.chainnote.*.XXXXXX` 临时文件。
  - `chainnote_remove_desktop_files` / `chainnote_refresh_caches`：安装与卸载共用，
    避免两份实现漂移。
- `packaging/linux/install-desktop.sh`：改为 source 包内 helper，新增 `--wait`；
  校验（缺 helper、缺 `share/`、缺可执行文件）仍在写入前失败；入口与图标改走原子
  写；`--uninstall` 也在同一把锁下执行。
- `scripts/install-linux-dev.sh`：删除自己那份 `refresh_caches`、卸载清理和直接写入，
  改用同一 helper，并同样支持 `--wait`，因此开发安装与便携包安装互相排斥。
- `scripts/package-linux.sh`：把 `desktop-integration.sh` 以 0644 暂存进包，并加入
  归档自检必需条目。
- `tests/m9_icons.rs`：新增 `desktop_installers_share_locking_and_atomic_writes`，
  并让归档自检断言覆盖新文件、`--wait` 透传与 `flock --nonblock`。

## 3. 验证

平台：Debian 13 x86_64（当前开发平台）。全部日志在本目录 `logs/`，均在临时 `HOME`
与临时包副本中执行，不触碰真实用户目录。

| 验证项 | 命令 | 结果 | 日志 |
| --- | --- | --- | --- |
| 快速失败 | 外部持锁 3 s 后运行安装脚本（默认） | 11 ms 内退出 75，提示“本次不改动任何文件”，不创建入口 | `logs/fail-fast.txt` |
| `--wait` | 外部持锁 1 s 后运行 `--wait` | 等待 777 ms 后安装成功 | `logs/fail-fast.txt` |
| 幂等 | 同一脚本连续运行两次（无锁冲突） | 83 ms 完成、入口 SHA-256 相同、`Exec` 行唯一、8 个图标 | `logs/fail-fast.txt` |
| 原子读 | 1500 次重写期间高频读取入口 | 旧写法（`> entry`）读到 4 次截断；`chainnote_atomic_write` 8164 次采样 0 次截断 | `logs/atomicity.txt` |
| 并发默认行为 | 10 轮两个包同时安装（不加 `--wait`） | 20 次调用中 10 次成功、10 次退出 75；最终入口只有 1 行 `Exec`，`Exec`/`TryExec` 同包 | `logs/concurrency.txt` |
| 并发 `--wait` | 同上加 `--wait` | 20/20 成功，最终入口完整、无重复行 | `logs/concurrency.txt` |
| 安装 vs 卸载 | 10 轮安装与卸载同时启动（`--wait`） | 无失败；最终一次安装后入口完整、图标 8 个、无临时残留 | `logs/concurrency.txt` |
| 残留清理 | 预置两个 `.chainnote.*.XXXXXX` 后运行 | 下次运行清理为 0（模拟 `SIGKILL` 无法运行 trap） | `logs/concurrency.txt` |
| 卸载 | `--uninstall` | 入口与 `chainnote.*` 图标全部移除，0 字节锁文件保留 | `logs/concurrency.txt` |
| 锁超时 / 持有者退出 | 外部持锁 45 s，`--wait` 安装脚本置于 35 s wall clock 下；另一轮在等待 2 s 后 `kill -9` 持锁进程 | 前者 30 s 后退出码 75、提示重试、未写入任何文件；后者在持有者死亡后立即获得锁并安装成功（2.08 s） | `logs/lock-timeout.txt` |
| 开发安装脚本 | `scripts/install-linux-dev.sh` / `--uninstall` | `Name=ChainNote (dev)`、绝对 `Exec`/`TryExec`、8 个图标、共用锁；持锁时 6 ms 退出 75；卸载后无残留 | `logs/dev-installer.txt` |
| 残缺副本 | 缺 helper / 缺 `share/` | 均退出码 1 并提示重建，用户数据目录 0 个文件 | `logs/partial-copy.txt` |
| 重新打包 | `SKIP_APPIMAGE=1 scripts/package-linux.sh --skip-checks` | 归档自检 21 条必需条目（含 `desktop-integration.sh`），`sha256sum -c` 通过 | `logs/packaging.txt` |
| 新包安装 | `dist/ChainNote-0.1.0-linux-x86_64/install-desktop.sh`（临时 HOME） | 8 个图标、`Exec`/`TryExec` 指向包内二进制；持锁时退出 75；卸载后无残留 | `logs/packaging.txt` |
| 通用门禁 | `scripts/check.sh` | 通过 | `logs/gates.txt` |

## 4. 未覆盖

- 锁依赖 util-linux `flock`（Debian 13 自带）。没有 `flock` 的主机仍能安装，但没有
  串行化保证；脚本不报错，属非支持平台行为。
- 便携包内容新增一个文件（归档自检必需条目 20 → 21）。`dist/` 不入库；本次已用
  `SKIP_APPIMAGE=1 scripts/package-linux.sh --skip-checks` 就地重建（当前环境没有
  `appimagetool`，因此未发布 AppImage）。
- 快速失败依赖安装确实由另一个进程执行；若用户连续点击两次而第一次已经结束，第二
  次会照常重新安装一次（幂等，内容相同）。
