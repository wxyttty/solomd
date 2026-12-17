# SoloMD

单文件 Markdown 编辑器。Rust 原生，打开一个 `.md` 就开始写，不要求先建笔记库。比 Typora 多五项 AI 写作能力：改写、续写、翻译、格式化、润色。

## 现在能做什么

- **单文件启动**：`solomd note.md` 直接打开；也可以在应用内打开文件、另存为、从最近文件继续。启动页显示最近文件；打开有路径的文档后侧栏自动收起，标题栏「大纲」「最近」分别展开对应面板。
- **所见即所得**：标题、段落、粗斜体、删除线、行内代码、链接、引用、有序/无序/任务列表、代码块、表格、图片、分隔线。格式工具栏提供标题、加粗、斜体、删除线、行内代码、列表、引用、代码块、表格、图片与分隔线。
- **源码模式**：`⌘/` 在富文本与 Markdown 源码之间切换；切回时重新解析，保存时保留 front matter 与换行符。
- **图片**：粘贴或拖入图片，复制到文档同目录的 `assets/`，编辑时用绝对路径渲染，保存时写回相对路径。
- **代码、图表与公式**：代码块按语言做语法高亮；` ```mermaid ` 围栏在富文本中直接渲染为 SVG；`[toc]` 渲染为可点击目录；`$...$` 与 `$$...$$` 用 RaTeX 原生渲染。源码模式可改回围栏或 TeX 源码。
- **排版**：居中的阅读栏、明暗/跟随系统外观、专注模式（当前块高亮，其余淡化，`⌘⇧F` 或标题栏「专注」）、打字机模式（光标行保持在视口上方约 42%，`⌘⇧T` 或标题栏「打字机」）；暖纸、石墨、青瓷、玫瑰松、北欧五套配色，各自带浅色/深色。
- **导出与打印**：菜单可导出独立 HTML（内联主题、本地图片嵌成 data URI）、PDF、Word（docx）、ePub 与 Typst（`.typ`）；转换器优先用 `weavon`，找不到时回退 `pandoc`。PDF 有三种排版模板（阅读稿 / 打印稿 / 手稿，文件菜单「PDF 排版模板」切换），统一 A4、宋体正文、Menlo 代码、保留语法高亮，打印预览与导出共用同一模板。
- **多标签页**：同一窗口用标签页并排多篇文档；打开文件、`⌘T` 或标签栏 `+` 新建标签，关闭标签前会保存有路径的文档。每个标签保留自己的撤销历史、滚动位置和源码模式；重复打开当前文件不会新建标签。退出后再次启动会恢复上次打开的有路径标签和当前标签；带启动文件参数时只打开该文件。
- **配色**：暖纸、石墨、青瓷、玫瑰松、北欧五套内置配色，也可从查看菜单导入 NSH 主题 JSON。
- **插入与表格**：插入菜单可放图片、3×3 表格与目录；点击表格行/列把手会弹出内置菜单，可增删行列、合并/拆分单元格、切换表头或删除表格。
- **脚注**：`[^id]` 与 `[^id]: 内容` 解析成引用与文末定义，点击引用跳到定义；保存还原 Markdown。
- **代码块与图片**：代码块右上角显示语言和复制按钮；点击图片打开应用内 lightbox，按 Esc 或「关闭」退出。
- **查找与跳转**：`⌘F` 查找替换（区分大小写、正则、上一个/下一个、全部替换，匹配带高亮）；`⌘P` 过滤最近文件；`⌘⇧1` 打开大纲，`⌘⇧2` 打开最近文件。
- **文件安全**：每 2 秒检查磁盘 mtime；文件被其他工具修改时，干净的文档自动重载，有未保存修改时提示并暂停自动保存；保存前还会校验磁盘版本，冲突时拒绝覆盖，可从文件菜单重新载入。
- **中文细节**：编辑菜单可修复 `**（重点）**` 这类 CommonMark 不识别、紧贴中文括号的加粗写法。
- **状态栏**：光标行列、字数、字符数、行数、阅读时间。
- **AI 写作**：选中文字后可点浮出的「AI 写作」或从 AI 菜单选择改写/续写/翻译/格式化/润色，AI 面板标题栏的「动作」菜单同样可选；续写用光标前的文本作上下文。结果不直接覆盖原文，而是在原位置插入「原文 / AI 建议」并排复核块，点接受才替换，拒绝用撤销恢复原文格式。复核期间文档只读，AI 生成或复核期间不能切换标签、关闭或重新载入。只接 OpenAI 兼容接口；API key 存本机 `settings.json`（权限 0600），不写日志，也不使用系统钥匙串。AI 设置是独立弹窗，不会在打开 AI 面板时强制出现。

## 不做什么

- 不做知识库、RAG、聊天面板、工具调用、Agent、Recipe。
- 不做 MCP server、Git/WebDAV 同步、版本历史、白板、双链、标签、多 vault。
- 不做插件市场、主题市场、多人协作。

## 构建

需要 Rust 1.97 或更新版本。NSH 固定 **0.10.0 stable**，不追 nightly。

```sh
cd nsh
cargo run -- ../README.zh.md
```

测试与检查：

```sh
cd nsh
cargo check
cargo test
cargo build
```

`nsh/` 是 NSH 0.10.0 的 Rust 应用。开发时 `cargo run` 直接启动 macOS 后端；`nsh` CLI 需 0.10 及以上（`nsh upgrade`），`nsh check` 与 `nsh build` 已验证。PDF/Word/ePub/Typst 导出需要 `weavon` 或 `pandoc`（`brew install weavon`），PDF 还需要 `typst`（`brew install typst`）；未安装时只会报错，不影响编辑。

```sh
nsh package --target macos
```

## 使用

1. 启动 `solomd`，或执行 `solomd path/to/note.md`。
2. 直接输入；`⌘S` 保存，`⌘O` 打开，`⌘N` 新建。
3. 选中一段文字，点浮出的「AI 写作」，选择动作。
4. 首次使用 AI 前，从 AI 面板的「设置」或 AI 菜单打开独立设置窗口，填 provider、base URL、模型和 API key。
5. `⌘⇧1` 打开大纲，`⌘⇧2` 打开最近文件；`⌘/` 切换源码模式。
6. `⌘F` 查找替换，`⌘P` 快速打开最近文件，`⌘T` 新建标签页，`⌘W` 关闭标签页；文件菜单可导出 HTML/PDF/Word/ePub/Typst。
7. 查看菜单或标题栏按钮可切换专注模式与打字机模式；快捷键分别是 `⌘⇧F` 和 `⌘⇧T`。

## 设计取舍

- **单文件优先**：状态、最近文件与设置都不依赖文件夹；没有 vault 概念。
- **原生编辑器**：UI 与编辑器都是 NSH 原生视图，没有 WebView、没有 JS 运行时。
- **Markdown 是磁盘格式**：富文本只在编辑期存在；保存时序列化为标准 Markdown。
- **AI 是写作动作，不是聊天**：只处理选区或续写上下文，不读整个笔记库。

## 目录

```
nsh/
  src/lib.rs      应用骨架、标题栏、格式工具栏、侧栏、状态栏、AI 浮层
  src/document.rs 文档模型、Markdown/front matter/图片路径、原子保存
  src/settings.rs 最近文件、会话标签、阅读宽度、字号与行距、外观、AI 连接信息
  src/ai.rs       OpenAI 兼容流式客户端、五项动作提示词
  src/highlight.rs syntect 代码块高亮（RichEditor decorations）
  src/mermaid.rs  Mermaid 围栏 ↔ atom 节点、SVG 渲染
  src/export.rs   HTML 导出、PDF 排版模板、weavon（缺省 pandoc）/typst 导出
  src/find.rs     当前文档查找匹配（UTF-16 位置）
  src/code_block.rs 代码块语言标签与复制按钮
  src/image_view.rs 图片点击与 lightbox
  src/toc.rs      `[toc]` 目录 atom 节点与标题跳转
  src/math_nodes.rs 行内/块级公式节点与 Markdown 往返
  src/math_render.rs RaTeX 公式排版与 canvas 绘制
  theme.json      暖纸色主题（浅色/深色）
  nsh.json        应用元数据、文件类型、打包配置
docs/adr/         架构决策
```

## 状态

- macOS 已验证：编译、单元测试、UI 测试、真实窗口启动。
- Windows/Linux 代码保持可编译方向，尚未验证。
- 系统打印对话框未接入，打印走“打印预览”生成 PDF；Mermaid、公式与脚注使用源码模式编辑源码；HTML 导出保留公式的 TeX 文本，PDF/Word/ePub/Typst 由 weavon 或 pandoc 排版。
- 每个标签持有独立 `Document` 与历史栈，切换后撤销/重做仍可用；滚动位置和源码模式不随标签恢复。

## 许可与致谢

MIT。编辑器内核来自 [NSH](https://github.com/longbridge/nsh) 的 `RichEditor`，其 ProseMirror/Tiptap 移植部分遵循 MIT；数学公式排版来自 NSH 的 RaTeX 与 KaTeX 字体（OFL）。架构参考了 Typora、Nomo、ArcMD、markgo 等编辑器的交互取舍。
