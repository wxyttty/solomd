# Agent Note: Merman 图表引擎（路线 A：标签走 text）

Status: implemented

## Problem

SoloMD 的 Mermaid 围栏用 `mermaid-rs-renderer 0.3.1` 渲染 SVG。MarkVerse v0.2.0 已迁到 `merman 0.12.5 + ELK + merman-export`，覆盖更多图表族与更好的 CJK 布局。评估时先要解决一个硬约束：NSH 用 resvg 画 SVG，而 resvg 不解析 `<foreignObject>`。merman 默认输出把节点标签放在 `<foreignObject>` 里，直接喂给 NSH 会全部丢标签。

## Decision

采用路线 A：换用 merman，但在渲染器上关掉 HTML 标签（site config `htmlLabels: false` 与 `flowchart.htmlLabels: false`），让标签输出为 `<text>`，由 NSH 的文本引擎排版并复用系统字体。不引入 outlined SVG、PNG 或 draw-list 路线。

## Implementation

- `nsh/Cargo.toml`：`mermaid-rs-renderer = "0.3.1"` 换成 `merman = { version = "=0.12.5", default-features = false, features = ["core-diagrams", "svg", "directive-config", "layout-mermaid-legacy"] }`。
- `nsh/src/mermaid.rs`：新增全局 `renderer()`，`Renderer::builder().with_site_config(MermaidConfig::from_value(json!({"htmlLabels": false, "flowchart": {"htmlLabels": false}}))).build()`，构建失败退回 `Renderer::new()`；`render_svg` 改为 `render_svg_with(source, SvgRequest::default(), OperationControl::default())` 取 `output.svg()`。缓存（24 条）、atom 节点、保存往返与失败提示都不变。

## Evidence

- 引擎层 spike（`/tmp/merman-spike`）：默认 `render_svg` 的 flowchart 有 12 处 `foreignObject`、0 个 `<text>`；加上 `htmlLabels: false` 后 `foreignObject` 为 0、`<text>` 6 个。sequence、er、mindmap、pie 同样不再出现 foreignObject。
- `mermaid.rs` 新增 `labels_render_as_text_not_foreign_object`（断言无 foreignObject、`<text>` ≥ 4、含中文标签）。
- `mermaid.rs` 新增 `svg_rasterizes_through_nsh_svg_renderer`：用 `nsh_core::svg::rasterize`（与 app 内同一条 resvg 路径）把 merman 的 SVG 栅格化成功，且非背景像素 > 100。
- `cargo test` 42 个测试二进制全绿；`cargo build`、启动冒烟、`nsh check` 通过。
- 依赖成本（本机 10 核、Homebrew rustc 1.100.1，独立空 `CARGO_TARGET_DIR` 冷编译）：
  - release 二进制：基线 `b5321f9`（无 merman）56,612,864 字节（54.0 MiB）→ 当前 78,652,768 字节（75.0 MiB），+22,039,904 字节（+21.0 MiB，+38.9%）。
  - release 冷构建耗时：基线 124s（2m03s）→ 当前 144s（2m23s），+20s（+16.1%）。
  - debug 二进制：242,231,800 字节 → 271,237,960 字节（+27.7 MiB，+12%）；`cargo check` 冷 37s、`cargo test` 冷 41s。

## Alternatives considered

- 保留 `mermaid-rs-renderer`：零迁移成本，但图表族、CJK 与布局质量受限。
- outlined SVG（`merman-export` + `NativeFontContext`，字形转路径）：字体无关、导出安全，但需要接入字体上下文与候选字体，改动更大；本次未采用。
- PNG 2x 位图：实现最稳，但放大变糊、深浅主题要各出一份；未采用。
- `draw-list` 画到 NSH canvas：控制力最强，工作量最大；未采用。
- 渲染后把 foreignObject 转成 text：Merman 没有公开这种后处理，手写 HTML 布局转换不现实。

## Consequences

- 收益：Mermaid 图表族与 CJK 标签质量提升；标签以 `<text>` 进入 resvg，可在应用内正常显示。
- 代价：默认依赖树显著变大（debug 二进制 +27.7 MiB，未做 release 实测）；`core-diagrams` 未选 journey、timeline、git graph、quadrant、sankey、requirement 等族，若需要再加对应 `diagram-*` 开关。
- 已知上限：`htmlLabels: false` 会略过 Mermaid 的 HTML 标签排版特性（多行标签的行内样式、markdown 富文本标签），复杂 HTML 标签的图会退化为纯文本语义；Windows/Linux 上 resvg 的字体回退未在真机验证。
