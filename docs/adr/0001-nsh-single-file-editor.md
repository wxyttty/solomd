# ADR 0001：用 NSH 重写为单文件编辑器

- 日期：2026-11-30
- 状态：已采纳

## 背景

旧版 SoloMD 以「vault + Agent 平台」为中心：Tauri/Vue 与 GPUI 两套实现，功能包含知识库、Recipe、MCP、Git/WebDAV 同步、白板、双链、多 vault。产品定位与维护成本都偏离「打开一个 Markdown 文件就开始写」。

新定位要求：Typora 式单文件编辑器，只多改写、续写、翻译、格式化、润色五项 AI 能力；Rust 实现；UI 框架使用 Longbridge NSH 最新稳定版。

## 决策

1. 新建 `nsh/` 工程，纯 Rust，使用 NSH 0.7.2 stable。
2. 编辑器使用 NSH `RichEditor`，不引入 WebView、QuickJS 或第二套富文本编辑器。
3. 文档模型围绕单个 `.md`：不要求文件夹、不建 vault、不做索引。
4. AI 只接 OpenAI 兼容 `/chat/completions`，key 存本机 `settings.json`（0600），避免系统钥匙串授权弹窗。
5. 旧 Tauri/GPUI 代码归档到分支 `archive/pre-nsh`，从主工作区移除。

## 备选方案

- **保留 GPUI，只裁功能**：编辑器底座与 NSH 不兼容，仍需维护 zed/gpui-component/zorite 三方锁步；不满足「UI 框架用 NSH」。
- **TSX + Rust 混合**：NSH 的 RichEditor 生态示例多为 TSX，开发更快；但会引入 QuickJS，违背「Rust 实现、极速启动」。
- **WebView 编辑器**：可复用成熟 Web Markdown 编辑器；但启动、内存和原生感都退步。

## 后果

- 首版获得原生输入、IME、系统菜单与单文件启动；没有 JS 运行时。
- NSH 仍是 0.7.x，`RichEditor` 缺少数学公式、Mermaid 与代码高亮；这些要在 app 层用 node view、decoration 或后续扩展补齐。
- 首版只验证 macOS；Windows/Linux 需要后续实机验证。
- 旧功能与旧文档不再维护；需要查阅时使用 `archive/pre-nsh` 分支。
