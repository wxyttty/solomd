# Agent Note: 用 NSH search 扩展替换自研查找

Status: implemented

## Problem

0.9 的查找由 `nsh/src/find.rs` 逐文本节点找子串：没有匹配高亮，没有正则，跨文本节点（例如半句加粗、半句正文）的匹配会被拆开。0.10 的 `rich_editor/extensions/search.rs` 从 `prosemirror-search` 移植了完整实现：正则以 `regex` 线性匹配，大小写不敏感折叠 Unicode，匹配范围画成 inline decorations，命令表提供 `findNext`/`findPrev`/`replaceNext`/`replaceAll`，替换支持 `$1` 分组。

## Decision

- `Document::new` 把 `search::search(SearchOptions::default())` 加进插件列表，匹配装饰用插件自带的 amber 类。
- 命令表在 `manager.commands()` 克隆出来的 `CommandRegistry` 上调用 `search::register_commands`，再包回 `Arc`；`Document` 的 `run_command` 因此能直接跑 `findNext`/`findPrev`/`replaceNext`/`replaceAll`。
- `Document` 新增 `set_search`、`search_snapshot`、`select_search_match` 三个方法：查找条只把查询、大小写、正则、替换词写进编辑器状态，再把匹配范围和选中下标读回来显示「n / m」。
- 非正则查询设 `literal(true)`，保持旧查找对反斜杠的字面语义；正则查询不设，替换因此能用 `$1`。
- 删掉 `find.rs` 与 `mod find`，不再保留第二套匹配实现。
- 查找条新增「正则」开关；源码模式把它传进 `EditorSearch::regex`，两种模式行为一致。
- 匹配高亮、上一个/下一个、替换、全部替换全部交给插件；「替换」跑 `replaceNext`（替换当前匹配并选中下一个），「全部替换」跑 `replaceAll`（一个事务、一次撤销）。

## Alternatives considered

- **保留自研匹配，只借插件画高亮**：要同时维护两套位置口径（自研 UTF-16 偏移与插件装饰），替换和跳转还得自己写；插件已经提供全部命令，保留自研等于白留一份代码。
- **保留 `find.rs` 做没开正则时的快速路径**：两套实现的行为迟早分叉（大小写、跨节点、转义），而且 `regex` 已编译成正则，性能不再是理由。
- **非正则查询也用插件的转义语义（`literal(false)`）**：能支持查询框里写 `\\n` 找换行，但旧用户输入 `\\d` 这类字面文本会被改写语义，且替换框里 `$1` 会被展开；保持字面更不意外。
- **查找条自己实现正则开关和替换语法**：插件已经支持，重复实现没有收益。

## Consequences

- 收益：匹配带底色高亮，当前匹配颜色更深；支持正则与分组替换；跨加粗/正文边界的半句也能命中。
- 收益：删除 84 行自研查找代码，查找条与源码模式共用一套「查询 + 大小写 + 正则」语义。
- 代价：插件把装饰类名写死为 amber（`bg-amber-400/30`、`bg-amber-400/70`），不跟应用配色走；要换色需在 `SearchOptions` 传类名。
- 代价：正则非法时插件不返回匹配，查找条显示「无匹配」，不提示语法错误。
- 代价：每次匹配变化都重派发一次 `setSearchState` 事务（元数据 + 装饰），编辑后 120ms 防抖时也一样，大文档下多一次扫描。

## Verification

- `cargo check`、`cargo test`、`cargo build` 全绿；34 个测试二进制全部通过，含 `find_bar.rs` 原有三条与新增 `regex_search_counts_pattern_matches`。
- 冒烟：`./target/debug/solomd /tmp/solomd-smoke.md` 启动后进程存活 5 秒。
- 0.10 升级本身另见 [NSH 0.9 升级记录](../architecture/2026-12-09-nsh-0-9-and-weavon-export.md) 之后的版本升级提交；本次升级零适配改动，`nsh check` 与 `nsh build` 通过。
