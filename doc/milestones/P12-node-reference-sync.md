# P12 节点提升引用同步与回退解析

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-16） |
| 目标版本 | v1.0 后候选（不阻塞当前 v1.0 发布收尾） |
| 依赖 | M10.9（文件节点提升）、P1/P2（本地链接与标题锚点）、ADR-0013 |
| 关联决策 | [ADR-0020](../decisions/ADR-0020-node-reference-sync.md) |

## 1. 目标

为 Markdown 文件节点首次创建子节点并提升为文件夹节点时，同步改写被提升文档自身的相对本地引用（链接、图片、引用式定义），使目标在新位置继续解析到同一文件；其他文档中指向旧 `foo.md`/`foo.markdown` 的链接在不改源码的前提下回退解析到 `foo/.foo.md`。

## 2. 范围

包含：

- 被提升文档内联链接、内联图片、引用式定义 destination 的词法重锚定，保留 fragment、title、尖括号与其余字节；
- 自引用旧路径映射到新隐藏笔记、指向新文档目录的链接映射为 `.`/`./`、已有文件夹采纳场景中去掉新目录前缀；
- 外部 URL、纯锚点、绝对/驱动器/UNC/设备路径、scheme 路径、代码块、行内代码、原始 HTML 与 front matter 不改写；
- 通过 `file_service::read`/`write_atomic` 保留 BOM 与原换行风格；非法 UTF-8/读取失败的文件保持原字节继续提升；原子写失败回滚本次子节点与移动；
- 打开标签在提升后同步正文：干净标签保持干净与历史，脏标签保留未保存文本并重写其中相对引用，磁盘版本戳同步；
- 本地链接解析在直接路径不存在时回退尝试 `<stem>/.<stem>.md`，打开链接与标题建议共用同一解析；
- 用户文档、已知限制、翻译与路标同步。

不包含：

- 全工作区扫描或改写其他 Markdown 文件的源码；
- 重命名、拖拽移动与删除子节点反向降级时的引用同步；
- 绝对路径、代码块、HTML、front matter 内的相对引用改写；
- 外部工具中的旧链接兼容、文件监视或工作区级事务日志。

## 3. 验收项

| 编号 | 验收内容 | 验证方式 |
| --- | --- | --- |
| P12-AC1 | 提升后内联链接、内联图片与引用式定义相对引用重锚定到同一目标，fragment/title/尖括号/CRLF/BOM 保持 | `p12_node_reference_sync`、`reference_sync`、`file_ops`、`markdown::rewrite` |
| P12-AC2 | 自身旧路径映射到新隐藏笔记；已有文件夹采纳场景正确去掉目录前缀；外部 URL、锚点、绝对/设备/UNC 路径与代码/HTML/front matter 不改写 | `reference_sync`、`file_ops` |
| P12-AC3 | 提升后打开标签同步：干净标签保持干净且历史可继续撤销/重做；脏标签重写未保存文本并保持脏状态，保存不误报外部修改；磁盘版本戳刷新 | `p12_node_reference_sync` |
| P12-AC4 | 非法 UTF-8 文件提升保持原字节并成功创建子节点；`file_service` 写入沿用原 BOM/换行风格 | `file_ops`、`p12_node_reference_sync` |
| P12-AC5 | 其他文档的 `foo.md`/`foo.markdown` 在直接路径缺失时回退到 `foo/.foo.md` 并保留 fragment；直接文件存在时优先；隐藏笔记缺失时仍报 Missing；非 Markdown 附件不回退；标题建议使用同一解析 | `link_service`、`ui_bridge::wysiwyg`、`p12_node_reference_sync` |
| P12-AC6 | 用户文档与已知限制同步描述新行为与边界；新增用户可见文案具备 zh_CN 翻译；ADR/路标/已知限制更新 | `i18n_catalog`、`m9_package_docs` |
| P12-AC7 | `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`、`cargo build --release` 通过 | `scripts/check.ps1`、`scripts/check.sh` |
| P12-AC8 | 创建子节点后原文档标签/磁盘引用仍可打开；其他文档旧链接点击与标题建议回退到隐藏笔记 | `p12_node_reference_sync`、`link_service`、`chainnote` 的 `suggestion_target` |

## 4. 验证命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

定向测试：

```bash
cargo test --lib rewrite
cargo test --lib reference_sync
cargo test --lib file_ops
cargo test --lib link_service
cargo test --test p12_node_reference_sync
cargo test --bin chainnote suggestion_target
```

## 5. 自动化测试

自动化测试与门禁仍需执行；每个验收项对应第 3 节的测试或门禁命令。
