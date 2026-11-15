# M9 证据（设置、主题、性能、可靠性）

> 日期：2026-11-06
> 平台：Windows 11 专业版 10.0.26100 x64
> 机器：AMD Ryzen 5 7500F（6C/12T），32 GB RAM
> 工具链：rustc/cargo 1.99.1，release 构建
> 范围：按项目所有者 2026-11-06 变更，**不包含打包、签名与 CI**。

## 1. 本轮结果

| 项目 | 结果 |
| --- | --- |
| 设置文件 | `config.json` 版本化、原子写、损坏/未来版本回退、非法值回退并提示 |
| 设置界面 | 工具栏“设置”与 `Primary+,`；主题、字体/字号、自动换行、会话/恢复开关 |
| 主题 | 浅色/深色；跟随系统使用 Slint `Palette.color-scheme`（无法检测时浅色） |
| 字体/字号 | 10–32；Source 与 Wysiwyg 同步缩放；M9 时只有 Source 自动换行（W2 起 Wysiwyg 也支持） |
| 性能 | 2026-11-06 首测 10 MB 打开约 480–490 ms、工作集峰值 261–272 MB；2026-11-15 最终 625 ms / 250.3 MB，满足 ≤300 MB；延迟行模型 |
| 可靠性 | 设置故障演练 + proptest 编辑/撤销/替换/Markdown/设置不变量 |
| 可访问性 | 键盘快捷键、Tab 焦点、浅/深色 WCAG AA 对比度静态检查 |
| 文档 | README/设置/隐私/已知限制/CHANGELOG 更新 |

## 2. 自动化命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

结果：

- `scripts/check.ps1`：通过，末行 `All quality gates passed.`，见 `quality-gate.txt`；
- `cargo test --all-targets`：全部通过（0 failed）；
- 新增测试：
  - `tests/m9_settings.rs`：10 项；
  - `tests/m9_theme.rs`：3 项；
  - `tests/m9_reliability.rs`：5 项（proptest，48 cases/项）；
  - `tests/m9_performance.rs`：4 项（手动 release 基准）；
  - `src/ui_bridge/wysiwyg.rs`：延迟行模型单元测试。

## 3. 性能（release，Windows 11）

完整输出见 `perf-m9.txt` 与 `perf-existing.txt`。

| 场景 | 结果 | M9 目标 |
| --- | --- | --- |
| 10 MB 打开（读 + 解析 + WYSIWYG 布局） | 约 479–482 ms（读 15–16 / 解析 204–209 / 布局 257–264） | < 3 s |
| 10 MB 工作集峰值 | 约 261–272 MB（多次采样） | ≤ 300 MB |
| 10 MB 加载后工作集 | 140.9 MB | — |
| 20k 行 WYSIWYG 布局 | 13.5–14.1 ms；工作集 24.1–24.4 MB | ≤ 200 MB |
| 10 × 1 MB 标签 | 创建 7.5–8.0 ms；工作集 22.4 MB | 记录 |
| 1 MB Markdown 解析 | 20.6–21.5 ms | < 300 ms |
| 1 MB WYSIWYG 初始布局 | 38.0 ms | — |
| 1 MB WYSIWYG 编辑重建 p95 | 34.2 ms | < 50 ms |
| 1 MB WYSIWYG 普通输入增量布局 p95（2026-11-08） | 0.08 ms | — |
| 10 MB WYSIWYG 普通输入增量布局 p95（2026-11-08） | 3.7 ms | — |
| 1 MB 查找 | 0.84 ms | < 200 ms |
| 空载进程工作集 | 82.1 MB | ≤ 100 MB |
| 1.1 MB WYSIWYG 进程工作集 | 99.6 MB | ≤ 200 MB |

> 2026-11-08 起，单行普通输入/删除走 `WysiwygLayout::apply_local_edit`，不再
> 每次全文解析、全量重建布局或重置 `ListView`；表中增量行只覆盖布局更新，原始
> 输出见 `doc/evidence/W2/incremental-edit.txt`。结构编辑仍走全量重建路径；
> 剩余瓶颈清单见 [`doc/performance-bottlenecks.md`](../../performance-bottlenecks.md)。
>
> 2026-11-15 复测（第一阶段，见 [`doc/evidence/PERF-phase1/`](../PERF-phase1/README.md)）：
> 修复 `is_single_image_line` 二次扫描后，10 MB 核心打开（读 + parse + layout）为
> 16.3 + 211.2 + 454.5 = 682.0 ms；应用内富文本重建另有约 134 ms 的
> outline/字数分析（完整约 0.8 s）。工作集峰值 312.8 MB，仍高于本节
> ≤300 MB 目标。
> 富文本重建改为复用同一次 parse 做大纲/字数，10 MB 少一次约 211 ms 的 parse；
> 行模型内存（`Row` 256 B × 568,601 行）仍待第三阶段优化。
>
> 2026-11-15 第二阶段（见 [`doc/evidence/PERF-phase2/`](../PERF-phase2/README.md)）：
> 表格单元格普通文本、顶层空行首字符、单行选区替换和普通段落回车改为局部布局，
> 不再走全量 parse + layout。
>
> 2026-11-15 第三阶段（见 [`doc/evidence/PERF-phase3/`](../PERF-phase3/README.md)）：
> 逐块消费 `MarkdownDoc`、叶子 run 随 block 释放、`Row.table` 装箱和单可视行
> 内联，把 10 MB 核心打开降到约 625 ms、工作集峰值降到 **250.3 MB**，
> 在本机 headless m9 基准中满足 ≤300 MB 目标（此前 309.9–318.7 MB 未达标）。
> 真实 GUI 进程的内存仍需在 Windows GUI 验收时复核。
>
> 进程工作集通过 `GetProcessMemoryInfo` 采样；10 MB 峰值由后台线程在布局期间
> 每 1 ms 采样 `WorkingSetSize`。2026-11-06 探针为解析后 live 191.6 MB、
> 布局后 live 123.6 MB；2026-11-15 最终探针为解析后 live 223.6 MB、
> 布局后 live 188.6 MB、布局 allocator 峰值 233.3 MB（`Row` 224 B）。

### 3.1 10 MB 内存优化

- `WysiwygLayout` 不再为全部行创建 Slint `RichRow`/嵌套 span 模型；改为惰性
  `WysiwygRowsModel`，`ListView` 请求哪一行才构建哪一行。
- 布局输入改为轻量 `BlockSpan` + `LayoutInline`（仅范围/样式/共享 URL）；
  2026-11-15 起逐块消费 `MarkdownDoc`，叶子 run 随 block 结束释放，不再在构建
  全部 span 时同时持有完整解析模型。
- `Row.table` 装箱、单可视行内联，`Row` 从 256 B 降到 224 B；`Row.spans` 使用
  精确大小的 `Box<[StyleSpan]>`，`StyledRun.link` 使用 `Arc<str>`。
- 优化前该基准工作集约 414 MB；2026-11-06 约 265 MB；2026-11-15 为 250.3 MB，
  headless m9 基准满足 ≤300 MB 目标。

## 4. 手工验收与截图

| 文件 | 内容 |
| --- | --- |
| `dark-theme-settings.png` | 深色主题 + 设置对话框（会话恢复/草稿恢复关闭） |
| `runtime-theme-switch-light.png` | 运行中从深色切到浅色并点击“应用”，配置持久化为 `light` |
| `runtime-font-size-20.png` | 运行中把字号从 14 改为 20 并应用，Wysiwyg 行高/字宽同步更新 |
| `runtime-font-family-consolas.png` | 运行中把字体从 Cascadia Mono 改为 Consolas 并应用；中文回退仍可读 |
| `font-fallback-cjk-emoji.png` | Consolas 16px 打开 `cjk-emoji.md`；中文、emoji、组合字符回退可读 |
| `scale-200-settings.png` | `SLINT_SCALE_FACTOR=2` 下设置对话框不裁切、焦点环与控件状态可见 |
| `source-wrap-off.png` | `word_wrap: false`：`fixtures/files/long-line.md` 长行不换行，可横向滚动 |
| `source-wrap-on.png` | `word_wrap: true`：同一夹具自动软换行，短行仍独立显示 |

复现：

1. 用临时 `APPDATA`/`LOCALAPPDATA` 隔离用户配置；
2. 写入 `ChainNote/config.json`（主题 dark、字号 14）；
3. 启动 `target/release/chainnote.exe fixtures/markdown/kitchen-sink.md`；
4. `Ctrl+,` 或工具栏“设置”打开设置；选择“浅色”后点“应用”；
5. 重新打开设置，把字号改为 20 后点“应用”；
6. 关闭应用后检查 `config.json` 中 `theme` 与 `font_size` 已更新。

> 自动换行截图使用临时会话把 `fixtures/files/long-line.md` 以 Source 模式恢复，
> 分别以 `word_wrap: false/true` 启动。
>
> 截图使用 `spikes/capture-window.ps1` / `spikes/click-window.ps1`；运行中多步点击
> 使用临时 PowerShell 脚本，方法与 `click-window.ps1` 相同（`SetCursorPos` +
> `mouse_event`）。

## 5. 故障与降级

- `tests/m9_settings.rs`：
  - 缺失文件 → 默认值，不创建文件；
  - 损坏 JSON / 未来版本 → 类型化错误，文件保留；
  - 非法主题/字号/间隔/最近上限 → 默认值 + 警告；
  - 只读文件（Windows）→ 写入失败，原字节不变；
  - 父路径是文件、目标是目录 → 写入失败，已有配置不变。
- `tests/m9_reliability.rs`：
  - 任意编辑序列后撤销/重做回到原文本/最终文本，光标/选区不越界；
  - `replace_all` 为单一可撤销事务；
  - 任意 Unicode Markdown 输入不 panic，行范围与几何有限；
  - 任意设置 JSON 不 panic，成功加载时字号/最近上限/字体族在合法范围。
- `app::diagnostics`：panic 写入数据目录 `panic.log`，只含位置与消息；不记录正文。

## 6. 已知限制与未完成项

- M9 当时 Wysiwyg 软换行未实现；该限制已由 W2（ADR-0007）消除，自动换行现在同时
  影响 Source 与 Wysiwyg。M9 记录保留为当时状态。
- M9 §6.1 建议的 `tracing` 日志框架未引入；本轮只有 panic 位置/消息日志，避免在
  M9 收尾阶段新增日志依赖。
- 字体族按等宽字体校准；非等宽字体不保证。CJK/emoji/space 已由隐藏 `Text` 实测
  （2026-11-07 W2 字体度量修复，见 `doc/evidence/W2/README.md` 第 7 节）。
- macOS/Linux 的主题检测、字体度量、200% 缩放、Narrator/VoiceOver/Orca、
  IME 与光标映射未在本轮验证（无对应环境）。
- 打包、签名/公证、干净环境安装/卸载、文件关联、SHA-256、三平台 CI 和
  Slint GPLv3/商业许可决策**不属于本轮范围**；M9 保持“进行中”，不得宣称 v1.0 已发布。
- 上述打包与许可证项的后续进展见 2026-11-15 的
  [`doc/evidence/M9-portable-packages/`](../M9-portable-packages/README.md)
  （GPL-3.0-only、Windows x64 便携 ZIP 已冒烟、Linux 脚本待 Linux 验证）；
  安装包、签名/公证、macOS 与 CI 仍未做。
