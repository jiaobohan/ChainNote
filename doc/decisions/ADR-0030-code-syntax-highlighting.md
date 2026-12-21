# ADR-0030：代码文件 Source 模式行内语法高亮（P4）

| 项目 | 内容 |
| --- | --- |
| 状态 | **accepted** |
| 日期 | 2026-12-20 |
| 关联路标 | [P4 非 Markdown 代码文件源码模式简单语法高亮](../milestones/P4-code-syntax-highlighting.md) |
| 关联决策 | ADR-0004（G5 复审对象）、ADR-0005、ADR-0006、ADR-0008、ADR-0026、ADR-0017、ADR-0031（扩展范围与声明式规则/跨行状态） |

## 1. 背景

ADR-0004 在 M6 时期否决源码高亮，核心理由是原生 `TextInput` 只能整段单色、`StyledText` 只读、`TextEdit` 缺少字节级光标/选区，而覆盖层方案无法保证字体、折行、滚动、光标与 IME 的像素同步。该结论基于当时的原生输入控件。

W1 落地自定义富文本行模型（ADR-0006），Source 复用同一 `ListView`/lazy 行模型（ADR-0008），P14 进一步改为分块行存储且行宽与光标几何由文本列数决定、不依赖样式分段（ADR-0026）；渲染层已支持同一行按样式拆分为多个文本段。P9 让非 Markdown 文本文件默认以 Source 打开。因此 G5 的原否决理由对“代码文件 Source 模式行内着色”不再成立，P4 在现有架构内可仅通过显示层分段实现，不改变编辑、历史、IME 与保存路径。

## 2. 决策

1. 只对非 Markdown 代码文件的 Source 模式开启简单语法高亮，默认开启，不新增快捷键、状态栏指示或界面文案（扩展后的设置开关见 ADR-0031）；Markdown 文件（含其 Source 模式）与所有文件的 Wysiwyg 模式保持现有行为；只读文本（含非 UTF-8 只读文本）仍可着色且保持只读约束。
2. 语言识别只按当前路径的扩展名，ASCII 大小写不敏感，不探测文件内容；未保存 `Untitled` 与未知扩展名不着色；另存为/重命名后由新路径重新识别。首批固定扩展名为：`.rs`（Rust）、`.py`（Python）、`.js`/`.jsx`（JavaScript）、`.ts`/`.tsx`（TypeScript）、`.json`（JSON）、`.jsonc`（JSONC）、`.toml`（TOML）、`.yaml`/`.yml`（YAML）、`.sh`/`.bash`（Shell）、`.c`/`.h`（C）、`.cc`/`.cpp`/`.hpp`（C++）、`.go`（Go）、`.java`（Java）、`.sql`（SQL）、`.css`（CSS）。
3. 词法规则与语言表放在 `core::syntax`，不访问文件系统、不依赖 Slint；一个按行扫描的通用扫描器驱动按语言配置的规则表，不按语言复制扫描算法。类别限定为注释、关键字、字符串、数字、常量与普通文本；只做行内规则，不跟踪跨行状态，不处理多行注释、多行字符串与 heredoc 的跨行内容（未闭合的起始行、块注释/字符串标记与 Shell heredoc 起始行余下部分保持普通文本）；不做语义分析、补全、诊断、格式化或正则/宏语言级解析。
4. 着色只在显示层构建可见行 DTO 时计算：`WysiwygLayout::build_source` 保持每行单一无样式 span，`ui_bridge` 在 Slint 行模型按需构建某条可见行时调用 `core::syntax::highlight_line`，仅保留单行临时缓存并在文本、布局或路径变化时清空，不建立整篇文档的着色缓存，不进入编辑、撤销/历史、IME、搜索或保存路径。分段必须连续、无重叠、覆盖整行且边界落在 UTF-8 字符边界；未识别的行保持单段普通文本。
5. 颜色只存在于 `ui/theme.slint`：明/暗调色板成对新增 `syntax-comment`、`syntax-keyword`、`syntax-string`、`syntax-number`、`syntax-constant`，均满足与 `editor-background` 的对比度要求（≥ 4.5:1）；Slint 行 span 只携带类别码并由 `syntax-color(...)` 映射到主题 token，UI 不复制扫描逻辑也不含字面颜色。
6. 不新增第三方依赖，不联网，不启动外部进程，不引入 tree-sitter/syntect/LSP 等外部引擎或 C 依赖。性能口径沿用 `doc/verification.md` 第 7 节：10 MB 代码文件打开、按键到屏幕延迟与工作集峰值不回归；只计算可见行，不改变 Source 行模型的存储与几何。

## 3. 范围外

- Markdown 源文件（含 `.md` 的 Source 模式）与 Wysiwyg 围栏代码块的语法着色。
- 跨行词法状态、语义高亮、LSP、语言服务器、自动补全、诊断、格式化与外部语法引擎。
- 非 Markdown 文件在 Wysiwyg 模式的行为、Source/Wysiwyg 默认模式与 P9 设置的变化。
- 语言选择 UI、设置项、快捷键、状态栏指示与 i18n 文案。

## 4. 后果

- G5 对“代码文件 Source 模式行内着色”的可行性结论更新为本 ADR；ADR-0004 保留为 M6 原生控件时期的验证记录，不恢复 M6 对 Markdown 源码高亮的范围。
- 用户获得常见代码文件的简单只读/编辑态着色，且不改变任何字节、行模型坐标、选区、软换行、查找、撤销/重做、IME 与保存行为。
- 已知边界：不处理跨行结构（多行注释、多行字符串、heredoc 的跨行内容）；不支持的语言、Markdown 源模式与 Wysiwyg 不着色；无内容探测。上述边界写入 `doc/known-limitations.md`，用户说明写入 `doc/user-guide.md`。
- 验收项与定向测试见 [P4 文档](../milestones/P4-code-syntax-highlighting.md)；主题静态检查与对比度断言由 `tests/m9_theme.rs` 与 `tests/p4_syntax_highlighting.rs` 覆盖。
