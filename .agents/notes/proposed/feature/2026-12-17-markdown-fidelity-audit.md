# Agent Note: Markdown 往返保真审计

Status: proposed

## Problem

NSH RichEditor 的 Markdown 序列化会改写未编辑内容。用 21 条 fixture 对 NSH 0.10 的 `MarkdownFormat` 做文件级 parse → serialize，实测结果：

- 语义损坏、应修：
  - 链接引用定义 `[ref]: url "T"` 整行丢失，`[docs][ref]` 被展开成内联链接（引用侧没丢，定义侧丢）。
  - HTML 注释与 HTML 块被转义：`<!-- x -->` → `\\<!-- x -->`，`<details>` → `\\<details>`，再渲染不再是注释/HTML。
  - `> [!TIP]` 的方括号被转义成 `\\[!TIP\\]`（暂不支持 Callouts，但不应转义原样文字）。
- 仅改写法、语义等价：
  - `* a` / `+ a` → `- a`；`3) x` → `3. x`；`__bold__` → `**bold**`；setext `Title\n=====` → `# Title`；`~~~` 围栏 → `\`\`\``；`~gone~` → `~~gone~~`；两空格硬换行 → 反斜杠换行；无尾换行补换行；表格 `|:---|` 补空格。
  - CRLF 第一行保 `\r\n`、续行退 `\n`；应用保存时用 `Eol::normalize` 统一，不受影响。
  - front matter 裸解析会被改写；应用已在 `split_front_matter` 摘出原样带回，不受影响。
  - 行内公式里的 `_`/`*` 被转义；应用数学节点存原文，不受影响。

## Proposal

不做整篇「顶层块对齐 + 未改动块原字节写回」投影层（对齐漂移会静默写错，风险高于收益）。只按 `document.rs` 现有「front matter 摘出原样带回」的方式定向保护两类语义损坏：

1. 链接引用定义：加载时从原文抽出 `[id]: url "title"` 行与使用关系，保存时按原样补回；不要求把使用处改回引用式。
2. HTML 注释与 HTML 块：加载时摘成原文块，用占位文本参与解析，保存时还原原字节；inline HTML 标签后转义同类处理。

只改写法不改语义的项按现状接受，写进 `CONTEXT.md` 的规范化清单。

## Alternatives considered

- 块级源码保真投影层（MarkVerse 的做法）：保留一切原字节，但需在 NSH 序列化之上做顶层块 diff 与位置映射；NSH 不暴露块级 splice，错位会写坏文件。
- 仅做 round-trip 测试锁定现状：无法修掉引用定义丢失与 HTML 转义。
- 改用其他 Markdown 解析/序列化器：等于绕开 NSH RichEditor 的文档模型，复制两套真值。

## Acceptance criteria

- 含 `[ref]:` 定义的文档打开再保存，定义行原样保留；HTML 注释与 `<details>` 块保存后不被转义。
- 现有全部测试通过；新增 fixture 测试覆盖上述两类。
- 保存仍原子、仍保留 front matter、CRLF 与图片相对路径。

## Risks

- 摘出块后正文里的占位解析若与上下文交互（列表内 HTML、定义在引用内）可能丢位置；只支持顶层块，嵌套情形记录为已知上限。
- 与脚注、mermaid、目录块都走「摘出-还原」模式，加载顺序需统一，避免多次扫描互相吃字符。
