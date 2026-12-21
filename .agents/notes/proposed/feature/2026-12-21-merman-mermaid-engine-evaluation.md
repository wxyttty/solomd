# Agent Note: Merman 图表引擎替换评估（立项）

Status: proposed

## Problem

SoloMD 的 Mermaid 围栏目前用 `mermaid-rs-renderer 0.3.1` 渲染成 SVG 再交给 NSH 的 SVG 解析器画到富文本节点里。MarkVerse v0.2.0 已迁到 `merman 0.12.5 + ELK + merman-export`，覆盖更多图表族、CJK 标签与 outlined SVG 导出。需要评估替换后，SoloMD 能拿到什么、要付什么。

## Proposal

先做限定范围的替换评估（不直接改主线）：

1. 目标图表族：flowchart、sequence、class、state、ER、gantt、pie、mindmap、timeline、git graph、quadrant、sankey，中文标签正确显示。
2. 渲染通道：优先让 NSH 直接画；备选是 merman 的 outlined SVG（字形转路径）或 PNG 2x 位图。
3. 缓存与异步：图表按源文本缓存（现有 `mermaid.rs` 已有 24 条上限），渲染放后台线程，避免输入时卡 UI。
4. 导出：HTML/PDF/长图可选 outlined SVG；现有导出不复用编辑器渲染结果。
5. 保留回退：merman 解析失败或 NSH 画不出时退回代码卡片，不丢围栏原文。

## 已核实的成本与事实（0.12.5）

- `merman 0.12.5` 的 `rust-version = "1.95"`，低于本仓库声明的 1.97，MSRV 不冲突；license 为 MIT OR Apache-2.0。
- 需要一并引入 `merman-core/model/render/export/...` 多个子 crate；功能开关很多（`all-diagrams`、`svg`、`outlined-svg`、`native-fonts`、`layout-mermaid-legacy`、`png`、`draw-list` 等），编译时间与二进制体积需要实测。
- 本地 spike（`/tmp/merman-spike`）结果：`Renderer::new().render_svg` 对中文 flowchart、sequence、er、gantt、mindmap、pie 均渲染成功（5/5）；flowchart SVG 约 33KB。
- 默认 SVG 用 `<foreignObject>` 承载标签，并有 `<style>`/`class`；NSH 的 SVG 解析器没有 foreignObject 分支，直接喂给 NSH svg 很可能丢标签。需要走下面任一路线：
  - A：请求里关掉 htmlLabels（Mermaid 配置），让文字走 `<text>`，由 NSH 文本引擎排版并继承 CJK 字体。
  - B：outlined SVG（需 `merman-export` + `NativeFontContext`，字形转路径），与主题无关、无字体依赖；spike 因沙箱读不到系统字体未跑通，MarkVerse 用系统字体 + 自带 Inter 兜底。
  - C：`draw-list`（feature `draw-list`）把 flowchart/sequence/class/state/ER 画到 NSH canvas，像 `math_render` 一样直接绘制，避免 SVG 能力差异，但工作量最大。
  - D：PNG 2x 位图（`merman-export` 字体上下文），实现最稳但放大变糊、深浅主题要各出图。
- 现状依赖 `mermaid-rs-renderer` 只有一格 crate；替换后依赖树明显变大，需要看 release 构建时间与 app 体积。

## Alternatives considered

- 维持 `mermaid-rs-renderer`：零迁移成本，但图表族与 CJK/布局质量受限。
- 只换导出通道、编辑器仍用旧渲染器：同一文档两套排版，图在编辑器与导出里长得不一样。
- 直接 fork Merman 定制：没有明显收益，增加维护面。

## Acceptance criteria

1. 12 个目标图表族各有一个中文样例，在编辑器与导出 HTML 中渲染无缺标签、无裁切。
2. 纯 Rust、无 WebView/JS；NSH 0.10.1 与当前 Rust 工具链下 `cargo build` 通过。
3. release 构建时间与 app 体积增幅有数据（与现状对比）。
4. 解析失败回退代码卡片，围栏原文保存不变。
5. 现有 `mermaid.rs` 相关测试与文档全部保持通过。

## Risks

- NSH SVG 对 `<style>`/`<marker>`/`clipPath`/`<text>` 的支持只覆盖一部分，默认 SVG 可能丢标签或样式；A/B/C/D 路线需要逐个实测。
- outlined SVG 依赖字体上下文；macOS 可用系统字体，Windows/Linux 需要候选字体与兜底字体（MarkVerse 自带 Inter）。
- 依赖增多带来的编译时间、二进制体积与安全面（需查 license 与 CVE 面）。
- `draw-list` 覆盖的图表族有限，色板/主题映射需要按 NSH 主题重做。
- 若图表渲染放后台线程，需要处理文档切换/缓存失效与重排时机。
