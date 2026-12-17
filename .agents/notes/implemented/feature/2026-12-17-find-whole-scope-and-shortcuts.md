# Agent Note: 查找整词/选区范围与快捷键速查

Status: implemented

## Problem

查找条只有大小写与正则；NSH `search` 插件与源码 `EditorSearch` 都已有整词与范围；正则非法时查找条无反馈。快捷键散落菜单，无总览。

## Decision

- `Document::set_search` 改收 `SearchSpec`（查询、大小写、正则、整词、替换词、可选范围），正则非法时清空匹配并返回错误；查找条显示「正则无效」。
- 查找条加「整词」「选区」两个开关；选区开关按下时抓当前编辑器选区为范围，正文一改（120ms 防抖回调）即清掉范围与开关，避免偏移失效。
- 源码模式同步把 `whole_word` 与 `in_selection` 传给 `EditorSearch`；选区范围只用于富文本模式，源码模式按开关提示「选区范围只用于富文本模式」。
- 「查看」菜单加「快捷键速查」（`⇧⌘/`），遮罩浮层两栏列出文件/编辑/查找/视图快捷键，Esc 或点击遮罩关闭。

## Alternatives considered

- 选区范围跟随选区实时变化：搜索范围会随用户点击跳走，替换目标不稳定；抓一次、改内容即失效更可预期。
- 正则非法时只在状态栏报错：状态栏消息会被后续动作覆盖；条内固定位置显示更直接。
- 速查用原生帮助菜单或导出文档：菜单栏原生菜单在测试与现代 UI 里都不便发现，浮层可一条快捷键呼出。

## Consequences

- 收益：查找行为与源码模式对齐；错误正则有即时反馈；快捷键可一屏查阅。
- 代价：选区范围在正文一改后需要重新按「选区」；正则错误详情（如 unclosed group）不显示，只写「正则无效」。
- 验证：`cargo test --test find_bar`（6 项：含 `whole_word_skips_partial_matches`、`invalid_regex_reports_in_the_bar`）；`cargo test --test shortcuts`。
