//! 脚注：`[^id]` 与 `[^id]: text`。Markdown 解析器不认识脚注，这里在解析前
//! 摘出定义、把引用换成私有区标记，解析后转成 inline atom 节点；保存时还原。

use nsh_base::rich_editor::{
    extensions::Extension,
    model::{AttrSpec, Node, NodeSpec, Schema},
    state::TextSelection,
    view::{NodeView, NodeViewCx},
};
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{Value, json};

const REF: &str = "footnoteRef";
const DEF: &str = "footnoteDef";
const START: char = '\u{E000}';
const END: char = '\u{E001}';

pub fn extensions() -> Vec<Extension> {
    vec![
        Extension::node(REF, |_| {
            let mut spec = NodeSpec::default();
            spec.group = Some("inline".into());
            spec.inline = true;
            spec.atom = true;
            spec.selectable = true;
            spec.attrs = vec![("id".into(), attr(""))];
            spec
        }),
        Extension::node(DEF, |_| {
            let mut spec = NodeSpec::default();
            spec.group = Some("block".into());
            spec.atom = true;
            spec.selectable = true;
            spec.attrs = vec![("id".into(), attr("")), ("text".into(), attr(""))];
            spec
        }),
    ]
}

fn attr(default: &str) -> AttrSpec {
    let mut attr = AttrSpec::default();
    attr.default = Some(json!(default));
    attr
}

pub struct RefView;
pub struct DefView;

impl NodeView for RefView {
    fn create(&self, cx: &NodeViewCx, node: &Node) -> AnyElement {
        let id = string_attr(node, "id");
        let click = id.clone();
        let session = cx.session.clone();
        view()
            .flex_none()
            .align_middle()
            .on_press(move || goto_def(&session, &click))
            .child(
                text(format!("[^{id}]"))
                    .text_size(px(11.0))
                    .text_color(move || theme().primary),
            )
            .into_element()
    }
}

impl NodeView for DefView {
    fn create(&self, _cx: &NodeViewCx, node: &Node) -> AnyElement {
        let id = string_attr(node, "id");
        let text_value = string_attr(node, "text");
        view()
            .w_full()
            .py(px(2.0))
            .child(
                text(format!("[^{id}]: {text_value}"))
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element()
    }
}

fn string_attr(node: &Node, name: &str) -> String {
    node.attrs()
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn goto_def(session: &nsh_base::rich_editor::view::EditorSession, id: &str) {
    let state = session.state();
    let mut target = None;
    state.doc().descendants(&mut |node, pos, _, _| {
        if node.ty().name() == DEF && string_attr(node, "id") == id {
            target = Some(pos + 1);
            return false;
        }
        true
    });
    if let Some(pos) = target {
        let mut tr = state.tr();
        tr.set_selection(TextSelection::create(state.doc(), pos, Some(pos)));
        tr.scroll_into_view();
        let _ = session.dispatch(tr);
    }
}

/// 摘出脚注定义，并把引用换成私有区标记。返回正文与定义。
pub fn protect(body: &str) -> (String, Vec<(String, String)>) {
    let had_trailing = body.ends_with('\n');
    let Ok(def) = regex::Regex::new(r"^\s*\[\^([^\]]+)\]:\s*(.*)$") else {
        return (body.to_string(), Vec::new());
    };
    let Ok(reference) = regex::Regex::new(r"\[\^([^\]]+)\]") else {
        return (body.to_string(), Vec::new());
    };
    let mut defs = Vec::new();
    let mut out = Vec::new();
    let mut in_code = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            out.push(line.to_string());
            continue;
        }
        if !in_code && let Some(captures) = def.captures(line) {
            defs.push((captures[1].to_string(), captures[2].to_string()));
            continue;
        }
        if in_code {
            out.push(line.to_string());
        } else {
            out.push(
                reference
                    .replace_all(line, |captures: &regex::Captures| {
                        format!("{START}fn:{}{END}", &captures[1])
                    })
                    .into_owned(),
            );
        }
    }
    let mut clean = out.join("\n");
    if had_trailing {
        clean.push('\n');
    }
    (clean, defs)
}

/// 解析后把私有区标记拆成脚注引用节点，并把定义节点追加到文末。
pub fn attach(schema: &Schema, doc: Node, defs: &[(String, String)]) -> Result<Node, String> {
    let mut json = doc.to_json();
    rewrite_markers(&mut json);
    if !defs.is_empty()
        && let Some(children) = json.get_mut("content").and_then(Value::as_array_mut)
    {
        for (id, text_value) in defs {
            children.push(json!({
                "type": DEF,
                "attrs": { "id": id, "text": text_value }
            }));
        }
    }
    schema
        .node_from_json(&json)
        .map_err(|error| format!("脚注结构转换失败：{error}"))
}

fn rewrite_markers(value: &mut Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let Some(children) = object.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    let mut out = Vec::with_capacity(children.len());
    for mut child in std::mem::take(children) {
        if let Some(parts) = split_markers(&child) {
            out.extend(parts);
        } else {
            rewrite_markers(&mut child);
            out.push(child);
        }
    }
    *children = out;
}

fn split_markers(value: &Value) -> Option<Vec<Value>> {
    let object = value.as_object()?;
    if object.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    let text = object.get("text").and_then(Value::as_str)?;
    if !text.contains(START) {
        return None;
    }
    let marks = object.get("marks").cloned();
    let Ok(pattern) = regex::Regex::new(&format!(r"{START}fn:([^{END}]+){END}")) else {
        return None;
    };
    let mut parts = Vec::new();
    let mut rest = 0;
    for captures in pattern.captures_iter(text) {
        let Some(whole) = captures.get(0) else {
            continue;
        };
        if whole.start() > rest {
            parts.push(text_node(&text[rest..whole.start()], marks.clone()));
        }
        parts.push(json!({
            "type": REF,
            "attrs": { "id": &captures[1] }
        }));
        rest = whole.end();
    }
    if rest == 0 {
        return None;
    }
    if rest < text.len() {
        parts.push(text_node(&text[rest..], marks));
    }
    Some(parts)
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

/// 保存前把自定义节点还原成 Markdown 文本。
pub fn rewrite_blocks(value: &mut Value, to_node: bool) {
    if to_node {
        return;
    }
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == REF {
        let id = object
            .get("attrs")
            .and_then(|attrs| attrs.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        *value = text_node(&format!("[^{id}]"), None);
        return;
    }
    if kind == DEF {
        let id = object
            .get("attrs")
            .and_then(|attrs| attrs.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let text_value = object
            .get("attrs")
            .and_then(|attrs| attrs.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        *value = json!({
            "type": "paragraph",
            "content": [text_node(&format!("[^{id}]: {text_value}"), None)]
        });
        return;
    }
    if let Some(children) = object.get_mut("content").and_then(Value::as_array_mut) {
        for child in children {
            rewrite_blocks(child, false);
        }
    }
}

/// 把序列化时转义的 `\[^id\]` 还原成脚注写法。
pub fn restore_markdown(markdown: &str) -> String {
    let Ok(pattern) = regex::Regex::new(r"\\\[\^([^\]]+)\\\]") else {
        return markdown.to_string();
    };
    pattern.replace_all(markdown, "[^$1]").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_base::rich_editor::{formats::DocFormat, formats::MarkdownFormat};

    fn schema() -> Schema {
        let mut list = vec![
            nsh_base::rich_editor::extensions::kit::starter_kit(),
            nsh_base::rich_editor::extensions::kit::table_kit(),
        ];
        list.extend(extensions());
        nsh_base::rich_editor::extensions::ExtensionManager::with_core(list)
            .unwrap()
            .schema()
            .clone()
    }

    #[test]
    fn protects_and_attaches_footnotes() {
        let (clean, defs) = protect("Text[^1]\n\n[^1]: note\n");
        assert!(!clean.contains("[^1]:"));
        assert_eq!(defs, vec![("1".into(), "note".into())]);
        let schema = schema();
        let doc = MarkdownFormat::default().parse(&schema, &clean).unwrap();
        let doc = attach(&schema, doc, &defs).unwrap();
        let json = doc.to_json().to_string();
        assert!(json.contains("footnoteRef"));
        assert!(json.contains("footnoteDef"));
        let back = doc;
        let mut json = back.to_json();
        rewrite_blocks(&mut json, false);
        let restored = schema.node_from_json(&json).unwrap();
        let markdown = MarkdownFormat::default().serialize(&restored).unwrap();
        assert!(restore_markdown(&markdown).contains("[^1]: note"));
    }
}
