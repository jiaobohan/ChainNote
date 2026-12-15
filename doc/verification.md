# 验证与验收规范

> 状态：以 [roadmap.md](roadmap.md) 第 1、7 节为准；本文件只定义门禁、验收环境与证据口径。更新日期：2026-12-07 适用：所有路标

本规范定义“怎样才算验证通过”。每个路标的文档只写该路标特有的验收项；通用门禁、证据格式和手工验收方法以本文为准。

## 1. 通用质量门禁

代码开始后，每个路标合并前必须通过：

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

`scripts/check.sh` / `scripts/check.ps1` 串起上述四项：Linux 额外跑 `cargo test --release --test large_file`、`bash -n`（`scripts/*.sh`、`packaging/linux/*.sh`），Windows 额外跑 `large_file` 与 `scripts/*.ps1` 的 PowerShell 语法解析。两个打包脚本默认调用同一个检查脚本，只有显式传 `--skip-checks`（Windows 为 `-SkipChecks`）才跳过。

要求：

- 门禁在本地开发机与 GitHub Actions 执行：`.github/workflows/release.yml` 仅推送 `v*` tag 时触发，Windows（`windows-latest`）与 Debian 13 容器（`debian:13`）的打包脚本先调用 `scripts/check.ps1`/`scripts/check.sh` 并缓存 Cargo 依赖；GitHub Windows runner 为 Windows Server x64，不替代 Windows 11 amd64 人工验收；
- 发布由同一工作流完成：`check-tag` job 先校验 tag 与 `Cargo.toml` 版本，归档自检后 `publish` 合并 `SHA256SUMS.txt` 并创建 GitHub Release；普通 push 与 PR 不构建；
- `.github/workflows/sync-from-gitee.yml` 每天一次与手动触发从 Gitee 同步分支与 tag（含删除清理，GitHub 默认分支受保护；`SYNC_TOKEN` 需 Contents 与 Workflows: Read and write），不运行门禁；
- 不允许用 `#[allow(...)]` 掩盖新警告，除非在代码注释中说明原因；
- 测试必须可在干净 checkout 上重复运行；
- 测试不得依赖网络、真实用户目录或未提交的本地文件；
- 文件系统测试使用临时目录，测试结束自动清理；
- GUI 手工验收使用提交到 `fixtures/` 的固定样例，不使用临时手写内容作为唯一证据。

## 2. 测试分层

| 层级 | 位置 | 目标 | 阻塞 |
| --- | --- | --- | --- |
| 核心单元 | `core/` 内 `#[cfg(test)]` | 文档、历史、搜索、Markdown、布局与几何 | 是 |
| 文件与服务 | `tests/` | 打开/保存/编码/原子替换/故障安全/链接/图片 | 是 |
| 控制器与会话 | `app/` 或 `tests/` | 命令序列、脏状态、关闭决策、标签/会话/恢复 | 是 |
| 快照与属性 | `tests/` + `insta`/`proptest` | 解析/布局稳定、编辑不变量 | 是 |
| 性能基准 | `tests/*performance*`、`#[ignore]` | 大文件打开/输入/换行/搜索/内存 | M9 起发布门禁 |
| UI 手工验收 | 路标文档的手工脚本 | 真实窗口、IME、对话框、视觉与项目所有者确认 | 是 |
| UI 静态检查 | `tests/m8_5_ui_theme.rs`、`m9_theme.rs`、`ui_tooltip.rs` | 颜色/字号 token、对比度、光标矩阵、tooltip 接线 | 是 |
| 文档与证据 | 本文件、`doc/evidence/` | 命令、逐项结果、性能数据与证据引用 | 是 |

### 2.1 为什么不把 GUI 自动化作为唯一验收

Slint 的测试后端/窗口自动化能力取决于锁定的版本和平台。MVP 阶段以：

1. `core`/`app` 的 headless 测试保证业务正确性；
2. 固定手工脚本保证真实交互；
3. 项目所有者按脚本人工验收并记录逐项结果。

为主。只有在 M2 确认可稳定运行后，才把 Slint UI 自动化加入门禁。

## 3. 手工验收环境

除非路标另有说明，手工验收至少覆盖：

| 项目 | 要求 |
| --- | --- |
| 操作系统 | 开发期：当前平台（2026-11-22 起为 Debian 13 x86_64 / KDE Wayland）；M9：Windows 11 x86_64（amd64）与 Debian 13 x86_64（amd64） |
| 缩放 | 100% 与 150% 各一次（M9 加 200%） |
| 输入法 | 开发期：当前平台输入法（2026-11-22 起为 Debian 13 fcitx5）；M9：补 Windows 11 微软拼音与 Debian 13 fcitx5，每个支持平台至少一次中文候选词输入 |
| 键盘 | 所有声明的快捷键仅用键盘可完成；`Primary` 在 Windows 11 与 Debian 13 均为 Ctrl |
| 主题 | 浅色；M9 加深色/高对比度 |
| 文件 | 固定 fixtures，包含 LF/CRLF、中文、emoji、长行 |
| 屏幕 | 1280×720 与 1920×1080 各一次（M9） |

记录验收机器的 CPU/内存/磁盘类型，性能数据必须注明是 debug 还是 release。

### 3.1 平台冒烟范围

- 开发期：当前开发平台（Debian 13）跑门禁与 UI/IME/性能手工验收；GitHub Actions 仅在 `v*` tag 上跑双平台 headless 门禁与打包（2026-12-15 恢复）；
- M9：Windows 11 amd64 与 Debian 13 amd64 完整解压/运行/清理验收；不替代日常门禁。
- 真实 GUI/IME 始终由项目所有者手工验收，每个证据注明平台。

> 2026-11-30 平台范围（ADR-0017）：v1.0 仅支持 Windows 11 amd64 与 Debian 13 amd64；macOS、Windows 10、Ubuntu/其他 Linux、Debian 12、glibc < 2.35 与非 x86_64 不支持。历史“三平台”、macOS、Ubuntu best-effort 要求以本变更为准。2026-12-07 证据规范：本仓库不保存验收截图/录屏；验收由项目所有者人工确认，证据保留命令、逐项结果、性能数据与日志（第 5 节）。

## 4. 测试夹具约定

建议目录（代码阶段创建）：

```text
fixtures/
├─ files/
│  ├─ empty.md
│  ├─ lf.md
│  ├─ crlf.md
│  ├─ bom.md
│  ├─ mixed-endings.md
│  ├─ unicode.md
│  ├─ long-line.md
│  └─ invalid-utf8.bin
├─ markdown/
│  ├─ kitchen-sink.md
│  ├─ headings.md
│  ├─ emphasis.md
│  ├─ lists.md
│  ├─ tables.md
│  ├─ code.md
│  ├─ links-images.md
│  ├─ local-links.md / local-link-target.md（P1 GUI 手工验收）
│  ├─ html-raw.md
│  ├─ cjk-emoji.md
│  ├─ malformed.md
│  └─ large-1mb.md（可由脚本生成，避免提交大文件）
└─ session/
   ├─ valid.json
   └─ corrupt.json
```

规则：

- 每个夹具在对应路标文档中说明“验证什么”；
- 快照测试的期望输出与夹具一起提交；
- 大文件用生成脚本或 `#[ignore]` 基准测试，避免仓库膨胀；
- 非法 UTF-8 用二进制夹具，不用文本编辑器手工制造。

## 5. 证据规范

每个路标完成时，至少留下以下文字证据（放入 `doc/evidence/README.md` 与对应主题目录）：

1. 自动化命令与结果摘要（失败数为 0，注明平台与运行方式）；
2. 项目所有者人工验收结论：日期、平台、逐项“通过/失败/不适用”，以及无肉眼可见回归的确认；
3. 性能与内存数据（release、平台、机器配置、样本大小、重复次数；工作集峰值/空闲值）；
4. 已知限制与后续路标链接。

证据不得只写“已验证”。本仓库不保存验收截图/录屏，验收结论由项目所有者人工确认与上述文字记录保证；可复现性由固定 fixtures、逐项结果和自动化门禁输出保证。

## 6. 完成定义（DoD）

一个路标只有同时满足以下条件才算完成：

- [ ] 路标文档中的验收项全部通过；
- [ ] 新增/修改逻辑有对应测试；
- [ ] 通用质量门禁通过；
- [ ] 没有引入前一路标的回归；
- [ ] 手工脚本已执行并留下逐项结果与项目所有者确认；
- [ ] 文档中的状态、依赖、已知限制已更新；
- [ ] 若产生架构决策，ADR 已写入 `doc/decisions/` 并被接受；
- [ ] 没有把后续路标的功能当作本路标验收依据。

## 7. 性能验证方法

> 当前基线、剩余瓶颈见 7.2；原始性能输出见 [`evidence/README.md#perf`](evidence/README.md#perf)。

M9 起额外运行（本机固定脚本）：

```bash
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
```

性能目标统一在 **release 构建**、固定机器、固定夹具上测量：

```bash
cargo build --release
cargo bench            # 若使用 criterion
```

报告至少包含：

- 机器：CPU、内存、磁盘类型、OS/版本/架构；
- 平台：开发期记录当前平台（2026-11-22 起为 Debian 13 x86_64）；M9 分别记录 Windows 11 amd64 与 Debian 13 amd64；目标以各平台参考机为准；
- 构建：`--release`，是否开启 LTO；
- 样本：文件大小、行数、语言/字符组成；
- 指标：中位数与 p95（至少 5 次，冷/热启动分开）；
- 测量点：打开、保存、首次预览、输入到预览更新、搜索、滚动帧时间、内存峰值；
- 内存：工作集峰值、加载后空闲工作集、Private Bytes（口径见 7.1）。

建议目标（M9 最终验收，可按实测调整但需记录理由）：

| 指标 | 目标 |
| --- | --- |
| 冷启动到可输入 | < 1.5 s |
| 打开 1 MB Markdown | < 500 ms |
| 打开 10 MB Markdown | < 3 s |
| 1 MB 文档 Markdown 解析 | < 300 ms |
| 按键到编辑器屏幕更新 p95 | < 50 ms（1 MB 文档，不含预览防抖） |
| 预览更新（150 ms 防抖后） | < 300 ms（1 MB 文档） |
| 查找 1 MB 文档 | < 200 ms |
| 空闲 CPU | 接近 0% |

### 7.1 内存目标与测量口径

内存目标按“文档规模 × 预览开关”分档，主指标是 **release 构建的进程工作集峰值**：

| 场景 | 文档规模 | 预览 | 目标（工作集峰值） |
| --- | --- | --- | ---: |
| 空载 / Untitled | 0 | 关闭 | ≤ 100 MB |
| 小文档 | ≤ 256 KB | 开启 | ≤ 100 MB |
| 中大型源码 | 1 MB / 10,000 行 | 关闭 | ≤ 200 MB |
| 中大型预览 | 1 MB（固定夹具，记录块数） | 开启（块级虚拟化） | ≤ 200 MB |
| 大文档源码 | 20,000 行（约 2 MB） | 关闭 | ≤ 200 MB |
| 超大文档 | 10 MB | 开/关（虚拟化/视口化） | ≤ 300 MB |
| 超出范围 | > 20,000 行或 > 10 MB | — | 不承诺固定上限；记录并在 UI 提示 |

测量要求：

- 主指标：`PeakWorkingSet64`（Windows 11）、`VmHWM`（Debian 13）；同时记录加载后空闲 10 s 的工作集（WorkingSet / RSS）与 Private Bytes；
- release 构建、1200×800 窗口、100% 缩放、无调试器；加载完成后 10 s 内采样；
- 至少 3 次运行（M9 发布验收至少 5 次），报告中位数与最大值；注明机器、构建配置和是否 LTO；
- 固定夹具：1 MB Markdown（记录块数）、10,000/20,000 行源码、≤256 KB 小文档，必须包含中文/emoji；预览开/关分别记录；
- 1 MB/10 MB 预览未实现块级虚拟化时，按未达标处理，不能临时放宽目标；
- 当前 M2 基线（Windows，release，空闲 8 s 工作集，非峰值）：空载 74 MB、≤100 KB 预览 91 MB、256 KB 预览 112 MB、1 MB 源码 206 MB、1 MB 预览 212 MB；M3 将 1.1 MB 源码降到约 94.9 MB；M5 的块级虚拟化将 256 KB/1 MB 预览降到约 77 MB（编辑后峰值 113.7 MB），证据见 `doc/evidence/perf/m5-performance.txt`；M9 继续复核；
- 未达标时必须记录原因、优化计划、是否阻塞发布，并取得项目所有者确认；不允许静默降低目标；
- M9 双平台功能验收均需通过；性能例外需逐平台记录并说明原因；开发期只记录当前平台数据。

### 7.2 当前基线（2026-11-26）

| 项目 | 1 MB | 10 MB |
| --- | --- | --- |
| `parse + layout`（全量） | 约 47–50 ms | 约 0.63–0.67 s + analysis 约 128 ms |
| 普通单行输入增量 | p95 0.13 ms | p95 2.9 ms |
| 结构编辑全量重建 | p95 47.3 ms | 约 0.63 s（打开同口径） |
| 表格单元格局部编辑 | p95 0.045 ms | p95 0.124 ms |
| 普通段落回车 | p95 2.29 ms | p95 23.7 ms |
| 换行全量重建 / rewrap | p95 36.96 / 4.30 ms | rewrap p95 7.01 ms |
| 20k 行布局 / 10×1 MB 标签 | — | 16.8 ms / 增量 14.4 MB |
| 10 MB 工作集峰值 | — | **250.3 MB**（布局 live 188.6 MB，`Row` 224 B） |

剩余瓶颈：Markdown 标记/格式化/结构回车/表格结构等全量重建、局部编辑后的 meta 解析、10 MB 解析阶段峰值、查找栏每次编辑的全文扫描、文件夹/图片同步 I/O、部分 `ListView` reset。完整阶段数据与原始输出见 [`doc/evidence/README.md#perf`](evidence/README.md#perf)。

## 8. 回归策略

- 每个路标结束时，运行之前所有路标的自动化测试；
- 手工回归至少覆盖：打开、编辑、保存、未保存关闭、预览、查找/替换、IME；
- 修复 bug 时先加失败测试，再修复；
- Markdown 渲染模型变更必须更新快照并在 PR 中展示差异；
- 性能回归超过 20% 必须解释原因。

## 9. 安全与隐私检查

- 预览不得执行脚本、加载远程图片或自动打开链接；
- 外部链接必须用户确认，且只允许 `http`/`https`/`mailto`；
- 恢复文件只写入应用数据目录，退出/恢复后清理；
- 日志不得记录文档正文、完整路径（可记录文件名或哈希）；
- 发布包不包含测试夹具、调试符号（可选）或开发密钥。
