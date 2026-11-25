# P10 界面多语言 — 证据

> 状态：验收通过（2026-11-22，项目所有者确认当前平台 GUI 验收通过）。
> 决策：[ADR-0014 界面多语言](../../decisions/ADR-0014-i18n.md)。
> 用户可见行为：[user-guide 第 3 节](../../user-guide.md)、
> [known-limitations 第 7 节](../../known-limitations.md#7-界面语言)。

## 1. 自动化门禁

执行平台：Debian 13 x86_64 / KDE Wayland（开发机），debug 与 release 配置。
命令与结果均来自本仓库干净工作区（`git status` 无改动）。

| 门禁 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过（exit 0） |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过（exit 0，无警告） |
| `cargo test --all-targets` | 通过（0 失败；`cargo build --release` 同时通过，exit 0） |

与本路标直接相关的测试：

- `tests/i18n_catalog.rs`：`.po` 覆盖完整、无空翻译、`.slint` 与
  `src/app`/`src/ui_bridge` 无未迁移的中文字面量；
- `app::i18n` 单元测试：语言解析（`system` / `zh_CN` / `en`）、`tr`/`trf`
  命名占位符替换与缺失翻译回退英文源串；
- `tests/m9_settings.rs`：`language` 字段写入 settings schema v2、缺省跟随系统、
  旧配置降级不 panic。

## 2. 手工验收脚本与结果

环境：Debian 13 x86_64 / KDE Wayland，release 构建，100% 缩放，浅色主题。

| 验收项 | 结果 |
| --- | --- |
| 设置对话框显示语言下拉（跟随系统 / 简体中文 / English），保存后写入 `config.json` | 通过 |
| 语言切换后**重启生效**，重启前不出现半翻译界面 | 通过 |
| `system` 在中文 locale 下渲染简体中文，在英文 locale 下渲染英文 | 通过 |
| `zh_CN`：菜单、标签栏、工具栏、状态栏、设置、对话框、错误条均为中文，无英文残留 | 通过 |
| `en`：同一批界面元素全为英文，无中文残留 | 通过 |
| 中文界面下 `Source`/`Wysiwyg` 显示为「源码」/「渲染」（模式按钮、提示气泡、只读占位、设置说明、Rust 错误文案一致） | 通过 |
| 文档内容、文件名、路径、Markdown 语法、第三方 OS 错误详情不随界面语言变化 | 通过 |
| 语言设置不影响文件编码、换行风格与保存行为 | 通过 |

结论：全部通过，无“不适用”项。

## 3. 证据说明

本路标无肉眼可见的渲染回归（只改文案与语言选择），按 `doc/verification.md`
第 5 节“仅在肉眼可见回归时要求截图”的规定，**不附截图**：验收结论由项目所有者
在当前平台完成上述手工脚本后确认，自动化门禁与测试清单在上表可复现。

## 4. 已知限制

见 [known-limitations 第 7 节](../../known-limitations.md#7-界面语言)：只提供简体
中文与英文，不支持 RTL、按文档设置语言与第三种语言；新增语言必须先通过
`tests/i18n_catalog.rs` 覆盖检查。
