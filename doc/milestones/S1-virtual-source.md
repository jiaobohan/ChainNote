# S1 Source 模式虚拟化

| 项目 | 内容 |
| --- | --- |
| 状态 | **已完成**（2026-11-22 项目所有者当前平台 GUI/IME 手工验收通过；无肉眼可见回归，未附截图） |
| 阶段 | v1.0 |
| 依赖 | W1、W2、W3 |
| 验收方式 | 核心/控制器测试 + Windows GUI 冒烟 + 真实 IME 手工复核 |
| 关联决策 | ADR-0008（Source 复用 Wysiwyg 虚拟化行模型） |

> **实现记录（2026-11-12）**：Source 已从 500 行原生 `TextInput` 切换为
> `WysiwygLayout::build_source` + `WysiwygRowsModel` + 共享 `ListView`/隐藏 IME
> 输入。Source 不再显示窗口化提示；全文选择/复制、跨行拖选、软换行、查找、
> 撤销/重做和模式切换已通过 Windows GUI 冒烟。Source plain 行使用 `text-top = 0`、
> 光标高 `1.2 × font_size`（跨行高）、宽度 1 px；
> 字体度量变化会同时重建 Source（修复光标偏高/偏右/进入字符的问题）。
> 真实微软拼音组合/提交/取消仍需项目所有者复核。

## 1. 目标

让 Source 模式与 Wysiwyg 共用同一套“全文档模型 + 视口虚拟化”编辑面：

- 大文档 Source 不再出现 500 行窗口提示；
- 全选/复制/剪切/粘贴作用于完整文档；
- 保留 Source 的精确 Markdown 字节、原生键位语义、软换行与横向滚动；
- 保持控制器为唯一事实来源，保存/撤销/查找/大纲/会话不产生第二份状态。

## 2. 范围

### 2.1 包含

- `WysiwygLayout::build_source`：每源行一个 plain row，所有 Markdown 标记可见；
- 复用 `WysiwygRowsModel`、`ListView`、隐藏 IME 输入、光标/选区/命中/滚动几何；
- Source 专用键位：字面 Enter、普通 Backspace/Delete、共享应用快捷键；
- 全文 `Ctrl+A`、跨行拖选、复制/剪切/粘贴；
- `theme.word_wrap` 软换行与关闭后的单行横向滚动；
- 制表符按 4 空格绘制、文档保留 `\t`；
- 移除旧 Source 原生 pane 与窗口化提示；控制器窗口代码保留给旧测试/会话。

### 2.2 不包含

- Source 语法高亮（M6 已取消）；
- 行内图片/HTML 的 Source 富文本化；
- 更换 Wysiwyg 的富文本布局或 Markdown 解析器；
- 打包、CI、三平台安装验收（仍按 M9 范围暂缓）。

## 3. 验收标准

| 编号 | 标准 |
| --- | --- |
| S1-AC1 | 超过 500 行的 Source 文档不显示窗口化提示；无“上一窗/下一窗”按钮 |
| S1-AC2 | 20k 词/约 1 MB Source 文档可打开；普通输入走增量布局，1 MB 行模型构建与编辑有 release 性能记录 |
| S1-AC3 | `Ctrl+A` 选择完整文档；跨行拖选/复制得到精确 Markdown 源字节；剪切/粘贴/撤销一致 |
| S1-AC4 | Source/Wysiwyg 切换不改变文本、光标、脏状态、历史或保存点 |
| S1-AC5 | 800×600、150%/200% 下软换行可读；关闭自动换行后单行横向滚动 |
| S1-AC6 | 查找/替换、撤销/重做、大纲跳转、会话恢复在 Source 正常 |
| S1-AC7 | 真实微软拼音：组合输入、候选窗跟随、提交/取消不丢字（手工） |
| S1-AC8 | fmt/clippy/test/build release 门禁通过；Source core/bridge 测试覆盖 plain row、软换行、增量编辑与选区几何 |

## 4. 证据要求

- `doc/evidence/S1-virtual-source/README.md`；
- Source 初始视图、跨行选择、全文选择、800×600 软换行、搜索、模式切换、
  制表符截图；
- release 下 `source_1mb_build_and_incremental_edit` 性能输出；
- `scripts/check.ps1` 质量门禁日志；
- 真实微软拼音复核记录（待补）。
