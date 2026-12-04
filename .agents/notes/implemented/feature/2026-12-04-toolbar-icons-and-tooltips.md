# Agent Note: 工具栏图标化与悬停提示

Status: implemented

## Problem

标题栏把九个动作用纯文字横排（大纲/最近/打开/保存/专注/打字机/查找/AI/源码），格式栏用 `☑ ❝ ▦ ▧` 这类字符拼图标，视觉上像未完成的脚手架。但换成图标会同时丢掉三样东西：

1. 读屏软件原来能读到的动作名；
2. 用户对「打字机」「大纲」「源码」这类非通用图标的识别线索；
3. 测试原来靠按钮文字定位控件的能力。

因此图标化不能只换形状，必须同时补无障碍名、可见提示和稳定的测试锚点。

## Decision

- 顶栏、格式栏、侧栏收起、AI 设置保存、标签页关闭一律走 NSH 的 `button()` 组件，不再用 `view().on_press()` 冒充按钮。组件负责角色、选中状态与按下语义；`focus_visible` 给键盘焦点底色。
- 每个图标按钮同时设 `.accessibility_label(中文名)` 与 `.test_id(中文名)`，测试用其中任一即可命中，与按钮内是否还有文字无关。
- 图标是内联 SVG：`icons.rs` 里 24×24 线性图形，`stroke="currentColor"`，经 `svg(ImageSrc::svg_markup(..))` 绘制，颜色跟随元素的文字色，明暗主题自动生效。
- 顶栏提示用 `.tooltip(hint_bubble(..))`（core 的 hint overlay），需要时带快捷键，例如「保存 ⌘S」。
- 格式栏提示不能用 `.tooltip()`：它固定 Placement::Top，提示会压在标签栏上。格式栏把 `overlay().hint(500ms).placement(Bottom)` 挂成按钮子节点，提示落在正文一侧。

## Testing

- `cargo check` / `cargo test` / `cargo build` 通过，32 个测试二进制无失败。
- 随附的测试契约调整：`ai_settings.rs` 改用 `ai-settings-save`（标题栏「保存」不再是文字节点，`nth` 前提消失）；`source_switch.rs` 的 `texts().contains("源码")` 改为 `wait_for("源码")`；`sidebar.rs` 由 `press("‹")` 改为 `press("关闭侧栏")`；`selection_ai.rs` 跟随状态栏文案。
- 实机验证：Quartz 移动真实光标后截图，确认「保存 ⌘S」「二级标题」以及状态栏「24 字符 · 1 行」三处提示正常显示。

## Alternatives considered

- **保留文字按钮，只调间距和分组**：可发现性最好，但九个中文词横排在 44px 顶栏里仍然读起来像菜单，与「现代、简约」目标冲突。
- **图标 + 可见文字并列**：一眼能懂，但九个「图标 + 两字」在 44px 里会挤成小字墙，回到起点。
- **用 nsh-base 的 `Tooltip` 组件控制方位**：它带 `placement` 参数，理论上是正解；实测把它交给 `.tooltip()` 后提示不渲染，只能退回 core 的 hint overlay。
- **只给顶栏加提示，格式栏靠无障碍名**：格式栏里的任务列表与引用图标仍有歧义，体验不一致。
- **用 `view().label(...)` 只补无障碍名**：读屏可用，但鼠标用户没有线索；且 `label` 与测试定位混在一起，不如 `button()` + 显式 `.accessibility_label` 清晰。

## Consequences

- 好处：图标观感统一，鼠标用户有提示，读屏有名字，测试不再依赖文案；控件语义回到组件层，后续加键盘或状态只需改 `button()` 一处。
- 代价：每个按钮多一层 SVG 绘制（按源码字符串缓存，同一个图标只解析一次）；格式栏提示依赖 core 的 overlay 机制，方位无法再细分（例如不能做右侧弹出）。
- 已知缺口：Tab 焦点遍历未在本机证实——NSH 0.8.0 的 `keyboard.rs` 写明焦点沿用平台既有行为，macOS 后端未见自建 Tab 焦点链。键盘可达性当前依靠菜单项与快捷键，`AGENTS.md` 也按这条约束写。
