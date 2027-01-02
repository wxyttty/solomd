//! Mermaid 围栏：解析为自定义 atom 节点，用 merman 画成 SVG。
//!
//! 磁盘上仍是标准 ```mermaid 围栏；进入编辑器时转成 `mermaid` 节点，保存时转回
//! 代码围栏。atom 节点不能直接编辑，改图请用源码模式（⌘/）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use nsh_base::rich_editor::{
    extensions::Extension,
    formats::{DocFormat, MarkdownFormat},
    model::{AttrSpec, Node, NodeSpec, Schema},
    view::{NodeView, NodeViewCx, NodeViews},
};
use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use merman::{MermaidConfig, OperationControl, Renderer, SvgRequest};
use serde_json::{Value, json};

const NODE: &str = "mermaid";

thread_local! {
    static VIEWER: RefCell<Option<Signal<Option<String>>>> = const { RefCell::new(None) };
}

pub fn install_viewer(signal: Signal<Option<String>>) {
    VIEWER.with_borrow_mut(|slot| *slot = Some(signal));
}

fn open_viewer(source: String) {
    VIEWER.with_borrow(|slot| {
        if let Some(signal) = slot {
            signal.set(Some(source));
        }
    });
}

pub fn extension() -> Extension {
    let mut spec = NodeSpec::default();
    spec.group = Some("block".into());
    spec.atom = true;
    spec.selectable = true;
    let mut source_attr = AttrSpec::default();
    source_attr.default = Some(json!(""));
    spec.attrs = vec![("source".into(), source_attr)];
    Extension::node(NODE, move |_| spec.clone())
}

pub fn node_views() -> NodeViews {
    NodeViews::new().with(NODE, Arc::new(MermaidView))
}

struct MermaidView;

/// 渲染缓存上限：长时间编辑多个图表时内存不随图表数量无界增长。
const CACHE_LIMIT: usize = 24;

/// 渲染器全局唯一：标签用 `<text>` 而不是 `<foreignObject>`，因为 NSH 的 SVG
/// 解析器不认识 foreignObject，默认输出会在应用里丢掉全部标签。
fn renderer() -> &'static Renderer {
    static RENDERER: OnceLock<Renderer> = OnceLock::new();
    RENDERER.get_or_init(|| {
        Renderer::builder()
            .with_site_config(MermaidConfig::from_value(json!({
                "htmlLabels": false,
                "flowchart": { "htmlLabels": false }
            })))
            .build()
            .unwrap_or_else(|_| Renderer::new())
    })
}

pub(crate) fn render_svg(source: &str) -> Result<String, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(svg) = cache
        .lock()
        .ok()
        .and_then(|cache| cache.get(source).cloned())
    {
        return Ok(svg);
    }
    let svg = renderer()
        .render_svg_with(source, SvgRequest::default(), OperationControl::default())
        .map(|output| output.svg().to_string())
        .map_err(|error| error.to_string())?;
    if let Ok(mut cache) = cache.lock() {
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(source.to_string(), svg.clone());
    }
    Ok(svg)
}

impl NodeView for MermaidView {
    fn create(&self, _cx: &NodeViewCx, node: &Node) -> AnyElement {
        let source = node
            .attrs()
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        match render_svg(&source) {
            Ok(svg) => {
                let click_source = source.clone();
                view()
                    .w_full()
                    .my(px(8.0))
                    .p(px(12.0))
                    .rounded(px(8.0))
                    .bg(white())
                    .cursor_pointer()
                    .on_press(move || open_viewer(click_source.clone()))
                    .child(nsh_core::element::svg(ImageSrc::svg_markup(&svg)).w_full())
                    .into_element()
            }
            Err(error) => view()
                .w_full()
                .my(px(8.0))
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(move || theme().muted)
                .child(
                    text(format!("Mermaid 渲染失败：{error}"))
                        .text_size(px(12.0))
                        .text_color(move || theme().destructive),
                )
                .into_element(),
        }
    }
}

/// Markdown 正文 -> 文档：把 `mermaid` 代码块换成 atom 节点。
pub fn from_markdown(schema: &Schema, body: &str) -> Result<Node, String> {
    let doc = MarkdownFormat::default()
        .parse(schema, body)
        .map_err(|e| format!("Markdown 解析失败：{e}"))?;
    let mut json = doc.to_json();
    // 普通文档不含图表、目录或公式时跳过整树遍历：打开大文件快。
    if body.contains("mermaid") {
        rewrite_blocks(&mut json, true);
    }
    if body.contains("[toc]") {
        crate::toc::rewrite_blocks(&mut json, true);
    }
    if body.contains('$') {
        crate::math_nodes::rewrite_blocks(&mut json, true);
    }
    schema
        .node_from_json(&json)
        .map_err(|e| format!("文档结构转换失败：{e}"))
}

/// 文档 -> Markdown 用的文档：把 atom 节点换回代码围栏。
pub fn to_markdown(schema: &Schema, doc: &Node) -> Result<Node, String> {
    let mut json = doc.to_json();
    rewrite_blocks(&mut json, false);
    crate::toc::rewrite_blocks(&mut json, false);
    crate::math_nodes::rewrite_blocks(&mut json, false);
    crate::footnote::rewrite_blocks(&mut json, false);
    crate::ai_review::rewrite_blocks(&mut json);
    schema
        .node_from_json(&json)
        .map_err(|e| format!("文档结构转换失败：{e}"))
}

fn rewrite_blocks(value: &mut Value, to_node: bool) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    if to_node && kind == "codeBlock" && language(object) == Some("mermaid") {
        let source = text_of(object);
        *value = json!({ "type": NODE, "attrs": { "source": source } });
        return;
    }
    if !to_node && kind == NODE {
        let source = object
            .get("attrs")
            .and_then(|attrs| attrs.get("source"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        *value = json!({
            "type": "codeBlock",
            "attrs": { "language": "mermaid" },
            "content": [{ "type": "text", "text": source }]
        });
        return;
    }
    if let Some(children) = object.get_mut("content").and_then(Value::as_array_mut) {
        for child in children {
            rewrite_blocks(child, to_node);
        }
    }
}

fn language(object: &serde_json::Map<String, Value>) -> Option<&str> {
    object
        .get("attrs")
        .and_then(|attrs| attrs.get("language"))
        .and_then(Value::as_str)
}

fn text_of(object: &serde_json::Map<String, Value>) -> String {
    object
        .get("content")
        .and_then(Value::as_array)
        .map(|children| {
            children
                .iter()
                .filter_map(|child| child.get("text").and_then(Value::as_str))
                .collect::<String>()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Schema {
        let manager = nsh_base::rich_editor::extensions::ExtensionManager::with_core(vec![
            nsh_base::rich_editor::extensions::kit::starter_kit(),
            nsh_base::rich_editor::extensions::kit::table_kit(),
            extension(),
        ])
        .unwrap();
        manager.schema().clone()
    }

    #[test]
    fn fence_round_trips_through_atom_node() {
        let schema = schema();
        let body = "```mermaid\ngraph TD\n  A --> B\n```\n";
        let doc = from_markdown(&schema, body).unwrap();
        assert_eq!(doc.child(0).ty().name(), NODE);
        let back = to_markdown(&schema, &doc).unwrap();
        let markdown = MarkdownFormat::default().serialize(&back).unwrap();
        assert!(markdown.contains("```mermaid"));
        assert!(markdown.contains("graph TD"));
    }

    #[test]
    fn labels_render_as_text_not_foreign_object() {
        let svg = render_svg("graph TD\n  A[开始] --> B{判断可行}\n  B -->|是| C[完成]\n").unwrap();
        assert!(
            !svg.contains("foreignObject"),
            "标签仍走 foreignObject，resvg 会丢标签"
        );
        assert!(
            svg.matches("<text").count() >= 4,
            "标签未输出为 text：{}",
            svg.matches("<text").count()
        );
        assert!(
            svg.contains("开始") && svg.contains("判断可行"),
            "中文标签没有进 SVG"
        );
    }

    #[test]
    fn svg_rasterizes_through_nsh_svg_renderer() {
        let svg = render_svg("graph TD\n  A[开始] --> B[完成]\n").unwrap();
        let raster = nsh_core::svg::rasterize(svg.as_bytes(), 1024).expect("NSH resvg 解析失败");
        assert!(raster.width > 0 && raster.height > 0, "{raster:?}");
        let background = [255u8, 255, 255];
        let drawn = raster
            .pixels
            .chunks_exact(4)
            .filter(|pixel| pixel[..3] != background)
            .count();
        assert!(drawn > 100, "栅格化后没有可辨识内容：{drawn} 像素");
    }

    #[test]
    fn other_code_blocks_stay_code() {
        let schema = schema();
        let doc = from_markdown(&schema, "```rust\nfn main() {}\n```\n").unwrap();
        assert_eq!(doc.child(0).ty().name(), "codeBlock");
    }
}
