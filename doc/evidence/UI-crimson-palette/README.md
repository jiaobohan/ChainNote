# UI 黑红调色板证据（Crimson Noir / Ember Light）

> 状态：**验收通过**（2026-11-22，项目所有者当前平台 GUI 手工验收通过；无肉眼可见回归，未附截图）。

范围：把 `ui/theme.slint` 的浅色/深色调色板从「白色画布 + 紫色强调」替换为
「近黑画布 + 血红强调」。只改颜色取值：`ThemeColors` 的 42 个语义 token 名称与
数量不变，控件绑定、布局、主题切换（浅色/深色/跟随系统）机制均未改动。

## 1. 设计约束

- **不用纯黑**：画布 `#0b0a0a`，抬升层 `#131011` / `#1a1617`，保证层级可辨，
  避免 OLED 滚动拖影。
- **红色分两档**：`on-accent` 在深色下改为近黑红（`#120a0a`），因此
  `accent` 可以同时充当「红底按钮填充」和「画布上的链接文字」；浅色反过来用
  深血红 `#c1121f` 配白字。
- **中性色带红底调**：`surface`/`border`/`text` 都带极淡暖红（如 `#131011`
  而不是 `#131316`），避免红色像贴纸浮在灰上。
- **accent 与 danger 同族**：破坏性操作靠明度差 + 填充样式 + 文案区分；
  `danger` 在深色偏橙（`#ff7a68`）、在浅色更深（`#991b1b`），不与 `accent`
  完全同值。
- **IME 预编辑保留琥珀**：`preedit-background` 不变（`#4a3d12` / `#fef3c7`），
  它是整套配色里唯一的非红强调色，正好与选区/错误提示区分。
- **选区低饱和**：`selection` 为降饱和血红（`#431a1e` / `#ffe0e1`），不抢正文。

## 2. 调色板

| Token | 浅色（Ember Light） | 深色（Crimson Noir） |
| --- | --- | --- |
| background | `#ffffff` | `#0b0a0a` |
| surface | `#f5f3f3` | `#131011` |
| surface-raised | `#ffffff` | `#1a1617` |
| surface-alt | `#faf8f8` | `#0e0c0d` |
| surface-muted | `#eceaea` | `#241f20` |
| toolbar | `#f5f3f3` | `#131011` |
| status | `#f5f3f3` | `#131011` |
| border | `#e5e0e1` | `#2a2426` |
| border-strong | `#cdc5c7` | `#403638` |
| text | `#141213` | `#f0ecec` |
| text-muted | `#6b6466` | `#a9a1a2` |
| text-subtle | `#7d7577` | `#807779` |
| text-disabled | `#a9a2a4` | `#5d5557` |
| status-text | `#5f585a` | `#b3abac` |
| marker | `#7d7577` | `#807779` |
| accent | `#c1121f` | `#ef4444` |
| accent-hover | `#a4161a` | `#f87171` |
| accent-pressed | `#7f1d1d` | `#e0433c` |
| accent-subtle | `#fff1f1` | `#2a1113` |
| accent-muted | `#f3b6b9` | `#8a2b32` |
| selection | `#ffe0e1` | `#431a1e` |
| focus-ring | `#c1121f` | `#ef4444` |
| danger | `#991b1b` | `#ff7a68` |
| danger-background | `#fef3f2` | `#2a1210` |
| danger-border | `#fecdca` | `#5f1c22` |
| warning | `#b54708` | `#e3b341` |
| warning-background | `#fffaeb` | `#2a2413` |
| notice | `#175cd3` | `#7ab7ff` |
| notice-background | `#eff8ff` | `#16263b` |
| notice-border | `#b2ddff` | `#2f5d94` |
| editor-background | `#ffffff` | `#0b0a0a` |
| code-background | `#f7f4f4` | `#131011` |
| code-text | `#a05a2c` | `#e0a36a` |
| readonly-background | `#fffbeb` | `#241a12` |
| preedit-background | `#fef3c7` | `#4a3d12` |
| quote-text | `#6b6466` | `#a9a1a2` |
| rule | `#eee9ea` | `#241f20` |
| overlay | `#00000055` | `#000000aa` |
| shadow | `#00000012` | `#00000066` |
| on-accent | `#ffffff` | `#120a0a` |
| tooltip-background | `#1a1617` | `#1a1617` |
| tooltip-text | `#f7f3f3` | `#f7f3f3` |

被替换的旧值：浅色 `accent #7c3aed`／画布 `#ffffff`／侧栏 `#f2f2f4`；
深色 `accent #a78bfa`／画布 `#1e1e1e`／侧栏 `#262626`／浮起 `#2b2b2b`。

## 3. 对比度

`tests/m9_theme.rs` 现在对两套调色板同时断言上表组合（WCAG AA，正文 4.5:1，
非文字 UI 3:1）：

| 组合 | 颜色 | 比值 |
| --- | --- | --- |
| 浅色 text / background | `#141213` / `#ffffff` | 18.66 |
| 浅色 text-muted / background | `#6b6466` / `#ffffff` | 5.77 |
| 浅色 status-text / status | `#5f585a` / `#f5f3f3` | 6.27 |
| 浅色 on-accent / accent | `#ffffff` / `#c1121f` | 6.22 |
| 浅色 on-accent / accent-hover | `#ffffff` / `#a4161a` | 7.75 |
| 浅色 on-accent / accent-pressed | `#ffffff` / `#7f1d1d` | 10.02 |
| 浅色 accent / editor-background | `#c1121f` / `#ffffff` | 6.22 |
| 浅色 danger / danger-background | `#991b1b` / `#fef3f2` | 7.64 |
| 浅色 danger / danger-border（按下填充） | `#991b1b` / `#fecdca` | 5.86 |
| 浅色 focus-ring / surface | `#c1121f` / `#f5f3f3` | 5.63 |
| 浅色 text / selection | `#141213` / `#ffe0e1` | 15.10 |
| 浅色 notice / notice-background | `#175cd3` / `#eff8ff` | 5.57 |
| 深色 text / background | `#f0ecec` / `#0b0a0a` | 16.87 |
| 深色 text / surface-raised | `#f0ecec` / `#1a1617` | 15.30 |
| 深色 text-muted / background | `#a9a1a2` / `#0b0a0a` | 7.82 |
| 深色 text-subtle / background | `#807779` / `#0b0a0a` | 4.55 |
| 深色 status-text / status | `#b3abac` / `#131011` | 8.41 |
| 深色 on-accent / accent | `#120a0a` / `#ef4444` | 5.20 |
| 深色 on-accent / accent-hover | `#120a0a` / `#f87171` | 7.07 |
| 深色 on-accent / accent-pressed | `#120a0a` / `#e0433c` | 4.69 |
| 深色 accent / editor-background | `#ef4444` / `#0b0a0a` | 5.25 |
| 深色 danger / danger-background | `#ff7a68` / `#2a1210` | 6.91 |
| 深色 danger / danger-border（按下填充） | `#ff7a68` / `#5f1c22` | 4.91 |
| 深色 focus-ring / surface | `#ef4444` / `#131011` | 5.03 |
| 深色 text / selection | `#f0ecec` / `#431a1e` | 12.75 |
| 深色 notice / notice-background | `#7ab7ff` / `#16263b` | 7.31 |

> 关键取舍：`#dc2626` 这类正血红在近黑上只有 4.09:1，既不能当链接文字，也无法
> 在图标/小字号下稳定阅读，因此深色取 `#ef4444` 并把 `on-accent` 换成近黑；
> 浅色则相反，取更深的 `#c1121f` 配白字，两头都 ≥4.5。

## 4. 渲染采样

`PrintWindow` 截图像素与 token 一致（`fixtures/markdown/kitchen-sink.md`，
1200×800）：

| 位置 | 采样值 | 对应 token |
| --- | --- | --- |
| 深色编辑画布 | `(11,10,10)` = `#0b0a0a` | editor-background / background |
| 深色活动栏、页签条、状态栏 | `(19,16,17)` = `#131011` | surface / toolbar / status |
| 深色面包屑条 | `(26,22,23)` = `#1a1617` | surface-raised |
| 深色弹窗底色 | `(26,22,23)` = `#1a1617` | surface-raised |
| 深色设置卡片 | `(14,12,13)` = `#0e0c0d` | surface-alt |
| 深色开关轨道 | `(239,68,68)` = `#ef4444` | accent |
| 深色开关滑块 | `(18,10,10)` = `#120a0a` | on-accent |
| 浅色编辑画布 | `(255,255,255)` | editor-background |
| 浅色活动栏、状态栏 | `(245,243,243)` = `#f5f3f3` | surface / status |

## 5. 截图

| 文件 | 内容 |
| --- | --- |
| [`light-workspace.png`](light-workspace.png) | 浅色工作区：白画布、暖灰外壳、血红链接与脏标记 |
| [`dark-workspace.png`](dark-workspace.png) | 深色工作区：近黑画布、`#131011` 外壳、红字链接 |
| [`light-unsaved-dialog.png`](light-unsaved-dialog.png) | 浅色未保存确认框：白底「取消」、浅红「放弃修改」、实心血红「保存」（白字） |
| [`dark-unsaved-dialog.png`](dark-unsaved-dialog.png) | 深色未保存确认框：深红底「放弃修改」、实心红「保存」（近黑字） |
| [`light-settings-dialog.png`](light-settings-dialog.png) | 浅色设置：红色开关、红底白字「应用」 |
| [`dark-settings-dialog.png`](dark-settings-dialog.png) | 深色设置：红色开关轨道 + 近黑滑块、红底近黑字「应用」 |

截图使用临时 `APPDATA`/`LOCALAPPDATA`，`config.json` 分别写
`"theme":"light"` / `"theme":"dark"`，未写入真实用户配置。

## 6. 已知限制与后续选项

- **焦点环也是红的**：`focus-ring` 取 `accent`，在「取消 / 放弃修改 / 保存」这类
  含两个红按钮的对话框里，键盘焦点会让「取消」看起来像第三个红色按钮。
  后续可二选一：把 `focus-ring` 换成中性高对比色；或把 `AppButton.danger`
  改为实心深红填充 + 图标，用形状而非色相区分破坏性操作。
- **accent 与 danger 同族**：语义主要靠填充样式、图标和确认框承载（符合
  WCAG 1.4.1「颜色不单独传达信息」），但单看颜色不如紫色主题时锐利。
- **标准 `LineEdit` 仍走 Slint Fluent 配色**：深色设置对话框里的字体输入框是
  白底、聚焦边框为系统蓝，沿用 M8.5 §4.3 的既有限制，本轮未替换。
- **原生 Windows 标题栏**仍由系统绘制（浅色），沿用既有限制。
- 深色下 `accent` 与 `surface-muted` 的对比为 4.32，该组合只出现在装饰性拖拽
  背景上，不承载文字。

## 7. 验证

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

结果：全部通过（292 单元测试 + 集成测试，`m9_theme` 3 项）。新增断言：

- `on-accent` 对 `accent-hover`、`accent-pressed` ≥ 4.5；
- `accent` 对 `editor-background` ≥ 4.5（链接按正文文字校验）；
- `danger` 对 `danger-border` ≥ 4.5（`AppButton.danger` 按下态的标签填充）；
- `focus-ring` 对 `surface` ≥ 3.0（非文字 UI）。

截图命令（在仓库根目录，先准备临时配置目录）：

```powershell
$env:APPDATA  = "<临时目录>\dark"
$env:LOCALAPPDATA = "<临时目录>\dark-data"
powershell -ExecutionPolicy Bypass -File spikes/capture-window.ps1 `
  -Executable "target\release\chainnote.exe" `
  -Output "doc\evidence\UI-crimson-palette\dark-workspace.png" `
  -Arguments "fixtures\markdown\kitchen-sink.md" -Width 1200 -Height 800

powershell -ExecutionPolicy Bypass -File spikes/click-window.ps1 `
  -Executable "target\release\chainnote.exe" `
  -Output "doc\evidence\UI-crimson-palette\dark-unsaved-dialog.png" `
  -Arguments "fixtures\markdown\kitchen-sink.md" -Width 1200 -Height 800 `
  -ClickX 700 -ClickY 470 -KeysAfterClick "abc^w" -SettleSeconds 2
```

设置对话框用 `-ClickX 29 -ClickY 746` 点击活动栏「设置」。

## 8. 涉及文件

| 文件 | 变化 |
| --- | --- |
| `ui/theme.slint` | `ThemeLight`/`ThemeDark` 全部 42 个颜色 token 的取值 |
| `tests/m9_theme.rs` | 新增 hover/pressed 标签、链接、danger 按下态与焦点环对比度断言 |
| `doc/roadmap.md` | 变更记录与当前状态 |
| `doc/evidence/UI-obsidian-refresh/README.md` | 标注调色板已被本文件取代 |
