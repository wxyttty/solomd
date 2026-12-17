# Agent Note: 升级 NSH 0.9.0 与 weavon 导出

Status: implemented

## Problem

NSH 0.8.1 到 0.9.0 是一次破坏性升级：Rust 端与 TSX 对齐命名，0.8 的旧别名被删除而不是保留。同时导出链路原先把 `pandoc` 写死，而本机已改用 weavon。

## Decision

- `nsh/Cargo.toml` 的五个 crate 全部固定 0.9.0：`nsh-core`、`nsh-base`、`nsh-platform-macos`，以及 dev-dependencies 里的 `nsh-engine`、`nsh-testing`。`nsh/nsh.json` 的 `"nsh"` 改为 `">=0.9, <0.10"`。
- 剪贴板 API 跟随 0.9：`set_clipboard` → `set_clipboard_text`，`clipboard_string` → `clipboard_text`。这是本仓在 0.9 中唯一命中的破坏性 API。
- 导出转换器改为运行时选择：`weavon` 优先，找不到时回退 `pandoc`。两者参数面一致，差别只在 PDF —— weavon 不指定 `--pdf-engine` 时用内置引擎，缺中文字体时汉字画成 `?`。
- 导出列表里的 LaTeX 换成 Typst：菜单项「导出 Typst…」写 `.typ`，由 weavon 的 `-t typst` 生成，产出可直接 `typst compile` 的源码。LaTeX 不再出现在导出菜单和文档里。
- PDF 一律显式传 `--pdf-engine=<typst 的绝对路径>`；缺 `typst` 时报错，不退化到内置引擎。转换器本身都不带字体，交出汉字为 `?` 的 PDF 比报错更糟。
- `typst` 与转换器走同一套查找：`locate` 先查 `/opt/homebrew/bin`、`/usr/local/bin`、`/usr/bin`，再沿 `PATH` 兜底。两者都必须能接受绝对路径调用。
- 调用转换器时显式设 `current_dir` 为导出目标所在目录（`work_dir_for`）。转换器在自己 cwd 里写临时文件，Finder 启动的 app 的 cwd 是只读的 `/`，PDF 转换会以 `/: Read-only file system` 失败。
- AI 面板标题栏新增「动作」`MenuButton`，承载五项写作动作；删掉根视图上的 `on_context_menu`。原先的根视图右键监听会先于编辑器内置菜单命中，把 RichEditor 的剪切/复制/粘贴/全选（以及 macOS 的 Services）替换成应用自己的四项。删掉后编辑器的右键回到平台自带的编辑菜单。
- AI 预览与 AI 复核块里的建议栏改用 `TextView` 渲染 Markdown（预览开 `streaming: true`，复核块不开）。原文栏仍是纯文本，逐字显示。

## Alternatives considered

- **只升 crate 不升 CLI**：本机原本是 0.8.1 CLI，看似能跑到 0.9 crate。但 CLI 与 crate 版本不一致时 `nsh check`/`nsh build` 读的 describe 描述会误导，且新 crate 的 `nsh.json` 版本要求会让旧 CLI 直接拒绝执行。实际升级方式是 `cargo install-update nsh-cli`——本机的 `nsh` 是 cargo 装的可执行文件，不是 NSH 发行版，`nsh update` 会报 "not an installed distribution" 并拒绝。
- **把 AI 五项做成编辑器右键菜单的附加项**：看起来更贴近"选中即操作"。但 0.9 的 RichEditor 自带右键编辑菜单（含拼写、替换、Services），要保留它就不能在根视图监听；而编辑器内部没有暴露"追加应用菜单项"的接口。折中成面板内的「动作」菜单，代价是多一次点击。
- **PDF 允许 weavon 内置引擎兜底**：能让没有 typst 的机器也出 PDF。实测汉字全部变成 `?`，对一个中文写作产品等于交付损坏文件，因此否决。
- **沿用进程继承的 cwd 调转换器**：命令行里一直这么跑，从没出问题。但 Finder 启动的 app 的 cwd 是只读的 `/`，weavon 造 PDF 时在 cwd 建临时目录，直接失败；docx/epub/typ 不走那条路径，所以只有 PDF 坏。改成 `current_dir(目标目录)` 后，导出全部可用。
- **PDF 引擎只传 `--pdf-engine=typst` 这个名字**：命令行里跑得通，实现也最短。但从 Finder 启动的 app 只继承 launchd 的精简 `PATH`（`/usr/bin:/bin:/usr/sbin:/sbin`），转换器按名字找不到 Homebrew 里的 typst，会报"需要安装"。改成绝对路径后，引擎查找与应用自身的 `locate` 一致。
- **保留 LaTeX 导出并与 Typst 并列**：两个菜单项看似更完整。但使用者只用 typst，LaTeX 需要额外的 TeX 分发才能编译，留着等于多一个装不上的出口；直接换掉，菜单里只留能真正用起来的一项。
- **AI 预览只换 `TextView` 不开 `streaming`**：实现更简单，但每来一个 delta 就整份重新解析；0.9 的增量解析正是为流式设计的，直接开启。
- **复核块也开 `streaming`**：复核块在结果完成后渲染一次，不会增长，开 streaming 只是多一层状态。

## Consequences

- 收益：菜单栏「AI」子菜单与面板「动作」菜单都能触发五项动作，编辑器的右键恢复为平台编辑菜单（剪切/复制/粘贴/全选、Services）。
- 收益：AI 预览与复核块里的建议按 Markdown 排版，`**加粗**`、`## 标题`、代码围栏不再以标记字面显示；流式追加只重排末尾变化的块。
- 收益：weavon 是单文件 Rust 二进制（8.98MB），不再依赖 Haskell 的 pandoc；没有 weavon 时仍可用 pandoc。
- 代价：右键菜单里的「AI 设置…」入口消失，只剩菜单栏和面板内的「设置」按钮。
- 代价：PDF 导出硬依赖 `typst`；只装了 weavon 或 pandoc 的机器导 PDF 会直接报错。
- 代价：`nsh` CLI 必须 0.9 及以上，旧 CLI 下 `nsh check` 的 describe 版本会对不上。
- 已知上限：0.9 把单波浪线 `~text~` 的删除线语义去掉了，只有 `~~` 生效；此改动影响渲染，不影响磁盘 Markdown。

## Verification

- `cd nsh && cargo check`、`cargo test`、`cargo build` 全绿：33 个测试二进制共 69 项通过（36 个单元测试 + 集成测试，含新增的 `tests/ai_preview.rs`）。
- 冒烟：`./target/debug/solomd /tmp/solomd-smoke.md` 启动后进程存活 5 秒。
- 导出链路实测：weavon 产出 docx（PK 头、Word 2007+）、epub（EPUB document）、typ（含中文正文，`typst compile` 通过）；`--pdf-engine=typst` 产出的 PDF 回读为「标题 / 中文正文。」，未加该参数时回读为「??/?????」。
- 打包：`nsh package --target macos` 产出 `.nsh/out/SoloMD.app`（32MB、arm64、ad hoc 签名、`app.solomd.editor`），`open` 后进程正常驻留。
- 只读工作目录复现：`cd / && weavon /tmp/x/doc.md -o /tmp/x/out.pdf --standalone --pdf-engine=/opt/homebrew/bin/typst` 报 `Error producing PDF. /: Read-only file system (os error 30)`；把子进程 cwd 设成 `/tmp/x` 后 exit 0 并产出 `%PDF`。单测 `work_dir_is_the_target_directory` 守住目标目录与临时目录的兜底。
- GUI 环境复现：`env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin HOME=$HOME weavon doc.md -o out.pdf --pdf-engine=/opt/homebrew/bin/typst` 产出 PDF 回读为「标题 / 中文正文。」；同一命令把引擎写成 `typst` 则报 `'typst' not found`。新增单测 `pdf_engine_arg_is_an_absolute_path` 守住这一点。
- CLI：本机的 `nsh` 是 `cargo install` 装的 `nsh-cli`（不是 NSH 发行版），因此 `nsh update` 与 `nsh upgrade` 都不可用；升级只能走 `cargo install-update nsh-cli`。升到 0.9.0 后 `nsh check`（23.2s）与 `nsh build`（1m 5s）均通过。
- 未验证：Windows/Linux 上 weavon 的查找路径只覆盖 macOS 的 Homebrew 目录与 PATH；0.9 的 `auto_correct`/`scroll_margin` 等新特性本轮未接入。
