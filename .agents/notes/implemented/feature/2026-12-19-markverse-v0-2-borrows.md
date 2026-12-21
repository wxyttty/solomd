# Agent Note: 吸收 MarkVerse v0.2.0/v0.2.1 的可迁移改动

Status: implemented

## Problem

参考仓库 MarkVerse 拉到 v0.2.1（96e244c）。新版本包含 Merman+ELK 图表引擎、实验性知识图谱、表格行列拖拽重排、响应式侧栏、目录长标题 Tooltip、file:// 图片与 percent 解码、Windows Quick Look、设置页无障碍与去掉旗帜图标。需要挑出在 SoloMD 边界与 NSH 0.10.1 上能低成本落地的部分。

## Decision

- 表格行列重排：NSH 0.10.1 表格命令表带 `moveTableRow` / `moveTableColumn`（参数 `table`、`from`、`to`）。表格把手菜单在行列操作后新增「上移行/下移行」「左移列/右移列」，越界时提示已在首/末行（列），通过 `run_command_args` 执行，走撤销栈。
- 目录长标题 Tooltip：侧栏大纲行挂 `tooltip(hint_bubble(标题全文))`，截断时悬停可见全文。
- `file://` 图片：`image_view::resolve_src` 解码 `file://`（含 `localhost/` 与 Windows 盘符前多余的 `/`）和 `%XX` UTF-8 百分号编码，再交给 NSH 图片解码；文档里保存的 src 原文不改。

## Alternatives considered

- Merman 0.12.5 + ELK + merman-export 替换 mermaid-rs-renderer：能扩到更多图表与 CJK 标签、outlined SVG，但 MarkVerse 该版本 `rust-version = 1.100`，SoloMD 声明 1.97；且 merman SVG 是否被 NSH SVG 渲染器完整支持未验证，PNG 路线要新接字体上下文。先记为候选。
- 表格行列拖拽（而非菜单上下移）：需要在 NSH 表格 NodeView 之外做手柄拖拽与落点计算，成本大；带撤销的菜单重排先覆盖能力。
- 知识图谱、双链、#标签：违反「不做知识库/双链/标签」边界。
- Windows/macOS Quick Look：平台扩展（Swift/资源管理器集成），不进 NSH 单文件应用。
- i18n 去除旗帜、设置页 Tab 语义：本应用无多语言选择器；AI 设置弹窗字段已有标签，无对应缺口。
- Mermaid 多图 SVG ID 隔离：SoloMD 每张图独立 SVG 节点、导出 HTML 不内联 Mermaid，无此冲突。

## Consequences

- 收益：表格行/列可顺序调整且可撤销；大纲截断标题悬停看全文；带 `file://` 与百分号编码的本地图片能显示。
- 代价：表格重排在菜单里而非拖拽手柄；`file://` 图片只在显示层解码，保存后 src 仍为原文。
- 验证：`cargo test --lib`（含新单测 `moves_table_rows_and_columns`、`resolves_file_uris_and_percent_encoding`）、全量 `cargo test`、`cargo build`、启动冒烟与 `nsh check` 全绿。
