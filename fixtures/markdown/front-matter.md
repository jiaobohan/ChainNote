---
title: ChainNote front matter
tags:
  - markdown
  - yaml
# YAML comment: must not appear in the outline
description: |
  第一行 YAML，下一行是缩进的围栏文本，不能提前闭合 front matter
  ---
  仍在 front matter 内
table_like: |
  | not | a table |
  | --- | --- |
---

# 正文标题

只有本节标题进入大纲，字数统计不含 YAML。

[ref]: https://example.com
