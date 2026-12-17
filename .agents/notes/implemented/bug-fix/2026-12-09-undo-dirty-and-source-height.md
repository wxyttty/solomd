# Agent Note: 撤销后的未保存标记与源码视图尺寸

Status: implemented

## Problem

两处用户可见的错：

- 编辑后标签页与标题都显示 `•` 未保存标记，撤销回到已保存内容后标记不消失。
- 源码模式写死 `.h(px(680.0))`，窗口更高时编辑器提前结束，下方露出窗口底色。

## Decision

- `Document::refresh_dirty` 按**内容比对**重算 `dirty`：读磁盘文件，与 `current_markdown()` 一起去掉 BOM、统一换行后比较；一致就清脏并刷新 `disk_stamp`。未命名文档没有磁盘参照，仍按改过即脏。
- `Document::undo` / `Document::redo` 收进 Document 层，走 `refresh_dirty` 而不是无条件置脏；应用层的 `undo`/`redo` 闭包改为调用它们并 `refresh()`。
- `refresh` 只在侧栏展开时计算大纲；`toggle_sidebar` 打开侧栏时补算一次。
- 源码编辑器保持固定高度，改为跟随可用的滚动高度用 `.bg(theme().background)` 兜底底色；不给它 `h_full` / `flex_1`。

## Alternatives considered

- **只在 `undo` 里清脏**：实现最短。但重做又会置脏，且手动删回原文也不该算脏；按内容比对才对得上"未保存"的含义。
- **给源码编辑器加 `h_full` 或 `flex_1`**：能撑满高度，看起来最直接。实测两者都会让 `Editor` 组件的查找联动失效——`source_mode_find_replace_uses_the_editor_search` 失败（替换后找不到 `dog`），因为组件依赖外部给的明确高度来建立布局。改为编辑器保持固定高度、底色由自身 `bg` 提供。
- **源码编辑器不给高度**：让父容器决定。实测编辑器直接塌陷，`id:source-editor` 查不到布局，查找联动同样失效。
- **只在外层滚动容器加 `h_full`**：会破坏打字机模式——外层固定成视口高度后，打字机依赖的滚动垫片失效，光标行跑到 y=898pt（`typewriter_mode_keeps_the_caret_near_the_upper_middle`）。
- **把 `on_change` 里的 `refresh_dirty` 去掉以避开源码模式的干扰**：试过。源码模式编辑走 `on_source_change`，但 `on_change` 也会触发；直接比对磁盘会把尚未落盘的源码判成"未改"。当前实现让两条路径各自维护脏标记，源码模式下 `on_source_change` 明确置脏。

## Consequences

- 收益：撤销回到已保存内容后，标签页与标题的 `•` 立刻消失；重做、手动改回原文同理。
- 收益：源码模式的代码区有自身背景色，不再露出窗口底色。
- 代价：每次文档变化都要读一次磁盘文件做比对（`refresh_dirty`）。文件通常在最热的页缓存里，实测未观察到可测延迟。
- 已知上限：源码编辑器高度仍是固定 680pt，窗口很高时下方是编辑器自身的背景色而非代码行。要真正做到整高，需要 NSH 的 `Editor` 支持在 `h_full` 下仍保持查找联动。

## Verification

- `cargo test`：74 项通过。新增 `tests/undo_dirty.rs`（写入后撤销，断言 `•` 消失且文件名仍在）。
- 回归锁定：`tests/source_find.rs` 在给源码编辑器加 `h_full`/`flex_1`/`.h()` 缺失时失败；`tests/typewriter_mode.rs` 在外层容器加 `h_full` 时失败。
- 打包：`nsh package --target macos` 产出 `.nsh/out/SoloMD.app`，`open` 后进程驻留。
