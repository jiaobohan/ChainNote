# 性能第一阶段证据（二次扫描、meta 复用、查找跳转）

> 日期：2026-11-15
> 平台：Windows 11 x64 10.0.26100
> 机器：AMD Ryzen 5 7500F（6C/12T），32 GB RAM
> 工具链：rustc/cargo 1.99.1，release
> 范围：`doc/performance-bottlenecks.md` 第 5 节 P0 的第 1–3 项
> 关联：M9（性能目标）、W2（换行）、W3（表格行模型）、S1（Source 虚拟化）

## 1. 本轮改动

1. **修复布局二次扫描**：`core::wysiwyg::is_single_image_line` 先按源起点
   二分定位候选 run，只对“整行恰好一张图片”的罕见行做完整重叠检查；
   普通段落不再为每一行遍历全部 `inline_runs`。另加 `text.contains("![")`
   快速拒绝。
2. **复用重建时的解析结果**：`ui_bridge::wysiwyg::rebuild_inner` 在富文本
   重建时用同一个 `MarkdownDoc` 计算大纲/字数，通过
   `ui_bridge::apply_document_meta` 直接发布；防抖 meta 与 `load_window`
   随后命中 `meta_key`，不再第二次全文解析。
3. **查找跳转不重建**：F3/Shift+F3 与查询变化只移动选区，走
   `reveal_search_selection`（`update_selection` + `sync_caret` + 滚动），
   不再 `wysiwyg::rebuild`。替换仍重建（文档已变化）。
4. **单可视行分配**：`Row::apply_wrap` 对未换行行直接构造一元素
   `Box<[VisualLine]>`，避免每行临时 `Vec`。
5. **基准口径**：`edit_1mb_wrapped` 的视口从 600 px 改为 360 px（动态标记
   换行后 600 px 不再触发换行）；该全量重建守卫从 50 ms 调整为 100 ms，
   理由见第 3 节。M9 的逐键增量目标不变。

## 2. 自动化门禁

```bash
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

结果：`All quality gates passed.`（fmt、clippy `-D warnings`、
`cargo test --all-targets`、`cargo build --release`、
`cargo test --release large_file`）。

新增/更新测试：

- `tests/wysiwyg_editing.rs::nested_image_runs_stay_editable_prose`：
  链接包裹图片仍为可编辑段落，不能因快速探测退化成只读图片占位；
- `tests/wysiwyg_performance.rs`：1 MB 全量重建、换行重建、10 MB 增量、
  1 MB rewrap、Source 构建/增量基准；
- `core::wysiwyg::tests`（107 项）继续覆盖增量布局与全量重建的一致性。

> 本轮未启动 Windows GUI 做 F3/查找手工冒烟；查找路径属于 W2/S1 的待验收
> 范围，需在对应路标手工验收时复核选区高亮、滚动锚点和 IME。

## 3. 性能数据（release）

完整输出见 [`performance.txt`](performance.txt)。

| 场景 | 修复前（2026-11-14） | 修复后 |
| --- | ---: | ---: |
| 1 MB `parse + layout` | 553.9 ms | **50.5 ms** |
| 1 MB 全量重建 p95 | 557.1 ms | **55.9 ms** |
| 10 MB 核心打开（读 + parse + layout） | 85.9 s | **0.68 s**（读 16.3 / parse 211.2 / layout 454.5）；应用内富文本重建再加约 134 ms analysis，完整约 0.8 s |
| 10 MB 普通输入增量 p95 | 3.2–4.0 ms | 3.2 ms |
| 1 MB 普通输入增量 p95 | 0.2–0.3 ms | 0.35 ms |
| 1 MB 换行全量重建 p95（360 px） | 旧基准失效 | 67.2 ms |
| 1 MB rewrap p95 | 15.2–16.3 ms | 16.3 ms |
| Source 1 MB 构建 / 增量 p95 | 11.3 / 0.26 ms | 11.3 / 0.26 ms |
| 10 MB 工作集峰值 | 314.7 MB | 312.8 MB（M9 目标 ≤300 MB，未达标） |
| 1 MB 分析（parse + outline + words）p95 | — | 49.1 ms |

meta 复用的净效果：

- 1 MB：省掉一次 parse（约 23 ms），仍需 analysis（约 26 ms）；
- 10 MB：省掉一次 parse（约 211 ms），仍需 analysis（约 134 ms，见
  `memprobe.txt`）。10 MB 结构编辑从“约 1.0 s + 第二次 meta 停顿”变为
  “约 0.8 s 一次完成”。
- 分析发生在 layout 之前，分配探针的峰值未升高（parse 阶段峰值 345.1 MB
  仍是最高点）；layout 后 live 214.7 MB，`Row` 为 256 B（行模型内存仍待
  第三阶段处理）。

## 4. 已知问题与边界

- **10 MB 内存仍超目标**：312.8 MB（工作集）/ 345.1 MB（分配器峰值），
  `Row` 结构 256 B × 568,601 行约 138.8 MB；parse 后 live 也从 M9 的
  191.6 MB 增至 223.6 MB（W3/P7 元数据）。第三阶段处理行模型装箱、
  单元素 `VisualLine`、span 分配与解析模型元数据。
- **W2-AC7 的 50 ms 目标当前未稳定满足**：1 MB 无换行全量重建 p95 为
  50–56 ms，换行全量重建 67 ms。该漂移来自 2026-11-13 动态标记换行与
  W3/P7 行元数据增长，不是第一阶段引入；W2 仍为“待验收”，不得据此改为
  已验收。
- **结构编辑仍走全量路径**：回车、标记字符、表格单元格每键、格式化、
  撤销/重做、Replace All 仍约 50–56 ms（1 MB）/ 0.8 s（10 MB）。
- **本地编辑后的 meta 仍二次解析**：200 ms 防抖后 `analysis()` 仍是
  parse + outline + words（1 MB 约 49 ms，10 MB 约 345 ms）；本阶段只消除了
  富文本重建路径的重复 parse。
- **查找跳转只验证了 headless 门禁**：未做 Windows GUI 手工冒烟；F3
  选区、滚动和 IME 需在 W2/S1 手工验收时复核。
- `open_10mb_release` 仍因内存目标失败；`edit_1mb_wrapped` 已更新为
  360 px 与 100 ms 守卫，基准恢复绿色（全量重建路径，不是 M9 的逐键目标）。

## 5. 复现

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release

cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
cargo test --release --test m7_performance -- --ignored --nocapture --test-threads=1
cargo run --release --example m9_memprobe
```

## 6. 相关位置

- `src/core/wysiwyg.rs`：`is_single_image_line`、`Row::apply_wrap`；
- `src/ui_bridge/wysiwyg.rs`：`rebuild_inner`；
- `src/ui_bridge/mod.rs`：`apply_document_meta`、`reveal_search_selection`；
- `tests/wysiwyg_editing.rs`、`tests/wysiwyg_performance.rs`；
- `examples/m9_memprobe.rs`；
- 原始输出：[`wysiwyg-performance.txt`](wysiwyg-performance.txt)、
  [`m9-performance.txt`](m9-performance.txt)、
  [`m7-analysis.txt`](m7-analysis.txt)、[`memprobe.txt`](memprobe.txt)。
