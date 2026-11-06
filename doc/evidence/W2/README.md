# W2 证据（Wysiwyg 软换行）

> 日期：2026-11-06
> 平台：Windows 11 专业版 10.0.26100 x64
> 机器：AMD Ryzen 5 7500F（6C/12T），32 GB RAM
> 工具链：rustc/cargo 1.99.1
> 关联：ADR-0007、`milestones/W2-wysiwyg-word-wrap.md`

## 1. 结果

| 项目 | 结果 |
| --- | --- |
| 换行模型 | 每个源行保存 `visual_lines`；Slint `ListView` 按可视行实例化，源行通过 `visual_start` 映射 |
| 换行规则 | 单词边界（空白后、CJK/宽字符前）；超宽单词按字素断开；代码块按字素换行 |
| 标记稳定性 | 换行按含 Markdown 标记的原始列宽计算，光标显隐标记不改变换行点 |
| 光标/选区 | 按可视行命中、选择、拖选（按 y 映射到指针下的可视行）、双击选词；上下方向键跨可视行，Home/End 保持逻辑行 |
| IME | 隐藏输入按可视行文本与行内偏移同步；预编辑框画在光标所在可视行 |
| 宽度变化 | 100 ms 防抖 `rewrap`，不重新解析 Markdown；保存视口顶部源偏移锚点并在模型重置后恢复，光标不在视口内也不会跳回顶部 |
| 开关 | `editor.word_wrap` 同时控制 Source 与 Wysiwyg；关闭时恢复 W1 单行 + 横向滚动 |
| 自动化 | `scripts/check.ps1` 通过；`m9_reliability` 新增 wrapped proptest；bridge 可视行模型测试 |

## 2. 验收对照

| AC | 结果 | 证据 |
| --- | --- | --- |
| W2-AC1 | 通过（Windows） | `wrap-on-800.png`、`wrap-on-1216.png`、`word-wrap-before.png`：段落/标题/列表/引用/代码按宽度换行、无横向滚动 |
| W2-AC2 | 部分通过（Windows；真实 IME 待复核） | `word-wrap-after-click.png`（续行点击）、`preedit-wrapped-line.png`（IME 预编辑在续行）、`selection-visual-lines.png`（Shift+Down 跨可视行选择）、`drag-selection-visual-lines.png`（鼠标跨 4 条可视行拖选，Sel 396）；`wrapped_caret_and_hit_test_round_trip`、`selection_geometry_is_split_per_visual_line`、`drag_offsets_cross_visual_lines_in_both_directions`；IME 证据为 `CHAINNOTE_WYSIWYG_PREEDIT` 探针，未替代真实微软拼音 |
| W2-AC3 | 通过（Windows） | `up_and_down_cross_visual_lines_and_home_end_stay_logical`；手工方向键/Home/End |
| W2-AC4 | 通过 | `wrap_boundaries_are_stable_when_markers_are_revealed`；`word-wrap-before/after-click.png` 换行点不变 |
| W2-AC5 | 部分通过（Windows） | `wrap-off-1216.png`（关闭后单行 + 横向滚动）；`rewrap_updates_geometry_without_reparsing_and_is_reversible`；设置持久化；设置对话框即时切换未单独截图 |
| W2-AC6 | 通过（Windows） | 800×600 窗口与大纲宽度变化后防抖 rewrap；`scroll-anchor-before/after-outline.png`：鼠标滚轮/会话滚动到 section 21，光标在 Ln1 时打开大纲仍停留在 section 20/21；无 panic |
| W2-AC7 | 通过（Windows 开发机，release） | `performance.txt`：1 MB 换行编辑 p95 43.6 ms（600 px 视口），1 MB rewrap p95 11.4 ms，10 MB 打开 540 ms / 峰值 268.2 MB，20k 行 15.0 ms |
| W2-AC8 | 通过 | `tests/m9_reliability.rs::wrapped_layout_keeps_visual_lines_and_carets_valid`（48 cases）+ core 单元测试 |
| W2-AC9 | 通过（Windows） | `scale-150.png`、`scale-200.png`、`wrap-on-800.png`：800×600 与 150%/200% 下换行可读 |
| W2-AC10 | 通过 | README/README.en/CHANGELOG/M9/roadmap 与 ADR-0007 已更新 |
| W2-AC11 | 通过 | `content_y_anchor_maps_to_visual_lines_and_survives_rewrap`；`scroll-anchor-before/after-outline.png`；代际 generation 取消过期恢复 |

## 3. 自动化命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance open_10mb_release -- --ignored --nocapture --test-threads=1
cargo test --release --test m9_performance twenty_thousand_lines_release -- --ignored --nocapture --test-threads=1
```

结果：`quality-gate.txt` 末行 `All quality gates passed.`；性能输出见 `performance.txt`。

新增/更新测试：

- `core::wysiwyg`：软换行覆盖/单词边界/CJK/代码、光标与命中往返、跨可视行上下移动、
  逐行选区、拖选 y 映射、标记显隐稳定性、rewrap 可逆、可视索引映射、
  内容 y → 可视行 → rewrap 锚点往返；
- `ui_bridge::wysiwyg`：可视行模型按需构建、续行无 bullet、续行 IME 前缀/后缀；
- `tests/m9_reliability.rs`：任意 Unicode + 宽度下可视行范围/光标位置合法。

## 4. 性能（release，Windows 11）

| 场景 | 结果 | 目标 |
| --- | --- | --- |
| 1 MB 解析 + 布局（无换行） | 39.4 ms | — |
| 1 MB 解析 + 布局（无换行） | 43.4 ms | — |
| 1 MB 编辑重建 p95（无换行） | 41.3 ms | < 50 ms（M9） |
| 1 MB 编辑重建 p95（600 px 换行） | 43.6 ms | < 50 ms（W2） |
| 1 MB rewrap p95（420↔380 px 压力） | 11.4 ms | < 50 ms（W2） |
| 10 MB 打开（含换行布局） | 540.4 ms（读 15.5 / 解析 212.5 / 布局 312.4） | < 3 s |
| 10 MB 工作集峰值 | 268.2 MB | ≤ 300 MB |
| 20k 行布局（换行） | 15.0 ms；工作集 23.9 MB | ≤ 200 MB |

> 10 MB 与 20k 行基准已改为走生产路径的 `build_*_with_font_wrap`。
> 1 MB 换行编辑使用 600 px 视口（800×600 窗口去掉大纲/边距后的近似宽度）；
> rewrap 使用 420↔380 px 的更窄压力视口。

## 5. 手工验收与截图

| 文件 | 内容 |
| --- | --- |
| `wrap-on-1216.png` | 1216×839 默认开启：长段落按宽度换行 |
| `wrap-on-800.png` | 800×600：长段落换行、无横向滚动 |
| `word-wrap-before.png` | 800×600 固定夹具：标题（4 行）、列表续行、引用续行、代码块换行 |
| `word-wrap-after-click.png` | 点击标题续行后仍保持换行点；光标附近标记显示 |
| `preedit-wrapped-line.png` | 点击续行后 IME 预编辑框出现在该可视行（`CHAINNOTE_WYSIWYG_PREEDIT` 探针） |
| `selection-visual-lines.png` | 点击后 Shift+Down 跨可视行选择，选区逐行绘制 |
| `drag-selection-visual-lines.png` | 从可视行 0 拖到可视行 4：选区逐行绘制，状态栏 `Sel 396` 与剪贴板一致 |
| `scroll-anchor-before.png` | 会话恢复到 `scroll-anchor.md` 的 section 21/22，光标在 Ln1（视口外） |
| `scroll-anchor-after-outline.png` | 打开大纲（编辑区变窄、重新换行）后仍停留在 section 20/21，未跳回顶部 |
| `wrap-off-1216.png` | `word_wrap: false`：恢复单行 + 横向滚动 |
| `settings-word-wrap.png` | 设置界面自动换行开关及新提示文案 |
| `scale-150.png` / `scale-200.png` | 800×600 下 150%/200% 缩放换行 |

复现：

1. 用临时 `APPDATA`/`LOCALAPPDATA` 隔离配置；
2. 默认 `word_wrap: true` 启动 `target/release/chainnote.exe`；
3. 打开 `fixtures/files/long-line.md` 或 `fixtures/markdown/word-wrap.md`；
4. 在换行处点击/拖选，`Ctrl+,` 切换自动换行后重新应用；
5. 截图使用 `spikes/capture-window.ps1` / `spikes/click-window.ps1`（`SetCursorPos` +
   `mouse_event`；多步操作使用临时 PowerShell 包装脚本）。

滚动锚点复现：

1. 用临时 `session.json` 打开 `fixtures/markdown/scroll-anchor.md`，`cursor: 0`、
   `wysiwyg_scroll: -3000`、`outline_visible: false`；
2. 不传命令行参数启动，让会话恢复滚动位置（截图 `scroll-anchor-before.png`）；
3. 点击工具栏 **Outline** 使编辑区变窄并触发 rewrap；
4. 视口应仍停留在 section 20/21 附近，而不是跳回光标所在的 Ln1/顶部
   （截图 `scroll-anchor-after-outline.png`）。

## 6. 已知限制

- 换行按等宽字体的字符格宽计算；CJK 回退字形和非等宽字体的实际宽度仍为近似
  （沿用 W1/M9 的既有校准限制）。
- 窗口/大纲宽度变化后的 rewrap 会重置 `ListView` 模型；当前通过视口顶部源偏移 + 行内像素偏移
  恢复位置。极端情况下（文档在 rewrap 前刚被编辑、或光标行高度变化很大）可能出现
  一行以内的像素级偏差，但不会跳回顶部。
- 为保持光标显隐标记时不重排，换行按含标记的原始列宽计算；含隐藏标记的可视行
  可能在行尾少用标记占用的列宽（表现为留白），行内不会出现空洞。
- 表格/图片/分隔线占位保持单行；代码块按字素换行。
- macOS/Linux 的字体度量、IME 与 150%/200% 缩放仍未在本轮验证；三平台验收仍属
  M9 发布收尾项。
