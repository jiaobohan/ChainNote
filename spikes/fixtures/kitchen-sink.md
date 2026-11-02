# ChainNote M2 preview kitchen-sink

普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.com/docs)。

这是一个很长的中文段落，用来验证自动换行、中文断行、标点挤压与 emoji 😀🚀 的显示。Long English words: supercalifragilisticexpialidocious and a URL-like token https://example.com/a/very/long/path/that/should/wrap/gracefully.

## 二级标题

### 三级标题

#### 四级标题

##### 五级标题

###### 六级标题

> 引用段落：Markdown 引用只做块级样式，不执行其中的 HTML。
> 第二行引用。

- 无序列表项一
- 无序列表项二，包含 **粗体**
  - 嵌套列表项
  - 嵌套列表项二
1. 有序列表项一
2. 有序列表项二
3. 有序列表项三

- [ ] 未完成任务
- [x] 已完成任务

```rust
fn main() {
    println!("code block");
}
```

```text
宽代码行：aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
```

---

| 左对齐 | 居中 | 右对齐 |
| :--- | :---: | ---: |
| 单元格 A | 中文内容 | 123 |
| 单元格 B | 😀 emoji | 456 |
| 一个比较长的单元格内容，用于测试宽表格换行 | 居中 | 789 |

![架构示意图](images/architecture.png)

<div class="raw-html">原始 HTML 块：应仅以文本显示，不执行脚本。</div>

Inline HTML: <span onclick="alert(1)">click</span> 也应仅显示文本。

最后一段：链接 [ChainNote](https://example.com/chainnote) 不应自动打开；图片不应加载远程资源。
