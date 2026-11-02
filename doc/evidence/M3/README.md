# M3 证据：单文档编辑器外壳

- 状态：**已完成**（2026-11-02 项目所有者验收；Windows IME 候选窗录屏与正式 p95 仪表转 M9 复核）
- 实现日期：2026-11-02
- 平台：Windows 11 Pro 10.0.26100 x64，AMD Ryzen 5 7500F，32 GB RAM，SSD
- 工具链：rustc/cargo 1.99.1，Slint 1.18.1
- 质量门禁：`scripts/check.ps1` 全部通过，见 [`quality-gate.txt`](quality-gate.txt)
- 文件对话框：`rfd 0.17.2`（Windows/macOS/Linux 原生对话框）
- 自动化测试：lib 31 + controller 20 + file_service 24 + large_file 1 = **76 passed**

## 1. 产物索引

| 产物 | 说明 |
| --- | --- |
| [`initial.png`](initial.png) | 启动 Untitled，标题/状态栏/工具栏 |
| [`typed.png`](typed.png) | 输入 `hello\nworld` 后脏标记、Ln/Col、字符数 |
| [`saved.png`](saved.png) | Save As 后标题/路径/`已保存` |
| [`open-crlf.png`](open-crlf.png) | 命令行打开 CRLF fixture，状态栏 CRLF |
| [`mixed-endings.png`](mixed-endings.png) | 混合换行显示 `Mixed→LF` |
| [`invalid-utf8.png`](invalid-utf8.png) | 非法 UTF-8 错误条，文档仍为 Untitled |
| [`save-failed.png`](save-failed.png) | 只读文件保存失败：仍脏、原字节不变、错误条可见 |
| [`unsaved-prompt.png`](unsaved-prompt.png) | 未保存提示（保存/放弃修改/取消） |
| [`unsaved-cancel.png`](unsaved-cancel.png) | Cancel 后文档和脏状态保持 |
| [`unsaved-blocked-input.png`](unsaved-blocked-input.png) | 对话框打开时焦点在“取消”，后台编辑区不接受输入 |
| [`unsaved-discard-new.png`](unsaved-discard-new.png) | Discard 后执行 New，得到干净 Untitled |
| [`system-close-prompt.png`](system-close-prompt.png) | 系统关闭按钮走同一未保存保护 |
| [`rfd-open-dialog.png`](rfd-open-dialog.png) | `rfd` 原生打开对话框打开 UTF-8 中文文件 |
| [`rfd-save-dialog.png`](rfd-save-dialog.png) | `rfd` 保存对话框：默认 `Untitled.md`、Markdown 过滤器 |
| [`open-cancel.png`](open-cancel.png) | 取消原生打开对话框后文档保持 Untitled |
| [`paste-unicode.png`](paste-unicode.png) | 粘贴中文/emoji，Ctrl+A 选中 6 个 Unicode 标量 |
| [`large-initial.png`](large-initial.png) | 1.1 MB / 13,248 行文件的首个 500 行窗口与窗口化提示 |
| [`large-end.png`](large-end.png) | Ctrl+End 触发换窗后的窗口范围 |
| [`large-final-end.png`](large-final-end.png) | 反复 Ctrl+End 到达 12961–13248，Ln 13248 |
| [`large-home.png`](large-home.png) | 反复 Ctrl+Home 回到 1–500，Ln 1 |
| [`scroll-after-wheel.png`](scroll-after-wheel.png) | release 下滚轮下滑触发换窗，窗口 1441–1940 |
| [`notice-buttons.png`](notice-buttons.png) | 窗口化提示条中的“上一窗/下一窗”按钮 |
| [`notice-buttons-800.png`](notice-buttons-800.png) | 800×600 下提示条和窗口按钮仍完整可用 |
| [`notice-next.png`](notice-next.png) | 点击“下一窗”后窗口 481–980 |
| [`notice-prev.png`](notice-prev.png) | 点击“上一窗”后回到窗口 1–500 |
| [`window-select.png`](window-select.png) | 1 MB 下 Ctrl+A 仅选择当前 500 行窗口 |
| [`pagedown.png`](pagedown.png) | PageDown 后光标移动到下一屏（Ln 33） |
| [`paste-1000-lines.png`](paste-1000-lines.png) | 粘贴 1000 行后自动重定位窗口，光标在 Ln 1001 |
| [`window-800x600.png`](window-800x600.png) | 800×600 最小窗口下的工具栏/提示条/状态栏 |
| [`window-150pct.png`](window-150pct.png) | `SLINT_SCALE_FACTOR=1.5` 布局 |
| [`tooltip.png`](tooltip.png) | 状态栏省略路径的完整路径 tooltip |
| [`byte-level.txt`](byte-level.txt) | CRLF/BOM/1 MB 尾部保存后的字节检查 |
| [`performance.txt`](performance.txt) | 内存与输入 CPU 记录 |

## 2. 自动化验收

`scripts/check.ps1` 覆盖：

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo test --release large_file
```

新增控制器测试（`tests/editor_controller.rs`）覆盖：

- 新建、编辑、脏状态、相同文本不递增 revision；
- 保存/另存为、保存失败保持脏与路径不变；
- LF/CRLF/BOM/混合换行打开；
- 非法 UTF-8/缺失文件不破坏当前文档；
- 光标行列、选区 Unicode 标量计数、越界 clamp；
- 窗口文本 ↔ 全文映射、窗口首/尾/重叠、换窗、窗口过大重定位；
- New/Open/Close 的 Save/Discard/Cancel 状态机，包括 Save 失败与无路径 Save As。

`src/core/editor_window.rs` 另有 12 个窗口映射单元测试，覆盖空文档、末尾空行、UTF-8
边界、增删行、相同文本 no-op。

## 3. 手工冒烟结果

| 场景 | 结果 |
| --- | --- |
| 启动 Untitled / 标题 / 状态栏 | 通过 |
| 输入 ASCII、中文/emoji 粘贴、Ctrl+A 选区 | 通过 |
| 粘贴 CRLF 文本后保存为 LF（不把回车写入文档） | 通过（`byte-level.txt`） |
| Untitled `Primary+S` → rfd 另存为（默认 `Untitled.md`）→ 字节正确 | 通过 |
| `Primary+O` rfd 原生打开对话框 | 通过 |
| 命令行打开文件；无效路径显示错误 | 通过 |
| CRLF 保存后仍为 `0D 0A` | 通过（`byte-level.txt`） |
| BOM 保存后仍以 `EF BB BF` 开头 | 通过（`byte-level.txt`） |
| 混合换行显示 `Mixed→LF` | 通过 |
| 非法 UTF-8 / 缺失文件错误条 | 通过 |
| 只读文件保存失败不关闭、仍脏 | 通过 |
| 未保存提示 Cancel/Discard/Save 三条路径 | 通过（UI + 控制器） |
| 系统关闭按钮与 `Primary+W` 未保存保护 | 通过 |
| 1.1 MB / 13,248 行打开、换窗、滚动到首尾 | 通过 |
| 1 MB 下 Ctrl+A 仅选当前窗口并有提示 | 通过（已知限制） |
| 1 MB 末尾编辑并保存，无丢字/重复 | 通过（+4 字节） |
| 粘贴 1000 行后自动重定位窗口 | 通过 |

性能（release，单次采样）：

- Untitled：空闲/峰值工作集 78.6–78.9 / 78.9–79.1 MB（目标 ≤100 MB）；
- 1.1 MB / 13,248 行：空闲/峰值 91.6–91.7 / 92.7–95.0 MB（目标 ≤200 MB）；
- 1.1 MB 文档输入 20 键 CPU 平均 18.8–20.3 ms/键；M2 500 行窗口实测
  key→edited 12–18 ms、edited→frame 3.6–7.3 ms。正式 p95 仪表按 2026-11-02
  验收范围调整转为 M9 复核项。
- 1.1 MB 滚轮：release 20 格（80 ms 间隔）约 156 ms CPU，7.8 ms/格；debug 约
  1234 ms CPU，61.7 ms/格。滚轮下滑到窗口边界会换窗，单次 500 行加载约 12–17 ms。

## 4. 已知限制与待办

1. **跨窗选择/复制/撤销**：活动窗口只有约 500 行；Ctrl+A、复制和原生撤销只作用于
   当前窗口。UI 在大文档打开时显示“窗口化编辑”提示，明确该限制；M4 用控制器历史
   取代原生撤销，跨窗选择仍按 ADR-0001 的降级策略处理。
2. **IME 候选窗**：M2 已由用户确认 TextInput 中文/全角输入正常；M3 验证了中文/emoji
   粘贴、显示与换窗不丢字。微软拼音候选窗跟随录屏、换窗时组合输入与三平台 IME
   按 2026-11-02 验收范围调整转为 M9 复核项。
3. **Ctrl+End/Ctrl+Home 逐窗推进**：一次按键先到当前窗口末尾/开头，边缘换窗后再按
   一次继续；不会丢字，但需要多次按键才能到全文首尾。
4. **大粘贴**：窗口超过 500+20 行时自动围绕光标重定位并重新加载；已验证 1000 行粘贴。
5. **滚动边界**：滚轮下滑到窗口底部会自动加载下一窗；上滑到 `content-y=0` 后，单纯
   继续上滑不会产生滚动事件，因此不会加载上一窗。提示条提供“上一窗/下一窗”按钮；
   也可先移动光标再按 `Ctrl+Home`，或先下滑一格再上滑回顶部。
6. **文件对话框实现**：使用 `rfd 0.17` 的同步原生对话框，会阻塞 UI；符合 M3
   允许的同步策略，M9 再评估异步化。

## 5. 验收结论

M3 于 2026-11-02 由项目所有者验收通过，状态更新为“已完成”。剩余两项
（Windows IME 候选窗跟随录屏、1 MB 输入正式 p95 仪表）不作为 M3 阻塞项，
转为 M9 复核项；M3 以 76 个自动化测试、Windows UI 冒烟、字节级检查与
release 性能记录作为验收证据。

## 6. 复现命令

```powershell
cargo run
cargo run -- fixtures/files/crlf.md
cargo run --release -- fixtures/files/invalid-utf8.bin
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

截图使用 `spikes/capture-window.ps1` 的 `PrintWindow` 方式生成；1 MB 夹具位于系统临时
目录，未写入仓库。证据中的 1 MB 数据来自生成样本
（约 1.1 MB、13,248 行，含中文/emoji/CRLF）。
