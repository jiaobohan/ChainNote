# M4 证据：编辑命令层（撤销/重做与查找替换）

- 状态：**已完成（2026-11-02）**：项目所有者完成最终人工复核（M4-AC10/AC11），
  Windows UI 冒烟与控制器/核心测试均通过
- 实现日期：2026-11-02
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1，`regex 1.13.1`
- 质量门禁：`scripts/check.ps1` 全部通过，见 [`quality-gate.txt`](quality-gate.txt)
- 自动化测试：lib 55 + editing_commands 26 + editor_controller 20 + file_service 24 +
  large_file 1 = **126 passed**；`search_performance` 1 个 ignored 基准单独运行

## 1. 产物索引

| 产物 | 说明 |
| --- | --- |
| [`find-bar.png`](find-bar.png) | `Primary+F` 查找栏：查询 `line`、`1/2` 计数、当前匹配选中 |
| [`search-selection-prefill.png`](search-selection-prefill.png) | 先选中 `first` 再按 `Primary+F`，查询框自动填入选区并定位到 `1/1` |
| [`prefill-match-highlight.png`](prefill-match-highlight.png) | 预填 `line`（1/2）后编辑器立即高亮当前匹配，无需再按 Enter |
| [`replace-bar.png`](replace-bar.png) | `Primary+H` 替换栏：查询框、替换框、替换/全部替换 |
| [`replace-current.png`](replace-current.png) | 替换当前 `line→LINE`，自动跳到下一个匹配，Undo 可用、脏标记出现 |
| [`undo-after-replace.png`](undo-after-replace.png) | 关闭查找栏后 `Primary+Z` 一次撤销替换，Redo 可用 |
| [`replace-all.png`](replace-all.png) | 全部替换两处 `line→X`，计数 `0/0`，单事务可撤销 |
| [`replace-all-undo.png`](replace-all-undo.png) | 全部替换后 `Primary+Z` 一次恢复两处，选中原第一个匹配 |
| [`f3-next.png`](f3-next.png) | F3 从 `1/2` 前进到 `2/2` 并滚动到第二个匹配 |
| [`clear-search-selection.png`](clear-search-selection.png) | 清空查找内容后 `0/0`、编辑器不再残留匹配选区（Sel 0） |
| [`toggle-no-match-selection.png`](toggle-no-match-selection.png) | 切换 Aa 到无匹配后 `0/0`、残留选区折叠（Sel 0） |
| [`typing-merge-undo.png`](typing-merge-undo.png) | 输入 `abc` 后 `Primary+Z` 一次清空整个连续输入 |
| [`typing-merge-redo.png`](typing-merge-redo.png) | `Primary+Y` 恢复 `abc`，光标 `Ln 1, Col 4` |
| [`search-1mb.png`](search-1mb.png) | 1 MB / 29,740 行文档查找 `needle`：`1/29739`，窗口化提示正常 |
| [`replace-bar-800x600.png`](replace-bar-800x600.png) | 800×600 最小窗口下查找/替换栏完整可用 |
| [`replace-bar-150pct.png`](replace-bar-150pct.png) | `SLINT_SCALE_FACTOR=1.5`（1200×900）布局 |
| [`search-performance.txt`](search-performance.txt) | release 下 1 MB 字面量搜索耗时 |
| [`quality-gate.txt`](quality-gate.txt) | fmt/clippy/test/release/large_file 门禁输出 |

## 2. 自动化验收

`scripts/check.ps1` 覆盖：

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release large_file
```

新增测试：

- `src/core/history.rs`：插入/删除/替换、undo/redo、选区恢复、750 ms 合并边界、
  Backspace/Delete 合并、粘贴不合并、保存点、redo 截断、1000 事务/10 MB 裁剪、
  Unicode 范围、非法范围、单事务多 edit。
- `src/core/search.rs`：大小写、整词、Unicode/emoji、多行、非重叠、空查询、循环导航、
  刷新、替换 edit 生成。
- `src/core/editor_window.rs`：窗口文本 diff 的全局范围、行数、UTF-8 边界、无变化。
- `tests/editing_commands.rs`：连续输入单次撤销、粘贴独立、保存点、redo 截断、打开/新建
  清空历史、查找选项/循环、Unicode 查找、替换当前/全部、替换后不重复、1 MB 窗口定位、
  清空查询清除残留选区、切换大小写/整词到无匹配时折叠残留选区、无匹配不破坏
  用户自有选区、打开搜索时用选区文本作为查询、选区与当前匹配一致时保持选区方向、
  轻量属性测试
  （`replace_all` 与 `str::replace` 交叉验证）。
- `tests/search_performance.rs`：1 MB release 搜索基准（ignored，手动运行）。

## 3. 手工冒烟结果

| 场景 | 结果 |
| --- | --- |
| `Primary+F` 打开查找栏并聚焦、全选查询 | 通过 |
| 选中文本后 `Primary+F` 默认用选区作为查询 | 通过（`search-selection-prefill.png`） |
| 预填查询后当前匹配立即高亮，无需按 Enter | 通过（`prefill-match-highlight.png`） |
| 输入查询实时计数、选中并滚动到匹配 | 通过（`find-bar.png`） |
| F3 / Shift+F3 循环下一个/上一个 | 通过（`f3-next.png`） |
| 大小写/整词开关 | 通过（控制器测试 + UI 绑定） |
| `Primary+H` 替换栏、替换当前并跳到下一个 | 通过（`replace-current.png`） |
| 全部替换一次撤销 | 通过（`replace-all.png` / `replace-all-undo.png`） |
| `abc` 连续输入合并为一次撤销、`Primary+Y` 恢复 | 通过（`typing-merge-undo/redo.png`） |
| 焦点回到编辑器后 `Primary+Z` 只触发控制器历史 | 通过（`undo-after-replace.png`） |
| 查找/替换输入框内 `Primary+Z` 撤销输入框文本 | 通过（单历史边界，见 ADR-0001 6.1） |
| 1 MB / 29,740 行文档查找 | 通过（`search-1mb.png`，计数 29,739） |
| 800×600 与 150% 缩放下查找/替换栏 | 通过（对应截图） |

## 4. 性能

release，Windows 11 x64：

```text
search_1mb: bytes=1000016 lines=29739 matches=29739 elapsed_ms=0.750
```

- `find_all` 1 MB 字面量搜索 **0.75–1.0 ms**，满足 M4-AC9 <200 ms；
- 1 MB UI 查找计数 `1/29739`，窗口化编辑区仍只加载 500 行；
- 查找栏打开时每次文档编辑会重算匹配；未做 100–150 ms 防抖，M9 可评估。

## 5. 已知限制

1. **单字符粘贴**与键入无法区分，可能并入相邻 Typing 事务；多字符粘贴不合并。
2. **整词与 CJK**：使用 Unicode `\b`，CJK 视为词字符，`你好` 不会以整词匹配
   `你好世界`；以非词字符开头/结尾的 needle 按 `\b` 语义处理。
3. **单历史边界**：焦点在查找/替换输入框时 `Primary+Z` 撤销输入框文本；焦点回到
   编辑器后撤销文档。不存在两套文档历史。
4. **跨窗选择/复制**仍受 M3 限制；撤销/重做已覆盖全文。
5. **查找计数刷新**：查找栏打开时随文档编辑即时重算，未防抖。
6. 三平台快捷键/IME/布局在 M9 复核。

## 6. 最终复核记录

2026-11-02 项目所有者按 M4 §8 手工脚本完成复核：

- `Primary+F/H`、F3/Shift+F3、Esc 与查找栏焦点符合第 4.5/5.4 节；
- 焦点回到编辑器后 `Primary+Z/Y` 只操作控制器历史，未出现双历史；
- 查找栏输入框内的行内撤销为单一、可解释边界（ADR-0001 6.1）；
- 复核以现有交互截图与冒烟记录为依据，录屏不作为 M4 阻塞项（同 M3 的
  IME 候选窗处理方式）。

## 7. 复现命令

```powershell
cargo run
cargo run -- fixtures/files/lf.md
cargo test --release --test search_performance -- --ignored --nocapture
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

截图使用 `spikes/capture-window.ps1` 的 `PrintWindow` 方式生成；1 MB 夹具位于系统临时
目录，未写入仓库。证据中的 1 MB 数据为生成样本（约 1.03 MB、29,739 行，CRLF）。
