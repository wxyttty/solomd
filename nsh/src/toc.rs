//! `[toc]` 目录块：解析成自定义 atom 节点，按当前文档标题实时生成可点击目录；
//! 保存时还原为 `[toc]` 段落，磁盘格式保持普通 Markdown。

use nsh_base::rich_editor::{
    extensions::Extension,
    model::{Node, NodeSpec},
    state::TextSelection,
    view::{NodeView, NodeViewCx},
};
use std::cell::RefCell;
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{Value, json};

thread_local! {
    static JUMP: RefCell<Option<Rc<dyn Fn(usize)>>> = const { RefCell::new(None) };
}

/// 安装目录点击的跳转钩子；由应用层接管以记录导航历史。
pub fn install_jump(hook: Rc<dyn Fn(usize)>) {
    JUMP.with_borrow_mut(|slot| *slot = Some(hook));
}

const NODE: &str = "toc";

pub fn extension() -> Extension {
    let mut spec = NodeSpec::default();
    spec.group = Some("block".into());
    spec.atom = true;
    spec.selectable = true;
    Extension::node(NODE, move |_| spec.clone())
}

pub struct TocView;

impl NodeView for TocView {
    fn create(&self, cx: &NodeViewCx, _node: &Node) -> AnyElement {
        let state = cx.session.state();
        let headings = headings(state.doc());
        let rows = if headings.is_empty() {
            vec![
                text("还没有标题")
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
                    .into_element(),
            ]
        } else {
            headings
                .into_iter()
                .map(|(level, text_value, pos)| {
                    let session = cx.session.clone();
                    view()
                        .pl(px(6.0 + f32::from(level.saturating_sub(1)) * 14.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .hover(|style| style.bg(move || theme().accent))
                        .on_press(move || {
                            if let Some(hook) = JUMP.with_borrow(|slot| slot.clone()) {
                                hook(pos);
                                return;
                            }
                            let state = session.state();
                            let mut tr = state.tr();
                            tr.set_selection(TextSelection::create(state.doc(), pos, Some(pos)));
                            tr.scroll_into_view();
                            let _ = session.dispatch(tr);
                        })
                        .child(
                            text(text_value)
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground),
                        )
                        .into_element()
                })
                .collect()
        };
        view()
            .w_full()
            .my(px(8.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(move || theme().card)
            .border(px(1.0))
            .border_color(move || theme().border)
            .test_id("toc")
            .child(
                text("目录")
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().muted_foreground),
            )
            .child(view().mt(px(6.0)).flex_col().children(rows))
            .into_element()
    }
}

fn headings(doc: &Node) -> Vec<(u8, String, usize)> {
    let mut out = Vec::new();
    doc.descendants(&mut |node, pos, _, _| {
        if node.ty().name() == "heading" {
            let level = node
                .attrs()
                .get("level")
                .and_then(Value::as_u64)
                .unwrap_or(1) as u8;
            let text = node.text_content();
            if !text.trim().is_empty() {
                out.push((level, text, pos + 1));
            }
        }
        true
    });
    out
}

/// 在 Markdown JSON 树上把 `[toc]` 段落与 `toc` 节点互转。
pub fn rewrite_blocks(value: &mut Value, to_node: bool) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    if to_node && kind == "paragraph" && text_of(object).trim() == "[toc]" {
        *value = json!({ "type": NODE });
        return;
    }
    if !to_node && kind == NODE {
        *value = json!({
            "type": "paragraph",
            "content": [{ "type": "text", "text": "[toc]" }]
        });
        return;
    }
    if let Some(children) = object.get_mut("content").and_then(Value::as_array_mut) {
        for child in children {
            rewrite_blocks(child, to_node);
        }
    }
}

/// Markdown 序列化会把 `[toc]` 转义成 `\[toc\]`；保存前恢复成 Typora 认的写法。
pub fn restore_marker(markdown: &str) -> String {
    markdown.replace("\\[toc\\]", "[toc]")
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
    use nsh_base::rich_editor::{
        extensions::ExtensionManager, formats::DocFormat, formats::MarkdownFormat, model::Schema,
    };

    fn schema() -> Schema {
        let manager = ExtensionManager::with_core(vec![
            nsh_base::rich_editor::extensions::kit::starter_kit(),
            nsh_base::rich_editor::extensions::kit::table_kit(),
            crate::mermaid::extension(),
            extension(),
        ])
        .unwrap();
        manager.schema().clone()
    }

    #[test]
    fn toc_marker_round_trips() {
        let schema = schema();
        let body = "# 一\n\n[toc]\n\n## 二\n";
        let doc = crate::mermaid::from_markdown(&schema, body).unwrap();
        assert_eq!(doc.child(1).ty().name(), NODE);
        let back = crate::mermaid::to_markdown(&schema, &doc).unwrap();
        let markdown = MarkdownFormat::default().serialize(&back).unwrap();
        assert!(restore_marker(&markdown).contains("[toc]"));
    }
}
