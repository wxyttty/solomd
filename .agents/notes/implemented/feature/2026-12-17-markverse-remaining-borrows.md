# Agent Note: 补齐 MarkVerse 借鉴清单的五项

Status: implemented

## Problem

现代码没有只读阅读方式，空段落输 `/` 不能选块，GitHub Callouts 的 `[!TYPE]` 会被序列化转义且没有视觉区分，AI 复核块只并排纯文本，选区也不能复制为富文本。`<details>` 在 mdast 里只是 HTML，NSH 的 `details_kit` 只接 DOM/DOM schema（`MarkdownFormat` 没有对应 mdast 节点）。

## Decision

- 阅读模式：`reading` 信号 + 标题栏 `Icon::Book` 开关、查看菜单「阅读模式」与快捷键 `⌘⇧Y`；进入后 `editable(!ai_review && !reading)`，隐藏格式栏、选区浮动条，关专注模式，退出恢复。快捷键不用 `⌘⇧E`：NSH starter 的 textAlign 绑定占了它。
- 斜杠菜单：`on_change` 检查顶层空段落文本以 `/` 开头且光标在末尾，记录 `slash_from/slash_head` 与光标点坐标；浮层排在滚动区之后（先于滚动区会被命中穿透）；继续输入按名称/命令过滤，选中后 `replace_plain` 删掉 `/查询` 再执行对应块命令（标题/列表/任务/引用/代码块/分隔线/表格/目录），Esc 关闭。
- Callouts：`preserve_unsupported` 把 mdast 块引用首行的 `[!TYPE]` 记进快照，写盘时和 HTML 一样还原转义；`callout` 插件为顶层 Callout 块引用加节点装饰底色类（NOTE 蓝/TIP 绿/IMPORTANT 紫/WARNING 琥珀/CAUTION 红）。
- AI 复核块：两栏 TextView 换成 `nsh_base::diff_view()` 分栏 + `DiffInline::Word`，保留接受/拒绝/继续按钮。
- 复制为富文本：`Document::selection_html` 用 `Node::slice` 生成选区文档、序列化 Markdown 再转 GFM HTML 片段；`ClipboardItem` 同时写纯文本与 HTML。入口：选区浮动条 `Icon::Copy` 按钮、编辑菜单、`⌘⇧K`。
- 顺带修掉 `format`、`insert_table`、`insert_toc` 闭包在 `match doc.borrow_mut()…` 临时借用未释放时调用 `refresh()` 的 RefCell 重借 panic（引擎会吞掉，用户只看到按钮无效果）。
- `<details>` 继续走 HTML 原文保真：不折叠、不改文档模型。

## Alternatives considered

- `<details>` 用 `details_kit` 建节点：`MarkdownFormat` 从 mdast 构文档，没有 details 节点可映射，需要自己写解析/序列化规则，违反“不 fork NSH”。
- 阅读模式用 `⌘⇧E`：与 NSH 编辑器 textAlign 绑定冲突，按键被编辑器吃掉。
- 斜杠菜单用占位文本进文档：会在正文里留可见字符；用 suggestion 扩展要自建整块弹层与键盘协议，当前直接读段首 `/` 更简单。
- 复制为富文本用 `Markdown` 文本或纯文本 HTML 转义：前者不是富文本，后者丢行内格式。
- AI 复核块继续两栏：能显示渲染后的 Markdown，但看不到逐词改动；改 DiffView 后失去 Markdown 渲染，换来实现方案换取舍（原笔记 2026-12-16 的预览渲染仍用于 AI 面板）。

## Consequences

- 收益：阅读模式可防误改，退出后继续编辑；`/` 一屏可选常用块并支持过滤；Callout 保存不再转义且有类型底色；AI 复核能直接看出原文与建议的逐词差异；选区可以粘贴到 Word/浏览器保留格式。
- 代价：阅读模式不阻止程序化修改（只有 editable 挡键盘/输入）；斜杠菜单是居中定位在光标下方（夹到 420/520 内），不随滚动重排；Callout 只做底色不做标题栏，`[!TYPE]` 文本仍可见；DiffView 在复核块里显示纯文本行，不再按 Markdown 渲染建议；`<details>` 不折叠。
- 验证：`cargo test` 42 个测试二进制全绿（新增 `reading_mode.rs`、`slash_menu.rs`、`copy_rich.rs`、`callout.rs`，以及 callout 单测；`ai_review/ai_preview/ai_reject` 在 DiffView 下仍通过）；`cargo build`、启动冒烟 5 秒存活、`nsh check` 通过。
- 快捷键说明：`⌘⇧Y` 阅读模式、`⌘⇧K` 复制为富文本；headless 的编辑态快捷键测试经标题栏按钮与浮动条按钮验证，键盘路径只验证了非编辑态。
