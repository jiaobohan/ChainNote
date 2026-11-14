# 性能第三阶段证据（内存、恢复、查找缓存、rewrap、图片缓存）

> 日期：2026-11-15
> 平台：Windows 11 x64 10.0.26100
> 机器：AMD Ryzen 5 7500F（6C/12T），32 GB RAM
> 工具链：rustc/cargo 1.99.1，release
> 范围：`doc/performance-bottlenecks.md` 第三阶段的 P0/P1 内存与外围路径
> 关联：M9（≤300 MB 目标）、W2（rewrap）、P7（图片缓存）

## 1. 本轮改动

1. **行模型内存**
   - `Row.table` 改为 `Option<Box<TableRowInfo>>`：非表格行不再为 40 字节表格
     元数据付费；
   - `Row.visual_lines` 改为 `VisualLines::One`/`Many`：单可视行行内联，去掉
     每行一次堆分配；`Row` 从 256 B 降到 224 B；
   - 图片缓存（见第 4 项）同步调整。
2. **按块消费 MarkdownDoc**
   - 内联 run 归属到叶子 `BlockSpan`，block 结束后立即释放；
   - `build_owned_with_font_wrap` 用 `layout_parts_owned` 逐块消费
     `MarkdownDoc`，不再在构建全部 block/run span 时同时持有完整解析模型。
   这是 10 MB 工作集峰值从 ~310 MB 降到 ~250 MB 的关键。
3. **恢复快照**
   - 同一 tab 的 revision 未变化时不再每 5 s 重写同一份 JSON；
   - 快照构造仍在 UI 线程（文本 clone 不可避免），JSON 序列化 + 原子写移到
     `chainnote-recovery` worker；删除/清理前 flush，避免 worker 重建已删除快照；
   - worker 结果由恢复定时器回收，失败的下一次 tick 重试。
4. **图片缓存**
   - 缓存预算从“编码字节 32 MB”改为“解码 RGBA 128 MB”，避免多个 32 MP
     图片把缓存推到接近 1 GB；仍然最多 8 项、单图 32 MP 上限。
5. **查找**
   - `SearchSession` 缓存当前 query/选项的编译后正则；查找栏打开时每次编辑
     `refresh` 不再重新编译正则。
6. **rewrap**
   - 新增 10 MB rewrap 基准；实测 62–64 ms，低于此前 150–250 ms 的估算，
     本阶段不再做额外 rewrap 优化。

## 2. 自动化门禁

```bash
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

结果：`All quality gates passed.`（fmt / clippy `-D warnings` /
`cargo test --all-targets` / `cargo build --release` / release `large_file`）。
摘要见 [`quality-gate.txt`](quality-gate.txt)。

新增/更新测试与基准：

- `tests/wysiwyg_performance.rs`：新增 `rewrap_10mb`；
- `core::search` 测试继续覆盖查询/刷新/替换行为（正则在 session 内复用）；
- 恢复既有 `m8_recovery` 测试覆盖 `save_for_tab_in`/快照构造；
- 全量 `cargo test --all-targets` 通过。

> 恢复 worker 的真实窗口/崩溃时序未做 GUI 手工演练；clean close 会先 flush
> 再清理快照。首次 dirty 快照在 worker 完成前若进程被强杀，可能丢失最后一份
> 快照（与异步写入的取舍，见已知问题）。

## 3. 性能数据（release）

完整输出见 [`performance.txt`](performance.txt)、
[`m9-performance.txt`](m9-performance.txt)、
[`wysiwyg-performance.txt`](wysiwyg-performance.txt)、
[`memprobe.txt`](memprobe.txt)。

| 场景 | 第二阶段 | 第三阶段 |
| --- | ---: | ---: |
| 10 MB 工作集峰值 | 309.9–318.7 MB | **250.3 MB**（M9 ≤300 MB 达标） |
| 10 MB 核心打开（读+parse+layout） | 680–718 ms | **625 ms** |
| 10 MB 布局 live | 214.7 MB | **188.6 MB** |
| 10 MB 布局 allocator 峰值 | 310–314 MB | **233.3 MB** |
| `Row` 结构 | 256 B | **224 B** |
| 1 MB 全量重建 p95 | 50.2 ms | **47.3 ms** |
| 1 MB 换行全量重建 p95 | 64.3 ms | **66.7 ms** |
| 1 MB / 10 MB 普通输入增量 p95 | 0.13 / 2.9 ms | 0.13 / 2.9 ms |
| 1 MB / 10 MB 表格单元格 p95 | 0.04 / 0.08 ms | 0.05 / 0.12 ms |
| 1 MB / 10 MB 普通段落回车 p95 | 2.4 / 26 ms | 2.3 / 23.7 ms |
| 1 MB rewrap p95 | 13.9 ms | 16.9 ms |
| 10 MB rewrap p95 | 未实测（估 150–250 ms） | **63.6 ms** |
| Source 1 MB 构建 | 11.3 ms | **8.8 ms** |

> m9 基准单独运行；与 `scripts/check.ps1` 并行会因 CPU 争用抬高全量/换行基准。
> 10 MB 内存是测试进程工作集峰值；真实 GUI 进程的空载基线更高，需在
> Windows GUI 验收时复核。

## 4. 已知问题

- **10 MB 解析阶段峰值未变**：parse live 223.6 MB、工作集 243 MB；本阶段通过
  提前释放解析模型降低了布局阶段峰值。进一步降低需缩小
  `MarkdownDoc`/`Block`/`StyledRun` 或流式解析。
- **局部编辑后的 meta** 仍是 200 ms 防抖后的完整 parse + analyze
  （1 MB 约 40–49 ms，10 MB 约 345 ms），未在本阶段改为增量。
- **恢复异步**：快照文本 clone（10 MB 约数 ms）仍在 UI 线程；首次快照若在
  worker 写完前强杀进程，可能丢失最后一份快照。clean close 前会 flush。
  仅按 revision 去重，因此只移动光标不会更新恢复光标位置。
- **图片解码仍在 UI 线程**：本阶段只修正缓存预算；滚动到超大图片时仍可能
  阻塞首帧，异步解码留给后续。
- **文件夹扫描仍在 UI 线程**：大目录打开/刷新可能冻结，异步化留给后续。
- **GUI 手工冒烟未执行**：内存/恢复/查找/图片路径需在 Windows GUI 与对应
  路标验收时复核。
- W2-AC7 的 50 ms 全量重建目标仍临界：无换行 p95 47.3 ms，换行 p95 66.7 ms；
  W2 保持“待验收”。

## 5. 复现

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release

cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1
cargo run --release --example m9_memprobe
```

## 6. 相关位置

- `src/core/wysiwyg.rs`：`VisualLines`、boxed `Row.table`、`block_inline_runs`、
  `layout_parts_owned`、block-local run 释放；
- `src/app/recovery.rs`：`snapshot_for_tab`、`save_snapshot_in`；
- `src/ui_bridge/mod.rs`：`RecoveryJob`、worker、结果回收、flush；
- `src/core/search.rs`：`SearchSession` 正则缓存；
- `src/ui_bridge/wysiwyg.rs`：图片解码字节预算；
- `tests/wysiwyg_performance.rs`：`rewrap_10mb`。
