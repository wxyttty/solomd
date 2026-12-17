//! AI 复核节点：原文与 AI 建议并排显示在文档里，接受或拒绝后才替换。

use std::cell::RefCell;
use std::rc::Rc;

use nsh_base::rich_editor::{
    extensions::Extension,
    model::{Node, NodeSpec},
    view::{NodeView, NodeViewCx},
};
use nsh_base::{TextViewClasses, text_view, theme};
use nsh_core::prelude::*;
use serde_json::Value;

pub const NODE: &str = "aiReview";

#[derive(Clone)]
pub struct Handlers {
    pub accept: Rc<dyn Fn(usize, String)>,
    pub reject: Rc<dyn Fn(usize, String)>,
    pub continue_: Rc<dyn Fn(usize, String)>,
}

thread_local! {
    static HANDLERS: RefCell<Option<Handlers>> = const { RefCell::new(None) };
}

pub fn install(handlers: Handlers) {
    HANDLERS.with_borrow_mut(|slot| *slot = Some(handlers));
}

fn handlers() -> Option<Handlers> {
    HANDLERS.with_borrow(Clone::clone)
}

pub fn extension() -> Extension {
    let mut spec = NodeSpec::default();
    spec.group = Some("block".into());
    spec.atom = true;
    spec.selectable = true;
    let mut attrs = Vec::new();
    for name in ["original", "result", "action"] {
        let mut attr = nsh_base::rich_editor::model::AttrSpec::default();
        attr.default = Some(Value::String(String::new()));
        attrs.push((name.to_string(), attr));
    }
    spec.attrs = attrs;
    Extension::node(NODE, move |_| spec.clone())
}

pub fn rewrite_blocks(value: &mut Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    if object.get("type").and_then(Value::as_str) == Some(NODE) {
        let original = object
            .get("attrs")
            .and_then(|attrs| attrs.get("original"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        *value = serde_json::json!({
            "type": "paragraph",
            "content": if original.is_empty() {
                Vec::<Value>::new()
            } else {
                vec![serde_json::json!({ "type": "text", "text": original })]
            }
        });
        return;
    }
    if let Some(children) = object.get_mut("content").and_then(Value::as_array_mut) {
        for child in children {
            rewrite_blocks(child);
        }
    }
}

pub struct AiReviewView;

impl NodeView for AiReviewView {
    fn create(&self, cx: &NodeViewCx, node: &Node) -> AnyElement {
        let original = node
            .attrs()
            .get("original")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let result = node
            .attrs()
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let action = node
            .attrs()
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("AI")
            .to_string();
        let pos = cx.get_pos();
        let original_for_button = original.clone();
        let result_for_button = result.clone();

        let accept = {
            let pos = pos.clone();
            let result = result_for_button.clone();
            let original = original_for_button.clone();
            move || {
                let Some(pos) = pos() else { return };
                if let Some(handlers) = handlers() {
                    (handlers.accept)(pos, result.clone());
                    let _ = original;
                }
            }
        };
        let reject = {
            let pos = pos.clone();
            let original = original_for_button.clone();
            move || {
                let Some(pos) = pos() else { return };
                if let Some(handlers) = handlers() {
                    (handlers.reject)(pos, original.clone());
                }
            }
        };
        let continue_ = {
            let pos = pos.clone();
            let original = original_for_button;
            move || {
                let Some(pos) = pos() else { return };
                if let Some(handlers) = handlers() {
                    (handlers.continue_)(pos, original.clone());
                }
            }
        };

        let pane = |label: &'static str,
                    body: AnyElement,
                    color: fn() -> nsh_core::prelude::AdaptiveColor| {
            view()
                .flex_1()
                .flex_col()
                .gap(px(4.0))
                .child(
                    text(label)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(color)
                        .child(body),
                )
        };
        // 建议按 Markdown 渲染，与面板里的预览一致；原文是纯文本，
        // 逐字比较时不能被当成标记解析。
        let mut suggestion_classes = TextViewClasses::default();
        suggestion_classes.root = Some("text-[12px] leading-[18px]".into());
        let original_pane =
            pane("原文", text(original).into_element(), || theme().muted_foreground);
        let suggestion_pane = pane(
            "AI 建议",
            text_view()
                .markdown(result_for_button.clone())
                .classes(suggestion_classes)
                .into_element(),
            || theme().primary,
        );

        view()
            .w_full()
            .my(px(8.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(move || theme().card)
            .border(px(1.0))
            .border_color(move || theme().border)
            .test_id("ai-review")
            .child(
                text(format!("AI 复核 · {action}"))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().muted_foreground),
            )
            .child(
                view()
                    .mt(px(8.0))
                    .flex_row()
                    .gap(px(14.0))
                    .child(original_pane)
                    .child(suggestion_pane),
            )
            .child(
                view()
                    .mt(px(10.0))
                    .flex_row()
                    .justify_end()
                    .gap(px(6.0))
                    .child(button_bar("拒绝", reject))
                    .child(button_bar("接受", accept))
                    .child(button_bar("继续", continue_)),
            )
            .into_element()
    }
}

fn button_bar(label: &'static str, on_press: impl Fn() + 'static) -> View {
    view()
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(5.0))
        .hover(|style| style.bg(move || theme().accent))
        .on_press(on_press)
        .child(
            text(label)
                .text_size(px(11.0))
                .text_color(move || theme().foreground),
        )
}
