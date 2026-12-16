# P13 删除最后子节点时还原文件节点

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成（2026-12-16 验收通过） |
| 目标版本 | v1.0 后候选（不阻塞当前 v1.0 发布收尾） |
| 依赖 | M10.9（文件节点提升）、P12（节点变更引用同步与旧路径回退）、ADR-0013/ADR-0020 |
| 关联决策 | [ADR-0021](../decisions/ADR-0021-folder-demotion.md) |

## 1. 目标

删除文件夹节点的最后一个直接子节点后，自动把该文件夹的隐藏笔记 `foo/.foo.md` 还原为同级 `foo.md` 并删除空的 `foo/` 目录；同时同步文档内相对引用、打开标签、最近文件/会话与旧目录链接的兼容解析。

## 2. 范围

包含：

- 删除节点确认后对父目录尝试还原：工作区内非根目录、目录内只剩隐藏文件夹笔记、隐藏笔记为普通文件、同级 `<folder>.md` 不存在；
- 隐藏笔记路径改为 `<folder>.md`，相对引用按新目录重写（提升逆过程），保留 BOM/原换行风格；非法 UTF-8/读取失败保持原字节；原子写失败回滚移动；
- 打开标签同步：干净保持干净与历史，脏保持脏并重写未保存文本，磁盘版本戳刷新，活动标签重建；
- 旧链接回退解析：`foo`、`foo/`、`foo/.foo.md` 在直接路径缺失时解析到 `foo.md`，保留 fragment，直接路径优先；链接对话框、打开链接与标题建议共用；
- 还原失败时删除仍成功并显示警告；用户文档、已知限制、翻译、ADR/路标/证据同步。

不包含：

- 目录内仍有附件/子目录/其他文件或同级 `foo.md` 冲突时的递归合并；
- 工作区根节点还原、`.markdown` 扩展名恢复、空白隐藏笔记恢复；
- 重命名/拖拽移动引用迁移、全工作区其他文档源码改写；
- 系统回收站恢复时的自动合并或应用级撤销删除。

## 3. 验收项

| 编号 | 验收内容 | 自动化 |
| --- | --- | --- |
| P13-AC1 | 目录仅剩隐藏笔记时还原为 `<folder>.md` 并删除目录；文档内相对链接/图片/引用式定义按父目录重写，BOM/CRLF 保持 | `file_ops`、`reference_sync`、`p13_folder_demotion` |
| P13-AC2 | 工作区根、目录内有其他子节点/附件/隐藏文件、隐藏笔记缺失、同级 `foo.md` 已存在时保持文件夹不变，目标文件不被覆盖 | `file_ops` |
| P13-AC3 | 非法 UTF-8 隐藏笔记保持原字节并完成移动；目录树与活动标签同步，打开标签干净/脏状态与历史保持一致 | `file_ops`、`p13_folder_demotion` |
| P13-AC4 | 直接路径缺失时旧目录链接 `foo`、`foo/` 与旧隐藏笔记链接 `foo/.foo.md` 回退到 `foo.md` 并保留 fragment；直接目录/文件存在时优先；扩展名不匹配的回退不发生 | `link_service`、`p13_folder_demotion` |
| P13-AC5 | 删除流程接入还原同步：`rename_paths` + `sync_node_move_references`、树刷新、活动标签重建、恢复快照/会话保存；还原失败显示警告且删除结果保留 | `p13_folder_demotion`、静态 UI 接线检查 |
| P13-AC6 | 用户文档与已知限制同步说明还原条件、回退解析与边界；新增警告文案具备 zh_CN 翻译；ADR/路标/证据入口更新 | `i18n_catalog`、`m9_package_docs`、文档检查 |
| P13-AC7 | `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets`、`cargo build --release` 通过 | 门禁 |
| P13-AC8 | GUI 手工：有内容文件提升后删除最后一个子节点还原 `foo.md` 且旧链接/打开标签可用；有附件或同级 `foo.md` 冲突时不还原；工作区根不还原 | 手工 |

## 4. 验证命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

定向测试：

```bash
cargo test --lib file_ops
cargo test --lib link_service
cargo test --lib reference_sync
cargo test --test p12_node_reference_sync
cargo test --test p13_folder_demotion
```

## 5. 手工验收脚本

准备：临时工作区放置 `foo.md`（含 `[other](other.md)`、`![img](assets/a.png)` 与引用式定义）、`other.md`、`assets/a.png`、`other2.md`（含 `[folder](foo)` 与 `[hidden](foo/.foo.md)`）。

1. 在文件树对 `foo` 新建子节点 `child`：断言提升为 `foo/.foo.md` 与 `foo/child.md`，`foo` 内引用改写为 `../` 形式。
2. 保持 `foo/.foo.md` 标签打开，删除 `foo/child.md`：断言 `foo/` 目录消失、同级 `foo.md` 恢复、`foo.md` 内引用恢复为相对父目录写法；打开的标签路径/正文同步且干净状态保持；撤销一次可还原引用并变脏，重做恢复干净。
3. 在 `other.md` 点击 `foo.md`、`other2.md` 点击 `[folder](foo)` 与 `[hidden](foo/.foo.md)`：断言均打开恢复后的 `foo.md` 并保留 fragment；在链接地址框输入 `foo#` 时标题建议来自 `foo.md`。
4. 再次提升 `foo.md` 并创建 `child`，在 `foo/` 内放置附件 `assets/a.png` 后删除 `child`：断言仍保持文件夹结构，不还原。
5. 再次准备只含隐藏笔记的 `foo/` 与同级 `foo.md` 冲突文件：删除最后子节点后断言保留文件夹且冲突文件未被覆盖。
6. 对工作区根的子节点执行删除：断言根目录不还原为同级文件。
7. 隐藏笔记打开且为脏状态时删除最后子节点：断言未保存文本一并重写、标签保持脏状态，保存不弹出外部修改冲突。

## 6. 证据

自动化与门禁结果见 [`doc/evidence/README.md#p13`](../evidence/README.md#p13)。P13-AC8 已由项目所有者于 2026-12-16 手工验收通过（无截图，按验收脚本目视确认）。
