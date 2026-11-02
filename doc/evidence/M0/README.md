# M0 证据：项目基线与可运行窗口

- 状态：**已完成**（本地构建、窗口冒烟与质量门禁通过；三平台 CI 按 2026-11-02 变更暂缓）
- 实现日期：2026-11-02
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1

## 1. 本地验收

| ID | 结果 | 证据 |
| --- | --- | --- |
| M0-AC1 `cargo build` | 通过 | 本地命令退出码 0 |
| M0-AC2 窗口/标题/尺寸/三栏占位 | 通过 | `window-default.png`、`window-minimum.png`、`ui-smoke.txt` |
| M0-AC3 关闭窗口正常退出 | 通过 | `ui-smoke.txt`：WM_CLOSE → exit code 0 |
| M0-AC4 fmt | 通过 | `../M1/windows-local-verification.txt` |
| M0-AC5 clippy | 通过 | 同上 |
| M0-AC6 test（含冒烟测试） | 通过 | 同上；`library_smoke_test` |
| M0-AC7 `cargo build --release` | 通过 | 同上 |
| M0-AC8 Cargo.lock/Rust/Slint 可复现 | 通过 | `Cargo.lock`、`rust-toolchain.toml`、`Cargo.toml` |
| M0-AC9 README 三平台构建前提 | 通过 | `README.md` |
| M0-AC10 roadmap 状态更新 | 通过 | `doc/roadmap.md` |
| M0-AC11 三平台 CI | 暂缓 | 2026-11-02 范围变更；M9 前补齐 |
| M0-AC12 三平台同版本 | 暂缓 | 同一 `rust-toolchain.toml`/`Cargo.lock`，无平台专属补丁；M9 前复核 |

## 2. 窗口证据说明

- 默认 Slint 客户区为 1200×800；Windows 外层窗口为 1216×839（含标题栏和边框）。
- 最小尺寸设置为 800×600；`window-minimum.png` 由 `PrintWindow` 直接捕获窗口，避免
  开发机 1280×720 屏幕裁掉状态栏。
- 工具栏 New / Open / Save / Preview 均为静态占位，不绑定业务状态，符合 M0 范围。
- 关闭使用系统 `WM_CLOSE`，进程退出码 0，无 panic。

## 3. 复现

```bash
cargo run --release
```

手工检查：标题 `ChainNote`；默认约 1200×800；缩到 800×600 布局不重叠；关闭退出码 0。

## 4. 已知限制

- M0 不实现打开/编辑/保存/Markdown 预览；这些属于 M3/M5。
- 三平台 CI 已按 2026-11-02 范围变更暂缓，证据在 M9 前补齐。
