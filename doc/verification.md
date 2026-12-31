# 验证规范

> 状态：以 [roadmap.md](roadmap.md) 第 1、7 节为准；本文件只定义门禁、测试分层、验证策略与性能口径。

本规范定义门禁、测试分层、验证策略与性能口径。**验收项只允许引用自动化测试、质量门禁或性能命令**：进行中的里程碑文档每个验收项必须写明对应的测试文件、测试名或命令，并在干净 checkout 上重复运行通过；长期文档不复制测试名清单，测试代码是验收标准的唯一载体。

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

- 门禁在本地开发机与 CI 执行；每次分支 push（同步推送与直接推送）由 `.github/workflows/ci.yml` 在 Debian 13 容器与 Windows 上执行完整门禁；工作流定义、触发条件与运行环境见 `.github/workflows/`，发布流程见 `doc/release.md`；
- 不允许用 `#[allow(...)]` 掩盖新警告，除非在代码注释中说明原因；
- 测试必须可在干净 checkout 上重复运行；
- 测试不得依赖网络、真实用户目录或未提交的本地文件；
- 文件系统测试使用临时目录，测试结束自动清理；
- 自动化测试与质量门禁必须执行并通过，结果保留在本地或 CI 运行记录中。

## 2. 测试分层

| 层级 | 位置 | 目标 | 阻塞 |
| --- | --- | --- | --- |
| 核心单元 | `src/core/` 内 `#[cfg(test)]` | 文档、历史、搜索、Markdown、布局与几何 | 是 |
| 文件与服务 | `tests/` | 打开/保存/编码/原子替换/故障安全/链接/图片 | 是 |
| 控制器与会话 | `src/app/` 或 `tests/` | 命令序列、脏状态、关闭决策、标签/会话/恢复 | 是 |
| 快照与属性 | `tests/` + `insta`/`proptest` | 解析/布局稳定、编辑不变量 | 是 |
| 性能基准 | `tests/*performance*`、`#[ignore]` | 大文件打开/输入/换行/搜索/内存 | M9 起发布门禁 |
| UI 静态检查 | `tests/m8_5_ui_theme.rs`、`m9_theme.rs`、`ui_tooltip.rs` | 颜色/字号 token、对比度、光标矩阵、tooltip 接线 | 是 |

### 2.1 验收项只引用自动化验证

每个新增或修改的进行中里程碑文档，其验收项都必须绑定具体自动化测试、质量门禁命令或性能命令，并写明测试文件、测试名或命令；测试代码是验收标准的唯一载体，长期文档不复制测试名清单。无法自动化的行为不写成验收项，记入 `doc/known-limitations.md` 或先补自动化测试。需要真实 GUI/IME 的测试标 `#[ignore]`，并在对应测试或文档写明自动化运行命令。

## 3. 平台与运行环境

支持平台见 [README.md](README.md) 3.5。自动化测试与门禁在开发机与 CI 执行，性能数据需注明构建配置（debug/release）、平台与样本；详见第 7 节。

## 4. 测试夹具约定

测试夹具位于 `fixtures/`：`files/` 存放编码/换行/字节级文件，`markdown/` 存放解析、链接、锚点、表格与排版样本；大文件可用生成脚本或 `#[ignore]` 基准测试，避免仓库膨胀。

规则：

- 每个夹具在对应测试或文档中说明“验证什么”；
- 快照测试的期望输出与夹具一起提交；
- 非法 UTF-8 与遗留编码用二进制夹具，不用文本编辑器构造。

## 5. 验证结果

自动化测试与质量门禁必须执行并通过，结果保留在本地或 CI 运行记录中；原始日志与性能输出不提交到仓库。文档只引用仓库内路径，不写外部运行 URL。

## 6. 完成定义（DoD）

一个路标只有同时满足以下条件才算完成：

- [ ] 进行中的里程碑文档（若有）每个验收项都绑定具体自动化测试、质量门禁或性能命令并通过；
- [ ] 新增/修改逻辑有对应测试；
- [ ] 通用质量门禁通过；
- [ ] 没有引入前一路标的回归；
- [ ] 用户可见行为变化已按需同步 `doc/user-guide.md` 与 `doc/known-limitations.md`；
- [ ] 若产生长期架构决策，已追加到 `doc/decisions/README.md`；
- [ ] 里程碑完成时已更新 `doc/roadmap.md` 状态并删除临时里程碑文档（若有）；
- [ ] 没有把后续路标的功能当作本路标验收依据。

## 7. 性能验证方法

> 当前基线、剩余瓶颈见 7.2。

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

建议目标（M9 最终基准，可按实测调整但需记录理由）：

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
- 至少 3 次运行（M9 发布基准至少 5 次），报告中位数与最大值；注明机器、构建配置和是否 LTO；
- 固定夹具：1 MB Markdown（记录块数）、10,000/20,000 行源码、≤256 KB 小文档，必须包含中文/emoji；预览开/关分别记录；
- 1 MB/10 MB 预览未实现块级虚拟化时，按未达标处理，不能临时放宽目标；
- 历史基线（M2/M3/M5，Windows，release，空闲 8 s 工作集，非峰值）：空载 74 MB、≤100 KB 预览 91 MB、256 KB 预览 112 MB、1 MB 源码 206 MB、1 MB 预览 212 MB；M3 将 1.1 MB 源码降到约 94.9 MB；M5 的块级虚拟化将 256 KB/1 MB 预览降到约 77 MB（编辑后峰值 113.7 MB）；M9 已复核，当前基线见 7.2；
- 未达标时必须记录原因、优化计划、是否阻塞发布；不允许静默降低目标；
- 双平台性能基准按各自记录复核；性能例外需逐平台记录并说明原因；开发期只记录当前平台数据。

### 7.2 当前基线（2026-11-26，2026-12-19 补充 P14）

| 项目 | 1 MB | 10 MB |
| --- | --- | --- |
| `parse + layout`（全量） | 约 47 ms | 约 0.61–0.64 s + analysis 约 128 ms |
| 普通单行输入增量 | p95 0.003 ms | p95 0.029 ms |
| 结构编辑全量重建 | p95 47 ms | 约 0.61–0.64 s（打开同口径） |
| 块级结构编辑（段落/标题内 Markdown 标记，P8.1） | p95 0.015 ms | p95 0.099 ms |
| 容器结构编辑（列表，P8.2） | — | p95 0.102 ms |
| 表格结构编辑（P8.2） | — | p95 0.126 ms |
| 块级 meta 增量更新（outline+字数，P8.3） | p95 0.282 ms | p95 3.638 ms |
| 单块撤销（布局+分析缓存，P8.4） | — | p95 0.266 ms |
| 表格单元格局部编辑 | p95 0.040 ms | p95 0.118 ms |
| 普通段落回车（P14 目标 <3 ms） | p95 0.028 ms | p95 0.095 ms（已达标） |
| 换行全量重建 / rewrap | p95 50.8 / 3.12 ms | rewrap p95 5.11 ms |
| 20k 行布局 / 10×1 MB 标签 | — | 16.7 ms / 增量 14.4 MB |
| 10 MB 工作集峰值 | — | **267.9 MB**（`Row` 216 B；同机优化前 280.4 MB / 240 B） |

剩余瓶颈：原始 HTML/定义/front matter/超大窗口回退全量重建、10 MB 解析阶段峰值、查找栏每次编辑的全文扫描、文件夹/图片同步 I/O、部分 `ListView` reset；P14 已完成分块行存储与块相对坐标（普通段落回车 10 MB p95 约 0.1 ms 已达标，`Row` 216 B，10 MB 工作集峰值约 267.9 MB，较同机优化前 280.4 MB 下降；全量布局构建约 373 ms，较优化前同机约 337 ms 增加约 11%，整文打开约 0.63 s <3 s）。P8/P14 基准命令：`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 structural_edit_ structural_container_edit_10mb structural_table_edit_10mb undo_block_edit_10mb local_enter_ edit_1mb_incremental_layout edit_10mb_incremental_layout rewrap_10mb`、`cargo test --release --test m7_performance -- --ignored --nocapture --test-threads=1 incremental_analysis`、`cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1`；数据为当前开发机（Windows 11 amd64，release）中位数/p95 记录口径；优化前同机数据为 P14 实现前同一工作树基线。

P15 非 UTF-8 只读显示的 UTF-8 快路径基准（Windows 11 amd64，release，10 MB 含中文/emoji 文本，5 次中位数，同机）：严格 `file_service::read` 约 9.81 ms，显示读取 `file_service::read_with_stamp` 约 9.62 ms；1 MB GBK 显示读取约 6.93 ms（包含检测、解码与元数据读取，不参与 UTF-8 编辑热路径）。测量方法为对同一临时 10 MB UTF-8 文件与重复 `fixtures/files/gbk.md` 生成的 1 MB GBK 文件各运行 5 次取中位数；UTF-8 路径仅增加有界 64 KiB 前缀的 NUL 模式扫描，未改变保存、行模型或内存结构。P16 手动显示编码切换只在用户显式操作时读取一次源文件并解码，不缓存原始字节或双份解码文本，也不改变 UTF-8 打开/编辑/保存热路径与内存结构。

P4 代码文件语法高亮只在显示层按需构建可见行 DTO 时调用声明式规则/跨行状态引擎，`WysiwygLayout::build_source` 不建立全文 token 或样式缓存，不改变行模型/编辑/保存热路径；跨行状态使用固定 8 帧有界状态栈（`SyntaxState` 136 B）与每 64 个源码行一个紧凑起始状态检查点，按可见 Source 行懒填充并在本地编辑行/路径/重载等变化时失效。Windows 11 amd64、release、约 10 MB Rust 代码夹具实测：Source 布局构建约 55.2 ms（98,415 行），视口可见 42 行顺序高亮 210 次样本中位数约 0.0122 ms、p95 约 0.0204 ms；98,415 行全部检查点状态理论上界约 209 KB（1539 × 136 B），不建立全文 token/样式缓存；同机复核 M9/P14 基线仍达标（10 MB Markdown 打开约 617 ms、工作集峰值约 268.6 MB，20k 行布局约 15.9 ms）。基准命令：`cargo test --release --test p4_syntax_highlighting -- --ignored --nocapture visible_row_highlight_cost_stays_bounded`。

P25 Wysiwyg 围栏代码块语法高亮复用 P4 的声明式规则、主题 token 与 64 行检查点，只在显示层按可见行 DTO 懒计算；`Row` 仅以 1 字节紧凑元数据记录围栏语言/首行/围栏分隔标记，`Row` 大小前后均为 216 B，不保存 token/分段，布局构建只对每个围栏块解析一次围栏行与内容字节范围而不扫描全文。Windows 11 amd64、release、同机复核 `visible_row_highlight_cost_stays_bounded`：已有基线布局构建 55.2 ms，本次 59.342 ms（+7.5%，低于 20% 回归阈值，含机器噪声）；可见行高亮中位数 0.0122 → 0.0124 ms、p95 0.0204 → 0.0196 ms，`SyntaxState` 仍 136 B、检查点上界约 209 KB；正确性与边界由 `core::wysiwyg::tests::fenced_code_rows_carry_language_and_content_start`、`ui_bridge::wysiwyg::tests::wysiwyg_fenced_code_blocks_highlight_content_by_fence_language`、`ui_bridge::wysiwyg::tests::wysiwyg_fenced_code_highlight_carries_multiline_state_and_resets_blocks` 与 `ui_bridge::wysiwyg::tests::wysiwyg_code_caret_spans_and_geometry_match_painted_syntax` 覆盖。

P26 Mermaid 流程图预览只在布局构建阶段扫描 `BlockSpan`，对顶层闭合 `mermaid` 围栏块按 64 KiB/300 节点/600 边上限做解析与分层布局，`Row` 字段未变（仍为 216 B），非 Mermaid 文档不新增每行开销；含已渲染流程图的文档编辑回退全量布局重建，普通文档保持增量路径。Windows 11 amd64、release、同机复核：`visible_row_highlight_cost_stays_bounded` 布局构建 55.2 → 57.117 ms（+3.5%，10 MB 98,415 行，低于 20% 回归阈值）；`edit_1mb_incremental_layout` 中位数/p95 0.003/0.003 ms 不变；`rewrap_1mb` 2.762/3.445 → 2.704/2.861 ms；`local_selection_replace_1mb` 0.011/0.016 → 0.008/0.013 ms；`source_1mb_build_and_incremental_edit` 构建 8.688 ms。基准命令：`cargo test --release --test p4_syntax_highlighting -- --ignored --nocapture visible_row_highlight_cost_stays_bounded`、`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 edit_1mb_supported_subset edit_1mb_incremental_layout rewrap_1mb local_selection_replace_1mb source_1mb_build_and_incremental_edit`；正确性与边界由 `core::diagram::tests`、`core::wysiwyg::diagram_layout_tests` 与 `ui_bridge::wysiwyg::diagram_row_tests` 覆盖。

P27 Mermaid 多图类型扩展复用 P26 的围栏扫描、分派、场景 DTO 与原生渲染管线，新增各图类型解析/布局模块，`Row` 字段未变（仍为 216 B），非 Mermaid 文档不新增每行开销；含已渲染 Mermaid 图表的文档编辑仍回退全量布局重建。Windows 11 amd64、release、同机复核：`visible_row_highlight_cost_stays_bounded` 布局构建 57.117 → 60.884 ms（+6.6%，10 MB 98,415 行，低于 20% 回归阈值）；`edit_1mb_incremental_layout` 中位数/p95 0.003/0.003 ms 不变；`rewrap_1mb` 2.704/2.861 → 2.712/3.226 ms；`local_selection_replace_1mb` 0.008/0.013 → 0.013/0.018 ms；`source_1mb_build_and_incremental_edit` 构建 8.688 → 6.264 ms。基准命令：`cargo test --release --test p4_syntax_highlighting -- --ignored --nocapture visible_row_highlight_cost_stays_bounded`、`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 edit_1mb_incremental_layout rewrap_1mb local_selection_replace_1mb source_1mb_build_and_incremental_edit`；正确性与边界由 `core::diagram::tests::supports_every_documented_multi_type_example`、`core::diagram::tests::malformed_multi_type_inputs_fall_back`、`core::wysiwyg::diagram_layout_tests::other_mermaid_diagram_types_collapse_into_cards`、`ui_bridge::wysiwyg::diagram_row_tests::non_flowchart_mermaid_diagrams_build_cards_with_labels` 与各图类型共用的 `core::diagram::tests` 资源上限测试覆盖。
围栏代码块起止围栏显隐只在布局构建阶段收集每个围栏块的源码行范围，并在光标焦点变化时按源码偏移解析起止围栏行；`Row` 字段与大小未变（仍为 216 B），非围栏代码块文档不新增围栏元数据，局部编辑按字节变化平移范围并在块重解析时拼接。Windows 11 amd64、release、同机复核 `visible_row_highlight_cost_stays_bounded`：布局构建 60.884 → 58.758 ms（-3.5%，10 MB 98,415 行，含机器噪声），可见行高亮中位数 0.0124 ms、p95 0.0195 ms 与基线一致；正确性与边界由 `core::wysiwyg::tests::fenced_code_fences_reveal_while_caret_is_inside_the_block`、`core::wysiwyg::tests::code_fence_rows_cover_empty_unclosed_and_container_blocks`、`core::wysiwyg::tests::fenced_code_block_ranges_follow_local_edits`、`ui_bridge::wysiwyg::tests::rendered_code_fences_show_while_caret_is_inside_the_block` 与 `ui_bridge::wysiwyg::tests::rendered_code_fences_cover_containers_empty_and_unclosed_blocks` 覆盖。

P28 当前标签 OS 文件监视不改变 Markdown 解析、布局、编辑、滚动或内存结构：只增加每标签 16 B 的基线指纹/冲突字段（`size_of::<EditorController>()` 600 → 616 B）、打开/重载/保存时一次 `xxh3` 内容指纹（10 MB 约 0.5–1 ms）与状态刷新时一次无分配路径比较；文件事件后的内容级复核读取一次当前文件（10 MB 约 11 ms，防抖后仅在外部事件或自身保存事件到来时触发）。同机 Windows 11 amd64、release 临时探针对照（同一 10 MB Markdown 夹具，多次中位数）：`EditorController::open_path` 16.4–16.9 → 18.3–19.8 ms，`reload_from_disk` 10.6–10.7 → 11.0–11.8 ms，`save` 7.6–8.0 → 8.0–8.2 ms（原子写与 sync 波动主导）；整体 10 MB Markdown 打开（含解析与布局约 0.63 s）新增 <0.5%，内存工作集无内容副本；OS watcher 空闲 3 s 进程 CPU 约 0 ms、工作集约 +0.25 MB。复测命令：`cargo test --release --test p28_external_file_watch controller_open_reload_save_and_event_recheck_cost -- --ignored --nocapture`。

P29 文件夹内搜索不建立持久化索引、文件内容缓存或后台轮询：目录遍历、规范路径去重与逐行字面匹配在单个后台线程顺序执行，读取每个文件（默认上限 10 MB）并逐文件释放缓冲，UTF-8 与可识别遗留编码共用打开文档的解码路径，结果上限由 `search.max_results` 控制（50–5000，默认 1000）并按上限有界增量推送，取消在目录项与行边界检查；UI 侧每 16 ms 合并批次并按代数号丢弃过期结果。搜索启动时脏标签通过 `Document::text_snapshot()` 共享引用计数文本，不再在 UI 线程复制整份文档：9.72 MB 文本 1000 次旧 `to_owned()` 复制共 1364.250 ms，改为 Arc 快照共 0.006 ms，且按下标/绘制路径无行为变化；仅当编辑发生时对仍被搜索任务持有的快照做一次写时复制。UI 模型每帧最多追加 256 行结果，剩余行留在待提交队列由下一帧继续，避免一次向 `VecModel` 追加近 2000 行造成帧卡顿；无待提交行且任务结束后不再调度 16 ms 定时器。`Document` 改用 `Arc<String>` 后复核热路径：Windows 11 amd64、release、同机 `open_10mb_release` 总耗时 696–708 ms（既有记录约 617–630 ms，仍在 20% 回归阈值内，含机器波动）、工作集峰值 291.5–291.8 MB（既有记录约 268.6 MB，+8.7%）；`edit_10mb_incremental_layout` 中位数 0.012 ms、p95 0.063 ms；10.49 MB 文件夹搜索夹具最近一轮中位数 15.835 ms、p95 18.336 ms。复测命令：`cargo test --release --test folder_search_performance -- --ignored --nocapture`、`cargo test --release --test m9_performance open_10mb_release -- --ignored --nocapture --test-threads=1`、`cargo test --release --test wysiwyg_performance edit_10mb_incremental_layout -- --ignored --nocapture --test-threads=1`；正确性由 `core::search::tests`、`core::document::tests`、`app::folder_search::tests` 与 `ui_bridge::folder_search::tests` 覆盖。

P24 选区标记显隐只在可编辑 Wysiwyg 显示层按选区相交范围计算，布局只重排可见标记变化的行并通过增量行通知更新，不改变文档/历史/保存热路径；Windows 11 amd64、release、同机 1 MB 基准：`edit_1mb_incremental_layout` 中位数 0.003 ms / p95 0.003 ms，`local_selection_replace_1mb` 0.011 / 0.016 ms，`rewrap_1mb` 中位数 2.762 ms / p95 3.445 ms（7.2 基线 p95 3.12 ms，+10.4%，未超过 20% 回归阈值）。基准命令：`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 edit_1mb_incremental_layout rewrap_1mb local_selection_replace_1mb`。

P24 长行选区几何修复（Windows 11 amd64，release，同机）：2.3 MB 单行软换行约 20,061 可视行，选区几何全行分段单次 1.810 ms，连续 64 个可视行单行查询 0.263 ms；旧实现在约 20,250 可视行的近似同规模夹具上约 37.6 s，已消除平方级退化。基准命令：`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1 selection_geometry_on_long_wrapped_row_stays_bounded`；正确性由 `core::wysiwyg::tests::single_line_selection_segment_matches_full_row_segments` 覆盖。

P24 行 DTO 文本内存修复：`RichRow.text` 由整行源文本改为当前可视行源码切片。对 2.3 MB 单行、约 20,250 可视行的段落，旧实现每个可视行物化时分配 `len + 1 = 2,306,973` 字节（视口几十行约数十至上百 MB，全部可视行理论上界约 46.7 GB），新实现每行仅分配该可视行切片（平均约百字节，视口几十行数 KB，全部可视行合计约 2.3 MB）；修复全选复制后新建文档粘贴的内存耗尽卡死与异常退出。验收命令：`cargo test --bin chainnote ui_bridge::wysiwyg::tests::wrapped_row_dto_text_is_bounded_to_the_visual_line`。

## 8. 回归策略

- 每个路标结束时，运行之前所有路标的自动化测试；
- 回归由自动化测试覆盖；提交前必须执行通用质量门禁；
- 修复 bug 时先加失败测试，再修复；
- Markdown 渲染模型变更必须更新快照并在 PR 中展示差异；
- 性能回归超过 20% 必须解释原因。

## 9. 安全与隐私检查

- 预览不得执行脚本、加载远程图片或自动打开链接；
- 外部链接必须用户确认，且只允许 `http`/`https`/`mailto`；
- 恢复文件只写入应用数据目录，退出/恢复后清理；
- 日志不得记录文档正文、完整路径（可记录文件名或哈希）；
- 发布包不包含测试夹具、调试符号或开发密钥。
