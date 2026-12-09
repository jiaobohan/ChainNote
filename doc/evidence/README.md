# 验收证据索引

> 2026-12-07 起不再按路标建 47 个证据目录；这里保留结论与单向入口，
> 原始日志按 `perf/`、`release/`、`failures/`、`behavior/`、`fixtures/` 保存。
> 已删除的逐项 README、门禁输出与截图可从 Git 历史取回；验收由项目所有者人工确认。

## M0

项目基线与可运行窗口

- 结果：可运行窗口与门禁通过。
- 原始数据：[`behavior/m0-ui-smoke.txt`](behavior/m0-ui-smoke.txt)。

## M1

文档核心与文件读写

- 结果：UTF-8/换行/BOM、原子保存与字节级测试。
- 原始数据：[`fixtures/m1-byte-level.txt`](fixtures/m1-byte-level.txt)、[`behavior/m1-windows-local-verification.txt`](behavior/m1-windows-local-verification.txt)。

## M2

渲染技术验证与架构决策

- 结果：编辑器/预览原型与 ADR-0001/0002。
- 原始数据：[`behavior/m2-interaction-tests.txt`](behavior/m2-interaction-tests.txt)、[`perf/m2-performance.txt`](perf/m2-performance.txt)。

## M3

单文档编辑器外壳

- 结果：打开/保存/未保存保护与 Windows UI 冒烟。
- 原始数据：[`fixtures/m3-byte-level.txt`](fixtures/m3-byte-level.txt)、[`perf/m3-performance.txt`](perf/m3-performance.txt)。

## M4

编辑命令层

- 结果：撤销/重做、查找/替换。
- 原始数据：[`perf/m4-search-performance.txt`](perf/m4-search-performance.txt)。

## M5

Markdown 解析与实时预览

- 结果：解析模型与快照；分栏面板后来移除。
- 原始数据：[`perf/m5-performance.txt`](perf/m5-performance.txt)。

## M5.5

WYSIWYG 架构与可行性

- 结果：自定义富文本原型与 ADR-0006。
- 原始数据：[`perf/m5-5-performance.txt`](perf/m5-5-performance.txt)、[`perf/m5-5-ui-rebuild-trace.txt`](perf/m5-5-ui-rebuild-trace.txt)。

## W1

WYSIWYG MVP

- 结果：每标签模式切换、格式化/链接、IME 桥。
- 原始数据：[`perf/w1-performance.txt`](perf/w1-performance.txt)、[`behavior/w1-copy-markdown-source.txt`](behavior/w1-copy-markdown-source.txt) 等。

## M6

Markdown 源码高亮（已取消）

- 结果：已取消；G5 记录保留。
- 原始数据：[`behavior/m6-g5-api-audit.txt`](behavior/m6-g5-api-audit.txt)。

## M7

导航与写作辅助

- 结果：大纲/格式化/字数统计。
- 原始数据：[`perf/m7-performance.txt`](perf/m7-performance.txt)。

## M8

多标签与会话恢复

- 结果：多标签、最近文件、会话/崩溃恢复。
- 原始数据：[`fixtures/m8-session.json`](fixtures/m8-session.json)、[`fixtures/m8-recovery.json`](fixtures/m8-recovery.json)。

## M8.5

UI 打磨与鼠标光标

- 结果：设计 token、组件状态与光标语义。
- 原始数据：[`behavior/m8-5-cursor-matrix.txt`](behavior/m8-5-cursor-matrix.txt)、[`perf/m8-5-perf-wysiwyg.txt`](perf/m8-5-perf-wysiwyg.txt)。

## M8.6

标签页关闭右键菜单

- 结果：关闭/其他/左右/全部与批量保护。
- 原始数据：[`behavior/m8-6-tab-lock-2026-12-04.txt`](behavior/m8-6-tab-lock-2026-12-04.txt)。

## M9

性能、可靠性与发布

- 结果：设置/主题/字体/换行、性能与可靠性加固、WCAG 静态检查；10 MB 打开约
  480–490 ms、工作集峰值约 265 MB；发布收尾见 `release/README.md`。
- 原始数据：[`perf/m9-perf-existing.txt`](perf/m9-perf-existing.txt)、[`perf/m9-perf-m9.txt`](perf/m9-perf-m9.txt)。

## M10

文件夹侧边栏

- 结果：打开文件夹、树、Reopen 与会话恢复。
- 原始数据：历史记录见 Git/CHANGELOG。

## M10.5

文件夹右键菜单与文件操作

- 结果：右键菜单、新建/重命名/回收站、标签同步。
- 原始数据：历史记录见 Git/CHANGELOG。

## M10.6

文件夹拖拽移动

- 结果：拖动并确认移动、路径/展开同步。
- 原始数据：历史记录见 Git/CHANGELOG。

## M10.7

文件夹文档与子节点面板

- 结果：隐藏同名笔记、子节点只读面板。
- 原始数据：历史记录见 Git/CHANGELOG。

## M10.8

外部修改检测与保存保护

- 结果：干净重载、脏冲突与覆盖/另存为。
- 原始数据：历史记录见 Git/CHANGELOG。

## M10.9

文件节点与子节点创建

- 结果：文件提升为文件夹节点、共用节点菜单。
- 原始数据：历史记录见 Git/CHANGELOG。

## P1

相对路径 / 本地 Markdown 链接

- 结果：本地链接打开、路径解析与标签去重。
- 原始数据：历史记录见 Git/CHANGELOG。

## P2

文档内标题锚点

- 结果：slug、同文档/跨文件 fragment 跳转。
- 原始数据：历史记录见 Git/CHANGELOG。

## P7

WYSIWYG 本地图片显示

- 结果：缩略图、路径安全、缓存降级与粘贴 assets/。
- 原始数据：历史记录见 Git/CHANGELOG。

## P9

非 Markdown 文件默认 Source

- 结果：扩展名矩阵、Auto/Manual、会话恢复。
- 原始数据：历史记录见 Git/CHANGELOG。

## P10

界面多语言

- 结果：英文源 + `zh_CN` 翻译、设置语言项、`.po` 覆盖检查；当前平台中英文 GUI 验收通过。
- 原始数据：无单独日志；记录见 Git 历史与 `tests/i18n_catalog.rs`。

## S1

Source 模式虚拟化

- 结果：复用 ListView/lazy 行模型。
- 原始数据：[`perf/s1-virtual-source-performance.txt`](perf/s1-virtual-source-performance.txt)。

## W2

Wysiwyg 软换行

- 结果：软换行、光标/选区/IME 字节精确。
- 原始数据：[`perf/w2-performance.txt`](perf/w2-performance.txt)、[`perf/w2-performance-font-metrics.txt`](perf/w2-performance-font-metrics.txt)、[`behavior/w2-ime-anchor-trace.txt`](behavior/w2-ime-anchor-trace.txt)。

## W3

Wysiwyg 表格渲染

- 结果：GFM 网格、单元格编辑与增删行列。
- 原始数据：历史记录见 Git/CHANGELOG。

## W4

只读预览

- 结果：隐藏标记、保持图片/表格渲染、拒绝编辑。
- 原始数据：历史记录见 Git/CHANGELOG。

## W5

脚注、HTML 文本化与引用定义行

- 结果（2026-12-09，当前开发平台自动化）：引用定义行默认折叠为 label 文本、光标行显示完整源码并可编辑，段落续行保持可编辑；
  脚注定义原地渲染、`[^label]:` 前缀只读、正文可编辑、引用 `Primary+Click` 跳转；
  原始 HTML 作为可编辑纯文本，不渲染/不执行/不加载资源。
- 门禁：`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test --all-targets`、`cargo build --release` 均通过。
- 待补 W5-AC10 与 W5-AC11。
- W5-AC10（当前开发平台，release，`cargo test --release --test wysiwyg_performance
  rewrap_1mb_footnotes_and_html -- --ignored --nocapture`）：1 MB（脚注 + 引用定义 +
  HTML 块）rewrap 100 samples，median 5.467 ms，p95 5.918 ms，visual_lines 46586；
  阈值 50 ms（W2 基线 43.10 ms）。
- 待补：W5-AC11（Windows 11 amd64 + Debian 13 amd64 人工 GUI/IME 验收），完成后在此
  记录结论。
## UI

UI follow-up（活动栏/缩略图/主题/节点标题等）

- 结果：10 个 UI 目录的结论已并入本索引；逐项记录见 Git 历史。
- 位置：无单独原始日志（已删除 automated/gate 输出）

## perf

性能与内存

- 结果：各阶段 benchmark、memprobe、rewrap、10 MB 打开与内存数据。
- 位置：[perf/](perf/) 下 `perf-phase1`–`perf-phase4`、`m*-performance*`、`memprobe` 等

## release

便携包与发布

- 结果：Debian 13 包哈希/冒烟/glibc、Windows ZIP、图标一致性。
- 位置：[`release/README.md`](release/README.md) 与 `release/*.txt`

## failures

失败清理与并发

- 结果：桌面安装锁、并发安装/卸载、失败回滚、partial-copy、确定性打包。
- 位置：[failures/](failures/) 下 `desktop-*.txt`、`packaging-*.txt`

## fixtures

字节样本与 DTO

- 结果：M1/M3 字节级结果、session/recovery JSON、M1 roundtrip 输入输出。
- 位置：[fixtures/](fixtures/)

## behavior

行为/格式原始输出

- 结果：剪贴板、引用/列表、CJK 避头尾、IME 锚点、光标探针、UI smoke。
- 位置：[behavior/](behavior/)

## windows-review

Windows 11 复核

- 结果：2026-12-03 门禁 48 套件与 UI 探针；2026-12-07 人工确认。
- 位置：已删除 gate/test 输出；结论见 `doc/roadmap.md` 与 Git 历史
