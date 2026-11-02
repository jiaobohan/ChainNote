<div class="raw-html">块级 HTML，只显示文本。</div>

<script>alert("xss")</script>

<img src="https://tracker.example/pixel.png" onerror="alert(1)">

行内 HTML：<span onclick="alert(1)">click</span> 与 <b>bold</b>。

<!-- 注释也不应执行 -->

自定义标签：<custom-tag data-x="1">内容</custom-tag>
