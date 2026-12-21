# ADR-0031：代码文件 Source 模式 VS Code 默认基础高亮（P4 扩展）

| 项目 | 内容 |
| --- | --- |
| 状态 | **accepted** |
| 日期 | 2026-12-20 |
| 关联路标 | [P4 非 Markdown 代码文件源码模式语法高亮（VS Code 默认基础高亮）](../milestones/P4-code-syntax-highlighting.md) |
| 关联决策 | ADR-0030（基础行内高亮，本 ADR 扩展其范围与实现）、ADR-0004、ADR-0006、ADR-0008、ADR-0017、ADR-0026 |

## 1. 背景

ADR-0030 已交付 P4 的五类行内语法高亮（注释、关键字、字符串、数字、常量），验证了显示层分段不改变行模型、编辑、历史、IME 与保存路径。该实现只扫描单行，无法覆盖与 VS Code 默认基础高亮同层的常见结构：多行/嵌套块注释、多行字符串、模板/raw 字符串、heredoc、装饰器/属性/注解、类型/类/接口/枚举/类型参数、函数/方法/构造函数、属性/字段、变量/参数、运算符/标点及 SQL/CSS 语言特定类别。

本 ADR 在 `core::syntax` 内固定声明式规则格式、跨行状态模型、scope 分类与明暗主题映射、可见行按需计算与状态失效策略，不引入 VS Code 运行时、WebView、LSP、Tree-sitter、外部进程或新依赖。

## 2. 决策

1. **范围与设置开关**：只对非 Markdown 代码文件的 Source 模式启用，默认开启；设置 → 外观提供“语法高亮”开关（`editor.syntax_highlighting`，默认开启，旧配置缺少字段按开启处理），关闭后代码文件 Source 模式保持普通文本显示并立即刷新且不影响编辑/只读/模式/其它设置；不新增快捷键、状态栏指示或额外界面文案（开关与提示文案按 i18n 规则同步 `translations/zh_CN/LC_MESSAGES/chainnote.po`）。Markdown 文件（含其 Source 模式）、Markdown 围栏代码块、未识别扩展名、未保存 `Untitled` 与所有文件的 Wysiwyg 模式不着色；只读文本（含非 UTF-8 只读文档）仍可着色且只读约束不变。语言识别只按路径扩展名、ASCII 大小写不敏感，另存为/重命名后按新路径重新识别。首批固定扩展名为 `.rs`、`.py`、`.js`/`.jsx`、`.ts`/`.tsx`、`.json`/`.jsonc`、`.toml`、`.yaml`/`.yml`、`.sh`/`.bash`、`.c`/`.h`、`.cc`/`.cpp`/`.hpp`、`.go`、`.java`、`.sql`、`.css`。
2. **唯一声明式规则引擎**：`src/core/syntax/grammar.rs` 实现通用规则编译与状态机，`src/core/syntax/rules.rs` 只保存各语言的声明式规则/状态数据，`src/core/syntax/mod.rs` 提供语言识别、scope、分段与 API。规则按有序优先级匹配单个位置，使用仓库已有 `regex` 依赖（不新增依赖）编译为每状态一个组合正则；支持 `begin`/`end` 状态与固定容量状态栈（8 帧）、跨行持续与单行自动弹出、嵌套 `begin`（如 Rust 块注释）通过深度计数实现、状态子规则、每行 `while` 守卫（如 YAML 块标量仅缩进行继续）、规则列表 `include` 复用（数字等共享规则）、捕获分组（整段/分组映射到 scope，按最具体捕获覆盖整段基类）、规则优先级按声明顺序（后声明规则不覆盖先匹配规则）以及未匹配字符按 Plain（根）或状态内容 scope 填充。
3. **Heredoc 与动态分隔符**：Shell heredoc 通过捕获分隔符并在状态帧中保存 FNV-1a 哈希与 `<<-` 去制表符标志，`begin` 行余下部分继续按原语言扫描，下一行起进入 heredoc 状态直到匹配分隔符行。不复制按语言的扫描循环；新增语言只增加规则数据。不复用外部开源语法定义或第三方语法包，不新增第三方依赖，不联网、不启动外部进程。
4. **scope 类别与主题映射**：`SyntaxKind` 覆盖 Plain、注释族（`Comment`、`CommentLine`、`CommentBlock`、`CommentDoc`）、关键字族（`Keyword`、`KeywordControl`、`KeywordDeclaration`、`KeywordImport`）、字符串族（`String`、`StringEscape`、`StringTemplate`、`StringRaw`、`Heredoc`）、`Number`、`Constant`、类型族（`Type`、`Class`、`Interface`、`Enum`、`TypeParameter`、`BuiltinType`）、函数族（`Function`、`FunctionDeclaration`、`Method`、`MethodDeclaration`、`Constructor`）、成员族（`Property`、`Field`）、变量/参数（`Variable`、`Parameter`）、装饰器/属性/注解（`Decorator`、`Attribute`、`Annotation`）、运算符/标点（`Operator`、`Punctuation`）与 SQL/CSS 类别（`SqlKeyword`、`SqlFunction`、`CssProperty`、`CssSelector`、`CssValue`、`CssUnit`、`CssAtRule`）。`ui/theme.slint` 明/暗成对提供 40 个 `syntax-*` token，`ui/app-window.slint::syntax-color` 只按类别码选择 token，UI 不含字面颜色；所有 `syntax-*` 与 `editor-background` 的对比度 ≥ 4.5:1，`tests/m9_theme.rs` 与 `tests/p4_syntax_highlighting.rs` 检查。旧五类 token 保留并被通用/基础类别复用。
5. **显示层按需计算与跨行状态缓存**：`WysiwygLayout::build_source` 仍只产生每行单段无样式 span；语法分段只在显示层构建可见 Source 行 DTO 时计算，不写入行模型，不进入编辑、撤销/历史、IME、查找或保存路径，不建立全文 token 或样式缓存。跨行状态为 `SyntaxState`（固定 8 帧，每帧仅含状态 id、嵌套深度与 heredoc 辅助字段，不保存文本、token 或样式）；显示层 `SourceSyntaxScan` 每 64 个源码行保存一个起始状态检查点，仅随可见行请求懒填充，顺序滚动使用游标状态直接前进，随机跳转从最近检查点向后扫描中间行；检查点数量与文档行数/64 成正比且远小于 1 MB/10 MB 文本，内存有界、紧凑。
6. **状态失效**：重置/重载/rewrap/标签或文档切换/路径或语言变化清空检查点；本地编辑只保留起始行不晚于被编辑源码行的检查点并从该行起失效，后续可见行按需重扫；光标/滚动/选区/活动行标记显隐等不改变行文本的布局更新保留检查点。单行结果仍只缓存最后渲染行，避免整篇文档分段缓存。
7. **分段不变量**：每行返回分段连续、无重叠、覆盖整行且边界落在 UTF-8 字符边界；空行无分段；拼接逐字节等于原文。未识别或普通文本保持 Plain；CJK/emoji/多行状态不越界、不崩溃。
8. **性能与验证**：沿用 `doc/verification.md` 第 7 节口径：10 MB 代码文件打开、按键到屏幕 p95、滚动绘制成本与工作集峰值不回归；性能基准见该文件 7.2。自动化验收见 P4 文档；定向测试为 `cargo test --test p4_syntax_highlighting`、`tests/m9_theme.rs`、`tests/m8_5_ui_theme.rs`、`tests/m9_settings.rs`、`tests/i18n_catalog.rs`、`tests/wysiwyg_editing.rs`、`tests/p15_non_utf8_readonly.rs`、`tests/p9_non_markdown_source.rs`、`tests/p22_refresh_document.rs` 与通用门禁。

## 3. 规则边界

- 规则实现目标为 VS Code 默认基础高亮层次，不追求完整 TextMate/VS Code 语法兼容或主题逐色复刻；不实现模式外部引用、注入语法、主题引擎或扩展市场。
- 不做语义分析、类型推断、跨文件分析、LSP、补全、诊断、格式化；函数/方法/属性/字段、类型/类、变量/参数、声明/调用区分来自规则与上下文启发式。
- 不解析模板插值内部表达式或嵌套语言（模板整体按模板字符串着色，转义单独标记）；Python 文档字符串按字符串处理；heredoc 支持 `<<`/`<<-` 与引号/标识符分隔符，C++ raw 字符串支持 `R"(...)"` 空分隔符形式，Rust raw 字符串支持 0–3 个 `#`。
- Markdown 源模式、Markdown 围栏代码块、Wysiwyg 与非代码扩展名保持不着色。

## 4. 后果

- 用户获得与 VS Code 默认基础高亮同层的跨行与更细 scope 着色，编辑/IME/只读/保存/大文档行为与 ADR-0030 一致。
- 新语言只需扩展规则数据；不增加扫描算法副本、外部运行时或依赖。
- 已知限制（启发式 scope、模板插值、raw 分隔符范围、heredoc 分隔符字符集、逐行状态检查点等）写入 `doc/known-limitations.md`；用户说明写入 `doc/user-guide.md`；路标状态与验证记录以 `doc/roadmap.md` 与 `doc/verification.md` 为准。
