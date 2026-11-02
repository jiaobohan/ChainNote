# M1 文档核心与文件读写

| 项目 | 内容 |
| --- | --- |
| 状态 | 已完成 |
| 阶段 | v0.1 / MVP |
| 依赖 | M0 |
| 规模 | M（4–6 人日） |
| 验收方式 | 自动化测试，无 GUI（三平台 CI 暂缓） |
| 关联决策 | G3 保存策略 |

> 完成日期：2026-11-02。Windows 本地验收证据见
> [../evidence/M1/README.md](../evidence/M1/README.md)；G3 决策见
> [../decisions/ADR-0003-atomic-save.md](../decisions/ADR-0003-atomic-save.md)。
> 三平台 CI 已按 2026-11-02 范围变更暂缓（M1-AC10），M9 前补齐。

## 1. 目标

实现一个不依赖 Slint、可 headless 测试的文档模型和文件服务：

- 能安全地读取 UTF-8 文本文件；
- 能在内存中维护文本、路径、换行符、BOM 和脏状态；
- 能在 Windows、macOS、Linux 上原子保存，失败时绝不破坏原文件；
- 提供准确的行列/字节偏移换算，供后续光标和状态栏使用。

本路标结束时，即使没有 GUI，也能通过 headless 测试证明文件层是可靠的；三平台复跑暂缓，M9 前补齐。

## 2. 独立验收边界

- 只依赖：M0；
- 不依赖：M2 及以后；
- 可单独演示：用测试打开/保存 fixtures 中的 LF、CRLF、BOM、中文、emoji 文件，验证内容与字节级行为；
- 不验收：窗口、编辑交互、撤销、预览。

## 3. 范围

### 3.1 包含

- UTF-8 读取与校验；
- BOM 识别、剥离与按原样写回；
- LF/CRLF 检测、内部归一化与保存策略；
- 文档脏状态（基于 revision）；
- 原子保存与失败保护；
- 类型化文件错误；
- 行/列与 UTF-8 字节偏移换算；
- 文件系统集成测试与临时目录清理；
- 三平台文件行为测试计划（当前执行 Windows，macOS/Linux 暂缓至 M9 前）。

### 3.2 不包含

- 编码选择器（GBK、UTF-16 等）；
- 自动检测外部文件修改；
- 文件监视、热重载；
- 自动保存/恢复（M8）；
- 大文件 rope/增量存储（M9 视性能再定）；
- 撤销历史（M4）；
- 文件名/标题展示策略（M3）；
- 配置/会话/恢复目录定位（M8，由 `app::platform` 负责）。

## 4. 行为规范

### 4.1 文本与编码

| 场景 | 行为 |
| --- | --- |
| 合法 UTF-8 | 正常读取 |
| UTF-8 BOM 开头 | 剥离 BOM 后作为正文；记录 `has_bom = true` |
| 非法 UTF-8 | 返回 `InvalidUtf8`，包含字节偏移；不修改当前文档 |
| 空文件 | 空文档，`revision = 0`，不脏 |
| 文件不存在 | `NotFound` |
| 路径是目录 | `IsDirectory` / `Io` 类型化错误 |
| 权限不足 | `PermissionDenied`，保留底层错误信息 |
| 非 UTF-8 路径 | 使用 `PathBuf`/`OsString` 传递；UI 展示时可 lossy，但不得丢路径 |

内部文本统一使用 `\n`。读取时：

- 将 `\r\n` 归一化为 `\n`；
- 将孤立的 `\r` 归一化为 `\n`；
- 记录原始换行风格。

### 4.2 换行符策略

| 检测结果 | 保存时使用 | 说明 |
| --- | --- | --- |
| 只有 CRLF | CRLF | 保留 Windows 风格 |
| 只有 LF | LF | 保留 Unix 风格 |
| 无换行 | LF | 新文件/单行文件默认；三平台一致，便于 Markdown 跨平台 |
| 混合换行 | LF | 记录 `mixed_line_endings = true`；M3 状态栏显示 `Mixed→LF` |
| 只有孤立 CR | LF | 归一化，记录 `mixed_line_endings = true`；M3 状态栏提示 |

要求：

- 保存时按 `LineEnding` 将内部 `\n` 转回目标换行；
- 不允许在读取时静默改变正文内容（换行归一化除外，且有明确策略）；
- 混合换行文件保存后变为 LF，这是已知行为，必须在 M3 的 UI 中提示，且写入本路标测试。

### 4.3 BOM 策略

- 读取时只识别文件开头的 UTF-8 BOM；
- 正文中的 U+FEFF 不特殊处理；
- 原文件有 BOM，则保存时重新写入；
- 新文件默认无 BOM；
- BOM 不参与脏状态比较。

### 4.4 脏状态与 revision

`Document` 维护：

```text
revision        当前内容版本号，初始 0
saved_revision  最近一次成功保存时的版本号，初始 0
is_dirty()      revision != saved_revision
```

规则：

- 只有文本内容实际变化时才递增 `revision`；
- `replace_all` 传入相同文本时返回 `false`，不递增；
- 打开文件成功后 `revision = saved_revision = 0`；
- 保存成功后 `saved_revision = revision`；
- 保存失败时 `revision`、`saved_revision`、路径均不改变；
- M4 的撤销/重做可以回到 `saved_revision` 对应版本，从而恢复“未修改”状态；M1 只提供机制，不实现历史。

### 4.5 保存语义

- `save()`：没有路径时返回 `NoPath`，由 UI 触发“另存为”；
- `save_as(path)`：成功后才更新文档路径；
- 保存流程必须是“写临时文件 → flush/sync → 替换目标”，禁止直接 `File::create(target)` 截断；
- 临时文件与目标在同一目录，确保替换在同一文件系统；
- 失败时删除临时文件，原目标文件保持原字节；
- 目标目录不存在时返回错误，不自动创建目录；
- 不跟随/解析符号链接的特殊行为在 v0.1 不保证，文档记录为已知限制；
- 替换已存在文件必须按三平台分别设计测试（当前执行 Windows；macOS/Linux 暂缓至 M9 前）：
  - Windows：必要时使用 `ReplaceFileW`/`MoveFileExW` 或经验证的原子写 crate；
  - macOS/Linux：同目录 `rename` + 文件/目录同步；确认同一文件系统；
  - 不允许用 `std::fs::rename` 的“通常可用”假设代替测试。

### 4.6 行/列换算

定义：

```text
LineCol { line: usize, column: usize }   // 均从 1 开始
```

- `line` 按 `\n` 分割；文本末尾有 `\n` 时存在最后一个空行；
- `column` 按 Unicode 标量值（Rust `char`）计数，不按字节；
- 传入非 UTF-8 字符边界的字节偏移时返回 `None`；
- `byte_offset(line, column)` 越界返回 `None`，由调用方决定 clamp；
- 组合字符/emoji 在 v0.1 按标量值计数；未来若改为 grapheme，需更新测试和文档。

## 5. 模块与 API 草案

```text
src/core/document.rs       Document、LineEnding、LineCol、LineIndex
src/core/error.rs          DocumentError
src/app/file_service.rs    read/write_atomic、FileContent、SaveContent、FileError
src/app/platform/fs.rs     平台原子替换/路径辅助（Windows/macOS/Linux）
src/app/mod.rs             对外导出
```

API 草案（实现时可微调，但行为不变）：

```rust
pub struct FileContent {
    pub text: String,              // 已归一化为 \n
    pub line_ending: LineEnding,
    pub has_bom: bool,
    pub mixed_line_endings: bool,
}

pub struct SaveContent<'a> {
    pub text: &'a str,
    pub line_ending: LineEnding,
    pub has_bom: bool,
}

pub fn read(path: &Path) -> Result<FileContent, FileError>;
pub fn write_atomic(path: &Path, content: SaveContent<'_>) -> Result<(), FileError>;

// app 层保存编排（M1 提供，M3 的 EditorController 直接包装）
pub fn save_document(document: &mut Document) -> Result<(), SaveError>;
pub fn save_document_as(document: &mut Document, path: &Path) -> Result<(), SaveError>;

pub enum SaveError {
    NoPath,                 // document.path() == None
    File(FileError),        // 原子保存失败，文档状态不变
}

impl Document {
    pub fn untitled() -> Self;
    pub fn from_file(path: PathBuf, content: FileContent) -> Self;
    pub fn text(&self) -> &str;
    pub fn replace_all(&mut self, text: String) -> bool;
    pub fn is_dirty(&self) -> bool;
    pub fn mark_saved(&mut self);
    pub fn mark_saved_as(&mut self, path: PathBuf);
    pub fn path(&self) -> Option<&Path>;
    pub fn line_ending(&self) -> LineEnding;
    pub fn has_bom(&self) -> bool;
    pub fn mixed_line_endings(&self) -> bool;
    pub fn line_index(&self) -> &LineIndex;
}
```

`save_document` 在没有路径时返回 `NoPath`；`save_document_as` 只在原子写成功后调用
`mark_saved_as`。两者失败时都不改变文档文本、路径或 revision。

约束：

- `core` 不调用 `std::fs`；
- `file_service` 不依赖 `slint`；
- 平台相关的原子替换/路径差异集中在 `app::platform`，不要散落 `cfg(windows)`；
- 错误类型使用 `thiserror`，不把底层错误字符串当作唯一信息；
- 所有公开行为有测试。

## 6. 测试矩阵

| 类别 | 用例 | 期望 |
| --- | --- | --- |
| 新文档 | `untitled` → 编辑 → `is_dirty` | 初始不脏，编辑后脏 |
| 相同内容 | 用相同文本 `replace_all` | 返回 false，revision 不变 |
| 保存 | 编辑 → 保存 → `is_dirty` | 保存成功后不脏 |
| 另存为 | 新路径保存 | 路径更新，原路径不受影响 |
| 保存失败 | 目标为目录/只读/父目录不存在 | 返回错误，文档仍脏，原文件不变 |
| LF | 读取/保存 LF fixture | 字节级换行仍为 LF |
| CRLF | 读取/保存 CRLF fixture | 字节级换行仍为 CRLF |
| BOM | 带 BOM fixture | 正文无 BOM，保存后 BOM 恢复 |
| 混合换行 | CRLF + LF 混合 | 读取归一化为 LF，标记 mixed，保存为 LF |
| 孤立 CR | 旧 Mac 换行 | 归一化为 LF，标记提示 |
| 非法 UTF-8 | `invalid-utf8.bin` | `InvalidUtf8`，不产生替换文本 |
| 中文/emoji | 行列与偏移 | 列按字符计数，偏移在字符边界 |
| 空文件 | 读取/保存 | 空文本，不脏，保存为空文件 |
| 大文件 | 1 MB 文本往返 | 内容一致，release 下 < 500 ms |
| 临时文件 | 成功/失败后扫描目录 | 不残留临时文件 |
| 路径 | 空格/中文/Unicode 文件名 | Windows 可读写，路径不丢；其余平台 M9 前补齐 |
| 平台差异 | 三平台运行同一组测试（暂缓） | 恢复时注明 OS/文件系统 |

## 7. 验收标准

| ID | 验收项 | 验证方式 |
| --- | --- | --- |
| M1-AC1 | 文档模型支持新建、替换、脏状态、保存标记 | 单元测试 |
| M1-AC2 | UTF-8 校验与非法输入错误 | 单元/集成测试 |
| M1-AC3 | LF/CRLF/BOM/混合换行策略符合 4.2/4.3 | 集成测试 + 字节检查 |
| M1-AC4 | 保存为原子写，失败不破坏原文件 | 故障场景测试 |
| M1-AC5 | 行列/字节换算覆盖空文件、末尾换行、中文、emoji | 单元测试 |
| M1-AC6 | 1 MB 文件往返正确，release 性能达标（注明平台） | 集成测试 + 基准记录 |
| M1-AC7 | 所有文件测试使用临时目录且自动清理 | 代码检查 + 重复运行 |
| M1-AC8 | `core` 不依赖 Slint/文件系统 | 依赖检查/代码审查 |
| M1-AC9 | 通用质量门禁通过 | `verification.md` 命令 |
| M1-AC10 | **暂缓**：Windows/macOS/Linux 三平台 CI 通过文件/编码/原子保存测试 | 2026-11-02 变更，M9 前补齐 |

## 8. 验证步骤

```bash
cargo test --all-targets
cargo test file_service
cargo test document
cargo test --release large_file
```

同一组测试在开发机（Windows）运行；三平台复跑暂缓，M9 前补齐。

字节级检查示例：

```powershell
# Windows
Format-Hex fixtures/files/crlf.md
Format-Hex $env:TEMP\chainnote-roundtrip-crlf.md
```

```bash
# macOS/Linux
xxd fixtures/files/crlf.md | head
xxd "${TMPDIR:-/tmp}/chainnote-roundtrip-crlf.md" | head
```

预期：两边的 `0D 0A` 位置一致；带 BOM 文件保存后前三个字节仍为 `EF BB BF`。

## 9. 证据

- 本地证据索引：[../evidence/M1/README.md](../evidence/M1/README.md)
- 命令/测试/机器信息：[../evidence/M1/windows-local-verification.txt](../evidence/M1/windows-local-verification.txt)
- 字节级对比：[../evidence/M1/byte-level.txt](../evidence/M1/byte-level.txt)
- 保存回写样本：[../evidence/M1/roundtrip/](../evidence/M1/roundtrip/)
- 保存策略 ADR：[../decisions/ADR-0003-atomic-save.md](../decisions/ADR-0003-atomic-save.md)
- 三平台 CI 日志：暂缓（2026-11-02 变更；M9 前可在 macOS/Ubuntu 运行 `scripts/check.sh` 补齐）
- 1 MB 往返：1,048,600 bytes，release 6.8418 ms（Windows 11/NTFS，SSD）
- 失败保存场景：原文件字节不变、`Document` 状态不变、目录无临时文件（见本地测试输出）
- 已知限制：混合换行会被归一化、v0.1 不支持非 UTF-8 编码、只读文件保存被拒绝

## 10. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| Windows 上 rename 覆盖已存在文件的行为不确定 | 用真实 Windows 测试；必要时使用 `ReplaceFileW`/经验证的 crate；保留回退路径 |
| macOS/Linux rename/fsync 语义差异 | 同目录临时文件 + rename；同步文件/目录；三平台复跑暂缓，M9 前补齐 |
| 只读文件/目录测试在 Windows/macOS 上不稳定 | 同时测试“父目录不存在”“目标是目录”等确定性错误；M9 前在三平台分别记录 |
| macOS 文件名 Unicode 规范化影响路径比较 | M1 只做文件读写；M8 的最近文件/会话用平台感知比较 |
| Linux 非 UTF-8 路径 | 使用 `OsStr`/`PathBuf`；UI lossy 展示；会话恢复限制写入文档 |
| 换行归一化改变用户文件 | 明确策略、状态栏提示、测试固定；混合换行保存为 LF |
| BOM 被误当作正文 | 只剥离文件头 BOM；正文 U+FEFF 保留 |
| 大文件复制导致卡顿 | MVP 接受；M9 用基准决定是否引入 rope/增量编辑 |
| 行/列语义与 Slint 不一致 | M2 验证 Slint 光标偏移单位；必要时在桥接层转换 |

## 11. 完成定义

- [x] M1-AC1–M1-AC9 在 Windows 本地通过；M1-AC10 已按 2026-11-02 变更暂缓；
- [x] 文件服务与文档模型有完整测试；
- [x] 失败保存不会损坏原文件，且无临时文件残留；
- [x] 编码/换行/BOM 行为写入文档；
- [x] 三平台 CI 证据按 2026-11-02 变更暂缓，M9 前补齐；
- [x] 性能记录已归档（注明平台）；
- [x] M1 状态与 roadmap 更新。

## 12. 后续衔接

- M3 用 `EditorController` 包装本路标的文档与文件服务；
- M3 的未保存保护依赖 `is_dirty()` 与关闭决策；
- M4 的撤销/重做依赖 `revision`/`saved_revision` 的版本语义；
- M8 的恢复文件复用 `write_atomic`，但使用独立目录。
