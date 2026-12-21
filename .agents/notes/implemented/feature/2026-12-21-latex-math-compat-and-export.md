# Agent Note: LaTeX 公式兼容与打印/Word 导出保真

Status: implemented

## Problem

- 公式写盘会被 MarkdownFormat 当普通文本转义：`$a_1*b$` 变成 `$a\_1\*b$`，`\frac{1}{2}` 里的反斜杠也可能被加倍。编辑器、PDF 与 Word 导出的公式因此损坏。
- LLM/网页复制来的 `\(...\)` 与 `\[...\]` 不是本应用认识的数学分隔符：进富文本会丢掉反斜杠或显示为纯文本，保存后还会被再转义。
- HTML 导出把 `$...$` 原样输出，浏览器里公式不渲染（打印导出的 HTML 同样是纯文本）。

## Decision

- 公式占位符：`math_nodes::rewrite_blocks(false)` 不再写出 `$tex$` 文本，而是 `SOLOMDMATH<kind><hash8><hex>Z`（hex 为 TeX 的 UTF-8 字节，hash 防误认）；`Document::current_markdown` 与 `selection_html` 在 MarkdownFormat 序列化之后调用 `math_nodes::restore_markdown` 还原成 `$tex$` / `$$tex$$`，绕开转义。
- 分隔符兼容：`math_nodes::normalize_latex_delimiters` 把 `\(...\)` 规整为 `$...$`、`\[...\]` 规整为 `$$...$$`，跳过围栏代码与行内代码。接入点：富文本粘贴插件（`PluginSpec::transform_pasted_text`）、`paste_plain`、`Document::replace_selection`（AI 结果替换/插入）。
- 文件保真：`Document::apply_text` / `apply_source` 用 `normalize_latex_with_snapshots` 记录每处改写的（规整后文本，原文）对；保存时对未改动的公式换回 `\(...\)` / `\[...\]`，文件不被悄悄改写。
- HTML 导出与富文本复制：新增 `nsh/src/mathml.rs`，把常见 LaTeX 转成离线 MathML（分式、根式、上下标、希腊字母、常用运算符、`\text`、`\begin{aligned/cases/matrix/pmatrix/bmatrix/vmatrix/Bmatrix}`），`export::markdown_to_html_with_base` 与 `export::fragment_html` 用占位符抽出公式再替换为 MathML；HTML 里加 `.math-block` 样式。
- Word/PDF：不新接管转换，继续走 weavon/pandoc；新增测试 `formulas_survive_typst_and_docx_export` 验证 `$a_1*b$` 经 weavon 输出的 Typst 源含 `a_1` 而非 `a\_1`，docx 的 `word/document.xml` 含 `oMath`（实测 weavon 与 pandoc 都把行内、`\frac`、`\sum`、aligned、`\text{中文}` 转成 OMML）。

## Alternatives considered

- HTML 导出把公式画成图片：位图不能缩放、深色模式另做一份，且与打印分辨率耦合。
- HTML 导出用 KaTeX/MathJax：要 JS 运行时与网络资源，违反无 WebView/离线导出。
- 打开含 `\(...\)` 的文件时直接写成 `$...$`：会把用户的文件规范化，属于擅自改文件；改用快照还原。
- 公式在编辑器里也用 MathML 渲染：NSH 富文本是 canvas/custom NodeView，不是 HTML，用不了；编辑器继续用 RaTeX。
- 把 `\(...\)` 交给 NSH 解析再补救：CommonMark 反斜杠转义已经吃掉分隔符，补救不回原文。

## Consequences

- 收益：含下划线、星号、反斜杠的公式保存后不再被转义；粘贴/插入 LLM 的 `\(...\)`、`\[...\]` 直接变公式；同一 LaTeX 在编辑器（RaTeX）、HTML（MathML）、PDF（Typst）与 Word（OMML）里都能渲染。
- 代价：HTML 导出的 MathML 转换只覆盖常用写法，`\begin` 之外的宏（如 `
ewcommand`、复杂 `array` 列格式）会按普通标识符输出；MathML 在 Chrome 109+ 与 Safari 支持，旧浏览器仍显示为文本。
- 已知上限：公式占位符依赖 TeX 字符串与 hash，若用户手写 `SOLOMDMATH…Z` 且 hash 恰好匹配（极不可能）会被替换；分隔符还原只在公式未被编辑时生效，编辑过则保存为 `$...$` / `$$...$$`；MathML 只影响 HTML 导出与富文本复制，Word 仍由转换器出 OMML。
- 验证：`cargo test` 全绿，含 `math_nodes` 四个单测（转义保真、分隔符规整、围栏跳过）、`document::latex_math_delimiters_and_escapes_save`、`export::html_math_uses_offline_mathml`、`export::formulas_survive_typst_and_docx_export`；`cargo build`、启动冒烟与 `nsh check` 通过。
