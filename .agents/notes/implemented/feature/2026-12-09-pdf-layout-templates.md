# Agent Note: PDF 排版模板与导出效果

Status: implemented

## Problem

导出 PDF 直接用转换器的默认模板：信纸尺寸（612×792）、衬线拉丁字体、单倍行距、无标题编号。中文靠 typst 的字体回退才显示出来，正文是 11pt 拉丁排版，读起来既不是中文书刊的版心，也没有段间距控制。用户无法选版心，也不能在导出前看到结果。

## Decision

- `export::Template` 三个预设：阅读稿（宋体 11pt、行距 1.6、页边距 22/25mm）、打印稿（10.5pt、1.4、20/22mm、段首缩进 2 字）、手稿（13pt、2.0、30/30mm）。
- 模板由 `Template::variables` 转成转换器的 `-V` 参数（字号、行距、`mainfont=Songti SC`、`codefont=Menlo`、`lang=zh`），版式由 `Template::overrides` 追加一段 Typst 覆盖。
- 转换器必须带 `--standalone`。它自带的模板负责语法高亮（`Skylighting` 定义与 token 颜色）、表格与公式排版；丢掉它就只剩等宽纯文本的代码块。
- 覆盖用 `insert_overrides` 插在模板参数行之后、第一个一级标题之前。放在 `conf(...)` 之前会被模板重新 `set` 回去；放在标题之后只对后半篇生效。
- 语法高亮用 `--syntax-highlighting=tango`。weavon 的 `default` 主题实际输出纯文本，没有 token 颜色。
- 模板随设置持久化（`settings.json` 的 `pdf_template`），文件菜单「PDF 排版模板」子菜单切换，导出与打印预览共用同一个值。
- 转换器的 `margin` 变量无法用：`-V margin=25mm` 在生成的 Typst 里是 `margin: (: ,)`。A4 与页边距只能在覆盖段里 `set page`。

## Alternatives considered

- **自己写完整 Typst preamble，只取转换器的正文**：版式完全可控，实现也干净。但 `--standalone` 之外拿到的正文只有 `#divider()`、`#quote(...)` 这类裸调用，没有 preamble 里的 `#let divider`，且 `#Skylighting` 的定义一并丢失，代码块退回纯文本。要么自己重写全部定义（等于 fork 一个模板），要么放弃高亮。
- **用 `--pdf-preset` 的 article/report/book**：只对 weavon 内置 PDF 引擎生效，走 typst 时被忽略，且内置引擎缺 CJK 字体，汉字会变 `?`。
- **只暴露字号/行距两个滑块**：实现最省事，但改不出段首缩进、版心宽度这些真正决定阅读观感的参数，用户还是得手动改 Word。
- **导出时弹菜单让用户当场选模板**：更贴近"导出前选择"。但 `popup_menu_at` 返回的 Answer 在条目 `on_select` 之后才完成，与保存对话框的 await 串行会让状态机变复杂；菜单栏子菜单同样能表达选择，且和「阅读宽度」「外观」的交互一致。
- **PNG 预览代替 PDF 预览**：能嵌进应用窗口内。但 typst 出图后仍要临时文件，且用户在系统查看器里能翻页、缩放、直接打印，比窗口内一张图更有用。

## Consequences

- 收益：三个模板都产出 A4（MediaBox 595×842）、宋体正文（STSongti）、Menlo 代码，语法高亮按 token 上色（实测 `KeywordTok` 存在于中间文件）。
- 收益：模板选择随设置保存，下次启动仍生效；打印预览与导出用同一模板，预览即所见。
- 收益：转换器换回 pandoc 时 `-V` 参数同样有效（pandoc 的 Typst 模板接受相同变量名），覆盖段的插入点也一样。
- 代价：`--standalone` 的输出有 140 行模板代码，中间 .typ 文件体积从 19 行涨到 160 行左右；导出后即删，不落盘到文档目录。
- 代价：模板绑定 `Songti SC` / `Menlo` 两个 macOS 系统字体。非 macOS 上 typst 会回退到 Libertinus 与内置等宽字体，版式不变但字形不同。
- 已知上限：图片在 weavon 的 Typst 输出里是 `figure(image("相对路径"))`，依赖 `--resource-path`；跨目录引用图片未验证。

## Verification

- `cargo test`：41 个单元测试与集成测试共 73 项通过，含新增 `every_template_renders`（三个模板都产出 %PDF，且阅读稿与手稿字节数不同）与 `template_keys_round_trip`。
- 三模板实测（`tests/fixtures/sample.md`，含标题、列表、代码、引用、表格、公式、脚注）：A4 为真、字体为 STSongti + Menlo、`[toc]` 与脚注正常编号。
- 打包：`nsh package --target macos` 产出 `.nsh/out/SoloMD.app`（32MB），`open` 后进程驻留。
- 未验证：应用内的菜单点击与 `set_template` 持久化只有编译期保证，没有 UI 测试；非 macOS 上的字体回退未实机验证。
