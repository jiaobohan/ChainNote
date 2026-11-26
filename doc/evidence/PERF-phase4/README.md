# 性能第四阶段证据（Wysiwyg 换行全量重建）

> 日期：2026-11-26
> 平台：Debian GNU/Linux 13 (trixie) x86_64（KDE Wayland）
> 机器：AMD Ryzen 7 7840HS，12 GB RAM
> 工具链：rustc/cargo 1.99.1，release
> 范围：W2-AC7 的 1 MB 换行全量重建、rewrap 与 10 MB 打开时间
> 关联：W2（软换行）、M9（10 MB 时间/内存目标）

## 1. 本轮改动

1. **换行 token 流水线**：`core::wysiwyg` 的换行扫描不再对所有文本先做
   Unicode grapheme 分段。ASCII 按字节生成 `WrapToken`，CJK/假名/预组合
   Hangul 按字符生成；仅在 emoji、组合字符等可能形成多 code point grapheme
   的文本上回退到 `grapheme_indices`。断点规则与原来一致。
2. **跳过不必要的 wrap mask/扫描**：行宽已经足够时不再构造 wrap mask、也不再
   扫描换行点。
3. **`style_line` 分段**：按 parser run 与 marker gap 分段生成样式，移除逐字符
   循环；marker/链接/表格单元格等覆盖范围仍按原逻辑合并。
4. **基准样本数**：1 MB 全量重建从 16 个样本改为 100 个，避免 p95 落在冷启动
   的最后一次样本上。
5. **差异测试**：新增 `style_line_matches_the_per_character_reference` 与
   `wrap_ranges_match_the_grapheme_reference`，用测试内保留的逐字符/逐 grapheme
   参考实现交叉验证新流水线。

## 2. 自动化门禁

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

结果：全部通过，末行 `All quality gates passed.`。完整输出见
[`quality-gate.txt`](quality-gate.txt)。

## 3. 性能数据（release）

完整输出见 [`wysiwyg-performance.txt`](wysiwyg-performance.txt)、
[`m9-performance.txt`](m9-performance.txt) 与 [`memprobe.txt`](memprobe.txt)。

| 场景 | 2026-11-15（Windows） | 2026-11-26（Debian 13） | 目标 |
| --- | ---: | ---: | ---: |
| 1 MB `parse + layout` | 50.5 ms | 35.2 ms | — |
| 1 MB 全量重建 p95（无换行） | 47.3 ms | **36.96 ms** | < 50 ms |
| 1 MB 全量重建 p95（360 px 换行） | 66.7 ms | **43.10 ms** | < 50 ms |
| 1 MB rewrap p95（420↔380 px） | 16.9 ms | **4.30 ms** | < 50 ms |
| 10 MB 打开（读 + parse + layout） | 625 ms | **643.6 ms** | < 3 s |
| 10 MB rewrap p95 | 63.6 ms | **7.01 ms** | — |
| 20k 行布局 | — | **16.8 ms** | — |
| 10 MB 工作集峰值 | 250.3 MB | 未重新测量（沿用左侧证据） | ≤ 300 MB |

> W2-AC7 的 10 MB 工作集目标使用 2026-11-15 Windows 证据；本轮只改变换行扫描，
> 未改变行模型/解析模型的内存结构。当前 Linux 平台的 GUI 工作集验收仍归入 M9
> 三平台发布收尾（暂缓），不能用 headless 测试进程的 allocator RSS 代替工作集。
> `memprobe.txt` 记录的是 allocator live/peak，仅用于分析布局结构；W2-AC7 的
> ≤300 MB 目标按工作集口径，不采用该文件中的 allocator 峰值。
>
> 基准必须串行运行。并行执行 `wysiwyg_performance` 时，1 MB 全量重建与 10 MB
> 基准争用 CPU，p95 可退化到 105–122 ms 并触发守卫；本文数据均使用
> `--test-threads=1`。

## 4. 复现

```bash
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance open_10mb_release -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance twenty_thousand_lines_release -- --ignored --nocapture --test-threads=1
cargo run --release --example m9_memprobe
```

## 5. 相关位置

- `src/core/wysiwyg.rs`：`WrapToken`、`wrap_tokens`、`style_line`、
  `is_simple_wrap_char`、逐字符/逐 grapheme 参考实现差异测试；
- `tests/wysiwyg_performance.rs`：1 MB 重建/rewrap 基准的 100 样本；
- W2 验收与历史证据：[`doc/evidence/W2/README.md`](../W2/README.md)；
- 路标状态：[`doc/roadmap.md`](../../roadmap.md)、
  [`doc/milestones/W2-wysiwyg-word-wrap.md`](../../milestones/W2-wysiwyg-word-wrap.md)。
