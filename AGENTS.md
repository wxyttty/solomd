\<!-- MINI-TRELLIS:START -->

# Mini-Trellis 工作约定

本仓库使用 mini-trellis 薄壳工作流（skills：shape / verify / finish）。

## 三档模式（接到开发类请求先定档；Direct 是默认）

- **Direct**：明确、局部、低风险 → 直接实现，完成后 verify。零提问、零任务文件。
- **Shaped**：存在 1\~5 个影响方向的决定（用户可见行为 / API 契约 / 数据模型 / 安全边界 / 不可逆架构 / 范围）→ 先 shape，产出 `.mini/tasks/current.md`，再实现、verify。
- **Structured**：跨会话 / 多个独立可交付物 / 大迁移 → shape 后升级为 spec + tickets（to-spec / to-tickets 类技能），不在单会话里硬扛。

判定权在模型；用户说"正式点 / 走流程"即升档，说"直接做"即降档。

## 提问预算（shape 内执行）

只问同时满足：无法从代码库推断 · 非 agent 可自主决定的实现细节 · 猜错会返工或改变上述六类边界 · 对本任务 blocking。
预算：tiny 0 / normal 3 / high-risk 5 次用户决策；耗尽后采用推荐答案写入 TASK.md 的 Assumptions 段继续开工。
唯一例外：destructive / security / data-loss 必须问。

## 两条铁律

1. 改代码前：查看最近的同类实现、相关测试、CONTEXT.md 与相关 ADR；不问仓库能回答的问题。
2. 报告完成前：verify（对照 TASK.md 的 Acceptance + lint / typecheck / tests）必须先过。

## 持久化唯一标准

只有"再发现成本 > 维护成本"的知识才落盘：词汇 → CONTEXT.md，不变量 → 本文件，难逆转决策 → docs/adr/。其余留在代码、测试与 git history。

\<!-- MINI-TRELLIS:END -->

# SoloMD 编码规范与不变量

> 产品 = `nsh/` 单一 crate：单文件 Markdown 编辑器 + 五项 AI 写作。旧 Tauri/GPUI 实现已归档在分支 `archive/pre-nsh`，新代码不得引用。词汇表见 `CONTEXT.md`。

## 产品边界

- 必须保持单文件启动：打开一个 `.md` 就能编辑；不得要求先打开文件夹或建立 vault。
- 不得重新引入知识库/RAG、聊天面板、工具调用、Recipe、MCP、Git/WebDAV 同步、版本历史、白板、双链、标签、多 vault。
- AI 只保留改写、续写、翻译、格式化、润色五项动作；不得把 AI 扩成通用聊天或 agent。
- 首版只声明 macOS 已验证；Windows/Linux 代码保持可编译方向，不得声明已验证。

## 技术底座

- NSH 固定 0.10.0 stable（`nsh-core` / `nsh-base` / `nsh-platform-macos`）；不得切 nightly 或 git main。
- 升级 NSH 时，必须同时改 `nsh/Cargo.toml` 的五处版本（三个 `[dependencies]` 加 `nsh-engine`、`nsh-testing`）并跑通 smoke。
- 导出走 `weavon`，缺省回退 `pandoc`；PDF 两者都只经 `typst` 出字，缺 `typst` 时报错而不是交出汉字为 `?` 的 PDF。
- 纯 Rust，无 TSX/JS 运行时；不得引入 QuickJS、webview 编辑器或 Tauri。
- RichEditor 是编辑器内核；新增编辑能力优先用 schema/extension/command/node view，不得另写第二套富文本编辑器。
- 不得在 app 内 fork NSH 源码；需要特殊行为时在 `nsh/src` 封装。

## 文档与 Markdown

- `nsh/src/document.rs` 的 `Document` 是唯一文档模型。
- 同一个 `EditorSession` 必须从启动用到退出；载入新文件用 `session.update_state`，不得替换 session 而不重建视图。
- 保存必须原子写：同目录临时文件 + `fsync` + `rename`。
- front matter 必须原样保留；CRLF/LF 必须保持。
- 图片在编辑期用绝对路径，保存时转回文档目录相对路径；不得把绝对路径写进磁盘 Markdown。
- Markdown 序列化允许规范化列表符号和空行；不得丢 front matter、表格、任务列表、代码围栏。

## AI

- 只接 OpenAI 兼容的 `/chat/completions`；base URL 必须可配置。
- API key 必须存本机 `settings.json` 的 `ai.api_key`，保存时把文件权限设为 0600；不得写日志，不得调用系统钥匙串。
- 请求必须在后台线程执行；引擎线程只轮询 channel，不得阻塞。
- AI 结果必须可替换、插入、复制；空选区时除续写外必须先提示选中文字。
- 只发选区或续写上下文；不得把整篇文档发给未配置的供应商。

## UI 与状态

- 状态用 NSH Signal；富文本/源码切换必须用 `dynamic` 读 `source_mode` 并在同一处重建视图。
- 不得在持有 `RefCell` borrow 时调用会再读 `Document` 的 `refresh`；先让 `Document` 方法返回结果，再刷新 UI。
- RichEditor 的 classes 必须从 `theme()` 读色，不得硬编码颜色。
- 标题栏、状态栏、AI 浮层必须使用主题 token；不得写死浅色背景。
- 动作按钮（工具栏、格式栏、浮层里的操作）必须用 NSH 的 `button()` 组件并带中文无障碍名，不得用裸 `view().on_press()` 冒充；列表行与标签页本体用 `view().on_press()` 时可以，但必须声明 `role` 与选中状态。
- 图标按钮必须有悬停提示：顶栏用 `.tooltip(...)`；格式栏把 `overlay().hint(...).placement(Bottom)` 挂成按钮子节点，避免提示盖住上方标签栏。
- UI 测试按无障碍名或 test id 定位控件，不得依赖按钮里的文字。
- 新增交互必须同时有键盘可达路径（菜单或快捷键）。
- 主窗口不得设 `CanJoinAllSpaces`，也不得用 `orderFrontRegardless` 抢前置：前者让窗口脱离台前调度（Stage Manager）的分组、切到其他应用时留在原地被遮挡，后者会把窗口压在别人上面。窗口仅在进程内首次激活时居中。

## 验证

代码改动完成后必须执行：

```sh
cd nsh
cargo check
cargo test
cargo build
```

启动冒烟：

```sh
cd nsh
./target/debug/solomd /tmp/solomd-smoke.md > /tmp/solomd-run.log 2>&1 &
SPID=$!
sleep 5
kill -0 $SPID && echo RUNNING-OK
kill $SPID
```

`cargo test` 必须覆盖：Markdown/front matter/CRLF 往返、图片路径往返、AI SSE 解析、源码模式切换、选区弹出 AI 面板。

声明“已完成/已修复”前必须有编译、测试或运行证据；不能跑的部分必须说明未验证。
