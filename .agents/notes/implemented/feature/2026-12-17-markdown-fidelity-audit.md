# Agent Note: Markdown 往返保真定向保护

Status: implemented

## Problem

用 21 条 fixture 对 NSH 0.10 的 `MarkdownFormat` 做文件级 parse → serialize，实测两类真实损坏：

- 链接引用定义 `[ref]: url "title"` 整行丢失，`[docs][ref]` 展开成内联链接，定义侧没了。
- HTML 注释与 HTML 块被转义：`<!-- x -->` → `\<!-- x -->`，`<details>` → `\<details>`，内联 `<b>inline</b>` 同样转义，再渲染不再是 HTML/注释。
- `> [!TIP]` 的方括号被转义成 `\[!TIP\]`（未支持 Callouts，暂接受）。

其余只是换写法、语义等价：`*`/`+` → `-`、`3)` → `3.`、`__bold__` → `**bold**`、setext → `#`、`~~~` → `\`\`\``、`~x~` → `~~x~~`、两空格硬换行 → 反斜杠换行、补尾换行、表格对齐补空格；CRLF 尾行、front matter、行内公式已被应用其他机制挡住。

## Decision

只做定向保护，不改整篇序列化：

- 打开/切回富文本（`apply_text`、`apply_source`）时，用 `markdown` crate 的 mdast 定位原 `Html` 节点与 `Definition` 节点（mdast 已排除代码块里的同名文本）。`Document` 存 `html_snapshots: Vec<String>` 与 `link_defs: Vec<String>`。
- HTML 不换占位符、不进解析器：NSH 把它当普通文本（所见即可见），写盘时 `restore_html` 为每条原文构造「每个字符前可有可无一个反斜杠」的正则，替换回原字节——序列化给 `<`、`*`、`_` 等加的转义被吃掉，原文恢复。
- 引用式链接定义保存时附在正文之后写回（`link_defs` 以空行与正文隔开），使用处仍按 NSH 序列化成内联链接；定义原文不丢。
- 源码模式：`begin_source` 用 `current_markdown` 拿到已还原的原文，`apply_source` 再重新摘取，两条路径对称。

## Alternatives considered

- 顶层块对齐 + 未变块原字节写回（MarkVerse 的块级拼接）：对齐漂移会静默写错文件，NSH 不暴露块级 splice，收益只在几处记号规范化。
- 把 HTML 换成占位符再还原：实测占位符会作为可见文本出现在富文本编辑器和标签标题里（`SOLOMDOPAQUE…`），必须上自定义 atom 节点才能藏住，工作量翻几倍。
- 写盘时全局把 `\<` 换回 `<`：用户自己敲的 `\<` 会被误改成 HTML。
- 摘出定义时不留给解析器：引用式链接会失去解析依据，退化成纯文本。

## Consequences

- 收益：打开再保存（含切源码模式往返）保留引用式链接定义与 HTML 注释、HTML 块、内联标签原文；未改动内容不再被转义成 `\<`。
- 收益：不改 NSH 文档模型，没有新增节点类型或 UI 变化；`<details>` 等在富文本里按原文显示，不额外渲染。
- 代价：HTML 在编辑器中是可编辑文本，用户改动它后正则匹配不上，保存时仍是 NSH 转义后的形式（定义行不受影响）；引用定义统一挪到文末，位置不改、文本保留；定义里的 `"title"` 若含换行跨行也能保留。
- 已知上限：Callouts `[!NOTE]` 的方括号转义未处理；嵌套在列表/引用里的多行 HTML 块同样按转义文本保存，不恢复缩进。
- 验证：`cargo test`（38 个测试二进制全绿，含 `tests/markdown_fidelity.rs`：注释、`<details>`、`<b>inline</b>`、`[ref]: https://example.com "Example"` 在直接保存与源码模式往返后都原样存在，且无占位符泄漏）；`cargo build`、启动冒烟 5 秒存活、`nsh check` 通过。
