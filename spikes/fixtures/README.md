# M2 spike fixtures

本目录只服务于 `examples/spike_*` 渲染原型，不进入正式应用。

- `kitchen-sink.md`：覆盖 M2 预览验收所需的标题、强调、删除线、行内代码、列表、
  任务列表、引用、代码块、分隔线、表格、图片占位、原始 HTML、长段落、中文与 emoji。
- 10,000 行源码样本与 1 MB Markdown 样本在原型内按固定规则生成，避免把大文件
  提交进仓库；生成逻辑见两个 example 文件。
- `examples/spike_text_input_offsets.rs` 是 G1 的光标/选区字节偏移探针，使用固定小样本。

运行方式（仓库根目录）：

```bash
cargo run --example spike_source_editor
cargo run --example spike_markdown_preview
cargo run --release --example spike_markdown_preview -- --kb 256
cargo run --release --example spike_windowed_editor
cargo run --release --example spike_windowed_editor -- --window 1000
```
