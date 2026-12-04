# Agent Note: 主窗口脱离台前调度

Status: implemented

## Problem

用户反馈：在开启台前调度（Stage Manager）的 macOS 上，切到别的应用后，SoloMD 窗口不会像其他应用那样收进左侧缩略图条，而是留在原地被新窗口遮挡；同时新打开的应用看起来「压」不住它。

原因在 `activate_app()`：启动时给主窗口设了 `NSWindowCollectionBehavior::CanJoinAllSpaces`，并调用 `orderFrontRegardless()`。

- `CanJoinAllSpaces` 让窗口加入所有 Space，台前调度便不再把它当作当前舞台的成员来收纳——切走时它留在原处。
- `orderFrontRegardless()` 无视激活状态把窗口提到最前，强化了「一直在台前」的观感。

这两行来自 `a50ccfd`（稳定前置窗口），当时的目的是解决打包启动后窗口没被带到前台。

## Decision

`activate_app()` 只做三件事：`activateIgnoringOtherApps`、必要时的 `makeKeyAndOrderFront`、以及进程内首次的 `center`。不再设置任何 collection behavior，也不调用 `orderFrontRegardless`。

窗口居中改为用 `ACTIVATION_CENTERED: OnceLock<()>` 守护：启动期间 `activate_app` 会按 300/900/1800/3000ms 重试四次，每次都 `center()` 会把用户刚摆好的窗口位置弹回去。

## Testing

- `cargo check` / `cargo test` / `cargo build` 通过。
- 打包版实测（本机 `GloballyEnabled = 1`）：修复前 `/tmp/stage-before.png`，SoloMD 与 Finder 窗口同屏、前者被遮挡；修复后 `/tmp/stage-after.png`，切到 Finder 时 SoloMD 已收进左侧缩略图条，屏幕中央只剩 Finder 窗口。
- 未覆盖：多显示器、全屏 Space 下的台前调度行为。

## Alternatives considered

- **保留 `CanJoinAllSpaces`，只去掉 `orderFrontRegardless`**：能减少「抢前置」，但窗口仍然不会随舞台收纳，用户报告的主症状不变。
- **在窗口失焦时手动 `orderOut`**：把窗口藏起来再显示，会丢失台前调度自己的动画与缩略图，且与系统的舞台还原冲突。
- **改由 NSH 的窗口属性控制**：NSH 0.8.0 的 `WindowAttributes` 没有对应台前调度的开关，只能在 app 层用 objc2 调 AppKit。

## Consequences

- 好处：主窗口回到系统默认的窗口管理，台前调度、Mission Control、多 Space 的行为与其他应用一致。
- 代价：失去了「无论如何压在最上」的保证；如果将来又出现「打包启动后窗口没到前台」，正确做法是查激活时机，而不是把 `CanJoinAllSpaces` 加回来——`AGENTS.md`「UI 与状态」里已写明这条禁令。
