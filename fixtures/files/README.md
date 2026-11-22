# M1 测试夹具

这些文件是**字节精确**输入，`.gitattributes` 已对 `fixtures/files/**` 禁用换行转换。
请勿用会自动规范化换行的编辑器保存它们。

| 文件 | 验证内容 |
| --- | --- |
| `empty.md` | 0 字节文件、空文档、默认 LF、不脏 |
| `lf.md` | 纯 LF 往返，字节不变 |
| `crlf.md` | 纯 CRLF 往返，`0D 0A` 字节不变 |
| `bom.md` | UTF-8 BOM 剥离/写回，正文不含 BOM |
| `mixed-endings.md` | CRLF+LF 混合 → 归一化 LF，`mixed=true`，保存为 LF |
| `lone-cr.md` | 孤立 CR → LF，`mixed=true` |
| `no-newline.md` | 单行无末尾换行，不补换行 |
| `unicode.md` | 中文、emoji、组合字符；行列按 Unicode 标量值计数 |
| `long-line.md` | M9：超长行 + 短行，验证 Source 自动换行开关与横向滚动 |
| `plain.txt` | P9：非 Markdown 扩展名包含 Markdown 字形；默认 Source，手动切到 Wysiwyg 时会按 Markdown 渲染 |
| `invalid-utf8.bin` | 非法 UTF-8；读取返回 `InvalidUtf8` 和字节偏移 12 |

`large_file` 测试在临时目录内生成约 1 MB 文本，不提交大文件。
