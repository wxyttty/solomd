//! `$...$` 与 `$$...$$`：解析成自定义 atom 节点，用 RaTeX 画成 canvas；
//! 保存时还原成 TeX 源码。编辑公式请用源码模式（⌘/）。

use std::sync::atomic::{AtomicU32, Ordering};

use nsh_base::rich_editor::{
    extensions::Extension,
    model::{AttrSpec, Node, NodeSpec},
    view::{NodeView, NodeViewCx},
};
use nsh_core::prelude::*;
use serde_json::{Value, json};

static BASE_SIZE: AtomicU32 = AtomicU32::new(18.0f32.to_bits());

pub fn set_base_size(size: f32) {
    BASE_SIZE.store(size.to_bits(), Ordering::Relaxed);
}

fn base_size() -> f32 {
    f32::from_bits(BASE_SIZE.load(Ordering::Relaxed))
}

const INLINE: &str = "mathInline";
const BLOCK: &str = "mathBlock";

pub fn extensions() -> Vec<Extension> {
    let inline = Extension::node(INLINE, |_| {
        let mut spec = NodeSpec::default();
        spec.group = Some("inline".into());
        spec.inline = true;
        spec.atom = true;
        spec.selectable = true;
        spec.attrs = vec![("tex".into(), tex_attr())];
        spec
    });
    let block = Extension::node(BLOCK, |_| {
        let mut spec = NodeSpec::default();
        spec.group = Some("block".into());
        spec.atom = true;
        spec.selectable = true;
        spec.attrs = vec![("tex".into(), tex_attr())];
        spec
    });
    vec![inline, block]
}

fn tex_attr() -> AttrSpec {
    let mut attr = AttrSpec::default();
    attr.default = Some(json!(""));
    attr
}

pub struct MathInlineView;
pub struct MathBlockView;

impl NodeView for MathInlineView {
    fn create(&self, _cx: &NodeViewCx, node: &Node) -> AnyElement {
        math_element(node, false)
    }
}

impl NodeView for MathBlockView {
    fn create(&self, _cx: &NodeViewCx, node: &Node) -> AnyElement {
        math_element(node, true)
    }
}

fn math_element(node: &Node, display: bool) -> AnyElement {
    let tex = node
        .attrs()
        .get("tex")
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(formula) = crate::math_render::formula(
        tex,
        display,
        if display {
            base_size() * 1.25
        } else {
            base_size()
        },
    ) {
        return if display {
            view()
                .w_full()
                .my(px(8.0))
                .items_center()
                .test_id("math-block")
                .child(formula)
                .into_element()
        } else {
            formula
        };
    }
    let source = if display {
        format!("$${tex}$$")
    } else {
        format!("${tex}$")
    };
    text(source)
        .font_family("SF Mono, ui-monospace, Menlo, monospace")
        .text_size(px(13.0))
        .text_color(move || nsh_base::theme().destructive)
        .into_element()
}

/// 在 Markdown JSON 树上把 TeX 文本与 math 节点互转。
pub fn rewrite_blocks(value: &mut Value, to_node: bool) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "codeBlock" {
        return;
    }
    if to_node
        && kind == "paragraph"
        && let Some(tex) = block_tex(object)
    {
        *value = json!({ "type": BLOCK, "attrs": { "tex": tex } });
        return;
    }
    if !to_node && kind == BLOCK {
        let tex = object
            .get("attrs")
            .and_then(|attrs| attrs.get("tex"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        *value = paragraph(&format!("$${tex}$$"));
        return;
    }
    if !to_node && kind == INLINE {
        let tex = object
            .get("attrs")
            .and_then(|attrs| attrs.get("tex"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        *value = text_node(&format!("${tex}$"), None);
        return;
    }
    let Some(children) = object.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    if to_node {
        let mut rewritten = Vec::with_capacity(children.len());
        for mut child in std::mem::take(children) {
            if let Some(parts) = split_text(&child) {
                rewritten.extend(parts);
            } else {
                rewrite_blocks(&mut child, true);
                rewritten.push(child);
            }
        }
        *children = rewritten;
    } else {
        for child in children.iter_mut() {
            rewrite_blocks(child, false);
        }
    }
}

fn split_text(value: &Value) -> Option<Vec<Value>> {
    let object = value.as_object()?;
    if object.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    if object
        .get("marks")
        .and_then(Value::as_array)
        .is_some_and(|marks| {
            marks
                .iter()
                .any(|mark| mark.get("type").and_then(Value::as_str) == Some("code"))
        })
    {
        return None;
    }
    let text = object.get("text").and_then(Value::as_str)?;
    let marks = object.get("marks").cloned();
    let mut out = Vec::new();
    let mut rest = 0;
    for (start, end, tex) in inline_math(text) {
        if start > rest {
            out.push(text_node(&text[rest..start], marks.clone()));
        }
        out.push(json!({ "type": INLINE, "attrs": { "tex": tex } }));
        rest = end;
    }
    if rest == 0 {
        return None;
    }
    if rest < text.len() {
        out.push(text_node(&text[rest..], marks));
    }
    Some(out)
}

/// `$...$` 的字节范围与内容；跳过空串、两侧空白和转义的 `\$`。
fn inline_math(text: &str) -> Vec<(usize, usize, String)> {
    let Ok(pattern) = regex::Regex::new(r"\$([^$\n]+?)\$") else {
        return Vec::new();
    };
    pattern
        .captures_iter(text)
        .filter_map(|captures| {
            let whole = captures.get(0)?;
            let tex = captures.get(1)?.as_str();
            if tex.trim() != tex || tex.is_empty() {
                return None;
            }
            if whole.start() > 0 && text.as_bytes()[whole.start() - 1] == b'\\' {
                return None;
            }
            if whole.end() < text.len() && text.as_bytes()[whole.end()] == b'$' {
                return None;
            }
            Some((whole.start(), whole.end(), tex.to_string()))
        })
        .collect()
}

fn block_tex(object: &serde_json::Map<String, Value>) -> Option<String> {
    let content = object.get("content")?.as_array()?;
    if content.len() != 1 {
        return None;
    }
    let text = content[0].get("text")?.as_str()?.trim();
    let tex = text.strip_prefix("$$")?.strip_suffix("$$")?;
    (!tex.trim().is_empty()).then(|| tex.trim().to_string())
}

fn paragraph(text: &str) -> Value {
    json!({ "type": "paragraph", "content": [text_node(text, None)] })
}

fn text_node(text: &str, marks: Option<Value>) -> Value {
    let mut node = json!({ "type": "text", "text": text });
    if let Some(marks) = marks
        && let Some(object) = node.as_object_mut()
    {
        object.insert("marks".into(), marks);
    }
    node
}

#[cfg(test)]
mod tests {
    use nsh_base::rich_editor::{
        extensions::ExtensionManager, formats::DocFormat, formats::MarkdownFormat, model::Schema,
    };

    fn schema() -> Schema {
        let mut list = vec![
            nsh_base::rich_editor::extensions::kit::starter_kit(),
            nsh_base::rich_editor::extensions::kit::table_kit(),
            crate::mermaid::extension(),
            crate::toc::extension(),
        ];
        list.extend(super::extensions());
        let manager = ExtensionManager::with_core(list).unwrap();
        manager.schema().clone()
    }

    #[test]
    fn multiline_block_math_becomes_a_math_block() {
        let schema = schema();
        let body = "$$\n\\frac{1}{2}\n$$\n";
        let doc = crate::mermaid::from_markdown(&schema, body).unwrap();
        let json = doc.to_json().to_string();
        assert!(json.contains("mathBlock"), "{json}");
        let back = crate::mermaid::to_markdown(&schema, &doc).unwrap();
        let markdown = MarkdownFormat::default().serialize(&back).unwrap();
        assert!(markdown.contains("$$"));
        assert!(markdown.contains("frac"));
    }

    #[test]
    fn inline_and_block_math_round_trip() {
        let schema = schema();
        let body = "行内 $x^2$ 公式\n\n$$\\frac{1}{2}$$\n";
        let doc = crate::mermaid::from_markdown(&schema, body).unwrap();
        let json = doc.to_json().to_string();
        assert!(json.contains("mathInline"));
        assert!(json.contains("mathBlock"));
        let back = crate::mermaid::to_markdown(&schema, &doc).unwrap();
        let markdown = MarkdownFormat::default().serialize(&back).unwrap();
        assert!(markdown.contains("$x^2$"));
        assert!(markdown.contains("$$"));
    }
}
