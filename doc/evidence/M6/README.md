# M6 G5 验证：语法高亮可行性

- 状态：**验证完成；M6 已由 ADR-0005 取消（WYSIWYG 主目标）**
- 日期：2026-11-02
- 平台/工具链：Windows 11 x64，Rust 1.99.1，Slint 1.18.1
- 关联：`doc/milestones/M6-syntax-highlighting.md`、`ADR-0001`、`ADR-0004`、`ADR-0005`
- 结论摘要：**原生 `TextInput` 无法做行内 token 着色；覆盖层被 M6/ADR-0001 明确拒绝；
  自定义编辑器成本过高且与最终 WYSIWYG 方向可能重复。建议按 C 降级 M6。**

## 1. 验证问题

M6 只允许在以下条件同时满足时进入实现：

1. 能按 token 改变源码区局部文字颜色；
2. 光标、选择、复制/粘贴、IME、撤销/重做、滚动、查找不退化；
3. 高亮不改变文本/脏状态/历史；
4. 大文档增量着色可接受。

## 2. Slint 1.18.1 能力审计

原始审计输出见 [`g5-api-audit.txt`](g5-api-audit.txt)。

### 2.1 `TextInput`

`TextInput` 的编辑相关 API（`i-slint-compiler` 1.18.1 `builtin_elements.rs`）：

```text
in-out property <string> text;
in property <brush> color;                  // 整段文字一个颜色
in property <color> selection-foreground-color;
in property <color> selection-background-color;
out property <int> cursor-position-byte-offset;
out property <int> anchor-position-byte-offset;
out property <bool> has-focus;
callback edited;
callback cursor-position-changed(position: Point);
callback key-pressed(event: KeyEvent) -> EventResult;
function set-selection-offsets(anchor: int, focus: int);
function cut();
function copy();
function paste();
```

结论：

- `text` 是纯 `string`，没有 `styled-text`、span 或样式范围属性；
- `color` 是**整段文字颜色**，不能按 token 分段；
- 没有逐字符/逐 span 的渲染 API；
- 选择、光标、IME、剪贴板、原生滚动都依赖这个控件，不能简单替换成只读 `StyledText`。

### 2.2 `StyledText`

`StyledText` 的能力（同一 Slint 版本）：

```text
in property <styled-text> text;
in property <brush> default-color;
in property <string> default-font-family;
in property <length> default-font-size;
in property <color> link-color;
callback link-clicked(link: string);
```

结论：

- 可以按 Markdown/HTML 子集着色，但**只读**；
- 没有光标、选择、编辑、IME、剪贴板、撤销接口；
- 不能作为源码编辑器，只能作为预览或覆盖层。

### 2.3 `TextEdit`

ADR-0001 §3.2 已记录：`TextEdit` 不暴露 `cursor-position-byte-offset` /
`anchor-position-byte-offset`，无法满足 M3 的 `Ln/Col`/选区状态；同样不支持行内 token
着色。当前 M3/M4/M5 使用的 `TextInput` 是唯一能读取字节偏移的原生编辑控件。

## 3. 方案评估

| 方案 | 能否着色 | 编辑能力 | 结论 |
| --- | --- | --- | --- |
| A. 原生 `TextInput` + 颜色 | ❌ 只能整段颜色 | 保持现状 | **不可行** |
| B. 透明 `TextInput` + `StyledText` 覆盖层 | ✅ 理论可行 | 需要像素级同步字体、换行、滚动、光标、选区、IME | **拒绝**：M6 §3/ADR-0001 §3.2 已明确禁止无证据的脆弱覆盖层；Slint 未提供文本布局/行高/字形位置同步 API |
| C. 完整自定义编辑器 | ✅ | 需重做光标、选择、滚动、IME、剪贴板、可访问性 | **成本过高**：Slint 不暴露文本排版 API；独立项目级工作量；与最终 WYSIWYG 方向可能重复 |
| D. 降级/推迟高亮 | — | 保留经过 M3/M4/M5 验证的编辑器 | **推荐**：不阻塞 v0.2；WYSIWYG M5.5 再评估 |

补充：`cursor-position-changed(Point)` 只能提供光标位置，不能提供每行字形/换行位置；
仅有它不足以让覆盖层与 `TextInput` 在多行、折行、滚动、缩放、IME 组合输入时稳定对齐。

## 4. 已有证据

- ADR-0001 §3.2：`TextInput` 行内 token 着色 = **不支持**；`StyledText` 行内着色 =
  支持（只读演示）；
- `doc/evidence/M2/source-editor.png`：`TextEdit` + `StyledText` 5 色演示，
  但不是可编辑的高亮编辑器；
- M3/M4/M5 已验证当前 `TextInput` 窗口化编辑器的选择、IME、复制/粘贴、撤销/重做、
  查找和预览；替换它需要重新验收全部 M3/M4 能力。

## 5. 结论与建议

**G5 对原生编辑器不通过。** 原推荐 C；2026-11-02 产品所有者将 WYSIWYG 提升为主目标后，M6 直接取消（ADR-0005），源码高亮转为后续实验 P4。

- M6 不进入实现；源码语法高亮改为后续实验 P4；
- M7 大纲/格式化/字数统计继续使用当前编辑器（roadmap 已允许 M6 降级时 M7 先行）；
- 跨窗选择/复制继续作为当前窗口化编辑器的已知限制，待 WYSIWYG 架构重评；
- 若项目所有者坚持 v0.2 必须高亮，需要单独立项“自定义编辑器”，先补
  IME/选择/滚动/剪贴板/可访问性 ADR 与里程碑，不从 M6 静默扩范围；
- WYSIWYG M5.5 启动时重新评估：若新的编辑架构自带文本渲染/布局，可同时解决源码高亮和
  WYSIWYG，避免现在重复投入。

## 6. 复现检查

```powershell
# 查看 Slint 1.18.1 内置控件 API（路径随 cargo registry 变化）
slint_src = "$env:USERPROFILE\.cargo\registry\src\*\i-slint-compiler-1.18.1\builtin_elements.rs"
Select-String -Path $slint_src -Pattern "item! \{ TextInput|item! \{ StyledTextItem"
```

实现验证不涉及 ChainNote 代码改动；M3/M4/M5 的编辑能力证据仍有效。
