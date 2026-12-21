# P4 非 Markdown 代码文件源码模式语法高亮（VS Code 默认基础高亮）

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-20；基础行内高亮见 ADR-0030，VS Code 默认基础高亮扩展见 ADR-0031；状态与验证记录以 `doc/roadmap.md` 为准） |
| 目标版本 | 后续版本（不改变 v1.0 范围与发布门禁） |
| 依赖 | W1、S1、P9、P14（自定义行模型、默认模式判定与分块行存储）、P4 基础行内高亮（ADR-0030） |
| 关联决策 | [ADR-0030](../decisions/ADR-0030-code-syntax-highlighting.md) 覆盖基础行内高亮；[ADR-0031](../decisions/ADR-0031-code-syntax-highlighting-grammar.md) 固定 VS Code 默认基础高亮范围、声明式规则/状态格式、跨行状态策略与主题映射；本文件只定义范围与验收 |

> 本文中的“VS Code 默认基础高亮”指 VS Code 在未依赖 LSP semantic tokens 时，由默认 TextMate 语法规则完成的按行/多行状态与 scope 着色能力，不等同于 Tree-sitter 语义解析、语言服务器或完整语义高亮。

## 1. 任务背景

当前 P4 已交付五类行内词法高亮（注释、关键字、字符串、数字、常量），仅按单行规则扫描，能够满足基础可读性，但与用户期望的 VS Code 默认基础高亮仍有明显差距：多行注释、多行字符串、模板字符串、heredoc、装饰器/属性、类型/类、函数/方法、属性/字段、运算符与标点等常见语法结构尚未按 VS Code 默认基础高亮的 scope 分类呈现。

VS Code 默认基础高亮的核心不是逐语言手写关键词表，而是声明式语法规则、跨行状态机与 scope 栈，再通过主题把 scope 分类映射为颜色；LSP semantic tokens 是在此之上的独立语义层。ChainNote 可以在不引入 WebView、VS Code 运行时、外部进程或网络的前提下，支持与 VS Code 默认基础高亮同等层次的语法高亮能力。

现有自定义行模型已经支持同一行按样式拆分为多段绘制，并使用虚拟化行存储与可见行按需构建；本次扩展的重点是提升语法规则表达能力、着色类别与主题映射，而不是改变编辑器模型、编辑路径或标记语言能力。

## 2. 实现前现状与交付结果

2026-12-20 已按本方案与 ADR-0031 交付 VS Code 默认基础高亮扩展；以下“现状”记录扩展前的五类行内高亮作为对照，交付后的行为与边界见 ADR-0031、`doc/user-guide.md` 与 `doc/known-limitations.md`。

- 当前已交付实现见 [P4 基础行内高亮与 ADR-0030](../decisions/ADR-0030-code-syntax-highlighting.md)：仅非 Markdown 代码文件的 Source 模式启用，按扩展名识别（大小写不敏感），首批支持 `.rs`、`.py`、`.js`/`.jsx`、`.ts`/`.tsx`、`.json`/`.jsonc`、`.toml`、`.yaml`/`.yml`、`.sh`/`.bash`、`.c`/`.h`、`.cc`/`.cpp`/`.hpp`、`.go`、`.java`、`.sql`、`.css`。
- 当前着色类别只有注释、关键字、字符串、数字、常量五类；没有类/类型、函数、方法、属性、变量/参数、装饰器/属性、运算符/标点等更细的 scope 分类。
- 当前只做行内规则，不跟踪跨行状态：多行注释、多行字符串、heredoc 的跨行内容不按结构着色，未闭合起始行的余下部分保持普通文本，后续行仍按各自行内规则独立扫描；嵌套注释、多行模板字符串、raw 字符串、装饰器/属性与语言特定字面量也未完整覆盖。
- 当前 Markdown 文件（含 Source 模式）、未识别扩展名、未保存 `Untitled`、Wysiwyg 模式与 Markdown 围栏代码块不着色；只读文本（含非 UTF-8 只读文档）可着色但保持只读；另存为/重命名后按新路径重新识别。
- 当前着色只在显示层按需构建可见行时计算，不写入行模型，不进入编辑/历史/IME/保存路径，不为整篇文档缓存 token 或样式结果；主题中已有五对明/暗语法 token。
- 与 VS Code 默认基础高亮相比，现状差距主要在：声明式语法的 `begin/end/while` 等跨行状态与嵌套能力、`include`/`captures` 等规则复用能力、scope 命名与继承/优先级、更细的类别与主题映射、可复用语法定义及其许可证/打包评估。
- 项目约束保持不变：本地优先、不联网、不上传文档、不采集遥测、不启动外部进程、不使用 WebView、不执行脚本；支持 Windows 11 amd64 与 Debian 13 amd64 便携包；10 MB 文档打开、编辑/滚动延迟、工作集峰值与通用质量门禁继续按 `doc/verification.md` 执行。

## 3. 目标效果

- 打开已识别扩展名的非 Markdown 代码文件时，Source 模式呈现与 VS Code 默认基础高亮同等层次的着色效果：默认开启，无需用户配置；颜色随时间跟随 ChainNote 明/暗主题，不直接搬入 VS Code 主题引擎或扩展市场主题。
- 支持跨行与嵌套语法状态：正确识别并退出多行块注释（含语言支持的嵌套注释）、多行字符串/三引号字符串、模板字符串、raw 字符串、字符与转义序列、heredoc、文档注释、装饰器/属性/注解，以及语言常见字面量与特殊语法。
- 支持更细的语法 scope 分类并按 VS Code 默认基础高亮习惯映射到主题；至少覆盖：行/块/文档注释、字符串（含转义/模板/raw/heredoc 等区分）、关键字（控制流/声明/导入等）、类型/类/接口/枚举/类型参数/内置类型、函数（声明/调用）、方法/构造函数、属性/字段、变量/参数、常量/数字、装饰器/属性/注解、运算符/标点，以及 SQL/CSS 等语言特有类别。函数/方法/属性等的区分基于语法规则与 scope/上下文，不做类型推断、跨文件分析或语义级保证。
- 语法规则采用声明式通用规则与状态模型，支持与 VS Code 默认基础高亮同层的常见表达能力：嵌套 `begin/end`、`while`、规则引用（`include` 类复用）、捕获分组与 scope 栈/优先级；首批语言沿用现有扩展名清单，新增语言通过规则数据扩展而不复制扫描逻辑。若复用开源语法定义，必须确认许可证与 GPL-3.0-only 兼容、记录第三方声明并评估包体。
- 不引入 VS Code 运行时、WebView、LSP 语言服务器、外部语法进程或后台网络请求；不要求用户安装 VS Code 或语言扩展。若确需新增第三方依赖，按 `AGENTS.md` 第 5 节审查许可证、双平台构建、包体与第三方声明。
- 非目标边界保持不变：Markdown 文件（含 Source 模式）与所有文件的 Wysiwyg 模式不着色；Markdown 围栏代码块不做高亮；未识别扩展名与未保存 `Untitled` 不着色；图片页签行为不变；只读文本保持只读约束；提供设置 → 外观的“语法高亮”开关（默认开启），不新增快捷键、状态栏指示或额外界面文案。
- 编辑相关行为与现状完全一致：着色不改变任何字节、行模型坐标、光标、选区、软换行、复制/剪切、查找/替换、撤销/重做、IME、保存、未保存保护、外部修改检测与会话恢复；本地编辑、撤销/重做、外部修改重载、刷新文档、模式切换、标签切换及另存为/重命名后，着色与当前文本和当前语言保持一致。
- 着色分段继续保持行级不变量：连续、无重叠、覆盖整行、边界落在字符边界；未识别或普通文本保持普通样式；纯文本与非 UTF-8 只读文档不出现越界或崩溃。
- 性能与内存不回归：10 MB 代码文件的打开时间、按键到屏幕 p95、滚动绘制成本与工作集峰值满足 `doc/verification.md` 第 7 节预算；样式只在绘制可见行时解析/计算，不建立整篇文档的 token 或样式缓存；为跨行状态维护的中间信息必须紧凑、有界并通过基准验证。
- 主题覆盖新 scope 类别：在现有 `ui/theme.slint` 主题机制下成对扩展明/暗语法 token，所有可用于正文着色的颜色满足编辑器背景对比度要求；主题静态检查与对比度测试同步覆盖。

## 4. 范围

包含：

- 非 Markdown 代码文件在 Source 模式下的 VS Code 默认基础高亮级语法着色，首批语言沿用当前扩展名清单（`.rs`、`.py`、`.js`/`.jsx`、`.ts`/`.tsx`、`.json`/`.jsonc`、`.toml`、`.yaml`/`.yml`、`.sh`/`.bash`、`.c`/`.h`、`.cc`/`.cpp`/`.hpp`、`.go`、`.java`、`.sql`、`.css`，大小写不敏感）；最终语言清单在实现 ADR 中固定。
- 声明式语法规则与跨行状态能力，覆盖多行注释、多行字符串、模板/raw 字符串、转义、heredoc、装饰器/属性与常见语言字面量。
- 更细的 scope/语法类别及其明/暗主题 token、静态主题检查和对比度断言。
- 设置 → 外观的语法高亮开关（`editor.syntax_highlighting`，默认开启），可即时关闭/恢复代码文件 Source 模式着色并持久化，旧配置缺失字段默认开启。
- 语法定义的可维护性、许可证审查、第三方声明与双平台打包评估（如复用开源语法定义或引入新增依赖）。
- 扩大后的自动化测试、快照/属性测试、编辑与只读回归、大文档性能基准及文档同步。

不包含：

- Markdown 文件（含 `.md` 的 Source 模式）的语法着色、Wysiwyg 模式及 Markdown 围栏代码块的高亮。
- Tree-sitter、LSP 客户端、语言服务器、semantic tokens、类型推断、补全、诊断、格式化、跳转、跨文件语义分析。
- 自定义用户语法/主题编辑器、VS Code 扩展市场或 `.vsix` 兼容、VS Code 默认主题皮肤逐色复刻、多套独立配色方案、语言选择 UI。
- 除语法高亮开关之外的设置项、快捷键、状态栏指示与额外界面文案（开关及提示文案按 `AGENTS.md` 与 i18n 规则同步文档与翻译）。
- 非 Markdown 文件在 Wysiwyg 模式的任何行为变化，以及 Source/Wysiwyg 默认模式或 P9 设置变化。

## 5. 方案约束（不含代码实现）

- 分层：纯语法规则、状态模型与语言定义归 `core`（不访问文件系统、不依赖 Slint）；显示层只负责把当前可见行的语法结果映射为样式；UI 的 Slint 文件只做属性绑定和颜色选择。
- 唯一实现：一个通用的声明式语法规则/状态引擎驱动全部语言规则，不按语言复制扫描算法；不在 UI 或桥接层另写第二套扫描逻辑；语法规则与主题映射分离，主题只决定颜色。
- 显示层计算：语法样式在构建可见行时按需计算，不写入文档行模型、不进入编辑/撤销/IME/保存路径；不为整篇文档保存 token 或样式结果；跨行状态所需的中间信息必须紧凑、有界并说明失效/更新策略，具体方案由 ADR 与基准确定。
- 设置开关：`editor.syntax_highlighting` 默认开启，缺失字段按开启处理，设置界面开关与提示文案遵循 i18n；关闭时显示层改为普通文本分段，切换即时刷新当前可见内容且保持滚动/选区/光标/编辑/只读/模式/其它设置不变，持久化经既有设置文件与原子写入。
- 行级不变量：着色产生的分段连续、无重叠、覆盖整行、边界落在字符边界；未识别行保持普通文本单段，与现状一致。
- 颜色：所有颜色字面量继续集中在 `ui/theme.slint`，明/暗成对扩展语法 token；scope 到颜色的映射遵循现有主题机制；新增颜色必须通过对比度检查。
- 依赖与语法定义：优先纯 Rust 与仓库内规则数据；任何新增依赖或复用的开源语法定义必须先做许可证（GPL-3.0-only 兼容）、双平台构建、包体、性能与第三方声明审查，并按 `AGENTS.md` 更新 `THIRD_PARTY_NOTICES.md`、`Cargo.lock` 与打包清单（如涉及）。

## 6. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P4-AC1 | 按扩展名识别语言（大小写不敏感）；Markdown 文件、未识别扩展名、未保存 `Untitled` 与 Wysiwyg 模式不启用代码高亮；另存为/重命名后按新扩展名更新；扩展后的 VS Code 默认基础高亮规则只作用于已识别非 Markdown 文件的 Source 模式 | 扩展 `tests/p4_syntax_highlighting.rs` 覆盖语言识别与路径更新；`cargo test --test p4_syntax_highlighting language_detection_is_extension_driven_and_ignores_unknown_markdown_and_untitled`；`cargo test --test p9_non_markdown_source` |
| P4-AC2 | 首批语言的多行/嵌套语法状态与 scope 类别正确：块注释、多行字符串、模板/raw 字符串、转义、heredoc、装饰器/属性以及类型/类、函数、方法、属性/字段、运算符/标点等按声明式规则着色；跨行结构进入与退出状态正确 | 扩展 `tests/p4_syntax_highlighting.rs` 的快照与跨行状态测试并执行 `cargo test --test p4_syntax_highlighting`；`cargo test --all-targets` |
| P4-AC3 | 着色分段不变量：连续、无重叠、覆盖整行、字符边界；拼接与原文逐字节一致；含 CJK/emoji/多行状态的行不越界、不崩溃 | `cargo test --test p4_syntax_highlighting highlight_segments_partition_each_line_on_char_boundaries`；属性测试 `cargo test --test p4_syntax_highlighting highlight_segments_match_source_for_arbitrary_text` |
| P4-AC4 | Source 模式编辑、光标、选区、软换行、复制/剪切、查找/替换、撤销/重做、IME 分段与保存行为在扩展高亮后不变；只读（含非 UTF-8 只读）仍只读且可显示着色；本地编辑与外部重载/刷新后状态与文本一致 | `cargo test --test wysiwyg_editing`；`cargo test --test p4_syntax_highlighting highlighting_preserves_source_geometry_selection_and_ime_splits`；`cargo test --test p15_non_utf8_readonly`；`cargo test --test p22_refresh_document` |
| P4-AC5 | 明/暗主题扩展语法 token 覆盖新 scope 类别并通过静态 token 一致性与编辑器背景对比度检查；UI 不含硬编码颜色 | `cargo test --test m9_theme`；`cargo test --test m8_5_ui_theme`；`cargo test --test p4_syntax_highlighting syntax_colors_meet_contrast_on_editor_background` |
| P4-AC6 | 性能与内存：跨行状态与更细 scope 不突破 `doc/verification.md` 第 7 节预算；10 MB 代码文件打开时间、按键到屏幕 p95、可见行绘制成本与工作集峰值不回归；不建立整篇文档 token/样式缓存 | `cargo test --release --test m9_performance -- --ignored --nocapture --test-threads=1`；`cargo test --release --test large_file`；`cargo test --release --test wysiwyg_performance -- --ignored --nocapture --test-threads=1`；`cargo test --release --test p4_syntax_highlighting -- --ignored --nocapture visible_row_highlight_cost_stays_bounded` |
| P4-AC7 | 文档、决策与合规同步：`doc/roadmap.md` P4 状态、ADR、`doc/user-guide.md`、`doc/known-limitations.md` 与本文件范围一致；如引入依赖或复用语法定义，第三方声明与许可证审查已完成；通用门禁通过 | `cargo test --test repo_hygiene`；`cargo test --test m9_package_docs`；`scripts/check.sh` / `scripts/check.ps1` |
| P4-AC8 | 设置 → 外观提供“语法高亮”开关，`editor.syntax_highlighting` 默认开启并持久化，旧配置缺字段默认开启；关闭后非 Markdown 代码文件 Source 模式显示普通文本分段且可即时恢复，不改变编辑/只读/模式/其它设置；中英文文案同步 | `cargo test --test m9_settings syntax_highlighting_setting_defaults_on_and_roundtrips_off`；`cargo test --test m9_settings syntax_highlighting_setting_is_wired_through_ui_and_bridge`；`cargo test --bin chainnote source_rows_disable_highlighting_when_setting_is_off`；`cargo test --test i18n_catalog`；`cargo test --test m9_theme` |

## 7. 验证命令

通用门禁见 `doc/verification.md` 第 1 节（或直接运行 `scripts/check.*`）。定向测试（实现时扩展对应测试文件）：

```bash
cargo test --test p4_syntax_highlighting
cargo test --test m9_settings
cargo test --test m9_theme
cargo test --test m8_5_ui_theme
cargo test --test wysiwyg_editing
cargo test --test p15_non_utf8_readonly
cargo test --test p9_non_markdown_source
cargo test --test p22_refresh_document
cargo test --test repo_hygiene
cargo test --all-targets
```

性能口径与命令见 `doc/verification.md` 第 7 节。

## 8. 边界记录与文档同步

- 扩展实现前 `doc/user-guide.md` 与 `doc/known-limitations.md` 描述基础五类行内高亮；2026-12-20 扩展交付后已同步支持语言清单、scope 类别、跨行能力、默认开启、设置开关（`editor.syntax_highlighting`）、Markdown 与 Wysiwyg 边界及已知限制。
- 基础 P4 行内高亮保持可用；VS Code 默认基础高亮的规则格式、跨行状态范围、性能策略、语法定义来源与许可证结论已写入 [ADR-0031](../decisions/ADR-0031-code-syntax-highlighting-grammar.md)（纯仓库内规则数据，无外部语法定义或新增依赖）。
- 未复用 VS Code 生态的开源 TextMate 语法定义或第三方语法包，未新增依赖与第三方声明；不得引入 VS Code 运行时、WebView、远程请求或外部进程。
- 扩展默认开启并新增设置 → 外观的语法高亮开关（`editor.syntax_highlighting`，默认开启，旧配置缺失字段默认开启）；开关与提示文案已按 i18n 规则同步 `translations/zh_CN/LC_MESSAGES/chainnote.po`、`tests/i18n_catalog.rs`，未新增快捷键或状态栏指示。
- 本文是方案文档，不包含具体代码实现；实现顺序、验收绑定与验证记录以 `doc/roadmap.md` 和新增/修订 ADR 为准。
