# SoloMD 领域词汇表

> 纯词汇表：术语 → 含义。规范与不变量在 `AGENTS.md`，决策记录在 `docs/adr/`。

| 词汇 | 含义 |
|---|---|
| 文档（document） | 一个 Markdown 文件，或一个尚未保存的未命名编辑缓冲 |
| 未命名文档 | 没有磁盘路径的文档；保存时走另存为对话框 |
| 单文件 | 产品的主要打开方式：直接打开一个 `.md`，不要求先打开文件夹 |
| 阅读栏 | 编辑区居中的文字列，宽度由 `reading_width` 设置（620 / 760 / 920） |
| 源码模式 | 用代码编辑器显示并编辑整份 Markdown 的模式；切回富文本时重新解析 |
| front matter | 文件开头由 `---` 包围的 YAML 块；原样保留，不进入富文本编辑器 |
| 图片资产目录 | 命名文档同目录下的 `assets/`；未命名文档使用 `~/Documents/SoloMD/assets/` |
| 编辑期绝对路径 | 富文本会话里的图片 `src` 用绝对路径，保证能解码；保存时转回相对路径 |
| AI 动作 | 改写、续写、翻译、格式化、润色五项写作操作 |
| AI 目标 | 触发 AI 的位置：有选区时是选区，续写时是光标前的文本 |
| AI 预览 | AI 流式输出在底部浮层中的结果，按 Markdown 渲染（`TextView` 增量解析）；可替换、插入、复制、重试、停止 |
| AI 动作菜单 | AI 面板标题栏的「动作」菜单；五项动作不再挂在正文右键菜单上 |
| provider | AI 供应商名称 |
| base URL | OpenAI 兼容服务的根地址；请求打到 `<base>/chat/completions` |
| 本机密钥 | AI API key 存在 `settings.json` 的 `ai.api_key`，文件权限 0600；不用系统钥匙串 |
| 设置 | `~/Library/Application Support/solomd/settings.json`；最近文件、阅读宽度、外观、AI 连接信息 |
| 专注模式 | 只让当前块保持不透明，其余块降低透明度的排版模式 |
| NSH | Longbridge 的 Native Shell，Rust 原生 UI 框架；本产品固定 0.12.0 |
| RichEditor | NSH 的 ProseMirror/Tiptap 风格富文本编辑器；文档、选区、事务、插件都在 Rust 中 |
| EditorSession | RichEditor 的共享会话句柄；视图和业务代码通过它读写同一个文档 |
| ExtensionManager | 把 starter kit 与 table kit 解析成 schema、插件和命令表的对象 |
| 事务（transaction） | 一次可撤销的文档修改；命令、AI 替换和源码切回都通过它提交 |
| `dynamic` | NSH 的响应式子视图构造器；用于按信号切换富文本 / 源码模式 |
| 代码高亮 | syntect 把代码块 token 颜色算成 RichEditor 行内 decorations；不改文档内容 |
| Mermaid 节点 | 编辑器内的 `mermaid` atom 节点，attrs.source 存围栏原文；保存时转回 ```mermaid 围栏 |
| Mermaid 渲染 | `merman 0.12.5` 渲染 SVG，site config 关掉 htmlLabels（标签走 `<text>`，NSH 的 resvg 不认识 foreignObject）；按源文缓存 24 条 |
| 导出 HTML | 用 `markdown` crate 转 GFM HTML，内联当前浅色/深色主题 |
| 导出 PDF | 写临时 Markdown，转换器出完整 Typst 文档，插入版式覆盖后交 `typst compile`；缺转换器或 typst 时只报错 |
| 打字机模式 | 选区变化时把光标行滚到视口上方约 42% 的排版模式 |
| 标签页 | 同一窗口内的独立 Document；切换时交换 Document，保留各自撤销历史 |
| 查找 | 查找条把查询（区分大小写、正则、整词、选区范围）写进 RichEditor 的 `search` 扩展；匹配高亮与 findNext/replaceNext/replaceAll 由该扩展执行 |
| 快速打开 | `⌘P` 浮层，按路径子串过滤最近文件，回车/点击打开 |
| 引用式链接定义保真 | 打开/切回富文本时从 mdast 摘出 `[id]: url "title"` 原文，保存时附在正文后写回（使用处仍序列化为内联链接） |
| HTML 原文保真 | 打开时由 mdast 记录 HTML 注释与 HTML 块/内联标签原文；保存时把序列化加在 `<` 等字符前的转义反斜杠换回原文 |
| 外部冲突 | 磁盘 mtime 变化且本地有未保存修改；状态栏提示并暂停自动保存 |
| 崩溃草稿 | 未保存内容每 2 秒写到设置同目录的 `drafts/`（明文 JSON，最多 50 份、单份 8 MiB）；启动恢复成带 `•` 的标签，保存或干净后删除 |
| 快捷键速查 | `⇧⌘/` 在遮罩里两栏列出文件、编辑、查找与视图的快捷键，键位画成键帽 |
| 选区浮动条 | RichEditor 的 `bubble_menu`：有选区时浮出加粗/斜体/删除线/行内代码与「AI 写作」 |
| 阅读模式 | 只读视图（⌘⇧Y 或标题栏「阅读」）：编辑器 `editable(false)`，隐藏格式栏、选区浮动条与 AI 浮层 |
| 斜杠菜单 | 空段落输入 `/` 时浮在光标下方的块插入列表；继续输入按名称/命令过滤，选中后删掉 `/查询` 再执行对应块命令 |
| Callout | `> [!NOTE]` / `TIP` / `IMPORTANT` / `WARNING` / `CAUTION` 块引用；插件给顶层块引用挂底色类，`[!TYPE]` 标记写盘时还原不转义 |
| 复制为富文本 | 当前选区按 Markdown 序列化再转 GFM HTML 片段，与纯文本一起写进剪贴板 `ClipboardItem` |
| AI 复核 diff | `aiReview` 节点内嵌 NSH `DiffView`（分栏、行内单词级高亮）对比原文与建议 |
| 阅读进度 | 编辑器顶部 2px 细线，长度按滚动偏移占可滚范围的比例；随 `on_scroll` 的 `content_size` 更新 |
| 中文加粗修复 | 把 `**（重点）**` 改成 `（**重点**）`，让 CommonMark 识别强调 |
| 目录块 | `[toc]` 解析成 `toc` atom 节点；按当前标题生成可点击目录，保存时还原为 `[toc]` 段落 |
| 转换器 | 导出用的外部程序：优先 `weavon`，找不到时回退 `pandoc`；两者参数面一致 |
| 排版模板 | PDF 的版心预设：阅读稿 / 打印稿 / 手稿；只覆盖页边距、字号、行距与段首缩进，语法高亮仍由转换器模板负责 |
| 版式覆盖 | 插在转换器模板参数之后、正文之前的一段 Typst 代码，用于盖掉 A4 与页边距 |
| 导出 Word/ePub/Typst | 与 PDF 共用转换器；Word 为 docx，ePub 为 epub，Typst 为 typ |
| 数学节点 | `$...$` → `mathInline`，`$$...$$` → `mathBlock`；RaTeX 画成 canvas，保存时还原 TeX；写盘用 `SOLOMDMATH…` 占位符避开 Markdown 转义 |
| LaTeX 分隔符兼容 | `\(...\)` / `\[...\]` 在粘贴、插入与打开时规整为 `$...$` / `$$...$$`；未改动的公式保存时还原成原分隔符 |
| MathML 导出 | 导出 HTML 与「复制为富文本」把常用 LaTeX 转成离线 MathML（`mathml.rs`）；PDF 由 typst、Word 由转换器出 OMML |
| 表格命令 | 表格菜单通过命令表执行 addRowBefore/After、addColumnBefore/After、deleteRow/Column/Table、toggleHeaderRow，以及 moveTableRow/moveTableColumn 上下移行、左右移列 |
| 图片 src 解析 | 富文本图片 NodeView 解码 `file://` 本地地址、`%XX` 百分号编码与 `localhost/`；其他 src 原样交给 NSH |
| 脚注引用/定义 | `[^id]` → `footnoteRef`，`[^id]: text` 摘出后追加为 `footnoteDef`；保存还原 |
| 导入配色 | 读取 NSH 主题 JSON，经 `tokens_of` 校验后 `set_tokens`，原文存入 settings |
| 钴蓝（cobalt） | 默认配色；浅色宣纸白配钴蓝强调，深色蓝灰石面配天蓝强调；配色映射参考 Gmark 默认主题 |
| 打印预览 | 用转换器 + typst 生成临时 PDF，再 `open_path` 交给系统查看器 |
| 代码块复制 | 自定义 codeBlock NodeView 的复制按钮，把 node.text_content 写入剪贴板 |
| 图片 lightbox | 自定义 image NodeView 点击后把 src 写入 lightbox 信号，全屏浮层显示 |
| AI 复核块 | 文档内的 aiReview atom 节点，并排显示原文与 AI 建议；接受替换，拒绝恢复原文 |
| 命令面板 | `⇧⌘P` 浮层；按标签与英文关键词过滤已有动作（菜单、视图、导出、AI、设置），回车执行第一项 |
| 设置中心 | `⌘,` 浮层；按分组列出外观、排版、文档、编辑、导出与 AI 的互斥选项，顶部可搜索 |
| 分屏预览 | 源码模式下的左右并排视图：左侧源码编辑器，右侧只读 RichEditor 预览，改动 180ms 防抖重建 |
| 行尾符切换 | 状态栏显示当前 LF / CRLF；文件菜单、命令面板与设置中心可显式切换，保存按新行尾符写盘 |
| 保存编码 | 磁盘文件的编码；UTF-8 直接采用，否则用 chardetng 探测（如 GBK）；保存按原编码写回，可在菜单或设置里切换 |
| 源码折叠 | `fold.rs` 把 front matter、标题层级、围栏代码块与 Callout 换算成 Editor 的 fold_ranges |
| 公式编辑弹窗 | 点击块级公式打开，输入 TeX 时实时排版预览，保存通过 set_node_attr 写回节点 |
| Mermaid 检视 | 点击 Mermaid 图表打开的全屏浮层，显示矢量图，支持 50%–300% 缩放与重置 |
| 富文本折叠 | rich_fold 插件记录折叠的标题/Callout 位置；节点装饰 display:none 隐藏内容，装饰视图渲染折叠箭头按钮；状态不进文档 |
| 导航历史 | 记录大纲、目录、查找跳转前的标签、路径、选区位置、模式与源码行号；⌥← / ⌥→ 后退/前进 |
| 表格增强 | table kit 开启 fullWidth，宽列自动折行并铺满阅读栏；表头单元格样式 sticky top 0；行列可拖动调整 |
| 自动配对 | rich_autopair 插件处理 `()[]{}` 输入与右括号跳过；源码模式沿用编辑器语言自带的括号/引号/反引号配对 |
| 格式化文档 | `format_markdown` 用解析+规范序列化重写当前 Markdown；主要在源码模式生效（富文本保存本身已规范化） |
| 复制为 Markdown | 选区按 Markdown 序列化后写入剪贴板纯文本 |
