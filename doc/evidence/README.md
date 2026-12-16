# 验收证据索引

> 2026-12-07 起不再按路标建 47 个证据目录；这里保留结论与单向入口，原始日志按 `perf/`、`release/`、`failures/`、`behavior/`、`fixtures/` 保存。已删除的逐项 README、门禁输出与截图可从 Git 历史取回；验收由项目所有者人工确认。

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

- 结果：设置/主题/字体/换行、性能与可靠性加固、WCAG 静态检查；10 MB 打开约 480–490 ms、工作集峰值约 265 MB；发布收尾见 `release/README.md`。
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

- 结果（2026-12-09，当前开发平台自动化）：引用定义行默认折叠为 label 文本、光标行显示完整源码并可编辑，段落续行保持可编辑；脚注定义原地渲染、`[^label]:` 前缀只读、正文可编辑、引用 `Primary+Click` 跳转；原始 HTML 作为可编辑纯文本，不渲染/不执行/不加载资源。
- 结果（2026-12-10，Windows 11 amd64 开发机自动化）：定义行左侧编号点击跳回首个引用，与引用→定义方向组成 W5-AC7 双向导航；脚注前缀改为行相对存储，并在单行编辑/ 换行/表格编辑后平移绝对索引，修复在上方编辑后正文首字符不可编辑、前缀冒号可编辑与跳转偏移 1 字节；空定义正文首字符走增量路径。
- 结果（2026-12-10，当前开发平台自动化，取代此前“前缀只读”）：`[^label]:` 前缀改为可编辑源码。非光标行仍隐藏前缀并显示编号徽标，光标行显示完整源码；label、方括号/冒号前缀可直接修改，编辑回落整篇解析，旧 label 的引用回退为普通文本。`core::wysiwyg` 的绝对 `footnote_prefixes` 只读索引与增量平移逻辑已移除。清空 label 的 `[^]:` 行不再因解析器回退为 label `^` 的链接定义而变成链接，布局继续按脚注卡片显示，补全 label 后重新解析为脚注。定向测试：`cargo test --lib footnote_` 24 passed；`cargo test --test wysiwyg_editing footnote` 4 passed。
- 视觉区分（2026-12-10）：脚注保持与窗口一致的中性配色。定义正文使用 `footnote-surface` 中性卡片底色与首末行 `footnote-border` 发丝线，左侧编号改为 `footnote-badge` 中性圆角徽标；`[^label]` 在非光标行渲染为 `footnote-reference` 色的上标编号（原子 chip，预留宽度参与换行/光标/选区/命中），链接仍为 accent 色 + 实线下划线。光标在定义行时显示 `[^label]:` 源码（2026-12-10 起可编辑）并隐藏徽标；光标靠近某个引用时只显示该引用的 `[^label]` 源码，其他引用保持上标编号；源码中的 `[^label]` 使用脚注弱化色（与上标编号一致），不再用红色高亮；其他 marker 保持灰色；表格单元格内仍按源码显示。浅色/深色新增 5 个主题 token，`cargo test --test m9_theme` 3 passed（含 `text`/`footnote-surface`、`footnote-badge-text`/`footnote-badge`、`footnote-reference`/`editor-background` 的 WCAG AA 检查）。
- 目视确认（2026-12-10，本机 release 启动，无截图归档）：引用 `[^a]`/`[^b]` 显示为小号上标编号，链接保持 accent 色 + 下划线；两条脚注定义显示为中性卡片 + 中性编号徽标与首末行发丝线；光标移到 `[^a]` 上时只显示 `[^a]` 源码，`[^b]` 保持上标编号；鼠标中键点击引用跳到对应定义，中键点击定义内容跳回首个引用（本机 release 目视确认，均跳到目标行并显示源码）；光标进入定义行时显示 `[^label]:` 源码并隐藏徽标；源码中的 `[^label]` 与上标编号同为脚注弱化色，不使用红色高亮，其他 marker 仍为灰色。
- 定向测试：`cargo test --lib footnote_` 22 passed；`cargo test --bin chainnote footnote` 4 passed；`cargo test --test wysiwyg_editing footnote_definition_badge_jumps_back_to_the_first_citation` 与 `footnote_middle_click_jumps_references_and_definitions` 各 1 passed。
- 修复（2026-12-16，当前开发平台自动化）：Wysiwyg 中 `Primary+Click` 点击脚注定义内容（前缀、首行、续行）跳回首个引用，与编号徽标单击、定义内容中键一致；嵌套脚注引用仍优先跳对应定义，普通单击仍定位光标。定向测试：`cargo test --bin chainnote footnote_definition_target` 1 passed；`cargo test --test wysiwyg_editing footnote_` 5 passed。
- 门禁（2026-12-10，Windows 11 amd64 开发机）：`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`（49 套件 1000 passed / 0 failed / 20 ignored；工作树含未提交的 P11 候选测试）、`cargo build --release` 均通过。
- W5-AC10（2026-12-10，Windows 11 amd64 开发机，release，`cargo test --release --test wysiwyg_performance rewrap_1mb_footnotes_and_html -- --ignored --nocapture`）：1 MB（脚注 + 引用定义 + HTML 块）rewrap 100 samples，median 5.670 ms，p95 6.343 ms，visual_lines 46586；阈值 50 ms（W2 基线 43.10 ms；2026-12-09 Debian 13 开发机同一样本 p95 5.918 ms，均远低于阈值）。
- 待补：W5-AC11（Windows 11 amd64 + Debian 13 amd64 人工 GUI/IME 验收），完成后在此记录结论。
## P11

图片查看页签

- 结果（2026-12-10，当前开发环境自动化）：PNG/JPEG/GIF/WebP/BMP/ICO/SVG/SVGZ 可作为独立只读页签打开；页签路径参与查找/重命名/删除，会话只持久化路径；保存、查找、格式化和模式切换被拒绝；缺失/超限/解码失败走类型化错误。
- 定向测试：`cargo test --test p11_image_tabs` 7 passed（打开/只读、路径同步、会话往返、缺失文件、UI 接线、PNG/SVG 解码、GIF/WebP/BMP/ICO 解码）。
- 单元测试：`cargo test --lib app::image_service` 10 passed（扩展名、字面百分号、UNC/设备拒绝、缺失/超限）。
- 门禁：`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`（exit 0）、`cargo build --release` 均通过。
- 启动冒烟：release 可执行文件带 PNG/SVG/GIF 三个路径启动并保持运行 6 秒，无 stderr 输出（随后手动结束进程）。
- 待补：P11-AC1–P11-AC6、P11-AC8 的 GUI 手工验收（文件对话框、文件夹树、GIF/WebP 首帧、快捷键与错误占位）；见 [`milestones/P11-image-viewer-tabs.md`](../milestones/P11-image-viewer-tabs.md)。

## P12

节点提升引用同步与回退解析

- 结果（2026-12-16，当前开发机自动化）：文件节点提升时重写被提升文档自身相对本地链接/图片/引用式定义，保留 fragment/title/尖括号与 BOM/换行风格；干净标签保持干净且历史可撤销/重做，脏标签重写未保存文本并保持脏状态；其他文档旧 `foo.md`/`foo.markdown` 在直接路径缺失时回退到 `foo/.foo.md` 并保留 fragment，直接路径存在时优先。
- 定向测试：`cargo test --test p12_node_reference_sync` 5 passed；`cargo test --lib rewrite` 6 passed；`cargo test --lib reference_sync` 4 passed；`cargo test --lib file_ops` 29 passed；`cargo test --lib link_service` 14 passed；`cargo test --bin chainnote suggestion_target` 1 passed。
- 门禁（2026-12-16，当前开发机）：`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`（exit 0）、`cargo build --release` 均通过。
- 手工验收（2026-12-16，项目所有者确认）：P12-AC8 通过——创建子节点后原文档标签/磁盘引用可打开；其他文档旧链接点击与标题建议回退到隐藏笔记；无截图，按验收脚本目视确认。见 [`milestones/P12-node-reference-sync.md`](../milestones/P12-node-reference-sync.md)。

## P13

删除最后子节点时还原文件节点

- 结果（2026-12-16，当前开发机自动化）：删除文件夹节点最后一个子节点后，仅剩隐藏笔记且同级 `<folder>.md` 可用时自动还原文件并删除空目录；文档内相对引用按父目录重写，BOM/CRLF/非法 UTF-8 行为与提升一致；打开标签干净/脏状态与历史同步；旧目录/隐藏笔记链接回退到还原文件并保留 fragment；根目录、额外条目与目标冲突时保持文件夹。
- 定向测试：`cargo test --test p13_folder_demotion` 4 passed；`cargo test --lib file_ops` 32 passed；`cargo test --lib link_service` 16 passed；`cargo test --lib reference_sync` 5 passed；`cargo test --test p12_node_reference_sync` 5 passed；`cargo test --bin chainnote folder_demotion` 1 passed。
- 崩溃回归（2026-12-16）：删除最后子节点触发还原时 `confirm_folder_delete` 在持有 `RefCell` 读取借用期间再次可变借用文件夹树导致 panic；改为先复制工作区根路径并抽出 `sync_demoted_folder_after_child_delete`，新增 `ui_bridge::folder_demotion_tests::demotion_helper_syncs_tabs_without_refcell_borrow_conflict` 覆盖。
- 门禁（2026-12-16，当前开发机）：`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`（exit 0）、`cargo build --release` 均通过。
- 手工验收（2026-12-16，项目所有者确认）：P13-AC8 通过——提升后删除最后子节点还原 `foo.md` 且旧链接/打开标签可用；有附件或同级 `foo.md` 冲突时不还原；工作区根不还原；无截图，按验收脚本目视确认。见 [`milestones/P13-folder-demotion.md`](../milestones/P13-folder-demotion.md)。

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
